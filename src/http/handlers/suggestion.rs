//! Settings the assistant suggested to this person. Saving them is an ordinary save, in `trading.rs`.

use laravel::prelude::*;

use crate::models::{Suggestion, User};

/// They don't want them.
pub async fn destroy(user: Authenticated<User>) -> laravel::Result<Redirect> {
    Suggestion::forget(user.id).await?;

    Ok(Redirect::back())
}
