use laravel::prelude::*;
use serde::Serialize;

use crate::models::Watch;
use crate::trading::posts::{self, Post};

#[derive(Serialize)]
pub struct Posts {
    posts: Vec<Post>,
}

pub async fn index() -> laravel::Result<Json<Posts>> {
    laravel::abort_unless(posts::is_set_up(), 404)?;
    let coins = Watch::current().await?.coins;
    let posts = posts::latest(&coins).await.map_err(|error| {
        laravel::report(error);

        laravel::abort_with(424, "Posts can't be fetched from X just now.")
    })?;

    Ok(Json(Posts { posts }))
}
