//! Bots that trade pretend money. `plan.rs` decides, exactly as it does for real money, and this pretends to carry
//! it out at Kraken's prices now. Nothing here can place an order.

use std::collections::{HashMap, HashSet};

use laravel::model::{create, update};
use laravel::{Error, db};

use super::account::{SLIPPAGE, scaled};
use super::past::{self, Market, Past};
use super::plan::{self, Action, Coin, Held, Money, in_pounds};
use super::portfolio::{self, Names};
use super::{DAY, SCALE, kraken, pilot, trader};
use crate::ai::watcher;
use crate::models::{Bot, BotPosition, BotTrade, Rules, Strategy};

/// Checks every bot that may buy or still holds something. One bot's trouble never stops the others.
pub async fn tick() -> laravel::Result<()> {
    let holding: HashSet<i64> = BotPosition::query()
        .get()
        .await?
        .into_iter()
        .map(|one| one.bot_id)
        .collect();
    for bot in Bot::query().order_by(Bot::id).get().await? {
        if !bot.buying && !holding.contains(&bot.id) {
            continue;
        }
        let id = bot.id;
        let problem = check(bot)
            .await
            .inspect_err(|error| tracing::warn!(%error, bot = id, "A practice bot's check failed"))
            .err()
            .map(|error| error.to_string());
        if let Some(mut bot) = Bot::find(id).await? {
            update!(bot { problem: problem }).await?;
        }
    }

    Ok(())
}

/// The chosen coins at Kraken's prices now, with none of them owned.
pub async fn coins_now(rules: &Rules) -> laravel::Result<Vec<Coin>> {
    let names = portfolio::names().await?;
    let prices = prices(&names, rules, &[]).await?;
    let mut coins = Vec::new();
    for code in &rules.coins {
        coins.push(coin(code, &rules.currency, None, &names, &prices).await?);
    }

    Ok(coins)
}

/// What these rules would have done on past prices with this much money. `None` without enough of them.
pub async fn try_on_past(rules: &Rules, pounds: i64) -> laravel::Result<Option<Past>> {
    let names = portfolio::names().await?;
    let prices = prices(&names, rules, &[]).await?;
    let mut markets = Vec::new();
    for code in &rules.coins {
        let coin = coin(code, &rules.currency, None, &names, &prices).await?;
        let days = kraken::history(&coin.pair).await?;
        markets.push(Market {
            days: days.into_iter().map(|(day, close, _)| (day, close)).collect(),
            coin,
        });
    }
    let moods = match rules.greed {
        Some(_) => watcher::past_sentiment().await?.into_iter().collect(),
        None => HashMap::new(),
    };
    let start = pounds * SCALE;

    past::run(rules, markets, &moods, start, Some(start), pilot::settings()?.fee_bps)
}

async fn check(bot: Bot) -> laravel::Result<()> {
    let strategy = Strategy::find_or_fail(bot.strategy_id).await?;
    let rules = bot.rules_with(&strategy);
    let positions = positions(bot.id).await?;
    let names = portfolio::names().await?;
    let prices = prices(&names, &rules, &positions).await?;

    let mut coins = Vec::new();
    for one in &positions {
        let held = Held {
            units: one.units,
            price: one.price,
            peak: one.peak,
        };
        let coin = coin(&one.coin, &one.currency, Some(held), &names, &prices).await?;
        if coin.bid == 0 {
            return Err(Error::msg(format!("Kraken has no price for {}", coin.name)));
        }
        coins.push(coin);
    }
    for code in rules
        .coins
        .iter()
        .filter(|code| !positions.iter().any(|one| one.coin == **code))
    {
        coins.push(coin(code, &rules.currency, None, &names, &prices).await?);
    }

    let now = laravel::now().timestamp().as_second();
    let money = money(&bot, &rules, &positions, &coins, now).await?;
    let mut decisions = plan::decide(&rules, &money, &coins)?;
    let lost_out = money.lost >= rules.max_loss * SCALE;
    if !bot.buying || lost_out {
        decisions
            .iter_mut()
            .filter(|one| one.action == Action::Buy)
            .for_each(|one| {
                one.action = Action::Wait;
            });
    }

    db::transaction_with_attempts(3, async |_| {
        // Writing first takes SQLite's only write lock. If another check or a person got there first, the decisions
        // are about a bot that no longer exists as it was, so they wait for the next check.
        let mut now_bot = Bot::find_or_fail(bot.id).await?;
        update!(now_bot { checked_at: Some(now) }).await?;
        now_bot.refresh().await?;
        let strategy_now = Strategy::find_or_fail(now_bot.strategy_id).await?;
        let same =
            now_bot.cash == bot.cash && now_bot.buying == bot.buying && now_bot.rules_with(&strategy_now) == rules;
        if !same || self::positions(bot.id).await? != positions {
            return Ok(());
        }

        for coin in &coins {
            if let (Some(held), Some(mut position)) = (coin.held, position(bot.id, &coin.code).await?)
                && held.peak > position.peak
            {
                update!(position { peak: held.peak }).await?;
            }
        }
        for (decision, coin) in decisions.iter().zip(&coins) {
            match decision.action {
                Action::Buy => buy(&mut now_bot, coin, decision.spend, &decision.reason, now).await?,
                Action::Sell => sell(&mut now_bot, coin, &decision.reason, now).await?,
                Action::Hold | Action::Wait => {}
            }
        }

        let holding: i64 = self::positions(bot.id)
            .await?
            .iter()
            .filter_map(|one| Some(worth(coins.iter().find(|coin| coin.code == one.coin)?, one.units)))
            .sum();
        let value = now_bot.cash + holding;
        update!(now_bot { value: value }).await?;
        if lost_out && now_bot.buying {
            update!(now_bot {
                buying: false,
                lost_out: true
            })
            .await?;
        }

        Ok(())
    })
    .await
}

async fn buy(bot: &mut Bot, coin: &Coin, spend: i64, why: &str, now: i64) -> laravel::Result<()> {
    let units = plan::buy_size(coin, spend)?.volume;
    let price = slipped(coin.ask, 1);
    let cost = in_pounds(scaled(i128::from(units) * i128::from(price)), coin.rate);
    let fee = fee(cost)?;
    let pounds = cost + fee;
    if units == 0 || pounds > bot.cash {
        return Ok(());
    }
    create!(BotPosition {
        bot_id: bot.id,
        coin: coin.code.clone(),
        currency: coin.currency.clone(),
        units: units,
        price: price,
        peak: price,
        paid: pounds,
        opened_at: now,
    })
    .await?;
    update!(bot { cash -= pounds, fees += fee }).await?;
    record(bot.id, coin, "buy", units, price, pounds, fee, why, now).await
}

async fn sell(bot: &mut Bot, coin: &Coin, why: &str, now: i64) -> laravel::Result<()> {
    let Some(position) = position(bot.id, &coin.code).await?.filter(|_| coin.open) else {
        return Ok(());
    };
    let price = slipped(coin.bid, -1);
    let units = position.units;
    let cost = in_pounds(scaled(i128::from(units) * i128::from(price)), coin.rate);
    let fee = fee(cost)?;
    let (pounds, gain) = (cost - fee, cost - fee - position.paid);
    position.delete().await?;
    update!(bot { cash += pounds, fees += fee, made += gain }).await?;
    record(bot.id, coin, "sell", units, price, pounds, fee, why, now).await
}

#[expect(clippy::too_many_arguments, reason = "each is one part of the trade")]
async fn record(
    bot_id: i64,
    coin: &Coin,
    side: &str,
    units: i64,
    price: i64,
    pounds: i64,
    fee: i64,
    why: &str,
    time: i64,
) -> laravel::Result<()> {
    create!(BotTrade {
        bot_id,
        coin: coin.code.clone(),
        side: side,
        units,
        price,
        pounds,
        fee,
        time,
        why: why,
    })
    .await?;

    Ok(())
}

/// The bot's pretend money, in the shape real money has.
async fn money(
    bot: &Bot,
    rules: &Rules,
    positions: &[BotPosition],
    coins: &[Coin],
    now: i64,
) -> laravel::Result<Money> {
    let trades = BotTrade::query()
        .filter(BotTrade::bot_id.eq(bot.id) & BotTrade::time.gt(now - 8 * DAY))
        .order_by(BotTrade::id.desc())
        .get()
        .await?;
    let in_coins: i64 = coins.iter().map(|coin| coin.worth).sum();
    let paid: i64 = positions.iter().map(|one| one.paid).sum();

    Ok(Money {
        total: bot.cash + in_coins,
        in_coins,
        free: bot.cash,
        bought_today: trades
            .iter()
            .filter(|one| one.side == "buy" && now - one.time < DAY)
            .map(|one| one.pounds)
            .sum(),
        at_work: paid,
        cap: Some(bot.capital),
        lost: -(bot.made + in_coins - paid),
        last_trade: trades.first().map(|one| now - one.time),
        last_miss: None,
        greed: match rules.greed {
            Some(_) => watcher::sentiment()
                .await
                .inspect_err(|error| tracing::warn!(%error, "No fear and greed index"))
                .ok()
                .map(|index| index.value),
            None => None,
        },
    })
}

async fn prices(
    names: &Names,
    rules: &Rules,
    positions: &[BotPosition],
) -> laravel::Result<HashMap<String, (i64, i64)>> {
    let mut wanted: Vec<(&str, &str)> = positions.iter().map(|one| (&*one.coin, &*one.currency)).collect();
    wanted.extend(rules.coins.iter().map(|code| (&**code, &*rules.currency)));

    trader::prices(names, &wanted).await
}

/// A coin as `plan.rs` sees it, with only the bot's own coins in the account.
async fn coin(
    code: &str,
    currency: &str,
    held: Option<Held>,
    names: &Names,
    prices: &HashMap<String, (i64, i64)>,
) -> laravel::Result<Coin> {
    let mut coin = trader::market_now(code, currency, names, prices).await?;
    coin.held = held.map(|held| Held {
        peak: held.peak.max(coin.bid),
        ..held
    });
    coin.free = held.map_or(0, |held| held.units);
    coin.worth = worth(&coin, coin.free);

    Ok(coin)
}

fn worth(coin: &Coin, units: i64) -> i64 {
    in_pounds(scaled(i128::from(units) * i128::from(coin.bid)), coin.rate)
}

/// A slightly worse price than the one quoted, as a real order would get.
fn slipped(price: i64, way: i128) -> i64 {
    (i128::from(price) * (10_000 + way * SLIPPAGE) / 10_000) as i64
}

fn fee(cost: i64) -> laravel::Result<i64> {
    let fee = i128::from(cost) * i128::from(pilot::settings()?.fee_bps);

    Ok(super::account::ceil(fee, 10_000) as i64)
}

async fn positions(bot: i64) -> laravel::Result<Vec<BotPosition>> {
    BotPosition::query()
        .filter(BotPosition::bot_id.eq(bot))
        .order_by(BotPosition::id)
        .get()
        .await
}

async fn position(bot: i64, coin: &str) -> laravel::Result<Option<BotPosition>> {
    BotPosition::query()
        .filter(BotPosition::bot_id.eq(bot) & BotPosition::coin.eq(coin))
        .first()
        .await
}
