//! What saving a change to a strategy would need, before it is saved. Nothing is kept.

use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use super::trading::{check_signals, followers};
use crate::models::{Rules, Strategy, User};
use crate::trading::sense::Finding;
use crate::trading::{pilot, sense};
use crate::two_factor;

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    rules: Rules,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    /// Whether part of it would wait a day for a live bot that follows the strategy.
    delayed: bool,
    /// Whether that also needs a code, because none was typed on this device lately.
    needs_code: bool,
    findings: Vec<Finding>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    strategy: Strategy,
    form: ValidRequest<Change>,
) -> laravel::Result<Json<Outlook>> {
    let (Change { rules }, request) = form.into_parts();
    check_signals(&rules, &[rules.with_signals(&strategy.signals)])?;
    let (mut delayed, mut needs_code) = (false, false);
    for (trader, new) in followers(strategy.id, &rules.signals()).await? {
        if trader.delays(&trader.settled().await?, &new) {
            delayed = true;
            needs_code |= trader.already_waiting(&new).is_none() && trader.is_trading().await?;
        }
    }

    Ok(Json(Outlook {
        delayed,
        needs_code: needs_code && !two_factor::has_code_for_settings(&request, &user),
        findings: sense::review(&rules, pilot::settings()?.fee_bps),
    }))
}
