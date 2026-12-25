use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{Colours, User};

pub async fn edit(user: Authenticated<User>) -> Page {
    inertia::render("Settings", props! { colours => &user.colours })
}

pub async fn update(Authenticated(mut user): Authenticated<User>, form: Valid<Colours>) -> laravel::Result<Redirect> {
    let Valid(colours) = form;
    update!(user { colours: Some(colours) }).await?;

    Ok(Redirect::back())
}
