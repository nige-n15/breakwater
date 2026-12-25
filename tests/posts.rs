//! Posts from X. Every answer here is made up.

use std::sync::{Arc, Mutex};

use app::models::{User, Watch};
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

type Answer = Arc<Mutex<(u16, Value)>>;

fn x(answer: Value) -> (Answer, HttpFake) {
    let answer = Arc::new(Mutex::new((200, answer)));
    let replies = answer.clone();
    let http = client::fake()
        .with("api.x.com/*", move |_: &Request| {
            let (status, body) = replies.lock().unwrap().clone();
            client::response().status(status).json(body)
        })
        .prevent_stray_requests();
    (answer, http)
}

fn post(id: &str, minute: u32, text: &str, entities: Value) -> Value {
    json!({
        "id": id, "author_id": "7", "text": text, "entities": entities,
        "created_at": format!("2026-06-10T09:{minute:02}:00.000Z"),
    })
}

fn page(posts: Vec<Value>) -> Value {
    json!({
        "data": posts,
        "includes": { "users": [{
            "id": "7", "name": "Example News", "username": "examplenews",
            "profile_image_url": "https://pbs.twimg.com/profile_images/1/a_normal.jpg",
        }] },
        "meta": { "result_count": 1 },
    })
}

async fn ask(app: &Application) -> laravel::Result<Value> {
    let viewer = User::factory().create().await?;
    Ok(app.get("/posts").acting_as(&viewer).await.assert_ok().json())
}

#[laravel::test]
async fn shows_posts_newest_first_with_everything_linked(app: Application) -> laravel::Result<()> {
    let text = "$BTC &amp; $BTCX: read @Example on #Bitcoin https://t.co/abc";
    let entities = json!({
        "cashtags": [{ "tag": "BTC" }, { "tag": "BTCX" }],
        "mentions": [{ "username": "Example" }],
        "hashtags": [{ "tag": "Bitcoin" }],
        "urls": [{ "url": "https://t.co/abc", "display_url": "example.com/story" }],
    });
    let mut paid = post("3", 30, "Buy this coin", json!({}));
    paid["paid_partnership"] = json!(true);
    let mut stranger = post("4", 40, "Who is this?", json!({}));
    stranger["author_id"] = json!("8");
    let (_, http) = x(page(vec![
        post("1", 10, "Older", Value::Null),
        post("2", 20, text, entities),
        paid,
        stranger,
    ]));

    let seen = ask(&app).await?;
    assert_eq!(
        seen["posts"].as_array().unwrap().len(),
        2,
        "no adverts, and nobody unnamed"
    );
    let first = &seen["posts"][0];
    assert_eq!(
        (&first["id"], &first["username"], &first["time"]),
        (&json!("2"), &json!("examplenews"), &json!(1_781_083_200))
    );
    assert_eq!(
        first["parts"],
        json!([
            { "text": "$BTC", "link": "https://x.com/search?q=%24BTC" },
            { "text": " & ", "link": null },
            { "text": "$BTCX", "link": "https://x.com/search?q=%24BTCX" },
            { "text": ": read ", "link": null },
            { "text": "@Example", "link": "https://x.com/Example" },
            { "text": " on ", "link": null },
            { "text": "#Bitcoin", "link": "https://x.com/hashtag/Bitcoin" },
            { "text": " ", "link": null },
            { "text": "example.com/story", "link": "https://t.co/abc" },
        ])
    );
    http.assert_sent(|request| {
        let url = request.url().replace("%20", "+");
        request.has_header("authorization", "Bearer test-key")
            && url.contains("max_results=10")
            && url.contains("from%3ACoinDesk")
            && url.contains("Bitcoin+OR+%24BTC")
            && url.contains("-is%3Aretweet")
    });
    Ok(())
}

#[laravel::test]
async fn asks_x_rarely_because_every_post_costs_money(app: Application) -> laravel::Result<()> {
    let (answer, http) = x(page(vec![post("1", 10, "Hello", Value::Null)]));
    ask(&app).await?;
    ask(&app).await?;
    http.assert_sent_count(1);

    // Deleted on X, so it goes from here too.
    answer.lock().unwrap().1 = json!({ "meta": { "result_count": 0 } });
    app.travel(31.minutes());
    assert_eq!(ask(&app).await?["posts"], json!([]));
    http.assert_sent_count(2);

    // Other coins are another search.
    let mut watch = Watch::current().await?;
    update!(watch {
        coins: vec!["SOL".to_owned(), "1INCH".to_owned()]
    })
    .await?;
    ask(&app).await?;
    http.assert_sent_count(3);
    http.assert_sent(|request| request.url().contains("%221INCH%22") && !request.url().contains("%241INCH"));
    Ok(())
}

#[laravel::test]
async fn leaves_x_alone_for_a_while_after_a_failure(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().create().await?;
    let (answer, http) = x(page(vec![post("1", 10, "Hello", Value::Null)]));
    // Out of credit.
    answer.lock().unwrap().0 = 402;
    for _ in 0..3 {
        app.get("/posts").acting_as(&viewer).await.assert_status(424);
    }
    http.assert_sent_count(1);
    answer.lock().unwrap().0 = 200;
    app.travel(6.minutes());
    assert_eq!(ask(&app).await?["posts"].as_array().unwrap().len(), 1);
    Ok(())
}

#[laravel::test]
async fn the_longest_watchlist_still_fits_xs_limit(app: Application) -> laravel::Result<()> {
    let (_, http) = x(page(vec![]));
    let mut watch = Watch::current().await?;
    let coins: Vec<String> = (0..12).map(|i| format!("LONGCOIN{i:04}")).collect();
    update!(watch {
        coins: [vec!["XBT".to_owned()], coins].concat()
    })
    .await?;
    for _ in 0..3 {
        let mut watch = Watch::current().await?;
        let coins = [watch.coins.to_vec(), vec!["SOL".into(), "DOT".into(), "LINK".into()]].concat();
        update!(watch { coins: coins }).await?;
    }
    ask(&app).await?;
    http.assert_sent(|request| {
        let query = request.url().split("query=").nth(1).unwrap().split('&').next().unwrap();
        // Every escaped character takes three.
        let length = query.len() - 2 * query.matches('%').count();
        (300..=512).contains(&length) && query.contains("Bitcoin")
    });
    Ok(())
}

fn without_a_key() -> Application {
    app::testing::configure().with_env("X_BEARER_TOKEN", "").create()
}

#[laravel::test(app = without_a_key)]
async fn needs_a_key(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().create().await?;
    app.get("/posts").acting_as(&viewer).await.assert_not_found();
    app.get("/")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals("watch.canShowPosts", false);
    Ok(())
}
