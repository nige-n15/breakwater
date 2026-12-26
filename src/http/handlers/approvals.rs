use std::collections::HashMap;

use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::ai::Assistant;
use crate::ai::chat::{self, Chat, Turn};
use crate::models::User;
use crate::two_factor;

#[laravel::input]
#[validate(authenticated)]
pub struct Answers {
    /// Yes or no for each trade on the screen, by its ID.
    answers: HashMap<String, bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(conversation): Params<String>,
    form: ValidRequest<Answers>,
) -> laravel::Result<Json<Chat>> {
    let (form, request) = form.into_parts();
    let assistant = Assistant::new(&user).with_code(two_factor::has_recent_code(&request, &user));

    Ok(Json(
        chat::take(user, assistant, Some(conversation), Turn::Answer(form.answers)).await?,
    ))
}
