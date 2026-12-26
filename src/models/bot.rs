use laravel::model::model;

use super::{Rules, Signals, Strategy};
use crate::trading::verdict::Verdict;

/// Trades pretend money by itself, at real prices. Real money is `Trader`'s, and the two share nothing.
#[model]
pub struct Bot {
    pub id: i64,
    pub name: String,
    pub strategy_id: i64,
    /// Its coins and amounts. The part that says when to trade comes from its strategy, at every check.
    pub rules: Rules,
    /// The strategy as it was when the past-prices test ran.
    pub tested: Signals,
    pub test: Verdict,
    /// May open trades. Open ones are still looked after when this is off.
    pub buying: bool,
    /// Buying stopped because the loss limit was reached.
    pub lost_out: bool,
    pub capital: i64,
    pub cash: i64,
    pub value: i64,
    /// Pounds made or lost on closed trades, after fees.
    pub made: i64,
    pub fees: i64,
    pub started_at: i64,
    pub checked_at: Option<i64>,
    pub problem: Option<String>,
}

#[model]
#[derive(PartialEq)]
pub struct BotPosition {
    pub id: i64,
    pub bot_id: i64,
    pub coin: String,
    pub currency: String,
    pub units: i64,
    pub price: i64,
    /// The highest price seen since.
    pub peak: i64,
    /// Pounds paid, fee included.
    pub paid: i64,
    pub opened_at: i64,
}

#[model]
pub struct BotTrade {
    pub id: i64,
    pub bot_id: i64,
    pub coin: String,
    pub side: String,
    pub units: i64,
    pub price: i64,
    /// Spent, or received, after the fee.
    pub pounds: i64,
    pub fee: i64,
    pub time: i64,
    pub why: String,
}

impl Bot {
    /// Each one is checked every five minutes, so there can't be too many.
    pub const MOST: u64 = 12;

    /// What it trades by now. A changed strategy reaches it at its next check.
    pub fn rules_with(&self, strategy: &Strategy) -> Rules {
        self.rules.with_signals(&strategy.signals)
    }
}
