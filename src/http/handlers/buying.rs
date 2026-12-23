use laravel::model::update;
use laravel::prelude::*;

use crate::models::Control;

#[laravel::input]
#[validate(authenticated)]
pub struct Buying {
    on: bool,
}

pub async fn update(form: Valid<Buying>) -> laravel::Result<Redirect> {
    let mut control = Control::find_or_fail(1).await?;
    update!(control { buying: form.on }).await?;

    Ok(Redirect::back())
}
