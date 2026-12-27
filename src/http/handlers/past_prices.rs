//! What settings that haven't been saved would have done on past prices.

use laravel::prelude::*;

use super::trading::{Change, check};
use crate::models::Trader;
use crate::trading::past::Past;
use crate::trading::trader;

/// Nothing is kept. `null` without enough past prices.
pub async fn store(form: Valid<Change>) -> laravel::Result<Json<Option<Past>>> {
    check(&form.rules, &Trader::pick(form.bot).await?).await?;
    let past = trader::try_on_past(&form.rules).await.map_err(unavailable)?;

    Ok(Json(past))
}

pub(super) fn unavailable(error: laravel::Error) -> laravel::Error {
    let why = error.to_string();
    laravel::report(error);

    laravel::abort_with(
        424,
        format!("It can't be tried just now. {}.", why.trim_end_matches('.')),
    )
}
