use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::{ai, routes, trading};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).health("/up");
        })
        .with_middleware(|middleware, _| {
            // Coolify's proxy is the only way in, and its address changes between deploys.
            middleware.trust_proxies(["*"]);
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
        // Runs inside the web server, so there is no separate scheduler to host.
        .with_ticks(|ticks, _| {
            ticks
                .every(trading::CHECK_MINUTES.minutes(), trading::pilot::tick)
                .name("pilot")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(trading::CHECK_MINUTES.minutes(), trading::live::tick)
                .name("live")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(trading::CHECK_MINUTES.minutes(), trading::trader::tick)
                .name("automatic trading")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(trading::CHECK_MINUTES.minutes(), trading::bots::tick)
                .name("practice bots")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), trading::portfolio::tick)
                .name("kraken account")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), trading::history::tick)
                .name("past prices")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), ai::watcher::tick)
                .name("market comments")
                .when(|host| host.is_server());
            ticks
                .every(1.day(), ai::chat::prune)
                .name("old chats")
                .immediately()
                .when(|host| host.is_server());
        })
}

pub fn create() -> Application {
    configure().create()
}
