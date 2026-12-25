//! What automatic trading would do at its next check, by the same decision the check itself uses.

use laravel::prelude::*;
use serde::Serialize;

use super::trading::{Change, check};
use crate::models::{Rules, Trader};
use crate::trading::plan::Decision;
use crate::trading::trader;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    decisions: Vec<Decision>,
    /// Whether saving these settings would make part of them wait a day, and need a code.
    delayed: bool,
    needs_code: bool,
}

/// With the saved settings.
pub async fn show() -> laravel::Result<Json<Outlook>> {
    outlook(&Trader::current().await?.rules_now().await?).await
}

/// With settings that haven't been saved. Nothing is kept.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Outlook>> {
    check(&form.rules).await?;

    outlook(&form.rules).await
}

async fn outlook(rules: &Rules) -> laravel::Result<Json<Outlook>> {
    let trader = Trader::current().await?;
    let delayed = trader.delays(&trader.rules_now().await?, rules);
    let decisions = trader::outlook(rules).await.map_err(|error| {
        let why = error.to_string();
        laravel::report(error);

        laravel::abort_with(
            424,
            format!("It can't look ahead just now. {}.", why.trim_end_matches('.')),
        )
    })?;

    Ok(Json(Outlook {
        decisions,
        delayed,
        needs_code: delayed && trader.already_waiting(rules).is_none(),
    }))
}
