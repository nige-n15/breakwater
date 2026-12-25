use app::models::User;
use laravel::testing::prelude::*;
use serde_json::Value;

#[laravel::test]
async fn anyone_signed_in_can_see_what_is_new(app: Application) -> laravel::Result<()> {
    app.get("/whats-new").await.assert_redirect_to("/login");

    let wayne = User::factory().create().await?;
    let page = app
        .get("/whats-new")
        .acting_as(&wayne)
        .await
        .assert_ok()
        .assert_inertia();
    page.component("WhatsNew")
        // A new version needs its own entry, and Cargo.toml has to match it.
        .equals("releases.0.version", env!("CARGO_PKG_VERSION"));

    let releases = page.prop("releases").unwrap().as_array().unwrap();
    let text = |release: &Value, field: &str| release[field].as_str().unwrap().to_owned();
    let headings = include_str!("../CHANGELOG.md").matches("\n## ").count();
    assert_eq!(releases.len(), headings);
    for release in releases {
        assert_eq!(text(release, "day").len(), "2026-12-25".len(), "{release}");
        assert!(!text(release, "name").is_empty(), "{release}");
        assert!(text(release, "notes").contains("<li>"), "{release}");
    }
    assert!(
        releases
            .windows(2)
            .all(|pair| text(&pair[0], "day") >= text(&pair[1], "day"))
    );
    Ok(())
}
