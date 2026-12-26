//! Riskier settings that haven't started yet.

use laravel::prelude::*;

use crate::models::{Trader, User};

/// Goes back to the settings from before that change. They have had their own code and wait, so this needs neither.
pub async fn destroy(user: Authenticated<User>) -> laravel::Result<Redirect> {
    let trader = Trader::current().await?.cancel_waiting().await?;
    tracing::info!(user = user.id, rules = ?trader.rules, "Riskier settings cancelled");

    Ok(redirect!(super::trading::edit))
}
