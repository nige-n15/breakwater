//! Automatic trading with real money: its settings, its decisions and its orders, against a pretend Kraken.

mod support;

use std::sync::{Arc, Mutex};

use app::ai::advice::{NewValue, SETTINGS, look_at_trading_settings, try_trading_settings};
use app::ai::protection::{self, Look, Setting};
use app::ai::second_look::Opinion;
use app::ai::{Assistant, Protection, SecondLook};
use app::models::{
    Bot, BotPosition, BotTrade, Exit, Fund, LiveLimit, Position, Rules, Signals, Strategy, Suggestion, Trader,
    TraderOrder, User,
};
use app::trading::past::{self, Market, Past};
use app::trading::plan::{self, Action, Coin, Decision, Held, Money};
use app::trading::sense::{self, Level};
use app::trading::verdict::Answer;
use app::trading::{DAY, SCALE, bots, live, protect, trader};
use app::two_factor;
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Validate;
use serde_json::Value;
use support::phone;

const POUNDS: i64 = 300 * SCALE;
/// Bitcoin the owner already had. Automatic trading must never touch it.
const OWN: i64 = SCALE / 500;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    /// The order trades, but the answer never comes back.
    LostReply,
    /// The order never reaches Kraken.
    NeverArrives,
    /// Only an order to trade at once goes missing. Everything else works.
    TradeNeverArrives,
    /// Only this percent trades.
    Partial(i64),
    Refused,
}

#[derive(Clone, Debug)]
struct Sent {
    id: String,
    pair: String,
    side: String,
    volume: i64,
    filled: i64,
    cost: i64,
    fee: i64,
}

/// One half of what automatic trading has waiting on Kraken.
#[derive(Clone, Debug)]
struct Rest {
    id: String,
    pair: String,
    stop: bool,
    price: i64,
    volume: i64,
    open: bool,
    /// The other half of a pair. Only one of them can sell.
    twin: Option<String>,
}

/// What goes wrong when it is asked to cancel something.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cancel {
    Works,
    NeverArrives,
    /// The price sets it off just before the request arrives.
    TooLate,
}

struct Kraken {
    pounds: i64,
    dollars: i64,
    bitcoin: i64,
    ether: i64,
    /// Coins tied up in the owner's own order.
    tied: i64,
    /// Whole pounds for a Bitcoin and an Ether.
    price: i64,
    ether_price: i64,
    greed: i64,
    fault: Fault,
    orders: Vec<Sent>,
    /// The owner's own stop-losses on Bitcoin, placed from the chat: the ID, the amount and how much has sold.
    exits: Vec<(String, i64, i64)>,
    /// All of them sell the moment Kraken is asked for its open orders this many times.
    sell_exits_at: usize,
    exits_due: bool,
    rests: Vec<Rest>,
    cancel: Cancel,
    rehearsed: usize,
    nonce: u64,
}

impl Kraken {
    /// Bitcoin tied up in the owner's stop-losses.
    fn waiting(&self) -> i64 {
        self.exits.iter().map(|(_, amount, sold)| amount - sold).sum()
    }

    fn price_of(&self, pair: &str) -> i64 {
        match pair {
            "XXBTZGBP" => self.price * SCALE,
            "XETHZGBP" => self.ether_price * SCALE,
            "XXBTZUSD" => (self.price as f64 * DOLLARS) as i64 * SCALE,
            other => panic!("no such market: {other}"),
        }
    }

    /// How much of a coin is held for what automatic trading has waiting. A pair holds its coins once.
    fn guarded(&self, ether: bool) -> i64 {
        self.rests
            .iter()
            .filter(|one| one.open && one.stop && (one.pair == "XETHZGBP") == ether)
            .map(|one| one.volume)
            .sum()
    }

    /// What can be sold without taking coins held for something else.
    fn sellable(&self, ether: bool) -> i64 {
        if ether {
            self.ether - self.guarded(true)
        } else {
            self.bitcoin - self.tied - self.waiting() - self.guarded(false)
        }
    }

    /// A person cancels what is waiting, on Kraken itself. Until then its coins can't be sold or moved.
    fn cancel_by_hand(&mut self) {
        for one in &mut self.rests {
            one.open = false;
        }
    }

    fn open_rests(&self) -> Vec<&Rest> {
        self.rests.iter().filter(|one| one.open).collect()
    }

    fn close_rest(&mut self, id: &str) {
        for one in &mut self.rests {
            if one.id == id || one.twin.as_deref() == Some(id) {
                one.open = false;
            }
        }
    }

    /// Sells whatever the price has reached, as Kraken does without being asked.
    fn trigger(&mut self) {
        while let Some(one) = self.rests.iter().find(|one| {
            let now = self.price_of(&one.pair);
            one.open && if one.stop { now <= one.price } else { now >= one.price }
        }) {
            let one = one.clone();
            self.fire(&one);
        }
    }

    fn fire(&mut self, one: &Rest) {
        self.close_rest(&one.id);
        self.trade(&one.id, &one.pair, "sell", one.volume, one.volume);
    }

    fn trade(&mut self, id: &str, pair: &str, side: &str, volume: i64, filled: i64) {
        let cost = times(filled, self.price_of(pair));
        let fee = cost / 125;
        let (moved, paid) = if side == "buy" {
            (filled, -cost - fee)
        } else {
            (-filled, cost - fee)
        };
        if pair == "XETHZGBP" {
            self.ether += moved;
        } else {
            self.bitcoin += moved;
        }
        if pair.ends_with("ZUSD") {
            self.dollars += paid;
        } else {
            self.pounds += paid;
        }
        assert!(self.pounds >= 0 && self.dollars >= 0 && self.bitcoin >= 0 && self.ether >= 0);
        assert!(
            self.orders.iter().all(|order| order.id != id),
            "the same order was sent twice"
        );
        self.orders.push(Sent {
            id: id.into(),
            pair: pair.into(),
            side: side.into(),
            volume,
            filled,
            cost,
            fee,
        });
    }

    fn sell_exits(&mut self) {
        self.exits_due = false;
        self.bitcoin -= self.waiting();
        for (_, amount, sold) in &mut self.exits {
            *sold = *amount;
        }
    }

    fn listed(&self, id: &str, open: bool) -> serde_json::Map<String, Value> {
        self.exits
            .iter()
            .filter(|one| (id.is_empty() || one.0 == id) && (one.1 > one.2) == open)
            .map(|(id, amount, sold)| {
                let order = json!({
                    "cl_ord_id": id, "status": if open { "open" } else { "closed" }, "vol": decimal(*amount),
                    "vol_exec": decimal(*sold), "cost": "0", "fee": "0",
                    "descr": { "pair": "XBTGBP", "type": "sell", "ordertype": "stop-loss", "price": "35000" },
                });
                (format!("TX-{id}"), order)
            })
            .chain(
                self.rests
                    .iter()
                    // One that sold is listed with the other trades.
                    .filter(|one| (id.is_empty() || one.id == id) && one.open == open)
                    .filter(|one| self.orders.iter().all(|order| order.id != one.id))
                    .map(|one| {
                        let pair = one.pair.replace("XXBTZ", "XBT").replace("XETHZ", "ETH");
                        let kind = if one.stop { "stop-loss" } else { "take-profit" };
                        let order = json!({
                            "cl_ord_id": one.id, "status": if open { "open" } else { "canceled" },
                            "vol": decimal(one.volume), "vol_exec": "0", "cost": "0", "fee": "0",
                            "descr": { "pair": pair, "type": "sell", "ordertype": kind, "price": decimal(one.price) },
                        });
                        (format!("TX-{}", one.id), order)
                    }),
            )
            .collect()
    }
}

#[derive(Clone)]
struct Exchange(Arc<Mutex<Kraken>>, Option<Arc<HttpFake>>);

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

/// Dollars to the pound.
const DOLLARS: f64 = 1.25;

impl Exchange {
    fn with<T>(&self, change: impl FnOnce(&mut Kraken) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }

    fn price(&self, pounds: i64) {
        self.with(|kraken| kraken.price = pounds);
    }

    fn fault(&self, fault: Fault) {
        self.with(|kraken| kraken.fault = fault);
    }

    fn sides(&self) -> Vec<String> {
        self.with(|kraken| kraken.orders.iter().map(|order| order.side.clone()).collect())
    }

    fn reply(&self, request: &Request) -> FakeResponse {
        let url = request.url().replace("%2C", ",");
        let endpoint = url.rsplit('/').next().unwrap().split('?').next().unwrap().to_owned();
        let mut kraken = self.0.lock().unwrap();
        let now = laravel::now().timestamp();
        let data = request.data();
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
        if url.contains("/private/") {
            // A number in JSON, and text in a form.
            let nonce = data["nonce"].as_u64().unwrap_or_else(|| text("nonce").parse().unwrap());
            assert!(nonce > kraken.nonce, "nonces must arrive in order");
            kraken.nonce = nonce;
        }
        kraken.trigger();
        let asked = url.split("pair=").nth(1).unwrap_or("").split('&').next().unwrap();
        let result = match endpoint.as_str() {
            "Assets" => json!({
                "XXBT": { "altname": "XBT" }, "XETH": { "altname": "ETH" }, "ZGBP": { "altname": "GBP" },
                "ZUSD": { "altname": "USD" },
            }),
            "AssetPairs" => {
                let pair = |alt: &str, base: &str, quote: &str| {
                    json!({ "altname": alt, "base": base, "quote": quote, "pair_decimals": 1, "lot_decimals": 8,
                        "status": "online", "ordermin": "0.00005", "costmin": "0.5" })
                };
                json!({
                    "XXBTZGBP": pair("XBTGBP", "XXBT", "ZGBP"), "XETHZGBP": pair("ETHGBP", "XETH", "ZGBP"),
                    "XXBTZUSD": pair("XBTUSD", "XXBT", "ZUSD"), "ZGBPZUSD": pair("GBPUSD", "ZGBP", "ZUSD"),
                })
            }
            "Ticker" => asked
                .split(',')
                .map(|pair| {
                    let bid = match pair {
                        "XXBTZGBP" => kraken.price as f64,
                        "XXBTZUSD" => kraken.price as f64 * DOLLARS,
                        "XETHZGBP" => kraken.ether_price as f64,
                        "ZGBPZUSD" => DOLLARS,
                        other => panic!("no such market: {other}"),
                    };
                    let price = format!("{bid:.2}");
                    let ticker = json!({ "a": [price], "b": [price], "c": [price, "1"], "o": price,
                        "h": [price, price], "l": [price, price], "v": ["1", "1"], "p": [price, price] });
                    (pair.to_owned(), ticker)
                })
                .collect::<serde_json::Map<_, _>>()
                .into(),
            "OHLC" => {
                let step = if url.contains("interval=60") { 3_600 } else { DAY };
                let first = now.as_second().div_euclid(step) * step - 500 * step;
                let base = match asked {
                    "XETHZGBP" => 2_000.0,
                    "XXBTZUSD" => 40_000.0 * DOLLARS,
                    _ => 40_000.0,
                };
                // It moves 1% on an ordinary day, and last finished at its high.
                let rows: Vec<_> = (0..=500)
                    .map(|i| {
                        let close = if i % 2 == 0 { base * 0.99 } else { base };
                        let close = format!("{close:.1}");
                        json!([first + i * step, close, close, close, close, close, "1", 5])
                    })
                    .collect();
                json!({ asked: rows, "last": 1 })
            }
            "GetApiKeyInfo" => json!({
                "permissions": ["query-funds", "query-open-trades", "query-closed-trades", "modify-trades"],
                "ip_allowlist": ["203.0.113.7"], "valid_until": "0", "query_to": "0",
            }),
            "BalanceEx" => json!({
                "ZGBP": { "balance": decimal(kraken.pounds), "hold_trade": "0.0000" },
                "ZUSD": { "balance": decimal(kraken.dollars), "hold_trade": "0.0000" },
                "XXBT": { "balance": decimal(kraken.bitcoin), "hold_trade": decimal(kraken.bitcoin - kraken.sellable(false)) },
                "XETH": { "balance": decimal(kraken.ether), "hold_trade": decimal(kraken.guarded(true)) },
            }),
            "OpenOrders" => {
                kraken.sell_exits_at = kraken.sell_exits_at.saturating_sub(1);
                if kraken.sell_exits_at == 0 && kraken.exits_due {
                    kraken.sell_exits();
                }
                json!({ "open": kraken.listed(&text("cl_ord_id"), true) })
            }
            "TradesHistory" => json!({ "trades": {}, "count": 0 }),
            "ClosedOrders" => {
                let mut found: serde_json::Map<_, _> = kraken
                    .orders
                    .iter()
                    .filter(|order| order.id == text("cl_ord_id"))
                    .map(|order| {
                        let status = if order.filled == order.volume {
                            "closed"
                        } else {
                            "canceled"
                        };
                        let detail = json!({
                            "cl_ord_id": order.id, "status": status, "vol": decimal(order.volume),
                            "vol_exec": decimal(order.filled), "cost": decimal(order.cost), "fee": decimal(order.fee),
                        });
                        (format!("TX-{}", order.id), detail)
                    })
                    .collect();
                found.extend(kraken.listed(&text("cl_ord_id"), false));
                json!({ "closed": found, "count": 0 })
            }
            "AddOrder" if data["ordertype"] != "limit" => return rest(&mut kraken, &[&data]),
            "AddOrder" => return add(&mut kraken, &data),
            "AddGroup" => {
                assert_eq!(data["group_type"], "oco");
                let orders: Vec<&Value> = data["orders"].as_array().unwrap().iter().collect();
                assert_eq!(orders.len(), 2);
                return rest(&mut kraken, &orders);
            }
            "CancelOrder" => return cancel(&mut kraken, &text("cl_ord_id")),
            "AmendOrder" => {
                let (id, price) = (text("cl_ord_id"), scaled(&text("trigger_price")));
                if [Fault::NeverArrives, Fault::Refused].contains(&kraken.fault) {
                    return client::response().status(502).body("Bad gateway");
                }
                let Some(one) = kraken.rests.iter_mut().find(|one| one.id == id && one.open) else {
                    return client::response().json(json!({ "error": ["EOrder:Unknown order"] }));
                };
                one.price = price;
                json!({ "amend_id": "AM" })
            }
            other => panic!("unexpected call to {other}"),
        };

        client::response()
            .header("date", &now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
            .json(json!({ "error": [], "result": result }))
    }
}

/// Takes a stop-loss, or a stop-loss and take-profit as a pair. Always a sale of coins nothing else is using.
fn rest(kraken: &mut Kraken, orders: &[&Value]) -> FakeResponse {
    match kraken.fault {
        Fault::Refused => return client::response().json(json!({ "error": ["EOrder:Insufficient funds"] })),
        Fault::NeverArrives => return client::response().status(502).body("Bad gateway"),
        _ => {}
    }
    let text = |order: &Value, key: &str| order[key].as_str().unwrap_or_default().to_owned();
    let ids: Vec<String> = orders.iter().map(|order| text(order, "cl_ord_id")).collect();
    let ether = orders[0]["pair"] == "XETHZGBP";
    if scaled(&text(orders[0], "volume")) > kraken.sellable(ether) {
        return client::response().json(json!({ "error": ["EOrder:Insufficient funds"] }));
    }
    for (at, order) in orders.iter().enumerate() {
        assert_eq!(
            (&order["type"], &order["volume"]),
            (&json!("sell"), &orders[0]["volume"])
        );
        assert!(
            kraken.rests.iter().all(|one| one.id != ids[at]),
            "the same one was sent twice"
        );
        let stop = order["ordertype"] == "stop-loss";
        assert!(stop || order["ordertype"] == "take-profit");
        kraken.rests.push(Rest {
            id: ids[at].clone(),
            pair: text(order, "pair"),
            stop,
            price: scaled(&text(order, "price")),
            volume: scaled(&text(order, "volume")),
            open: true,
            twin: ids.get(1 - at.min(1)).filter(|_| orders.len() == 2).cloned(),
        });
    }
    if kraken.fault == Fault::LostReply {
        return client::response().status(504).body("Gateway timeout");
    }

    client::response().json(json!({ "error": [], "result": { "txid": ["TX"] } }))
}

fn cancel(kraken: &mut Kraken, id: &str) -> FakeResponse {
    if kraken.cancel == Cancel::NeverArrives || kraken.fault == Fault::NeverArrives {
        return client::response().status(502).body("Bad gateway");
    }
    if kraken.cancel == Cancel::TooLate
        && let Some(one) = kraken.rests.iter().find(|one| one.id == id && one.open).cloned()
    {
        kraken.fire(&one);
    }
    if !kraken.rests.iter().any(|one| one.id == id && one.open) {
        return client::response().json(json!({ "error": ["EOrder:Unknown order"] }));
    }
    kraken.close_rest(id);
    if kraken.fault == Fault::LostReply {
        return client::response().status(504).body("Gateway timeout");
    }

    client::response().json(json!({ "error": [], "result": { "count": 1 } }))
}

fn add(kraken: &mut Kraken, data: &Value) -> FakeResponse {
    let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
    assert_eq!((&*text("ordertype"), &*text("timeinforce")), ("limit", "IOC"));
    let (whole, fraction) = text("price")
        .split_once('.')
        .map_or((text("price"), String::new()), |(a, b)| (a.into(), b.into()));
    assert!(
        !whole.is_empty() && fraction.len() <= 1,
        "too many decimals: {whole}.{fraction}"
    );
    let accepted = client::response().json(json!({ "error": [], "result": { "txid": ["TX"] } }));
    if data["validate"] == "true" {
        kraken.rehearsed += 1;
        return accepted;
    }

    let percent = match kraken.fault {
        Fault::Refused => return client::response().json(json!({ "error": ["EOrder:Insufficient funds"] })),
        Fault::NeverArrives | Fault::TradeNeverArrives => return client::response().status(502).body("Bad gateway"),
        Fault::Partial(percent) => percent,
        _ => 100,
    };
    let (volume, limit, pair) = (scaled(&text("volume")), scaled(&text("price")), text("pair"));
    let buying = text("type") == "buy";
    let price = kraken.price_of(&pair);
    assert!(if buying { price <= limit } else { price >= limit });
    if !buying && volume > kraken.sellable(pair == "XETHZGBP") {
        return client::response().json(json!({ "error": ["EOrder:Insufficient funds"] }));
    }
    kraken.trade(&text("cl_ord_id"), &pair, &text("type"), volume, volume * percent / 100);
    if kraken.fault == Fault::LostReply {
        return client::response().status(504).body("Gateway timeout");
    }
    accepted
}

/// Midday on 10 June 2026. Bitcoin is 1.5% above its average after rising 1% today, so the settings say buy.
fn exchange(app: &Application) -> Exchange {
    app.travel_to("2026-06-10T12:00:00Z".parse::<Timestamp>().unwrap());
    let mut exchange = Exchange(
        Arc::new(Mutex::new(Kraken {
            pounds: POUNDS,
            dollars: 0,
            bitcoin: OWN,
            ether: 0,
            tied: 0,
            price: 40_400,
            ether_price: 2_020,
            greed: 40,
            fault: Fault::None,
            orders: vec![],
            exits: vec![],
            sell_exits_at: 0,
            exits_due: false,
            rests: vec![],
            cancel: Cancel::Works,
            rehearsed: 0,
            nonce: 0,
        })),
        None,
    );
    let (kraken, index) = (exchange.clone(), exchange.clone());
    let http = client::fake()
        .with("api.kraken.com/*", move |request: &Request| kraken.reply(request))
        .with("api.alternative.me/*", move |request: &Request| {
            let greed = index.with(|kraken| kraken.greed).to_string();
            if request.url().contains("limit=0") {
                let today = laravel::now().timestamp().as_second().div_euclid(DAY);
                let days: Vec<_> = (0..500)
                    .map(|ago| json!({ "value": greed, "timestamp": ((today - ago) * DAY).to_string() }))
                    .collect();
                return client::response().json(json!({ "data": days }));
            }
            client::response().json(json!({ "data": [{ "value": greed, "value_classification": "Mood" }] }))
        })
        .prevent_stray_requests();
    exchange.1 = Some(Arc::new(http));
    exchange
}

/// The settings the page starts with, but without asking Claude, and with a way to take a gain.
fn rules() -> Rules {
    Rules {
        second_look: false,
        trail: Some(15),
        take_profit: None,
        ..Rules::cautious("GBP".into())
    }
}

/// Saves settings directly and switches it on.
async fn started(app: &Application, rules: Rules) -> laravel::Result<Exchange> {
    let exchange = exchange(app);
    let mut trader = Trader::current().await?;
    update!(trader { rules: Some(rules) }).await?;
    trader::check_ready(1).await?;
    trader::start(1).await?;
    Ok(exchange)
}

async fn holding(app: &Application) -> laravel::Result<Exchange> {
    let exchange = started(app, rules()).await?;
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    Ok(exchange)
}

async fn trader_now() -> laravel::Result<Trader> {
    Trader::current().await
}

async fn check_later(app: &Application) -> laravel::Result<()> {
    app.travel(5.minutes());
    trader::tick().await
}

/// What it says it holds must equal what really happened at Kraken.
async fn assert_books_match(exchange: &Exchange) -> laravel::Result<()> {
    let positions = Position::query().get().await?;
    let units = |coin: &str| {
        positions
            .iter()
            .filter(|one| one.coin == coin)
            .map(|one| one.units)
            .sum::<i64>()
    };
    let (bitcoin, ether) = exchange.with(|kraken| (kraken.bitcoin, kraken.ether));
    assert_eq!((units("XBT"), units("ETH")), (bitcoin - OWN, ether));
    Ok(())
}

async fn owner() -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user {
        read_only: false,
        two_factor_key: two_factor::new_key()?,
        two_factor_since: Some(laravel::now().timestamp())
    })
    .await?;
    Ok(user)
}

fn code(user: &User) -> String {
    phone(user.two_factor_key.as_ref().unwrap())
}

// What it decides.

fn money() -> Money {
    Money {
        total: 400 * SCALE,
        in_coins: 80 * SCALE,
        free: 300 * SCALE,
        cap: Some(200 * SCALE),
        greed: Some(40),
        ..Money::default()
    }
}

fn coin() -> Coin {
    Coin {
        code: "XBT".into(),
        name: "Bitcoin".into(),
        currency: "GBP".into(),
        pair: "XXBTZGBP".into(),
        open: true,
        decimals: 1,
        lot_decimals: 8,
        min_units: 5_000,
        min_cost: SCALE / 2,
        bid: 40_400 * SCALE,
        ask: 40_410 * SCALE,
        rate: SCALE,
        closes: (0..200)
            .map(|i| if i % 2 == 0 { 39_600 * SCALE } else { 40_000 * SCALE })
            .collect(),
        worth: 80 * SCALE,
        free: OWN,
        held: None,
        held_back: None,
    }
}

fn decide(rules: &Rules, money: &Money, coin: &Coin) -> Decision {
    let mut decisions = plan::decide(rules, money, std::slice::from_ref(coin)).unwrap();
    decisions.remove(0)
}

#[laravel::test]
async fn buys_only_when_every_signal_and_limit_agrees(_app: Application) -> laravel::Result<()> {
    let yes = decide(&rules(), &money(), &coin());
    assert_eq!((yes.action, yes.spend), (Action::Buy, 10 * SCALE));
    assert_eq!(yes.amount.as_deref(), Some("£10.00"));
    assert_eq!(
        yes.reason,
        "1.5% above its 50-day average. Up 1.0% today, which is normal for it. The Fear & Greed Index is 40. Your \
         limit is 75."
    );
    assert!(yes.checks.iter().all(|check| check.ok));

    let pound = SCALE;
    type Change = fn(&mut Rules, &mut Money, &mut Coin);
    let cases: [(&str, Change); 18] = [
        (
            "1.5% above its 50-day average. You asked for 2% above.",
            |rules, _, _| rules.above_average = Some(2),
        ),
        ("Today's rise is too big: 3.0%, against a usual 1.0%.", |_, _, coin| {
            coin.bid = 41_200 * SCALE;
            coin.ask = coin.bid;
        }),
        (
            "Today's fall is too big: 3.0%, against a usual 1.0%.",
            |rules, _, coin| {
                rules.above_average = None;
                coin.bid = 38_800 * SCALE;
                coin.ask = coin.bid;
            },
        ),
        ("0.0% below its 30-day high. You asked for 5%.", |rules, _, _| {
            rules.dip = Some(5)
        }),
        ("The Fear & Greed Index is 80. Your limit is 75.", |_, money, _| {
            money.greed = Some(80)
        }),
        ("The Fear & Greed Index can't be read.", |_, money, _| {
            money.greed = None
        }),
        ("There isn't enough history for its 50-day average.", |_, _, coin| {
            coin.closes.truncate(49)
        }),
        (
            "Its last trade was 23 hours ago. Your wait is 24 hours.",
            |_, money, _| money.last_trade = Some(24 * 3_600 - 1),
        ),
        ("Kraken didn't fill the last try. It waits an hour.", |_, money, _| {
            money.last_miss = Some(3_599)
        }),
        ("Lost £20.00 so far. Your limit is £20.", |_, money, _| {
            money.lost = 20 * SCALE
        }),
        (
            "It bought £20.00 in the last 24 hours. Your limit is £20.",
            |_, money, _| money.bought_today = 20 * SCALE,
        ),
        ("65% of your account is in coins. Your limit is 60%.", |_, money, _| {
            money.in_coins = 260 * SCALE
        }),
        ("31% of your account is in Bitcoin. Your limit is 30%.", |_, _, coin| {
            coin.worth = 124 * SCALE
        }),
        ("Only £1.00 of your cash in pounds is free to spend.", |_, money, _| {
            money.free = SCALE
        }),
        ("The server's limit of £200 is in use.", |_, money, _| {
            money.at_work = 200 * SCALE
        }),
        (
            "LIVE_MAX_GBP isn't set on the server, so it can't buy.",
            |_, money, _| money.cap = None,
        ),
        ("Kraken isn't taking new orders for it.", |_, _, coin| {
            coin.open = false;
            coin.bid = 0;
            coin.closes.clear();
        }),
        (
            "Buying costs 1.5% more than selling, which is too much.",
            |_, _, coin| coin.ask = 41_006 * SCALE,
        ),
    ];
    for (reason, change) in cases {
        let (mut rules, mut money, mut coin) = (rules(), money(), coin());
        change(&mut rules, &mut money, &mut coin);
        let no = decide(&rules, &money, &coin);
        assert_eq!((no.action, no.amount), (Action::Wait, None), "{reason}");
        assert_eq!(no.reason, reason);
    }

    // The same as figures, which must be true however close they are.
    let shown = |change: Change| {
        let (mut rules, mut money, mut coin) = (rules(), money(), coin());
        change(&mut rules, &mut money, &mut coin);
        let decision = decide(&rules, &money, &coin);
        let sums: Vec<String> = decision
            .sums
            .iter()
            .map(|one| format!("{} {} {} {}", one.label, one.now, one.sign, one.limit))
            .collect();
        (decision, sums.join(", "))
    };
    assert_eq!(
        shown(|_, _, _| ()).1,
        "Against 50-day average 1.5% > 1%, Today's move 1.0% < 1.5%, Fear & Greed 40 < 75"
    );
    for (sum, change) in [
        (
            "Below 30-day high 0.0% < 5%",
            (|rules, _, _| rules.dip = Some(5)) as Change,
        ),
        ("Below 30-day high 4.98% < 5.00%", |rules, _, coin| {
            rules.above_average = None;
            rules.calm = None;
            rules.dip = Some(5);
            coin.bid = 38_008 * SCALE;
            coin.ask = coin.bid;
        }),
        ("Against 50-day average −0.5% < 1%", |_, _, coin| {
            coin.bid = 39_601 * SCALE;
            coin.ask = coin.bid;
        }),
        ("Fear & Greed 80 > 75", |_, money, _| money.greed = Some(80)),
        ("Last trade 23 hours < 24 hours", |_, money, _| {
            money.last_trade = Some(24 * 3_600 - 1)
        }),
        ("Lost so far £20.00 = £20", |_, money, _| money.lost = 20 * SCALE),
        ("", |_, money, _| money.greed = None),
        ("", |_, _, coin| coin.open = false),
    ] {
        assert_eq!(shown(change).1, sum);
    }
    let (_, broke) = shown(|_, money, _| money.free = SCALE / 100);
    assert!(broke.starts_with("Free to spend £0.01 < £"), "{broke}");
    // Either side of the least Kraken takes, the sign says the same as the answer.
    let mut answers = Vec::new();
    for free in (0..400).map(|step| step * SCALE / 100 + 7) {
        let money = Money { free, ..money() };
        let decision = decide(&rules(), &money, &coin());
        let room = decision.checks.iter().find(|one| one.name == "Your limits").unwrap();
        assert_eq!(room.ok, room.sum.as_ref().unwrap().sign != "<", "{room:?}");
        answers.push(room.ok);
    }
    assert!(answers.contains(&true) && answers.contains(&false));

    // It spends less when less is allowed.
    for (room, change) in [
        (6, (|_, money, _| money.bought_today = 14 * SCALE) as Change),
        (7, |_, money, _| money.in_coins = 233 * SCALE),
        (8, |_, _, coin| coin.worth = 112 * SCALE),
        (9, |_, money, _| money.free = 9 * SCALE),
        (5, |_, money, _| money.at_work = 195 * SCALE),
    ] {
        let (mut rules, mut money, mut coin) = (rules(), money(), coin());
        change(&mut rules, &mut money, &mut coin);
        assert_eq!(decide(&rules, &money, &coin).spend, room * pound);
    }
    Ok(())
}

#[laravel::test]
async fn sells_for_the_first_reason_that_applies(_app: Application) -> laravel::Result<()> {
    let held = |price: i64, peak: i64| {
        Some(Held {
            units: SCALE / 4_000,
            price: price * SCALE,
            peak: peak * SCALE,
        })
    };
    let all = Rules {
        trail: Some(10),
        take_profit: Some(20),
        ..rules()
    };
    let with = |bid: i64, held| {
        let coin = Coin {
            bid: bid * SCALE,
            ask: bid * SCALE,
            held,
            ..coin()
        };
        decide(&all, &money(), &coin)
    };
    for (bid, held, reason) in [
        (
            36_800,
            held(40_000, 40_000),
            "Down 8.0% since it was bought. Your stop-loss is 8%.",
        ),
        (
            40_500,
            held(38_000, 45_000),
            "Down 10.0% from its best price since then. Your limit is 10%.",
        ),
        (
            39_300,
            held(40_000, 40_000),
            "1.2% below its 50-day average. Your limit is 1% below.",
        ),
        (
            48_000,
            held(40_000, 48_000),
            "Up 20.0% since it was bought. You asked for 20%.",
        ),
    ] {
        let sale = with(bid, held);
        assert_eq!((sale.action, &*sale.reason), (Action::Sell, reason));
    }
    let keep = with(40_400, held(40_000, 40_400));
    assert_eq!((keep.action, keep.amount.as_deref()), (Action::Hold, Some("£10.10")));
    assert_eq!(
        keep.reason,
        "It sells if the price falls to £39,402.00, 2.5% below now, or rises to £48,000.00."
    );

    let levels: Vec<_> = keep
        .sums
        .iter()
        .map(|one| (&*one.label, one.sign, &*one.limit))
        .collect();
    assert_eq!(
        levels,
        [
            ("Fall below average", ">", "£39,402.00"),
            ("Take-profit", "<", "£48,000.00")
        ]
    );

    // A stop-loss needs no history.
    let coin = Coin {
        closes: vec![],
        bid: 36_000 * SCALE,
        held: held(40_000, 40_000),
        ..coin()
    };
    assert_eq!(decide(&all, &money(), &coin).action, Action::Sell);
    Ok(())
}

#[laravel::test]
async fn buys_and_sells_on_as_many_triggers_as_were_asked_for(_app: Application) -> laravel::Result<()> {
    // Its average and a calm day agree. Greed doesn't.
    let greedy = Money {
        greed: Some(90),
        ..money()
    };
    let asking = |buy_needs| decide(&Rules { buy_needs, ..rules() }, &greedy, &coin());
    assert_eq!(asking(None).action, Action::Wait);
    let two = asking(Some(2));
    assert_eq!(two.action, Action::Buy);
    assert_eq!(
        two.reason,
        "1.5% above its 50-day average. Up 1.0% today, which is normal for it."
    );
    // Three of three is the same as all of them.
    assert_eq!(asking(Some(3)), asking(None));
    let fearful = Coin {
        closes: vec![40_000 * SCALE; 20],
        ..coin()
    };
    let none = Rules {
        buy_needs: Some(1),
        ..rules()
    };
    let no = decide(&none, &greedy, &fearful);
    assert_eq!(no.reason, "0 of your 3 buy triggers are met. You asked for 1.");
    // A limit is never one of them.
    let broke = Money { free: 0, ..money() };
    assert_eq!(decide(&none, &broke, &coin()).action, Action::Wait);

    let both = Rules {
        below_average: Some(1),
        trail: Some(10),
        take_profit: Some(20),
        sell_needs: Some(2),
        ..rules()
    };
    let with = |bid: i64, price: i64, peak: i64| {
        let held = Some(Held {
            units: SCALE / 4_000,
            price: price * SCALE,
            peak: peak * SCALE,
        });
        let coin = Coin {
            bid: bid * SCALE,
            held,
            ..coin()
        };
        decide(&both, &money(), &coin)
    };
    let gained = with(50_000, 40_000, 50_000);
    assert_eq!(gained.action, Action::Hold);
    assert_eq!(
        gained.reason,
        "It sells if the price falls to £36,800.00, 26.4% below now, or if 2 of your 3 sell triggers are met. Now it \
         is 1."
    );
    let given_back = with(50_000, 40_000, 60_000);
    assert_eq!(given_back.action, Action::Sell);
    assert_eq!(
        given_back.reason,
        "Down 16.7% from its best price since then. Your limit is 10%. Up 25.0% since it was bought. You asked for 20%."
    );
    assert_eq!(given_back.sums.len(), 2);
    // The stop-loss never waits for another.
    assert_eq!(with(41_000, 45_000, 45_000).action, Action::Sell);
    Ok(())
}

#[laravel::test]
async fn never_buys_what_it_would_sell_again_at_once(_app: Application) -> laravel::Result<()> {
    let dip = Rules {
        above_average: None,
        dip: Some(1),
        calm: None,
        ..rules()
    };
    let coin = Coin {
        bid: 39_000 * SCALE,
        ask: 39_000 * SCALE,
        ..coin()
    };
    let no = decide(&dip, &money(), &coin);
    assert_eq!(no.action, Action::Wait);
    assert_eq!(
        no.reason,
        "It would sell again at once. 2.0% below its 50-day average. Your limit is 1% below."
    );
    Ok(())
}

#[laravel::test]
async fn takes_one_coin_at_a_time_and_sells_first(_app: Application) -> laravel::Result<()> {
    let ether = Coin {
        code: "ETH".into(),
        name: "Ethereum".into(),
        worth: 0,
        ..coin()
    };
    let both = plan::decide(&rules(), &money(), &[coin(), ether.clone()])?;
    assert_eq!((both[0].action, both[1].action), (Action::Buy, Action::Wait));
    assert_eq!(both[1].reason, "It buys one coin at a time, and another comes first.");

    let falling = Coin {
        held: Some(Held {
            units: SCALE / 4_000,
            price: 50_000 * SCALE,
            peak: 50_000 * SCALE,
        }),
        ..coin()
    };
    let sale = plan::decide(&rules(), &money(), &[ether, falling])?;
    assert_eq!((sale[0].action, sale[1].action), (Action::Wait, Action::Sell));
    assert_eq!(sale[0].reason, "It sells first.");
    assert!(sale[0].sums.is_empty());
    Ok(())
}

// What it does.

#[laravel::test]
async fn does_nothing_until_a_person_switches_it_on_with_a_code(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    trader::tick().await?;
    assert!(exchange.sides().is_empty());

    let start = async |user: &User, code: &str| {
        app.post("/automatic-trading")
            .acting_as(user)
            .form([("code", code)])
            .await
    };
    let mut settings = trader_now().await?;
    update!(settings { rules: Some(rules()) }).await?;
    let mut viewer = owner().await?;
    update!(viewer { read_only: true }).await?;
    start(&viewer, &code(&viewer)).await.assert_forbidden();
    let mut plain = User::factory().create().await?;
    update!(plain { read_only: false }).await?;
    start(&plain, "123456").await.assert_invalid(&["code"]);
    let owner = owner().await?;
    start(&owner, "").await.assert_invalid(&["code"]);
    start(&owner, "000000").await.assert_invalid(&["code"]);
    assert!(!trader_now().await?.buying);

    start(&owner, &code(&owner)).await.assert_redirect().assert_valid(&[]);
    assert!(trader_now().await?.buying);
    assert!(
        exchange.with(|kraken| kraken.rehearsed) > 0,
        "Kraken checked the order first"
    );
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    Ok(())
}

#[laravel::test]
async fn buys_within_the_limits_and_sells_only_what_it_bought(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let spent = POUNDS - exchange.with(|kraken| kraken.pounds);
    assert!(spent <= 10 * SCALE && spent > 9 * SCALE, "spent {spent}");
    assert_books_match(&exchange).await?;
    let order = TraderOrder::query().first().await?.unwrap();
    assert_eq!((order.pounds, order.seen, &*order.state), (spent, false, "done"));
    assert!(order.why.starts_with("1.5% above its 50-day average."));

    for _ in 0..3 {
        check_later(&app).await?;
    }
    assert_eq!(exchange.sides(), ["buy"], "one open trade for each coin");

    exchange.price(37_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert!(!Position::query().exists().await?);
    let lost = POUNDS - exchange.with(|kraken| kraken.pounds);
    assert_eq!(trader_now().await?.made, -lost);
    // Right again, but it waits a day before it buys.
    exchange.price(40_400);
    check_later(&app).await?;
    assert_eq!(exchange.sides().len(), 2);
    app.travel(1.day());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell", "buy"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn the_preview_says_what_the_next_check_then_does(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let look = async || -> Value {
        let page = app.get("/settings/trading/outlook").acting_as(&user).await;
        page.assert_ok().json()
    };
    let before = look().await;
    assert_eq!(before["decisions"][0]["action"], "buy");
    assert_eq!(before["decisions"][0]["amount"], "£10.00");
    assert!(exchange.sides().is_empty(), "looking never trades");

    // Settings that aren't saved yet, sent the way the page sends them.
    let mut careful = rules();
    careful.above_average = Some(5);
    let unsaved = app
        .post("/settings/trading/outlook")
        .acting_as(&user)
        .json(json!({ "rules": careful }))
        .await
        .assert_ok()
        .json();
    assert_eq!(unsaved["decisions"][0]["action"], "wait");
    assert_eq!(
        (&unsaved["delayed"], &unsaved["needsCode"]),
        (&json!(false), &json!(false))
    );
    let mut bold = rules();
    bold.biggest_buy = 20;
    let unsaved = app
        .post("/settings/trading/outlook")
        .acting_as(&user)
        .json(json!({ "rules": bold }))
        .await
        .assert_ok()
        .json();
    assert_eq!(unsaved["decisions"][0]["amount"], "£20.00");
    assert_eq!(
        (&unsaved["delayed"], &unsaved["needsCode"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(trader_now().await?.rules_now().await?, rules());

    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    app.travel(1.minutes());
    assert_eq!(look().await["decisions"][0]["action"], "hold");
    Ok(())
}

#[laravel::test]
async fn the_assistant_can_hold_a_buy_back_but_never_a_sale(app: Application) -> laravel::Result<()> {
    let asks = Rules {
        second_look: true,
        ..rules()
    };
    let exchange = started(&app, asks).await?;
    let opinion = |go_ahead, note: &str| Opinion {
        go_ahead,
        note: note.into(),
    };
    let fake = SecondLook::fake()
        .reply(opinion(false, "It has swung sharply this morning."))
        .reply(opinion(true, "A quiet few hours."))
        .prevent_stray_prompts();
    trader::tick().await?;
    check_later(&app).await?;
    assert!(exchange.sides().is_empty());
    fake.assert_prompted_times(1);
    let held = trader::outlook(1, &trader_now().await?.rules_now().await?).await?;
    assert_eq!(held[0].reason, "Held back: It has swung sharply this morning.");

    app.travel(4.hours());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    fake.assert_prompted_times(2);
    let order = TraderOrder::query().first().await?.unwrap();
    assert_eq!(order.note.as_deref(), Some("A quiet few hours."));

    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    fake.assert_prompted_times(2);
    Ok(())
}

#[laravel::test]
async fn nothing_is_bought_when_the_assistant_cannot_be_asked(app: Application) -> laravel::Result<()> {
    let asks = Rules {
        second_look: true,
        ..rules()
    };
    let exchange = started(&app, asks).await?;
    let _fake = SecondLook::fake().prevent_stray_prompts();
    trader::tick().await?;
    assert!(exchange.sides().is_empty());
    assert!(trader_now().await?.problem.unwrap().contains("assistant"));
    Ok(())
}

#[laravel::test]
async fn an_order_whose_answer_is_lost_is_looked_up_and_never_sent_again(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    exchange.fault(Fault::LostReply);
    trader::tick().await?;
    exchange.fault(Fault::None);
    check_later(&app).await?;
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn an_order_kraken_never_shows_stops_everything_until_a_person_checks(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    let user = owner().await?;
    exchange.fault(Fault::NeverArrives);
    trader::tick().await?;
    exchange.fault(Fault::None);
    for _ in 0..4 {
        check_later(&app).await?;
    }
    assert!(trader_now().await?.halted.is_some());
    assert!(exchange.sides().is_empty());
    assert!(
        trader::check_ready(1).await.is_err(),
        "starting must not skip the check"
    );

    app.put("/automatic-trading").acting_as(&user).await.assert_redirect();
    let trader = trader_now().await?;
    assert_eq!((trader.halted, trader.buying), (None, false));
    check_later(&app).await?;
    assert!(exchange.sides().is_empty(), "checking alone does not buy");
    trader::start(1).await?;
    app.travel(1.hours());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_sale_that_never_arrived_or_part_filled_is_finished(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(Kraken::cancel_by_hand);
    exchange.price(36_000);
    exchange.fault(Fault::NeverArrives);
    app.travel(5.minutes());
    trader::tick().await?;
    exchange.fault(Fault::Partial(40));
    check_later(&app).await?;
    assert_books_match(&exchange).await?;
    assert!(Position::query().exists().await?);
    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_refusal_is_shown_and_not_repeated_for_an_hour(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    exchange.fault(Fault::Refused);
    trader::tick().await?;
    assert!(trader_now().await?.problem.unwrap().contains("refused to buy"));
    assert!(trader_now().await?.problem.unwrap().contains("Insufficient funds"));
    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert!(exchange.sides().is_empty());
    app.travel(1.hours());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    Ok(())
}

#[laravel::test]
async fn coins_the_owner_sold_count_as_its_own_so_theirs_are_never_sold(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let bought = exchange.with(|kraken| kraken.bitcoin) - OWN;
    exchange.with(Kraken::cancel_by_hand);
    exchange.with(|kraken| kraken.bitcoin -= bought);
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy"], "the Bitcoin left is the owner's");
    assert!(!Position::query().exists().await?);
    Ok(())
}

/// A stop-loss on the owner's own Bitcoin, placed from the chat.
async fn own_stop_loss(exchange: &Exchange, id: &str, amount: i64) -> laravel::Result<()> {
    exchange.with(|kraken| kraken.exits.push((id.into(), amount, 0)));
    create!(Exit {
        user_id: 1,
        call_id: id,
        coin: "XBT",
        currency: "GBP",
        volume: amount,
        stop_id: Some(id),
        stop_price: Some(35_000 * SCALE),
        take_id: None::<String>,
        take_price: None::<i64>,
        state: "waiting",
        sold: 0,
        counted: 0,
        sent_at: 0,
    })
    .await?;
    Ok(())
}

async fn units() -> laravel::Result<i64> {
    Ok(Position::query().get().await?.iter().map(|one| one.units).sum())
}

#[laravel::test]
async fn a_stop_loss_on_the_owners_coins_is_not_mistaken_for_its_own_going_missing(
    app: Application,
) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let bought = units().await?;
    own_stop_loss(&exchange, "one", OWN / 2).await?;
    own_stop_loss(&exchange, "two", OWN / 2).await?;
    check_later(&app).await?;
    exchange.with(Kraken::sell_exits);
    for _ in 0..3 {
        check_later(&app).await?;
        assert_eq!(units().await?, bought, "it still looks after what it bought");
    }
    let states: Vec<_> = Exit::query()
        .get()
        .await?
        .into_iter()
        .map(|one| (one.state, one.counted))
        .collect();
    assert_eq!(states, [("done".to_owned(), OWN / 2), ("done".to_owned(), OWN / 2)]);

    // Coins the owner moves by hand still count as its own.
    exchange.with(Kraken::cancel_by_hand);
    exchange.with(|kraken| kraken.bitcoin -= bought / 2);
    check_later(&app).await?;
    assert_eq!(units().await?, bought - bought / 2);
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), 0);
    Ok(())
}

/// The owner's stop-loss sells just as the check asks Kraken its first, second, third or fourth question.
async fn sells_during_a_check(app: &Application, asked: usize) -> laravel::Result<()> {
    let exchange = holding(app).await?;
    let bought = units().await?;
    own_stop_loss(&exchange, "exit", OWN).await?;
    exchange.with(|kraken| {
        kraken.exits_due = true;
        kraken.sell_exits_at = asked;
    });
    for _ in 0..3 {
        check_later(app).await?;
        assert_eq!(units().await?, bought);
    }
    assert_eq!(exchange.with(|kraken| kraken.waiting()), 0);
    exchange.price(36_000);
    check_later(app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), 0);
    Ok(())
}

#[laravel::test]
async fn a_stop_loss_selling_at_the_start_of_a_check_is_counted_once(app: Application) -> laravel::Result<()> {
    sells_during_a_check(&app, 1).await
}

#[laravel::test]
async fn a_stop_loss_selling_at_the_second_question_is_counted_once(app: Application) -> laravel::Result<()> {
    sells_during_a_check(&app, 2).await
}

#[laravel::test]
async fn a_stop_loss_selling_at_the_third_question_is_counted_once(app: Application) -> laravel::Result<()> {
    sells_during_a_check(&app, 3).await
}

#[laravel::test]
async fn a_stop_loss_selling_at_the_fourth_question_is_counted_once(app: Application) -> laravel::Result<()> {
    sells_during_a_check(&app, 4).await
}

#[laravel::test]
async fn a_stop_loss_that_sold_before_it_was_switched_on_is_not_held_against_it(
    app: Application,
) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    own_stop_loss(&exchange, "before", OWN / 2).await?;
    exchange.with(Kraken::sell_exits);
    trader::tick().await?;
    let bought = units().await?;
    assert!(bought > 0);
    check_later(&app).await?;
    assert_eq!(units().await?, bought);
    // All of its own coins have gone, and only the owner's are left.
    exchange.with(Kraken::cancel_by_hand);
    exchange.with(|kraken| kraken.bitcoin -= bought);
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!((exchange.sides(), units().await?), (vec!["buy".into()], 0));
    Ok(())
}

#[laravel::test]
async fn says_when_an_order_on_kraken_is_in_the_way_of_a_sale(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(Kraken::cancel_by_hand);
    exchange.with(|kraken| kraken.tied = kraken.bitcoin);
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy"]);
    assert!(trader_now().await?.problem.unwrap().contains("Cancel any order"));
    exchange.with(|kraken| kraken.tied = 0);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(trader_now().await?.problem, None);
    Ok(())
}

#[laravel::test]
async fn stopping_is_easy_and_the_person_chooses_who_looks_after_the_coins(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let user = owner().await?;
    let stop = async |hand_over: &str| {
        app.delete("/automatic-trading")
            .acting_as(&user)
            .form([("hand_over", hand_over)])
            .await
            .assert_redirect();
    };
    stop("0").await;
    app.travel(2.days());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"], "no more buying");
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"], "but it still sells");

    exchange.price(40_400);
    trader::start(1).await?;
    app.travel(2.days());
    trader::tick().await?;
    assert_eq!(exchange.sides().len(), 3);
    stop("1").await;
    exchange.price(30_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides().len(), 3, "the coins are the person's now");
    assert!(!trader::is_busy().await?);
    Ok(())
}

#[laravel::test]
async fn reaching_the_loss_limit_stops_buying_until_someone_starts_it_again(app: Application) -> laravel::Result<()> {
    let exchange = started(
        &app,
        Rules {
            max_loss: 1,
            stop_loss: 50,
            below_average: None,
            trail: None,
            ..rules()
        },
    )
    .await?;
    trader::tick().await?;
    // £10 of Bitcoin falling 15% loses more than £1.
    exchange.price(34_000);
    check_later(&app).await?;
    let trader = trader_now().await?;
    assert_eq!((trader.buying, trader.lost_out), (false, true));
    assert!(
        Position::query().exists().await?,
        "the loss limit stops buying, not holding"
    );
    let user = owner().await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("automatic.lostOut", true)
        .equals("automatic.on", false);
    Ok(())
}

#[laravel::test]
async fn only_one_of_it_and_the_fund_may_trade(app: Application) -> laravel::Result<()> {
    let _exchange = holding(&app).await?;
    let refused = live::start().await.unwrap_err();
    assert!(refused.to_string().contains("Automatic trading is in use"));
    trader::stop(None, true).await?;
    create!(Fund {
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
    let refused = trader::check_ready(1).await.unwrap_err();
    assert!(refused.to_string().contains("50-day rule"));
    Ok(())
}

#[laravel::test]
async fn trades_in_dollars_with_every_limit_still_in_pounds(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| kraken.dollars = 100 * SCALE);
    let mut trader = trader_now().await?;
    let dollars = Rules {
        currency: "USD".into(),
        ..rules()
    };
    update!(trader { rules: Some(dollars) }).await?;
    trader::start(1).await?;
    trader::tick().await?;
    let order = exchange.with(|kraken| kraken.orders[0].clone());
    let spent = order.cost + order.fee;
    // £10 is $12.50.
    assert!(spent <= 25 * SCALE / 2 && spent > 12 * SCALE, "spent {spent}");
    assert_eq!(order.pair, "XXBTZUSD");
    let saved = TraderOrder::query().first().await?.unwrap();
    assert!((9 * SCALE..=10 * SCALE).contains(&saved.pounds));
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn two_checks_at_once_send_one_order(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    let (one, two) = laravel::task::join!(trader::tick(), trader::tick());
    let _ = (one, two);
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

// Changing the settings.

async fn save(app: &Application, user: &User, rules: &Rules, code: Option<&str>) -> laravel::testing::TestResponse {
    app.put("/settings/trading")
        .acting_as(user)
        .json(json!({ "rules": rules, "code": code }))
        .await
}

#[laravel::test]
async fn safer_changes_start_at_once_and_riskier_ones_the_next_day(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let mut mixed = rules();
    mixed.biggest_buy = 15;
    mixed.stop_loss = 5;
    mixed.greed = None;
    save(&app, &user, &mixed, None).await.assert_invalid(&["code"]);
    assert_eq!(trader_now().await?.rules_now().await?, rules());

    save(&app, &user, &mixed, Some(&code(&user))).await.assert_valid(&[]);
    let now = trader_now().await?.rules_now().await?;
    assert_eq!((now.biggest_buy, now.stop_loss, now.greed), (10, 5, Some(75)));
    app.travel(23.hours());
    assert_eq!(trader_now().await?.rules_now().await?.biggest_buy, 10);
    // Making it safer still doesn't need another code or start the day again.
    mixed.biggest_buy = 12;
    save(&app, &user, &mixed, None).await.assert_valid(&[]);
    app.travel(1.hours());
    assert_eq!(trader_now().await?.rules_now().await?, mixed);

    // Going back to what is in force drops anything waiting.
    let mut riskier = mixed.clone();
    riskier.max_loss = 100;
    save(&app, &user, &riskier, Some(&code(&user))).await.assert_valid(&[]);
    assert!(trader_now().await?.waiting().is_some());
    save(&app, &user, &mixed, None).await.assert_valid(&[]);
    assert!(trader_now().await?.waiting().is_none());
    app.travel(2.days());
    assert_eq!(trader_now().await?.rules_now().await?, mixed);
    Ok(())
}

#[laravel::test]
async fn warnings_are_about_the_settings_last_saved(app: Application) -> laravel::Result<()> {
    let both = Rules {
        above_average: Some(1),
        dip: Some(10),
        ..rules()
    };
    let _exchange = started(&app, both.clone()).await?;
    let user = owner().await?;
    let warned = async || -> bool {
        let page = app.get("/settings/trading/outlook").acting_as(&user).await;
        let findings = page.assert_ok().json()["findings"].clone();
        findings.as_array().unwrap().iter().any(|one| one["field"] == "dip")
    };
    assert!(warned().await);

    // Buying without the dip takes more risk, so the old settings are used for another day.
    let new = Rules { dip: None, ..both };
    save(&app, &user, &new, Some(&code(&user))).await;
    let trader = trader_now().await?;
    assert_eq!(trader.waiting().unwrap().0, &new);
    assert_eq!(trader.rules_now().await?.dip, Some(10));
    assert!(!warned().await);

    Ok(())
}

#[laravel::test]
async fn swapping_the_only_coin_can_be_cancelled_and_looks_after_what_it_holds(
    app: Application,
) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let user = owner().await?;
    let swapped = Rules {
        coins: vec!["ETH".into()],
        stop_loss: 5,
        ..rules()
    };
    save(&app, &user, &swapped, None).await.assert_invalid(&["code"]);
    save(&app, &user, &swapped, Some(&code(&user))).await.assert_valid(&[]);

    // Neither coin is bought during the wait, and the stop-loss has moved already.
    let now = trader_now().await?.rules_now().await?;
    assert_eq!((now.coins.len(), now.stop_loss), (0, 5));
    app.get("/settings/live-bots/1").acting_as(&user).await.assert_ok();
    let seen = app
        .get("/settings/trading/outlook")
        .acting_as(&user)
        .await
        .assert_ok()
        .json();
    assert_eq!(seen["decisions"].as_array().unwrap().len(), 1);
    assert_eq!(seen["decisions"][0]["action"], "hold");

    let viewer = User::factory().create().await?;
    let cancel = async |user: &User| app.delete("/settings/trading/waiting").acting_as(user).await;
    cancel(&viewer).await.assert_forbidden();
    assert!(trader_now().await?.waiting().is_some());
    cancel(&user).await.assert_valid(&[]).assert_redirect();
    let trader = trader_now().await?;
    assert!(trader.waiting().is_none());
    // The old coin is back. The tighter stop-loss stays, because loosening it takes a code and a day.
    let tighter = Rules {
        stop_loss: 5,
        ..rules()
    };
    assert_eq!(trader.rules_now().await?, tighter);
    assert_eq!(strategies().await?[0].signals, tighter.signals());
    save(&app, &user, &rules(), None).await.assert_invalid(&["code"]);
    app.travel(2.days());
    assert_eq!(trader_now().await?.rules_now().await?, tighter);

    save(&app, &user, &swapped, Some(&code(&user))).await.assert_valid(&[]);
    exchange.price(38_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    app.travel(23.hours());
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    app.travel(1.hours());
    assert_eq!(trader_now().await?.rules_now().await?, swapped);
    // Nothing is left to cancel, so what has started stays.
    cancel(&user).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules_now().await?, swapped);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn cancelling_a_riskier_strategy_goes_back_to_the_one_before(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, Rules::cautious("GBP".into())).await?;
    let user = owner().await?;
    let before = trader_now().await?;
    let bold = Rules {
        stop_loss: 30,
        take_profit: Some(10),
        greed: Some(50),
        ..before.rules_now().await?
    };
    app.post("/settings/strategies")
        .acting_as(&user)
        .json(json!({ "name": "Bold", "rules": bold }))
        .await
        .assert_valid(&[]);
    app.put("/settings/trading")
        .acting_as(&user)
        .json(json!({ "rules": bold, "code": code(&user), "strategy": strategies().await?[1].id }))
        .await
        .assert_valid(&[]);
    app.delete("/settings/trading/waiting").acting_as(&user).await;

    let trader = trader_now().await?;
    assert_eq!(trader.strategy_id, before.strategy_id);
    let kept = Rules {
        greed: Some(50),
        take_profit: Some(10),
        ..before.rules_now().await?
    };
    assert_eq!(trader.rules_now().await?, kept);
    let all = strategies().await?;
    assert_eq!((&all[0].signals, &all[1].signals), (&kept.signals(), &bold.signals()));
    Ok(())
}

#[laravel::test]
async fn every_setting_knows_which_way_is_safer(_app: Application) -> laravel::Result<()> {
    type Change = fn(&mut Rules);
    let base = Rules {
        coins: vec!["XBT".into(), "ETH".into()],
        dip: Some(5),
        trail: Some(10),
        take_profit: Some(20),
        second_look: true,
        ..rules()
    };
    let pairs: [(&str, Change, Change); 15] = [
        ("coins", |one| one.coins.truncate(1), |one| one.coins.push("SOL".into())),
        ("in coins", |one| one.most_in_coins -= 1, |one| one.most_in_coins += 1),
        ("in one", |one| one.most_in_one -= 1, |one| one.most_in_one += 1),
        ("biggest", |one| one.biggest_buy -= 1, |one| one.biggest_buy += 1),
        ("a day", |one| one.most_a_day -= 1, |one| one.most_a_day += 1),
        ("stop-loss", |one| one.stop_loss -= 1, |one| one.stop_loss += 1),
        ("loss", |one| one.max_loss -= 1, |one| one.max_loss += 1),
        (
            "above",
            |one| one.above_average = Some(2),
            |one| one.above_average = None,
        ),
        ("calm", |one| one.calm = Some(10), |one| one.calm = None),
        ("dip", |one| one.dip = Some(6), |one| one.dip = None),
        ("greed", |one| one.greed = Some(50), |one| one.greed = None),
        ("wait", |one| one.wait_hours += 1, |one| one.wait_hours -= 1),
        (
            "below",
            |one| one.below_average = Some(0),
            |one| one.below_average = None,
        ),
        ("trail", |one| one.trail = Some(5), |one| one.trail = None),
        ("profit", |one| one.take_profit = Some(10), |one| one.take_profit = None),
    ];
    for (name, safer, riskier) in pairs {
        let (mut safe, mut risky) = (base.clone(), base.clone());
        safer(&mut safe);
        riskier(&mut risky);
        assert!(!base.is_riskier_as(&safe), "{name}");
        assert!(base.is_riskier_as(&risky), "{name}");
        assert_eq!(base.with_safer_parts_of(&risky), base, "{name}");
        assert_eq!(risky.with_safer_parts_of(&base), base, "{name}");
    }
    let without_the_assistant = Rules {
        second_look: false,
        ..base.clone()
    };
    assert!(base.is_riskier_as(&without_the_assistant));
    Ok(())
}

/// Compares what is called riskier with what the settings really buy and sell, for every price they can tell apart.
#[test]
fn counting_triggers_never_hides_a_risk() {
    let mut seed = 3_u64;
    let mut random = |most: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % most) as i64
    };
    let mut some = || {
        let mut level = || Some(random(3)).filter(|level| *level > 0);
        let levels: [Option<i64>; 7] = std::array::from_fn(|_| level());
        Rules {
            above_average: levels[0],
            dip: levels[1],
            calm: levels[2],
            greed: levels[3],
            below_average: levels[4],
            trail: levels[5],
            take_profit: levels[6],
            buy_needs: Some(random(4)).filter(|needs| *needs > 0),
            sell_needs: Some(random(3) + 1).filter(|needs| *needs > 1),
            ..rules()
        }
    };
    let every = |count: u32| {
        (0..3_i64.pow(count)).map(move |code| (0..count).map(|at| code / 3_i64.pow(at) % 3).collect::<Vec<_>>())
    };
    // Two need a high figure and two a low one.
    let buys = |rules: &Rules, now: &[i64]| {
        let met = [
            rules.above_average.map(|level| now[0] >= level),
            rules.dip.map(|level| now[1] >= level),
            rules.calm.map(|level| now[2] < level),
            rules.greed.map(|level| now[3] < level),
        ];
        let on: Vec<bool> = met.into_iter().flatten().collect();
        let needs = rules.buy_needs.map_or(on.len(), |needs| on.len().min(needs as usize));
        on.iter().filter(|met| **met).count() >= needs
    };
    let sells = |rules: &Rules, now: &[i64]| {
        let levels = [rules.below_average, rules.trail, rules.take_profit];
        let on: Vec<bool> = levels
            .iter()
            .zip(now)
            .filter_map(|(level, now)| level.map(|level| *now >= level))
            .collect();
        let needs = on.len().min(rules.sell_needs.unwrap_or(1) as usize);
        !on.is_empty() && on.iter().filter(|met| **met).count() >= needs
    };
    let no_riskier = |old: &Rules, new: &Rules| {
        every(4).all(|now| buys(old, &now) || !buys(new, &now))
            && every(3).all(|now| sells(new, &now) || !sells(old, &now))
    };

    let (mut safer, mut riskier) = (0, 0);
    for _ in 0..20_000 {
        let (old, new) = (some(), some());
        // It may ask for a code when it needn't, but never leave one out.
        assert!(old.is_riskier_as(&new) || no_riskier(&old, &new), "{old:?} to {new:?}");
        let during = old.with_safer_parts_of(&new);
        assert!(no_riskier(&old, &during), "{old:?} to {new:?} waits with {during:?}");
        *(if old.is_riskier_as(&new) {
            &mut riskier
        } else {
            &mut safer
        }) += 1;
    }
    assert!(safer > 100 && riskier > 100, "{safer} and {riskier}");
}

#[laravel::test]
async fn asking_for_fewer_buy_triggers_needs_a_code_and_a_day(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let fewer = Rules {
        buy_needs: Some(1),
        ..rules()
    };
    save(&app, &user, &fewer, None).await.assert_invalid(&["code"]);
    save(&app, &user, &fewer, Some(&code(&user))).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules_now().await?, rules());
    app.travel(24.hours());
    assert_eq!(trader_now().await?.rules_now().await?, fewer);
    save(&app, &user, &rules(), None).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules_now().await?, rules());
    Ok(())
}

/// Riskier than `rules()`, by a different amount each time.
fn riskier(stop_loss: i64) -> Rules {
    Rules { stop_loss, ..rules() }
}

#[laravel::test]
async fn one_code_lasts_a_day_for_settings_on_that_device(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let typed = save(&app, &user, &riskier(9), Some(&code(&user))).await;
    typed.assert_valid(&[]).assert_cookie_present("code_typed");
    let again = async |stop_loss: i64| {
        app.put("/settings/trading")
            .acting_as(&user)
            .with_cookies_from(&typed)
            .json(json!({ "rules": riskier(stop_loss) }))
            .await
    };
    let needs_code = async || -> Value {
        app.post("/settings/trading/outlook")
            .acting_as(&user)
            .with_cookies_from(&typed)
            .json(json!({ "rules": riskier(30) }))
            .await
            .assert_ok()
            .json()["needsCode"]
            .clone()
    };

    app.travel(23.hours());
    assert_eq!(needs_code().await, false);
    again(10).await.assert_valid(&[]);
    // It still waits a whole day.
    let trader = trader_now().await?;
    assert_eq!(trader.rules_now().await?.stop_loss, 8);
    let (waiting, at) = trader.waiting().unwrap();
    assert_eq!(
        (waiting.stop_loss, at),
        (10, laravel::now().timestamp().as_second() + DAY)
    );

    // Another device hasn't typed one.
    save(&app, &user, &riskier(11), None).await.assert_invalid(&["code"]);
    app.travel(2.hours());
    assert_eq!(needs_code().await, true);
    again(11).await.assert_invalid(&["code"]);
    Ok(())
}

#[laravel::test]
async fn a_recent_code_counts_only_for_whoever_typed_it_and_never_switches_on(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let now = laravel::now().timestamp().as_second();
    let with = async |who: u64| {
        app.put("/settings/trading")
            .acting_as(&user)
            .cookie("code_typed", format!("{who} {now}"))
            .json(json!({ "rules": riskier(9) }))
            .await
    };
    with(user.id + 1).await.assert_invalid(&["code"]);
    with(user.id).await.assert_valid(&[]);

    trader::stop(Some(1), false).await?;
    app.post("/automatic-trading")
        .acting_as(&user)
        .cookie("code_typed", format!("{} {now}", user.id))
        .json(json!({ "anyway": true }))
        .await
        .assert_invalid(&["code"]);
    assert!(!trader_now().await?.buying);
    // Nor does it raise what all the bots may lose.
    together(20).await?;
    app.put("/settings/live-limit")
        .acting_as(&user)
        .cookie("code_typed", format!("{} {now}", user.id))
        .json(json!({ "max_loss": 9_000 }))
        .await
        .assert_invalid(&["code"]);
    Ok(())
}

#[laravel::test]
async fn off_and_empty_needs_no_code_but_still_waits(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    trader::stop(Some(1), false).await?;
    save(&app, &user, &riskier(20), None).await.assert_valid(&[]);
    // The warnings don't go with the code.
    save(&app, &user, &churn(), None).await.assert_invalid(&["lost"]);
    let greedless = Rules {
        trail: None,
        stop_loss: 21,
        ..rules()
    };
    save(&app, &user, &greedless, None)
        .await
        .assert_invalid(&["rules.take_profit"]);

    // Switching off, loosening it and switching on again doesn't skip the day.
    app.post("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "code": code(&user) }))
        .await
        .assert_valid(&[]);
    let trader = trader_now().await?;
    assert_eq!((trader.buying, trader.rules_now().await?.stop_loss), (true, 8));
    app.get("/")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("automatic.waiting", 1)
        .equals("automatic.waiting.0.bot", 1);
    save(&app, &user, &riskier(21), None).await.assert_invalid(&["code"]);
    app.travel(1.days());
    assert_eq!(trader_now().await?.rules_now().await?.stop_loss, 20);
    Ok(())
}

#[laravel::test]
async fn off_but_still_holding_needs_a_code(app: Application) -> laravel::Result<()> {
    let _exchange = holding(&app).await?;
    let user = owner().await?;
    trader::stop(Some(1), false).await?;
    save(&app, &user, &riskier(20), None).await.assert_invalid(&["code"]);
    trader::stop(Some(1), true).await?;
    save(&app, &user, &riskier(20), None).await.assert_valid(&[]);
    Ok(())
}

#[laravel::test]
async fn suggests_the_currency_with_the_most_cash(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    exchange.with(|kraken| (kraken.pounds, kraken.dollars) = (SCALE, 100 * SCALE));
    app::trading::portfolio::newest().await?;
    let user = owner().await?;
    app.get("/settings/live-bots/1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("mostCash", "USD")
        .equals("untouched", true);
    Ok(())
}

#[laravel::test]
async fn before_it_is_first_switched_on_changes_need_no_code(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let mut bold = rules();
    bold.biggest_buy = 20;
    bold.coins = vec!["ETH".into(), "XBT".into()];
    save(&app, &user, &bold, None).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules_now().await?, bold);
    app.get("/settings/live-bots/1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("LiveBot")
        .equals("rules.biggest_buy", 20)
        .equals("coins.0.name", "Ethereum")
        .equals("cap", 200)
        .equals("started", false)
        .equals("canChange", true);
    Ok(())
}

#[laravel::test]
async fn refuses_settings_that_make_no_sense(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    type Change = fn(&mut Rules);
    let cases: [(&str, Change); 9] = [
        ("rules.above_average", |one| {
            (one.above_average, one.calm, one.greed) = (None, None, None)
        }),
        ("rules.biggest_buy", |one| one.biggest_buy = 21),
        ("rules.most_in_one", |one| one.most_in_one = 61),
        ("rules.stop_loss", |one| one.stop_loss = 0),
        ("rules.max_loss", |one| one.max_loss = 0),
        ("rules.wait_hours", |one| one.wait_hours = 0),
        ("rules.coins", |one| one.coins = vec![]),
        ("rules.coins", |one| one.coins = vec!["NOPE".into()]),
        ("rules.currency", |one| one.currency = "JPY".into()),
    ];
    for (field, change) in cases {
        let mut bad = rules();
        change(&mut bad);
        save(&app, &user, &bad, None).await.assert_invalid(&[field]);
    }
    assert!(trader_now().await?.rules.is_none());

    let mut viewer = owner().await?;
    update!(viewer { read_only: true }).await?;
    save(&app, &viewer, &rules(), None).await.assert_forbidden();
    app.get("/settings/live-bots/1").acting_as(&viewer).await.assert_ok();
    app.put("/automatic-trading")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    app.delete("/automatic-trading")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn home_asks_for_each_automatic_order_to_be_checked_on_kraken(app: Application) -> laravel::Result<()> {
    let _exchange = holding(&app).await?;
    let user = owner().await?;
    let home = async || app.get("/").acting_as(&user).await.assert_ok().assert_inertia();
    home()
        .await
        .equals("automatic.on", true)
        .has_count("automatic.unchecked", 1)
        .equals("automatic.unchecked.0.name", "Bitcoin")
        .equals("automatic.unchecked.0.side", "buy");
    app.put("/automatic-trading").acting_as(&user).await.assert_redirect();
    home()
        .await
        .has_count("automatic.unchecked", 0)
        .equals("automatic.on", true);
    Ok(())
}

#[laravel::test]
async fn stays_correct_through_random_failures(app: Application) -> laravel::Result<()> {
    let both = Rules {
        coins: vec!["XBT".into(), "ETH".into()],
        wait_hours: 1,
        max_loss: 1_000,
        trail: Some(3),
        ..rules()
    };
    let exchange = started(&app, both).await?;
    // The same numbers every time, so a failure can be repeated.
    let mut seed = 7_u64;
    let mut random = |most: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % most
    };
    for step in 0..400 {
        exchange.fault(match random(8) {
            0 => Fault::LostReply,
            1 => Fault::NeverArrives,
            2 => Fault::Refused,
            3 => Fault::Partial(random(100) as i64),
            _ => Fault::None,
        });
        exchange.with(|kraken| {
            kraken.price = 40_400 - 200 * random(12) as i64;
            kraken.ether_price = 2_020 - 10 * random(12) as i64;
            kraken.cancel = match random(5) {
                0 => Cancel::NeverArrives,
                1 => Cancel::TooLate,
                _ => Cancel::Works,
            };
        });
        app.travel((300 + random(3_600) as i64).seconds());
        let _ = trader::tick().await;
        if trader_now().await?.halted.is_some() {
            exchange.fault(Fault::None);
            trader::clear().await?;
            trader::start(1).await?;
        }

        // Anything it has let go of, being too small to sell, is the owner's. It never sells more than it bought.
        let (bitcoin, ether) = exchange.with(|kraken| (kraken.bitcoin, kraken.ether));
        assert!(bitcoin >= OWN && ether >= 0, "step {step}");
        // Never more waiting to be sold than it bought.
        let (guarded, all_ether) = exchange.with(|kraken| (kraken.guarded(false), kraken.guarded(true)));
        assert!(bitcoin - guarded >= OWN && all_ether <= ether, "step {step}");
        let day = laravel::now().timestamp().as_second() - DAY;
        let orders = TraderOrder::query().filter(TraderOrder::sent_at.gt(day)).get().await?;
        let bought: i64 = orders
            .iter()
            .filter(|one| one.side == "buy")
            .map(|one| one.pounds)
            .sum();
        assert!(bought <= 20 * SCALE, "step {step}: bought {bought} in a day");
        let at_work: i64 = Position::query().get().await?.iter().map(|one| one.paid).sum();
        assert!(at_work <= 200 * SCALE);
    }
    let sides = exchange.sides();
    assert!(sides.iter().filter(|side| *side == "sell").count() > 5, "{sides:?}");
    Ok(())
}

// What it would have done on past prices.

/// Buys whenever the price isn't below its average, and sells only at a 10% gain or a big loss.
fn simple() -> Rules {
    Rules {
        above_average: Some(0),
        calm: None,
        greed: None,
        below_average: None,
        take_profit: Some(10),
        stop_loss: 50,
        ..rules()
    }
}

/// 200 days at £100 to work out averages from, then these prices.
fn past(rules: &Rules, prices: &[i64]) -> Option<Past> {
    let days = std::iter::repeat_n(&100, 200).chain(prices);
    let market = Market::from_closes(
        coin(),
        days.enumerate().map(|(i, price)| (i as i64 * DAY, price * SCALE)),
    );
    past::run(rules, &[market], &Default::default(), 400 * SCALE, None, 80).unwrap()
}

fn close(amount: i64, pounds: f64) -> bool {
    (amount as f64 / SCALE as f64 - pounds).abs() < 0.01
}

#[laravel::test]
async fn past_prices_add_up_to_the_penny(_app: Application) -> laravel::Result<()> {
    let result = past(&simple(), &[[100; 30], [120; 30]].concat()).unwrap();
    // Buys at £100.10, sells just under £120, buys again the next day and still has it. 0.8% each way.
    let sold = 120.0 * 0.998 * 0.992;
    let first = 10.0 / (1.008 * 100.7);
    let second = 10.0 / (1.008 * 120.8);
    let made = first * (sold - 100.1 * 1.008) + second * (sold - 120.12 * 1.008);
    assert!(close(result.made, made), "{result:?}");
    assert!(close(result.worst_fall, second * (120.12 * 1.008 - sold)), "{result:?}");
    assert_eq!((result.trades, result.good, result.still_open), (1, 1, 1));
    assert!(close(result.kept, 10.0 / (100.1 * 1.008) * sold - 10.0), "{result:?}");
    assert_eq!((result.from, result.to), (200 * DAY, 260 * DAY));
    assert_eq!((result.start, result.stopped), (400 * SCALE, None));
    Ok(())
}

#[laravel::test]
async fn past_prices_obey_the_loss_limit_and_never_look_ahead(_app: Application) -> laravel::Result<()> {
    let careful = Rules {
        biggest_buy: 100,
        most_a_day: 100,
        max_loss: 5,
        stop_loss: 10,
        ..simple()
    };
    let falls = [vec![100; 10], vec![80; 10], vec![130; 40]].concat();
    let result = past(&careful, &falls).unwrap();
    assert_eq!((result.trades, result.good, result.still_open), (1, 0, 0));
    assert_eq!(result.stopped, Some(210 * DAY), "it must not start again by itself");
    assert!(result.made < -20 * SCALE && result.made > -23 * SCALE);

    // Nothing after a day may change what happened up to it.
    let known = past(&simple(), &[100; 60]).unwrap();
    let later = past(&simple(), &[vec![100; 60], vec![300]].concat()).unwrap();
    assert_eq!((known.trades, known.still_open, later.trades), (0, 1, 1));
    assert!(past(&simple(), &[100; 59]).is_none());
    Ok(())
}

#[laravel::test]
async fn trying_settings_on_the_page_changes_nothing(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let owner = owner().await?;
    let url = "/settings/trading/past-prices";
    let rules = Rules {
        above_average: Some(0),
        ..rules()
    };
    let answer = app.post(url).acting_as(&owner).json(json!({ "rules": rules })).await;
    let result = answer.assert_ok().json();
    // Prices swing 1% around a flat average, so it buys once and has no reason to sell.
    assert_eq!((&result["trades"], &result["still_open"]), (&json!(0), &json!(1)));
    assert!(result["start"].as_i64().unwrap() > 300 * SCALE);
    // Climbing is met on every other day, and on all of the last 20 or so, which have both prices hour by hour.
    let chances = &result["chances"];
    // It never got 1% above its average with the settings in use.
    assert_eq!(
        (&result["now"]["trades"], &result["now"]["still_open"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(chances["each"][0][0], "above_average");
    assert_eq!(chances["each"][0][1], chances["buys"]);
    let [days, buys] = ["days", "buys"].map(|key| chances[key].as_i64().unwrap());
    assert!((days / 2 + 9..=days / 2 + 12).contains(&buys), "{buys} of {days}");
    assert!(exchange.sides().is_empty() && trader_now().await?.rules.is_none());

    let silly = Rules {
        biggest_buy: 30,
        ..rules.clone()
    };
    app.post(url)
        .acting_as(&owner)
        .json(json!({ "rules": silly }))
        .await
        .assert_invalid(&["rules.biggest_buy"]);
    let viewer = User::factory().create().await?;
    app.post(url)
        .acting_as(&viewer)
        .json(json!({ "rules": rules }))
        .await
        .assert_forbidden();
    Ok(())
}

// Strategies: named sets of the settings that say when to trade.

async fn strategies() -> laravel::Result<Vec<Strategy>> {
    Strategy::query().order_by(Strategy::id).get().await
}

#[laravel::test]
async fn the_settings_there_already_are_the_first_strategy(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = strategies().await?.remove(0);
    assert_eq!(first.signals, Rules::cautious("GBP".into()).signals());
    assert_eq!(trader_now().await?.rules_now().await?.signals(), first.signals);
    app.get("/settings/strategies")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Strategies")
        .equals(&format!("using.{}.0.name", first.id), "First bot")
        .equals("strategies.0.name", "My first strategy")
        .equals("canChange", false);
    Ok(())
}

/// The one part of an update that touches strategies.
#[path = "../database/migrations/2027_01_01_120000_start_with_a_way_to_take_a_gain.rs"]
mod new_start;

#[laravel::test]
async fn an_update_never_changes_a_strategy_once_someone_has_an_account(_app: Application) -> laravel::Result<()> {
    let update = async || laravel::db::transaction(async |tx| new_start::migrate(tx).await).await;
    // What websites started with before.
    let old = Signals {
        trail: None,
        take_profit: None,
        ..Signals::from_stop_loss(8)
    };
    let mut first = strategies().await?.remove(0);
    update!(first { signals: old.clone() }).await?;
    let user = User::factory().create().await?;
    update().await?;
    assert_eq!(strategies().await?[0].signals, old);
    // Nobody has saved any settings, and the bot still trades by its strategy.
    assert!(trader_now().await?.rules.is_none());
    assert_eq!(trader_now().await?.rules_now().await?.signals(), old);

    user.delete().await?;
    update().await?;
    assert_eq!(strategies().await?[0].signals, Signals::from_stop_loss(8));
    Ok(())
}

#[laravel::test]
async fn the_settings_everyone_starts_with_can_trade_real_money(app: Application) -> laravel::Result<()> {
    let user = owner().await?;
    let start = trader_now().await?.rules_now().await?;
    assert!(protect::takes_gains(&start));
    assert!(sense::review(&start, 80).is_empty());
    app.get("/settings/live-bots/1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("ready.rise", 50)
        .has_count("ready.dip", 50)
        .equals("ready.styles.1.name", "Balanced")
        .equals("ready.rise.7", serde_json::to_value(start.signals())?);
    Ok(())
}

#[laravel::test]
async fn every_ready_made_strategy_can_be_saved(_app: Application) -> laravel::Result<()> {
    for loss in 1..=50 {
        let made = Signals::from_stop_loss(loss);
        let rules = rules().with_signals(&made);
        assert!(sense::refusal(&rules, &[], 80).is_none(), "{loss}");
        assert!(made.trail.is_none_or(|trail| trail > loss && trail <= 50), "{loss}");
        assert!((20..=200).contains(&made.average_days), "{loss}");
        let dips = rules.with_signals(&Signals::buying_dips(loss));
        assert!(sense::refusal(&dips, &[], 80).is_none(), "{loss}");
        assert!(protect::takes_gains(&dips), "{loss}");
        assert!(
            !noticed(&dips)
                .1
                .iter()
                .any(|field| ["dip", "below_average"].contains(field)),
            "{loss}"
        );
    }
    let bold = Signals::from_stop_loss(12);
    assert_eq!(
        (bold.take_profit, bold.trail, bold.average_days),
        (Some(24), Some(15), 74)
    );
    assert_eq!(Signals::from_stop_loss(41).trail, None);
    Ok(())
}

#[laravel::test]
async fn changing_the_strategy_in_use_changes_both_but_never_skips_the_code(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let mut mixed = rules();
    mixed.stop_loss = 30;
    mixed.greed = Some(50);

    // There is no way round the code by changing the strategy itself.
    app.put("/settings/strategies/1")
        .acting_as(&user)
        .json(json!({ "rules": mixed }))
        .await
        .assert_invalid(&["code"]);
    save(&app, &user, &mixed, None).await.assert_invalid(&["code"]);
    assert_ne!(strategies().await?.remove(0).signals, mixed.signals());
    assert_eq!(trader_now().await?.rules_now().await?, rules());

    save(&app, &user, &mixed, Some(&code(&user))).await.assert_valid(&[]);
    assert_eq!(strategies().await?.remove(0).signals, mixed.signals());
    let now = trader_now().await?.rules_now().await?;
    assert_eq!((now.stop_loss, now.greed), (8, Some(50)));
    app.travel(1.days());
    assert_eq!(trader_now().await?.rules_now().await?, mixed);
    Ok(())
}

#[laravel::test]
async fn a_strategy_in_use_changes_on_its_own_page_by_the_same_rules(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let change = async |rules: &Rules, code: Option<String>| {
        app.put("/settings/strategies/1")
            .acting_as(&user)
            .json(json!({ "name": "Mine", "rules": rules, "code": code }))
            .await
    };
    let look = async |rules: &Rules| -> (Value, Value) {
        let seen = app
            .post("/settings/strategies/1/outlook")
            .acting_as(&user)
            .json(json!({ "rules": rules }))
            .await
            .assert_ok()
            .json();
        (seen["delayed"].clone(), seen["needsCode"].clone())
    };

    // Safer starts at once, without a code. Its coins and amounts are not the strategy's to change.
    let safer = Rules {
        stop_loss: 5,
        biggest_buy: 5_000,
        ..rules()
    };
    assert_eq!(look(&safer).await, (json!(false), json!(false)));
    change(&safer, None).await.assert_valid(&[]);
    let trader = trader_now().await?;
    assert!(trader.waiting().is_none());
    assert_eq!(
        trader.rules_now().await?,
        Rules {
            stop_loss: 5,
            ..rules()
        }
    );

    // Riskier needs a code, and nothing at all is saved without it, not even the name.
    let riskier = Rules {
        stop_loss: 30,
        ..rules()
    };
    assert_eq!(look(&riskier).await, (json!(true), json!(true)));
    let mut strategy = strategies().await?.remove(0);
    update!(strategy {
        name: "Before".to_string()
    })
    .await?;
    change(&riskier, None).await.assert_invalid(&["code"]);
    let strategy = strategies().await?.remove(0);
    assert_eq!((&*strategy.name, strategy.signals.stop_loss), ("Before", 5));

    change(&riskier, Some(code(&user)))
        .await
        .assert_valid(&[])
        .assert_cookie_present("code_typed");
    let strategy = strategies().await?.remove(0);
    assert_eq!((&*strategy.name, strategy.signals.stop_loss), ("Mine", 30));
    let trader = trader_now().await?;
    assert_eq!(trader.rules_now().await?.stop_loss, 5);
    assert_eq!(trader.waiting().unwrap().0, &riskier);
    app.travel(1.days());
    assert_eq!(trader_now().await?.rules_now().await?, riskier);
    Ok(())
}

#[laravel::test]
async fn changing_a_strategy_nothing_uses_leaves_automatic_trading_alone(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    app.post("/settings/strategies/1/copy").acting_as(&user).await;
    let bold = Rules {
        stop_loss: 30,
        biggest_buy: 5_000,
        ..rules()
    };
    app.put("/settings/strategies/2")
        .acting_as(&user)
        .json(json!({ "rules": bold }))
        .await
        .assert_valid(&[]);
    assert_eq!(strategies().await?[1].signals, bold.signals());
    let trader = trader_now().await?;
    assert_eq!(trader.rules_now().await?, rules());
    assert!(trader.waiting().is_none());
    Ok(())
}

#[laravel::test]
async fn using_a_riskier_strategy_needs_a_code_and_waits_a_day(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let bold = Rules {
        stop_loss: 30,
        ..rules()
    };
    app.post("/settings/strategies")
        .acting_as(&user)
        .json(json!({ "name": "Bold", "rules": bold }))
        .await
        .assert_valid(&[]);
    let made = strategies().await?.remove(1);
    assert_eq!(rules().with_signals(&made.signals), bold);

    let page = app
        .get(format!("/settings/live-bots/1?strategy={}", made.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("fill", made.id).equals("rules.stop_loss", 8);

    let using = async |code: Option<String>| {
        app.put("/settings/trading")
            .acting_as(&user)
            .json(json!({ "rules": bold, "code": code, "strategy": made.id }))
            .await
    };
    using(None).await.assert_invalid(&["code"]);
    assert_eq!(trader_now().await?.strategy_id, Some(1));
    using(Some(code(&user))).await.assert_valid(&[]);
    let trader = trader_now().await?;
    assert_eq!(trader.strategy_id, Some(made.id));
    assert_eq!(trader.rules_now().await?, rules());
    app.travel(1.days());
    assert_eq!(trader_now().await?.rules_now().await?, bold);
    Ok(())
}

#[laravel::test]
async fn strategies_can_be_copied_renamed_and_deleted_but_not_while_in_use(app: Application) -> laravel::Result<()> {
    let user = owner().await?;
    for _ in 0..2 {
        app.post("/settings/strategies/1/copy")
            .acting_as(&user)
            .await
            .assert_valid(&[]);
    }
    let all = strategies().await?;
    let names: Vec<&str> = all.iter().map(|one| &*one.name).collect();
    assert_eq!(
        names,
        ["My first strategy", "My first strategy (2)", "My first strategy (3)"]
    );
    assert_eq!(all[0].signals, all[2].signals);

    let rename = async |name: &str| {
        app.put("/settings/strategies/2")
            .acting_as(&user)
            .json(json!({ "name": name }))
            .await
    };
    rename("My first strategy").await.assert_invalid(&["name"]);
    rename("Dips").await.assert_valid(&[]);
    assert_eq!(strategies().await?[1].name, "Dips");

    app.delete("/settings/strategies/1")
        .acting_as(&user)
        .await
        .assert_invalid(&["strategy"]);
    app.delete("/settings/strategies/2")
        .acting_as(&user)
        .await
        .assert_valid(&[]);
    assert_eq!(strategies().await?.len(), 2);

    for _ in 2..Strategy::MOST {
        app.post("/settings/strategies/1/copy").acting_as(&user).await;
    }
    app.post("/settings/strategies/1/copy")
        .acting_as(&user)
        .await
        .assert_invalid(&["name"]);
    assert_eq!(strategies().await?.len() as u64, Strategy::MOST);
    Ok(())
}

#[laravel::test]
async fn a_strategy_that_would_always_buy_is_refused(app: Application) -> laravel::Result<()> {
    let user = owner().await?;
    let always = Rules {
        above_average: None,
        calm: None,
        dip: None,
        greed: None,
        ..rules()
    };
    let before = strategies().await?.remove(0).signals;
    let new = json!({ "name": "Always", "rules": always });
    app.post("/settings/strategies")
        .acting_as(&user)
        .json(new.clone())
        .await
        .assert_invalid(&["rules.above_average"]);
    app.put("/settings/strategies/1")
        .acting_as(&user)
        .json(new)
        .await
        .assert_invalid(&["rules.above_average"]);
    let all = strategies().await?;
    assert_eq!(
        (all.len(), &*all[0].name, &all[0].signals),
        (1, "My first strategy", &before)
    );
    Ok(())
}

#[laravel::test]
async fn comparing_strategies_uses_the_same_amounts_and_places_nothing(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let user = owner().await?;
    let eager = Rules {
        above_average: Some(0),
        ..rules()
    };
    app.post("/settings/strategies")
        .acting_as(&user)
        .json(json!({ "name": "Eager", "rules": eager }))
        .await
        .assert_valid(&[]);
    let url = "/settings/strategies/comparison";
    let tried = app.post(url).acting_as(&user).await.assert_ok().json();
    let alone = trader::try_on_past(&Rules::cautious("GBP".into()).with_signals(&eager.signals())).await?;
    assert_eq!(tried[1]["past"], serde_json::to_value(alone)?);
    // Prices never get 1% above the average, so only the second one buys.
    assert_eq!(
        (&tried[0]["past"]["still_open"], &tried[1]["past"]["still_open"]),
        (&json!(0), &json!(1))
    );
    assert_eq!(tried[0]["past"]["kept"], tried[1]["past"]["kept"]);
    assert!(exchange.sides().is_empty() && trader_now().await?.rules.is_none());

    let viewer = User::factory().create().await?;
    app.post(url).acting_as(&viewer).await.assert_forbidden();
    app.post("/settings/strategies/1/copy")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    Ok(())
}

// Settings that can't work, or probably don't do what the person thinks.

/// The settings it refuses, and the ones it warns about.
fn noticed(rules: &Rules) -> (Vec<&'static str>, Vec<&'static str>) {
    let (refused, warned): (Vec<_>, Vec<_>) = sense::review(rules, 80)
        .into_iter()
        .partition(|one| one.level == Level::Refuse);
    let fields = |all: Vec<sense::Finding>| all.into_iter().map(|one| one.field).collect();
    (fields(refused), fields(warned))
}

#[laravel::test]
async fn notices_settings_that_cannot_do_what_they_say(_app: Application) -> laravel::Result<()> {
    type Change = fn(&mut Rules);
    let cases: [(Change, &[&str], &[&str]); 29] = [
        (|_| {}, &[], &[]),
        (|one| one.take_profit = Some(1), &["take_profit"], &[]),
        (|one| one.take_profit = Some(2), &[], &["take_profit"]),
        (|one| one.take_profit = Some(5), &[], &["take_profit"]),
        (|one| one.take_profit = Some(6), &[], &[]),
        (
            |one| (one.above_average, one.calm, one.greed) = (None, None, None),
            &["above_average"],
            &[],
        ),
        (
            |one| (one.above_average, one.calm, one.greed) = (None, None, Some(100)),
            &["greed"],
            &[],
        ),
        (
            |one| (one.above_average, one.calm, one.greed) = (None, None, Some(99)),
            &[],
            &["below_average"],
        ),
        (|one| one.greed = Some(100), &[], &["greed"]),
        (|one| one.calm = Some(50), &[], &["calm"]),
        (|one| one.calm = Some(49), &[], &[]),
        (|one| one.stop_loss = 4, &[], &["stop_loss"]),
        (|one| one.stop_loss = 5, &[], &[]),
        (|one| one.below_average = None, &[], &["stop_loss"]),
        (|one| (one.below_average, one.trail) = (None, Some(10)), &[], &[]),
        // The same fall as the stop-loss, but from a price that is never lower.
        (|one| one.trail = Some(8), &[], &["stop_loss"]),
        (|one| one.trail = Some(4), &[], &["stop_loss", "trail"]),
        // At 15%, just under a 10% gain, it would sell at 6.5% below what it paid. At 17%, 8.7%.
        (|one| (one.take_profit, one.trail) = (Some(10), Some(15)), &[], &[]),
        (
            |one| (one.take_profit, one.trail) = (Some(10), Some(17)),
            &[],
            &["trail"],
        ),
        (|one| one.average_days = 19, &[], &["average_days"]),
        (|one| one.average_days = 20, &[], &[]),
        (
            |one| (one.average_days, one.above_average, one.below_average, one.trail) = (5, None, None, Some(9)),
            &[],
            &[],
        ),
        (|one| one.above_average = Some(0), &[], &["below_average"]),
        (|one| one.dip = Some(5), &[], &["dip"]),
        // It can buy down to the level where it sells.
        (
            |one| (one.above_average, one.dip) = (None, Some(5)),
            &[],
            &["below_average"],
        ),
        (|one| one.buy_needs = Some(2), &[], &["buy_needs", "below_average"]),
        (
            |one| (one.above_average, one.below_average, one.trail) = (None, None, Some(10)),
            &[],
            &[],
        ),
        // Selling takes another trigger too, so the average can't do it alone.
        (
            |one| (one.above_average, one.trail, one.sell_needs) = (None, Some(10), Some(2)),
            &[],
            &["sell_needs"],
        ),
        (|one| *one = one.with_signals(&Signals::from_stop_loss(8)), &[], &[]),
    ];
    for (at, (change, refused, warned)) in cases.into_iter().enumerate() {
        let mut changed = Rules { trail: None, ..rules() };
        change(&mut changed);
        assert_eq!(noticed(&changed), (refused.to_vec(), warned.to_vec()), "case {at}");
    }
    Ok(())
}

#[laravel::test]
async fn selling_below_the_average_misses_dips_as_the_warning_says(_app: Application) -> laravel::Result<()> {
    // The average is £39,800, so it sells below £39,402. The recent high is £40,000.
    let dips = |least| Rules {
        above_average: None,
        calm: None,
        dip: Some(least),
        ..rules()
    };
    let at = |pounds: i64| Coin {
        bid: pounds * SCALE,
        ask: pounds * SCALE,
        ..coin()
    };
    let bought = |coin: Coin, paid: i64| Coin {
        held: Some(Held {
            units: SCALE,
            price: paid * SCALE,
            peak: paid * SCALE,
        }),
        ..coin
    };
    let missed = decide(&dips(5), &money(), &at(38_000));
    assert_eq!(missed.action, Action::Wait);
    assert!(missed.reason.contains("sell again at once"), "{}", missed.reason);
    // A smaller dip is bought, and a fall of 0.3% sells it.
    assert_eq!(decide(&dips(1), &money(), &at(39_500)).action, Action::Buy);
    let sold = decide(&dips(1), &money(), &bought(at(39_400), 39_500));
    assert_eq!(sold.action, Action::Sell);
    assert!(noticed(&dips(5)).1.contains(&"below_average"));

    let kept = Rules {
        below_average: None,
        ..dips(5)
    };
    assert_eq!(decide(&kept, &money(), &at(38_000)).action, Action::Buy);
    assert_eq!(
        decide(&kept, &money(), &bought(at(38_000), 38_000)).action,
        Action::Hold
    );
    assert!(!noticed(&kept).1.contains(&"below_average"));
    Ok(())
}

#[laravel::test]
async fn what_it_calls_unused_really_never_sells(_app: Application) -> laravel::Result<()> {
    for (gain, trail, stop) in (6..40).step_by(3).flat_map(|gain| {
        (5..50)
            .step_by(2)
            .flat_map(move |trail| (5..40).step_by(3).map(move |stop| (gain, trail, stop)))
    }) {
        let with = Rules {
            take_profit: Some(gain),
            trail: Some(trail),
            stop_loss: stop,
            below_average: None,
            ..rules()
        };
        let without_trail = Rules {
            trail: None,
            ..with.clone()
        };
        let without_stop = Rules {
            stop_loss: 99,
            ..with.clone()
        };
        let price = 1_000 * SCALE;
        let sells = |rules: &Rules, peak: i64, bid: i64| {
            let held = Held {
                units: SCALE,
                price,
                peak,
            };
            let coin = Coin {
                bid,
                held: Some(held),
                ..coin()
            };
            decide(rules, &money(), &coin).action == Action::Sell
        };
        // Its best price is from what it paid to just under the gain. Only these two falls can make a difference.
        let differs = |other: &Rules| {
            [price, price / 100 * (100 + gain) - 1].into_iter().any(|peak| {
                [peak / 100 * (100 - trail), price / 100 * (100 - stop)]
                    .into_iter()
                    .any(|bid| sells(&with, peak, bid) != sells(other, peak, bid))
            })
        };
        let warned = noticed(&with).1;
        assert_eq!(
            warned.contains(&"trail"),
            !differs(&without_trail),
            "{gain} {trail} {stop}"
        );
        assert_eq!(
            warned.contains(&"stop_loss"),
            !differs(&without_stop),
            "{gain} {trail} {stop}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn warnings_do_the_sums_with_the_fee_and_their_own_numbers(_app: Application) -> laravel::Result<()> {
    assert_eq!(sense::break_even_bps(80), 162);
    assert_eq!(sense::break_even_bps(0), 0);
    assert_eq!(sense::percent(162), "1.6%");
    let small = Rules {
        take_profit: Some(2),
        ..rules()
    };
    // Each gain keeps 0.38% and each loss costs 9.46%, so 96.2 gains in 100 break even.
    let said = sense::review(&small, 80).remove(0).message;
    for words in ["2% rise", "about 0.4% after fees", "fall 8%", "97 in every 100"] {
        assert!(said.contains(words), "{said}");
    }
    // Dearer trading makes the same gain hopeless, and says what would be enough.
    let refused = sense::review(&small, 100).remove(0);
    assert_eq!(refused.level, Level::Refuse);
    assert!(refused.message.contains("Choose 3% or more"), "{}", refused.message);
    Ok(())
}

#[laravel::test]
async fn nonsense_is_refused_wherever_it_could_be_saved_or_tried(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let tiny = Rules {
        take_profit: Some(1),
        ..rules()
    };
    let open = Rules {
        above_average: None,
        calm: None,
        greed: Some(100),
        ..rules()
    };
    app.post("/settings/strategies/1/copy")
        .acting_as(&user)
        .await
        .assert_valid(&[]);
    let mut copy = strategies().await?.remove(1);
    let url = format!("/settings/strategies/{}", copy.id);
    for (bad, field) in [(&tiny, "rules.take_profit"), (&open, "rules.greed")] {
        save(&app, &user, bad, None).await.assert_invalid(&[field]);
        let body = json!({ "name": "Nonsense", "rules": bad });
        for address in [
            "/settings/strategies",
            "/settings/trading/outlook",
            "/settings/trading/past-prices",
        ] {
            app.post(address)
                .acting_as(&user)
                .json(body.clone())
                .await
                .assert_invalid(&[field]);
        }
        app.put(url.clone())
            .acting_as(&user)
            .json(body)
            .await
            .assert_invalid(&[field]);
    }
    let error = try_trading_settings(vec![to("take_profit", "1")]).await.unwrap_err();
    assert!(error.to_string().contains("lose money"), "{error}");

    // One from before these checks can't be copied, but can be renamed and made safer.
    update!(copy {
        signals: tiny.signals()
    })
    .await?;
    app.post(format!("{url}/copy"))
        .acting_as(&user)
        .await
        .assert_invalid(&["rules.take_profit"]);
    let safer = Rules {
        stop_loss: 6,
        ..tiny.clone()
    };
    app.put(url)
        .acting_as(&user)
        .json(json!({ "name": "Old", "rules": safer }))
        .await
        .assert_valid(&[]);
    assert_eq!(strategies().await?[1].signals, safer.signals());
    assert_eq!(strategies().await?.len(), 2);
    assert!(trader_now().await?.rules.is_none());
    Ok(())
}

#[laravel::test]
async fn a_running_strategy_with_an_old_problem_keeps_running_and_can_be_made_safer(
    app: Application,
) -> laravel::Result<()> {
    let old = Rules {
        take_profit: Some(1),
        ..rules()
    };
    let exchange = started(&app, old.clone()).await?;
    let user = owner().await?;
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);

    let safer = Rules {
        stop_loss: 6,
        biggest_buy: 8,
        ..old.clone()
    };
    save(&app, &user, &safer, None).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules_now().await?, safer);
    // An old problem doesn't excuse a new one.
    let worse = Rules {
        above_average: None,
        calm: None,
        greed: Some(100),
        ..safer.clone()
    };
    save(&app, &user, &worse, Some(&code(&user)))
        .await
        .assert_invalid(&["rules.greed"]);

    exchange.price(41_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    app.delete("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "hand_over": false }))
        .await
        .assert_valid(&[]);
    assert!(!trader_now().await?.buying);

    // Once put right, it can't come back.
    let fixed = Rules {
        take_profit: Some(20),
        ..safer.clone()
    };
    save(&app, &user, &fixed, Some(&code(&user))).await.assert_valid(&[]);
    app.travel(1.days());
    save(&app, &user, &safer, None)
        .await
        .assert_invalid(&["rules.take_profit"]);
    Ok(())
}

#[laravel::test]
async fn warnings_are_shown_before_saving_and_told_to_the_assistant(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let small = Rules {
        take_profit: Some(3),
        ..rules()
    };
    let seen = app
        .post("/settings/trading/outlook")
        .acting_as(&user)
        .json(json!({ "rules": small }))
        .await
        .assert_ok()
        .json();
    assert_eq!(seen["breakEven"], "1.6%");
    assert_eq!(seen["findings"][0]["level"], "warn");
    assert_eq!(seen["findings"][0]["field"], "take_profit");
    save(&app, &user, &small, None).await.assert_valid(&[]);
    app.get("/settings/strategies")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("breakEven", "1.6%")
        .equals("findings.1.0.field", "take_profit");

    let tried = try_trading_settings(vec![to("take_profit", "4")]).await?;
    let warning = &tried["warnings"]["about_these_settings"][0];
    assert_eq!(warning["setting"], "take_profit");
    assert!(warning["why"].as_str().unwrap().contains("4% rise"));
    Ok(())
}

// What the assistant may suggest.

fn to(setting: &str, to: &str) -> NewValue {
    NewValue {
        setting: setting.into(),
        to: to.into(),
    }
}

/// A chat in which the assistant suggests these, and what the page then has.
async fn suggest(app: &Application, user: &User, changes: Value) -> Value {
    let _claude = Assistant::fake()
        .script([Reply::call("suggest_trading_settings", json!({ "changes": changes }))])
        .script([Reply::text("They are on your Trading page.")])
        .prevent_stray_prompts();
    app.post("/questions")
        .acting_as(user)
        .json(json!({ "question": "Yes, use those" }))
        .await
        .assert_ok()
        .json()
}

async fn suggested(app: &Application, user: &User) -> laravel::Result<Value> {
    let page = app.get("/settings/live-bots/1").acting_as(user).await;
    Ok(page.assert_inertia().prop("suggestion").cloned().unwrap_or_default())
}

#[laravel::test]
async fn a_suggestion_changes_nothing_until_the_person_saves_it(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let (other, person) = (owner().await?, owner().await?);
    let change = json!([
        { "setting": "max_loss", "to": "15", "why": "You said losing £15 wouldn't trouble you." },
        { "setting": "calm", "to": "1.2", "why": "It skips more jumpy days." },
        { "setting": "greed", "to": "off", "why": "You found it confusing." },
    ]);
    let chat = suggest(&app, &person, change.clone()).await;
    let answer = chat["messages"].as_array().unwrap().last().unwrap();
    assert_eq!((&answer["mine"], &answer["suggested"]), (&json!(false), &json!(true)));

    let trader = trader_now().await?;
    assert!(trader.rules.is_none() && trader.next_rules.is_none() && !trader.buying);
    let waiting = suggested(&app, &person).await?;
    let expected = Rules {
        max_loss: 15,
        calm: Some(12),
        greed: None,
        ..trader.rules_now().await?
    };
    assert_eq!(waiting["rules"], serde_json::to_value(&expected)?);
    assert_eq!(waiting["reasons"]["greed"], "You found it confusing.");
    assert!(
        suggested(&app, &other).await?.is_null(),
        "it is only for the person who asked"
    );

    save(&app, &person, &expected, None).await.assert_valid(&[]);
    assert_eq!(trader_now().await?.rules, Some(expected));
    assert!(suggested(&app, &person).await?.is_null());
    assert_eq!(Suggestion::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn an_old_suggestion_never_undoes_a_newer_change(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let (other, person) = (owner().await?, owner().await?);
    let change = json!([{ "setting": "biggest_buy", "to": "8", "why": "Smaller steps." }]);

    suggest(&app, &person, change.clone()).await;
    assert!(!suggested(&app, &person).await?.is_null());
    app.delete("/settings/trading/suggestion")
        .acting_as(&other)
        .await
        .assert_redirect();
    assert!(!suggested(&app, &person).await?.is_null());
    app.delete("/settings/trading/suggestion")
        .acting_as(&person)
        .await
        .assert_redirect();
    assert!(suggested(&app, &person).await?.is_null());

    suggest(&app, &person, change.clone()).await;
    let safer = Rules {
        max_loss: 5,
        ..Rules::cautious("GBP".into())
    };
    save(&app, &other, &safer, None).await.assert_valid(&[]);
    assert!(suggested(&app, &person).await?.is_null());

    suggest(&app, &person, change).await;
    assert_eq!(suggested(&app, &person).await?["rules"]["max_loss"], 5);
    app.travel(8.days());
    assert!(suggested(&app, &person).await?.is_null());
    Ok(())
}

#[laravel::test]
async fn a_view_only_person_gets_help_but_no_suggestion(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let viewer = User::factory().create().await?;
    let chat = suggest(&app, &viewer, json!([{ "setting": "dip", "to": "5", "why": "A dip." }])).await;
    assert_eq!(chat["messages"][1]["suggested"], false);
    assert_eq!(Suggestion::query().count().await?, 0);
    app.delete("/settings/trading/suggestion")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn the_assistant_tries_settings_and_is_told_why_some_are_refused(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let tried = try_trading_settings(vec![to("above_average", "0"), to("biggest_buy", "20")]).await?;
    assert_eq!(tried["next_check_with_these_would"][0]["do"], "buy");
    assert_eq!(tried["takes_more_risk_than_now"], true);
    assert_eq!(tried["riskier_part_would_wait_a_day"], false, "it has never been on");
    assert_eq!(tried["on_past_prices"]["with_these"]["trades_still_open"], 1);
    assert_eq!(tried["on_past_prices"]["with_the_settings_now"]["trades_still_open"], 0);
    assert!(exchange.sides().is_empty() && trader_now().await?.rules.is_none());

    for (setting, value, why) in [
        (
            "biggest_buy",
            "£10",
            "biggest_buy must be a whole number from 5 to 10000",
        ),
        ("biggest_buy", "4", "biggest_buy must be a whole number from 5 to 10000"),
        ("stop_loss", "off", "stop_loss must be a whole number from 1 to 50"),
        ("dip", "2.5", "dip must be a whole number from 1 to 50, or off"),
        ("calm", "1.25", "calm must be one decimal place from 0.5 to 5, or off"),
        ("LIVE_MAX_GBP", "900", "There is no setting called LIVE_MAX_GBP"),
        ("coins", "BTC, DOGE", "XDG isn't watched on the front page"),
        ("second_look", "maybe", "second_look must be on or off"),
        ("biggest_buy", "21", "One buy can't be more than your limit for a day"),
        ("currency", "JPY", "currency"),
    ] {
        let error = try_trading_settings(vec![to(setting, value)]).await.unwrap_err();
        assert!(error.status().is_client_error(), "{setting}");
        assert!(error.to_string().contains(why), "{setting}: {error}");
    }
    Ok(())
}

#[laravel::test]
async fn the_assistant_knows_every_setting_and_its_real_range(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let all = serde_json::to_value(rules())?;
    let mut names: Vec<&str> = SETTINGS.iter().map(|one| one.name).collect();
    names.extend(["coins", "currency", "second_look"]);
    names.sort_unstable();
    let mut real: Vec<&String> = all.as_object().unwrap().keys().collect();
    real.sort_unstable();
    assert_eq!(names, real);

    for one in &SETTINGS {
        let scale = if one.name == "calm" { 10.0 } else { 1.0 };
        let (low, high) = ((one.lowest * scale) as i64, (one.highest * scale) as i64);
        for (value, fine) in [(low, true), (high, true), (low - 1, false), (high + 1, false)] {
            let mut rules = all.clone();
            rules[one.name] = json!(value);
            let rules: Rules = serde_json::from_value(rules)?;
            assert_eq!(rules.validate().await.is_ok(), fine, "{} {value}", one.name);
        }
        let mut rules = all.clone();
        rules[one.name] = Value::Null;
        assert_eq!(
            serde_json::from_value::<Rules>(rules).is_ok(),
            one.signal,
            "{}",
            one.name
        );
    }

    let person = owner().await?;
    let seen = look_at_trading_settings(&Assistant::new(&person)).await?;
    let calm = seen["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["setting"] == "calm");
    assert_eq!(calm.unwrap()["now"], 1.5);
    assert_eq!(seen["most_it_may_ever_have_in_open_trades_pounds"], 200.0);
    Ok(())
}

// Practice bots: the same decisions with pretend money.

/// A strategy that buys at once in the pretend market, and did nothing worse than nothing on its past prices.
async fn eager() -> laravel::Result<Rules> {
    let mut strategy = strategies().await?.remove(0);
    let eager = Rules {
        above_average: Some(0),
        ..rules()
    };
    update!(strategy {
        signals: eager.signals()
    })
    .await?;
    Ok(eager)
}

async fn new_bot(app: &Application, user: &User, name: &str, rules: &Rules) -> laravel::testing::TestResponse {
    app.post("/settings/bots")
        .acting_as(user)
        .json(json!({ "name": name, "strategy": 1, "pounds": 200, "rules": rules }))
        .await
}

async fn bot() -> laravel::Result<Bot> {
    Ok(Bot::query().order_by(Bot::id).first().await?.expect("there is a bot"))
}

/// Its cash is what it started with, less every buy and plus every sale.
async fn assert_bot_adds_up() -> laravel::Result<()> {
    let bot = bot().await?;
    let trades = BotTrade::query().filter(BotTrade::bot_id.eq(bot.id)).get().await?;
    let moved: i64 = trades
        .iter()
        .map(|one| if one.side == "buy" { -one.pounds } else { one.pounds })
        .sum();
    assert_eq!(bot.cash, bot.capital + moved);
    assert_eq!(bot.fees, trades.iter().map(|one| one.fee).sum::<i64>());
    let paid: i64 = BotPosition::query().get().await?.iter().map(|one| one.paid).sum();
    assert_eq!(bot.cash + paid, bot.capital + bot.made);
    Ok(())
}

/// Starting one also checks it straight away, on its own. This waits for that, or does it.
async fn check_bots(app: &Application) -> laravel::Result<()> {
    app.travel(5.minutes());
    bots::tick().await
}

#[laravel::test]
async fn a_practice_bot_trades_pretend_money_and_never_sends_an_order(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let user = owner().await?;
    let rules = eager().await?;
    new_bot(&app, &user, "Eager", &rules).await.assert_valid(&[]);
    check_bots(&app).await?;

    let trades = BotTrade::query().get().await?;
    assert_eq!((trades.len(), &*trades[0].side), (1, "buy"));
    assert!(trades[0].pounds <= 10 * SCALE && trades[0].pounds > 9 * SCALE);
    assert_bot_adds_up().await?;

    exchange.price(30_000);
    check_bots(&app).await?;
    let bot = bot().await?;
    assert_eq!(BotTrade::query().count().await?, 2);
    assert!(bot.made < -2 * SCALE && bot.value == bot.cash);
    assert_bot_adds_up().await?;
    // Nothing real was asked for, bought or counted.
    assert!(exchange.sides().is_empty());
    assert_eq!(exchange.with(|kraken| kraken.rehearsed), 0);
    assert_eq!(TraderOrder::query().count().await?, 0);
    assert_eq!(Position::query().count().await?, 0);
    assert_eq!(trader_now().await?.made, 0);
    Ok(())
}

#[laravel::test]
async fn real_trading_and_practice_bots_leave_each_other_alone(app: Application) -> laravel::Result<()> {
    let rules = Rules {
        above_average: Some(0),
        ..rules()
    };
    let exchange = started(&app, rules.clone()).await?;
    eager().await?;
    let user = owner().await?;
    new_bot(&app, &user, "Eager", &rules).await.assert_valid(&[]);
    check_bots(&app).await?;
    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy"]);
    let real = Position::query().get().await?;
    assert_eq!((real.len(), BotPosition::query().count().await?), (1, 1));
    // Each card opens to its own settings and trades.
    app.get("/settings/trading")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("real.0.rules.stop_loss", rules.stop_loss)
        .equals("real.0.trades.0.side", "buy")
        .equals("bots.0.rules.stop_loss", rules.stop_loss)
        .equals("bots.0.trades.0.side", "buy");

    app.delete(format!("/settings/bots/{}", bot().await?.id))
        .acting_as(&user)
        .await
        .assert_valid(&[]);
    assert_eq!(BotPosition::query().count().await?, 0);
    assert_eq!(BotTrade::query().count().await?, 0);
    assert_eq!(Position::query().get().await?, real);
    Ok(())
}

/// Prices swing 1% and back, so selling at every dip below the average only pays fees.
fn churn() -> Rules {
    Rules {
        above_average: Some(0),
        below_average: Some(0),
        average_days: 5,
        wait_hours: 1,
        ..rules()
    }
}

#[laravel::test]
async fn a_losing_strategy_can_practise_only_after_a_warning(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let mut strategy = strategies().await?.remove(0);
    update!(strategy {
        signals: churn().signals()
    })
    .await?;
    new_bot(&app, &user, "Churn", &churn()).await.assert_invalid(&["lost"]);
    assert_eq!(Bot::query().count().await?, 0);

    app.post("/settings/bots")
        .acting_as(&user)
        .json(json!({ "name": "Churn", "strategy": 1, "pounds": 200, "rules": churn(), "anyway": true }))
        .await
        .assert_valid(&[]);
    assert_eq!(bot().await?.test.answer, Answer::LostMoney);
    let page = app.get("/settings/trading").acting_as(&user).await.assert_inertia();
    assert_eq!(page.prop("bots").unwrap()[0]["test"]["answer"], "lost_money");
    Ok(())
}

#[laravel::test]
async fn real_money_follows_a_losing_strategy_only_after_a_warning(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let user = owner().await?;
    // Before it is first switched on, anything may be saved.
    save(&app, &user, &churn(), None).await.assert_valid(&[]);
    let start = async |anyway: bool| {
        app.post("/automatic-trading")
            .acting_as(&user)
            .json(json!({ "code": code(&user), "anyway": anyway }))
            .await
    };
    start(false).await.assert_invalid(&["lost"]);
    assert!(!trader_now().await?.buying);
    start(true).await.assert_valid(&[]);
    assert!(trader_now().await?.buying);
    app.delete("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "hand_over": true }))
        .await
        .assert_valid(&[]);

    let mut trader = trader_now().await?;
    update!(trader { rules: Some(rules()) }).await?;
    app.travel(1.minutes());
    start(false).await.assert_valid(&[]);
    assert!(trader_now().await?.buying);
    app.travel(1.minutes());
    save(&app, &user, &churn(), Some(&code(&user)))
        .await
        .assert_invalid(&["lost"]);
    assert_eq!(trader_now().await?.rules_now().await?, rules());

    // Safer changes and stopping never wait for a test.
    let safer = Rules {
        stop_loss: 5,
        ..rules()
    };
    save(&app, &user, &safer, None).await.assert_valid(&[]);
    app.delete("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "hand_over": false }))
        .await
        .assert_valid(&[]);
    assert!(!trader_now().await?.buying && exchange.sides().iter().all(|side| side == "buy"));
    Ok(())
}

#[laravel::test]
async fn a_wrong_code_after_the_warning_changes_nothing_and_the_next_one_saves(
    app: Application,
) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    let press = async |code: &str, anyway: bool| {
        app.put("/settings/trading")
            .acting_as(&user)
            .json(json!({ "rules": churn(), "code": code, "anyway": anyway }))
            .await
    };
    // Both things that are missing are asked for at once, with the settings in use beside the new ones.
    let both = press("", false).await;
    both.assert_invalid(&["lost", "code"]);
    let lost = both.json()["errors"]["lost"][0].as_str().unwrap().to_owned();
    assert!(lost.contains("The settings you use now"), "{lost}");
    // The warning comes first, so it doesn't use up the code.
    let right = code(&user);
    let warned = press(&right, false).await;
    warned.assert_invalid(&["lost"]);
    assert!(warned.json()["errors"]["code"].is_null());
    press("wrong", true).await.assert_invalid(&["code"]);
    assert!(trader_now().await?.waiting().is_none());
    press(&right, true).await.assert_valid(&[]);
    assert_eq!(
        trader_now().await?.waiting().map(|(rules, _)| rules.clone()),
        Some(churn())
    );
    Ok(())
}

#[laravel::test]
async fn a_bot_follows_its_strategy_and_says_its_test_is_old(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let rules = eager().await?;
    app.post("/settings/strategies/1/copy").acting_as(&user).await;
    app.post("/settings/bots")
        .acting_as(&user)
        .json(json!({ "name": "Copy", "strategy": 2, "pounds": 200, "rules": rules }))
        .await
        .assert_valid(&[]);
    let page = async || {
        app.get("/settings/trading")
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
    };
    page().await.component("Trading").equals("bots.0.changed", false);
    app.get("/settings/strategies")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("bots.2.0", "Copy")
        .equals("most", Strategy::MOST);

    let careful = Rules {
        stop_loss: 3,
        ..rules.clone()
    };
    app.put("/settings/strategies/2")
        .acting_as(&user)
        .json(json!({ "rules": careful }))
        .await
        .assert_valid(&[]);
    page().await.equals("bots.0.changed", true);
    let strategy = strategies().await?.remove(1);
    assert_eq!(bot().await?.rules_with(&strategy).stop_loss, 3);

    app.put("/settings/trading")
        .acting_as(&user)
        .json(json!({ "rules": rules, "strategy": 1 }))
        .await;
    app.delete("/settings/strategies/2")
        .acting_as(&user)
        .await
        .assert_invalid(&["strategy"]);
    Ok(())
}

#[laravel::test]
async fn a_bot_stops_at_its_loss_limit_and_a_paused_one_still_sells(app: Application) -> laravel::Result<()> {
    let exchange = exchange(&app);
    let user = owner().await?;
    let rules = Rules {
        max_loss: 1,
        ..eager().await?
    };
    new_bot(&app, &user, "Short leash", &rules).await.assert_valid(&[]);
    check_bots(&app).await?;
    let url = format!("/settings/bots/{}", bot().await?.id);
    let pause = async |buying: bool| app.put(&url).acting_as(&user).json(json!({ "buying": buying })).await;
    pause(false).await.assert_valid(&[]);
    exchange.price(30_000);
    check_bots(&app).await?;
    assert_eq!(BotPosition::query().count().await?, 0);

    pause(true).await.assert_valid(&[]);
    check_bots(&app).await?;
    let stopped = bot().await?;
    assert!(!stopped.buying && stopped.lost_out);
    pause(true).await.assert_invalid(&["bot"]);
    Ok(())
}

#[laravel::test]
async fn the_trading_page_shows_what_each_trade_paid_and_is_worth(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let user = owner().await?;
    let look = async || {
        app.get("/settings/trading")
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .prop("real.0.holding.0")
            .unwrap()
            .clone()
    };
    let bought = Position::query().first().await?.unwrap();
    let pounds = |amount: i64| amount as f64 / SCALE as f64;
    let seen = look().await;
    assert_eq!(
        (&seen["name"], &seen["paid"]),
        (&json!("Bitcoin"), &json!(pounds(bought.paid)))
    );
    // Nothing has moved, so it is only down by the fee and the gap between prices.
    let worth = seen["worth"].as_f64().unwrap();
    assert!(worth < pounds(bought.paid) && worth > 9.5, "{seen}");

    exchange.price(44_000);
    app.travel(1.minutes());
    let later = look().await;
    assert!(
        close(times(bought.units, 44_000 * SCALE), later["worth"].as_f64().unwrap()),
        "{later}"
    );
    assert_eq!(later["paid"], seen["paid"]);
    assert_eq!(exchange.sides(), ["buy"], "looking never trades");
    Ok(())
}

#[laravel::test]
async fn the_bots_page_leads_to_the_trading_page(app: Application) -> laravel::Result<()> {
    let user = owner().await?;
    app.get("/settings/bots")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/trading");
    Ok(())
}

#[laravel::test]
async fn only_full_access_people_can_run_bots(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let viewer = User::factory().create().await?;
    app.get("/settings/trading")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canChange", false);
    new_bot(&app, &viewer, "Mine", &rules()).await.assert_forbidden();
    Ok(())
}

// The protection check.

#[laravel::test]
async fn shows_what_one_buy_could_lose_or_make_without_a_kraken_key(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let seen = async |rules: &Rules| {
        app.post("/settings/protection")
            .acting_as(&user)
            .json(json!({ "rules": rules }))
            .await
            .assert_ok()
            .json()
    };
    let mut target = Rules {
        take_profit: Some(10),
        ..rules()
    };
    let plan = &seen(&target).await["plans"][0];
    // £10 at £40,400: 8% down costs 95p and 10% up makes 83p, with both fees.
    assert_eq!(
        (&plan["loss"]["amount"], &plan["profit"]["amount"]),
        (&json!("£0.95"), &json!("£0.83"))
    );
    assert!(plan["loss"]["at"].as_str().unwrap().starts_with("£37,168"));
    assert!(plan["profit"]["at"].as_str().unwrap().starts_with("£44,440"));

    // A closer trailing stop sells first.
    target.trail = Some(5);
    assert!(
        seen(&target).await["plans"][0]["loss"]["at"]
            .as_str()
            .unwrap()
            .starts_with("£38,380")
    );
    (target.trail, target.take_profit) = (None, None);
    assert_eq!(seen(&target).await["takesGains"], false);
    Ok(())
}

#[laravel::test]
async fn the_assistant_suggests_protection_but_saves_nothing(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let change = |setting, to, why: &str| protection::Change {
        setting,
        to,
        why: why.into(),
    };
    let _fake = Protection::fake().reply(Look {
        summary: "Nothing takes a gain yet.".into(),
        changes: vec![
            change(Setting::TakeProfit, Some(15), "So a rise isn't given back."),
            // Too small to cover the fees, out of range, and never allowed to be off.
            change(Setting::TakeProfit, Some(1), "Quick wins."),
            change(Setting::StopLoss, Some(90), "Room to breathe."),
            change(Setting::MaxLoss, None, "No limit."),
        ],
    });
    let bare = Rules { trail: None, ..rules() };
    let advice = app
        .post("/settings/protection/advice")
        .acting_as(&user)
        .json(json!({ "rules": bare }))
        .await
        .assert_ok()
        .json();
    assert_eq!(advice["rules"]["take_profit"], 15);
    assert_eq!(advice["rules"]["stop_loss"], 8);
    assert_eq!(
        advice["reasons"],
        json!({ "take_profit": "So a rise isn't given back." })
    );
    assert!(trader_now().await?.rules.is_none());

    let viewer = User::factory().create().await?;
    app.post("/settings/protection/advice")
        .acting_as(&viewer)
        .json(json!({ "rules": bare }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn real_money_needs_a_way_to_take_a_gain(app: Application) -> laravel::Result<()> {
    let _exchange = exchange(&app);
    let user = owner().await?;
    let bare = Rules { trail: None, ..rules() };
    save(&app, &user, &bare, None).await.assert_valid(&[]);
    let start = async || {
        app.post("/automatic-trading")
            .acting_as(&user)
            .json(json!({ "code": code(&user) }))
            .await
    };
    start().await.assert_invalid(&["rules.take_profit"]);
    assert!(!trader_now().await?.buying);

    save(&app, &user, &rules(), None).await.assert_valid(&[]);
    start().await.assert_valid(&[]);
    app.travel(1.minutes());
    // Taking it away again is riskier, so it is refused even with a code.
    save(&app, &user, &bare, Some(&code(&user)))
        .await
        .assert_invalid(&["rules.take_profit"]);
    Ok(())
}

// Stop-losses waiting on Kraken for the coins it bought.

/// The prices waiting on Kraken now, in whole units of the currency, stop-loss first.
fn waiting_at(exchange: &Exchange) -> Vec<i64> {
    exchange.with(|kraken| kraken.open_rests().iter().map(|one| one.price / SCALE).collect())
}

#[laravel::test]
async fn every_coin_it_buys_gets_a_stop_loss_on_kraken_at_once(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    // 8% below £40,400. The trailing stop, 15% below the best price, is further away.
    assert_eq!(waiting_at(&exchange), [37_168]);
    let bought = Position::query().first().await?.unwrap();
    assert_eq!(exchange.with(|kraken| kraken.guarded(false)), bought.units);
    let user = owner().await?;
    let page = app.get("/settings/trading").acting_as(&user).await.assert_inertia();
    let guard = &page.prop("real.0.guards").unwrap()[0];
    assert!(guard["stop"].as_str().unwrap().starts_with("£37,168"), "{guard}");
    assert_eq!((&guard["take"], &guard["cancelled"]), (&Value::Null, &json!(false)));

    // It is left alone while nothing changes.
    let before = exchange.with(|kraken| kraken.rests.len());
    for _ in 0..3 {
        check_later(&app).await?;
    }
    assert_eq!(exchange.with(|kraken| kraken.rests.len()), before);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_crash_while_this_server_is_down_still_sells(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    // Nothing here runs for two hours. The price falls and comes back.
    exchange.price(37_000);
    exchange.with(Kraken::trigger);
    exchange.price(40_400);
    app.travel(2.hours());
    assert!(units().await? > 0, "it doesn't know yet");

    trader::tick().await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(units().await?, 0);
    let sale = TraderOrder::query()
        .filter(TraderOrder::side.eq("sell"))
        .first()
        .await?
        .unwrap();
    assert!(sale.by_kraken && !sale.seen && sale.why.contains("stop-loss was waiting on Kraken"));
    let bought = TraderOrder::query().first().await?.unwrap();
    assert_eq!(trader_now().await?.made, sale.pounds - bought.pounds);
    // The person is asked to check it, like any other automatic sale.
    let user = owner().await?;
    let home = app.get("/").acting_as(&user).await.assert_inertia();
    assert_eq!(
        home.prop("automatic").unwrap()["unchecked"].as_array().unwrap().len(),
        2
    );
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn a_take_profit_waits_beside_it_and_only_one_sells(app: Application) -> laravel::Result<()> {
    let target = Rules {
        take_profit: Some(10),
        ..rules()
    };
    let exchange = started(&app, target).await?;
    trader::tick().await?;
    assert_eq!(waiting_at(&exchange), [37_168, 44_440]);

    exchange.price(45_000);
    exchange.with(Kraken::trigger);
    exchange.price(30_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    let sale = TraderOrder::query()
        .filter(TraderOrder::side.eq("sell"))
        .first()
        .await?
        .unwrap();
    assert!(sale.why.contains("take-profit"));
    assert!(trader_now().await?.made > 0);
    assert_books_match(&exchange).await
}

/// Below its average, so it sells, but well above its stop-loss.
const BELOW_AVERAGE: i64 = 39_000;

#[laravel::test]
async fn cancels_the_one_on_kraken_before_it_sells_for_another_reason(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.price(BELOW_AVERAGE);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(waiting_at(&exchange), Vec::<i64>::new());
    let sale = TraderOrder::query()
        .filter(TraderOrder::side.eq("sell"))
        .first()
        .await?
        .unwrap();
    assert!(!sale.by_kraken && sale.why.contains("average"));
    // The price keeps falling, and nothing is left that could take the owner's coins.
    exchange.price(20_000);
    check_later(&app).await?;
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn what_is_left_of_a_part_filled_sale_is_protected_again(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.price(BELOW_AVERAGE);
    exchange.fault(Fault::Partial(40));
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    let left = units().await?;
    assert!(left > 0);
    assert_eq!(exchange.with(|kraken| kraken.guarded(false)), left);
    assert_books_match(&exchange).await?;
    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn none_is_placed_while_a_sale_may_still_be_on_its_way(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.price(BELOW_AVERAGE);
    exchange.fault(Fault::TradeNeverArrives);
    check_later(&app).await?;
    // The first is cancelled, and nobody knows yet whether the sale got there. Both together could sell twice.
    assert_eq!((exchange.sides().len(), waiting_at(&exchange).len()), (1, 0));
    exchange.fault(Fault::None);
    check_later(&app).await?;
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn never_sells_while_kraken_may_still_have_the_other_one(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(|kraken| kraken.cancel = Cancel::NeverArrives);
    exchange.price(BELOW_AVERAGE);
    for _ in 0..2 {
        check_later(&app).await?;
        assert_eq!(exchange.sides(), ["buy"]);
        assert!(
            trader_now()
                .await?
                .problem
                .unwrap()
                .contains("hasn't said whether its stop-loss")
        );
    }
    // It still protects the coins meanwhile.
    assert_eq!(waiting_at(&exchange), [37_168]);

    exchange.with(|kraken| kraken.cancel = Cancel::Works);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn only_the_stop_loss_waits_there_when_it_takes_two_triggers(app: Application) -> laravel::Result<()> {
    let two = Rules {
        take_profit: Some(10),
        sell_needs: Some(2),
        ..rules()
    };
    let exchange = started(&app, two).await?;
    trader::tick().await?;
    assert_eq!(waiting_at(&exchange), [37_168]);
    for price in [BELOW_AVERAGE, 46_000, 60_000] {
        exchange.price(price);
        check_later(&app).await?;
        assert_eq!(exchange.sides(), ["buy"], "{price}");
        assert_eq!(waiting_at(&exchange), [37_168], "{price}");
    }
    // Up 24% and down 16% from its best.
    exchange.price(50_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn puts_one_back_if_the_reason_to_sell_has_gone(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(|kraken| kraken.cancel = Cancel::NeverArrives);
    exchange.price(BELOW_AVERAGE);
    check_later(&app).await?;
    exchange.with(|kraken| kraken.cancel = Cancel::Works);
    exchange.price(40_400);
    check_later(&app).await?;
    assert_eq!((exchange.sides().len(), waiting_at(&exchange)), (1, vec![37_168]));
    assert_eq!(exchange.with(|kraken| kraken.rests.len()), 2, "the first was cancelled");
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn one_that_sells_as_it_is_being_cancelled_is_the_only_sale(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.with(|kraken| kraken.cancel = Cancel::TooLate);
    exchange.price(BELOW_AVERAGE);
    for _ in 0..3 {
        check_later(&app).await?;
    }
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_eq!(units().await?, 0);
    assert!(trader_now().await?.halted.is_none());
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn two_checks_at_once_never_sell_twice(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    exchange.price(BELOW_AVERAGE);
    app.travel(5.minutes());
    let (one, two, three) = laravel::task::join!(trader::tick(), trader::tick(), trader::tick());
    let _ = (one, two, three);
    check_later(&app).await?;
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), OWN);
    assert_eq!(waiting_at(&exchange), Vec::<i64>::new());
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn follows_the_price_up_and_never_down(app: Application) -> laravel::Result<()> {
    let exchange = started(
        &app,
        Rules {
            trail: Some(5),
            ..rules()
        },
    )
    .await?;
    trader::tick().await?;
    // 5% below the best price is closer than the 8% stop-loss.
    assert_eq!(waiting_at(&exchange), [38_380]);
    exchange.price(43_000);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), [40_850]);
    // Too small a step to be worth moving, and then a fall.
    for price in [43_050, 42_000] {
        exchange.price(price);
        check_later(&app).await?;
        assert_eq!(waiting_at(&exchange), [40_850]);
    }
    assert_eq!(
        exchange.with(|kraken| kraken.rests.len()),
        1,
        "it was moved, not replaced"
    );

    // If it can't be moved, the old one still stands and it tries again.
    exchange.fault(Fault::NeverArrives);
    exchange.price(45_000);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), [40_850]);
    assert!(trader_now().await?.problem.unwrap().contains("couldn't be moved"));
    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), [42_750]);
    assert_eq!(trader_now().await?.problem, None);
    Ok(())
}

#[laravel::test]
async fn new_settings_reach_the_one_on_kraken(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let user = owner().await?;
    let mut tighter = Rules {
        stop_loss: 5,
        ..rules()
    };
    save(&app, &user, &tighter, None).await.assert_valid(&[]);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), [38_380]);

    // A take-profit makes it a pair, which has to be placed afresh.
    tighter.take_profit = Some(20);
    save(&app, &user, &tighter, None).await.assert_valid(&[]);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), [38_380, 48_480]);
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn one_a_person_cancels_is_not_put_back_but_the_coins_are_still_watched(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let id = exchange.with(|kraken| kraken.rests[0].id.clone());
    exchange.with(|kraken| kraken.close_rest(&id));
    for _ in 0..3 {
        check_later(&app).await?;
    }
    assert_eq!(waiting_at(&exchange), Vec::<i64>::new());
    let user = owner().await?;
    let page = app.get("/settings/trading").acting_as(&user).await.assert_inertia();
    assert_eq!(page.prop("real.0.guards").unwrap()[0]["cancelled"], true);

    exchange.price(37_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn leaving_the_coins_to_a_person_cancels_it_however_long_that_takes(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let user = owner().await?;
    exchange.with(|kraken| kraken.cancel = Cancel::NeverArrives);
    app.delete("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "hand_over": true }))
        .await
        .assert_valid(&[]);
    assert_eq!(units().await?, 0);
    check_later(&app).await?;
    let page = app.get("/settings/trading").acting_as(&user).await.assert_inertia();
    assert_eq!(page.prop("real.0.guards").unwrap()[0]["leaving"], true);

    exchange.with(|kraken| kraken.cancel = Cancel::Works);
    check_later(&app).await?;
    assert_eq!(waiting_at(&exchange), Vec::<i64>::new());
    exchange.price(20_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy"], "the coins are the person's now");
    assert!(!trader::is_busy().await?);
    Ok(())
}

#[laravel::test]
async fn one_whose_answer_is_lost_is_looked_up_and_never_placed_twice(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    exchange.fault(Fault::LostReply);
    trader::tick().await?;
    check_later(&app).await?;
    assert_eq!(exchange.with(|kraken| kraken.rests.len()), 1);

    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert_eq!(exchange.with(|kraken| kraken.rests.len()), 1);
    assert_eq!(waiting_at(&exchange), [37_168]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn the_owner_selling_their_own_coins_leaves_its_ones_alone(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let bought = units().await?;
    // Kraken only lets them sell what isn't held for the stop-loss.
    exchange.with(|kraken| kraken.bitcoin -= kraken.sellable(false));
    check_later(&app).await?;
    assert_eq!(units().await?, bought);
    exchange.price(BELOW_AVERAGE);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(exchange.with(|kraken| kraken.bitcoin), 0);
    Ok(())
}

#[laravel::test]
async fn one_can_still_sell_while_everything_else_is_halted(app: Application) -> laravel::Result<()> {
    let exchange = holding(&app).await?;
    let mut trader = trader_now().await?;
    update!(trader {
        halted: Some("Kraken has no final answer for the last order")
    })
    .await?;
    exchange.price(37_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert_eq!(units().await?, 0);
    trader::clear().await?;
    assert_books_match(&exchange).await
}

// Several live bots.

fn ether() -> Rules {
    Rules {
        coins: vec!["ETH".into()],
        ..rules()
    }
}

async fn add_live(app: &Application, user: &User, name: &str, rules: &Rules) -> laravel::testing::TestResponse {
    app.post("/settings/live-bots")
        .acting_as(user)
        .json(json!({ "name": name, "strategy": 1, "rules": rules }))
        .await
}

/// The first bot trades Bitcoin and the second Ether. Both are on.
async fn two_bots(app: &Application, first: Rules, second: Rules) -> laravel::Result<(Exchange, User)> {
    let exchange = started(app, first).await?;
    let user = owner().await?;
    add_live(app, &user, "Second", &second).await.assert_valid(&[]);
    let mut bot = live(2).await?;
    // The strategy says when to trade, so tests that need other signals put them in here.
    update!(bot { rules: Some(second) }).await?;
    trader::check_ready(2).await?;
    trader::start(2).await?;
    Ok((exchange, user))
}

async fn live(id: i64) -> laravel::Result<Trader> {
    Trader::find_or_fail(id).await
}

async fn together(pounds: i64) -> laravel::Result<()> {
    let mut limit = LiveLimit::current().await?;
    update!(limit { max_loss: Some(pounds) }).await
}

/// The coins of everything open, with the bot that has it.
async fn open_trades() -> laravel::Result<Vec<(i64, String)>> {
    let all = Position::query().order_by(Position::id).get().await?;
    Ok(all.into_iter().map(|one| (one.trader_id, one.coin)).collect())
}

#[laravel::test]
async fn a_new_live_bot_starts_switched_off_with_coins_of_its_own(app: Application) -> laravel::Result<()> {
    let exchange = started(&app, rules()).await?;
    let user = owner().await?;
    add_live(&app, &user, "Same coin", &rules())
        .await
        .assert_invalid(&["rules.coins"]);
    add_live(&app, &user, "First bot", &ether())
        .await
        .assert_invalid(&["name"]);
    let viewer = User::factory().create().await?;
    add_live(&app, &viewer, "Theirs", &ether()).await.assert_forbidden();
    assert_eq!(
        LiveLimit::current().await?.now(),
        None,
        "one bot has only its own limit"
    );

    add_live(&app, &user, "Second", &ether()).await.assert_valid(&[]);
    assert!(!live(2).await?.buying);
    assert_eq!(LiveLimit::current().await?.now(), Some(rules().max_loss));
    for _ in 0..3 {
        check_later(&app).await?;
    }
    assert_eq!(open_trades().await?, [(1, "XBT".into())], "the second one isn't on");

    // Neither can take the other's coin later, and the page says whose it is.
    let both = Rules {
        coins: vec!["ETH".into(), "XBT".into()],
        ..rules()
    };
    for bot in [1, 2] {
        app.put("/settings/trading")
            .acting_as(&user)
            .json(json!({ "bot": bot, "rules": both, "code": code(&user) }))
            .await
            .assert_invalid(&["rules.coins"]);
    }
    let mut second = live(2).await?;
    update!(second { rules: Some(ether()) }).await?;
    app.post("/automatic-trading")
        .acting_as(&user)
        .json(json!({ "bot": 2, "anyway": true }))
        .await
        .assert_invalid(&["code"]);
    assert!(!live(2).await?.buying);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn each_bot_buys_its_own_coin_in_turn_with_its_own_stop_loss(app: Application) -> laravel::Result<()> {
    let second = Rules {
        stop_loss: 3,
        ..ether()
    };
    let (exchange, user) = two_bots(&app, rules(), second).await?;
    trader::tick().await?;
    assert_eq!(open_trades().await?, [(1, "XBT".into())], "one buy a check");
    check_later(&app).await?;
    assert_eq!(open_trades().await?, [(1, "XBT".into()), (2, "ETH".into())]);
    assert_eq!(waiting_at(&exchange), [40_400 * 92 / 100, 1_959]);

    // Ether falls past the second one's stop-loss. The first one's trade isn't touched.
    exchange.with(|kraken| kraken.ether_price = 1_950);
    check_later(&app).await?;
    assert_eq!(open_trades().await?, [(1, "XBT".into())]);
    assert_eq!(live(1).await?.made, 0);
    assert!(live(2).await?.made < 0);
    let sold = TraderOrder::query()
        .order_by(TraderOrder::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!((sold.trader_id, &*sold.coin), (2, "ETH"));

    for (url, bot, coin) in [("/settings/live-bots/1", 1, "XBT"), ("/settings/live-bots/2", 2, "ETH")] {
        app.get(url)
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("bot", bot)
            .equals("rules.coins.0", coin)
            .has_count("bots", 2);
    }
    app.get("/settings/trading")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Trading")
        .equals("real.0.trades.0.coin", "XBT")
        .equals("real.1.trades.0.coin", "ETH")
        .equals("real.0.holding.0.code", "XBT")
        .has_count("real.0.guards", 1)
        .has_count("real.1.holding", 0);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn the_servers_limit_is_for_all_the_bots_together(app: Application) -> laravel::Result<()> {
    let big = |rules: Rules| Rules {
        biggest_buy: 150,
        most_a_day: 150,
        most_in_coins: 100,
        most_in_one: 100,
        max_loss: 1_000,
        ..rules
    };
    let (exchange, _) = two_bots(&app, big(rules()), big(ether())).await?;
    for _ in 0..4 {
        check_later(&app).await?;
    }
    assert_eq!(open_trades().await?.len(), 2);
    let paid: Vec<i64> = Position::query()
        .order_by(Position::id)
        .get()
        .await?
        .iter()
        .map(|one| one.paid)
        .collect();
    assert!(paid[0] > 140 * SCALE && paid[1] <= 60 * SCALE, "{paid:?}");
    assert!(paid.iter().sum::<i64>() <= 200 * SCALE, "{paid:?}");
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn losing_too_much_together_stops_every_bot(app: Application) -> laravel::Result<()> {
    let loose = |rules: Rules| Rules {
        stop_loss: 50,
        below_average: None,
        trail: None,
        max_loss: 5,
        ..rules
    };
    let (exchange, user) = two_bots(&app, loose(rules()), loose(ether())).await?;
    together(3).await?;
    trader::tick().await?;
    check_later(&app).await?;
    assert_eq!(open_trades().await?.len(), 2);
    // Each loses about £2 of its £5. Together that is more than £3.
    exchange.with(|kraken| (kraken.price, kraken.ether_price) = (32_500, 1_625));
    check_later(&app).await?;
    let (one, two) = (live(1).await?, live(2).await?);
    assert_eq!((one.buying, two.buying), (false, false));
    assert_eq!((one.lost_out, two.lost_out), (false, false), "neither reached its own");
    assert!(LiveLimit::current().await?.lost_out);
    assert_eq!(open_trades().await?.len(), 2, "it stops buying, not holding");
    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("automatic.lostOut", true)
        .equals("automatic.on", false);
    Ok(())
}

#[laravel::test]
async fn deleting_a_bot_keeps_what_it_lost(app: Application) -> laravel::Result<()> {
    let (exchange, user) = two_bots(&app, rules(), ether()).await?;
    trader::tick().await?;
    check_later(&app).await?;
    let delete = async |bot: i64| app.delete(format!("/settings/live-bots/{bot}")).acting_as(&user).await;
    delete(2).await.assert_invalid(&["bot"]);
    trader::stop(Some(2), false).await?;
    delete(2).await.assert_invalid(&["bot"]);
    exchange.with(|kraken| kraken.ether_price = 1_800);
    check_later(&app).await?;
    let lost = live(2).await?.made;
    assert!(lost < 0);
    delete(2).await.assert_valid(&[]);
    delete(1).await.assert_invalid(&["bot"]);

    assert_eq!(LiveLimit::made().await?, lost);
    app.get("/settings/live-bots/2")
        .acting_as(&user)
        .await
        .assert_not_found();
    // Its name and its coin are free again.
    add_live(&app, &user, "Second", &ether()).await.assert_valid(&[]);
    assert!(live(1).await?.buying);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn one_can_be_stopped_alone_or_all_of_them_at_once(app: Application) -> laravel::Result<()> {
    let (exchange, user) = two_bots(&app, rules(), ether()).await?;
    trader::tick().await?;
    check_later(&app).await?;
    let stop = async |body: Value| {
        app.delete("/automatic-trading")
            .acting_as(&user)
            .json(body)
            .await
            .assert_valid(&[]);
    };
    stop(json!({ "bot": 2, "hand_over": true })).await;
    assert_eq!(open_trades().await?, [(1, "XBT".into())]);
    assert_eq!((live(1).await?.buying, live(2).await?.buying), (true, false));
    assert_eq!(
        exchange.with(|kraken| kraken.open_rests().len()),
        1,
        "only the Ether one is cancelled"
    );

    trader::start(2).await?;
    stop(json!({ "hand_over": false })).await;
    assert_eq!((live(1).await?.buying, live(2).await?.buying), (false, false));
    assert_eq!(open_trades().await?, [(1, "XBT".into())], "still looked after");
    Ok(())
}

#[laravel::test]
async fn an_unclear_order_halts_every_bot(app: Application) -> laravel::Result<()> {
    let (exchange, user) = two_bots(&app, rules(), ether()).await?;
    exchange.fault(Fault::NeverArrives);
    let _ = trader::tick().await;
    for _ in 0..3 {
        let _ = check_later(&app).await;
    }
    assert!(live(1).await?.halted.is_some() && live(2).await?.halted.is_some());
    add_live(
        &app,
        &user,
        "Third",
        &Rules {
            coins: vec!["XBT".into()],
            ..rules()
        },
    )
    .await
    .assert_invalid(&["name"]);
    exchange.fault(Fault::None);
    check_later(&app).await?;
    assert!(exchange.sides().is_empty(), "nothing goes until a person has looked");
    trader::clear().await?;
    for id in [1, 2] {
        let bot = live(id).await?;
        assert_eq!((bot.buying, bot.halted), (false, None));
    }
    Ok(())
}

#[laravel::test]
async fn one_bot_that_cannot_be_looked_at_never_holds_up_anothers_sale(app: Application) -> laravel::Result<()> {
    let (exchange, _) = two_bots(&app, rules(), ether()).await?;
    trader::tick().await?;
    // Kraken has stopped listing this one's market.
    create!(Position {
        trader_id: 2,
        coin: "GONE",
        currency: "GBP",
        units: 1,
        price: SCALE,
        peak: SCALE,
        paid: 1,
        held: 0,
        opened_at: 0,
    })
    .await?;
    // Cancelled by hand, so only this website's own check can sell.
    exchange.with(Kraken::cancel_by_hand);
    check_later(&app).await?;
    exchange.price(36_000);
    check_later(&app).await?;
    assert_eq!(exchange.sides(), ["buy", "sell"]);
    assert!(live(2).await?.problem.unwrap().contains("GONE"));
    assert_eq!(live(1).await?.problem, None);
    Ok(())
}

#[laravel::test]
async fn checks_at_the_same_time_make_one_buy_between_them(app: Application) -> laravel::Result<()> {
    let (exchange, _) = two_bots(&app, rules(), ether()).await?;
    let _ = laravel::task::join!(trader::tick(), trader::tick(), trader::tick());
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

/// The assistant lets the first bot buy in one check and can't be reached in the other, so that one turns to the second
/// bot. By then the first has bought, and the figures it was going to buy with are old.
#[laravel::test]
async fn an_overlapping_check_never_buys_with_money_another_bot_just_spent(app: Application) -> laravel::Result<()> {
    let asks = Rules {
        second_look: true,
        ..rules()
    };
    let (exchange, _) = two_bots(&app, asks, ether()).await?;
    let _fake = SecondLook::fake()
        .reply(Opinion {
            go_ahead: true,
            note: "A quiet day.".into(),
        })
        .prevent_stray_prompts();
    let _ = laravel::task::join!(trader::tick(), trader::tick());
    assert_eq!(exchange.sides(), ["buy"]);
    assert_books_match(&exchange).await
}

#[laravel::test]
async fn changing_a_shared_strategy_reaches_every_bot_with_one_code(app: Application) -> laravel::Result<()> {
    let first = Rules::cautious("GBP".into());
    let (_exchange, user) = two_bots(
        &app,
        first.clone(),
        Rules {
            biggest_buy: 7,
            coins: vec!["ETH".into()],
            ..first.clone()
        },
    )
    .await?;
    let change = async |rules: &Rules, code: Option<&str>| {
        app.put("/settings/trading")
            .acting_as(&user)
            .json(json!({ "rules": rules, "code": code, "strategy": 1, "anyway": true }))
            .await
    };
    let safer = Rules {
        stop_loss: 5,
        take_profit: Some(10),
        ..first.clone()
    };
    change(&safer, None).await.assert_valid(&[]);
    let other = live(2).await?.rules_now().await?;
    assert_eq!((other.stop_loss, other.biggest_buy, &*other.coins[0]), (5, 7, "ETH"));

    let riskier = Rules {
        stop_loss: 20,
        ..safer.clone()
    };
    change(&riskier, None).await.assert_invalid(&["code"]);
    // One of them being off makes no difference while the other is on.
    trader::stop(Some(1), false).await?;
    change(&riskier, None).await.assert_invalid(&["code"]);
    assert!(live(1).await?.waiting().is_none() && live(2).await?.waiting().is_none());
    change(&riskier, Some(&code(&user))).await.assert_valid(&[]);
    for id in [1, 2] {
        let bot = live(id).await?;
        assert_eq!(bot.rules_now().await?.stop_loss, 5);
        assert_eq!(bot.waiting().unwrap().0.stop_loss, 20);
    }

    // Cancelling it for one leaves the other as it was, so that one no longer follows the strategy.
    app.delete("/settings/trading/waiting?bot=2").acting_as(&user).await;
    let (one, two) = (live(1).await?, live(2).await?);
    assert_eq!((two.strategy_id, two.waiting().is_none()), (None, true));
    assert_eq!((one.strategy_id, one.waiting().is_some()), (Some(1), true));
    app.travel(1.days());
    assert_eq!(live(1).await?.rules_now().await?.stop_loss, 20);
    assert_eq!(live(2).await?.rules_now().await?.stop_loss, 5);
    assert_eq!(strategies().await?[0].signals, riskier.signals());
    Ok(())
}

#[laravel::test]
async fn changing_a_strategy_reaches_only_the_bots_that_follow_it(app: Application) -> laravel::Result<()> {
    let _exchange = started(&app, rules()).await?;
    let user = owner().await?;
    app.post("/settings/strategies")
        .acting_as(&user)
        .json(json!({ "name": "Other", "rules": Rules { stop_loss: 6, ..rules() } }))
        .await
        .assert_valid(&[]);
    app.post("/settings/live-bots")
        .acting_as(&user)
        .json(json!({ "name": "Second", "strategy": 2, "rules": ether() }))
        .await
        .assert_valid(&[]);
    assert_eq!(
        live(2).await?.rules_now().await?.stop_loss,
        6,
        "the strategy says when to sell"
    );
    app.put("/settings/strategies/2")
        .acting_as(&user)
        .json(json!({ "rules": Rules { stop_loss: 40, ..rules() } }))
        .await
        .assert_valid(&[]);
    // It has never been switched on, so nothing waits.
    assert_eq!(
        live(2).await?.rules_now().await?,
        Rules {
            stop_loss: 40,
            ..ether()
        }
        .with_signals(
            &Rules {
                stop_loss: 40,
                ..rules()
            }
            .signals()
        )
    );
    assert_eq!(live(1).await?.rules_now().await?, rules());
    app.delete("/settings/strategies/2")
        .acting_as(&user)
        .await
        .assert_invalid(&["strategy"]);
    Ok(())
}

#[laravel::test]
async fn raising_what_they_may_lose_together_needs_a_code_and_a_day(app: Application) -> laravel::Result<()> {
    let (_exchange, user) = two_bots(&app, rules(), ether()).await?;
    let change = async |pounds: i64, code: Option<&str>| {
        app.put("/settings/live-limit")
            .acting_as(&user)
            .json(json!({ "max_loss": pounds, "code": code }))
            .await
    };
    let now = async || LiveLimit::current().await.map(|limit| limit.now());
    change(15, None).await.assert_valid(&[]);
    assert_eq!(now().await?, Some(15));
    change(50, None).await.assert_invalid(&["code"]);
    change(50, Some(&code(&user))).await.assert_valid(&[]);
    assert_eq!(now().await?, Some(15));
    app.travel(23.hours());
    // A smaller rise has had its code and its wait, but a bigger one hasn't.
    change(40, None).await.assert_valid(&[]);
    change(60, None).await.assert_invalid(&["code"]);
    app.travel(1.hours());
    assert_eq!(now().await?, Some(40));
    Ok(())
}

#[laravel::test]
async fn two_bots_stay_correct_through_random_failures(app: Application) -> laravel::Result<()> {
    let busy = |rules: Rules| Rules {
        wait_hours: 1,
        max_loss: 1_000,
        trail: Some(3),
        ..rules
    };
    let (exchange, _) = two_bots(&app, busy(rules()), busy(ether())).await?;
    together(1_000).await?;
    let mut seed = 11_u64;
    let mut random = |most: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % most
    };
    for step in 0..400 {
        exchange.fault(match random(8) {
            0 => Fault::LostReply,
            1 => Fault::NeverArrives,
            2 => Fault::Refused,
            3 => Fault::Partial(random(100) as i64),
            _ => Fault::None,
        });
        exchange.with(|kraken| {
            kraken.price = 40_400 - 200 * random(12) as i64;
            kraken.ether_price = 2_020 - 10 * random(12) as i64;
            kraken.cancel = match random(5) {
                0 => Cancel::NeverArrives,
                1 => Cancel::TooLate,
                _ => Cancel::Works,
            };
        });
        app.travel((300 + random(3_600) as i64).seconds());
        let before = exchange.sides().iter().filter(|side| *side == "buy").count();
        if random(4) == 0 {
            let _ = laravel::task::join!(trader::tick(), trader::tick());
        } else {
            let _ = trader::tick().await;
        }
        let after = exchange.sides().iter().filter(|side| *side == "buy").count();
        assert!(after - before <= 1, "step {step}: one buy a check");
        assert_eq!(
            live(1).await?.halted.is_some(),
            live(2).await?.halted.is_some(),
            "step {step}"
        );
        if live(1).await?.halted.is_some() {
            exchange.fault(Fault::None);
            trader::clear().await?;
            trader::start(1).await?;
            trader::start(2).await?;
        }

        let (bitcoin, all_ether) = exchange.with(|kraken| (kraken.bitcoin, kraken.ether));
        let (guarded, guarded_ether) = exchange.with(|kraken| (kraken.guarded(false), kraken.guarded(true)));
        assert!(bitcoin - guarded >= OWN && guarded_ether <= all_ether, "step {step}");
        let day = laravel::now().timestamp().as_second() - DAY;
        let orders = TraderOrder::query().filter(TraderOrder::sent_at.gt(day)).get().await?;
        for (id, coin) in [(1, "XBT"), (2, "ETH")] {
            let own: Vec<_> = orders.iter().filter(|one| one.trader_id == id).collect();
            assert!(own.iter().all(|one| one.coin == coin), "step {step}");
            let bought: i64 = own.iter().filter(|one| one.side == "buy").map(|one| one.pounds).sum();
            assert!(bought <= 20 * SCALE, "step {step}: bot {id} bought {bought} in a day");
        }
        let trades = open_trades().await?;
        assert!(
            trades.iter().all(|(id, coin)| (*id == 1) == (coin == "XBT")),
            "step {step}: {trades:?}"
        );
    }
    for id in [1, 2] {
        let sold = TraderOrder::query()
            .filter(TraderOrder::trader_id.eq(id) & TraderOrder::side.eq("sell") & TraderOrder::filled.gt(0))
            .count()
            .await?;
        assert!(sold > 3, "bot {id} sold {sold} times");
    }
    Ok(())
}
