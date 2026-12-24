use laravel::model::update;
use laravel::prelude::*;
use serde::Serialize;

use super::markets::unavailable;
use crate::ai::watcher;
use crate::models::{User, Watch};
use crate::trading::markets::{self, Quote};

#[derive(Serialize)]
pub struct Watchlist {
    quotes: Vec<Quote>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    #[validate(required, one_of(["GBP", "USD", "EUR"]))]
    currency: String,
    /// Kraken's codes.
    #[validate(bail, required, max_items(12), distinct, each(required, max_length(12), alpha_num))]
    coins: Vec<String>,
}

/// The page asks for this only while it is on screen, so it also keeps the comments coming.
pub async fn show() -> laravel::Result<Json<Watchlist>> {
    watcher::someone_is_looking().await?;
    let watch = Watch::current().await?;
    let quotes = markets::quotes(&watch.coins, &watch.currency)
        .await
        .map_err(unavailable)?;

    Ok(Json(Watchlist { quotes }))
}

pub async fn update(user: Authenticated<User>, form: Valid<Change>) -> laravel::Result<Redirect> {
    let Valid(form) = form;
    let mut watch = Watch::current().await?;
    tracing::info!(user = user.id, currency = form.currency, "Watched markets changed");
    update!(watch {
        currency: form.currency,
        coins: form.coins
    })
    .await?;

    Ok(Redirect::back())
}
