//! The real-money fund. It follows the 50-day rule tested in `docs/research/fifty-day-rule.md`.
//!
//! Every order is saved before it is sent. If its result is unclear it is looked up, never sent again.

use laravel::model::{create, update};
use laravel::{Error, db, str};

use super::account::{Quote, ceil, rising, scaled};
use super::broker::{self, Balance, Done, Found, Instruction, Placed, Ticket};
use super::{DAY, SCALE, exits, kraken, pilot, trader};
use crate::models::{Fund, Order, Settings};

/// Seconds to keep looking for an order before a person has to check.
const LOST_AFTER: i64 = 600;
/// Seconds after which a sale Kraken does not list may be tried again. Kraken refuses it after 30.
const RETRY_SALE_AFTER: i64 = 240;
/// Seconds without a check after which someone may have traded by hand.
const OUTAGE: i64 = 900;
const TICK: i128 = SCALE as i128 / 10;

/// Looks up any order in flight, checks the floor, then buys or sells if the rule asks for it.
pub async fn tick() -> laravel::Result<()> {
    if Fund::find(1).await?.is_none() {
        return Ok(());
    }
    let result = check().await;
    let problem = result.as_ref().err().map(ToString::to_string);
    let mut fund = Fund::find_or_fail(1).await?;
    update!(fund { problem: problem }).await?;

    result
}

/// Everything that must be true before real money is switched on. Never trades.
pub async fn rehearse() -> laravel::Result<()> {
    let limit = broker::limit()?;
    broker::check_key().await?;
    let quote = kraken::quote().await?;
    let cash = match Fund::find(1).await? {
        Some(fund) => fund.cash.min(limit),
        None if broker::balance().await?.free_pounds < limit => {
            return Err(Error::msg(format!(
                "Kraken has less than £{} free. Add pounds or lower LIVE_MAX_GBP",
                limit / SCALE
            )));
        }
        None => limit,
    };

    broker::rehearse(&buy(cash, quote, &Settings::current().await?)?).await
}

/// Lets the fund buy. The first call opens it with `LIVE_MAX_GBP` pounds.
pub async fn start() -> laravel::Result<()> {
    if trader::is_busy().await? {
        return Err(Error::msg("Automatic trading is in use. Stop it on the website first"));
    }
    if exits::any_waiting().await? {
        return Err(Error::msg(
            "A stop-loss or take-profit placed from the chat is still waiting. Cancel it on Kraken first",
        ));
    }
    let before = Fund::find(1).await?;
    if let Some(fund) = &before {
        if fund.halted.is_some() {
            return Err(Error::msg("Trading is halted. Run live:clear first"));
        }
        if fund.stopped
            && (sellable(fund.units, kraken::quote().await?, &Settings::current().await?)
                || in_flight().await?.is_some())
        {
            return Err(Error::msg("The fund is still selling. Try again in a few minutes"));
        }
    }
    rehearse().await?;

    let Some(before) = before else {
        return open().await;
    };
    db::transaction_with_attempts(3, async |_| {
        let mut fund = lock().await?;
        // Someone may have pressed stop, or the floor been hit, during the checks above.
        if fund.stopped != before.stopped || fund.halted != before.halted {
            return Err(Error::msg(
                "The fund changed while it was being checked. Look at it, then try again",
            ));
        }
        // After a stop, the floor counts from what is left.
        let floor_from = if fund.stopped { fund.value } else { fund.floor_from };
        update!(fund {
            buying: true,
            stopped: false,
            asked_to_stop: false,
            floor_from: floor_from
        })
        .await?;

        Ok(())
    })
    .await
}

async fn open() -> laravel::Result<()> {
    let capital = broker::limit()?;
    let now = now();
    create!(Fund {
        id: 1,
        buying: true,
        stopped: false,
        asked_to_stop: false,
        halted: None::<String>,
        problem: None::<String>,
        capital: capital,
        floor_from: capital,
        cash: capital,
        units: 0,
        fees: 0,
        value: capital,
        held: 0,
        started_at: now,
        marked_at: now,
    })
    .await?;

    Ok(())
}

pub async fn pause() -> laravel::Result<()> {
    let mut fund = started().await?;
    update!(fund { buying: false }).await?;

    Ok(())
}

/// The emergency stop. Sells everything and stays out until `live:start`.
pub async fn stop() -> laravel::Result<()> {
    let mut fund = started().await?;
    update!(fund {
        buying: false,
        stopped: true,
        asked_to_stop: true
    })
    .await?;

    // The stop is saved, so the timer finishes the sale if this attempt fails.
    if let Err(error) = tick().await {
        tracing::error!(%error, "The first sale after a stop failed. Trying again within five minutes");
    }

    Ok(())
}

/// After a person has checked Kraken: accept what Kraken shows and allow trading again.
/// Buying stays off until `live:start`.
pub async fn clear() -> laravel::Result<()> {
    if started().await?.halted.is_none() {
        return Err(Error::msg("Trading is not halted"));
    }
    if let Some(mut order) = in_flight().await? {
        match broker::find(&order.client_id).await? {
            Found::Done(done) => settle(order.id, done).await?,
            Found::Working(_) => {
                return Err(Error::msg(
                    "The last order is still open on Kraken. Cancel it there first",
                ));
            }
            Found::Missing => update!(order { state: "not_placed" }).await?,
        }
    }
    let held = broker::balance().await?.bitcoin;
    let mut fund = started().await?;
    let units = fund.units.min(held);
    update!(fund {
        halted: None::<String>,
        problem: None::<String>,
        buying: false,
        units: units,
        held: held
    })
    .await?;

    Ok(())
}

/// The owner sold the fund's Bitcoin on Kraken themselves. Without this the fund would sell
/// the same amount again, out of the owner's own Bitcoin.
pub async fn record_sale(pounds: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        let mut fund = lock().await?;
        if fund.units == 0 {
            return Err(Error::msg("The fund holds no Bitcoin"));
        }
        if in_flight().await?.is_some() {
            return Err(Error::msg(
                "An order is still being checked. Try again in a few minutes",
            ));
        }
        update!(fund {
            cash += pounds,
            value: fund.cash + pounds,
            units: 0,
            buying: false
        })
        .await?;

        Ok(())
    })
    .await
}

async fn check() -> laravel::Result<()> {
    let fund = started().await?;
    if fund.halted.is_some() {
        return Ok(());
    }
    let (before, checked) = (fund.units, fund.marked_at);
    // Read once, so a change saved halfway through waits for the next check.
    let settings = Settings::current().await?;
    let quote = kraken::quote().await?;
    // Missing history must not hold up the floor or a stop.
    let closes = kraken::daily_closes().await;
    let rising = closes.as_ref().ok().map(|closes| {
        let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
        rising(&prices, settings.average_days as usize)
    });
    let balance = broker::balance().await?;
    if let Some(order) = in_flight().await?
        && !resolve(&order, balance).await?
    {
        return Ok(());
    }

    let order = db::transaction_with_attempts(3, async |_| {
        decide(before, checked, quote, rising, balance, &settings).await
    })
    .await?;
    if let Some(order) = order {
        let ticket = Ticket {
            client_id: order.client_id.clone(),
            sent_at: order.sent_at,
            ..ticket(&order.side, order.volume, order.limit_price)
        };
        if let Placed::Refused(why) = broker::place(Instruction::Now(&ticket)).await? {
            let mut order = order;
            update!(order { state: "refused" }).await?;

            return Err(Error::msg(format!("The {} order was refused: {why}", order.side)));
        }
        resolve(&order, balance).await?;
    }

    closes.map(|_| ())
}

/// Runs inside a transaction. Saves the order to send, if there is one.
async fn decide(
    before: i64,
    checked: i64,
    quote: Quote,
    rising: Option<bool>,
    balance: Balance,
    settings: &Settings,
) -> laravel::Result<Option<Order>> {
    let mut fund = lock().await?;
    if fund.halted.is_some() || fund.units != before || in_flight().await?.is_some() {
        return Ok(None);
    }
    if balance.bitcoin < fund.units {
        halt(&mut fund, "Kraken holds less Bitcoin than this fund should have.").await?;
        return Ok(None);
    }
    // Otherwise the fund could sell the owner's Bitcoin in place of its own.
    if fund.units > 0 && now() - checked > OUTAGE && balance.bitcoin < fund.held {
        let why = "Bitcoin left the account while Breakwater was not running. If you sold the fund's, run live:record-sale. Then run live:clear.";
        halt(&mut fund, why).await?;
        return Ok(None);
    }

    let value = fund.cash + scaled(i128::from(fund.units) * i128::from(quote.bid));
    let stopped = fund.stopped || value <= settings.floor(fund.floor_from);
    if stopped && !fund.stopped {
        tracing::error!("The real-money fund hit its floor. Selling everything");
    }
    let buying = fund.buying && !stopped;
    update!(fund {
        value: value,
        held: balance.bitcoin,
        stopped: stopped,
        buying: buying
    })
    .await?;

    let holding = sellable(fund.units, quote, settings);
    let ticket = match (holding, rising) {
        (true, _) if stopped => sell(fund.units, quote, settings),
        (true, Some(false)) => sell(fund.units, quote, settings),
        (false, Some(true)) if buying && buys_today().await? < settings.buys_per_day as u64 => {
            let ticket = buy(fund.cash.min(broker::limit()?), quote, settings)?;
            if balance.free_pounds < fund.cash.min(broker::limit()?) * settings.size / 100 {
                return Err(Error::msg("Kraken does not have enough free pounds for the next buy"));
            }
            ticket
        }
        _ => return Ok(None),
    };

    create!(Order {
        client_id: ticket.client_id,
        asked: stopped && fund.asked_to_stop,
        side: ticket.side,
        state: "sent",
        volume: ticket.volume,
        limit_price: ticket.limit_price,
        held_before: balance.bitcoin,
        filled: 0,
        cost: 0,
        fee: 0,
        sent_at: now(),
    })
    .await
    .map(Some)
}

/// Whether the order in flight is finished with.
async fn resolve(order: &Order, balance: Balance) -> laravel::Result<bool> {
    let age = now() - order.sent_at;
    match broker::find(&order.client_id).await? {
        Found::Done(done) => {
            settle(order.id, done).await?;

            return Ok(true);
        }
        // Being stuck holding Bitcoin in a crash is worse than waiting for a person. Kraken lists no
        // such sale, would refuse it this late, and no Bitcoin has left the account.
        Found::Missing if order.side == "sell" && age >= RETRY_SALE_AFTER && balance.bitcoin >= order.held_before => {
            let mut order = Order::find_or_fail(order.id).await?;
            update!(order { state: "not_placed" }).await?;

            return Ok(true);
        }
        _ => {}
    }
    if age > LOST_AFTER {
        let mut fund = started().await?;
        halt(&mut fund, "Kraken has no final answer for the last order.").await?;
    }

    Ok(false)
}

/// Adds what Kraken says happened to the fund's books, once.
async fn settle(id: i64, done: Done) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        let mut fund = lock().await?;
        let mut order = Order::find_or_fail(id).await?;
        if order.state != "sent" {
            return Ok(());
        }
        let (cash, moved) = if order.side == "buy" {
            (fund.cash - done.cost - done.fee, done.filled)
        } else {
            (fund.cash + done.cost - done.fee, -done.filled)
        };
        let units = fund.units + moved;
        if done.filled > order.volume || cash < 0 || units < 0 {
            return halt(&mut fund, "Kraken's answer for the last order does not add up.").await;
        }
        // Value what is left at the price just traded, so the page is right straight away.
        let value = if done.filled > 0 {
            cash + (i128::from(units) * i128::from(done.cost) / i128::from(done.filled)) as i64
        } else {
            fund.value
        };
        update!(order {
            state: "done",
            filled: done.filled,
            cost: done.cost,
            fee: done.fee
        })
        .await?;
        update!(fund { cash: cash, units: units,
            held: order.held_before + moved,
            value: value, fees += done.fee })
        .await?;

        Ok(())
    })
    .await
}

async fn halt(fund: &mut Fund, why: &str) -> laravel::Result<()> {
    tracing::error!(why, "Real trading is halted");
    update!(fund { halted: Some(why) }).await?;

    Ok(())
}

fn buy(cash: i64, quote: Quote, settings: &Settings) -> laravel::Result<Ticket> {
    let price = ceil(
        i128::from(quote.ask) * (10_000 + i128::from(settings.buy_slip)),
        10_000 * TICK,
    ) * TICK;
    let budget = i128::from(cash) * i128::from(settings.size) / 100;
    let fee = i128::from(pilot::settings()?.fee_bps);
    let volume = (budget * 10_000 * i128::from(SCALE) / ((10_000 + fee) * price)) as i64;
    if !sellable(volume, quote, settings) {
        return Err(Error::msg("The next buy would be smaller than Kraken accepts"));
    }

    Ok(ticket("buy", volume, price as i64))
}

fn sell(units: i64, quote: Quote, settings: &Settings) -> Ticket {
    let price = i128::from(quote.bid) * (10_000 - i128::from(settings.sell_slip)) / (10_000 * TICK) * TICK;

    ticket("sell", units, price as i64)
}

fn ticket(side: &str, volume: i64, limit_price: i64) -> Ticket {
    Ticket {
        client_id: str::uuid().to_string(),
        pair: "XBTGBP".into(),
        side: side.into(),
        volume,
        limit_price,
        rate: SCALE,
        // It only buys when it holds nothing.
        at_work: 0,
        sent_at: now(),
    }
}

/// Whether Kraken would accept an order this small. Less than this is left as dust.
fn sellable(units: i64, quote: Quote, settings: &Settings) -> bool {
    let worst = i128::from(quote.bid) * (10_000 - i128::from(settings.sell_slip)) / 10_000;

    units >= quote.min_units && scaled(i128::from(units) * worst) >= quote.min_cost
}

/// Whether the fund could still trade. Only one of it and automatic trading may.
pub async fn is_busy() -> laravel::Result<bool> {
    // Kraken won't sell a few pence of Bitcoin, so that much doesn't count.
    let trading = |fund: Fund| fund.buying || fund.value - fund.cash >= SCALE;

    Ok(Fund::find(1).await?.is_some_and(trading) || in_flight().await?.is_some())
}

async fn started() -> laravel::Result<Fund> {
    Fund::find(1)
        .await?
        .ok_or_else(|| Error::msg("Real trading has not been started"))
}

/// Writing first takes SQLite's only write lock, so nothing else can change the fund or send an
/// order until the transaction ends. Call it only inside one.
async fn lock() -> laravel::Result<Fund> {
    let mut fund = started().await?;
    update!(fund { marked_at: now() }).await?;
    fund.refresh().await?;

    Ok(fund)
}

async fn in_flight() -> laravel::Result<Option<Order>> {
    Order::query().filter(Order::state.eq("sent")).first().await
}

async fn buys_today() -> laravel::Result<u64> {
    let today = now().div_euclid(DAY) * DAY;

    Order::query()
        .filter(Order::side.eq("buy") & Order::sent_at.ge(today))
        .count()
        .await
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
