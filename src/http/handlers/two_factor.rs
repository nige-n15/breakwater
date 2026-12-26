use laravel::auth::Auth;
use laravel::crypt;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;

use super::sign_in_code::Code;
use crate::models::User;
use crate::two_factor;

/// Recovery codes, for the next page only.
pub(super) const NEW_CODES: &str = "recovery_codes";

#[laravel::input]
#[validate(authenticated)]
pub struct Confirm {
    #[validate(required, current_password)]
    password: Password,
    #[validate(required, max_length(40))]
    code: String,
}

pub async fn edit(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let setup = match &user.two_factor_key {
        Some(key) if !user.has_two_factor() => Some(two_factor::setup(&user, key)?),
        _ => None,
    };
    let codes: Option<Vec<String>> = session
        .get::<String>(NEW_CODES)
        .map(|codes| crypt::decrypt(&codes))
        .transpose()?;

    Ok(inertia::render(
        "TwoFactor",
        props! {
            colours => &user.colours,
            on => user.has_two_factor(),
            setup => setup,
            codes => codes,
            left => user.recovery_codes.as_ref().map_or(0, |codes| codes.len()),
        },
    ))
}

/// Starts setting it up. Nothing changes at sign-in until a code has worked.
pub async fn store(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Redirect> {
    laravel::abort_if(user.has_two_factor(), 409)?;
    update!(user {
        two_factor_key: two_factor::new_key()?
    })
    .await?;

    Ok(redirect!(edit))
}

/// Turns it on.
pub async fn update(
    auth: Auth<User>,
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    form: Valid<Confirm>,
) -> laravel::Result<Redirect> {
    laravel::abort_if(user.has_two_factor() || user.two_factor_key.is_none(), 409)?;
    if let Some(problem) = two_factor::check(&user, &form.code).await?.problem() {
        invalid!(code => problem);
    }
    let (codes, hashes) = two_factor::new_recovery_codes()?;
    update!(user {
        two_factor_since: Some(laravel::now().timestamp()),
        recovery_codes: hashes
    })
    .await?;
    // Signs out everywhere else, where no code was ever asked for.
    auth.update_password(&form.password).await?;
    session.flash(NEW_CODES, crypt::encrypt(&codes)?);

    Ok(redirect!(edit).with_cookie(two_factor::note_code(&user)))
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>, form: Valid<Code>) -> laravel::Result<Redirect> {
    laravel::abort_unless(user.has_two_factor(), 409)?;
    if let Some(problem) = two_factor::check(&user, &form.code).await?.problem() {
        invalid!(code => problem);
    }
    update!(user {
        two_factor_since: None::<Timestamp>,
        two_factor_key: None::<String>,
        recovery_codes: None::<Vec<String>>
    })
    .await?;

    Ok(redirect!(edit))
}
