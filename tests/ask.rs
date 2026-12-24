mod support;

use std::sync::{Arc, Mutex};

use app::ai::assistant::look_at_orders;
use app::ai::{Assistant, chat};
use app::models::{Desk, DeskTrade, Pot, User};
use app::trading::{SCALE, desk, pilot};
use laravel::ai::{Agent, AgentFake, Reply};
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::{Market, ending};

/// Five past midnight on 10 June 2026, with nothing switched on.
fn market(app: &Application) -> Market {
    app.travel_to("2026-06-10T00:05:00Z".parse::<Timestamp>().unwrap());
    let mut market = Market::new();
    let replies = market.clone();
    let http = client::fake()
        // The person's own account has its own tests.
        .with("api.kraken.com/0/private/*", |_: &Request| {
            client::response().status(502).body("Bad gateway")
        })
        .with("api.kraken.com/*", move |request: &Request| replies.reply(request))
        .prevent_stray_requests();
    market.1 = Some(Arc::new(http));
    market
}

async fn person(read_only: bool) -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user { read_only: read_only }).await?;
    Ok(user)
}

/// What Claude will do, one list for each time it is asked.
fn claude<const N: usize>(turns: [Vec<Reply>; N]) -> AgentFake<Assistant> {
    let mut fake = Assistant::fake();
    for turn in turns {
        fake = fake.script(turn);
    }
    fake.prevent_stray_prompts()
}

async fn ask(app: &Application, user: &User, question: &str, conversation: Option<&str>) -> Value {
    app.post("/questions")
        .acting_as(user)
        .json(json!({ "question": question, "conversation": conversation }))
        .await
        .assert_ok()
        .json()
}

fn id(chat: &Value) -> &str {
    chat["conversation"].as_str().unwrap()
}

fn answers(chat: &Value, yes: bool) -> Value {
    let waiting = chat["waiting"].as_array().unwrap();
    assert!(!waiting.is_empty());
    let answers: serde_json::Map<_, _> = waiting
        .iter()
        .map(|trade| (trade["id"].as_str().unwrap().to_owned(), json!(yes)))
        .collect();
    json!({ "answers": answers })
}

fn approvals(chat: &Value) -> String {
    format!("/questions/{}/approvals", id(chat))
}

fn buy(pounds: i64) -> Reply {
    Reply::call("buy_with_practice_money", json!({ "pounds": pounds }))
}

#[laravel::test]
async fn anyone_signed_in_can_ask_and_find_the_chat_again(app: Application) -> laravel::Result<()> {
    let market = market(&app);
    market.closes(ending(50_001));
    let viewer = person(true).await?;
    let fake = claude([vec![
        Reply::call("analyse_market", json!({ "days": 90 })),
        Reply::call("look_at_accounts", json!({})),
        Reply::text("Bitcoin is just above its average."),
    ]]);
    app.get("/questions").await.assert_redirect_to("/login");
    let chat = ask(&app, &viewer, "How is Bitcoin?", None).await;
    fake.assert_tool_called("analyse_market");
    fake.assert_tool_called("look_at_accounts");

    let again = app.get("/questions").acting_as(&viewer).await.assert_ok().json();
    assert_eq!(chat, again);
    let lines: Vec<_> = again["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (&m["mine"], &m["text"]))
        .collect();
    assert_eq!(
        lines,
        [
            (&json!(true), &json!("How is Bitcoin?")),
            (&json!(false), &json!("Bitcoin is just above its average."))
        ]
    );
    Ok(())
}

#[laravel::test]
async fn a_trade_happens_only_after_yes_and_only_once(app: Application) -> laravel::Result<()> {
    let market = market(&app);
    let owner = person(false).await?;
    let _claude = claude([
        vec![buy(40)],
        vec![Reply::text("Bought.")],
        vec![Reply::call("sell_practice_bitcoin", json!({}))],
        vec![Reply::text("Sold.")],
    ]);
    let chat = ask(&app, &owner, "Buy £40", None).await;
    assert_eq!(chat["waiting"][0]["real"], false);
    assert!(
        chat["waiting"][0]["text"]
            .as_str()
            .unwrap()
            .contains("£40 of practice money")
    );
    assert_eq!(Desk::query().count().await?, 0);

    let yes = answers(&chat, true);
    let url = approvals(&chat);
    let done = app.post(&url).acting_as(&owner).json(&yes).await.assert_ok().json();
    assert_eq!((&done["waiting"], &done["problem"]), (&json!([]), &Value::Null));
    app.post(&url).acting_as(&owner).json(&yes).await.assert_status(409);

    let desk = Desk::find_or_fail(1).await?;
    let spent = 200 * SCALE - desk.cash;
    assert!(spent <= 40 * SCALE && spent > 40 * SCALE - SCALE / 100);
    assert!(desk.units > 0);
    assert_eq!((DeskTrade::query().count().await?, Pot::query().count().await?), (1, 0));

    market.price(80_000);
    app.travel(5.minutes());
    pilot::tick().await?;
    let now = Desk::find_or_fail(1).await?;
    assert!(now.value > desk.value + 30 * SCALE);
    assert_eq!(
        (now.units, Pot::query().count().await?),
        (desk.units, 0),
        "the rule must leave it alone"
    );
    app.get("/")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("desk.start", 200.0)
        .has_count("desk.trades", 1);

    let chat = ask(&app, &owner, "Sell it", Some(id(&chat))).await;
    app.post(&url)
        .acting_as(&owner)
        .json(answers(&chat, true))
        .await
        .assert_ok();
    let desk = Desk::find_or_fail(1).await?;
    assert!(desk.units == 0 && desk.cash > 230 * SCALE);
    Ok(())
}

#[laravel::test]
async fn no_a_late_yes_and_the_wrong_trade_all_leave_the_money_alone(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    let owner = person(false).await?;
    let _claude = claude([
        vec![buy(40)],
        vec![Reply::text("Nothing was bought.")],
        vec![buy(50)],
        vec![Reply::text("What next?")],
        vec![buy(60)],
    ]);
    let chat = ask(&app, &owner, "Buy £40", None).await;
    let url = approvals(&chat);
    let old = answers(&chat, true);
    app.post(&url)
        .acting_as(&owner)
        .json(answers(&chat, false))
        .await
        .assert_ok()
        .assert_json_count_at("waiting", 0);

    let chat = ask(&app, &owner, "Buy £50", Some(id(&chat))).await;
    app.post(&url).acting_as(&owner).json(&old).await.assert_status(409);
    app.travel(11.minutes());
    app.get("/questions")
        .acting_as(&owner)
        .await
        .assert_json_count_at("waiting", 0);
    app.post(&url)
        .acting_as(&owner)
        .json(answers(&chat, true))
        .await
        .assert_status(409);

    // Asking something else drops the trade nobody answered.
    let chat = ask(&app, &owner, "Never mind", Some(id(&chat))).await;
    assert_eq!((&chat["waiting"], &chat["problem"]), (&json!([]), &Value::Null));
    ask(&app, &owner, "Buy £60", None).await;
    assert_eq!(Desk::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn view_only_people_and_other_people_cannot_trade_through_the_chat(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    let (owner, viewer, other) = (person(false).await?, person(true).await?, person(false).await?);
    let _claude = claude([
        vec![
            buy(40),
            Reply::call("sell_real_bitcoin_and_stop", json!({})),
            Reply::text("You can only look."),
        ],
        vec![buy(40)],
    ]);
    let chat = ask(&app, &viewer, "Buy £40", None).await;
    assert_eq!(chat["waiting"], json!([]));

    let chat = ask(&app, &owner, "Buy £40", None).await;
    let (url, yes) = (approvals(&chat), answers(&chat, true));
    app.post(&url).acting_as(&viewer).json(&yes).await.assert_forbidden();
    app.post(&url).acting_as(&other).json(&yes).await.assert_not_found();
    app.post("/questions")
        .acting_as(&other)
        .json(json!({ "question": "Hello", "conversation": id(&chat) }))
        .await
        .assert_not_found();
    app.get("/questions")
        .acting_as(&other)
        .await
        .assert_json_count_at("messages", 0);
    assert_eq!(Desk::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn it_cannot_spend_more_practice_money_than_there_is(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    let owner = person(false).await?;
    let _claude = claude([vec![buy(201)], vec![Reply::text("There isn't enough.")]]);
    let chat = ask(&app, &owner, "Buy £201", None).await;
    assert!(
        chat["waiting"][0]["text"]
            .as_str()
            .unwrap()
            .contains("only £200 of practice cash")
    );
    app.post(approvals(&chat))
        .acting_as(&owner)
        .json(answers(&chat, true))
        .await
        .assert_ok();
    assert_eq!(
        (Desk::query().count().await?, DeskTrade::query().count().await?),
        (0, 0)
    );
    Ok(())
}

#[laravel::test]
async fn looks_up_trades_from_a_day_onwards_in_uk_time(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    desk::buy(40).await?;
    app.travel(1.days());
    desk::buy(50).await?;
    let look =
        async |since: Option<&str>| look_at_orders("practice".into(), None, since.map(str::to_owned), None).await;

    assert_eq!(look(None).await?["orders"].as_array().unwrap().len(), 2);
    let found = look(Some("2026-06-11")).await?;
    assert_eq!(found["orders"].as_array().unwrap().len(), 1);
    assert_eq!(found["time_now"], "11 June 2026, 01:05");
    assert!(look(Some("last week")).await.is_err());

    let first = &look(None).await?["orders"][1];
    assert_eq!((&first["order"], &first["side"]), (&json!(1), &json!("Buy")));
    assert_eq!(first["time"], "10 June 2026, 01:05");
    // 40,010 plus 0.05%, rounded up to the next 0.1.
    assert_eq!(first["price_pounds"], 40_030.1);
    assert_eq!(
        (&first["amount_pounds"], &first["fee_pounds"]),
        (&json!(39.68), &json!(0.32))
    );
    assert_eq!(first["cash_after_pounds"], 160.0);
    Ok(())
}

#[laravel::test]
async fn old_chats_are_deleted(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    let viewer = person(true).await?;
    let _claude = claude([vec![Reply::text("Hello.")]]);
    ask(&app, &viewer, "Hello", None).await;
    app.travel(89.days());
    chat::prune().await?;
    app.get("/questions")
        .acting_as(&viewer)
        .await
        .assert_json_count_at("messages", 2);
    app.travel(2.days());
    chat::prune().await?;
    app.get("/questions")
        .acting_as(&viewer)
        .await
        .assert_json_count_at("messages", 0);
    Ok(())
}

/// Runs the real Claude client against a pretend Anthropic, to check exactly what is sent.
#[laravel::test]
async fn sends_claude_only_what_it_accepts(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-06-10T00:05:00Z".parse::<Timestamp>().unwrap());
    let sent: Arc<Mutex<Vec<Value>>> = Arc::default();
    let log = sent.clone();
    let _http = client::fake()
        .with("api.anthropic.com/*", move |request: &Request| {
            assert_eq!(request.header("x-api-key"), Some("test-key"));
            let mut sent = log.lock().unwrap();
            sent.push(request.data().clone());
            let thinking = json!({ "type": "thinking", "thinking": "", "signature": "abc" });
            let (reason, content) = match sent.len() {
                1 => (
                    "tool_use",
                    json!({ "type": "tool_use", "id": "toolu_1", "name": "look_at_accounts", "input": {} }),
                ),
                4 => ("refusal", json!({ "type": "text", "text": "" })),
                5 => {
                    return client::response()
                        .status(529)
                        .json(json!({ "error": { "type": "overloaded_error", "message": "secret" } }));
                }
                _ => ("end_turn", json!({ "type": "text", "text": "All is well." })),
            };
            client::response().json(json!({
                "id": "msg_1", "model": "claude-opus-5-6", "content": [thinking, content],
                "stop_reason": reason, "usage": { "input_tokens": 1, "output_tokens": 1 },
            }))
        })
        .prevent_stray_requests();
    let mut viewer = person(true).await?;
    let chat = ask(&app, &viewer, "How am I doing?", None).await;
    ask(&app, &viewer, "And now?", Some(id(&chat))).await;
    let refused = ask(&app, &viewer, "Something odd", Some(id(&chat))).await;
    assert!(refused["problem"].as_str().unwrap().contains("can't help with that"));
    viewer = person(true).await?;
    let failed = ask(&app, &viewer, "Hello?", None).await;
    assert!(failed["problem"].as_str().unwrap().contains("can't answer just now"));

    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 5);
    for body in sent.iter() {
        assert_eq!(
            (&body["model"], &body["max_tokens"]),
            (&json!("claude-opus-5-6"), &json!(16_000))
        );
        for refused in ["temperature", "top_p", "thinking", "tool_choice"] {
            assert!(body.get(refused).is_none(), "{refused}");
        }
        assert_eq!(
            (&body["system"], &body["tools"]),
            (&sent[0]["system"], &sent[0]["tools"])
        );
        assert_eq!(body["tools"].as_array().unwrap().len(), 6);
        assert_eq!(body["messages"][0]["role"], "user");
        assert!(!body["messages"].to_string().contains("signature"));
    }
    assert_eq!(sent[1]["messages"][2]["content"][0]["type"], "tool_result");
    Ok(())
}
