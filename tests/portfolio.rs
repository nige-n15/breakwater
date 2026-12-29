//! Showing the person's own Kraken account. Nothing in it may trade.

use std::sync::{Arc, Mutex};

use app::ai::Assistant;
use app::ai::assistant::look_at_orders;
use app::models::{Order, User};
use app::trading::SCALE;
use app::trading::portfolio::{self, Account, Asset, Origin, Snapshot};
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Kraken {
    permissions: Vec<&'static str>,
    balances: Value,
    orders: Value,
    /// Newest first: (ID, pair, side, volume, cost, fee).
    trades: Vec<(
        String,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )>,
    /// What Kraken says about each order, by its ID. A trade's order is its own ID with an O in front.
    explained: Value,
    down: bool,
    /// Whether past exchange rates can be fetched.
    rates: bool,
    calls: Vec<String>,
    nonce: u64,
}

#[derive(Clone)]
struct Exchange(Arc<Mutex<Kraken>>, Option<Arc<client::HttpFake>>);

impl Exchange {
    fn with<T>(&self, change: impl FnOnce(&mut Kraken) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }

    fn calls(&self, endpoint: &str) -> usize {
        self.with(|kraken| kraken.calls.iter().filter(|call| *call == endpoint).count())
    }

    fn reply(&self, request: &Request) -> FakeResponse {
        let url = request.url();
        let endpoint = url.rsplit('/').next().unwrap().split('?').next().unwrap().to_owned();
        let mut kraken = self.0.lock().unwrap();
        kraken.calls.push(endpoint.clone());
        if kraken.down {
            return client::response().status(502).body("Bad gateway");
        }
        if url.contains("/private/") {
            let nonce: u64 = request.data()["nonce"].as_str().unwrap().parse().unwrap();
            assert!(nonce > kraken.nonce, "nonces must arrive in order");
            kraken.nonce = nonce;
        }
        let result = match endpoint.as_str() {
            "GetApiKeyInfo" => json!({ "permissions": kraken.permissions }),
            "BalanceEx" => kraken.balances.clone(),
            "OpenOrders" => json!({ "open": kraken.orders }),
            "TradesHistory" => {
                let start = request.data()["cursor"].as_str().map_or(0, |cursor| {
                    cursor.strip_prefix("next+/=").unwrap().parse::<usize>().unwrap()
                });
                let time = |i: usize| 1_781_000_000.5 - i as f64;
                let end = request.data()["end"]
                    .as_str()
                    .map_or(f64::MAX, |end| end.parse().unwrap());
                let page: serde_json::Map<_, _> = kraken
                    .trades
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| time(*i) <= end)
                    .skip(start)
                    .take(100)
                    .map(|(i, (id, pair, side, vol, cost, fee))| {
                        (
                            id.clone(),
                            json!({
                                "ordertxid": format!("O{id}"), "pair": pair, "type": side, "vol": vol, "cost": cost, "fee": fee,
                                "price": "30000.0", "time": time(i),
                            }),
                        )
                    })
                    .collect();
                let last = kraken.trades.last().map(|trade| trade.0.clone());
                let more = !page.is_empty() && !page.contains_key(&last.unwrap());
                let mut result = json!({ "trades": page, "count": 0 });
                if more {
                    result["cursor"] = json!({ "next": format!("next+/={}", start + 100) });
                }
                result
            }
            "QueryOrders" => {
                let asked = request.data()["txid"].as_str().unwrap().to_owned();
                let asked: Vec<&str> = asked.split(',').collect();
                assert!(asked.len() <= 50, "Kraken explains at most 50 at once");
                let found: serde_json::Map<_, _> = asked
                    .into_iter()
                    .filter(|id| kraken.explained[id] != "missing")
                    .map(|id| {
                        let known = kraken.explained[id].clone();
                        let plain = json!({ "cl_ord_id": null, "oflags": "fciq", "misc": "", "descr": { "ordertype": "limit" } });
                        (id.to_owned(), if known.is_null() { plain } else { known })
                    })
                    .collect();
                json!(found)
            }
            "Assets" => json!({
                "XXBT": { "altname": "XBT" }, "ZGBP": { "altname": "GBP" }, "ZUSD": { "altname": "USD" },
                "DOT": { "altname": "DOT" }, "NEW": { "altname": "NEW" }, "ODD": { "altname": "ODD" },
            }),
            "AssetPairs" => json!({
                "XXBTZGBP": { "altname": "XBTGBP", "base": "XXBT", "quote": "ZGBP" },
                "ZGBPZUSD": { "altname": "GBPUSD", "base": "ZGBP", "quote": "ZUSD" },
                "DOTGBP": { "altname": "DOTGBP", "base": "DOT", "quote": "ZGBP" },
                "NEWUSD": { "altname": "NEWUSD", "base": "NEW", "quote": "ZUSD" },
                "XXBTZUSD": { "altname": "XBTUSD", "base": "XXBT", "quote": "ZUSD" },
            }),
            "Ticker" => {
                let prices = json!({
                    "XXBTZGBP": { "a": ["40010.0"], "b": ["40000.0"] },
                    "ZGBPZUSD": { "a": ["1.25"], "b": ["1.24"] },
                    "DOTGBP": { "a": ["3.1"], "b": ["3.0"], "v": ["1", "2"], "p": ["3", "3"] },
                    "NEWUSD": { "a": ["2.6"], "b": ["2.5"] },
                });
                let asked = url.split("pair=").nth(1).unwrap().replace("%2C", ",");
                let result: serde_json::Map<_, _> = asked
                    .split(',')
                    .map(|pair| (pair.to_owned(), prices[pair].clone()))
                    .collect();
                assert!(
                    result.values().all(|price| !price.is_null()),
                    "one unknown market spoils them all"
                );
                json!(result)
            }
            "OHLC" => {
                let today = laravel::now().timestamp().as_second().div_euclid(86_400) * 86_400;
                let rows: Vec<_> = (0..=100)
                    .rev()
                    .map(|ago| json!([today - ago * 86_400, "2", "2", "2", "2.0", "2", "5", 9]))
                    .collect();
                // Two dollars to the pound for the first days, then four.
                let rates: Vec<_> = [(3_000, "2.0"), (100, "4.0")]
                    .map(|(ago, rate)| json!([today - ago * 86_400, "2", "2", "2", rate, "2", "5", 9]))
                    .into();
                let known = kraken.rates;
                json!({ "DOTGBP": rows, "ZGBPZUSD": if known { json!(rates) } else { Value::Null }, "last": today })
            }
            other => panic!("looking must never call {other}"),
        };

        let sent = laravel::now()
            .timestamp()
            .strftime("%a, %d %b %Y %H:%M:%S GMT")
            .to_string();
        client::response()
            .header("date", &sent)
            .json(json!({ "error": [], "result": result }))
    }
}

fn exchange(app: &Application) -> Exchange {
    app.travel_to("2026-06-10T00:05:00Z".parse::<Timestamp>().unwrap());
    let mut exchange = Exchange(
        Arc::new(Mutex::new(Kraken {
            permissions: vec!["query-funds", "query-open-trades", "query-closed-trades"],
            balances: json!({
                "ZGBP": { "balance": "100.5000", "hold_trade": "20.0000" },
                "XXBT": { "balance": "0.0040000000", "hold_trade": "0.0010000000" },
                "XBT.F": { "balance": "0.0010000000", "hold_trade": "0.0000" },
                "DOT28.S": { "balance": "10.0000000000", "hold_trade": "0.0000" },
                "NEW": { "balance": "4.0000", "hold_trade": "0.0000" },
                "ODD": { "balance": "7.0000", "hold_trade": "0.0000" },
                "ZUSD": { "balance": "0.0000", "hold_trade": "0.0000" },
            }),
            orders: json!({}),
            trades: vec![],
            explained: json!({}),
            down: false,
            rates: false,
            calls: vec![],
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

async fn look() -> laravel::Result<Snapshot> {
    Ok(portfolio::latest().await?.expect("a key is set"))
}

fn asset<'a>(account: &'a Account, code: &str) -> &'a Asset {
    account.assets.iter().find(|asset| asset.code == code).unwrap()
}

fn trade(
    id: &str,
    side: &'static str,
    vol: &'static str,
    cost: &'static str,
) -> (
    String,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    (id.to_owned(), "XXBTZGBP", side, vol, cost, "1.0")
}

#[laravel::test]
async fn adds_up_every_kind_of_balance_in_pounds(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let account = look().await?.account.unwrap();

    let bitcoin = asset(&account, "XBT");
    assert_eq!(
        (bitcoin.amount, bitcoin.in_orders, bitcoin.locked),
        (500_000, 100_000, 0)
    );
    assert_eq!(bitcoin.value, Some(200 * SCALE));
    let staked = asset(&account, "DOT");
    assert_eq!((staked.locked, staked.value), (10 * SCALE, Some(30 * SCALE)));
    // Only sold for dollars: 4 at $2.50, with $1.25 to the pound.
    assert_eq!(asset(&account, "NEW").value, Some(8 * SCALE));
    assert_eq!(asset(&account, "ODD").value, None);
    assert_eq!(account.total, 338 * SCALE + SCALE / 2);
    assert_eq!(account.assets.len(), 5, "empty balances are left out");
    assert_eq!((&*account.assets[0].name, &*account.assets[4].name), ("Bitcoin", "ODD"));
    Ok(())
}

#[laravel::test]
async fn says_what_was_paid_only_when_the_trades_explain_it(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    // Bought 0.01 for £301, then sold half of it.
    exchange.with(|kraken| {
        kraken.trades = vec![
            trade("T2", "sell", "0.005", "160.0"),
            trade("T1", "buy", "0.01", "300.0"),
        ]
    });
    let account = look().await?.account.unwrap();
    assert_eq!(asset(&account, "XBT").paid, Some(150 * SCALE + SCALE / 2));
    assert_eq!(asset(&account, "DOT").paid, None);
    assert_eq!((&*account.trades[0].id, account.all_trades), ("T2", true));
    // Half cost £150.50 and brought in £159 after the fee.
    assert_eq!(account.taken, Some(8 * SCALE + SCALE / 2));

    // A deposit makes the cost unknown.
    exchange.with(|kraken| kraken.balances["XXBT"]["balance"] = json!("0.0090000000"));
    app.travel(31.seconds());
    assert_eq!(asset(&look().await?.account.unwrap(), "XBT").paid, None);
    Ok(())
}

#[laravel::test]
async fn an_old_gap_in_the_trades_does_not_hide_what_was_paid_since(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| {
        kraken.trades = vec![
            trade("T5", "sell", "0.0025", "110.0"),
            trade("T4", "buy", "0.0050", "199.0"),
            trade("T3", "buy", "0.0025", "99.0"),
            // Bought, then moved to a wallet elsewhere.
            trade("T1", "buy", "0.02", "900.0"),
        ]
    });
    let account = look().await?.account.unwrap();
    // £300 for 0.0075, then a third of it sold.
    assert_eq!(asset(&account, "XBT").paid, Some(200 * SCALE));

    // Coins sent in are still not explained.
    exchange.with(|kraken| kraken.balances["XXBT"]["balance"] = json!("0.0060000000"));
    app.travel(31.seconds());
    assert_eq!(asset(&look().await?.account.unwrap(), "XBT").paid, None);
    Ok(())
}

#[laravel::test]
async fn keeps_older_trades_without_asking_for_them_again(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let many = |from: usize, to: usize| {
        (from..to)
            .rev()
            .map(|i| trade(&format!("T{i:04}"), "buy", "0.0001", "3.0"))
            .collect::<Vec<_>>()
    };
    exchange.with(|kraken| kraken.trades = many(0, 250));
    let account = look().await?.account.unwrap();
    assert_eq!(
        (
            account.trades.len(),
            account.all_trades,
            exchange.calls("TradesHistory")
        ),
        (250, true, 3)
    );

    exchange.with(|kraken| kraken.trades = many(0, 255));
    app.travel(1.minutes());
    let account = look().await?.account.unwrap();
    assert_eq!(
        (
            account.trades.len(),
            account.all_trades,
            exchange.calls("TradesHistory")
        ),
        (255, true, 4)
    );

    app.travel(1.minutes());
    exchange.with(|kraken| kraken.trades = many(0, 900));
    let account = look().await?.account.unwrap();
    assert!(!account.all_trades, "only the newest are known so far");
    for _ in 0..6 {
        app.travel(1.minutes());
        portfolio::tick().await?;
    }
    let account = look().await?.account.unwrap();
    assert_eq!((account.trades.len(), account.all_trades), (900, true));
    Ok(())
}

#[laravel::test]
async fn refreshes_at_most_twice_a_minute_and_keeps_the_last_good_figures(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let viewer = User::factory().create().await?;
    let page = async || app.get("/").acting_as(&viewer).await.assert_ok().assert_inertia();
    page().await.equals("account.checked", Value::Null);
    assert_eq!(exchange.calls("BalanceEx"), 0, "opening the page never calls Kraken");

    portfolio::tick().await?;
    look().await?;
    assert_eq!(exchange.calls("BalanceEx"), 1);
    page()
        .await
        .equals("account.total", 338.5)
        .equals("account.cash", 100.5)
        .equals("account.coins", 238.0)
        .equals("account.problem", Value::Null)
        .has_count("account.assets", 5);

    exchange.with(|kraken| kraken.down = true);
    app.travel(11.minutes());
    portfolio::tick().await?;
    let snapshot = look().await?;
    assert!(snapshot.problem.is_some());
    page()
        .await
        .equals("account.total", 338.5)
        .equals("account.stale", true);

    exchange.with(|kraken| kraken.down = false);
    app.travel(1.minutes());
    assert!(look().await?.problem.is_none());
    Ok(())
}

#[laravel::test]
async fn refuses_a_key_that_can_move_money_out(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| kraken.permissions.push("withdraw-funds"));
    let snapshot = look().await?;
    assert!(snapshot.account.is_none());
    assert!(
        snapshot
            .problem
            .unwrap()
            .contains("must not have the withdraw-funds permission")
    );
    assert_eq!(exchange.calls("BalanceEx"), 0);

    exchange.with(|kraken| kraken.permissions = vec!["query-funds"]);
    app.travel(1.minutes());
    assert!(
        look()
            .await?
            .problem
            .unwrap()
            .contains("needs the query-open-trades permission")
    );

    // The key that trades for the fund can also be used to look.
    exchange.with(|kraken| {
        kraken.permissions = vec![
            "query-funds",
            "query-open-trades",
            "query-closed-trades",
            "modify-trades",
        ]
    });
    app.travel(1.minutes());
    assert!(look().await?.account.is_some());
    Ok(())
}

#[laravel::test]
async fn shows_the_assistant_open_orders_and_trades(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| {
        kraken.trades = vec![trade("T1", "buy", "0.005", "150.0")];
        kraken.orders = json!({
            "O1": { "opentm": 1_780_000_000.25, "vol": "0.002", "vol_exec": "0.0005", "descr": {
                "pair": "XBTGBP", "type": "sell", "ordertype": "limit", "price": "45000.0", "price2": "0",
                "leverage": "none", "order": "sell 0.002 XBTGBP @ limit 45000.0" } },
            "O2": { "opentm": 1_780_000_009.0, "vol": "0.001", "vol_exec": "0", "descr": {
                "pair": "XBTGBP", "type": "sell", "ordertype": "trailing-stop", "price": "+5%", "price2": "0",
                "leverage": "2:1", "order": "sell 0.001 XBTGBP @ trailing stop +5%" } },
        });
    });
    let seen = look_at_orders("kraken".into(), None, None, None).await?;
    let (trailing, limit) = (&seen["open_orders"][0], &seen["open_orders"][1]);
    assert_eq!(
        (&limit["coin"], &limit["limit_price_or_trigger_price"]),
        (&json!("Bitcoin"), &json!(45_000.0))
    );
    assert_eq!(
        (&limit["amount_traded_so_far"], &limit["uses_borrowed_money"]),
        (&json!("0.00050000"), &json!(false))
    );
    assert_eq!(
        (
            &trailing["limit_price_or_trigger_price"],
            &trailing["uses_borrowed_money"]
        ),
        (&Value::Null, &json!(true))
    );
    assert_eq!(
        (&seen["trades"][0]["cost"], &seen["trades"][0]["priced_in"]),
        (&json!(150.0), &json!("GBP"))
    );
    assert_eq!(seen["older_trades_not_loaded_yet"], false);
    // It would sell at 40,000 now, and waits for 45,000.
    assert_eq!(
        (&limit["price_now"], &limit["percent_from_price_now"]),
        (&json!(40_000.0), &json!(12.5))
    );
    assert_eq!(
        seen["totals_of_all_matching_trades"],
        json!([{ "currency": "GBP", "bought": 150.0, "sold": 0.0, "fees": 1.0 }])
    );
    let other = look_at_orders("kraken".into(), Some("dot".into()), None, None).await?;
    assert_eq!(
        (&other["open_orders"], &other["matching_trades"]),
        (&json!([]), &json!(0))
    );
    let same = look_at_orders("kraken".into(), Some("BTC".into()), None, None).await?;
    assert_eq!(same["matching_trades"], 1);
    Ok(())
}

#[laravel::test]
async fn follows_costs_through_losses_swaps_and_fresh_starts(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    // Newest first. An old dollar purchase was sold off completely, then £301 bought what is held now.
    let dollars = |id: &str, side, vol, cost| (id.to_owned(), "XXBTZUSD", side, vol, cost, "0.0");
    exchange.with(|kraken| {
        kraken.trades = vec![
            trade("T3", "buy", "0.005", "300.0"),
            trade("T2", "sell", "0.002", "50.0"),
            dollars("T1", "buy", "0.002", "90.0"),
        ];
    });
    let account = look().await?.account.unwrap();
    assert_eq!(asset(&account, "XBT").paid, Some(301 * SCALE));
    assert_eq!(account.taken, None, "what the dollars were worth isn't known");
    Ok(())
}

#[laravel::test]
async fn turns_dollar_trades_into_pounds_at_that_days_rate(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let trade = |id: &str, pair, side, vol, cost| (id.to_owned(), pair, side, vol, cost, "2.0");
    exchange.with(|kraken| {
        kraken.rates = true;
        kraken.trades = vec![
            trade("T5", "XXBTZUSD", "buy", "0.005", "198.0"),
            // Kraken took the 0.4% fee in Bitcoin, so this was all of it.
            trade("T4", "XXBTZGBP", "sell", "0.00996", "152.0"),
            trade("T3", "XXBTZUSD", "buy", "0.01", "398.0"),
            // Swapping pounds for dollars is neither a gain nor a loss.
            trade("T1", "ZGBPZUSD", "sell", "100.0", "400.0"),
        ];
    });
    let account = look().await?.account.unwrap();
    // $200 at $4 to the pound.
    assert_eq!(asset(&account, "XBT").paid, Some(50 * SCALE));
    // £150 back for the $400, which was £100.
    assert_eq!(account.taken, Some(50 * SCALE));
    Ok(())
}

#[laravel::test]
async fn analyses_any_coin_in_its_own_currency(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let viewer = User::factory().create().await?;
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let fake = Assistant::fake()
        .script([
            Reply::call("analyse_market", json!({ "coin": "dot" })),
            Reply::call("analyse_market", json!({ "coin": "NOPE" })),
            Reply::call("look_at_accounts", json!({})),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();
    let chat = app
        .post("/questions")
        .acting_as(&viewer)
        .json(json!({ "question": "How is DOT?" }))
        .await
        .assert_ok()
        .json();
    fake.assert_tool_called("analyse_market");
    let rows = laravel::db::table("agent_conversation_messages")
        .select(["payload"])
        .filter(laravel::db::col("conversation_id").eq(chat["conversation"].as_str().unwrap()))
        .get::<(String,)>()
        .await?;
    seen.lock().unwrap().extend(rows.into_iter().map(|row| row.0));
    let all = seen.lock().unwrap().join("\n").replace('\\', "");
    for words in [
        "\"coin\":\"Polkadot\"",
        "\"every_price_is_in\":\"GBP\"",
        "\"to_buy\":3.1",
        "\"percent_change_since_last_finish_at_midnight_utc\":50.0",
        "\"website_rule\":null",
        "no market for NOPE",
        "\"this_person_can_trade\":",
        // A fifth of £200 of Bitcoin, £30 of DOT and £8 of NEW.
        "\"pounds_lost_if_every_coin_fell_20_percent\":47.6",
        "\"pounds_lost_if_all_of_it_were_in_coins_and_they_fell_20_percent\":67.7",
        "\"free_to_sell_now\":\"0.00400000\"",
    ] {
        assert!(all.contains(words), "{words} in {all}");
    }
    Ok(())
}

#[laravel::test]
async fn says_what_was_behind_each_trade(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    for (client_id, asked) in [("ours", false), ("theirs", true)] {
        create!(Order {
            client_id: client_id,
            asked: asked,
            side: "sell",
            state: "done",
            volume: 1,
            limit_price: 1,
            held_before: 1,
            filled: 1,
            cost: 1,
            fee: 0,
            sent_at: 0,
        })
        .await?;
    }
    let order = |id: Value, flags: &str, misc: &str, kind: &str| json!({ "cl_ord_id": id, "oflags": flags, "misc": misc, "descr": { "ordertype": kind } });
    exchange.with(|kraken| {
        kraken.trades = (0..10)
            .map(|i| trade(&format!("T{i}"), "buy", "0.001", "30.0"))
            .collect();
        kraken.explained = json!({
            "OT0": order(json!("ours"), "fciq", "", "limit"),
            "OT1": order(json!("theirs"), "fciq", "", "limit"),
            "OT2": order(Value::Null, "fciq,triggered_by_automation", "", "market"),
            "OT3": order(Value::Null, "fciq", "stopped", "stop-loss-limit"),
            "OT4": order(Value::Null, "fciq", "", "trailing-stop"),
            "OT5": order(Value::Null, "fciq", "touched", "take-profit"),
            "OT6": order(Value::Null, "fciq", "liquidated", "market"),
            // Someone else's ID proves nothing about who placed it.
            "OT7": order(json!("another-app"), "fciq", "", "limit"),
            "OT9": "missing",
        });
    });
    let account = look().await?.account.unwrap();
    let origins: Vec<_> = account.trades.iter().map(|trade| trade.origin.unwrap()).collect();
    assert_eq!(
        origins,
        [
            Origin::Rule,
            Origin::Asked,
            Origin::Bot,
            Origin::StopLoss,
            Origin::StopLoss,
            Origin::TakeProfit,
            Origin::Liquidation,
            Origin::Outside,
            Origin::Outside,
            Origin::Unknown,
        ]
    );
    let seen = look_at_orders("kraken".into(), None, None, None).await?;
    assert_eq!(seen["trades"][3]["came_from"], "automatic: a stop-loss was reached");

    app.travel(1.minutes());
    look().await?;
    assert_eq!(exchange.calls("QueryOrders"), 1, "answers never change, so ask once");
    Ok(())
}

#[laravel::test]
async fn explains_a_long_history_a_little_at_a_time(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| {
        kraken.trades = (0..70)
            .map(|i| trade(&format!("T{i}"), "buy", "0.001", "30.0"))
            .collect();
    });
    let explained = |snapshot: Snapshot| {
        let trades = snapshot.account.unwrap().trades;
        trades.iter().take_while(|trade| trade.origin.is_some()).count()
    };
    assert_eq!(explained(look().await?), 50);
    app.travel(1.minutes());
    assert_eq!(explained(look().await?), 70);
    Ok(())
}
