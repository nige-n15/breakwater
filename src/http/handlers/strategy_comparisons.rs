//! What each strategy would have done on past prices, with the same coins and amounts.

use laravel::prelude::*;
use serde::Serialize;

use super::past_prices::unavailable;
use crate::models::{Strategy, Trader};
use crate::trading::past::Past;
use crate::trading::trader;

#[derive(Serialize)]
pub struct Tried {
    id: i64,
    /// `None` without enough past prices.
    past: Option<Past>,
}

/// Nothing is kept.
pub async fn store() -> laravel::Result<Json<Vec<Tried>>> {
    let rules = Trader::current().await?.asked().await?;
    let mut tried = Vec::new();
    for Strategy { id, signals, .. } in Strategy::query().order_by(Strategy::id).get().await? {
        let past = trader::try_on_past(&rules.with_signals(&signals))
            .await
            .map_err(unavailable)?;
        tried.push(Tried { id, past });
    }

    Ok(Json(tried))
}
