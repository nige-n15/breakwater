use laravel::crypt;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::sign_in_code::Code;
use super::two_factor::{self as page, NEW_CODES};
use crate::models::User;
use crate::two_factor;

/// Replaces every recovery code, used or not.
pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    form: Valid<Code>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(user.has_two_factor(), 409)?;
    if let Some(problem) = two_factor::check(&user, &form.code).await?.problem() {
        invalid!(code => problem);
    }
    let (codes, hashes) = two_factor::new_recovery_codes()?;
    update!(user { recovery_codes: hashes }).await?;
    session.flash(NEW_CODES, crypt::encrypt(&codes)?);

    Ok(redirect!(page::edit))
}
