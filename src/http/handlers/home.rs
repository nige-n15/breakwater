use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Control, Pot, Trade, User};
use crate::trading::{kraken, pilot};

const SCALE: f64 = crate::trading::SCALE as f64;

#[derive(Clone, Serialize)]
struct Day {
    day: i64,
    close: f64,
    average: f64,
}

#[derive(Serialize)]
struct Signal {
    #[serde(flatten)]
    day: Day,
    rising: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PotView {
    size: i64,
    start: f64,
    value: f64,
    cash: f64,
    bitcoin: f64,
    locked: bool,
    lock_at: f64,
    since: i64,
}

#[derive(Serialize)]
struct TradeView {
    id: i64,
    size: i64,
    time: i64,
    side: String,
    amount: f64,
    fee: f64,
}

#[laravel::auth::page(home)]
pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let pots = Pot::query().order_by(Pot::size).get().await?;
    let trades = Trade::query()
        .with(Trade::pot)
        .order_by(Trade::time.desc())
        .order_by(Trade::id)
        .limit(20)
        .get()
        .await?;
    let updated = pots.iter().map(|pot| pot.marked_at).max();
    let now = laravel::now().timestamp().as_second();
    let (signal, market) = market().await?;
    let control = Control::find_or_fail(1).await?;

    Ok(inertia::render(
        "Home",
        props! {
            name => &user.name,
            canChange => !user.read_only,
            buying => control.buying,
            stopped => control.stopped,
            floor => money(pilot::floor(control.fund_start)?),
            updated => updated,
            stale => updated.is_some_and(|updated| now - updated > 900),
            signal => signal,
            market => market,
            pots => pots.iter().map(pot_view).collect::<Vec<_>>(),
            trades => trades.iter().map(trade_view).collect::<Vec<_>>(),
        },
    ))
}

fn pot_view(pot: &Pot) -> PotView {
    PotView {
        size: pot.size,
        start: money(pot.capital),
        value: money(pot.value),
        cash: money(pot.cash),
        bitcoin: money(pot.value - pot.cash),
        locked: pot.locked,
        lock_at: money(pot.peak) * (100 - pot.max_drop) as f64 / 100.0,
        since: pot.started_at,
    }
}

fn trade_view(trade: &Trade) -> TradeView {
    TradeView {
        id: trade.id,
        size: trade.pot.size,
        time: trade.time,
        side: trade.side.clone(),
        amount: money(trade.price) * money(trade.quantity),
        fee: money(trade.fee),
    }
}

/// What the timer last fetched. Opening the page never calls Kraken.
async fn market() -> laravel::Result<(Option<Signal>, Vec<Day>)> {
    let closes = kraken::saved_closes().await?.unwrap_or_default();
    let days: Vec<Day> = closes
        .windows(50)
        .map(|window| Day {
            day: window[49].0,
            close: money(window[49].1),
            average: window.iter().map(|(_, close)| money(*close)).sum::<f64>() / 50.0,
        })
        .collect();
    let days = days[days.len().saturating_sub(120)..].to_vec();
    // The rule itself decides, so the page can never disagree with the pots.
    let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
    let rising = crate::trading::account::rising(&prices);

    Ok((days.last().cloned().map(|day| Signal { day, rising }), days))
}

fn money(amount: i64) -> f64 {
    amount as f64 / SCALE
}
