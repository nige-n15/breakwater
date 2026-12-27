//! The assistant's look at a bot's protection. It suggests, and a person decides.

use std::collections::BTreeMap;

use laravel::prelude::*;
use laravel::validation::Validate;
use serde::Serialize;

use super::past_prices::unavailable;
use super::trading::{Change, check};
use crate::ai::protection::{self, apply};
use crate::models::{Rules, Trader};
use crate::trading::protect::{self, Plan};
use crate::trading::{bots, pilot, sense};

#[derive(Serialize)]
pub struct Advice {
    summary: String,
    /// The settings with every suggestion taken. `None` when there are none.
    rules: Option<Rules>,
    /// By setting, in the assistant's own words.
    reasons: BTreeMap<String, String>,
}

/// Nothing is kept. A suggestion that breaks a rule of the page is dropped, never shown.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Advice>> {
    let rules = &form.rules;
    let fee = pilot::settings()?.fee_bps;
    let coins = bots::coins_now(rules).await.map_err(unavailable)?;
    let plans: Vec<Plan> = coins
        .iter()
        .filter_map(|coin| protect::plan(rules, coin, fee))
        .collect();
    let look = protection::look(rules, &coins, &plans, &sense::review(rules, fee))
        .await
        .map_err(|error| {
            laravel::report(error);

            laravel::abort_with(424, "The assistant couldn't be asked just now.")
        })?;

    let trader = Trader::pick(form.bot).await?;
    let mut new = rules.clone();
    let mut reasons = BTreeMap::new();
    for change in look.changes {
        let next = apply(&new, &change);
        if next == new || next.validate().await.is_err() || check(&next, &trader).await.is_err() {
            continue;
        }
        new = next;
        reasons.insert(
            serde_json::to_value(change.setting)?
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            change.why,
        );
    }

    Ok(Json(Advice {
        summary: look.summary,
        rules: (!reasons.is_empty()).then_some(new),
        reasons,
    }))
}
