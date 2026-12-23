use laravel::model::{create, update};
use laravel::{Error, db};

use super::account::{Account, Outcome, Quote, Rules, Side, rising};
use super::{SCALE, kraken};
use crate::config::Pilot;
use crate::models::{Control, Mark, Pot, Trade};

/// Values every pot and applies the daily rule once per UTC day.
///
/// BTC/USD decides because it is the busier market. Fills are simulated at BTC/GBP prices.
pub async fn tick() -> laravel::Result<()> {
    if !Control::find_or_fail(1).await?.buying && !Pot::query().exists().await? {
        return Ok(());
    }

    // Fetch before opening the transaction. Any failure leaves the pots untouched until the next tick.
    let closes: Vec<i64> = kraken::daily_closes()
        .await?
        .into_iter()
        .map(|(_, close)| close)
        .collect();
    let quote = kraken::quote().await?;
    let now = laravel::now().timestamp().as_second();
    if !(0..=90).contains(&(now - quote.time)) {
        return Err(Error::msg("Kraken's price is out of date"));
    }
    let rising = rising(&closes);

    db::transaction_with_attempts(3, async |_| {
        // Writing first takes SQLite's only write lock, so two ticks can never trade at once.
        let mut control = Control::find_or_fail(1).await?;
        update!(control { ticked_at: now }).await?;
        control.refresh().await?;

        if control.buying && !control.stopped {
            open_missing_pots(now).await?;
        }
        control.refresh().await?;
        let pots = Pot::query().order_by(Pot::size).get().await?;
        let total = pots.iter().map(|pot| account(pot).value(quote.bid)).sum::<i64>();
        if !pots.is_empty() && !control.stopped && total <= floor(control.fund_start)? {
            tracing::error!("The fund hit its floor. Selling everything");
            update!(control { stopped: true }).await?;
        }
        for pot in pots {
            step(pot, quote, rising, &control, now).await?;
        }

        Ok(())
    })
    .await
}

/// The value at which every pot is sold.
pub fn floor(fund_start: i64) -> laravel::Result<i64> {
    Ok((i128::from(fund_start) * i128::from(100 - settings()?.max_loss) / 100) as i64)
}

/// Lets the fund buy again after its floor. The floor then counts from today's value.
pub async fn restart() -> laravel::Result<()> {
    let mut control = Control::find_or_fail(1).await?;
    if !control.stopped {
        return Err(Error::msg("The fund has not hit its floor"));
    }
    let total = Pot::all().await?.iter().map(|pot| pot.value).sum::<i64>();
    update!(control {
        stopped: false,
        fund_start: total
    })
    .await?;

    Ok(())
}

/// Lets a pot buy again. Its drop limit then counts from today's value.
pub async fn unlock(size: i64) -> laravel::Result<()> {
    let mut pot = Pot::query()
        .filter(Pot::size.eq(size) & Pot::locked.eq(true))
        .first()
        .await?
        .ok_or_else(|| Error::msg(format!("The {size}% pot is not locked")))?;
    let value = pot.value;
    update!(pot {
        locked: false,
        peak: value
    })
    .await?;

    Ok(())
}

async fn step(mut pot: Pot, quote: Quote, rising: bool, control: &Control, now: i64) -> laravel::Result<()> {
    let today = kraken::today();
    let due = pot.decided_day.is_none_or(|day| day < today);
    let rules = Rules {
        size: pot.size,
        max_drop: pot.max_drop,
        fee_bps: settings()?.fee_bps,
        buying: control.buying,
    };
    let mut account = account(&pot);
    // At the floor, sell at once and keep out of the market whatever the rule says.
    let signal = if control.stopped {
        Some(false)
    } else {
        due.then_some(rising)
    };
    let outcome = account.step(quote, rules, signal);

    if let Outcome::Filled(fill) = outcome {
        create!(Trade {
            pot_id: pot.id,
            time: now,
            side: match fill.side {
                Side::Buy => "Buy",
                Side::Sell => "Sell",
            },
            price: fill.price,
            quantity: fill.quantity,
            fee: fill.fee,
            cash: account.cash,
            units: account.units,
        })
        .await?;
    }
    if account.locked && !pot.locked {
        tracing::warn!(
            size = pot.size,
            "Pot reached its drop limit and will not buy until unlocked"
        );
    }

    let value = account.value(quote.bid);
    let hour = now.div_euclid(3600) * 3600;
    Mark::update_or_create(
        Mark::pot_id.eq(pot.id) & Mark::hour.eq(hour),
        create!(Mark {
            pot_id: pot.id,
            hour,
            value
        }),
    )
    .await?;

    // A paused buy stays due, so resuming later the same day still acts on it.
    let decided_day = if due && outcome != Outcome::Paused {
        Some(today)
    } else {
        pot.decided_day
    };
    update!(pot {
        cash: account.cash,
        units: account.units,
        fees: account.fees,
        peak: account.peak,
        locked: account.locked,
        value: value,
        decided_day: decided_day,
        marked_at: now,
    })
    .await?;

    Ok(())
}

fn account(pot: &Pot) -> Account {
    Account {
        cash: pot.cash,
        units: pot.units,
        fees: pot.fees,
        peak: pot.peak,
        locked: pot.locked,
    }
}

async fn open_missing_pots(now: i64) -> laravel::Result<()> {
    let settings = settings()?;
    let capital = settings.capital * SCALE;
    for (size, max_drop) in sizes(&settings.pots)? {
        if Pot::query().filter(Pot::size.eq(size)).exists().await? {
            continue;
        }
        create!(Pot {
            size,
            max_drop,
            capital,
            cash: capital,
            units: 0,
            fees: 0,
            peak: capital,
            value: capital,
            locked: false,
            decided_day: None::<i64>,
            started_at: now,
            marked_at: now,
        })
        .await?;
        let mut control = Control::find_or_fail(1).await?;
        update!(control { fund_start += capital }).await?;
    }

    Ok(())
}

fn settings() -> laravel::Result<Pilot> {
    let settings = laravel::config().section::<Pilot>().clone();
    if !(10..=1_000_000).contains(&settings.capital)
        || !(0..=1_000).contains(&settings.fee_bps)
        || !(1..=99).contains(&settings.max_loss)
    {
        return Err(Error::msg(
            "PILOT_CAPITAL must be 10 to 1000000, PILOT_FEE_BPS 0 to 1000 and FUND_MAX_LOSS 1 to 99",
        ));
    }

    Ok(settings)
}

fn sizes(pots: &str) -> laravel::Result<Vec<(i64, i64)>> {
    let percent = |text: &str| text.trim().parse().ok().filter(|n| (1..=100).contains(n));

    pots.split(',')
        .map(|pot| {
            let (size, drop) = pot.split_once(':')?;
            Some((percent(size)?, percent(drop)?))
        })
        .collect::<Option<_>>()
        .ok_or_else(|| Error::msg("PILOT_POTS must look like 25:35,55:50"))
}

#[cfg(test)]
mod tests {
    use super::sizes;

    #[test]
    fn reads_pot_sizes_and_refuses_bad_ones() {
        assert_eq!(sizes("25:35, 55:50").unwrap(), [(25, 35), (55, 50)]);
        for bad in ["", "25", "0:35", "25:101", "-5:10", "25:35,"] {
            assert!(sizes(bad).is_err(), "{bad}");
        }
    }
}
