//! What settings that haven't been saved would have done on past prices.

use laravel::prelude::*;
use serde::Serialize;

use super::trading::{Change, check};
use crate::models::Trader;
use crate::trading::past::{Chances, Past};
use crate::trading::trader;

#[derive(Serialize)]
pub struct Tried {
    #[serde(flatten)]
    past: Past,
    /// The same for the settings the bot uses now. `None` when they are these.
    now: Option<Past>,
    chances: Option<Chances>,
}

/// Nothing is kept. `null` without enough past prices.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Option<Tried>>> {
    let trader = Trader::pick(form.bot).await?;
    check(&form.rules, &trader).await?;
    let used = trader.rules_now().await?;
    let tried = async {
        let bench = trader::bench(&form.rules, form.rules.greed.is_some()).await?;
        let Some(past) = bench.replay(&form.rules).await? else {
            return Ok(None);
        };

        Ok(Some(Tried {
            past,
            now: if used == form.rules {
                None
            } else {
                trader::try_on_past(&used).await?
            },
            chances: bench.chances(&form.rules).await?,
        }))
    };

    Ok(Json(tried.await.map_err(unavailable)?))
}

pub(super) fn unavailable(error: laravel::Error) -> laravel::Error {
    let why = error.to_string();
    laravel::report(error);

    laravel::abort_with(
        424,
        format!("It can't be tried just now. {}.", why.trim_end_matches('.')),
    )
}
