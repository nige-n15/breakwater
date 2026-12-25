use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::{home, sign_in_code};
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("Login", props! {})
}

pub async fn store(auth: Auth<User>, session: Session, form: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let key = format!("login:{}|{}", form.email, form.request().ip_network());
    if let Err(wait) = rate_limit::attempt(&key, Limit::per_minute(5)).await? {
        let seconds = wait.retry_after().as_secs() + 1;
        invalid!(email => format!("Too many tries. Wait {seconds} seconds, then try again."));
    }
    let Some(user) = auth.validate(&form.email, &form.password).await? else {
        invalid!(email => "That email and password don't match. Please check them and try again.");
    };
    rate_limit::clear(&key).await?;

    if user.has_two_factor() {
        sign_in_code::ask(&session, &user, form.remember)?;

        return Ok(redirect!(sign_in_code::create));
    }
    auth.login(&user).remember(form.remember).await?;

    Ok(Redirect::intended(home::show, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    // Otherwise the back button could still show the last page.
    inertia.clear_history();

    Ok(redirect!(create))
}
