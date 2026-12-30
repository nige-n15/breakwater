//! Kraken's private API. `place` is the only function that can place an order.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::Error;
use laravel::http::client;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};
use tokio::sync::Mutex;

use super::account::{ceil, scaled};
use super::kraken::field;
use super::{SCALE, pilot};
use crate::config::Live;

/// What a key needs to show the account.
const VIEW: [&str; 3] = ["query-funds", "query-open-trades", "query-closed-trades"];
/// Kraken must refuse an order that reaches it later than this.
const DEADLINE: i64 = 30;

#[derive(Clone, Debug)]
pub struct Ticket {
    pub client_id: String,
    /// Kraken's name for the market.
    pub pair: String,
    pub side: String,
    pub volume: i64,
    pub limit_price: i64,
    /// Pounds for one of the market's currency.
    pub rate: i64,
    /// Pounds already in trades that are open. They count towards the limit too.
    pub at_work: i64,
    pub sent_at: i64,
}

/// A sale that waits at Kraken until the price gets there. With two legs only one can sell: as one does, Kraken
/// reduces or cancels the other.
#[derive(Clone, Debug)]
pub struct Exit {
    /// Kraken's name for the market.
    pub pair: String,
    pub volume: i64,
    pub legs: Vec<Leg>,
    pub sent_at: i64,
}

#[derive(Clone, Debug)]
pub struct Leg {
    pub client_id: String,
    /// Kraken's name for it: `stop-loss` or `take-profit`.
    pub kind: &'static str,
    /// Once a trade happens at this price, it sells at the best price there is.
    pub price: i64,
}

/// Everything `place` can send.
#[derive(Clone, Copy, Debug)]
pub enum Instruction<'a> {
    /// Trade at once up to its limit price, or not at all.
    Now(&'a Ticket),
    /// Wait for a price, then sell.
    AtPrice(&'a Exit),
}

#[derive(Debug, PartialEq)]
pub enum Placed {
    /// Kraken has it, or may have it. Look it up; never send it again.
    Sent,
    /// Kraken definitely did not take it.
    Refused(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    /// Kraken lists no such order.
    Missing,
    /// Still open, and how much has traded so far.
    Working(i64),
    Done(Done),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done {
    pub filled: i64,
    pub cost: i64,
    pub fee: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Balance {
    /// Pounds not tied up in other orders.
    pub free_pounds: i64,
    pub bitcoin: i64,
}

/// The hard ceiling on real money, from the environment only.
pub fn limit() -> laravel::Result<i64> {
    match laravel::config().section::<Live>().max_gbp {
        Some(pounds @ 1..=1_000_000) => Ok(pounds * SCALE),
        _ => Err(Error::msg("LIVE_MAX_GBP is not set, so nothing can be bought")),
    }
}

/// Sends an order once. Whoever calls this must have saved it first.
pub async fn place(instruction: Instruction<'_>) -> laravel::Result<Placed> {
    let (endpoint, params) = match instruction {
        Instruction::Now(ticket) if breaks_limit(ticket)? => {
            return Ok(Placed::Refused("it would break the LIVE_MAX_GBP limit".into()));
        }
        Instruction::Now(ticket) => ("AddOrder", Params::Form(form(ticket)?)),
        Instruction::AtPrice(exit) => exit_request(exit)?,
    };

    // A timeout or a garbled answer says nothing about whether the order traded.
    let Ok(body) = call(endpoint, params).await else {
        return Ok(Placed::Sent);
    };
    Ok(match refusal(&body) {
        Some(why) => Placed::Refused(why),
        None => Placed::Sent,
    })
}

/// Asks Kraken to cancel an order that is waiting. Whatever this says, look the order up: it may have sold first.
pub async fn cancel(client_id: &str) -> laravel::Result<()> {
    read("CancelOrder", &format!("cl_ord_id={client_id}")).await?;

    Ok(())
}

/// Moves the price that sets off an order that is waiting. After an error the old price may still stand. Asking
/// again does no harm.
pub async fn move_price(client_id: &str, price: i64) -> laravel::Result<()> {
    let price = decimal(price);
    read("AmendOrder", &format!("cl_ord_id={client_id}&trigger_price={price}")).await?;

    Ok(())
}

/// Asks Kraken to check an order without trading it. Only a clear yes counts.
pub async fn rehearse(ticket: &Ticket) -> laravel::Result<()> {
    if breaks_limit(ticket)? {
        return Err(Error::msg("The order would break the LIVE_MAX_GBP limit"));
    }
    read("AddOrder", &format!("{}&validate=true", form(ticket)?)).await?;

    Ok(())
}

fn breaks_limit(ticket: &Ticket) -> laravel::Result<bool> {
    if ticket.side != "buy" {
        return Ok(false);
    }
    let cost = scaled(i128::from(ticket.volume) * i128::from(ticket.limit_price));
    let fee = ceil(i128::from(cost) * i128::from(pilot::settings()?.fee_bps), 10_000) as i64;
    let pounds = scaled(i128::from(cost + fee) * i128::from(ticket.rate));

    Ok(pounds + ticket.at_work > limit()?)
}

fn form(ticket: &Ticket) -> laravel::Result<String> {
    Ok(format!(
        "ordertype=limit&timeinforce=IOC&oflags=fciq&pair={}&type={}&volume={}&price={}&cl_ord_id={}&deadline={}",
        ticket.pair,
        ticket.side,
        decimal(ticket.volume),
        decimal(ticket.limit_price),
        ticket.client_id,
        deadline(ticket.sent_at)?.replace(':', "%3A"),
    ))
}

/// Always a sale, and never with borrowed money. The fee comes out of what it sells for, so no more coins go than
/// were agreed.
fn exit_request(exit: &Exit) -> laravel::Result<(&'static str, Params)> {
    let deadline = deadline(exit.sent_at)?;
    let order = |leg: &Leg| {
        json!({
            "ordertype": leg.kind, "type": "sell", "pair": exit.pair, "volume": decimal(exit.volume),
            "price": decimal(leg.price), "trigger": "last", "oflags": "fciq", "cl_ord_id": leg.client_id,
        })
    };

    match exit.legs.as_slice() {
        [leg] => {
            let mut order = order(leg);
            order["deadline"] = deadline.replace(':', "%3A").into();
            let form: Vec<String> = order
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, value)| format!("{name}={}", value.as_str().unwrap_or_default()))
                .collect();

            Ok(("AddOrder", Params::Form(form.join("&"))))
        }
        [one, two] => {
            let orders = [order(one), order(two)];
            let pair = json!({ "group_type": "oco", "orders": orders, "deadline": deadline });

            Ok(("AddGroup", Params::Json(pair)))
        }
        _ => Err(Error::msg("Kraken takes one of these, or a pair")),
    }
}

fn deadline(sent_at: i64) -> laravel::Result<String> {
    Ok(Timestamp::from_second(sent_at + DEADLINE)?
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string())
}

pub async fn find(client_id: &str) -> laravel::Result<Found> {
    let search = format!("cl_ord_id={client_id}");
    // Open first: an order only ever moves from open to closed, so it cannot slip between the two.
    for (endpoint, key) in [("OpenOrders", "open"), ("ClosedOrders", "closed")] {
        let result = read(endpoint, &search).await?;
        let orders = result[key]
            .as_object()
            .ok_or_else(|| Error::msg("Kraken sent no order list"))?;
        let Some(order) = orders.values().find(|order| order["cl_ord_id"] == client_id) else {
            continue;
        };
        return found(order);
    }

    Ok(Found::Missing)
}

/// The same for several orders. Most are still open, and Kraken lists all of those in one answer.
pub async fn find_all(client_ids: &[&str]) -> laravel::Result<HashMap<String, Found>> {
    let result = read("OpenOrders", "").await?;
    let open = result["open"]
        .as_object()
        .ok_or_else(|| Error::msg("Kraken sent no order list"))?;
    let mut all = HashMap::new();
    for &id in client_ids {
        let order = open.values().find(|order| order["cl_ord_id"] == id);
        let answer = match order {
            Some(order) => found(order)?,
            None => find(id).await?,
        };
        all.insert(id.to_owned(), answer);
    }

    Ok(all)
}

fn found(order: &Value) -> laravel::Result<Found> {
    let last = matches!(order["status"].as_str(), Some("closed" | "canceled" | "expired"));
    if !last {
        return Ok(Found::Working(field(&order["vol_exec"])?));
    }

    Ok(Found::Done(Done {
        filled: field(&order["vol_exec"])?,
        cost: field(&order["cost"])?,
        fee: field(&order["fee"])?,
    }))
}

pub async fn balance() -> laravel::Result<Balance> {
    let assets = read("BalanceEx", "").await?;
    // `.F` is the same asset while Kraken pays rewards on it. It can still be traded.
    let total = |names: [&str; 2], key: &str| -> laravel::Result<i64> {
        names
            .iter()
            .filter_map(|name| assets.get(*name))
            .map(|asset| held(&asset[key]))
            .sum()
    };
    let pounds = ["ZGBP", "GBP.F"];

    Ok(Balance {
        free_pounds: total(pounds, "balance")? - total(pounds, "hold_trade")?,
        bitcoin: total(["XXBT", "XBT.F"], "balance")?,
    })
}

/// Refuses a key that can do more than trade, or that works from any address.
pub async fn check_key() -> laravel::Result<()> {
    let key = read("GetApiKeyInfo", "").await?;
    check_permissions(
        &key,
        &[&VIEW[..], &["modify-trades"]].concat(),
        &["close-trades", "query-ledger"],
    )?;
    if ["valid_until", "query_to"]
        .iter()
        .any(|name| key[*name].as_str().is_some_and(|time| time != "0"))
    {
        return Err(Error::msg(
            "The Kraken key must not expire, or the fund could be left unable to sell",
        ));
    }
    if list(&key, "ip_allowlist").is_empty() {
        return Err(Error::msg("The Kraken key must be limited to this server's IP address"));
    }

    Ok(())
}

/// Accepts a key that can only look, or one that can also trade. Never one that can move money.
pub(super) async fn check_view_key() -> laravel::Result<()> {
    let key = read("GetApiKeyInfo", "").await?;

    check_permissions(&key, &VIEW, &["modify-trades", "close-trades", "query-ledger"])
}

fn check_permissions(key: &Value, needed: &[&str], harmless: &[&str]) -> laravel::Result<()> {
    let permissions = list(key, "permissions");
    if let Some(missing) = needed.iter().find(|name| !permissions.contains(name)) {
        return Err(Error::msg(format!("The Kraken key needs the {missing} permission")));
    }
    if let Some(extra) = permissions
        .iter()
        .find(|name| !needed.contains(name) && !harmless.contains(name))
    {
        return Err(Error::msg(format!(
            "The Kraken key must not have the {extra} permission. Make a new key without it"
        )));
    }

    Ok(())
}

fn list<'a>(key: &'a Value, name: &str) -> Vec<&'a str> {
    key[name]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// A short name for the key in use, so figures saved for one account never show for another.
/// `None` when no key is set.
pub fn key_name() -> Option<String> {
    let settings = laravel::config().section::<Live>().clone();
    filled(settings.secret)?;
    let hash = Sha256::digest(filled(settings.key)?);

    Some(hash.iter().take(6).map(|byte| format!("{byte:02x}")).collect())
}

pub(super) async fn read(endpoint: &str, params: &str) -> laravel::Result<Value> {
    let mut body = call(endpoint, Params::Form(params.to_owned())).await?;
    if let Some(why) = first_error(&body) {
        return Err(Error::msg(format!("Kraken refused {endpoint}: {why}")));
    }

    Ok(body["result"].take())
}

enum Params {
    Form(String),
    /// For orders inside a list, which a form has no agreed way to write.
    Json(Value),
}

async fn call(endpoint: &str, params: Params) -> laravel::Result<Value> {
    let settings = laravel::config().section::<Live>().clone();
    let (Some(key), Some(secret)) = (filled(settings.key), filled(settings.secret)) else {
        return Err(Error::msg("KRAKEN_KEY and KRAKEN_SECRET are not set"));
    };
    let path = format!("/0/private/{endpoint}");
    // Kraken refuses a nonce lower than the last one it saw, so requests must arrive in order.
    static TURN: Mutex<()> = Mutex::const_new(());
    let _turn = TURN.lock().await;
    let nonce = nonce();
    let (body, kind) = match params {
        Params::Form(form) => (format!("nonce={nonce}&{form}"), "application/x-www-form-urlencoded"),
        Params::Json(mut json) => {
            json["nonce"] = nonce.into();
            (json.to_string(), "application/json")
        }
    };
    let signature = sign(&path, nonce, &body, &secret)?;

    client::post(format!("https://api.kraken.com{path}"))
        .header("API-Key", &key)
        .header("API-Sign", &signature)
        .body(body, kind)
        .timeout(10.seconds())
        .ensure_successful()
        .await?
        .json()
        .context("Kraken sent an answer that could not be read")
}

fn filled(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn sign(path: &str, nonce: u64, body: &str, secret: &str) -> laravel::Result<String> {
    // The cause is dropped on purpose, so no part of the secret can reach a log.
    let secret = STANDARD
        .decode(secret)
        .map_err(|_| Error::msg("KRAKEN_SECRET is not a valid Kraken private key"))?;
    let mut mac =
        Hmac::<Sha512>::new_from_slice(&secret).map_err(|_| Error::msg("KRAKEN_SECRET has a wrong length"))?;
    mac.update(path.as_bytes());
    mac.update(&Sha256::digest(format!("{nonce}{body}")));

    Ok(STANDARD.encode(mac.finalize().into_bytes()))
}

/// Always larger than the last one, even when the clock stands still.
fn nonce() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = laravel::now().timestamp().as_microsecond().unsigned_abs();
    let next = |last: u64| now.max(last + 1);

    next(
        LAST.try_update(Ordering::SeqCst, Ordering::SeqCst, |last| Some(next(last)))
            .unwrap_or_default(),
    )
}

fn first_error(body: &Value) -> Option<String> {
    let Some(errors) = body["error"].as_array() else {
        return Some("no error list".into());
    };

    errors
        .iter()
        .map(|error| error.as_str().unwrap_or("unreadable"))
        // Kraken marks warnings with a W.
        .find(|error| !error.starts_with('W'))
        .map(str::to_owned)
}

/// Why Kraken certainly did not take the order. Any doubt is `None`, so the order is looked up.
fn refusal(body: &Value) -> Option<String> {
    const CERTAIN: [&str; 7] = [
        "EService:Market in",
        "EOrder:",
        "EAPI:",
        "EAuth:",
        "EGeneral:Invalid arguments",
        "EGeneral:Permission denied",
        "EGeneral:Temporary lockout",
    ];

    first_error(body).filter(|error| CERTAIN.iter().any(|start| error.starts_with(start)))
}

/// Balances have more decimals than orders. Anything below 0.00000001 is dropped.
pub(super) fn held(value: &Value) -> laravel::Result<i64> {
    let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let text = match text.split_once('.') {
        Some((whole, fraction)) if fraction.is_ascii() => {
            format!("{whole}.{}", &fraction[..fraction.len().min(8)])
        }
        _ => text,
    };

    super::kraken::amount(&text)
}

/// Kraken refuses a price with more decimal places than its market has, so none are added.
pub(super) fn decimal(amount: i64) -> String {
    let text = format!("{}.{:08}", amount / SCALE, amount % SCALE);

    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn signs_exactly_like_krakens_published_example() {
        let secret = "kQH5HW/8p1uGOVjbgWA7FunAmGO8lsSUXNsu3eow76sz84Q18fWxnyRzBHCd3pd5nE9qa99HAZtuZuj6F1huXg==";
        let body = "nonce=1616492376594&ordertype=limit&pair=XBTUSD&price=37500&type=buy&volume=1.25";
        assert_eq!(
            sign("/0/private/AddOrder", 1_616_492_376_594, body, secret).unwrap(),
            "4/dpxb3iT4tp/ZCVEwSnEsLxx0bqyhLpdfOpc6fn7OR8+UClSV5n9E6aSS8MPtnRfp32bAb0nmbRn6H8ndwLUQ=="
        );
        let problem = sign("/", 1, "", "not*base64").unwrap_err();
        assert!(!format!("{problem:?}").contains("not*base64"));
    }

    #[test]
    fn only_certain_refusals_count_as_not_placed() {
        for sure in [
            "EService:Market in cancel_only mode",
            "EOrder:Insufficient funds",
            "EAPI:Invalid key",
        ] {
            assert_eq!(refusal(&json!({ "error": [sure] })).as_deref(), Some(sure));
        }
        for unsure in [
            "EService:Deadline elapsed",
            "EService:Unavailable",
            "EGeneral:Internal error",
            "ENew:Thing",
        ] {
            assert_eq!(refusal(&json!({ "error": [unsure] })), None, "{unsure}");
        }
        assert_eq!(refusal(&json!({ "error": [], "result": { "txid": ["A"] } })), None);
    }

    #[test]
    fn reads_balances_with_extra_decimals_and_writes_exact_ones() {
        assert_eq!(held(&json!("0.0041900299")).unwrap(), 419_002);
        assert_eq!(held(&json!(25435.21)).unwrap(), 2_543_521_000_000);
        assert!(held(&json!("-1.0")).is_err() && held(&Value::Null).is_err());
        assert_eq!(decimal(419_002), "0.00419002");
        assert_eq!(decimal(3_821_090_000_000), "38210.9");
        assert_eq!(decimal(38_000 * SCALE), "38000");
    }
}
