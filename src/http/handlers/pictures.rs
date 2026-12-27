use laravel::prelude::*;

use crate::ai::painter::{self, Picture};

/// Nothing is saved, so read-only people can ask for one too.
pub async fn store() -> laravel::Result<Json<Picture>> {
    laravel::abort_unless(painter::is_set_up(), 404)?;

    Ok(Json(painter::paint().await?))
}
