//! Stop-losses and take-profits that wait on Kraken for the coins automatic trading bought, so those coins are
//! protected while this server is down. `trader.rs` still checks every reason to sell, as before.
//!
//! The danger is selling twice, because the second sale would be the owner's coins. So Kraken always has the last
//! word: nothing else may sell a coin until Kraken says its guard is gone and how much that sold.

use std::collections::HashMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{Error, db, str, task};
use serde::Serialize;

use super::account::scaled;
use super::broker::{self, Done, Exit, Found, Instruction, Leg, Placed};
use super::markets::money;
use super::plan::in_pounds;
use super::portfolio::{self, Pair};
use super::trader;
use crate::models::{Guard, Position, Rules, Trader, TraderOrder};

/// Seconds after which one Kraken doesn't list was never placed. Kraken refuses it after 30.
const LOST_AFTER: i64 = 240;
/// A stop-loss follows the price up in steps of at least this many hundredths of a percent.
const STEP: i64 = 20;

/// What came of trying to cancel one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Release {
    /// It is gone and sold nothing.
    Free,
    /// It sold first. That has been recorded.
    Sold,
    /// Kraken hasn't said, so nothing else may sell these coins yet.
    Unclear,
}

/// For the page.
#[derive(Debug, PartialEq, Serialize)]
pub struct Shown {
    pub code: String,
    pub name: String,
    /// `None` when only this website's own checks protect the coins.
    pub stop: Option<String>,
    pub take: Option<String>,
    /// Someone cancelled it on Kraken, so it isn't put back.
    pub cancelled: bool,
    /// The coins are the person's now, and it is still being cancelled.
    pub leaving: bool,
}

/// Prices that set off a sale.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Levels {
    stop: i64,
    take: Option<i64>,
}

pub async fn any_unfinished() -> laravel::Result<bool> {
    Guard::query().filter(Guard::unfinished()).exists().await
}

/// How much of a coin Kraken is holding for one.
pub(super) async fn tied_up(coin: &str) -> laravel::Result<i64> {
    let guard = Guard::of(coin).await?;

    Ok(guard
        .filter(|guard| guard.state == "waiting")
        .map_or(0, |guard| guard.volume))
}

/// Asks Kraken about every one, and records what has sold or been cancelled. True if anything has.
pub(super) async fn settle() -> laravel::Result<bool> {
    let guards = Guard::query()
        .filter(Guard::unfinished())
        .order_by(Guard::id)
        .get()
        .await?;
    if guards.is_empty() {
        return Ok(false);
    }
    let ids: Vec<&str> = guards.iter().flat_map(Guard::client_ids).collect();
    let found = broker::find_all(&ids).await?;
    let mut changed = false;
    for guard in &guards {
        changed |= record(guard, &found).await?.is_some();
    }

    Ok(changed)
}

/// Cancels any that nobody wants, or whose coins aren't automatic trading's any more. Safe to call at any time.
pub(super) async fn let_go() -> laravel::Result<()> {
    for guard in Guard::query().filter(Guard::unfinished()).get().await? {
        let unwanted = !guard.wanted || trader::position(&guard.coin).await?.is_none();
        // One that fails must not hold up the next.
        if unwanted && let Err(error) = release(&guard).await {
            tracing::warn!(%error, coin = guard.coin, "A stop-loss couldn't be cancelled yet");
        }
    }

    Ok(())
}

/// Marks one to be cancelled. `let_go` does it, and keeps trying.
pub(super) async fn unwanted(coin: &str) -> laravel::Result<()> {
    if let Some(mut guard) = Guard::of(coin).await? {
        update!(guard { wanted: false }).await?;
    }

    Ok(())
}

/// Cancels one, and finds out whether it sold first.
pub(super) async fn release(guard: &Guard) -> laravel::Result<Release> {
    let mut guard = Guard::find_or_fail(guard.id).await?;
    // Saved first, so its going is never mistaken for a person cancelling it.
    update!(guard { wanted: false }).await?;
    for seconds in [0, 1] {
        task::sleep(seconds.seconds()).await;
        // Asking twice does no harm. Its answer proves nothing, so the order itself is looked up.
        if let Err(error) = broker::cancel(&guard.stop_id).await {
            tracing::warn!(%error, coin = guard.coin, "A stop-loss couldn't be cancelled");
        }
        let found = broker::find_all(&guard.client_ids()).await?;
        if let Some(release) = record(&guard, &found).await? {
            return Ok(release);
        }
    }

    Ok(Release::Unclear)
}

/// Makes sure every coin the bots hold has one, at the price its own bot's rules ask for. Returns anything the person
/// should know about each bot.
pub(super) async fn protect(rules: &HashMap<i64, Rules>) -> laravel::Result<HashMap<i64, String>> {
    let positions = Position::query()
        .filter(Position::unguarded.eq(false))
        .order_by(Position::id)
        .get()
        .await?;
    let mut notices = HashMap::new();
    if positions.is_empty() {
        return Ok(notices);
    }
    let names = portfolio::names().await?;
    let wanted: Vec<(&str, &str)> = positions.iter().map(|one| (&*one.coin, &*one.currency)).collect();
    let prices = trader::prices(&names, &wanted).await?;

    for position in &positions {
        let Some(rules) = rules.get(&position.trader_id) else {
            continue;
        };
        let Some(pair) = names.market(&position.coin, &position.currency) else {
            continue;
        };
        let Some(&(bid, _)) = prices.get(&pair.key) else {
            continue;
        };
        let levels = levels(rules, position, pair.tick);
        // It is about to be sold anyway, at the next check.
        let due = bid <= levels.stop || levels.take.is_some_and(|take| bid >= take);
        if due || !big_enough(position.units, levels.stop, pair) {
            continue;
        }

        // One that fails must not leave the next coin without its own.
        match guard(position, pair, levels).await {
            Ok(said) => notices.extend(said.map(|said| (position.trader_id, said))),
            Err(error) => {
                notices.insert(position.trader_id, error.to_string());
            }
        }
    }

    Ok(notices)
}

/// What is waiting on Kraken now for one bot, as last known.
pub async fn shown(bot: i64) -> laravel::Result<Vec<Shown>> {
    let guards = Guard::query()
        .filter(Guard::unfinished() & Guard::trader_id.eq(bot))
        .get()
        .await?;
    let positions = Position::query()
        .filter(Position::trader_id.eq(bot))
        .order_by(Position::id)
        .get()
        .await?;
    if guards.is_empty() && positions.is_empty() {
        return Ok(Vec::new());
    }
    let names = portfolio::names().await?;
    let price = |guard: &Guard, price: i64| {
        let decimals = names
            .market(&guard.coin, &guard.currency)
            .map_or(2, |pair| pair.decimals);
        money(price, &guard.currency, decimals)
    };
    let mut shown: Vec<Shown> = positions
        .iter()
        .map(|position| {
            let guard = guards
                .iter()
                .find(|one| one.coin == position.coin && one.state == "waiting" && one.wanted);

            Shown {
                code: position.coin.clone(),
                name: portfolio::friendly(&position.coin),
                stop: guard.map(|one| price(one, one.stop_price)),
                take: guard.and_then(|one| Some(price(one, one.take_price?))),
                cancelled: position.unguarded,
                leaving: false,
            }
        })
        .collect();
    let left = guards
        .iter()
        .filter(|guard| !positions.iter().any(|one| one.coin == guard.coin));
    shown.extend(left.map(|guard| Shown {
        code: guard.coin.clone(),
        name: portfolio::friendly(&guard.coin),
        stop: Some(price(guard, guard.stop_price)),
        take: guard.take_price.map(|take| price(guard, take)),
        cancelled: false,
        leaving: true,
    }));

    Ok(shown)
}

async fn guard(position: &Position, pair: &Pair, levels: Levels) -> laravel::Result<Option<String>> {
    let Some(now) = Guard::of(&position.coin).await? else {
        return place(position, pair, levels).await;
    };
    // The next check knows more about these.
    if now.state == "sent" || !now.wanted {
        return Ok(None);
    }
    if now.volume == position.units && now.take_price.is_some() == levels.take.is_some() {
        return adjust(now, levels).await;
    }

    // Kraken can't change how many orders there are, only what each one asks for.
    match release(&now).await? {
        Release::Free => place(position, pair, levels).await,
        Release::Sold | Release::Unclear => Ok(None),
    }
}

async fn place(position: &Position, pair: &Pair, levels: Levels) -> laravel::Result<Option<String>> {
    let sent_at = laravel::now().timestamp().as_second();
    let guard = db::transaction_with_attempts(3, async |_| {
        trader::lock().await?;
        let trader = Trader::find_or_fail(position.trader_id).await?;
        let same = trader::position(&position.coin)
            .await?
            .is_some_and(|now| now.units == position.units && now.trader_id == position.trader_id && !now.unguarded);
        // An order already on its way may be selling these coins.
        let selling = trader::in_flight()
            .await?
            .is_some_and(|order| order.coin == position.coin);
        if !same || selling || trader.halted.is_some() || Guard::of(&position.coin).await?.is_some() {
            return Ok(None);
        }

        create!(Guard {
            trader_id: position.trader_id,
            coin: position.coin.clone(),
            currency: position.currency.clone(),
            volume: position.units,
            stop_id: str::uuid().to_string(),
            stop_price: levels.stop,
            take_id: levels.take.map(|_| str::uuid().to_string()),
            take_price: levels.take,
            state: "sent",
            wanted: true,
            sent_at: sent_at,
        })
        .await
        .map(Some)
    })
    .await?;
    let Some(mut guard) = guard else {
        return Ok(None);
    };

    let request = Exit {
        pair: pair.key.clone(),
        volume: guard.volume,
        legs: legs(&guard),
        sent_at,
    };
    if let Placed::Refused(why) = broker::place(Instruction::AtPrice(&request)).await? {
        tracing::warn!(coin = guard.coin, why, "Kraken refused a stop-loss");
        update!(guard { state: "refused" }).await?;
        return Ok(Some(format!(
            "Kraken didn't take a stop-loss for {}, so only this website's own checks protect it. It tries again at \
             the next one. Kraken's reason: {why}",
            portfolio::friendly(&guard.coin)
        )));
    }
    record(&guard, &broker::find_all(&guard.client_ids()).await?).await?;

    Ok(None)
}

/// Moves the prices of one that is waiting.
async fn adjust(mut guard: Guard, levels: Levels) -> laravel::Result<Option<String>> {
    let moved = i128::from(levels.stop - guard.stop_price).abs() * 10_000;
    if moved >= i128::from(guard.stop_price) * i128::from(STEP) {
        if let Err(error) = broker::move_price(&guard.stop_id, levels.stop).await {
            return Ok(Some(not_moved(&guard, &error)));
        }
        update!(guard {
            stop_price: levels.stop
        })
        .await?;
    }
    if let (Some(id), Some(take)) = (guard.take_id.clone(), levels.take)
        && guard.take_price != Some(take)
    {
        if let Err(error) = broker::move_price(&id, take).await {
            return Ok(Some(not_moved(&guard, &error)));
        }
        update!(guard { take_price: Some(take) }).await?;
    }

    Ok(None)
}

fn not_moved(guard: &Guard, error: &Error) -> String {
    tracing::warn!(%error, coin = guard.coin, "A stop-loss couldn't be moved");

    format!(
        "The stop-loss for {} on Kraken couldn't be moved to its new price. It tries again at the next check.",
        portfolio::friendly(&guard.coin)
    )
}

/// The same levels `plan.rs` sells at, except for the average, which moves every day. When selling takes more than one
/// trigger, only the stop-loss waits there, because Kraken would act on any other by itself.
fn levels(rules: &Rules, position: &Position, tick: i64) -> Levels {
    let rules = rules.selling_alone();
    let part = |price: i64, percent: i64| (i128::from(price) * i128::from(percent) / 100) as i64;
    let stop = part(position.price, 100 - rules.stop_loss);
    let trail = rules.trail.map_or(0, |trail| part(position.peak, 100 - trail));

    Levels {
        stop: stop.max(trail) / tick * tick,
        take: rules
            .take_profit
            .map(|rise| (part(position.price, 100 + rise) + tick - 1) / tick * tick),
    }
}

fn big_enough(units: i64, price: i64, pair: &Pair) -> bool {
    units >= pair.min_amount && scaled(i128::from(units) * i128::from(price)) >= pair.min_cost
}

fn legs(guard: &Guard) -> Vec<Leg> {
    let mut legs = vec![Leg {
        client_id: guard.stop_id.clone(),
        kind: "stop-loss",
        price: guard.stop_price,
    }];
    if let (Some(id), Some(price)) = (&guard.take_id, guard.take_price) {
        legs.push(Leg {
            client_id: id.clone(),
            kind: "take-profit",
            price,
        });
    }

    legs
}

/// Saves what Kraken says about one. `None` while Kraken may still sell with it.
async fn record(guard: &Guard, found: &HashMap<String, Found>) -> laravel::Result<Option<Release>> {
    let of = |id: &str| found.get(id).copied().unwrap_or(Found::Missing);
    let halves: Vec<Found> = guard.client_ids().into_iter().map(of).collect();
    let sold = |half: &Found| match half {
        Found::Working(sold) => *sold,
        Found::Done(done) => done.filled,
        Found::Missing => 0,
    };
    let missing = halves.contains(&Found::Missing);
    let working = halves.iter().any(|half| matches!(half, Found::Working(_)));
    let young = laravel::now().timestamp().as_second() - guard.sent_at < LOST_AFTER;
    if working && halves.iter().any(|half| sold(half) > 0) {
        return Err(Error::msg(format!(
            "The stop-loss for {} is selling on Kraken just now, so automatic trading is waiting",
            portfolio::friendly(&guard.coin)
        )));
    }
    if guard.state == "sent" && missing && young {
        return Ok(None);
    }
    if working {
        let mut guard = guard.clone();
        if guard.state == "sent" {
            update!(guard { state: "waiting" }).await?;
        }
        return Ok(None);
    }

    let never = guard.state == "sent" && halves.iter().all(|half| *half == Found::Missing);
    let took = guard.take_id.as_deref().is_some_and(|id| sold(&of(id)) > 0);
    let total = halves.iter().fold(
        Done {
            filled: 0,
            cost: 0,
            fee: 0,
        },
        |total, half| match half {
            Found::Done(done) => Done {
                filled: total.filled + done.filled,
                cost: total.cost + done.cost,
                fee: total.fee + done.fee,
            },
            _ => total,
        },
    );

    finish(guard, total, took, never).await.map(Some)
}

/// Closes one for good, and records its sale beside the ones `trader.rs` makes.
async fn finish(guard: &Guard, done: Done, took: bool, never: bool) -> laravel::Result<Release> {
    let rate = if done.filled > 0 {
        trader::rate_now(&guard.currency).await?
    } else {
        0
    };
    let release = if done.filled > 0 { Release::Sold } else { Release::Free };
    let adds_up = db::transaction_with_attempts(3, async |_| {
        trader::lock().await?;
        let mut guard = Guard::find_or_fail(guard.id).await?;
        let mut trader = Trader::find_or_fail(guard.trader_id).await?;
        if !["sent", "waiting"].contains(&&*guard.state) {
            return Ok(true);
        }
        let state = if never { "not_placed" } else { "done" };
        update!(guard { state: state }).await?;
        let position = trader::position(&guard.coin).await?;
        if done.filled == 0 {
            if let Some(mut position) = position.filter(|_| guard.wanted && !never) {
                update!(position { unguarded: true }).await?;
            }
            return Ok(true);
        }

        let (cost, fee) = (in_pounds(done.cost, rate), in_pounds(done.fee, rate));
        let pounds = cost - fee;
        let (id, price, what) = match (&guard.take_id, guard.take_price) {
            (Some(id), Some(price)) if took => (id, price, "take-profit"),
            _ => (&guard.stop_id, guard.stop_price, "stop-loss"),
        };
        create!(TraderOrder {
            trader_id: guard.trader_id,
            client_id: id.clone(),
            coin: guard.coin.clone(),
            currency: guard.currency.clone(),
            side: "sell",
            state: "done",
            volume: guard.volume,
            limit_price: price,
            rate: rate,
            held_before: position.as_ref().map_or(done.filled, |one| one.held),
            filled: done.filled,
            cost: done.cost,
            pounds: pounds,
            sent_at: laravel::now().timestamp().as_second(),
            why: format!("Its {what} was waiting on Kraken, and the price got there."),
            note: None::<String>,
            seen: false,
            by_kraken: true,
        })
        .await?;
        let Some(position) = position else {
            return Ok(done.filled <= guard.volume);
        };
        if done.filled > position.units {
            return Ok(false);
        }
        let held = position.held - done.filled;
        trader::close(&mut trader, position, done.filled, pounds, held).await?;

        Ok(true)
    })
    .await?;
    if !adds_up {
        trader::halt("A stop-loss on Kraken sold more than automatic trading had").await?;
    }

    Ok(release)
}
