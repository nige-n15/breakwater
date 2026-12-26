//! Riskier settings that haven't started yet.

use laravel::prelude::*;

use crate::models::{Trader, User};

/// Drops them and keeps every safer part of that change, so it never takes on risk and needs no code.
pub async fn destroy(user: Authenticated<User>) -> laravel::Result<Redirect> {
    let trader = Trader::current().await?.cancel_waiting().await?;
    tracing::info!(user = user.id, rules = ?trader.rules, "Riskier settings cancelled");

    Ok(redirect!(super::trading::edit))
}
