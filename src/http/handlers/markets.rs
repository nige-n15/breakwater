use laravel::Error;
use laravel::prelude::*;
use serde::Serialize;

use crate::models::Watch;
use crate::trading::markets::{self, Chart, INTERVALS, Listed};
use crate::trading::portfolio;

#[derive(Serialize)]
pub struct Markets {
    markets: Vec<Listed>,
}

#[laravel::query]
pub struct Shape {
    /// Minutes in one candle.
    interval: Option<u32>,
}

pub async fn index() -> laravel::Result<Json<Markets>> {
    let currency = Watch::current().await?.currency;
    let markets = markets::listed(&currency).await.map_err(unavailable)?;

    Ok(Json(Markets { markets }))
}

pub async fn show(Params(coin): Params<String>, Query(shape): Query<Shape>) -> laravel::Result<Json<Chart>> {
    let currency = Watch::current().await?.currency;
    let interval = shape
        .interval
        .filter(|interval| INTERVALS.contains(interval))
        .unwrap_or(60);
    let chart = markets::chart(&portfolio::code(&coin), &currency, interval)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| laravel::abort_with(404, format!("Kraken doesn't sell this for {currency}.")))?;

    Ok(Json(chart))
}

pub fn unavailable(error: Error) -> Error {
    laravel::report(error);

    laravel::abort_with(424, "Kraken's prices can't be fetched just now.")
}
