//! What some settings could lose or make on one buy. It needs no Kraken key.

use laravel::prelude::*;
use serde::Serialize;

use super::past_prices::unavailable;
use super::trading::Change;
use crate::trading::protect::{self, Plan};
use crate::trading::{bots, pilot};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Protection {
    plans: Vec<Plan>,
    takes_gains: bool,
}

/// Nothing is kept.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Protection>> {
    let fee = pilot::settings()?.fee_bps;
    let coins = bots::coins_now(&form.rules).await.map_err(unavailable)?;

    Ok(Json(Protection {
        plans: coins
            .iter()
            .filter_map(|coin| protect::plan(&form.rules, coin, fee))
            .collect(),
        takes_gains: protect::takes_gains(&form.rules),
    }))
}
