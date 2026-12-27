//! What automatic trading would do at its next check, by the same decision the check itself uses.

use laravel::prelude::*;
use serde::Serialize;

use super::trading::{Change, check, check_coins};
use crate::models::{Rules, Trader};
use crate::trading::plan::Decision;
use crate::trading::sense::Finding;
use crate::trading::{pilot, sense, trader};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    decisions: Vec<Decision>,
    /// Whether saving these settings would make part of them wait a day, and need a code.
    delayed: bool,
    needs_code: bool,
    /// What is worth knowing about these settings before saving them.
    findings: Vec<Finding>,
    /// How far a price must rise to cover the fees, such as "1.6%".
    break_even: String,
}

#[laravel::query]
pub struct Which {
    /// Which live bot. The first one if it is left out.
    bot: Option<i64>,
}

/// With the saved settings.
pub async fn show(Query(which): Query<Which>) -> laravel::Result<Json<Outlook>> {
    let trader = Trader::pick(which.bot).await?;
    let rules = trader.rules_now().await?;

    outlook(&trader, &rules).await
}

/// With settings that haven't been saved. Nothing is kept.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Outlook>> {
    let trader = Trader::pick(form.bot).await?;
    check(&form.rules, &trader).await?;
    check_coins(&form.rules, Some(trader.id)).await?;

    outlook(&trader, &form.rules).await
}

async fn outlook(trader: &Trader, rules: &Rules) -> laravel::Result<Json<Outlook>> {
    let delayed = trader.delays(&trader.settled().await?, rules);
    let decisions = trader::outlook(trader.id, rules).await.map_err(|error| {
        let why = error.to_string();
        laravel::report(error);

        laravel::abort_with(
            424,
            format!("It can't look ahead just now. {}.", why.trim_end_matches('.')),
        )
    })?;

    let fee = pilot::settings()?.fee_bps;

    Ok(Json(Outlook {
        findings: sense::review(rules, fee),
        break_even: sense::percent(sense::break_even_bps(fee)),
        decisions,
        delayed,
        needs_code: delayed && trader.already_waiting(rules).is_none(),
    }))
}
