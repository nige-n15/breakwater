use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::http::handlers::{
    appearance, approvals, automatic_trading, bots, briefings, buying, home, live, live_bots, live_limit, markets,
    outlook, past_prices, pictures, posts, protection, protection_advice, questions, recovery_codes, releases, session,
    settings, sign_in_code, strategies, strategy_comparisons, strategy_copies, strategy_outlooks, suggestion, trading,
    two_factor, waiting_settings, watchlist,
};
use crate::http::middleware::block_read_only_changes;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", session::create);
        route.post("/login", session::store);
        route.get("/login/code", sign_in_code::create);
        route.post("/login/code", sign_in_code::store);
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
            route.get("/whats-new", releases::index);
            route.post("/live/stop", live::stop);
            route.get("/settings/trading", bots::index);
            route.put("/settings/trading", trading::update);
            route.get("/settings/trading/outlook", outlook::show);
            route.post("/settings/trading/outlook", outlook::store);
            route.post("/settings/trading/past-prices", past_prices::store);
            route.delete("/settings/trading/suggestion", suggestion::destroy);
            route.post("/settings/protection", protection::store);
            route.post("/settings/protection/advice", protection_advice::store);
            route.get("/settings/bots", bots::moved);
            route.post("/settings/bots", bots::store);
            route.put("/settings/bots/{bot}", bots::update);
            route.delete("/settings/bots/{bot}", bots::destroy);
            route.post("/settings/live-bots", live_bots::store);
            route.get("/settings/live-bots/{trader}", trading::edit);
            route.delete("/settings/live-bots/{trader}", live_bots::destroy);
            route.put("/settings/live-limit", live_limit::update);
            route.delete("/settings/trading/waiting", waiting_settings::destroy);
            route.get("/settings/strategies", strategies::index);
            route.post("/settings/strategies", strategies::store);
            route.post("/settings/strategies/comparison", strategy_comparisons::store);
            route.put("/settings/strategies/{strategy}", strategies::update);
            route.delete("/settings/strategies/{strategy}", strategies::destroy);
            route.post("/settings/strategies/{strategy}/copy", strategy_copies::store);
            route.post("/settings/strategies/{strategy}/outlook", strategy_outlooks::store);
            route.post("/automatic-trading", automatic_trading::store);
            route.put("/automatic-trading", automatic_trading::update);
            route.delete("/automatic-trading", automatic_trading::destroy);
            route.post("/questions/{conversation}/approvals", approvals::store);
        });
    // Outside the group so read-only people can ask, have a picture painted, look after their own colours and sign-in, and sign out.
    // The assistant's own tools refuse to trade for them.
    route.middleware(Authenticate).group(|route| {
        route.get("/questions", questions::index);
        route.post("/questions", questions::store);
        // Each one costs a few pence.
        route
            .post("/pictures", pictures::store)
            .middleware(Throttle::per_minute(3).and(Limit::per_day(20)).bucket("pictures"));
        route.get("/settings/appearance", appearance::edit);
        route.put("/settings/appearance", appearance::update);
        route.get("/settings/two-factor", two_factor::edit);
        route.post("/settings/two-factor", two_factor::store);
        // It checks a password, so guessing has to be slow here too.
        route
            .put("/settings/two-factor", two_factor::update)
            .middleware(Throttle::per_minute(5).bucket("two-factor"));
        route.delete("/settings/two-factor", two_factor::destroy);
        route.post("/settings/recovery-codes", recovery_codes::store);
        route.post("/logout", session::destroy);
    });

    route.fallback(async || laravel::abort(404));
}
