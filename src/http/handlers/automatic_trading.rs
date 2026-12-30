//! Switching automatic trading on and off, and saying its orders have been checked.

use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;

use super::trading::{confirm, lost_money, needs_a_gain, still_to_do};
use crate::models::{Trader, User};
use crate::trading::trader;

#[laravel::input]
#[validate(authenticated)]
pub struct Start {
    /// Which live bot. The first one if it is left out.
    bot: Option<i64>,
    #[validate(max_length(40))]
    code: Option<String>,
    /// They have seen that its settings lost money on past prices.
    anyway: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Stop {
    /// Which live bot. Every one of them if it is left out, so a mistake stops too much and never too little.
    bot: Option<i64>,
    /// Whether the person takes over the coins it bought.
    hand_over: bool,
}

pub async fn store(Authenticated(user): Authenticated<User>, form: Valid<Start>) -> laravel::Result<Redirect> {
    let bot = Trader::pick(form.bot).await?;
    // First, so a problem doesn't use up the code.
    if let Err(error) = trader::check_ready(bot.id).await {
        let why = error.to_string();
        laravel::report(error);
        invalid!(start => format!("Not switched on. {}.", why.trim_end_matches('.')));
    }
    let rules = bot.rules_now().await?;
    needs_a_gain(&rules)?;
    if form.anyway != Some(true)
        && let Some(lost) = lost_money(&rules, None).await?
    {
        return Err(still_to_do(lost, Some((&user, form.code.as_deref()))));
    }
    // A new one every time, however recently one was typed.
    let typed = confirm(&user, form.code.as_deref()).await?;
    trader::start(bot.id).await?;
    tracing::info!(user = user.id, bot = bot.id, "Automatic trading switched on");
    // Runs on its own, so closing the browser can't interrupt an order.
    task::spawn(trader::tick());

    Ok(Redirect::back().with_cookie(typed))
}

/// Never asks for a code: stopping must always be easy.
pub async fn destroy(user: Authenticated<User>, form: Valid<Stop>) -> laravel::Result<Redirect> {
    trader::stop(form.bot, form.hand_over).await?;
    tracing::info!(
        user = user.id,
        bot = form.bot,
        hand_over = form.hand_over,
        "Automatic trading switched off"
    );

    Ok(Redirect::back())
}

/// The person has looked at its orders on Kraken.
pub async fn update(user: Authenticated<User>) -> laravel::Result<Redirect> {
    if let Err(error) = trader::clear().await {
        let why = error.to_string();
        laravel::report(error);
        invalid!(checked => why);
    }
    tracing::info!(user = user.id, "Automatic orders checked on Kraken");

    Ok(Redirect::back())
}
