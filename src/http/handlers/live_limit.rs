//! The most every live bot together may lose.

use laravel::prelude::*;

use super::trading::confirm;
use crate::models::{LiveLimit, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    /// Whole pounds.
    #[validate(required, between(1, 10_000), label = "loss limit")]
    max_loss: i64,
    /// Only for a higher one.
    #[validate(max_length(40))]
    code: Option<String>,
}

/// A lower limit starts at once. A higher one needs a code and waits a day, like every riskier change.
pub async fn update(Authenticated(user): Authenticated<User>, form: Valid<Change>) -> laravel::Result<Redirect> {
    let limit = LiveLimit::current().await?;
    let typed = if limit.needs_code(form.max_loss) {
        Some(confirm(&user, form.code.as_deref()).await?)
    } else {
        None
    };
    limit.change(form.max_loss).await?;
    tracing::info!(
        user = user.id,
        max_loss = form.max_loss,
        "Limit on what the live bots may lose changed"
    );

    let saved = Redirect::back();
    Ok(match typed {
        Some(typed) => saved.with_cookie(typed),
        None => saved,
    })
}
