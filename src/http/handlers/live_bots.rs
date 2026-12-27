//! Bots that trade real money, besides the first one. Each is set up here switched off, and then looked after on its own
//! Trading page like the first.

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use super::trading::{check, check_coins, page};
use crate::models::{LiveLimit, Rules, Strategy, Trader, User};
use crate::trading;

#[laravel::input]
#[validate(authenticated)]
pub struct NewBot {
    #[validate(bail, required, max_length(40), unique(Trader::name), label = "name")]
    name: String,
    #[validate(required, exists(Strategy::id), label = "strategy")]
    strategy: i64,
    /// Its coins and amounts. The strategy says when to trade.
    rules: Rules,
}

/// It can't trade until someone switches it on, which needs a code. So this needs none.
pub async fn store(user: Authenticated<User>, form: Valid<NewBot>) -> laravel::Result<Redirect> {
    let Valid(NewBot { name, strategy, rules }) = form;
    let all = Trader::live().await?;
    if all.len() >= Trader::MOST {
        invalid!(name => format!("You can have {} live bots. Delete one first.", Trader::MOST));
    }
    if all.iter().any(|one| one.halted.is_some()) {
        invalid!(name => "Automatic trading has halted. Check your orders on Kraken first.");
    }
    let strategy = Strategy::find_or_fail(strategy).await?;
    let rules = rules.with_signals(&strategy.signals);
    let first = Trader::current().await?;
    check(&rules, &first).await?;
    check_coins(&rules, None).await?;

    let mut limit = LiveLimit::current().await?;
    if limit.max_loss.is_none() {
        // What the first bot could lose alone is what all of them may lose together, until a person raises it.
        let max_loss = first.rules_now().await?.max_loss;
        update!(limit {
            max_loss: Some(max_loss),
            counted_from: first.counted_from
        })
        .await?;
    }
    let bot = create!(Trader {
        name: name,
        buying: false,
        lost_out: false,
        hands_off: false,
        rules: Some(rules),
        next_rules: None::<Rules>,
        next_at: None::<i64>,
        strategy_id: Some(strategy.id),
        previous_strategy_id: None::<i64>,
        started_at: None::<i64>,
        checked_at: None::<i64>,
        halted: None::<String>,
        problem: None::<String>,
        made: 0,
        counted_from: 0,
        retired_at: None::<i64>,
    })
    .await?;
    tracing::info!(user = user.id, bot = bot.id, "Live bot added, switched off");

    Ok(Redirect::to(page(bot.id)))
}

pub async fn destroy(user: Authenticated<User>, trader: Trader) -> laravel::Result<Redirect> {
    if let Err(error) = trading::trader::retire(trader.id).await {
        invalid!(bot => error.to_string());
    }
    tracing::info!(user = user.id, bot = trader.id, "Live bot deleted");

    Ok(redirect!(super::bots::index))
}
