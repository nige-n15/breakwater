//! Past prices, as candles.

use serde::{Deserialize, Serialize};

/// `start` is UTC seconds. Prices are scaled by 10^8.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    pub start: i64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
}
