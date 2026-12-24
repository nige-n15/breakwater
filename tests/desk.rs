//! The trading desk: market prices, the chosen currency, and the assistant's regular comments.

use std::sync::{Arc, Mutex};

use app::ai::Watcher;
use app::ai::watcher::{self, Report};
use app::models::{Briefing, User, Watch};
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

/// One request path and query for each call made.
type Calls = Arc<Mutex<Vec<String>>>;

fn market(app: &Application) -> (HttpFake, Calls) {
    app.travel_to("2026-06-10T12:00:00Z".parse::<Timestamp>().unwrap());
    let calls = Calls::default();
    let log = calls.clone();
    let http = client::fake()
        .with("api.alternative.me/*", |_: &Request| {
            client::response().json(json!({ "data": [{ "value": "13", "value_classification": "Extreme Fear" }] }))
        })
        .with("api.kraken.com/*", move |request: &Request| {
            log.lock()
                .unwrap()
                .push(request.url().split("/0/").nth(1).unwrap().to_owned());
            reply(request)
        })
        .prevent_stray_requests();
    (http, calls)
}

fn reply(request: &Request) -> FakeResponse {
    let url = request.url().replace("%2C", ",");
    let endpoint = url.rsplit('/').next().unwrap().split('?').next().unwrap();
    let now = laravel::now().timestamp().as_second();
    let pair = url.split("pair=").nth(1).unwrap_or("").split('&').next().unwrap();
    let result = match endpoint {
        "Assets" => json!({
            "XXBT": { "altname": "XBT" }, "XETH": { "altname": "ETH" }, "SOL": { "altname": "SOL" },
            "ZGBP": { "altname": "GBP" }, "ZUSD": { "altname": "USD" }, "USDT": { "altname": "USDT" },
        }),
        "AssetPairs" => {
            let pair = |alt: &str, base: &str, quote: &str, status: &str| {
                json!({ "altname": alt, "base": base, "quote": quote, "pair_decimals": 1, "status": status,
                    "ordermin": "0.0001", "costmin": "0.5" })
            };
            json!({
                "XXBTZUSD": pair("XBTUSD", "XXBT", "ZUSD", "online"),
                "XXBTZGBP": pair("XBTGBP", "XXBT", "ZGBP", "online"),
                "XETHZUSD": pair("ETHUSD", "XETH", "ZUSD", "online"),
                "SOLUSD": pair("SOLUSD", "SOL", "ZUSD", "cancel_only"),
                "USDTZUSD": pair("USDTUSD", "USDT", "ZUSD", "online"),
                "ZGBPZUSD": pair("GBPUSD", "ZGBP", "ZUSD", "online"),
            })
        }
        "Ticker" => {
            let ticker = |price: &str, open: &str, volume: &str| {
                json!({ "a": [price], "b": [price], "c": [price, "1"], "o": open, "h": ["52000.0", "53000.0"],
                    "l": ["47000.0", "46000.0"], "v": ["1", volume], "p": ["1", "1000"] })
            };
            let all = json!({
                "XXBTZUSD": ticker("50000.0", "40000.0", "5"), "XXBTZGBP": ticker("40000.0", "40000.0", "1"),
                "XETHZUSD": ticker("1500.0", "1600.0", "9"), "SOLUSD": ticker("80.0", "80.0", "99"),
                "USDTZUSD": ticker("1.0", "1.0", "999"), "ZGBPZUSD": ticker("1.25", "1.25", "999"),
            });
            if pair.is_empty() {
                all
            } else {
                Value::Object(
                    pair.split(',')
                        .map(|pair| (pair.to_owned(), all[pair].clone()))
                        .collect(),
                )
            }
        }
        "OHLC" => {
            let minutes: i64 = url.split("interval=").nth(1).unwrap().parse().unwrap();
            let step = minutes * 60;
            let first = now.div_euclid(step) * step - 99 * step;
            let rows: Vec<_> = (0..100)
                .map(|i| {
                    json!([
                        first + i * step,
                        "48000.0",
                        "51000.0",
                        "47500.0",
                        "49000.0",
                        "1",
                        "2.5",
                        7
                    ])
                })
                .collect();
            json!({ pair: rows, "last": 1 })
        }
        "Trades" => json!({ pair: [
            ["49999.0", "0.1", now as f64 - 5.5, "s", "l", "", 1],
            ["50000.0", "0.2", now as f64 - 1.5, "b", "l", "", 2],
        ], "last": "1" }),
        "GetApiKeyInfo" => json!({ "permissions": ["query-funds", "query-open-trades", "query-closed-trades"] }),
        "BalanceEx" => json!({
            "XXBT": { "balance": "0.0040000000", "hold_trade": "0.0010000000" },
            "ZUSD": { "balance": "100.0000", "hold_trade": "0.0000" },
        }),
        "OpenOrders" => json!({ "open": { "STOP": {
            "opentm": now - 86_400, "vol": "0.001", "vol_exec": "0",
            "descr": { "pair": "XBTUSD", "type": "sell", "ordertype": "stop-loss", "price": "45000.0", "price2": "0",
                "leverage": "none", "order": "sell 0.001 XBTUSD @ stop loss 45000.0" },
        } } }),
        "TradesHistory" => json!({ "trades": {}, "count": 0 }),
        other => panic!("the desk must never call {other}"),
    };
    let sent = laravel::now()
        .timestamp()
        .strftime("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();

    client::response()
        .header("date", &sent)
        .json(json!({ "error": [], "result": result }))
}

async fn person(read_only: bool) -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user { read_only: read_only }).await?;
    Ok(user)
}

async fn in_dollars() -> laravel::Result<()> {
    let mut watch = Watch::current().await?;
    update!(watch {
        currency: "USD",
        coins: vec!["XBT".to_owned(), "ETH".to_owned()]
    })
    .await?;
    Ok(())
}

fn report(ideas: Value) -> Report {
    let report =
        json!({ "mood": "calm", "headline": "A quiet day.", "comment": "Bitcoin has barely moved.", "ideas": ideas });
    serde_json::from_value(report).unwrap()
}

fn idea(more: Value) -> Value {
    let mut idea = json!({ "action": "open", "order_id": null, "coin": "XBT", "side": "sell", "kind": "stop_loss",
        "amount": "0.003", "price": "44000", "why": "It has no stop-loss.", "risk": "It may sell too soon." });
    idea.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    idea
}

#[laravel::test]
async fn shows_todays_prices_in_the_chosen_currency(app: Application) -> laravel::Result<()> {
    let (_http, calls) = market(&app);
    let (viewer, trader) = (person(true).await?, person(false).await?);
    app.get("/watchlist").await.assert_redirect_to("/login");
    let quotes = async || app.get("/watchlist").acting_as(&viewer).await.assert_ok().json()["quotes"].clone();

    let seen = quotes().await;
    assert_eq!(
        (&seen[0]["name"], &seen[0]["price"], &seen[0]["change"]),
        (&json!("Bitcoin"), &json!(40_000.0), &json!(0.0))
    );
    // Not sold for pounds, so it stays in the list without a price.
    assert_eq!(
        (&seen[1]["code"], &seen[1]["available"], &seen[1]["price"]),
        (&json!("ETH"), &json!(false), &Value::Null)
    );

    let change = json!({ "currency": "USD", "coins": ["ETH", "XBT"] });
    app.put("/watchlist")
        .acting_as(&viewer)
        .json(change.clone())
        .await
        .assert_forbidden();
    for bad in [
        json!({ "currency": "XBT", "coins": ["ETH"] }),
        json!({ "currency": "USD", "coins": [] }),
        json!({ "currency": "USD", "coins": ["ETH", "ETH"] }),
        json!({ "currency": "USD", "coins": ["../ETH"] }),
    ] {
        app.put("/watchlist")
            .acting_as(&trader)
            .json(bad)
            .await
            .assert_unprocessable();
    }
    app.put("/watchlist")
        .acting_as(&trader)
        .json(change)
        .await
        .assert_redirect();
    let seen = quotes().await;
    assert_eq!(
        (&seen[0]["code"], &seen[0]["change"], &seen[1]["change"]),
        (&json!("ETH"), &json!(-6.25), &json!(25.0))
    );
    assert_eq!(
        (&seen[1]["high"], &seen[1]["low"]),
        (&json!(52_000.0), &json!(47_000.0))
    );

    let before = calls.lock().unwrap().len();
    quotes().await;
    assert_eq!(calls.lock().unwrap().len(), before, "everyone shares one answer");
    Ok(())
}

#[laravel::test]
async fn lists_open_markets_and_draws_candles(app: Application) -> laravel::Result<()> {
    let (_http, calls) = market(&app);
    in_dollars().await?;
    let viewer = person(true).await?;
    let get = async |path: &str| app.get(path).acting_as(&viewer).await;

    // No currencies, no steady coins, and nothing that has stopped taking orders.
    let listed: Value = get("/markets").await.assert_ok().json();
    assert_eq!(
        listed["markets"],
        json!([{ "code": "ETH", "name": "Ethereum" }, { "code": "XBT", "name": "Bitcoin" }])
    );

    let chart: Value = get("/markets/BTC?interval=240").await.assert_ok().json();
    let candles = chart["candles"].as_array().unwrap();
    assert_eq!(candles.len(), 100);
    assert_eq!(
        candles[99].as_array().unwrap()[1..],
        [
            json!(48_000.0),
            json!(51_000.0),
            json!(47_500.0),
            json!(49_000.0),
            json!(2.5)
        ]
    );
    assert_eq!(
        candles[1][0].as_i64().unwrap() - candles[0][0].as_i64().unwrap(),
        14_400
    );
    // Newest first.
    assert_eq!(
        (
            &chart["trades"][0]["side"],
            &chart["trades"][0]["price"],
            &chart["decimals"]
        ),
        (&json!("buy"), &json!(50_000.0), &json!(1))
    );

    get("/markets/XBT?interval=7").await.assert_ok();
    assert!(calls.lock().unwrap().iter().any(|call| call.contains("interval=60")));
    get("/markets/NOPE").await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn comments_only_while_someone_is_looking(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    in_dollars().await?;
    let (viewer, trader) = (person(true).await?, person(false).await?);
    let look = async || {
        app.get("/watchlist").acting_as(&viewer).await.assert_ok();
    };
    let fake = Watcher::fake()
        .reply(report(json!([])))
        .reply(report(json!([])))
        .prevent_stray_prompts();

    watcher::tick().await?;
    fake.assert_not_prompted();
    look().await;
    watcher::tick().await?;
    watcher::tick().await?;
    fake.assert_prompted_times(1);
    fake.assert_prompted(|prompt| {
        let text = prompt.text();
        [
            "\"currency_they_trade_in\":\"USD\"",
            "\"price_now\":50000.0",
            "Extreme Fear",
            "\"id\":\"STOP\"",
            "\"free_to_sell_now\":\"0.00300000\"",
        ]
        .iter()
        .all(|words| text.contains(words))
    });
    app.get("/")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("briefings.0.headline", "A quiet day.")
        .equals("briefings.0.mood", "calm")
        .equals("briefings.0.sentiment.value", 13)
        .has_count("briefings.0.ideas", 0)
        .equals("watch.canComment", true)
        .equals("watch.currency", "USD");

    // Ten minutes on, but the page was closed.
    app.travel(11.minutes());
    watcher::tick().await?;
    fake.assert_prompted_times(1);
    look().await;
    watcher::tick().await?;
    fake.assert_prompted_times(2);

    app.put("/briefings")
        .acting_as(&viewer)
        .json(json!({ "on": false }))
        .await
        .assert_forbidden();
    app.put("/briefings")
        .acting_as(&trader)
        .json(json!({ "on": false }))
        .await
        .assert_redirect();
    app.travel(11.minutes());
    look().await;
    watcher::tick().await?;
    fake.assert_prompted_times(2);
    Ok(())
}

#[laravel::test]
async fn keeps_only_ideas_the_account_allows(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    in_dollars().await?;
    let run = async |ideas: Value| -> laravel::Result<Briefing> {
        app.travel(11.minutes());
        watcher::someone_is_looking().await?;
        let fake = Watcher::fake().reply(report(ideas)).prevent_stray_prompts();
        watcher::tick().await?;
        fake.assert_prompted_times(1);
        let saved = Briefing::query().order_by(Briefing::id.desc()).first().await?.unwrap();
        assert_eq!(saved.problem, None);
        Ok(saved)
    };

    let kept = run(json!([
        idea(json!({})),
        idea(json!({ "action": "change", "order_id": "STOP", "price": "46500.5" })),
        idea(json!({ "action": "cancel", "order_id": "STOP" })),
    ]))
    .await?;
    let details: Vec<&str> = kept.ideas.iter().map(|idea| idea.detail.as_str()).collect();
    // 0.003 at $44,000 is $132, less a 0.8% fee.
    assert_eq!(
        details,
        [
            "Sell 0.003 Bitcoin if the price falls to US$44,000.00, 12.0% below the price now. You would get about \
         US$130.94 after fees, or less in a fast fall.",
            "Change the price from US$45,000.00 to US$46,500.50, 7.0% below the price now. The order is to sell 0.001 \
         Bitcoin if the price falls to US$45,000.00.",
            "Cancel the order to sell 0.001 Bitcoin if the price falls to US$45,000.00. That Bitcoin would then have no \
         stop-loss from this order.",
        ]
    );

    let kept = run(json!([
        idea(json!({ "side": "buy", "kind": "limit", "amount": "0.001", "price": "49000" })),
        idea(json!({ "kind": "take_profit", "price": "60000" })),
    ]))
    .await?;
    assert!(
        kept.ideas[0]
            .detail
            .contains("it would use US$49.39 of the US$100.00 you have free")
    );
    assert_eq!(&*kept.ideas[1].title, "Add a take-profit on Bitcoin");

    for bad in [
        json!({ "amount": "0.0031" }),                               // tied up in the stop
        json!({ "price": "50500" }),                                 // would sell at once
        json!({ "kind": "take_profit", "price": "49000" }),          // so would this
        json!({ "price": "100" }),                                   // far from the market
        json!({ "amount": "0.00009" }),                              // below Kraken's minimum
        json!({ "amount": "-1" }),                                   // not a number
        json!({ "coin": "SOL", "amount": "1", "price": "70" }),      // not in the figures
        json!({ "side": "buy", "kind": "limit", "price": "49000" }), // more cash than there is
        json!({ "side": "buy", "kind": "stop_loss", "amount": "0.001", "price": "51000" }), // chasing a rise
        json!({ "action": "change", "order_id": "STOP", "price": "44000" }), // lowers a stop-loss
        json!({ "action": "cancel", "order_id": "GONE" }),
    ] {
        let kept = run(json!([idea(bad.clone())])).await?;
        assert!(kept.ideas.is_empty(), "{bad}");
    }
    Ok(())
}

#[laravel::test]
async fn a_failed_check_is_shown_and_waits_its_turn(app: Application) -> laravel::Result<()> {
    let _market = market(&app);
    in_dollars().await?;
    let viewer = person(true).await?;
    let fake = Watcher::fake()
        .script([Reply::text("not a report"), Reply::text("still not")])
        .prevent_stray_prompts();
    watcher::someone_is_looking().await?;
    watcher::tick().await?;
    let asked = Briefing::query().count().await?;
    watcher::tick().await?;
    assert_eq!((asked, Briefing::query().count().await?), (1, 1));
    drop(fake);
    app.get("/")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("briefings.0.headline", "")
        .equals("briefings.0.mood", Value::Null)
        .has("briefings.0.problem");
    Ok(())
}
