use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::ai::Assistant;
use crate::ai::chat::{self, Chat, Turn};
use crate::config::Ask;
use crate::models::User;
use crate::two_factor;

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

pub async fn store(
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<Question>,
) -> laravel::Result<Json<Chat>> {
    let (form, request) = form.into_parts();
    let key = laravel::config().section::<Ask>().key.clone();
    if key.is_none_or(|key| key.is_empty()) {
        return Err(laravel::abort_with(503, "The assistant isn't set up yet."));
    }

    let assistant = Assistant::new(&user).with_code(two_factor::has_recent_code(&request, &user));

    Ok(Json(
        chat::take(user, assistant, form.conversation, Turn::Ask(form.question)).await?,
    ))
}
