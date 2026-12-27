//! Pictures of the market's mood. Every price, answer and picture here is made up.

use app::ai::Painter;
use app::ai::painter::Idea;
use app::models::User;
use laravel::ai::{self, Agent};
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::update;
use laravel::testing::prelude::*;

fn market() -> HttpFake {
    client::fake()
        .with("api.alternative.me/*", |_: &Request| {
            client::response().json(json!({ "data": [{ "value": "13", "value_classification": "Extreme Fear" }] }))
        })
        .with("api.kraken.com/*", |request: &Request| {
            let ticker = json!({ "a": ["50000.0"], "b": ["50000.0"], "c": ["50000.0", "1"], "o": "40000.0",
                "h": ["52000.0", "53000.0"], "l": ["39000.0", "38000.0"], "v": ["1", "5"], "p": ["1", "1000"] });
            let pair = |quote: &str| {
                json!({ "altname": "XBT", "base": "XXBT", "quote": quote, "pair_decimals": 1, "status": "online",
                    "ordermin": "0.0001", "costmin": "0.5" })
            };
            let result = match request.url() {
                url if url.contains("AssetPairs") => json!({ "XXBTZGBP": pair("ZGBP"), "XXBTZUSD": pair("ZUSD") }),
                url if url.contains("Assets") => json!({
                    "XXBT": { "altname": "XBT" }, "ZGBP": { "altname": "GBP" }, "ZUSD": { "altname": "USD" },
                }),
                url if url.contains("Ticker") => json!({ "XXBTZGBP": ticker, "XXBTZUSD": ticker }),
                url => panic!("a picture must never call {url}"),
            };
            let sent = laravel::now()
                .timestamp()
                .strftime("%a, %d %b %Y %H:%M:%S GMT")
                .to_string();
            client::response()
                .header("date", &sent)
                .json(json!({ "error": [], "result": result }))
        })
        .prevent_stray_requests()
}

fn idea(title: &str, prompt: &str) -> Idea {
    Idea {
        title: title.into(),
        prose: "It rained.".into(),
        prompt: prompt.into(),
    }
}

#[laravel::test]
async fn paints_the_mood_from_public_figures_for_anyone_signed_in(app: Application) -> laravel::Result<()> {
    let _http = market();
    let mut viewer = User::factory().create().await?;
    update!(viewer { read_only: true }).await?;
    let writer = Painter::fake()
        .reply(idea("The Teapot", "A village in a teapot"))
        .prevent_stray_prompts();
    let painter = ai::fake_images();

    app.post("/pictures").await.assert_redirect();
    writer.assert_not_prompted();

    let seen: serde_json::Value = app.post("/pictures").acting_as(&viewer).await.assert_ok().json();
    assert_eq!(
        (&seen["title"], &seen["prose"]),
        (&json!("The Teapot"), &json!("It rained."))
    );
    assert!(seen["image"].as_str().unwrap().starts_with("data:image/"));
    writer.assert_prompted(|prompt| {
        let text = prompt.text();
        [
            "Extreme Fear",
            "\"price_now\":50000.0",
            "\"percent_change_today\":25.0",
            "\"scene\":",
        ]
        .iter()
        .all(|words| text.contains(words))
    });
    painter.assert_generated(|image| image.prompt == "A village in a teapot");

    Ok(())
}

#[laravel::test]
async fn says_so_when_the_key_is_the_wrong_kind(app: Application) -> laravel::Result<()> {
    let _http = market().with("api.x.ai/*", |_: &Request| {
        client::response()
            .status(400)
            .json(json!({ "code": "invalid", "error": "Incorrect API key provided" }))
    });
    let viewer = User::factory().create().await?;
    let _writer = Painter::fake().reply(idea("A", "B"));

    let body: serde_json::Value = app
        .post("/pictures")
        .header("accept", "application/json")
        .acting_as(&viewer)
        .await
        .assert_status(424)
        .json();
    assert!(body["message"].as_str().unwrap().contains("console.x.ai"), "{body}");

    Ok(())
}

fn without_a_key() -> Application {
    app::testing::configure().with_env("X_API_KEY", "").create()
}

#[laravel::test(app = without_a_key)]
async fn there_is_no_button_without_a_key(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().create().await?;

    app.get("/")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("watch.canPaint", false);
    app.post("/pictures").acting_as(&viewer).await.assert_not_found();

    Ok(())
}
