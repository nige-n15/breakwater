use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{buying, home, live, session, settings};
use crate::http::middleware::block_read_only_changes;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", session::create);
        route.post("/login", session::store);
    });

    route
        .middleware((Authenticate, block_read_only_changes))
        .group(|route| {
            route.get("/", home::show);
            route.put("/buying", buying::update);
            route.put("/settings", settings::update);
            route.post("/live/stop", live::stop);
        });
    // Outside the group so read-only people can sign out.
    route.post("/logout", session::destroy).middleware(Authenticate);

    route.fallback(async || laravel::abort(404));
}
