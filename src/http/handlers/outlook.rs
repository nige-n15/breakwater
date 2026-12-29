//! What automatic trading would do at its next check, by the same decision the check itself uses.

use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use super::trading::{Change, check, check_coins};
use crate::models::{Rules, Trader, User};
use crate::trading::plan::Decision;
use crate::trading::sense::Finding;
use crate::trading::{pilot, sense, trader};
use crate::two_factor;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    decisions: Vec<Decision>,
    /// Whether saving these settings would make part of them wait a day.
    delayed: bool,
    /// Whether that also needs a code, because none was typed on this device lately.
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
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(which): Query<Which>,
    request: Request,
) -> laravel::Result<Json<Outlook>> {
    let trader = Trader::pick(which.bot).await?;
    let rules = trader.rules_now().await?;

    outlook(&trader, &rules, two_factor::has_code_for_settings(&request, &user)).await
}

/// With settings that haven't been saved. Nothing is kept.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<Change>,
) -> laravel::Result<Json<Outlook>> {
    let (form, request) = form.into_parts();
    let trader = Trader::pick(form.bot).await?;
    check(&form.rules, &trader).await?;
    check_coins(&form.rules, Some(trader.id)).await?;

    outlook(&trader, &form.rules, two_factor::has_code_for_settings(&request, &user)).await
}

async fn outlook(trader: &Trader, rules: &Rules, recent_code: bool) -> laravel::Result<Json<Outlook>> {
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
    let needs_code = delayed && !recent_code && trader.already_waiting(rules).is_none() && trader.is_trading().await?;

    Ok(Json(Outlook {
        findings: sense::review(rules, fee),
        break_even: sense::percent(sense::break_even_bps(fee)),
        decisions,
        delayed,
        needs_code,
    }))
}
