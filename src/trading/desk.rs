//! Practice trades a person asks for. Filled exactly like the pots' trades, in a separate account.

use laravel::db;
use laravel::model::{create, update};

use super::account::{Account, Fill, Quote, Rules, Side};
use super::{SCALE, kraken, pilot};
use crate::models::{Desk, DeskTrade};

/// Buys Bitcoin with `pounds` of practice money, fee included.
pub async fn buy(pounds: i64) -> laravel::Result<DeskTrade> {
    trade(|account, quote, rules| {
        let budget = i128::from(pounds) * i128::from(SCALE);
        if pounds < 1 || budget > i128::from(account.cash) {
            return Err(laravel::abort_with(
                422,
                format!("There is only £{} of practice cash to spend", account.cash / SCALE),
            ));
        }

        Ok(account.spend(quote, rules, budget))
    })
    .await
}

/// Sells all the Bitcoin in the practice account.
pub async fn sell() -> laravel::Result<DeskTrade> {
    trade(|account, quote, rules| {
        if account.units == 0 {
            return Err(laravel::abort_with(422, "The practice account holds no Bitcoin"));
        }

        Ok(account.sell(quote, rules))
    })
    .await
}

/// Values the account at the latest price.
pub async fn mark(bid: i64, now: i64) -> laravel::Result<()> {
    if let Some(mut desk) = Desk::find(1).await? {
        let value = account(&desk).value(bid);
        update!(desk {
            value: value,
            marked_at: now
        })
        .await?;
    }

    Ok(())
}

async fn trade(
    act: impl Fn(&mut Account, Quote, Rules) -> laravel::Result<Option<Fill>> + Send + Sync,
) -> laravel::Result<DeskTrade> {
    let quote = kraken::quote().await.map_err(|error| {
        laravel::report(error);
        laravel::abort_with(424, "Kraken's price couldn't be fetched, so nothing was traded")
    })?;
    let now = laravel::now().timestamp().as_second();
    let settings = pilot::settings()?;
    let rules = Rules {
        size: 100,
        max_drop: 100,
        fee_bps: settings.fee_bps,
        buying: true,
    };

    db::transaction_with_attempts(3, async |_| {
        // Writing first takes SQLite's only write lock, so two trades can never spend the same cash.
        let mut desk = open(settings.capital * SCALE, now).await?;
        update!(desk { marked_at: now }).await?;
        desk.refresh().await?;

        let mut account = account(&desk);
        let Some(fill) = act(&mut account, quote, rules)? else {
            return Err(laravel::abort_with(422, "That is smaller than Kraken accepts"));
        };
        let value = account.value(quote.bid);
        update!(desk {
            cash: account.cash,
            units: account.units,
            fees: account.fees,
            value: value,
        })
        .await?;

        create!(DeskTrade {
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
        .await
    })
    .await
}

async fn open(capital: i64, now: i64) -> laravel::Result<Desk> {
    match Desk::find(1).await? {
        Some(desk) => Ok(desk),
        None => {
            create!(Desk {
                id: 1,
                capital: capital,
                cash: capital,
                units: 0,
                fees: 0,
                value: capital,
                started_at: now,
                marked_at: now,
            })
            .await
        }
    }
}

fn account(desk: &Desk) -> Account {
    Account {
        cash: desk.cash,
        units: desk.units,
        fees: desk.fees,
        peak: desk.value,
        locked: false,
    }
}
