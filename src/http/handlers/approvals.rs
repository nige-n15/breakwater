use std::collections::HashMap;

use laravel::prelude::*;

use crate::ai::chat::{self, Chat, Turn};
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Answers {
    /// Yes or no for each trade on the screen, by its ID.
    answers: HashMap<String, bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(conversation): Params<String>,
    form: Valid<Answers>,
) -> laravel::Result<Json<Chat>> {
    let Valid(form) = form;

    Ok(Json(
        chat::take(user, Some(conversation), Turn::Answer(form.answers)).await?,
    ))
}
