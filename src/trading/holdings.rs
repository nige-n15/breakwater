//! What the bots' open trades are worth now, for showing only. Nothing here decides or trades.

use std::collections::HashMap;

use serde::Serialize;

use super::account::scaled;
use super::markets::money;
use super::plan::in_pounds;
use super::portfolio::{self, Names};
use super::{SCALE, broker, trader};
use crate::models::{BotPosition, Position};

/// Coins a bot bought and hasn't sold.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub code: String,
    pub name: String,
    /// How many of the coin.
    units: String,
    since: i64,
    /// What each cost, in the currency it was bought with.
    bought_at: String,
    /// Pounds, with the fee for buying.
    paid: f64,
    /// Pounds it would fetch now, before the fee for selling. `None` when Kraken can't be asked.
    worth: Option<f64>,
}

/// One open trade, with real money or practice money. The two are kept in tables of their own.
pub struct Open {
    coin: String,
    currency: String,
    units: i64,
    price: i64,
    paid: i64,
    since: i64,
}

impl From<&Position> for Open {
    fn from(one: &Position) -> Open {
        Open {
            coin: one.coin.clone(),
            currency: one.currency.clone(),
            units: one.units,
            price: one.price,
            paid: one.paid,
            since: one.opened_at,
        }
    }
}

impl From<&BotPosition> for Open {
    fn from(one: &BotPosition) -> Open {
        Open {
            coin: one.coin.clone(),
            currency: one.currency.clone(),
            units: one.units,
            price: one.price,
            paid: one.paid,
            since: one.opened_at,
        }
    }
}

/// Kraken's prices for some open trades, asked for once for the whole page.
pub struct Market(Option<Prices>);

struct Prices {
    names: Names,
    /// What each market pays, then what it asks.
    now: HashMap<String, (i64, i64)>,
}

impl Market {
    /// The page is still useful without them, so not reaching Kraken is no error.
    pub async fn now(open: &[Open]) -> Market {
        if open.is_empty() {
            return Market(None);
        }
        let look = async {
            let names = portfolio::names().await?;
            let wanted: Vec<(&str, &str)> = open.iter().map(|one| (&*one.coin, &*one.currency)).collect();
            let now = trader::recent_prices(&names, &wanted).await?;
            Ok::<_, laravel::Error>(Prices { names, now })
        };

        Market(
            look.await
                .inspect_err(|error| tracing::warn!(%error, "No prices for what the bots hold"))
                .ok(),
        )
    }

    pub fn holding(&self, one: &Open) -> Holding {
        let pounds = |amount: i64| amount as f64 / SCALE as f64;
        let decimals = self
            .0
            .as_ref()
            .and_then(|prices| prices.names.market(&one.coin, &one.currency))
            .map_or(2, |pair| pair.decimals);

        Holding {
            name: portfolio::friendly(&one.coin),
            units: broker::decimal(one.units),
            since: one.since,
            bought_at: money(one.price, &one.currency, decimals),
            paid: pounds(one.paid),
            worth: self.worth(one).map(pounds),
            code: one.coin.clone(),
        }
    }

    fn worth(&self, one: &Open) -> Option<i64> {
        let Prices { names, now } = self.0.as_ref()?;
        let &(bid, _) = now.get(&names.market(&one.coin, &one.currency)?.key)?;
        let rate = trader::rate(names, &one.currency, now).ok()?;

        (bid > 0).then(|| in_pounds(scaled(i128::from(one.units) * i128::from(bid)), rate))
    }
}
