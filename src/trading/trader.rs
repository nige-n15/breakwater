//! The bots that trade real money. `plan.rs` decides from each one's settings, and this carries it out.
//!
//! They share one Kraken account, so they are checked together and take turns: every sale comes before any buy, there is
//! one buy a check at most, and an order that isn't clear halts all of them. No two have the same coin.
//!
//! It only ever sells what it bought. Every order is saved before it is sent. If its result is unclear it is
//! looked up, never sent again.

use std::collections::HashMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{Error, cache, db, str};

use super::account::{ceil, scaled};
use super::bench::Bench;
use super::broker::{self, Done, Found, Instruction, Placed, Ticket};
use super::exits::{self, Sale};
use super::guards::{self, Release};
use super::markets::{STEADY, money};
use super::past::Past;
use super::plan::{self, Action, Coin, Decision, Held, Money, Size, in_pounds};
use super::portfolio::{self, Account, Names, Snapshot};
use super::{DAY, SCALE, kraken, live, pilot};
use crate::ai::{second_look, watcher};
use crate::models::{Guard, LiveLimit, Position, Rules, Trader, TraderOrder};

/// Seconds after which the account's figures are too old to trade on.
const STALE: i64 = 120;
/// Seconds to keep looking for an order before a person has to check.
const LOST_AFTER: i64 = 600;
/// Seconds after which a sale Kraken does not list may be tried again. Kraken refuses it after 30.
const RETRY_SALE_AFTER: i64 = 240;
/// Hours a buy stays held back once the assistant has said no.
const HELD_BACK: i64 = 4;

/// Looks up any order in flight, then sells or buys if the settings ask for it.
pub async fn tick() -> laravel::Result<()> {
    if !is_busy().await? {
        return Ok(());
    }
    // Even while it is halted. Coins a person has taken over must not be sold.
    if let Err(error) = guards::let_go().await {
        tracing::warn!(%error, "A stop-loss nobody wants couldn't be cancelled");
    }
    let result = check().await;
    for mut trader in Trader::live().await? {
        let problem = match &result {
            Ok(notices) => notices.get(&trader.id).cloned(),
            // One that has never run has nothing to say.
            Err(error) => trader.started_at.map(|_| error.to_string()),
        };
        update!(trader {
            problem: problem,
            checked_at: Some(now())
        })
        .await?;
    }

    result.map(|_| ())
}

/// What the person should know about each bot's last check.
type Notices = HashMap<i64, String>;

/// Whether any of them may trade, or still has something to look after.
pub async fn is_busy() -> laravel::Result<bool> {
    Ok(Trader::live().await?.iter().any(|one| one.buying)
        || Position::query().exists().await?
        || in_flight().await?.is_some()
        || guards::any_unfinished().await?)
}

/// What a bot's next check would do under these rules. Never trades.
pub async fn outlook(id: i64, rules: &Rules) -> laravel::Result<Vec<Decision>> {
    let account = account().await?;
    let (money, coins) = look(Some(id), rules, &account, Prices::Recent).await?;

    plan::decide(rules, &money, &coins)
}

/// Past prices for the coins in these rules, to try any settings for the same coins on. Never trades.
pub async fn bench(rules: &Rules, moods: bool) -> laravel::Result<Bench> {
    let account = account().await?;
    let (money, mut coins) = look(None, rules, &account, Prices::Recent).await?;
    // When two could be bought, the first one chosen is.
    coins.sort_by_key(|coin| rules.coins.iter().position(|code| *code == coin.code));

    Bench::new(coins, moods, account.total, money.cap).await
}

/// What these rules would have done on past prices, or `None` without enough of them. Never trades.
pub async fn try_on_past(rules: &Rules) -> laravel::Result<Option<Past>> {
    bench(rules, rules.greed.is_some()).await?.replay(rules).await
}

/// Everything that must be true before a bot is switched on. Never trades.
pub async fn check_ready(id: i64) -> laravel::Result<()> {
    let trader = Trader::pick(Some(id)).await?;
    if trader.halted.is_some() {
        return Err(Error::msg("Check the last order on Kraken first."));
    }
    if live::is_busy().await? {
        return Err(Error::msg(
            "The 50-day rule is trading real money. Only one of them can run at a time.",
        ));
    }
    broker::limit()?;
    broker::check_key().await?;

    rehearse(id, &trader.rules_now().await?).await
}

/// Lets a bot buy. Whoever calls this must have checked a two-step code.
pub async fn start(id: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        lock().await?;
        let mut trader = Trader::pick(Some(id)).await?;
        if trader.halted.is_some() {
            return Err(Error::msg("Check the last order on Kraken first."));
        }
        let counted_from = if trader.lost_out {
            trader.made
        } else {
            trader.counted_from
        };
        let started_at = trader.started_at.unwrap_or_else(now);
        update!(trader {
            buying: true,
            lost_out: false,
            hands_off: false,
            counted_from: counted_from,
            started_at: Some(started_at)
        })
        .await?;
        let mut limit = LiveLimit::current().await?;
        if limit.lost_out {
            let made = LiveLimit::made().await?;
            update!(limit {
                lost_out: false,
                counted_from: made
            })
            .await?;
        }

        Ok(())
    })
    .await
}

/// Asks Kraken to check a buy of each coin without placing it.
async fn rehearse(id: i64, rules: &Rules) -> laravel::Result<()> {
    let account = account().await?;
    let (money, coins) = look(Some(id), rules, &account, Prices::Now).await?;
    let most = (rules.biggest_buy * SCALE).min(broker::limit()? - money.at_work);
    for coin in coins.iter().filter(|coin| coin.held.is_none()) {
        if !coin.open {
            return Err(Error::msg(format!(
                "Kraken has no open market for {} in {}.",
                coin.name, coin.currency
            )));
        }
        let size = plan::buy_size(coin, most)?;
        if !plan::accepted(coin, size) {
            return Err(Error::msg(format!(
                "£{} is less than Kraken accepts for {}. Raise your max order.",
                most / SCALE,
                coin.name
            )));
        }
        broker::rehearse(&ticket(coin, "buy", size, money.at_work)).await?;
    }

    Ok(())
}

/// Stops one bot buying at once, or every one of them. With `hand_over`, what they bought becomes the person's to look
/// after. Otherwise they still sell when the settings say so.
pub async fn stop(id: Option<i64>, hand_over: bool) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        lock().await?;
        for mut trader in Trader::live().await? {
            if id.is_some_and(|id| id != trader.id) {
                continue;
            }
            let hands_off = trader.hands_off || hand_over;
            update!(trader {
                buying: false,
                hands_off: hands_off
            })
            .await?;
            if hand_over {
                for position in positions(trader.id).await? {
                    guards::unwanted(&position.coin).await?;
                    position.delete().await?;
                }
            }
        }

        Ok(())
    })
    .await?;
    // Their stop-losses on Kraken go too. If one can't be cancelled now, every check tries again.
    if hand_over && let Err(error) = guards::let_go().await {
        tracing::warn!(%error, "A stop-loss couldn't be cancelled yet");
    }

    Ok(())
}

/// Deletes a bot that has nothing left to look after. The first one stays.
pub async fn retire(id: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        lock().await?;
        let mut trader = Trader::pick(Some(id)).await?;
        if id == 1 {
            return Err(Error::msg("The first bot can't be deleted. You can switch it off."));
        }
        let ordering = in_flight().await?.is_some_and(|order| order.trader_id == id);
        if trader.buying || ordering || !positions(id).await?.is_empty() {
            return Err(Error::msg(
                "Stop it completely first. It is still buying, or looking after coins it bought.",
            ));
        }
        // Its name can then be used again.
        let name = format!("{} (deleted {id})", trader.name);
        update!(trader {
            name: name,
            retired_at: Some(now()),
            next_rules: None::<Rules>,
            next_at: None::<i64>,
            strategy_id: None::<i64>,
            previous_strategy_id: None::<i64>
        })
        .await
    })
    .await
}

/// After a person has checked Kraken: accept what it shows, and stay off until someone starts each bot again.
pub async fn clear() -> laravel::Result<()> {
    if halted().await? {
        if let Some(mut order) = in_flight().await? {
            match broker::find(&order.client_id).await? {
                Found::Done(done) => settle(order.id, done).await?,
                Found::Working(_) => {
                    return Err(Error::msg(
                        "The last order is still open on Kraken. Cancel it there first.",
                    ));
                }
                Found::Missing => {
                    update!(order {
                        state: "not_placed",
                        pounds: 0
                    })
                    .await?;
                }
            }
        }
        for mut trader in Trader::live().await? {
            update!(trader {
                buying: false,
                halted: None::<String>,
                problem: None::<String>
            })
            .await?;
        }
    }
    TraderOrder::query()
        .filter(TraderOrder::seen.eq(false) & TraderOrder::state.ne("sent"))
        .update()
        .seen(true)
        .await?;

    Ok(())
}

async fn halted() -> laravel::Result<bool> {
    Ok(Trader::live().await?.iter().any(|one| one.halted.is_some()))
}

/// One check of every bot.
async fn check() -> laravel::Result<Notices> {
    if halted().await? {
        // What is waiting on Kraken can still sell, and the person needs to see it.
        guards::settle().await?;
        return Ok(Notices::new());
    }
    if live::is_busy().await? {
        return Err(Error::msg(
            "The 50-day rule is trading real money, so automatic trading is waiting",
        ));
    }
    let (account, sales) = account_and_sales().await?;
    if let Some(order) = in_flight().await?
        && !resolve(&order, amount(&account, &order.coin) + sold(&sales, &order.coin)).await?
    {
        return Ok(Notices::new());
    }
    // Figures from before the last order would make it look as if coins had gone.
    if ordered_since(&account).await? {
        return Ok(Notices::new());
    }
    let names = portfolio::names().await?;
    give_back(&account, &names, &sales).await?;

    // Read once, so a change saved halfway through waits for the next check.
    let mut rules = HashMap::new();
    for trader in Trader::live().await? {
        rules.insert(trader.id, trader.rules_now().await?);
    }
    let traded = trade(&rules, &account).await;
    // Whatever happened, the coins they have now need their stop-losses.
    let guarded = guards::protect(&rules).await;
    let mut notices = guarded?;
    notices.extend(traded?);

    Ok(notices)
}

/// Whether an order has gone since the account was read, so its figures can't be bought with.
async fn ordered_since(account: &Account) -> laravel::Result<bool> {
    let last = TraderOrder::query()
        .filter(TraderOrder::by_kraken.eq(false))
        .order_by(TraderOrder::id.desc())
        .first()
        .await?;

    Ok(last.is_some_and(|last| account.checked_at <= last.sent_at))
}

/// One bot's part of a check.
struct Turn<'a> {
    id: i64,
    rules: &'a Rules,
    money: Money,
    coins: Vec<Coin>,
}

/// Sells or buys whatever each bot's settings ask for.
async fn trade(rules: &HashMap<i64, Rules>, account: &Account) -> laravel::Result<Notices> {
    let mut notices = Notices::new();
    let mut turns = Vec::new();
    let mut blind = false;
    for trader in Trader::live().await? {
        let Some(rules) = rules.get(&trader.id) else {
            continue;
        };
        if !trader.buying && positions(trader.id).await?.is_empty() {
            continue;
        }
        // One that can't be looked at must not hold up another's stop-loss.
        match look(Some(trader.id), rules, account, Prices::Now).await {
            Ok((money, coins)) => {
                raise_peaks(&coins).await?;
                turns.push(Turn {
                    id: trader.id,
                    rules,
                    money,
                    coins,
                });
            }
            Err(error) => {
                blind = true;
                notices.insert(trader.id, error.to_string());
                laravel::report(error);
            }
        }
    }
    stop_at_limits(&turns).await?;

    let mut sold = false;
    for turn in &turns {
        let sale = sell(turn, account).await?;
        if let Some(notice) = sale.notice {
            notices.insert(turn.id, notice);
        }
        sold |= sale.tried;
        if sale.unclear {
            return Ok(notices);
        }
    }
    // What they have lost together isn't known while one can't be looked at.
    if sold || blind {
        return Ok(notices);
    }

    for turn in &turns {
        if !Trader::find_or_fail(turn.id).await?.buying {
            continue;
        }
        match buy(turn, account).await {
            Ok(notice) => notices.extend(notice.map(|notice| (turn.id, notice))),
            Err(error) => {
                notices.insert(turn.id, error.to_string());
                laravel::report(error);
            }
        }
        // The next one would be buying with money that may have gone.
        if ordered_since(account).await? {
            break;
        }
    }

    Ok(notices)
}

/// Stops buying for each bot that has lost all it may, and for every bot if they have together.
async fn stop_at_limits(turns: &[Turn<'_>]) -> laravel::Result<()> {
    for turn in turns {
        let mut trader = Trader::find_or_fail(turn.id).await?;
        if trader.buying && turn.money.lost >= turn.rules.max_loss * SCALE {
            tracing::error!(
                bot = trader.id,
                "A live bot reached its loss limit. It has stopped buying"
            );
            update!(trader {
                buying: false,
                lost_out: true
            })
            .await?;
        }
    }

    let mut limit = LiveLimit::current().await?;
    let Some(most) = limit.now() else {
        return Ok(());
    };
    let open: i64 = turns.iter().map(|turn| worth(&turn.coins)).sum();
    // Coins that can't be looked at are left out, or a missing price would look like a loss and switch everything off.
    // Nothing is bought at such a check anyway.
    let paid: i64 = Position::query()
        .get()
        .await?
        .iter()
        .filter(|one| turns.iter().any(|turn| turn.id == one.trader_id))
        .map(|one| one.paid)
        .sum();
    let lost = limit.counted_from - (LiveLimit::made().await? + open - paid);
    let mut buying = Trader::live().await?;
    buying.retain(|one| one.buying);
    if buying.is_empty() || lost < most * SCALE {
        return Ok(());
    }
    tracing::error!("The live bots reached their loss limit together. All of them have stopped buying");
    for mut trader in buying {
        update!(trader { buying: false }).await?;
    }

    update!(limit { lost_out: true }).await
}

#[derive(Default)]
struct Sold {
    /// Something should be sold, so nothing is bought.
    tried: bool,
    /// An order's result isn't known yet, so nothing else may be sent.
    unclear: bool,
    notice: Option<String>,
}

/// Sells whatever one bot's settings say to.
async fn sell(turn: &Turn<'_>, account: &Account) -> laravel::Result<Sold> {
    let Turn {
        id,
        rules,
        money,
        coins,
    } = turn;
    let decisions = plan::decide(rules, money, coins)?;
    let mut sale = Sold::default();
    for (decision, coin) in decisions.iter().zip(coins) {
        let Some(held) = coin.held.filter(|_| decision.action == Action::Sell) else {
            continue;
        };
        sale.tried = true;
        let mut coin = coin.clone();
        if let Some(guard) = Guard::of(&coin.code).await? {
            match guards::release(&guard).await {
                // They were tied up for this and nothing else.
                Ok(Release::Free) => coin.free = coin.free.max(held.units),
                Ok(Release::Sold) => continue,
                Ok(Release::Unclear) => {
                    sale.notice = Some(format!(
                        "{} should be sold, but Kraken hasn't said whether its stop-loss is cancelled. It tries again \
                         at the next check.",
                        coin.name
                    ));
                    continue;
                }
                Err(error) => {
                    sale.notice = Some(error.to_string());
                    continue;
                }
            }
        }
        let coin = &coin;
        let size = plan::sale_size(coin, held.units);
        if !plan::accepted(coin, size) {
            sale.notice = Some(format!(
                "{} should be sold, but its coins are tied up on Kraken. Cancel any order using them.",
                coin.name
            ));
            continue;
        }
        // One sale that fails must not hold up the next.
        match send(*id, rules, coin, "sell", size, money, account, &decision.reason, None).await {
            Ok(true) => {}
            Ok(false) => {
                sale.unclear = true;
                return Ok(sale);
            }
            Err(error) => sale.notice = Some(error.to_string()),
        }
    }

    Ok(sale)
}

/// Buys the first coin one bot's settings agree on. Returns anything the person should know.
async fn buy(turn: &Turn<'_>, account: &Account) -> laravel::Result<Option<String>> {
    let Turn {
        id,
        rules,
        money,
        coins,
    } = turn;
    let decisions = plan::decide(rules, money, coins)?;
    let first = |decisions: &[Decision]| decisions.iter().position(|one| one.action == Action::Buy);
    let Some(at) = first(&decisions) else {
        return Ok(None);
    };
    if !rules.second_look {
        let (decision, coin) = (&decisions[at], &coins[at]);
        let size = plan::buy_size(coin, decision.spend)?;
        send(*id, rules, coin, "buy", size, money, account, &decision.reason, None).await?;
        return Ok(None);
    }

    let opinion = match second_look::ask(&decisions[at], &coins[at], money, &recent(*id).await?).await {
        Ok(opinion) => opinion,
        Err(error) => {
            laravel::report(error);
            return Ok(Some("The assistant couldn't be asked, so nothing was bought".into()));
        }
    };
    if !opinion.go_ahead {
        cache::put(&held_back(&coins[at].code), &opinion.note, HELD_BACK.hours()).await?;
        return Ok(None);
    }
    // That took a while, so the price has to pass again.
    let (money, coins) = look(Some(*id), rules, account, Prices::Now).await?;
    let decisions = plan::decide(rules, &money, &coins)?;
    if first(&decisions) == Some(at) {
        let (decision, coin) = (&decisions[at], &coins[at]);
        let size = plan::buy_size(coin, decision.spend)?;
        let note = Some(opinion.note);
        send(*id, rules, coin, "buy", size, &money, account, &decision.reason, note).await?;
    }

    Ok(None)
}

/// Pounds the open trades would fetch now, before the fee.
fn worth(coins: &[Coin]) -> i64 {
    coins
        .iter()
        .filter_map(|coin| {
            Some(in_pounds(
                scaled(i128::from(coin.held?.units) * i128::from(coin.bid)),
                coin.rate,
            ))
        })
        .sum()
}

#[derive(Clone, Copy, PartialEq)]
enum Prices {
    /// Straight from Kraken, for trading on.
    Now,
    /// Up to a few seconds old, for showing.
    Recent,
}

/// Everything a decision needs: the chosen coins, and any other the bot still has an open trade in. Without a bot, it
/// is as if one had just been made.
async fn look(
    bot: Option<i64>,
    rules: &Rules,
    account: &Account,
    prices: Prices,
) -> laravel::Result<(Money, Vec<Coin>)> {
    let names = portfolio::names().await?;
    let every = Position::query().order_by(Position::id).get().await?;
    let positions: Vec<&Position> = every.iter().filter(|one| Some(one.trader_id) == bot).collect();
    let mut wanted: Vec<(&str, &str)> = positions.iter().map(|one| (&*one.coin, &*one.currency)).collect();
    for coin in &rules.coins {
        if !positions.iter().any(|one| one.coin == *coin) {
            wanted.push((coin, &rules.currency));
        }
    }

    let prices = match prices {
        Prices::Now => self::prices(&names, &wanted).await?,
        Prices::Recent => recent_prices(&names, &wanted).await?,
    };

    let mut coins = Vec::new();
    for (code, currency) in wanted {
        let position = positions.iter().copied().find(|one| one.coin == code);
        let coin = coin(code, currency, position, account, &names, &prices).await?;
        if position.is_some() && coin.bid == 0 {
            return Err(Error::msg(format!("Kraken has no price for {}", coin.name)));
        }
        coins.push(coin);
    }

    let paid: i64 = positions.iter().map(|one| one.paid).sum();
    let rate = rate(&names, &rules.currency, &prices)?;
    let greed = match rules.greed {
        Some(_) => watcher::sentiment()
            .await
            .inspect_err(|error| tracing::warn!(%error, "No fear and greed index"))
            .ok()
            .map(|index| index.value),
        None => None,
    };
    let (lost, orders) = match bot {
        Some(id) => {
            let trader = Trader::find_or_fail(id).await?;
            let lost = trader.counted_from - (trader.made + worth(&coins) - paid);
            (lost, recent(id).await?)
        }
        None => (0, Vec::new()),
    };
    let ago = |order: Option<&TraderOrder>| order.map(|order| now() - order.sent_at);

    Ok((
        Money {
            total: account.total,
            in_coins: account
                .assets
                .iter()
                .filter(|asset| !STEADY.contains(&asset.code.as_str()))
                .filter_map(|asset| asset.value)
                .sum(),
            free: in_pounds(free(account, &rules.currency), rate),
            bought_today: orders
                .iter()
                .filter(|order| order.side == "buy" && now() - order.sent_at < DAY)
                .map(|order| order.pounds)
                .sum(),
            // The server's limit is for all of them together.
            at_work: every.iter().map(|one| one.paid).sum(),
            cap: broker::limit().ok(),
            lost,
            last_trade: ago(orders.iter().find(|order| order.filled > 0 || order.state == "sent")),
            last_miss: ago(orders.iter().find(|order| order.side == "buy" && order.filled == 0)),
            greed,
        },
        coins,
    ))
}

/// Kraken's prices for some coins, and the exchange rates to turn them into pounds.
pub(super) async fn prices(names: &Names, wanted: &[(&str, &str)]) -> laravel::Result<HashMap<String, (i64, i64)>> {
    kraken::prices(&pairs(names, wanted)).await
}

/// The same, up to a few seconds old. For showing, never for trading on.
pub(super) async fn recent_prices(
    names: &Names,
    wanted: &[(&str, &str)],
) -> laravel::Result<HashMap<String, (i64, i64)>> {
    let key = format!("trader:prices:{}", pairs(names, wanted).join(","));

    cache::remember(&key, 10.seconds(), async || prices(names, wanted).await).await
}

fn pairs(names: &Names, wanted: &[(&str, &str)]) -> Vec<String> {
    let mut pairs: Vec<String> = wanted
        .iter()
        .filter_map(|(coin, currency)| names.market(coin, currency))
        .chain(
            ["USD", "EUR"]
                .into_iter()
                .filter_map(|currency| exchange(names, currency))
                .map(|(pair, _)| pair),
        )
        .map(|pair| pair.key.clone())
        .collect();
    pairs.sort_unstable();
    pairs.dedup();

    pairs
}

async fn coin(
    code: &str,
    currency: &str,
    position: Option<&Position>,
    account: &Account,
    names: &Names,
    prices: &HashMap<String, (i64, i64)>,
) -> laravel::Result<Coin> {
    let market = market_now(code, currency, names, prices).await?;

    Ok(Coin {
        worth: account
            .assets
            .iter()
            .find(|asset| asset.code == code)
            .and_then(|asset| asset.value)
            .unwrap_or_default(),
        free: free(account, code),
        held: position.map(|one| Held {
            units: one.units,
            price: one.price,
            peak: one.peak.max(market.bid),
        }),
        held_back: cache::get(&held_back(code)).await?,
        ..market
    })
}

/// A coin's market, with none of it owned. Practice bots start from the same one.
pub(super) async fn market_now(
    code: &str,
    currency: &str,
    names: &Names,
    prices: &HashMap<String, (i64, i64)>,
) -> laravel::Result<Coin> {
    let pair = names.market(code, currency);
    let price = pair.and_then(|pair| prices.get(&pair.key)).copied();
    let closes = match pair {
        // Missing history must not hold up a stop-loss.
        Some(pair) => kraken::history(&pair.key)
            .await
            .inspect_err(|error| tracing::warn!(%error, code, "No daily prices"))
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let (bid, ask) = price.unwrap_or_default();

    Ok(Coin {
        code: code.to_owned(),
        name: portfolio::friendly(code),
        currency: currency.to_owned(),
        pair: pair.map(|pair| pair.key.clone()).unwrap_or_default(),
        open: price.is_some() && pair.is_some_and(|pair| pair.open),
        decimals: pair.map_or(2, |pair| pair.decimals),
        lot_decimals: pair.map_or(8, |pair| pair.lot_decimals),
        min_units: pair.map_or(0, |pair| pair.min_amount),
        min_cost: pair.map_or(0, |pair| pair.min_cost),
        bid,
        ask,
        rate: rate(names, currency, prices)?,
        closes: closes.into_iter().map(|(_, close, _)| close).collect(),
        worth: 0,
        free: 0,
        held: None,
        held_back: None,
    })
}

/// The market that says what a currency is worth in pounds, and whether it is the other way up.
fn exchange<'a>(names: &'a Names, currency: &str) -> Option<(&'a portfolio::Pair, bool)> {
    names
        .market(currency, "GBP")
        .map(|pair| (pair, false))
        .or_else(|| Some((names.market("GBP", currency)?, true)))
}

/// Pounds for one of a currency now.
pub(super) async fn rate_now(currency: &str) -> laravel::Result<i64> {
    if currency == "GBP" {
        return Ok(SCALE);
    }
    let names = portfolio::names().await?;

    rate(&names, currency, &prices(&names, &[]).await?)
}

/// Pounds for one of a currency. Rounded up, so a limit in pounds is never passed.
pub(super) fn rate(names: &Names, currency: &str, prices: &HashMap<String, (i64, i64)>) -> laravel::Result<i64> {
    if currency == "GBP" {
        return Ok(SCALE);
    }

    exchange(names, currency)
        .and_then(|(pair, upside_down)| {
            let &(bid, ask) = prices.get(&pair.key)?;
            Some(if upside_down {
                ceil(i128::from(SCALE) * i128::from(SCALE), i128::from(bid)) as i64
            } else {
                ask
            })
        })
        .ok_or_else(|| Error::msg(format!("There is no exchange rate for {currency}")))
}

/// Saves an order, sends it and looks up what happened. False if that isn't known yet.
#[expect(clippy::too_many_arguments, reason = "each is one part of the order")]
async fn send(
    id: i64,
    rules: &Rules,
    coin: &Coin,
    side: &str,
    size: Size,
    money: &Money,
    account: &Account,
    why: &str,
    note: Option<String>,
) -> laravel::Result<bool> {
    let ticket = ticket(coin, side, size, money.at_work);
    let spend = if side == "buy" { most_spent(&ticket)? } else { 0 };
    let order = db::transaction_with_attempts(3, async |_| {
        lock().await?;
        let trader = Trader::pick(Some(id)).await?;
        let held = position(&coin.code).await?.map(|one| one.units);
        let changed = held != coin.held.map(|held| held.units) || trader.halted.is_some();
        if changed || in_flight().await?.is_some() || live::is_busy().await? {
            return Ok(None);
        }
        // Another check may have put a stop-loss back since this one cancelled it. Kraken is holding the coins for
        // that, so this sale would take the owner's instead.
        if side == "sell" && Guard::of(&coin.code).await?.is_some() {
            return Ok(None);
        }
        // Someone may have pressed stop, or saved other limits, since the decision was made.
        if side == "buy" && (!trader.buying || trader.rules_now().await? != *rules) {
            return Ok(None);
        }
        // Another check, or another bot, may have spent this money already. And a coin is only ever one bot's.
        if side == "buy"
            && (ordered_since(account).await?
                || Trader::taken(Some(id))
                    .await?
                    .iter()
                    .any(|(taken, _)| *taken == coin.code))
        {
            return Ok(None);
        }

        create!(TraderOrder {
            trader_id: id,
            client_id: ticket.client_id.clone(),
            coin: coin.code.clone(),
            currency: coin.currency.clone(),
            side: side,
            state: "sent",
            volume: size.volume,
            limit_price: size.limit_price,
            rate: coin.rate,
            held_before: amount(account, &coin.code),
            filled: 0,
            cost: 0,
            pounds: spend,
            sent_at: ticket.sent_at,
            why: why,
            note: note.clone(),
            seen: false,
        })
        .await
        .map(Some)
    })
    .await?;
    let Some(mut order) = order else {
        return Ok(false);
    };

    if let Placed::Refused(why) = broker::place(Instruction::Now(&ticket)).await? {
        update!(order {
            state: "refused",
            pounds: 0,
            seen: true
        })
        .await?;
        return Err(Error::msg(format!("Kraken refused to {side} {}: {why}", coin.name)));
    }

    resolve(&order, order.held_before).await
}

/// Whether the order in flight is finished with. `held` is how much of the coin the account has now.
async fn resolve(order: &TraderOrder, held: i64) -> laravel::Result<bool> {
    let age = now() - order.sent_at;
    match broker::find(&order.client_id).await? {
        Found::Done(done) => {
            settle(order.id, done).await?;

            return Ok(true);
        }
        // Being stuck holding coins in a crash is worse than waiting for a person. Kraken lists no such sale,
        // would refuse it this late, and no coins have left the account.
        Found::Missing if order.side == "sell" && age >= RETRY_SALE_AFTER && held >= order.held_before => {
            let mut order = TraderOrder::find_or_fail(order.id).await?;
            update!(order {
                state: "not_placed",
                seen: true
            })
            .await?;

            return Ok(true);
        }
        _ => {}
    }
    if age > LOST_AFTER {
        halt("Kraken has no final answer for the last order").await?;
    }

    Ok(false)
}

/// Records what Kraken says happened, once.
async fn settle(id: i64, done: Done) -> laravel::Result<()> {
    let settled = db::transaction_with_attempts(3, async |_| {
        lock().await?;
        let mut order = TraderOrder::find_or_fail(id).await?;
        let mut trader = Trader::find_or_fail(order.trader_id).await?;
        if order.state != "sent" {
            return Ok(true);
        }
        let buying = order.side == "buy";
        let position = position(&order.coin).await?;
        let too_much = position.as_ref().is_some_and(|one| !buying && done.filled > one.units);
        if done.filled > order.volume || too_much {
            return Ok(false);
        }

        let (cost, fee) = (in_pounds(done.cost, order.rate), in_pounds(done.fee, order.rate));
        let pounds = if buying { cost + fee } else { cost - fee };
        update!(order {
            state: "done",
            filled: done.filled,
            cost: done.cost,
            pounds: pounds,
            seen: done.filled == 0
        })
        .await?;
        if done.filled == 0 {
            return Ok(true);
        }

        if buying {
            // After a person has taken over, what this bought is theirs too.
            if !trader.hands_off {
                let price = (i128::from(done.cost) * i128::from(SCALE) / i128::from(done.filled)) as i64;
                create!(Position {
                    trader_id: trader.id,
                    coin: order.coin,
                    currency: order.currency,
                    units: done.filled,
                    price: price,
                    peak: price,
                    paid: pounds,
                    held: order.held_before + done.filled,
                    opened_at: order.sent_at,
                })
                .await?;
            }
        } else if let Some(position) = position {
            let held = order.held_before - done.filled;
            close(&mut trader, position, done.filled, pounds, held).await?;
        }

        Ok(true)
    })
    .await?;
    if !settled {
        halt("Kraken's answer for the last order does not add up").await?;
    }

    Ok(())
}

/// Takes what has sold out of a trade, and counts what it made. `held` is how much of the coin the account has left.
pub(super) async fn close(
    trader: &mut Trader,
    mut position: Position,
    filled: i64,
    pounds: i64,
    held: i64,
) -> laravel::Result<()> {
    let share = (i128::from(position.paid) * i128::from(filled) / i128::from(position.units)) as i64;
    update!(trader { made += pounds - share }).await?;
    if filled == position.units {
        position.delete().await?;
    } else {
        update!(position {
            units -= filled,
            paid -= share,
            held: held
        })
        .await?;
    }

    Ok(())
}

/// Coins that have left the account were sold or moved by the owner, so they count as the ones bought here. It
/// must never sell the owner's own in their place. What is too small to sell is left to the owner too.
///
/// What a stop-loss or take-profit placed from the chat sold is known to be the owner's, so that doesn't count. Nor
/// can coins have gone that Kraken is holding for a stop-loss of its own.
async fn give_back(account: &Account, names: &Names, sales: &[Sale]) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        lock().await?;
        for mut position in Position::query().get().await? {
            let mut held = amount(account, &position.coin);
            let sold = sold(sales, &position.coin);
            if sold > 0 {
                // In case Kraken's balance hasn't caught up with the sale yet.
                held = held.min(position.held - sold);
            }
            let could_go = (position.units - guards::tied_up(&position.coin).await?).max(0);
            let units = position.units - (position.held - sold - held).clamp(0, could_go);
            let least = names
                .market(&position.coin, &position.currency)
                .map_or(0, |pair| pair.min_amount);
            if units == 0 || units < least {
                tracing::warn!(coin = position.coin, "Its coins have gone, so this trade is closed");
                guards::unwanted(&position.coin).await?;
                position.delete().await?;
                continue;
            }
            let paid = (i128::from(position.paid) * i128::from(units) / i128::from(position.units)) as i64;
            update!(position {
                units: units,
                paid: paid,
                held: held
            })
            .await?;
        }

        exits::count(sales).await
    })
    .await
}

fn sold(sales: &[Sale], coin: &str) -> i64 {
    sales.iter().filter(|sale| sale.coin == coin).map(|sale| sale.new).sum()
}

async fn raise_peaks(coins: &[Coin]) -> laravel::Result<()> {
    for coin in coins.iter().filter(|coin| coin.held.is_some()) {
        if let Some(mut position) = position(&coin.code).await?
            && position.peak < coin.bid
        {
            update!(position { peak: coin.bid }).await?;
        }
    }

    Ok(())
}

pub(super) async fn halt(why: &str) -> laravel::Result<()> {
    tracing::error!(why, "Automatic trading is halted");
    // They share one account, so none may trade on figures that may be wrong.
    for mut trader in Trader::live().await? {
        update!(trader { halted: Some(why) }).await?;
    }

    Ok(())
}

fn ticket(coin: &Coin, side: &str, size: Size, at_work: i64) -> Ticket {
    Ticket {
        client_id: str::uuid().to_string(),
        // Kraken takes either of its names for a market.
        pair: coin.pair.clone(),
        side: side.into(),
        volume: size.volume,
        limit_price: size.limit_price,
        rate: coin.rate,
        at_work,
        sent_at: now(),
    }
}

/// Pounds a buy could cost at its worst price, fee included.
fn most_spent(ticket: &Ticket) -> laravel::Result<i64> {
    let cost = scaled(i128::from(ticket.volume) * i128::from(ticket.limit_price));
    let fee = ceil(i128::from(cost) * i128::from(pilot::settings()?.fee_bps), 10_000) as i64;

    Ok(in_pounds(cost + fee, ticket.rate))
}

/// The account, unless its figures are too old to trade on.
pub(super) async fn account() -> laravel::Result<Account> {
    usable(portfolio::latest().await?)
}

/// The account, and what stop-losses and take-profits placed from the chat have sold since the last check. Both
/// must show the same moment, or such a sale would look like coins bought here going missing.
async fn account_and_sales() -> laravel::Result<(Account, Vec<Sale>)> {
    let mut account = account().await?;
    let mut sales = Vec::new();
    for _ in 0..3 {
        let sold = guards::settle().await?;
        let now = exits::new_sales().await?;
        if !sold && now == sales {
            return Ok((account, sales));
        }
        sales = now;
        account = usable(portfolio::newest().await?)?;
    }

    Err(Error::msg(
        "A stop-loss or take-profit is selling just now, so automatic trading is waiting",
    ))
}

fn usable(snapshot: Option<Snapshot>) -> laravel::Result<Account> {
    let snapshot = snapshot.ok_or_else(|| Error::msg("No Kraken key is set on the server"))?;
    let problem = snapshot
        .problem
        .map_or_else(String::new, |problem| format!(": {problem}"));

    snapshot
        .account
        .filter(|account| now() - account.checked_at <= STALE)
        .ok_or_else(|| Error::msg(format!("Your Kraken account couldn't be read{problem}")))
}

fn amount(account: &Account, code: &str) -> i64 {
    let asset = account.assets.iter().find(|asset| asset.code == code);

    asset.map_or(0, |asset| asset.amount)
}

pub(super) fn free(account: &Account, code: &str) -> i64 {
    let asset = account.assets.iter().find(|asset| asset.code == code);

    asset.map_or(0, |asset| (asset.amount - asset.in_orders - asset.locked).max(0))
}

/// One bot's newest orders first. Enough to cover the longest wait.
async fn recent(id: i64) -> laravel::Result<Vec<TraderOrder>> {
    TraderOrder::query()
        .filter(TraderOrder::trader_id.eq(id))
        .order_by(TraderOrder::id.desc())
        .limit(200)
        .get()
        .await
}

async fn positions(id: i64) -> laravel::Result<Vec<Position>> {
    Position::query()
        .filter(Position::trader_id.eq(id))
        .order_by(Position::id)
        .get()
        .await
}

/// Whichever bot has it.
pub(super) async fn position(coin: &str) -> laravel::Result<Option<Position>> {
    Position::query().filter(Position::coin.eq(coin)).first().await
}

pub(super) async fn in_flight() -> laravel::Result<Option<TraderOrder>> {
    TraderOrder::query().filter(TraderOrder::state.eq("sent")).first().await
}

/// Writing first takes SQLite's only write lock, so nothing else can change a trade or send an order until the
/// transaction ends. Call it only inside one.
pub(super) async fn lock() -> laravel::Result<()> {
    db::query!("UPDATE traders SET buying = buying").update().await?;

    Ok(())
}

fn held_back(coin: &str) -> String {
    format!("trader:held-back:{coin}")
}

/// A closed or open trade in words, for the assistant's second look.
pub fn describe(order: &TraderOrder) -> String {
    let did = if order.side == "buy" { "Bought" } else { "Sold" };

    format!(
        "{did} {} of {}, {} hours ago. {}",
        money(order.pounds, "GBP", 2),
        portfolio::friendly(&order.coin),
        (now() - order.sent_at) / 3_600,
        order.why
    )
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
