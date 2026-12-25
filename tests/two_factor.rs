//! Two-step sign-in: setting it up, signing in with it, and getting back in without the phone.

use app::models::User;
use hmac::{Hmac, KeyInit, Mac};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha1::Sha1;

const PASSWORD: &str = "correct horse battery";

/// What the person's authenticator app would show, worked out separately from the app's own code.
fn phone(key: &str) -> String {
    let bits: String = key
        .chars()
        .map(|letter| "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".find(letter).unwrap())
        .map(|five| format!("{five:05b}"))
        .collect();
    let bytes: Vec<u8> = (0..bits.len() / 8)
        .map(|at| u8::from_str_radix(&bits[at * 8..at * 8 + 8], 2).unwrap())
        .collect();
    let step = laravel::now().timestamp().as_second() / 30;
    let mut mac = Hmac::<Sha1>::new_from_slice(&bytes).unwrap();
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let at = usize::from(digest[19] & 15);
    let number = digest[at..at + 4]
        .iter()
        .fold(0_u64, |all, &byte| all << 8 | u64::from(byte));
    format!("{:06}", (number & 0x7fff_ffff) % 1_000_000)
}

async fn wayne() -> laravel::Result<User> {
    create!(User {
        name: "Wayne",
        email: "wayne@example.com",
        password: PASSWORD,
        read_only: true
    })
    .await
}

async fn reload(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

fn key(user: &User) -> String {
    user.two_factor_key.as_ref().unwrap().to_string()
}

/// Turns it on, and returns the recovery codes shown.
async fn turn_on(app: &Application, user: &User) -> laravel::Result<(User, Vec<String>)> {
    app.post("/settings/two-factor")
        .acting_as(user)
        .await
        .assert_redirect_to("/settings/two-factor");
    let user = reload(user).await?;
    let done = app
        .put("/settings/two-factor")
        .acting_as(&user)
        .form([("password", PASSWORD), ("code", &phone(&key(&user)))])
        .await;
    done.assert_redirect_to("/settings/two-factor");
    let user = reload(&user).await?;
    assert!(user.has_two_factor());
    let page = app
        .get("/settings/two-factor")
        .with_cookies_from(&done)
        .await
        .assert_inertia();
    page.equals("left", 10).has_count("codes", 10);
    let codes: Vec<String> = serde_json::from_value(page.prop("codes").unwrap().clone()).unwrap();
    // They are gone once the page is opened again.
    let again = app.get("/settings/two-factor").with_cookies_from(&done).await;
    again.assert_inertia().equals("codes", Value::Null);
    // Codes work once, so the next one is needed to sign in.
    app.travel(1.minutes());
    Ok((user, codes))
}

async fn password(app: &Application) -> TestResponse {
    app.post("/login")
        .form([("email", "wayne@example.com"), ("password", PASSWORD)])
        .await
}

#[laravel::test]
async fn nothing_changes_until_a_code_from_the_app_has_worked(app: Application) -> laravel::Result<()> {
    let user = wayne().await?;
    app.post("/settings/two-factor").acting_as(&user).await;
    let user = reload(&user).await?;
    let page = app.get("/settings/two-factor").acting_as(&user).await.assert_inertia();
    page.component("TwoFactor")
        .equals("on", false)
        .equals("setup.key", key(&user))
        .equals("codes", Value::Null);
    for (secret, code, field) in [(PASSWORD, "000000", "code"), ("wrong", &phone(&key(&user)), "password")] {
        app.put("/settings/two-factor")
            .acting_as(&user)
            .form([("password", secret), ("code", code)])
            .await
            .assert_invalid(&[field]);
    }
    assert!(!reload(&user).await?.has_two_factor());
    password(&app).await.assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn signing_in_needs_the_password_and_then_the_code(app: Application) -> laravel::Result<()> {
    let (user, _) = turn_on(&app, &wayne().await?).await?;
    let half = password(&app).await;
    half.assert_redirect_to("/login/code").assert_guest();
    app.get("/").with_cookies_from(&half).await.assert_redirect_to("/login");
    app.get("/login/code")
        .with_cookies_from(&half)
        .await
        .assert_inertia()
        .component("SignInCode");

    let code = phone(&key(&user));
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    let send =
        |code: String, from: &TestResponse| app.post("/login/code").with_cookies_from(from).form([("code", code)]);
    send(spaced, &half)
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);

    // Someone who saw it being typed can't use it again.
    let half = password(&app).await;
    send(code, &half).await.assert_invalid(&["code"]).assert_guest();
    // One from ten minutes ago is no use either.
    let old = phone(&key(&user));
    app.travel(9.minutes());
    send(old, &half).await.assert_invalid(&["code"]).assert_guest();
    // After ten minutes the password is needed again.
    app.travel(2.minutes());
    send(phone(&key(&user)), &half)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    // A code is worth nothing without the password first.
    app.post("/login/code")
        .form([("code", phone(&key(&user)))])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.get("/login/code").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn five_wrong_codes_mean_a_fifteen_minute_wait(app: Application) -> laravel::Result<()> {
    let (user, codes) = turn_on(&app, &wayne().await?).await?;
    let half = password(&app).await;
    let send =
        |code: String, from: &TestResponse| app.post("/login/code").with_cookies_from(from).form([("code", code)]);
    for _ in 0..4 {
        send("000000".into(), &half)
            .await
            .assert_invalid_messages(&[("code", "didn't work")]);
    }
    for code in ["000000".to_owned(), phone(&key(&user)), codes[0].clone()] {
        send(code, &half)
            .await
            .assert_invalid_messages(&[("code", "in 15 minutes")])
            .assert_guest();
    }
    // Starting again doesn't get around it.
    let half = password(&app).await;
    send(phone(&key(&user)), &half).await.assert_invalid(&["code"]);
    app.travel(16.minutes());
    let half = password(&app).await;
    send(phone(&key(&user)), &half).await.assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn a_recovery_code_works_once_without_the_phone(app: Application) -> laravel::Result<()> {
    let (user, codes) = turn_on(&app, &wayne().await?).await?;
    let saved = laravel::db::table("users")
        .select(["recovery_codes"])
        .first::<(String,)>()
        .await?;
    assert!(
        !saved.unwrap().0.contains(&codes[0][..5]),
        "only hashes are kept, and encrypted"
    );
    for (code, works) in [
        (codes[0].to_lowercase(), true),
        (codes[0].clone(), false),
        (codes[1].clone(), true),
    ] {
        let half = password(&app).await;
        let answer = app
            .post("/login/code")
            .with_cookies_from(&half)
            .form([("code", code)])
            .await;
        if works {
            answer.assert_authenticated_as(&user);
        } else {
            answer.assert_invalid(&["code"]).assert_guest();
        }
    }
    assert_eq!(reload(&user).await?.recovery_codes.unwrap().len(), 8);

    // New ones replace every old one.
    app.post("/settings/recovery-codes")
        .acting_as(&user)
        .form([("code", codes[2].as_str())])
        .await
        .assert_redirect_to("/settings/two-factor")
        .assert_session_present("recovery_codes");
    assert_eq!(reload(&user).await?.recovery_codes.unwrap().len(), 10);
    let half = password(&app).await;
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", codes[3].as_str())])
        .await
        .assert_invalid(&["code"]);
    Ok(())
}

#[laravel::test]
async fn turning_it_on_signs_out_everywhere_else(app: Application) -> laravel::Result<()> {
    let user = wayne().await?;
    let elsewhere = password(&app).await;
    elsewhere.assert_authenticated_as(&user);
    app.get("/settings/appearance")
        .with_cookies_from(&elsewhere)
        .await
        .assert_ok();
    turn_on(&app, &user).await?;
    app.get("/settings/appearance")
        .with_cookies_from(&elsewhere)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn turning_it_off_needs_a_code(app: Application) -> laravel::Result<()> {
    let (user, _) = turn_on(&app, &wayne().await?).await?;
    app.post("/settings/two-factor")
        .acting_as(&user)
        .await
        .assert_status(409);
    app.delete("/settings/two-factor")
        .acting_as(&user)
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"]);
    assert!(reload(&user).await?.has_two_factor());
    app.delete("/settings/two-factor")
        .acting_as(&user)
        .form([("code", phone(&key(&user)))])
        .await
        .assert_redirect_to("/settings/two-factor");
    let user = reload(&user).await?;
    assert!(!user.has_two_factor() && user.two_factor_key.is_none() && user.recovery_codes.is_none());
    password(&app).await.assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn the_terminal_can_let_someone_back_in(app: Application) -> laravel::Result<()> {
    let (user, _) = turn_on(&app, &wayne().await?).await?;
    let question = "Are you sure it is really wayne@example.com asking? They will only need their password to sign in.";
    app.command("user:reset-two-factor wayne@example.com")
        .expects_confirmation(question, false)
        .await
        .assert_failed();
    assert!(reload(&user).await?.has_two_factor());
    app.command("user:reset-two-factor Wayne@Example.com")
        .expects_confirmation(question, true)
        .await
        .assert_successful();
    password(&app).await.assert_authenticated_as(&reload(&user).await?);
    Ok(())
}

#[laravel::test]
async fn setting_it_up_is_no_way_to_guess_a_password(app: Application) -> laravel::Result<()> {
    let user = wayne().await?;
    app.post("/settings/two-factor").acting_as(&user).await;
    let guess = async |password: &str| {
        app.put("/settings/two-factor")
            .acting_as(&user)
            .form([("password", password), ("code", "000000")])
            .await
    };
    for _ in 0..5 {
        guess("wrong").await.assert_invalid(&["password"]);
    }
    guess(PASSWORD).await.assert_status(429);
    Ok(())
}
