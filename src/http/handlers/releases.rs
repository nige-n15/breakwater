use std::sync::LazyLock;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::User;

#[derive(Serialize)]
struct Release {
    version: &'static str,
    day: &'static str,
    name: &'static str,
    /// HTML, made from our own file only.
    notes: String,
}

/// Built into the app, so the page always describes the version that is running.
static RELEASES: LazyLock<Vec<Release>> = LazyLock::new(|| {
    let changelog = parse_changelog::parse(include_str!("../../../CHANGELOG.md")).unwrap_or_default();

    changelog
        .values()
        .map(|release| {
            let mut title = release.title.splitn(3, " - ").skip(1);

            Release {
                version: release.version,
                day: title.next().unwrap_or_default(),
                name: title.next().unwrap_or_default(),
                notes: markdown::to_html(release.notes),
            }
        })
        .collect()
});

pub async fn index(user: Authenticated<User>) -> Page {
    inertia::render("WhatsNew", props! { colours => &user.colours, releases => &*RELEASES })
}
