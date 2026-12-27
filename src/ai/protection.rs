//! The assistant's look at how well a bot is protected, before it starts. It explains and suggests. It can't save,
//! start or stop anything, and the server works out every figure.

use laravel::ai::{self, Agent, ReasoningEffort, Schema};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::Rules;
use crate::trading::plan::{Coin, usual_move};
use crate::trading::protect::{Plan, takes_gains};
use crate::trading::sense::Finding;

const INSTRUCTIONS: &str = "\
You check how well a trading bot is protected before someone starts it on Breakwater, a small private website. Losing \
money is part of trading. Your job is to make sure the protection is there and suits the coin, not to judge whether \
the bot will make money.

Look at:
- stop_loss: percent below what it paid at which it sells. Always on. If it is closer than the coin's usual daily \
move, or only a little further, an ordinary day will set it off and waste the fees. If it is far away, one bad trade \
hurts.
- take_profit: percent above what it paid at which it sells. It must clear the fees comfortably. Too high and it may \
never be reached.
- trail: sells after a fall of this many percent from its best price, so a gain isn't all given back. It should be \
wider than an ordinary day's move.
- At least one of take_profit and trail should be on, or nothing takes a gain.
- sell_triggers_needed: how many of take_profit, trail and the average must be met together. When it is more than 1, \
only the stop-loss sells alone and waits on Kraken, so a gain can be given back while it waits for the others.
- max_loss: pounds it may lose in total before it stops buying. It should be a few bad trades, not one.
- biggest_buy: pounds for one buy.

Rules:
- Suggest a change only if it makes the protection clearly better. Suggesting nothing is a good answer.
- `to` is a whole number, or null to switch off take_profit or trail.
- Write for someone in their late sixties who is new to trading. Plain British English, no trading terms without \
saying what they mean. Use the pounds you are given, and never work out figures of your own.
- `summary` is one or two short sentences saying what is good and what is missing.
- `why` is one short sentence.
- Never promise or hint at a gain, or say what a price will do.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Schema)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    StopLoss,
    TakeProfit,
    Trail,
    MaxLoss,
    BiggestBuy,
}

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Change {
    pub setting: Setting,
    pub to: Option<i64>,
    #[validate(min_length = 1, max_length = 200)]
    pub why: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Look {
    #[validate(min_length = 1, max_length = 400)]
    pub summary: String,
    #[validate(max_items = 5)]
    pub changes: Vec<Change>,
}

#[ai::agent(
    provider = "anthropic",
    model = "claude-opus-5-6",
    instructions = INSTRUCTIONS,
    output = Look,
    // Thinking counts towards this.
    max_tokens = 4_000,
    timeout = 1.minutes(),
)]
pub struct Protection;

pub async fn look(rules: &Rules, coins: &[Coin], plans: &[Plan], findings: &[Finding]) -> laravel::Result<Look> {
    let usual = |coin: &Coin| usual_move(&coin.closes).map(|move_| move_ as f64 / 100.0);
    let facts = json!({
        "settings": {
            "stop_loss": rules.stop_loss,
            "take_profit": rules.take_profit,
            "trail": rules.trail,
            "sells_this_percent_below_its_average": rules.below_average,
            "sell_triggers_needed": rules.sells_at(),
            "max_loss": rules.max_loss,
            "biggest_buy": rules.biggest_buy,
            "most_a_day": rules.most_a_day,
        },
        "something_takes_a_gain": takes_gains(rules),
        "usual_daily_move_percent": coins
            .iter()
            .map(|coin| json!({ "coin": coin.name, "percent": usual(coin) }))
            .collect::<Vec<_>>(),
        "one_buy_in_pounds_fees_included": plans,
        "problems_found_already": findings.iter().map(|one| &one.message).collect::<Vec<_>>(),
    });

    Ok(Protection
        .prompt(format!("Here is the bot.\n\n{facts}"))
        .reasoning(ReasoningEffort::Medium)
        .await?
        .output)
}

/// The settings with one suggestion taken.
pub fn apply(rules: &Rules, change: &Change) -> Rules {
    let mut new = rules.clone();
    match (change.setting, change.to) {
        (Setting::TakeProfit, to) => new.take_profit = to,
        (Setting::Trail, to) => new.trail = to,
        (Setting::StopLoss, Some(to)) => new.stop_loss = to,
        (Setting::MaxLoss, Some(to)) => new.max_loss = to,
        (Setting::BiggestBuy, Some(to)) => new.biggest_buy = to,
        // These can't be off.
        (_, None) => {}
    }

    new
}
