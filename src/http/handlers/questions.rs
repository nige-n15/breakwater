use laravel::prelude::*;

use crate::ai::chat::{self, Chat, Turn};
use crate::config::Ask;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Question {
    #[validate(required, max_length(1000))]
    question: String,
    /// Left out to start a new chat.
    conversation: Option<String>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Json<Chat>> {
    Ok(Json(Chat::latest(&user).await?))
}

pub async fn store(Authenticated(user): Authenticated<User>, form: Valid<Question>) -> laravel::Result<Json<Chat>> {
    let Valid(form) = form;
    let key = laravel::config().section::<Ask>().key.clone();
    if key.is_none_or(|key| key.is_empty()) {
        return Err(laravel::abort_with(503, "The assistant isn't set up yet."));
    }

    Ok(Json(
        chat::take(user, form.conversation, Turn::Ask(form.question)).await?,
    ))
}
