//! Stop-losses and take-profits with real money, asked for in the chat, against a pretend Kraken.

mod support;

use std::sync::{Arc, Mutex};

use app::ai::Assistant;
use app::ai::assistant::look_at_orders;
use app::models::{Exit, Fund, Guard, Position, TraderOrder, User};
use app::trading::SCALE;
use app::trading::portfolio::{self, Origin};
use app::two_factor;
use laravel::ai::{Agent, AgentFake, Reply};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::phone;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    /// Kraken takes the order, but its answer never comes back.
    LostReply,
    /// The order never reaches Kraken.
    NeverArrives,
    Refused,
    /// Kraken takes it, then cancels it straight away.
    Cancelled,
}

#[derive(Clone, Debug)]
struct Resting {
    id: String,
    kind: String,
    pair: String,
    price: i64,
    volume: i64,
    sold: i64,
    status: &'static str,
    group: Option<String>,
}

struct Kraken {
    pounds: i64,
    dollars: i64,
    bitcoin: i64,
    solana: i64,
    /// Bitcoin earning rewards, which can't be sold straight away.
    staked: i64,
    /// The last trade and the best bid, for a Bitcoin in pounds and a Solana in dollars.
    price: i64,
    bid: i64,
    solana_price: i64,
    permissions: Vec<&'static str>,
    market: &'static str,
    fault: Fault,
    resting: Vec<Resting>,
    /// Every request to place something, exactly as it arrived.
    requests: Vec<(String, Value)>,
    /// Kraken stops answering questions about orders.
    silent: bool,
    nonce: u64,
}

#[derive(Clone)]
struct Exchange(Arc<Mutex<Kraken>>, Option<Arc<HttpFake>>);

fn decimal(amount: i64) -> String {
    format!("{}.{:08}", amount / SCALE, amount % SCALE)
}

fn scaled(text: &str) -> i64 {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    assert!(fraction.len() <= 8);
    format!("{whole}{fraction:0<8}").parse().unwrap()
}

impl Kraken {
    /// Kraken holds the coins once for a pair, because only one of them can sell.
    fn held(&self, pair: &str) -> i64 {
        let mut seen = Vec::new();
        self.resting
            .iter()
            .filter(|one| one.status == "open" && one.pair == pair)
            .filter(|one| {
                let new = one.group.is_none() || !seen.contains(&one.group);
                seen.push(one.group.clone());
                new
            })
            .map(|one| one.volume - one.sold)
            .sum()
    }

    /// Sells whatever the last trade sets off, and cancels the other half of its pair.
    fn trigger(&mut self) {
        for at in 0..self.resting.len() {
            let one = self.resting[at].clone();
            let last = if one.pair == "XXBTZGBP" {
                self.price
            } else {
                self.solana_price
            };
            let reached = if one.kind == "stop-loss" {
                last <= one.price
            } else {
                last >= one.price
            };
            if one.status != "open" || !reached {
                continue;
            }
            let brought = (i128::from(one.volume) * i128::from(last) / i128::from(SCALE)) as i64;
            if one.pair == "XXBTZGBP" {
                self.bitcoin -= one.volume;
                self.pounds += brought;
            } else {
                self.solana -= one.volume;
                self.dollars += brought;
            }
            for other in self.resting.iter_mut() {
                if other.group.is_some() && other.group == one.group {
                    other.status = "canceled";
                }
            }
            self.resting[at].status = "closed";
            self.resting[at].sold = one.volume;
        }
    }
}

fn listed(one: &Resting) -> Value {
    let pair = if one.pair == "XXBTZGBP" { "XBTGBP" } else { "SOLUSD" };
    json!({
        "cl_ord_id": one.id, "status": one.status, "opentm": 1_781_000_000.5, "oflags": "fciq", "misc": "",
        "vol": decimal(one.volume), "vol_exec": decimal(one.sold), "cost": "0.0", "fee": "0.0",
        "group_id": one.group, "group_type": one.group.as_ref().map(|_| "oco"),
        "descr": {
            "pair": pair, "type": "sell", "ordertype": one.kind, "price": decimal(one.price), "price2": "0",
            "leverage": "none", "order": "as Kraken puts it",
        },
    })
}

impl Exchange {
    fn with<T>(&self, change: impl FnOnce(&mut Kraken) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }

    fn price(&self, pounds: i64) {
        self.with(|kraken| {
            kraken.price = pounds * SCALE;
            kraken.bid = pounds * SCALE;
            kraken.trigger();
        });
    }

    fn fault(&self, fault: Fault) {
        self.with(|kraken| kraken.fault = fault);
    }

    fn requests(&self) -> usize {
        self.with(|kraken| kraken.requests.len())
    }

    fn reply(&self, request: &Request) -> FakeResponse {
        let url = request.url().replace("%2C", ",");
        let endpoint = url.rsplit('/').next().unwrap().split('?').next().unwrap().to_owned();
        let mut kraken = self.0.lock().unwrap();
        let data = request.data().clone();
        if url.contains("/private/") {
            let nonce = data["nonce"]
                .as_str()
                .map_or(data["nonce"].as_u64(), |text| text.parse().ok());
            assert!(nonce.unwrap() > kraken.nonce, "nonces must arrive in order");
            kraken.nonce = nonce.unwrap();
        }
        let result = match endpoint.as_str() {
            "Assets" => json!({
                "XXBT": { "altname": "XBT" }, "SOL": { "altname": "SOL" }, "ZGBP": { "altname": "GBP" },
                "ZUSD": { "altname": "USD" }, "XETH": { "altname": "ETH" },
            }),
            "AssetPairs" => {
                let pair = |alt: &str, base: &str, quote: &str, decimals: u32, tick: &str, least: &str| {
                    json!({ "altname": alt, "base": base, "quote": quote, "pair_decimals": decimals, "tick_size": tick,
                        "lot_decimals": 5, "status": kraken.market, "ordermin": least, "costmin": "0.5" })
                };
                json!({
                    "XXBTZGBP": pair("XBTGBP", "XXBT", "ZGBP", 1, "0.1", "0.00006"),
                    // Its prices move in bigger steps than its decimal places allow.
                    "SOLUSD": pair("SOLUSD", "SOL", "ZUSD", 2, "0.05", "0.05"),
                    "ZGBPZUSD": pair("GBPUSD", "ZGBP", "ZUSD", 5, "0.00001", "5"),
                    "XETHZGBP": pair("ETHGBP", "XETH", "ZGBP", 2, "0.01", "0.002"),
                })
            }
            "Ticker" => {
                let asked = url.split("pair=").nth(1).unwrap();
                let ticker = |last: i64, bid: i64| json!({ "a": [decimal(last)], "b": [decimal(bid)], "c": [decimal(last), "1"] });
                asked
                    .split(',')
                    .map(|pair| {
                        let ticker = match pair {
                            "XXBTZGBP" => ticker(kraken.price, kraken.bid),
                            "SOLUSD" => ticker(kraken.solana_price, kraken.solana_price),
                            "ZGBPZUSD" => ticker(SCALE * 5 / 4, SCALE * 5 / 4),
                            "XETHZGBP" => ticker(2_000 * SCALE, 2_000 * SCALE),
                            other => panic!("no such market: {other}"),
                        };
                        (pair.to_owned(), ticker)
                    })
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            }
            "GetApiKeyInfo" => json!({
                "permissions": kraken.permissions, "ip_allowlist": ["203.0.113.7"], "valid_until": "0", "query_to": "0",
            }),
            "BalanceEx" => json!({
                "ZGBP": { "balance": decimal(kraken.pounds), "hold_trade": "0.0000" },
                "ZUSD": { "balance": decimal(kraken.dollars), "hold_trade": "0.0000" },
                "XXBT": { "balance": decimal(kraken.bitcoin), "hold_trade": decimal(kraken.held("XXBTZGBP")) },
                "XBT.B": { "balance": decimal(kraken.staked), "hold_trade": "0.0000" },
                "SOL": { "balance": decimal(kraken.solana), "hold_trade": decimal(kraken.held("SOLUSD")) },
            }),
            "OpenOrders" | "ClosedOrders" if kraken.silent => {
                return client::response().status(502).body("Bad gateway");
            }
            "OpenOrders" | "ClosedOrders" => {
                let open = endpoint == "OpenOrders";
                let wanted = data["cl_ord_id"].as_str();
                let found: serde_json::Map<_, _> = kraken
                    .resting
                    .iter()
                    .filter(|one| (one.status == "open") == open && wanted.is_none_or(|id| id == one.id))
                    .map(|one| (format!("TX-{}", one.id), listed(one)))
                    .collect();
                json!({ if open { "open" } else { "closed" }: found })
            }
            "OHLC" => return client::response().status(502).body("Bad gateway"),
            "TradesHistory" => {
                let trades: serde_json::Map<_, _> = kraken
                    .resting
                    .iter()
                    .filter(|one| one.sold > 0)
                    .map(|one| {
                        let trade = json!({ "ordertxid": format!("TX-{}", one.id), "pair": one.pair, "type": "sell",
                            "vol": decimal(one.sold), "price": decimal(one.price), "cost": "100.0", "fee": "0.8",
                            "time": laravel::now().timestamp().as_second() });
                        (format!("T-{}", one.id), trade)
                    })
                    .collect();
                json!({ "trades": trades, "count": 0 })
            }
            "QueryOrders" => kraken
                .resting
                .iter()
                .map(|one| (format!("TX-{}", one.id), listed(one)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
            "AddOrder" | "AddGroup" => return add(&mut kraken, endpoint, data),
            other => panic!("unexpected call to {other}"),
        };

        client::response()
            .header(
                "date",
                &laravel::now()
                    .timestamp()
                    .strftime("%a, %d %b %Y %H:%M:%S GMT")
                    .to_string(),
            )
            .json(json!({ "error": [], "result": result }))
    }
}

fn add(kraken: &mut Kraken, endpoint: String, data: Value) -> FakeResponse {
    kraken.requests.push((endpoint.clone(), data.clone()));
    let refused = |why: &str| client::response().json(json!({ "error": [why] }));
    match kraken.fault {
        Fault::NeverArrives => return client::response().status(502).body("Bad gateway"),
        Fault::Refused => return refused("EOrder:Orders limit exceeded"),
        _ => {}
    }
    let group = (endpoint == "AddGroup").then(|| format!("G{}", kraken.resting.len()));
    let orders = data["orders"].as_array().cloned().unwrap_or_else(|| vec![data.clone()]);
    let text = |order: &Value, key: &str| order[key].as_str().unwrap().to_owned();
    let pair = text(&orders[0], "pair");
    let total = if pair == "XXBTZGBP" {
        kraken.bitcoin
    } else {
        kraken.solana
    };
    if scaled(&text(&orders[0], "volume")) > total - kraken.held(&pair) {
        return refused("EOrder:Insufficient funds");
    }
    for order in &orders {
        let id = text(order, "cl_ord_id");
        assert!(
            kraken.resting.iter().all(|one| one.id != id),
            "the same order was sent twice"
        );
        kraken.resting.push(Resting {
            id,
            kind: text(order, "ordertype"),
            pair: pair.clone(),
            price: scaled(&text(order, "price")),
            volume: scaled(&text(order, "volume")),
            sold: 0,
            status: if kraken.fault == Fault::Cancelled {
                "canceled"
            } else {
                "open"
            },
            group: group.clone(),
        });
    }
    kraken.trigger();
    if kraken.fault == Fault::LostReply {
        return client::response().status(504).body("Gateway timeout");
    }

    client::response().json(json!({ "error": [], "result": { "txid": ["TX"] } }))
}

/// Midday on 10 June 2026. Bitcoin is £40,000 and there is 0.01 of it. Solana is $150 and there are 2.
fn exchange(app: &Application) -> Exchange {
    app.travel_to("2026-06-10T12:00:00Z".parse::<Timestamp>().unwrap());
    let mut exchange = Exchange(
        Arc::new(Mutex::new(Kraken {
            pounds: 100 * SCALE,
            dollars: 0,
            bitcoin: SCALE / 100,
            solana: 2 * SCALE,
            staked: 0,
            price: 40_000 * SCALE,
            bid: 39_990 * SCALE,
            solana_price: 150 * SCALE,
            permissions: vec![
                "query-funds",
                "query-open-trades",
                "query-closed-trades",
                "modify-trades",
            ],
            market: "online",
            fault: Fault::None,
            resting: vec![],
            requests: vec![],
            silent: false,
            nonce: 0,
        })),
        None,
    );
    let replies = exchange.clone();
    let http = client::fake()
        .with("api.kraken.com/*", move |request: &Request| replies.reply(request))
        .prevent_stray_requests();
    exchange.1 = Some(Arc::new(http));
    exchange
}

async fn person(read_only: bool, two_factor: bool) -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user { read_only: read_only }).await?;
    if two_factor {
        update!(user {
            two_factor_key: two_factor::new_key()?,
            two_factor_since: Some(laravel::now().timestamp())
        })
        .await?;
    }
    Ok(user)
}

/// Signs in as a person would, staying signed in, and with a code if they have set that up.
async fn sign_in(app: &Application, user: &User) -> TestResponse {
    let signed = app
        .post("/login")
        .form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "1"),
        ])
        .await;
    let Some(key) = &user.two_factor_key else {
        return signed;
    };
    let code = phone(key);
    let signed = app
        .post("/login/code")
        .with_cookies_from(&signed)
        .form([("code", code)])
        .await;
    signed.assert_authenticated_as(user);
    signed
}

/// Someone signed in with a code, on one device.
struct Device<'a> {
    app: &'a Application,
    session: TestResponse,
}

async fn owner(app: &Application) -> laravel::Result<Device<'_>> {
    let user = person(false, true).await?;
    let session = sign_in(app, &user).await;
    Ok(Device { app, session })
}

impl Device<'_> {
    async fn ask(&self, question: &str, conversation: Option<&str>) -> Value {
        self.app
            .post("/questions")
            .with_cookies_from(&self.session)
            .json(json!({ "question": question, "conversation": conversation }))
            .await
            .assert_ok()
            .json()
    }

    async fn answer(&self, chat: &Value, yes: bool) -> TestResponse {
        let id = chat["conversation"].as_str().unwrap();
        let waiting = chat["waiting"].as_array().unwrap();
        assert!(!waiting.is_empty(), "nothing is waiting: {chat}");
        let answers: serde_json::Map<_, _> = waiting
            .iter()
            .map(|one| (one["id"].as_str().unwrap().to_owned(), json!(yes)))
            .collect();
        self.app
            .post(format!("/questions/{id}/approvals"))
            .with_cookies_from(&self.session)
            .json(json!({ "answers": answers }))
            .await
    }

    async fn yes(&self, chat: &Value) -> Value {
        self.answer(chat, true).await.assert_ok().json()
    }

    async fn look(&self) -> Value {
        self.app
            .get("/questions")
            .with_cookies_from(&self.session)
            .await
            .assert_ok()
            .json()
    }
}

fn claude<const N: usize>(turns: [Vec<Reply>; N]) -> AgentFake<Assistant> {
    let mut fake = Assistant::fake();
    for turn in turns {
        fake = fake.script(turn);
    }
    fake.prevent_stray_prompts()
}

const TOOL: &str = "place_stop_loss_or_take_profit";

fn bitcoin(amount: &str, stop: Option<&str>, take: Option<&str>) -> Reply {
    Reply::call(
        TOOL,
        json!({ "coin": "BTC", "currency": "GBP", "amount": amount, "stop_loss_price": stop, "take_profit_price": take }),
    )
}

fn say(text: &str) -> Vec<Reply> {
    vec![Reply::text(text)]
}

fn card(chat: &Value) -> &str {
    assert_eq!(chat["waiting"][0]["real"], true, "{chat}");
    chat["waiting"][0]["text"].as_str().unwrap()
}

/// Whether the server's own warning to check Kraken is the last thing in the chat.
fn is_warned(chat: &Value) -> bool {
    let last = chat["messages"].as_array().unwrap().last().unwrap();
    last["warning"] == true && last["text"].as_str().unwrap().contains("ON KRAKEN NOW")
}

/// What the assistant was told by its tools, newest last.
async fn told() -> laravel::Result<String> {
    let rows = laravel::db::table("agent_conversation_messages")
        .select(["payload"])
        .order_by(laravel::db::col("id").asc())
        .get::<(String,)>()
        .await?;
    let mut results = rows
        .into_iter()
        .map(|row| row.0)
        .filter(|row| row.contains("\"arguments\""));
    Ok(results.next_back().unwrap_or_default())
}

async fn exits() -> laravel::Result<Vec<Exit>> {
    Exit::query().order_by(Exit::id).get().await
}

async fn origins() -> laravel::Result<Vec<Option<Origin>>> {
    let account = portfolio::newest().await?.unwrap().account.unwrap();
    Ok(account.trades.iter().map(|trade| trade.origin).collect())
}

#[laravel::test]
async fn a_stop_loss_waits_on_kraken_after_yes_and_sells_when_the_price_falls(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([
        vec![bitcoin("0.004", Some("35000"), None)],
        say("It is waiting on Kraken."),
    ]);
    let chat = owner
        .ask("Put a stop-loss on 0.004 of my Bitcoin at £35,000", None)
        .await;
    assert_eq!(
        card(&chat),
        "Put a stop-loss on 0.004 Bitcoin. The price is £40,000.00 now. If it falls to £35,000.00, 12.5% below the \
         price now, Kraken sells at once for the best price it can get. You would get about £138.88 after fees, or less \
         in a fast fall. Nothing is sold until then. It waits on Kraken, and these coins are tied up until it sells or \
         you cancel it there."
    );
    assert_eq!(exchange.requests(), 0, "nothing is sent before Yes");

    let done = owner.yes(&chat).await;
    assert!(is_warned(&done));
    assert_eq!(done["waiting"], json!([]));
    let (endpoint, sent) = exchange.with(|kraken| kraken.requests[0].clone());
    let saved = &exits().await?[0];
    assert_eq!(endpoint, "AddOrder");
    assert_eq!(
        sent,
        json!({
            "nonce": sent["nonce"], "ordertype": "stop-loss", "type": "sell", "pair": "XXBTZGBP", "volume": "0.004",
            "price": "35000", "trigger": "last", "oflags": "fciq", "cl_ord_id": saved.stop_id,
            "deadline": "2026-06-10T12:00:30Z",
        })
    );
    assert_eq!((&*saved.state, saved.volume, saved.sold), ("waiting", SCALE / 250, 0));

    // The page shows it at once, and the coins as tied up.
    let page = app.get("/").with_cookies_from(&owner.session).await.assert_inertia();
    page.has_count("account.orders", 1)
        .equals("account.orders.0.kind", "stop-loss")
        .equals("account.orders.0.side", "sell")
        .equals("account.orders.0.price", 35_000.0);
    assert_eq!(exchange.with(|kraken| kraken.held("XXBTZGBP")), SCALE / 250);

    exchange.price(34_900);
    assert_eq!(origins().await?, [Some(Origin::StopLoss)]);
    assert_eq!(exchange.requests(), 1);
    Ok(())
}

#[laravel::test]
async fn a_take_profit_works_on_a_coin_priced_in_dollars(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let solana = Reply::call(
        TOOL,
        // Finer than Kraken's steps for this market, so both are rounded before the card is shown.
        json!({ "coin": "SOL", "currency": "USD", "amount": "1.2345678", "take_profit_price": "180.03" }),
    );
    let _claude = claude([vec![solana], say("Done.")]);
    let chat = owner.ask("Sell 1.2345678 Solana if it gets to $180.03", None).await;
    let card = card(&chat);
    for part in [
        "Put a take-profit on 1.23456 Solana. The price is US$150.00 now.",
        "If it rises to US$180.05, 20.0% above the price now",
        "about US$220.50 after fees, or a little less",
    ] {
        assert!(card.contains(part), "{part}: {card}");
    }
    assert!(is_warned(&owner.yes(&chat).await));
    let sent = exchange.with(|kraken| kraken.requests[0].1.clone());
    assert_eq!(
        (&sent["ordertype"], &sent["pair"], &sent["volume"], &sent["price"]),
        (
            &json!("take-profit"),
            &json!("SOLUSD"),
            &json!("1.23456"),
            &json!("180.05")
        )
    );

    exchange.with(|kraken| {
        kraken.solana_price = 181 * SCALE;
        kraken.trigger();
    });
    assert_eq!(origins().await?, [Some(Origin::TakeProfit)]);
    Ok(())
}

#[laravel::test]
async fn both_on_the_same_coins_go_in_together_and_only_one_can_sell(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([
        vec![bitcoin("0.01", Some("35000.04"), Some("50000"))],
        say("Both are waiting."),
    ]);
    let chat = owner.ask("Protect all my Bitcoin", None).await;
    let card = card(&chat);
    for part in [
        "Put a stop-loss and a take-profit on the same 0.01 Bitcoin.",
        "If it falls to £35,000.00, 12.5% below the price now",
        "If it rises to £50,000.00, 25.0% above the price now",
        "Only one of them can sell. When it does, or if you cancel one, Kraken cancels the other.",
    ] {
        assert!(card.contains(part), "{part}: {card}");
    }
    owner.yes(&chat).await;

    let (endpoint, sent) = exchange.with(|kraken| kraken.requests[0].clone());
    let saved = &exits().await?[0];
    let half = |kind: &str, price: &str, id: &Option<String>| {
        json!({ "ordertype": kind, "type": "sell", "pair": "XXBTZGBP", "volume": "0.01", "price": price,
            "trigger": "last", "oflags": "fciq", "cl_ord_id": id })
    };
    assert_eq!(endpoint, "AddGroup");
    assert_eq!(
        sent,
        json!({
            "nonce": sent["nonce"], "group_type": "oco", "deadline": "2026-06-10T12:00:30Z",
            "orders": [half("stop-loss", "35000", &saved.stop_id), half("take-profit", "50000", &saved.take_id)],
        })
    );
    assert!(sent["nonce"].is_u64());
    let seen = look_at_orders("kraken".into(), None, None, None).await?;
    let orders = seen["open_orders"].as_array().unwrap();
    assert_eq!(orders.len(), 2);
    assert!(orders[0]["one_of_pair"].is_string() && orders[0]["one_of_pair"] == orders[1]["one_of_pair"]);

    exchange.price(50_100);
    exchange.price(30_000);
    assert_eq!(origins().await?, [Some(Origin::TakeProfit)]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), 0);
    Ok(())
}

/// Asks for one that can't work. No Yes may be offered and nothing may be sent. Returns what the assistant was told.
async fn turned_down(owner: &Device<'_>, exchange: &Exchange, call: Reply) -> laravel::Result<String> {
    let before = exchange.requests();
    let _claude = claude([vec![call], say("That can't be done.")]);
    let chat = owner.ask("Do it", None).await;
    assert_eq!(chat["waiting"], json!([]), "a Yes was offered");
    assert_eq!(chat["messages"].as_array().unwrap().len(), 2, "{chat}");
    assert!(!is_warned(&chat), "there was no order to check");
    assert_eq!(exchange.requests(), before);
    told().await
}

#[laravel::test]
async fn says_why_instead_of_offering_yes(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let in_pounds = |coin: &str, amount: &str, stop: &str| {
        Reply::call(
            TOOL,
            json!({ "coin": coin, "currency": "GBP", "amount": amount, "stop_loss_price": stop }),
        )
    };
    for (call, why) in [
        (
            bitcoin("0.004", Some("40000"), None),
            "A stop-loss has to be below the price now, which is £40,000.00",
        ),
        // Below the last trade, but above what anyone is offering.
        (bitcoin("0.004", Some("39995"), None), "has to be below the price now"),
        (
            bitcoin("0.004", None, Some("40000")),
            "A take-profit has to be above the price now",
        ),
        (
            bitcoin("0.004", Some("45000"), Some("50000")),
            "A stop-loss has to be below",
        ),
        (bitcoin("0.004", None, None), "There is no price"),
        (
            bitcoin("0.02", Some("35000"), None),
            "Only 0.01 of the 0.01 Bitcoin in the account can be used",
        ),
        (
            bitcoin("0.00005", Some("35000"), None),
            "The smallest order is 0.00006 Bitcoin, worth at least £0.50",
        ),
        (
            bitcoin("0.0001", Some("4000"), None),
            "That is less than Kraken accepts",
        ),
        (bitcoin("0", Some("35000"), None), "The amount must be a plain number"),
        (bitcoin("all", Some("35000"), None), "The amount must be a plain number"),
        (
            bitcoin("0.004", Some("£35,000"), None),
            "The price must be a plain number",
        ),
        (
            in_pounds("ETH", "1", "1500"),
            "There is no Ethereum in the Kraken account",
        ),
        (
            in_pounds("SOL", "1", "100"),
            "Kraken has no open market for Solana in GBP",
        ),
    ] {
        let told = turned_down(&owner, &exchange, call).await?;
        assert!(told.contains(why), "{why}: {told}");
        app.travel(1.minutes());
    }

    exchange.with(|kraken| {
        kraken.staked = kraken.bitcoin;
        kraken.bitcoin = 0;
    });
    let told = turned_down(&owner, &exchange, bitcoin("0.01", Some("35000"), None)).await?;
    assert!(told.contains("0.01 is staked or on hold"), "{told}");
    assert!(exits().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn says_when_the_coins_are_already_in_another_order(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| {
        kraken.resting.push(Resting {
            id: "by-hand".into(),
            kind: "stop-loss".into(),
            pair: "XXBTZGBP".into(),
            price: 30_000 * SCALE,
            volume: SCALE / 125,
            sold: 0,
            status: "open",
            group: None,
        })
    });
    let owner = owner(&app).await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.01", None, Some("50000"))).await?;
    for part in [
        "Only 0.002 of the 0.01 Bitcoin in the account can be used for this.",
        "0.008 is tied up in orders already waiting on Kraken: sell 0.008 Bitcoin if the price falls to £30,000.00.",
        "that order has to be cancelled on Kraken first",
        "nothing protects those coins until the new one is placed",
    ] {
        assert!(told.contains(part), "{part}: {told}");
    }

    // What is free can still be used.
    let _claude = claude([vec![bitcoin("0.002", None, Some("50000"))], say("Done.")]);
    let chat = owner.ask("Just the rest then", None).await;
    owner.yes(&chat).await;
    assert_eq!(exchange.requests(), 1);

    // And straight after, those are tied up too.
    let told = turned_down(&owner, &exchange, bitcoin("0.002", Some("35000"), None)).await?;
    assert!(told.contains("Only 0 of the 0.01 Bitcoin"), "{told}");
    Ok(())
}

async fn bought_by_automatic_trading(units: i64) -> laravel::Result<Position> {
    create!(Position {
        trader_id: 1,
        coin: "XBT",
        currency: "GBP",
        units: units,
        price: 40_000 * SCALE,
        peak: 40_000 * SCALE,
        paid: 120 * SCALE,
        held: SCALE / 100,
        opened_at: 0,
    })
    .await
}

#[laravel::test]
async fn counts_coins_kraken_holds_for_automatic_trading_once(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let units = SCALE * 3 / 1_000;
    bought_by_automatic_trading(units).await?;
    create!(Guard {
        trader_id: 1,
        coin: "XBT",
        currency: "GBP",
        volume: units,
        stop_id: "guard",
        stop_price: 36_800 * SCALE,
        take_id: None::<String>,
        take_price: None::<i64>,
        state: "waiting",
        wanted: true,
        sent_at: 0,
    })
    .await?;
    exchange.with(|kraken| {
        kraken.resting.push(Resting {
            id: "guard".into(),
            kind: "stop-loss".into(),
            pair: "XXBTZGBP".into(),
            price: 36_800 * SCALE,
            volume: units,
            sold: 0,
            status: "open",
            group: None,
        });
    });
    // Kraken holds its 0.003 already, so the other 0.007 are all the person's.
    let told = turned_down(&owner, &exchange, bitcoin("0.0071", Some("35000"), None)).await?;
    assert!(told.contains("Only 0.007 of the 0.01 Bitcoin"), "{told}");
    let _claude = claude([vec![bitcoin("0.007", Some("35000"), None)], say("Placed.")]);
    let chat = owner.ask("0.007 then", None).await;
    assert!(card(&chat).starts_with("Put a stop-loss on 0.007 Bitcoin."));
    owner.yes(&chat).await;
    assert_eq!(exchange.requests(), 1);
    Ok(())
}

#[laravel::test]
async fn never_touches_coins_automatic_trading_bought(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    bought_by_automatic_trading(SCALE * 3 / 1_000).await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.01", Some("35000"), None)).await?;
    assert!(told.contains("Only 0.007 of the 0.01 Bitcoin"), "{told}");
    assert!(told.contains("Automatic trading is looking after 0.003."), "{told}");

    // It buys some more between the card and Yes.
    let _claude = claude([vec![bitcoin("0.007", Some("35000"), None)], say("Not placed.")]);
    let chat = owner.ask("The other 0.007 then", None).await;
    assert!(card(&chat).starts_with("Put a stop-loss on 0.007 Bitcoin."));
    let mut position = Position::query().first().await?.unwrap();
    update!(position { units: SCALE / 200 }).await?;
    assert!(is_warned(&owner.yes(&chat).await));
    assert!(told_contains("Only 0.005 of the 0.01 Bitcoin").await?);
    assert_eq!(exchange.requests(), 0);

    // While it is in the middle of an order, nobody knows whose the coins are.
    create!(TraderOrder {
        trader_id: 1,
        client_id: "in-flight",
        coin: "XBT",
        currency: "GBP",
        side: "buy",
        state: "sent",
        volume: 1,
        limit_price: 1,
        rate: SCALE,
        held_before: 0,
        filled: 0,
        cost: 0,
        pounds: 0,
        sent_at: 0,
        why: "Test",
        note: None::<String>,
        seen: false,
    })
    .await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.001", Some("35000"), None)).await?;
    assert!(
        told.contains("Automatic trading is in the middle of an order"),
        "{told}"
    );
    Ok(())
}

async fn told_contains(part: &str) -> laravel::Result<bool> {
    Ok(told().await?.contains(part))
}

#[laravel::test]
async fn never_runs_beside_the_real_money_fund(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let mut fund = create!(Fund {
        id: 1,
        buying: true,
        stopped: false,
        asked_to_stop: false,
        halted: None::<String>,
        problem: None::<String>,
        capital: 200 * SCALE,
        floor_from: 200 * SCALE,
        cash: 200 * SCALE,
        units: 0,
        fees: 0,
        value: 200 * SCALE,
        held: 0,
        started_at: 0,
        marked_at: 0,
    })
    .await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("The real-money fund is running"), "{told}");

    // It has stopped buying but still holds Bitcoin.
    update!(fund {
        buying: false,
        cash: 0,
        units: SCALE / 200
    })
    .await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("The real-money fund is running"), "{told}");

    // All sold but for a few pence, which are still the fund's.
    update!(fund {
        cash: 200 * SCALE,
        units: 1_000
    })
    .await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.01", Some("35000"), None)).await?;
    assert!(told.contains("Only 0.00999 of the 0.01 Bitcoin"), "{told}");
    Ok(())
}

#[laravel::test]
async fn a_price_that_moves_before_yes_stops_it(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([
        vec![bitcoin("0.004", Some("35000"), None)],
        say("The price has already gone below that."),
    ]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    exchange.price(34_000);
    let again = owner.look().await;
    assert!(card(&again).starts_with("This can't be done any more, so pressing Yes will NOT place anything."));
    let done = owner.yes(&chat).await;
    assert!(is_warned(&done), "the warning follows a failure too");
    assert!(told_contains("below the price now, which is £34,000.00").await?);
    assert_eq!((exchange.requests(), exits().await?.len()), (0, 0));
    Ok(())
}

#[laravel::test]
async fn a_lost_answer_is_looked_up_and_never_sent_again(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    exchange.fault(Fault::LostReply);
    let _claude = claude([
        vec![bitcoin("0.004", Some("35000"), Some("50000"))],
        say("It is waiting."),
    ]);
    let chat = owner.ask("Both please", None).await;
    let done = owner.yes(&chat).await;
    assert!(is_warned(&done));
    assert!(told_contains("Kraken has it, and it is waiting for the price").await?);
    assert_eq!((exchange.requests(), &*exits().await?[0].state), (1, "waiting"));
    Ok(())
}

#[laravel::test]
async fn an_order_kraken_never_shows_is_not_known_until_it_must_have_failed(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    exchange.fault(Fault::NeverArrives);
    {
        let _claude = claude([vec![bitcoin("0.004", Some("35000"), None)], say("I don't know.")]);
        let chat = owner.ask("Stop-loss at £35,000", None).await;
        assert!(is_warned(&owner.yes(&chat).await));
    }
    assert!(told_contains("NOT KNOWN").await?);
    assert_eq!(&*exits().await?[0].state, "sent");
    exchange.fault(Fault::None);

    // Nothing else goes in while that might still turn up.
    app.travel(1.minutes());
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("Kraken hasn't said yet what happened"), "{told}");

    app.travel(4.minutes());
    let _claude = claude([vec![bitcoin("0.004", Some("35000"), None)], say("It is waiting.")]);
    let chat = owner.ask("Try again", None).await;
    owner.yes(&chat).await;
    let states: Vec<String> = exits().await?.into_iter().map(|exit| exit.state).collect();
    assert_eq!(
        (exchange.requests(), states),
        (2, vec!["not_placed".into(), "waiting".into()])
    );
    Ok(())
}

#[laravel::test]
async fn a_refusal_or_a_cancellation_is_never_called_protection(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    for (fault, told, state) in [
        (
            Fault::Refused,
            "Kraken refused it, so nothing was placed. Its reason: EOrder:Orders limit exceeded",
            "refused",
        ),
        (
            Fault::Cancelled,
            "Kraken cancelled it, so nothing is waiting and these coins are not protected",
            "done",
        ),
    ] {
        exchange.fault(fault);
        let _claude = claude([vec![bitcoin("0.004", Some("35000"), None)], say("It wasn't placed.")]);
        let chat = owner.ask("Stop-loss at £35,000", None).await;
        assert!(is_warned(&owner.yes(&chat).await));
        assert!(told_contains(told).await?, "{}", self::told().await?);
        assert_eq!(exits().await?.last().unwrap().state, state);
    }
    assert_eq!(exchange.requests(), 2);
    Ok(())
}

#[laravel::test]
async fn pressing_yes_twice_sends_one_order(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([vec![bitcoin("0.004", Some("35000"), None)], say("It is waiting.")]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    let (one, two) = laravel::task::join!(owner.answer(&chat, true), owner.answer(&chat, true));
    let mut statuses = [one.status().as_u16(), two.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    owner.answer(&chat, true).await.assert_status(409);
    assert_eq!((exchange.requests(), exits().await?.len()), (1, 1));
    Ok(())
}

#[laravel::test]
async fn no_means_nothing_is_sent(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([vec![bitcoin("0.004", Some("35000"), None)], say("Nothing was placed.")]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    let done: Value = owner.answer(&chat, false).await.assert_ok().json();
    assert!(!is_warned(&done));
    assert_eq!((exchange.requests(), exits().await?.len()), (0, 0));
    Ok(())
}

/// As if the server had stopped after a Yes: the order is saved, but the chat never heard back.
async fn saved_before_the_server_stopped(owner: &Device<'_>, chat: &Value) -> laravel::Result<()> {
    let user = User::query().order_by(User::id).first().await?.unwrap();
    owner.app.travel(1.seconds());
    create!(Exit {
        user_id: user.id,
        call_id: chat["waiting"][0]["id"].as_str().unwrap(),
        coin: "XBT",
        currency: "GBP",
        volume: SCALE / 250,
        stop_id: Some("0d1b345e-2821-40e2-ad83-4ecb18a06876"),
        stop_price: Some(35_000 * SCALE),
        take_id: None::<String>,
        take_price: None::<i64>,
        state: "sent",
        sold: 0,
        counted: 0,
        sent_at: laravel::now().timestamp().as_second(),
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_server_that_stops_half_way_never_sends_it_again(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([
        vec![bitcoin("0.004", Some("35000"), None)],
        say("I can't tell. Please look on Kraken."),
    ]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    saved_before_the_server_stopped(&owner, &chat).await?;

    let again = owner.look().await;
    assert!(card(&again).contains("You already said Yes"));
    // Even No can't take it back, so either answer only finds out what happened.
    let done: Value = owner.answer(&again, false).await.assert_ok().json();
    assert!(is_warned(&done));
    assert!(told_contains("NOT KNOWN").await?);
    assert_eq!((exchange.requests(), exits().await?.len()), (0, 1));
    Ok(())
}

#[laravel::test]
async fn asking_something_else_still_finds_out_what_happened(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let _claude = claude([
        vec![bitcoin("0.004", Some("35000"), None)],
        say("It never reached Kraken."),
        say("Bitcoin is £40,000."),
    ]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    saved_before_the_server_stopped(&owner, &chat).await?;
    app.travel(1.hours());
    let chat = owner
        .ask("What is Bitcoin's price?", chat["conversation"].as_str())
        .await;
    let warnings = chat["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|one| one["warning"] == true);
    assert_eq!(warnings.count(), 1);
    assert!(told_contains("It never reached Kraken, so nothing was placed").await?);
    assert_eq!((exchange.requests(), &*exits().await?[0].state), (0, "not_placed"));
    Ok(())
}

#[laravel::test]
async fn needs_a_sign_in_code_from_the_last_12_hours(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let stop = || bitcoin("0.004", Some("35000"), None);
    let without = person(false, false).await?;
    let without = Device {
        app: &app,
        session: sign_in(&app, &without).await,
    };
    let told = turned_down(&without, &exchange, stop()).await?;
    assert!(told.contains("two-step sign-in, which they haven't set up"), "{told}");

    let user = person(false, true).await?;
    let owner = Device {
        app: &app,
        session: sign_in(&app, &user).await,
    };
    // Signed in somewhere else without ever typing one there.
    {
        let _claude = claude([vec![stop()], say("Sign in again first.")]);
        app.post("/questions")
            .acting_as(&user)
            .json(json!({ "question": "Stop-loss at £35,000" }))
            .await
            .assert_ok()
            .assert_json_count_at("waiting", 0);
        assert!(told_contains("a sign-in code from the last 12 hours").await?);
    }

    // It can also run out between the card and Yes.
    app.travel((11 * 60 + 55).minutes());
    let _claude = claude([vec![stop()], say("Sign in again first.")]);
    let chat = owner.ask("Stop-loss at £35,000", None).await;
    assert!(card(&chat).starts_with("Put a stop-loss"));
    app.travel(6.minutes());
    owner.yes(&chat).await;
    assert!(told_contains("a sign-in code from the last 12 hours").await?);
    assert_eq!(exchange.requests(), 0);
    Ok(())
}

#[laravel::test]
async fn view_only_people_and_view_only_keys_cannot_place_one(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let viewer = person(true, true).await?;
    let viewer = Device {
        app: &app,
        session: sign_in(&app, &viewer).await,
    };
    let told = turned_down(&viewer, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("view-only access"), "{told}");

    exchange.with(|kraken| kraken.permissions.retain(|one| *one != "modify-trades"));
    let owner = owner(&app).await?;
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("Create & modify orders"), "{told}");
    Ok(())
}

#[laravel::test]
async fn two_for_the_same_coin_must_be_asked_for_together(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    let one = json!({ "coin": "BTC", "currency": "GBP", "amount": "0.004", "stop_loss_price": "35000" });
    let two = json!({ "coin": "XBT", "currency": "GBP", "amount": "0.004", "take_profit_price": "50000" });
    let _claude = claude([
        vec![Reply::calls(vec![(TOOL.into(), one), (TOOL.into(), two)])],
        vec![bitcoin("0.004", Some("35000"), Some("50000"))],
        say("Both are waiting."),
    ]);
    let chat = owner.ask("Both please", None).await;
    assert_eq!(chat["waiting"].as_array().unwrap().len(), 1);
    assert!(card(&chat).contains("a stop-loss and a take-profit on the same 0.004 Bitcoin"));
    owner.yes(&chat).await;
    assert_eq!(exchange.with(|kraken| kraken.requests[0].0.clone()), "AddGroup");
    Ok(())
}

#[laravel::test]
async fn says_so_when_kraken_is_unreachable_or_the_market_is_closed(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner(&app).await?;
    exchange.with(|kraken| {
        kraken.silent = true;
        kraken.market = "post_only";
    });
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(told.contains("Kraken has no open market for Bitcoin in GBP"), "{told}");
    laravel::cache::forget("kraken:names:4").await?;
    exchange.with(|kraken| kraken.market = "online");
    let told = turned_down(&owner, &exchange, bitcoin("0.004", Some("35000"), None)).await?;
    assert!(
        told.contains("Kraken couldn't be reached just now, so nothing was placed"),
        "{told}"
    );
    Ok(())
}
