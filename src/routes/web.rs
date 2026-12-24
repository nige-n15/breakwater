use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{approvals, buying, home, live, questions, session, settings};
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
            route.post("/questions/{conversation}/approvals", approvals::store);
        });
    // Outside the group so read-only people can ask and sign out. The assistant's own tools
    // refuse to trade for them.
    route.middleware(Authenticate).group(|route| {
        route.get("/questions", questions::index);
        route.post("/questions", questions::store);
        route.post("/logout", session::destroy);
    });

    route.fallback(async || laravel::abort(404));
}
