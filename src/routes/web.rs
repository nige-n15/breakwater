use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{
    appearance, approvals, briefings, buying, home, live, markets, posts, questions, session, settings, watchlist,
};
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
            route.get("/watchlist", watchlist::show);
            route.put("/watchlist", watchlist::update);
            route.get("/markets", markets::index);
            route.get("/markets/{coin}", markets::show);
            route.put("/briefings", briefings::update);
            route.get("/posts", posts::index);
            route.post("/live/stop", live::stop);
            route.post("/questions/{conversation}/approvals", approvals::store);
        });
    // Outside the group so read-only people can ask, choose their own colours and sign out.
    // The assistant's own tools refuse to trade for them.
    route.middleware(Authenticate).group(|route| {
        route.get("/questions", questions::index);
        route.post("/questions", questions::store);
        route.get("/settings/appearance", appearance::edit);
        route.put("/settings/appearance", appearance::update);
        route.post("/logout", session::destroy);
    });

    route.fallback(async || laravel::abort(404));
}
