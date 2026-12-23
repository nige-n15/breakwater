use laravel::prelude::*;
use laravel::task;

use crate::models::{Fund, User};
use crate::trading::live;

/// The website can stop real trading. Only the terminal can start it.
pub async fn stop(_user: Authenticated<User>) -> laravel::Result<Redirect> {
    laravel::abort_if(Fund::find(1).await?.is_none(), 404)?;
    // Runs on its own, so closing the browser cannot interrupt a sale.
    task::spawn(live::stop()).await??;

    Ok(Redirect::back())
}
