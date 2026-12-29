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

/// A ready-made strategy, made from its stop-loss in percent.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Style {
    pub name: &'static str,
    pub loss: i64,
    pub about: &'static str,
}

impl Style {
    /// What everyone starts with.
    pub const BALANCED: Style = Style {
        name: "Balanced",
        loss: 8,
        about: "Some room for the price to move.",
    };
    const ALL: [Style; 3] = [
        Style {
            name: "Careful",
            loss: 5,
            about: "Small losses, but sells more often.",
        },
        Style::BALANCED,
        Style {
            name: "Bold",
            loss: 12,
            about: "Waits for bigger gains, and risks bigger losses.",
        },
    ];
}

/// What the pages need to fill in a strategy as someone types its stop-loss, so the sums are only done here.
#[derive(Serialize)]
pub struct ReadyMade {
    styles: [Style; 3],
    /// Follows a rise, for each stop-loss it can have, from 1%.
    rise: Vec<Signals>,
    /// Buys a dip, for the same ones.
    dip: Vec<Signals>,
}

impl ReadyMade {
    pub fn all() -> ReadyMade {
        ReadyMade {
            styles: Style::ALL,
            rise: (1..=Signals::MOST_LOSS).map(Signals::from_stop_loss).collect(),
            dip: (1..=Signals::MOST_LOSS).map(Signals::buying_dips).collect(),
        }
    }
}

impl Signals {
    /// The biggest stop-loss `Rules` allows, in percent.
    const MOST_LOSS: i64 = 50;

    /// Every other signal, worked out from the stop-loss. These are rules of thumb: aim to gain twice what is risked,
    /// follow the price up from a little further away than the stop-loss, and use a longer average when there is more
    /// room to move. The rest are the same for everyone. Nothing here has been shown to make money.
    pub fn from_stop_loss(loss: i64) -> Signals {
        Signals {
            stop_loss: loss,
            take_profit: Some(loss * 2),
            // Past its highest setting it would sell before the stop-loss could.
            trail: Some((loss * 5 + 3) / 4).filter(|trail| *trail <= 50),
            average_days: (loss * 6 + 2).clamp(20, 200),
            above_average: Some(1),
            below_average: Some(1),
            calm: Some(15),
            greed: Some(75),
            dip: None,
            wait_hours: 24,
            second_look: true,
            buy_needs: None,
            sell_needs: None,
        }
    }

    /// The same, but it buys after a fall. It can't also ask for a climb, or sell below the average, or it would miss
    /// most dips. `sense.rs` warns about both.
    pub fn buying_dips(loss: i64) -> Signals {
        Signals {
            above_average: None,
            below_average: None,
            dip: Some(5),
            ..Signals::from_stop_loss(loss)
        }
    }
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
