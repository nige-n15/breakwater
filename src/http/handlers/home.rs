use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Control, Desk, DeskTrade, Fund, Order, Pot, Settings, Trade, User};
use crate::trading::account::SLIPPAGE;
use crate::trading::{CHECK_MINUTES, broker, kraken, pilot};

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
    max_drop: i64,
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

/// Every setting that can trigger or hold back a trade, taken from the code that uses it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Rules {
    average_days: i64,
    check_minutes: i64,
    max_loss: i64,
    fee_percent: f64,
    practice_slip_percent: f64,
    real: RealRules,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RealRules {
    size: i64,
    limit: Option<f64>,
    buy_slip_percent: f64,
    sell_slip_percent: f64,
    buys_per_day: i64,
}

#[derive(Serialize)]
struct LiveView {
    start: f64,
    value: f64,
    cash: f64,
    bitcoin: f64,
    floor: f64,
    since: i64,
    updated: i64,
    stale: bool,
    buying: bool,
    stopped: bool,
    /// Why trading halted, or why the last check failed.
    problem: Option<String>,
    halted: bool,
    trades: Vec<TradeView>,
}

/// Practice trades someone asked the assistant for.
#[derive(Serialize)]
struct DeskView {
    start: f64,
    value: f64,
    cash: f64,
    bitcoin: f64,
    since: i64,
    trades: Vec<TradeView>,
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
    let settings = Settings::current().await?;
    let (signal, market) = market(settings.average_days as usize).await?;
    let control = Control::find_or_fail(1).await?;

    Ok(inertia::render(
        "Home",
        props! {
            name => &user.name,
            live => live_view(now, &settings).await?,
            desk => desk_view().await?,
            rules => rules(&settings)?,
            canChange => !user.read_only,
            buying => control.buying,
            stopped => control.stopped,
            floor => money(settings.floor(control.fund_start)),
            updated => updated,
            stale => updated.is_some_and(|updated| now - updated > 900),
            signal => signal,
            market => market,
            pots => pots.iter().map(pot_view).collect::<Vec<_>>(),
            trades => trades.iter().map(trade_view).collect::<Vec<_>>(),
        },
    ))
}

fn rules(settings: &Settings) -> laravel::Result<Rules> {
    let percent = |hundredths: i128| hundredths as f64 / 100.0;

    Ok(Rules {
        average_days: settings.average_days,
        check_minutes: CHECK_MINUTES,
        max_loss: settings.max_loss,
        fee_percent: percent(pilot::settings()?.fee_bps.into()),
        practice_slip_percent: percent(SLIPPAGE),
        real: RealRules {
            size: settings.size,
            limit: broker::limit().ok().map(money),
            buy_slip_percent: percent(settings.buy_slip.into()),
            sell_slip_percent: percent(settings.sell_slip.into()),
            buys_per_day: settings.buys_per_day,
        },
    })
}

async fn live_view(now: i64, settings: &Settings) -> laravel::Result<Option<LiveView>> {
    let Some(fund) = Fund::find(1).await? else {
        return Ok(None);
    };
    let orders = Order::query()
        .filter(Order::filled.gt(0))
        .order_by(Order::id.desc())
        .limit(20)
        .get()
        .await?;
    let trades = orders.iter().map(|order| TradeView {
        id: order.id,
        size: settings.size,
        time: order.sent_at,
        side: if order.side == "buy" { "Buy" } else { "Sell" }.into(),
        amount: money(order.cost),
        fee: money(order.fee),
    });

    Ok(Some(LiveView {
        start: money(fund.capital),
        value: money(fund.value),
        cash: money(fund.cash),
        bitcoin: (money(fund.value) - money(fund.cash)).max(0.0),
        floor: money(settings.floor(fund.floor_from)),
        since: fund.started_at,
        updated: fund.marked_at,
        stale: now - fund.marked_at > 900,
        buying: fund.buying,
        stopped: fund.stopped,
        halted: fund.halted.is_some(),
        problem: fund.halted.or(fund.problem),
        trades: trades.collect(),
    }))
}

async fn desk_view() -> laravel::Result<Option<DeskView>> {
    let Some(desk) = Desk::find(1).await? else {
        return Ok(None);
    };
    let trades = DeskTrade::query()
        .order_by(DeskTrade::id.desc())
        .limit(20)
        .get()
        .await?;
    let trades = trades.into_iter().map(|trade| TradeView {
        id: trade.id,
        size: 100,
        time: trade.time,
        amount: money(trade.price) * money(trade.quantity),
        fee: money(trade.fee),
        side: trade.side,
    });

    Ok(Some(DeskView {
        start: money(desk.capital),
        value: money(desk.value),
        cash: money(desk.cash),
        bitcoin: money(desk.value - desk.cash),
        since: desk.started_at,
        trades: trades.collect(),
    }))
}

fn pot_view(pot: &Pot) -> PotView {
    PotView {
        size: pot.size,
        start: money(pot.capital),
        value: money(pot.value),
        cash: money(pot.cash),
        bitcoin: money(pot.value - pot.cash),
        locked: pot.locked,
        max_drop: pot.max_drop,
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
async fn market(average: usize) -> laravel::Result<(Option<Signal>, Vec<Day>)> {
    let closes = kraken::saved_closes().await?.unwrap_or_default();
    let days: Vec<Day> = closes
        .windows(average)
        .map(|window| Day {
            day: window[average - 1].0,
            close: money(window[average - 1].1),
            average: window.iter().map(|(_, close)| money(*close)).sum::<f64>() / average as f64,
        })
        .collect();
    let days = days[days.len().saturating_sub(120)..].to_vec();
    // The rule itself decides, so the page can never disagree with the pots.
    let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
    let rising = crate::trading::account::rising(&prices, average);

    Ok((days.last().cloned().map(|day| Signal { day, rising }), days))
}

fn money(amount: i64) -> f64 {
    amount as f64 / SCALE
}
