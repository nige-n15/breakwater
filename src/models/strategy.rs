use laravel::db;
use laravel::model::model;
use serde::{Deserialize, Serialize};

use super::Rules;

/// A named set of the settings that say when to trade. Saving the one automatic trading uses changes its
/// settings too, so riskier parts still need a code and wait a day.
#[model]
pub struct Strategy {
    pub id: i64,
    pub name: String,
    pub signals: Signals,
}

/// The part of `Rules` that says when to buy and sell. The rest is how much it may use, which isn't a strategy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
pub struct Signals {
    pub average_days: i64,
    pub above_average: Option<i64>,
    pub calm: Option<i64>,
    pub dip: Option<i64>,
    pub greed: Option<i64>,
    pub wait_hours: i64,
    pub second_look: bool,
    pub stop_loss: i64,
    pub below_average: Option<i64>,
    pub trail: Option<i64>,
    pub take_profit: Option<i64>,
    pub buy_needs: Option<i64>,
    pub sell_needs: Option<i64>,
}

impl Strategy {
    /// Comparing tries every one on past prices, so there can't be too many.
    pub const MOST: u64 = 12;
}

impl Rules {
    pub fn signals(&self) -> Signals {
        Signals {
            average_days: self.average_days,
            above_average: self.above_average,
            calm: self.calm,
            dip: self.dip,
            greed: self.greed,
            wait_hours: self.wait_hours,
            second_look: self.second_look,
            stop_loss: self.stop_loss,
            below_average: self.below_average,
            trail: self.trail,
            take_profit: self.take_profit,
            buy_needs: self.buy_needs,
            sell_needs: self.sell_needs,
        }
    }

    /// The same amounts and coins, traded by another strategy.
    pub fn with_signals(&self, signals: &Signals) -> Rules {
        Rules {
            average_days: signals.average_days,
            above_average: signals.above_average,
            calm: signals.calm,
            dip: signals.dip,
            greed: signals.greed,
            wait_hours: signals.wait_hours,
            second_look: signals.second_look,
            stop_loss: signals.stop_loss,
            below_average: signals.below_average,
            trail: signals.trail,
            take_profit: signals.take_profit,
            buy_needs: signals.buy_needs,
            sell_needs: signals.sell_needs,
            ..self.clone()
        }
    }
}
