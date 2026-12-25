//! Lets the assistant hold back a buy that the settings allow. It can't start, change or enlarge one, and it
//! never sees a sale: nothing may get in the way of those.

use laravel::ai::{self, Agent, ReasoningEffort, Schema};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::TraderOrder;
use crate::trading::markets;
use crate::trading::plan::{Coin, Decision, Money};
use crate::trading::trader;

const INSTRUCTIONS: &str = "\
You are the last check before Breakwater, a small private website, buys a coin with someone's real money. They \
chose the settings, and the settings have already said yes: the amount, the limits and the signals are all \
within what they asked for. You can only let this buy go ahead or hold it back for four hours.

- Let it go ahead unless the figures show a plain reason to wait that the settings don't cover. Good reasons are \
a sharp move in the last few hours, or several recent losses on the same coin.
- A price that has risen or fallen is not a reason by itself. Never hold back because of what you think a price \
will do next, and never give that as a reason to go ahead. Nobody can know.
- Use only the figures you are given. You can't see the news.
- `note` is one short sentence of plain English for the person, who may be in their late sixties and new to \
trading. If it goes ahead, say what stands out in the figures. If you hold it back, say why. Don't repeat the \
reason the settings gave, promise a gain or give advice.";

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Opinion {
    pub go_ahead: bool,
    #[validate(min_length = 1, max_length = 300)]
    pub note: String,
}

#[ai::agent(
    provider = "anthropic",
    model = "claude-opus-5-6",
    instructions = INSTRUCTIONS,
    output = Opinion,
    // Thinking counts towards this.
    max_tokens = 4_000,
    timeout = 1.minutes(),
)]
pub struct SecondLook;

pub async fn ask(decision: &Decision, coin: &Coin, money: &Money, orders: &[TraderOrder]) -> laravel::Result<Opinion> {
    let quotes = markets::quotes(std::slice::from_ref(&coin.code), &coin.currency).await?;
    let mut figures = Vec::new();
    for quote in &quotes {
        figures.push(super::watcher::coin(quote, &coin.pair, true).await);
    }
    let percent = |part: i64| (part as f64 * 1_000.0 / money.total.max(1) as f64).round() / 10.0;
    let facts = json!({
        "about_to_buy": decision.name,
        "spending": decision.amount,
        "percent_of_their_account": percent(decision.spend),
        "why_the_settings_said_yes": decision.reason,
        "price_currency": coin.currency,
        "the_coin": figures.first(),
        "percent_of_their_account_already_in_coins": percent(money.in_coins),
        "fear_and_greed_index_from_0_to_100": money.greed,
        "recent_automatic_trades_newest_first": orders
            .iter()
            .filter(|order| order.filled > 0)
            .take(10)
            .map(trader::describe)
            .collect::<Vec<_>>(),
    });

    Ok(SecondLook
        .prompt(format!("Here are the figures.\n\n{facts}"))
        .reasoning(ReasoningEffort::Medium)
        .await?
        .output)
}
