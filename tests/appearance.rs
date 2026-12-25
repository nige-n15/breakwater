use app::models::User;
use laravel::testing::prelude::*;

const CHOSEN: [(&str, &str); 6] = [
    ("main", "#ff00aa"),
    ("accent", "#00ff88"),
    ("cash", "#112233"),
    ("bitcoin", "#ffcc00"),
    ("ethereum", "#445566"),
    ("other", "#778899"),
];

#[laravel::test]
async fn each_person_chooses_their_own_colours(app: Application) -> laravel::Result<()> {
    // New people are read-only, and may still do this.
    let wayne = User::factory().create().await?;
    let nigel = User::factory().create().await?;
    app.get("/settings/appearance")
        .acting_as(&wayne)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Settings")
        .equals("colours", json!(null));

    app.put("/settings/appearance")
        .acting_as(&wayne)
        .form(CHOSEN)
        .await
        .assert_redirect();
    let wayne = User::find_or_fail(wayne.id).await?;
    for page in ["/", "/settings/appearance"] {
        let props = app.get(page).acting_as(&wayne).await.assert_ok().assert_inertia();
        for (name, colour) in CHOSEN {
            props.equals(&format!("colours.{name}"), colour);
        }
    }
    app.get("/")
        .acting_as(&nigel)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("colours", json!(null));
    Ok(())
}

#[laravel::test]
async fn refuses_anything_but_a_colour(app: Application) -> laravel::Result<()> {
    let wayne = User::factory().create().await?;
    for bad in ["", "red", "#fff", "#ff00aa80", "#ff00aa;top:0", "url(//example.com)"] {
        let form = CHOSEN.map(|(name, colour)| (name, if name == "cash" { bad } else { colour }));
        app.put("/settings/appearance")
            .acting_as(&wayne)
            .form(form)
            .await
            .assert_invalid(&["cash"]);
    }
    assert!(User::find_or_fail(wayne.id).await?.colours.is_none());
    Ok(())
}

#[laravel::test]
async fn visitors_must_sign_in_first(app: Application) {
    app.get("/settings/appearance").await.assert_redirect_to("/login");
    app.put("/settings/appearance")
        .form(CHOSEN)
        .await
        .assert_redirect_to("/login");
}
