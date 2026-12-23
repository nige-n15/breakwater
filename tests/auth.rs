use app::models::{Control, User};
use laravel::model::create;
use laravel::testing::prelude::*;

const PASSWORD: &str = "correct horse battery";

async fn wayne(read_only: bool) -> laravel::Result<User> {
    create!(User {
        name: "Wayne",
        email: "wayne@example.com",
        password: PASSWORD,
        read_only
    })
    .await
}

async fn find(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

#[laravel::test]
async fn visitors_see_only_the_sign_in_page(app: Application) {
    app.get("/").await.assert_redirect_to("/login");
    app.put("/buying")
        .form([("on", "1")])
        .await
        .assert_redirect_to("/login");
    app.get("/login").await.assert_ok();
    app.get("/up").await.assert_ok();
    for path in ["/register", "/forgot-password"] {
        app.get(path).await.assert_not_found();
    }
}

#[laravel::test]
async fn people_can_sign_in_and_out(app: Application) -> laravel::Result<()> {
    let wayne = wayne(true).await?;
    app.post("/login")
        .form([("email", "Wayne@Example.com"), ("password", PASSWORD)])
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&wayne);
    app.post("/logout")
        .acting_as(&wayne)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn repeated_guesses_are_slowed_down(app: Application) -> laravel::Result<()> {
    wayne(true).await?;
    for _ in 0..5 {
        app.post("/login")
            .form([("email", "wayne@example.com"), ("password", "wrong")])
            .await
            .assert_invalid_messages(&[("email", "don't match")])
            .assert_guest();
    }
    app.post("/login")
        .form([("email", "wayne@example.com"), ("password", PASSWORD)])
        .await
        .assert_invalid(&["email"])
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn read_only_people_can_look_but_not_change_anything(app: Application) -> laravel::Result<()> {
    let viewer = wayne(true).await?;
    app.get("/").acting_as(&viewer).await.assert_ok();
    app.put("/buying")
        .acting_as(&viewer)
        .form([("on", "1")])
        .await
        .assert_forbidden();
    assert!(!Control::find_or_fail(1).await?.buying);

    let owner = User::factory().create().await?;
    app.command(&format!("user:add {} --full-access", owner.email))
        .expects_question("Name", "Owner")
        .expects_password("Password (at least 12 characters)", PASSWORD)
        .await
        .assert_successful();
    let owner = find(&owner.email).await?;
    app.put("/buying")
        .acting_as(&owner)
        .form([("on", "1")])
        .await
        .assert_redirect();
    assert!(Control::find_or_fail(1).await?.buying);
    app.put("/buying")
        .acting_as(&owner)
        .form([("on", "0")])
        .await
        .assert_redirect();
    assert!(!Control::find_or_fail(1).await?.buying);
    Ok(())
}

async fn add(app: &Application, arguments: &str) {
    app.command(&format!("user:add {arguments}"))
        .expects_question("Name", "Someone")
        .expects_password("Password (at least 12 characters)", "a brand new password")
        .await
        .assert_successful();
}

#[laravel::test]
async fn new_people_are_read_only_and_a_password_reset_keeps_their_access(app: Application) -> laravel::Result<()> {
    add(&app, "Viewer@example.com").await;
    add(&app, "owner@example.com --full-access").await;
    assert!(find("viewer@example.com").await?.read_only);
    assert!(!find("owner@example.com").await?.read_only);

    add(&app, "viewer@example.com").await;
    add(&app, "owner@example.com").await;
    assert!(find("viewer@example.com").await?.read_only);
    assert!(!find("owner@example.com").await?.read_only);
    add(&app, "owner@example.com --read-only").await;
    assert!(find("owner@example.com").await?.read_only);
    assert_eq!(User::query().count().await?, 2);

    app.command("user:add owner@example.com --read-only --full-access")
        .await
        .assert_failed();
    app.command("user:add not-an-email").await.assert_failed();
    Ok(())
}

#[laravel::test]
async fn resetting_a_password_replaces_the_old_one(app: Application) -> laravel::Result<()> {
    let wayne = wayne(true).await?;
    add(&app, "wayne@example.com").await;
    for (password, works) in [(PASSWORD, false), ("a brand new password", true)] {
        let response = app
            .post("/login")
            .form([("email", "wayne@example.com"), ("password", password)])
            .await;
        if works {
            response.assert_authenticated_as(&wayne);
        } else {
            response.assert_guest();
        }
    }
    Ok(())
}
