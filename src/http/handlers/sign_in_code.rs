//! The second step of signing in, for people who have turned it on.

use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::http::handlers::{home, session};
use crate::models::User;
use crate::two_factor;

const WAITING: &str = "two_factor";
/// Seconds between the password and the code.
const PATIENCE: i64 = 600;

/// Someone whose password was right. They are not signed in yet.
#[derive(Serialize, Deserialize)]
struct Waiting {
    user: u64,
    remember: bool,
    since: i64,
}

#[laravel::input]
#[validate(anyone)]
pub struct Code {
    #[validate(required, max_length(40))]
    pub code: String,
}

pub(super) fn ask(session: &Session, user: &User, remember: bool) -> laravel::Result<()> {
    session.regenerate()?;
    session.put(
        WAITING,
        Waiting {
            user: user.id,
            remember,
            since: laravel::now().timestamp().as_second(),
        },
    );

    Ok(())
}

async fn waiting(session: &Session) -> laravel::Result<Option<(User, bool)>> {
    let Some(waiting) = session.get::<Waiting>(WAITING) else {
        return Ok(None);
    };
    let fresh = laravel::now().timestamp().as_second() - waiting.since <= PATIENCE;
    let user = User::find(waiting.user).await?;

    Ok(user
        .filter(|user| fresh && user.has_two_factor())
        .map(|user| (user, waiting.remember)))
}

pub async fn create(session: Session) -> laravel::Result<Response> {
    Ok(match waiting(&session).await? {
        Some(_) => inertia::render("SignInCode", props! {}).into_response(),
        None => redirect!(session::create).into_response(),
    })
}

pub async fn store(auth: Auth<User>, session: Session, form: Valid<Code>) -> laravel::Result<Redirect> {
    let Some((user, remember)) = waiting(&session).await? else {
        return Ok(redirect!(session::create));
    };
    if let Some(problem) = two_factor::check(&user, &form.code).await?.problem() {
        invalid!(code => problem);
    }
    session.forget(WAITING);
    auth.login(&user).remember(remember).await?;

    Ok(Redirect::intended(home::show, ()).with_cookie(two_factor::note_code(&user)))
}
