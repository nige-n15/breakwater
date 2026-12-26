mod support;

use std::sync::{Arc, Mutex};

use app::ai::Assistant;
use app::ai::assistant::describe;
use app::models::{Exit, Fund, Order, Settings, User};
use app::trading::broker::{self, Instruction, Placed, Ticket};
use app::trading::{SCALE, live};
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use support::{Market, ending};

const POUNDS: i64 = 500 * SCALE;
/// Bitcoin the owner already had. The fund must never touch it.
const OWN_BITCOIN: i64 = SCALE / 100;
const PERMISSIONS: [&str; 4] = [
    "query-funds",
    "query-open-trades",
    "query-closed-trades",
    "modify-trades",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    /// The order trades, but the answer never comes back.
    LostReply,
    /// The order never reaches Kraken.
    NeverArrives,
    /// Only this percent trades.
    Partial(i64),
    Refused,
    /// Kraken says the market is only taking certain orders.
    MarketMode,
    /// Traded, but Kraken lists it as still open.
    StillOpen,
}

struct Kraken {
    pounds: i64,
    bitcoin: i64,
    fault: Fault,
    /// (client ID, side, limit, volume, filled, cost, fee)
    orders: Vec<(String, String, i64, i64, i64, i64, i64)>,
    asked: usize,
    nonce: u64,
    permissions: Vec<&'static str>,
    addresses: Vec<&'static str>,
    expires: &'static str,
}

#[derive(Clone)]
struct Exchange {
    market: Market,
    kraken: Arc<Mutex<Kraken>>,
    _http: Option<Arc<client::HttpFake>>,
}

fn decimal(amount: i64) -> String {
    format!("{}.{:08}", amount / SCALE, amount % SCALE)
}

fn scaled(text: &str) -> i64 {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    format!("{whole}{fraction:0<8}").parse().unwrap()
}

fn times(amount: i64, price: i64) -> i64 {
    (i128::from(amount) * i128::from(price) / i128::from(SCALE)) as i64
}

impl Exchange {
    fn with<T>(&self, change: impl FnOnce(&mut Kraken) -> T) -> T {
        change(&mut self.kraken.lock().unwrap())
    }

    fn fault(&self, fault: Fault) {
        self.with(|kraken| kraken.fault = fault);
    }

    fn asked(&self) -> usize {
        self.with(|kraken| kraken.asked)
    }

    fn sides(&self) -> Vec<String> {
        self.with(|kraken| kraken.orders.iter().map(|order| order.1.clone()).collect())
    }

    fn reply(&self, request: &Request) -> FakeResponse {
        let data = request.data();
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
        assert_eq!(request.header("API-Key"), Some("test-key"));
        assert!(request.header("API-Sign").is_some_and(|sign| sign.len() == 88));
        let mut kraken = self.kraken.lock().unwrap();
        let nonce: u64 = text("nonce").parse().unwrap();
        assert!(nonce > kraken.nonce, "Kraken refuses a nonce that does not increase");
        kraken.nonce = nonce;

        let endpoint = request.url().rsplit('/').next().unwrap().to_owned();
        let result = match endpoint.as_str() {
            "GetApiKeyInfo" => {
                json!({ "permissions": kraken.permissions, "ip_allowlist": kraken.addresses, "valid_until": kraken.expires, "query_to": "0" })
            }
            // Kraken sends more decimals for balances than for orders.
            "BalanceEx" => json!({
                "ZGBP": { "balance": decimal(kraken.pounds), "hold_trade": "0.0000" },
                "XXBT": { "balance": format!("{}00", decimal(kraken.bitcoin)), "hold_trade": "0.0000000000" },
            }),
            "OpenOrders" if kraken.fault == Fault::StillOpen => {
                let id = text("cl_ord_id");
                json!({ "open": { "TX": { "cl_ord_id": id, "status": "open", "vol_exec": "0.0" } } })
            }
            "OpenOrders" => json!({ "open": {} }),
            "ClosedOrders" => {
                let found: serde_json::Map<_, _> = kraken
                    .orders
                    .iter()
                    .filter(|order| order.0 == text("cl_ord_id"))
                    .map(|(id, _, _, volume, filled, cost, fee)| {
                        let status = if filled == volume { "closed" } else { "canceled" };
                        let order = json!({
                            "cl_ord_id": id, "status": status, "vol": decimal(*volume),
                            "vol_exec": decimal(*filled), "cost": decimal(*cost), "fee": decimal(*fee),
                        });
                        (format!("TX-{id}"), order)
                    })
                    .collect();
                json!({ "closed": found, "count": 0 })
            }
            "AddOrder" => return self.add(&mut kraken, &data, text),
            other => panic!("unexpected call to {other}"),
        };
        client::response().json(json!({ "error": [], "result": result }))
    }

    fn add(&self, kraken: &mut Kraken, data: &serde_json::Value, text: impl Fn(&str) -> String) -> FakeResponse {
        for (key, value) in [
            ("pair", "XBTGBP"),
            ("ordertype", "limit"),
            ("timeinforce", "IOC"),
            ("oflags", "fciq"),
        ] {
            assert_eq!(text(key), value);
        }
        let deadline: Timestamp = text("deadline").parse().unwrap();
        let left = deadline.as_second() - laravel::now().timestamp().as_second();
        assert!((2..=60).contains(&left));
        let accepted = client::response().json(json!({ "error": [], "result": { "txid": ["TX"] } }));
        if data["validate"] == "true" && kraken.fault == Fault::NeverArrives {
            return client::response().status(502).body("Bad gateway");
        }
        if data["validate"] == "true" {
            return accepted;
        }

        kraken.asked += 1;
        let refused = |why: &str| client::response().json(json!({ "error": [why] }));
        let percent = match kraken.fault {
            Fault::Refused => return refused("EOrder:Insufficient funds"),
            Fault::MarketMode => return refused("EService:Market in post_only mode"),
            Fault::NeverArrives => return client::response().status(502).body("Bad gateway"),
            Fault::Partial(percent) => percent,
            _ => 100,
        };
        let (volume, limit) = (scaled(&text("volume")), scaled(&text("price")));
        let price = self.market.pounds() * SCALE;
        let buying = text("type") == "buy";
        let price = if buying { price + 10 * SCALE } else { price };
        assert!(if buying { price <= limit } else { price >= limit });
        let filled = volume * percent / 100;
        let cost = times(filled, price);
        let fee = cost / 125;
        if buying {
            kraken.pounds -= cost + fee;
            kraken.bitcoin += filled;
        } else {
            kraken.pounds += cost - fee;
            kraken.bitcoin -= filled;
        }
        let id = text("cl_ord_id");
        assert!(
            kraken.orders.iter().all(|order| order.0 != id),
            "the same order was sent twice"
        );
        kraken.orders.push((id, text("type"), limit, volume, filled, cost, fee));
        if kraken.fault == Fault::LostReply {
            return client::response().status(504).body("Gateway timeout");
        }
        accepted
    }
}

/// Five past midnight on 10 June 2026, with nothing switched on.
fn exchange(app: &Application) -> Exchange {
    app.travel_to("2026-06-10T00:05:00Z".parse::<Timestamp>().unwrap());
    let kraken = Kraken {
        pounds: POUNDS,
        bitcoin: OWN_BITCOIN,
        fault: Fault::None,
        orders: vec![],
        asked: 0,
        nonce: 0,
        permissions: PERMISSIONS.to_vec(),
        addresses: vec!["203.0.113.7"],
        expires: "0",
    };
    let mut exchange = Exchange {
        market: Market::new(),
        kraken: Arc::new(Mutex::new(kraken)),
        _http: None,
    };
    let (private, public) = (exchange.clone(), exchange.market.clone());
    let http = client::fake()
        .with("api.kraken.com/0/private/*", move |request: &Request| {
            private.reply(request)
        })
        .with("api.kraken.com/0/public/*", move |request: &Request| {
            public.reply(request)
        })
        .prevent_stray_requests();
    exchange._http = Some(Arc::new(http));
    exchange
}

async fn started(app: &Application) -> laravel::Result<Exchange> {
    let exchange = exchange(app);
    live::start().await?;
    Ok(exchange)
}

async fn holding(app: &Application) -> laravel::Result<Exchange> {
    let exchange = started(app).await?;
    exchange.market.closes(ending(50_001));
    live::tick().await?;
    assert!(fund().await?.units > 0);
    Ok(exchange)
}

/// Whether each order was asked for by a person, oldest first.
async fn asked_for() -> laravel::Result<Vec<bool>> {
    let mut orders = Order::query().get().await?;
    orders.sort_by_key(|order| order.id);
    Ok(orders.iter().map(|order| order.asked).collect())
}

async fn fund() -> laravel::Result<Fund> {
    Fund::find_or_fail(1).await
}

/// The fund's own books must equal what really happened at Kraken.
async fn assert_books_match(exchange: &Exchange) -> laravel::Result<()> {
    let fund = fund().await?;
    let (pounds, bitcoin) = exchange.with(|kraken| (kraken.pounds, kraken.bitcoin));
    assert_eq!(fund.cash - 200 * SCALE, pounds - POUNDS);
    assert_eq!(fund.units, bitcoin - OWN_BITCOIN);
    Ok(())
}

#[laravel::test]
async fn nothing_happens_until_someone_starts_it_from_the_terminal(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.market.closes(ending(50_001));
    live::tick().await?;
    assert_eq!((exchange.asked(), Fund::query().count().await?), (0, 0));

    app.command("live:start")
        .expects_confirmation("This uses REAL money. Switch it on?", false)
        .await
        .assert_failed();
    live::tick().await?;
    assert_eq!((exchange.asked(), Fund::query().count().await?), (0, 0));

    app.command("live:start")
        .expects_confirmation("This uses REAL money. Switch it on?", true)
        .await
        .assert_successful();
    live::tick().await?;
    assert_eq!(exchange.asked(), 1);
    Ok(())
}

#[laravel::test]
async fn cannot_start_while_a_stop_loss_from_the_chat_is_waiting(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    create!(Exit {
        user_id: 1,
        call_id: "call",
        coin: "XBT",
        currency: "GBP",
        volume: OWN_BITCOIN,
        stop_id: Some("own-stop-loss"),
        stop_price: Some(35_000 * SCALE),
        take_id: None::<String>,
        take_price: None::<i64>,
        state: "waiting",
        sold: 0,
        counted: 0,
        sent_at: 0,
    })
    .await?;
    exchange.fault(Fault::StillOpen);
    let refused = live::start().await.unwrap_err();
    assert!(refused.to_string().contains("still waiting"), "{refused}");
    assert_eq!(Fund::query().count().await?, 0);
    // It has sold, or someone cancelled it.
    exchange.fault(Fault::None);
    live::start().await
}

#[laravel::test]
async fn buys_a_quarter_once_then_sells_only_its_own_bitcoin(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    live::tick().await?;
    assert_eq!(exchange.asked(), 0, "the average has not been beaten yet");

    app.travel(1.day());
    exchange.market.closes(ending(50_001));
    live::tick().await?;
    let spent = 200 * SCALE - fund().await?.cash;
    assert!(spent <= 50 * SCALE && spent > 49 * SCALE);
    for _ in 0..3 {
        app.travel(5.minutes());
        live::tick().await?;
    }
    assert_eq!(exchange.sides(), ["buy"]);

    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    live::tick().await?;
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(fund().await?.units, 0);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn saved_settings_steer_the_next_check(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    let mut settings = Settings::current().await?;
    update!(settings {
        average_days: 10,
        size: 40,
        buy_slip: 100,
        sell_slip: 500
    })
    .await?;
    // Below the 50-day average but above the 10-day one.
    let mut closes = support::flat();
    closes[380..399].fill(40_000);
    closes[399] = 41_000;
    exchange.market.closes(closes.clone());
    live::tick().await?;
    let spent = 200 * SCALE - fund().await?.cash;
    assert!(spent <= 80 * SCALE && spent > 78 * SCALE);
    // 40,010 plus 1%.
    assert_eq!(exchange.with(|kraken| kraken.orders[0].2), 4_041_010_000_000);

    update!(settings { average_days: 50 }).await?;
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    // 40,000 minus 5%.
    assert_eq!(exchange.with(|kraken| kraken.orders[1].2), 38_000 * SCALE);

    update!(settings {
        average_days: 10,
        buys_per_day: 1
    })
    .await?;
    live::tick().await?;
    assert_eq!(exchange.asked(), 2, "today's one buy is used up");
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_saved_loss_limit_moves_the_real_floor(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let mut settings = Settings::current().await?;
    update!(settings { max_loss: 5 }).await?;
    // A quarter in Bitcoin, falling 30%, loses about 7.5%.
    exchange.market.price(28_000);
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert!(fund().await?.stopped);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn an_order_whose_answer_is_lost_is_looked_up_and_never_sent_again(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::LostReply);
    live::tick().await?;
    exchange.fault(Fault::None);
    app.travel(5.minutes());
    live::tick().await?;
    assert_eq!(exchange.asked(), 1);
    assert!(fund().await?.units > 0);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn an_order_kraken_never_shows_stops_all_trading_until_someone_checks(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::NeverArrives);
    live::tick().await?;
    exchange.fault(Fault::None);
    app.travel(5.minutes());
    live::tick().await?;
    assert!(fund().await?.halted.is_none());
    for _ in 0..3 {
        app.travel(5.minutes());
        live::tick().await?;
    }
    assert!(fund().await?.halted.is_some());
    assert_eq!(exchange.asked(), 1);
    assert!(live::start().await.is_err(), "starting must not skip the check");

    app.command("live:clear")
        .expects_confirmation("Have you checked your orders on Kraken?", true)
        .await
        .assert_successful();
    live::tick().await?;
    assert_eq!(exchange.asked(), 1, "clearing alone does not buy");
    live::start().await?;
    live::tick().await?;
    assert_eq!(exchange.asked(), 2);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn part_filled_buys_are_kept_and_part_filled_sales_are_finished(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::Partial(40));
    live::tick().await?;
    app.travel(5.minutes());
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);

    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    live::tick().await?;
    assert!(fund().await?.units > 0);
    exchange.fault(Fault::None);
    app.travel(5.minutes());
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell", "sell"]);
    assert_eq!(fund().await?.units, 0);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn refused_buys_are_shown_and_tried_at_most_three_times_a_day(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::Refused);
    assert!(live::tick().await.is_err());
    assert!(fund().await?.problem.unwrap().contains("Insufficient funds"));
    for _ in 0..5 {
        app.travel(5.minutes());
        let _ = live::tick().await;
    }
    assert_eq!(exchange.asked(), 3);
    assert_eq!(fund().await?.cash, 200 * SCALE);
    Ok(())
}

#[laravel::test]
async fn sells_everything_at_the_floor_and_stays_out(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    // About £50 is in Bitcoin, so the floor needs the starting point moved closer to test it.
    let mut fund = fund().await?;
    laravel::model::update!(fund {
        floor_from: 240 * SCALE
    })
    .await?;
    exchange.market.price(29_000);
    app.travel(5.minutes());
    live::tick().await?;
    let fund = self::fund().await?;
    assert_eq!((fund.units, fund.stopped, fund.buying), (0, true, false));
    assert_eq!(
        asked_for().await?,
        [false, false],
        "nobody asked for the sale at the floor"
    );
    app.travel(1.day());
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);

    // Starting again by hand counts the floor from today's value.
    live::start().await?;
    live::tick().await?;
    let fund = self::fund().await?;
    assert_eq!((fund.stopped, exchange.asked()), (false, 3));
    Ok(())
}

#[laravel::test]
async fn pausing_stops_buying_but_never_selling(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    app.command("live:pause").await.assert_successful();
    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    live::tick().await?;
    exchange.market.closes(ending(50_001));
    app.travel(1.day());
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    Ok(())
}

#[laravel::test]
async fn stops_when_kraken_holds_less_bitcoin_than_the_fund(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(|kraken| kraken.bitcoin = 1_000);
    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    live::tick().await?;
    assert!(fund().await?.halted.unwrap().contains("less Bitcoin"));
    assert_eq!(exchange.asked(), 1);
    Ok(())
}

/// The fund must be able to get out during a crash, when Kraken is most likely to fail.
#[laravel::test]
async fn a_sale_that_never_arrived_is_tried_again_without_anyone_stepping_in(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.fault(Fault::NeverArrives);
    live::stop().await?;
    live::tick().await?;
    assert_eq!(exchange.asked(), 2, "too soon to be sure it never arrived");
    exchange.fault(Fault::MarketMode);
    app.travel(5.minutes());
    assert!(live::tick().await.is_err());
    exchange.fault(Fault::None);
    app.travel(5.minutes());
    live::tick().await?;
    let fund = fund().await?;
    assert_eq!((fund.units, fund.halted.is_none()), (0, true));
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_missing_sale_is_not_repeated_if_bitcoin_has_left_the_account(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.fault(Fault::NeverArrives);
    live::stop().await?;
    exchange.fault(Fault::None);
    exchange.with(|kraken| kraken.bitcoin -= 50_000);
    for _ in 0..3 {
        app.travel(5.minutes());
        live::tick().await?;
    }
    assert_eq!(exchange.asked(), 2);
    assert!(fund().await?.halted.is_some());
    Ok(())
}

#[laravel::test]
async fn a_sale_made_by_hand_can_be_recorded_so_the_owners_bitcoin_is_safe(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let before = fund().await?;
    app.command("live:record-sale 49.25")
        .expects_confirmation(
            "Did you sell all of the fund's Bitcoin yourself for £49.25 after fees?",
            true,
        )
        .await
        .assert_successful();
    let fund = fund().await?;
    assert_eq!((fund.units, fund.buying), (0, false));
    assert_eq!(fund.cash, before.cash + 4_925 * SCALE / 100);
    live::stop().await?;
    assert_eq!(exchange.asked(), 1);
    assert!(
        live::record_sale(SCALE).await.is_err(),
        "there is nothing left to record"
    );
    Ok(())
}

#[laravel::test]
async fn coming_back_from_an_outage_never_sells_the_owners_bitcoin(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let units = fund().await?.units;
    app.travel(5.minutes());
    live::tick().await?;
    // The server goes down, the owner sells the fund's coins, and the rule now says sell.
    exchange.with(|kraken| kraken.bitcoin -= units);
    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    live::tick().await?;
    assert_eq!(exchange.asked(), 1);
    assert!(fund().await?.halted.unwrap().contains("record-sale"));
    live::record_sale(49 * SCALE).await?;
    live::clear().await?;
    live::tick().await?;
    assert_eq!((exchange.asked(), fund().await?.halted), (1, None));
    Ok(())
}

#[laravel::test]
async fn an_ordinary_outage_does_not_get_in_the_way_of_a_sale(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.market.closes(ending(49_999));
    app.travel(1.day());
    // The answer to this sale is lost, and then the server is down for hours.
    exchange.fault(Fault::LostReply);
    live::tick().await?;
    exchange.fault(Fault::None);
    app.travel(6.hours());
    live::tick().await?;
    assert_eq!((fund().await?.units, fund().await?.halted), (0, None));
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn an_outage_after_a_part_finished_sale_does_not_look_like_a_sale_by_hand(
    app: Application,
) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.fault(Fault::Partial(40));
    live::stop().await?;
    assert!(fund().await?.units > 0);
    exchange.fault(Fault::None);
    app.travel(6.hours());
    live::tick().await?;
    assert_eq!((fund().await?.units, fund().await?.halted), (0, None));
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn an_order_still_open_cannot_be_cleared_away(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::StillOpen);
    live::tick().await?;
    app.travel(15.minutes());
    live::tick().await?;
    assert!(fund().await?.halted.is_some());
    assert!(live::clear().await.unwrap_err().to_string().contains("still open"));
    exchange.fault(Fault::None);
    live::clear().await?;
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn starting_never_cancels_a_stop_pressed_at_the_same_moment(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.fault(Fault::Refused);
    live::pause().await?;
    let (start, stop) = tokio::join!(live::start(), live::stop());
    stop?;
    let fund = fund().await?;
    assert!(fund.stopped && !fund.buying, "start gave {start:?}");
    Ok(())
}

#[laravel::test]
async fn two_checks_at_once_send_one_order_and_count_it_once(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    exchange.market.closes(ending(50_001));
    exchange.fault(Fault::LostReply);
    let (first, second) = tokio::join!(live::tick(), live::tick());
    first.and(second)?;
    assert_eq!(exchange.asked(), 1);

    // Leave an order unanswered, then have two checks find the answer together.
    let mut order = Order::query().first_or_fail().await?;
    let mut fund = fund().await?;
    laravel::model::update!(order { state: "sent" }).await?;
    laravel::model::update!(fund {
        cash: 200 * SCALE,
        units: 0,
        fees: 0
    })
    .await?;
    let (first, second) = tokio::join!(live::tick(), live::tick());
    first.and(second)?;
    assert_eq!(exchange.asked(), 1);
    assert_books_match(&exchange).await
}

fn lower_limit() -> Application {
    app::testing::configure().with_env("LIVE_MAX_GBP", "40").create()
}

#[laravel::test(app = lower_limit)]
async fn lowering_the_limit_shrinks_the_next_buy(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    // As if the fund was opened when the limit was £200.
    let mut fund = fund().await?;
    laravel::model::update!(fund {
        cash: 200 * SCALE,
        capital: 200 * SCALE,
        floor_from: 200 * SCALE
    })
    .await?;
    exchange.market.closes(ending(50_001));
    live::tick().await?;
    let spent = 200 * SCALE - self::fund().await?.cash;
    assert!(spent <= 10 * SCALE && spent > 9 * SCALE, "{spent}");
    Ok(())
}

#[laravel::test]
async fn an_order_over_the_limit_never_leaves_the_server(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let mut ticket = Ticket {
        client_id: "over".into(),
        pair: "XBTGBP".into(),
        side: "buy".into(),
        volume: SCALE / 200,
        limit_price: 40_000 * SCALE,
        rate: SCALE,
        at_work: 0,
        sent_at: laravel::now().timestamp().as_second(),
    };
    // £200 of Bitcoin is over the limit once the fee is added.
    assert!(matches!(
        broker::place(Instruction::Now(&ticket)).await?,
        Placed::Refused(_)
    ));
    assert!(broker::rehearse(&ticket).await.is_err());
    assert_eq!(exchange.asked(), 0);
    ticket.limit_price = 40_100 * SCALE;
    ticket.volume = SCALE / 1_000;
    // What is already in open trades counts too, and so does the exchange rate.
    ticket.at_work = 160 * SCALE;
    assert!(matches!(
        broker::place(Instruction::Now(&ticket)).await?,
        Placed::Refused(_)
    ));
    ticket.at_work = 0;
    ticket.rate = 5 * SCALE;
    assert!(matches!(
        broker::place(Instruction::Now(&ticket)).await?,
        Placed::Refused(_)
    ));
    assert_eq!(exchange.asked(), 0);
    ticket.rate = SCALE;
    assert_eq!(broker::place(Instruction::Now(&ticket)).await?, Placed::Sent);
    Ok(())
}

fn no_limit() -> Application {
    app::testing::configure().with_env("LIVE_MAX_GBP", "").create()
}

#[laravel::test(app = no_limit)]
async fn without_a_limit_it_can_sell_but_never_buy(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    assert!(live::start().await.is_err());
    // As if the limit was removed from Coolify after a buy.
    create!(Fund {
        id: 1,
        buying: true,
        stopped: false,
        asked_to_stop: false,
        halted: None::<String>,
        problem: None::<String>,
        capital: 200 * SCALE,
        floor_from: 200 * SCALE,
        cash: 160 * SCALE,
        units: SCALE / 1_000,
        fees: 0,
        value: 200 * SCALE,
        held: 0,
        started_at: 0,
        marked_at: 0,
    })
    .await?;
    live::tick().await?;
    assert_eq!(exchange.sides(), ["sell"]);
    exchange.market.closes(ending(50_001));
    app.travel(1.day());
    assert!(live::tick().await.is_err());
    assert_eq!(exchange.sides(), ["sell"]);
    Ok(())
}

#[laravel::test]
async fn refuses_a_key_that_could_do_more_than_trade(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    for extra in ["withdraw-funds", "add-withdraw-address", "earn-funds"] {
        exchange.with(|kraken| kraken.permissions.push(extra));
        let problem = live::start().await.unwrap_err().to_string();
        assert!(problem.contains(extra), "{problem}");
        exchange.with(|kraken| kraken.permissions.pop());
    }
    exchange.with(|kraken| kraken.permissions.truncate(2));
    assert!(live::start().await.is_err());
    exchange.with(|kraken| kraken.permissions = PERMISSIONS.to_vec());
    exchange.with(|kraken| kraken.addresses.clear());
    assert!(live::start().await.unwrap_err().to_string().contains("address"));
    exchange.with(|kraken| kraken.addresses.push("203.0.113.7"));
    exchange.with(|kraken| kraken.expires = "1800000000");
    assert!(live::start().await.unwrap_err().to_string().contains("expire"));
    exchange.with(|kraken| kraken.expires = "0");
    exchange.fault(Fault::NeverArrives);
    assert!(live::start().await.is_err(), "no answer is not a yes");
    exchange.fault(Fault::None);
    exchange.with(|kraken| kraken.pounds = 199 * SCALE);
    assert!(live::start().await.unwrap_err().to_string().contains("£200"));
    assert_eq!(Fund::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn the_website_can_stop_real_trading_but_not_start_it(app: Application) -> laravel::Result<()> {
    let person = |email: &'static str, read_only| async move {
        create!(User {
            name: "Wayne",
            email,
            password: "correct horse battery",
            read_only
        })
        .await
    };
    let owner = person("owner@example.com", false).await?;
    let viewer = person("viewer@example.com", true).await?;
    app.post("/live/stop").acting_as(&owner).await.assert_not_found();

    let exchange = holding(&app).await?;
    app.post("/live/stop").acting_as(&viewer).await.assert_forbidden();
    app.put("/buying").form([("on", "0")]).acting_as(&owner).await;
    assert!(fund().await?.buying, "the practice switch must not touch real money");

    app.get("/")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Home")
        .equals("live.start", 200.0)
        .equals("live.floor", 156.0)
        .equals("live.buying", true)
        .equals("live.problem", serde_json::Value::Null)
        .equals("rules.averageDays", 50)
        .equals("rules.checkMinutes", 5)
        .equals("rules.maxLoss", 22)
        .equals("rules.feePercent", 0.8)
        .equals("rules.practiceSlipPercent", 0.05)
        .equals("rules.real.size", 25)
        .equals("rules.real.limit", 200.0)
        .equals("rules.real.buySlipPercent", 0.5)
        .equals("rules.real.sellSlipPercent", 2.0)
        .equals("rules.real.buysPerDay", 3);

    app.post("/live/stop").acting_as(&owner).await.assert_redirect_to("/");
    let fund = fund().await?;
    assert_eq!((fund.units, fund.stopped), (0, true));
    assert_eq!(
        fund.value, fund.cash,
        "the page must not show Bitcoin that was just sold"
    );
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(asked_for().await?, [false, true], "a person pressed stop");
    app.put("/buying").form([("on", "1")]).acting_as(&owner).await;
    app.travel(1.day());
    live::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    Ok(())
}

/// The chat may sell the fund and stop it, after Yes. It has no way to buy or start.
#[laravel::test]
async fn the_chat_can_sell_real_bitcoin_only_after_yes(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let mut owner = User::factory().create().await?;
    update!(owner { read_only: false }).await?;
    let _claude = Assistant::fake()
        .script([Reply::call("sell_real_bitcoin_and_stop", json!({}))])
        .script([Reply::text("Sold, and stopped.")])
        .prevent_stray_prompts();
    let chat = app
        .post("/questions")
        .acting_as(&owner)
        .json(json!({ "question": "Sell my real Bitcoin" }))
        .await
        .assert_ok()
        .json();
    assert_eq!(chat["waiting"][0]["real"], true);
    let card = chat["waiting"][0]["text"].as_str().unwrap();
    assert!(
        card.contains("worth about £") && card.contains("Nothing else in your Kraken account is sold"),
        "{card}"
    );
    assert_eq!(exchange.sides(), ["buy"]);
    assert!(!chat.to_string().contains("CHECK THIS YOURSELF"));

    // While it is halted nothing can sell, and the card must not suggest otherwise.
    let card = async || {
        describe("sell_real_bitcoin_and_stop", &json!({}))
            .await
            .map(Option::unwrap)
    };
    let mut halted = fund().await?;
    update!(halted {
        halted: Some("Kraken shows less Bitcoin".to_owned())
    })
    .await?;
    assert!(card().await?.contains("will NOT sell"));
    update!(halted { halted: None::<String> }).await?;

    let trade = chat["waiting"][0]["id"].as_str().unwrap();
    let chat = app
        .post(format!(
            "/questions/{}/approvals",
            chat["conversation"].as_str().unwrap()
        ))
        .acting_as(&owner)
        .json(json!({ "answers": { trade: true } }))
        .await
        .assert_ok()
        .json();
    // The last thing they read is the server telling them to check it themselves.
    let last = chat["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["warning"], true);
    assert!(
        last["text"]
            .as_str()
            .unwrap()
            .contains("CHECK THIS YOURSELF ON KRAKEN NOW")
    );
    let fund = fund().await?;
    assert_eq!((fund.units, fund.stopped, fund.buying), (0, true, false));
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn stays_correct_through_random_failures(app: Application) -> laravel::Result<()> {
    let exchange = started(&app).await?;
    let mut seed: u64 = 20_261_223;
    let mut random = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let mut price = 40_000;
    for step in 0..600 {
        price = (price + random(1_601) as i64 - 800).clamp(20_000, 80_000);
        exchange.market.price(price);
        if random(3) == 0 {
            exchange.market.closes(ending(49_999 + 2 * random(2) as i64));
            app.travel(1.day());
        }
        exchange.fault(match random(8) {
            0 => Fault::LostReply,
            1 => Fault::NeverArrives,
            2 => Fault::Partial(random(100) as i64),
            3 => Fault::Refused,
            _ => Fault::None,
        });
        app.travel(5.minutes());
        let _ = live::tick().await;

        let waiting = Order::query().filter(Order::state.eq("sent")).count().await?;
        assert!(waiting <= 1, "step {step}");
        if waiting == 0 {
            assert_books_match(&exchange).await?;
        }
        let fund = fund().await?;
        if fund.halted.is_some() {
            live::clear().await?;
        }
        if fund.halted.is_some() || fund.stopped {
            exchange.fault(Fault::None);
            let _ = live::tick().await;
            live::start().await?;
        }
        exchange.with(|kraken| {
            assert!(kraken.bitcoin >= OWN_BITCOIN, "step {step} sold the owner's Bitcoin");
            for (_, side, limit, volume, ..) in &kraken.orders {
                assert!(side == "sell" || times(*volume, *limit) * 1_008 / 1_000 <= 200 * SCALE);
            }
        });
    }
    let sides = exchange.sides();
    assert!(sides.iter().filter(|side| *side == "buy").count() > 20);
    assert!(sides.iter().filter(|side| *side == "sell").count() > 20);
    Ok(())
}
