use laravel::model::update;
use laravel::prelude::*;

use crate::models::Watch;

#[laravel::input]
#[validate(authenticated)]
pub struct Commenting {
    on: bool,
}

pub async fn update(form: Valid<Commenting>) -> laravel::Result<Redirect> {
    let mut watch = Watch::current().await?;
    update!(watch { commenting: form.on }).await?;

    Ok(Redirect::back())
}
