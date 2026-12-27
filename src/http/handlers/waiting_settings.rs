//! Riskier settings that haven't started yet.

use laravel::prelude::*;

use super::trading::page;
use crate::models::{Trader, User};

#[laravel::query]
pub struct Which {
    /// Which live bot. The first one if it is left out.
    bot: Option<i64>,
}

/// Drops them and keeps every safer part of that change, so it never takes on risk and needs no code.
pub async fn destroy(user: Authenticated<User>, Query(which): Query<Which>) -> laravel::Result<Redirect> {
    let trader = Trader::pick(which.bot).await?.cancel_waiting().await?;
    tracing::info!(user = user.id, rules = ?trader.rules, "Riskier settings cancelled");

    Ok(Redirect::to(page(trader.id)))
}
