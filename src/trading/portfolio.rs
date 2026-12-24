//! Everything in the person's own Kraken account, for looking at only. Nothing here can trade.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use laravel::{Error, cache};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::account::scaled;
use super::{SCALE, broker, kraken};

/// Kraken's lowest tier recovers 20 points a minute, and one refresh costs about 4.
const FRESH: i64 = 30;
/// Pages of 100 trades to fetch at once. Older trades are not needed to show the account.
const PAGES: usize = 3;
const KEEP_TRADES: usize = 2_000;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    /// The last figures that arrived whole.
    pub account: Option<Account>,
    /// Why the latest try failed, if it did.
    pub problem: Option<String>,
    pub tried_at: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub checked_at: i64,
    /// Pounds, leaving out anything without a known price.
    pub total: i64,
    pub assets: Vec<Asset>,
    pub orders: Vec<OpenOrder>,
    /// Newest first.
    pub trades: Vec<Fill>,
    /// Whether `trades` goes back to the very first one.
    pub all_trades: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Asset {
    pub code: String,
    pub name: String,
    pub amount: i64,
    pub in_orders: i64,
    /// Staked, earning rewards or on hold, so it may not be possible to sell it straight away.
    pub locked: i64,
    pub value: Option<i64>,
    /// Pounds paid for what is held now, fees included. Only when the trades explain all of it.
    pub paid: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct OpenOrder {
    pub id: String,
    pub name: String,
    pub quote: String,
    pub side: String,
    /// Kraken's name for it, such as `limit` or `stop-loss`.
    pub kind: String,
    pub amount: i64,
    pub filled: i64,
    /// The limit price, or the price that sets it off.
    pub price: Option<i64>,
    /// The limit price of an order that has both.
    pub limit: Option<i64>,
    pub borrowed: bool,
    pub placed_at: i64,
    /// Kraken's own description, for kinds this website has no words for.
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Fill {
    pub id: String,
    pub time: i64,
    pub code: String,
    pub name: String,
    pub quote: String,
    pub side: String,
    pub amount: i64,
    pub price: i64,
    pub cost: i64,
    pub fee: i64,
}

/// What Kraken calls things. Its markets and coins go by several names.
#[derive(Serialize, Deserialize)]
struct Names {
    assets: HashMap<String, String>,
    pairs: Vec<Pair>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pair {
    key: String,
    alt: String,
    base: String,
    quote: String,
}

pub async fn tick() -> laravel::Result<()> {
    latest().await?;

    Ok(())
}

/// The account, fetched again if the last try is more than a few seconds old. `None` without a key.
pub async fn latest() -> laravel::Result<Option<Snapshot>> {
    let Some(key) = broker::key_name() else {
        return Ok(None);
    };
    let fresh = |snapshot: &Snapshot| now() - snapshot.tried_at < FRESH;
    let before = load(&key).await?;
    if fresh(&before) {
        return Ok(Some(before));
    }

    let refreshed = cache::lock(&format!("kraken-account:{key}"), 2.minutes())?
        .get(async || refresh(&key).await)
        .await?;
    match refreshed {
        Some(snapshot) => Ok(Some(snapshot)),
        // Someone else is already fetching it.
        None => Ok(Some(before)),
    }
}

/// Whatever was last fetched. Never calls Kraken.
pub async fn saved() -> laravel::Result<Option<Snapshot>> {
    match broker::key_name() {
        Some(key) => Ok(Some(load(&key).await?)),
        None => Ok(None),
    }
}

async fn load(key: &str) -> laravel::Result<Snapshot> {
    Ok(cache::get(&format!("kraken:account:{key}")).await?.unwrap_or_default())
}

async fn refresh(key: &str) -> laravel::Result<Snapshot> {
    let mut snapshot = load(key).await?;
    match fetch(key, snapshot.account.as_ref()).await {
        Ok(account) => {
            snapshot.account = Some(account);
            snapshot.problem = None;
        }
        Err(error) => snapshot.problem = Some(error.to_string()),
    }
    snapshot.tried_at = now();
    cache::put(&format!("kraken:account:{key}"), &snapshot, 30.days()).await?;

    Ok(snapshot)
}

async fn fetch(key: &str, before: Option<&Account>) -> laravel::Result<Account> {
    cache::remember(&format!("kraken:view-key:{key}"), 1.hour(), async || {
        broker::check_view_key().await?;
        Ok(true)
    })
    .await?;
    let names = cache::remember("kraken:names", 1.day(), fetch_names).await?;

    let balances = broker::read("BalanceEx", "").await?;
    let orders = orders(&broker::read("OpenOrders", "").await?, &names)?;
    let (trades, all_trades) = trades(before, &names).await?;
    let mut assets = assets(&balances, &names)?;
    let prices = prices(&assets, &names).await?;
    for asset in &mut assets {
        asset.value = value(asset, &names, &prices);
        if all_trades {
            asset.paid = paid(asset, &trades);
        }
    }
    assets.sort_by_key(|asset| Reverse(asset.value));

    Ok(Account {
        checked_at: now(),
        total: assets.iter().filter_map(|asset| asset.value).sum(),
        assets,
        orders,
        trades,
        all_trades,
    })
}

async fn fetch_names() -> laravel::Result<Names> {
    let (assets, _) = kraken::ask("Assets", vec![]).await?;
    let (pairs, _) = kraken::ask("AssetPairs", vec![]).await?;
    let assets: HashMap<String, String> = entries(&assets)?
        .map(|(key, asset)| (key.clone(), text(&asset["altname"])))
        .collect();
    let alt = |key: &Value| {
        let key = text(key);
        assets.get(&key).cloned().unwrap_or(key)
    };
    let pairs = entries(&pairs)?
        .map(|(key, pair)| Pair {
            key: key.clone(),
            alt: text(&pair["altname"]),
            base: alt(&pair["base"]),
            quote: alt(&pair["quote"]),
        })
        .collect();

    Ok(Names { assets, pairs })
}

impl Names {
    /// The main coin behind one of Kraken's balance names, and what follows the dot.
    /// `DOT28.S` is DOT staked for 28 days.
    fn main<'a>(&'a self, key: &'a str) -> (&'a str, &'a str) {
        let (coin, ending) = key.split_once('.').unwrap_or((key, ""));
        if let Some(name) = self.assets.get(coin) {
            return (name, ending);
        }
        let bare = coin.trim_end_matches(|letter: char| letter.is_ascii_digit());

        (self.assets.get(bare).map_or(coin, String::as_str), ending)
    }

    /// The coin and what it is priced in. Unknown markets keep Kraken's name.
    fn pair(&self, name: &str) -> (String, String) {
        self.pairs
            .iter()
            .find(|pair| pair.key == name || pair.alt == name)
            .map_or_else(
                || (name.to_owned(), String::new()),
                |pair| (pair.base.clone(), pair.quote.clone()),
            )
    }

    fn market(&self, base: &str, quote: &str) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.base == base && pair.quote == quote)
    }
}

fn assets(balances: &Value, names: &Names) -> laravel::Result<Vec<Asset>> {
    let mut found: HashMap<&str, Asset> = HashMap::new();
    for (key, balance) in entries(balances)? {
        let field = |name: &str| match &balance[name] {
            Value::Null => Ok(0),
            amount => broker::held(amount),
        };
        let amount = field("balance")
            .and_then(|amount| Ok(amount + field("credit")? - field("credit_used")?))
            .map_err(|_| Error::msg(format!("Kraken sent a {key} balance that could not be read")))?;
        let in_orders = field("hold_trade")?;
        if amount == 0 && in_orders == 0 {
            continue;
        }

        let (code, ending) = names.main(key);
        let asset = found.entry(code).or_insert_with(|| Asset {
            code: code.to_owned(),
            name: friendly(code),
            amount: 0,
            in_orders: 0,
            locked: 0,
            value: None,
            paid: None,
        });
        asset.amount += amount;
        asset.in_orders += in_orders;
        // `.F` earns rewards but can still be traded, and `.T` is just how Kraken lists shares.
        if !matches!(ending, "" | "F" | "T") {
            asset.locked += amount;
        }
    }

    Ok(found.into_values().collect())
}

fn orders(result: &Value, names: &Names) -> laravel::Result<Vec<OpenOrder>> {
    let mut orders = entries(&result["open"])?
        .map(|(id, order)| {
            let about = &order["descr"];
            let (code, quote) = names.pair(&text(&about["pair"]));
            // Trailing stops use prices such as "+5%", which only Kraken's own words explain.
            let price = |name: &str| broker::held(&about[name]).ok().filter(|price| *price > 0);

            Ok(OpenOrder {
                id: id.clone(),
                name: friendly(&code),
                quote,
                side: text(&about["type"]),
                kind: text(&about["ordertype"]),
                amount: broker::held(&order["vol"])?,
                filled: broker::held(&order["vol_exec"])?,
                price: price("price"),
                limit: price("price2"),
                borrowed: !matches!(about["leverage"].as_str(), None | Some("none")),
                placed_at: seconds(&order["opentm"]),
                text: text(&about["order"]),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    orders.sort_by_key(|order| Reverse(order.placed_at));

    Ok(orders)
}

/// Adds new trades to those already known. The flag says whether that is all of them.
async fn trades(before: Option<&Account>, names: &Names) -> laravel::Result<(Vec<Fill>, bool)> {
    let known: HashSet<&str> = before
        .into_iter()
        .flat_map(|account| &account.trades)
        .map(|trade| trade.id.as_str())
        .collect();
    let mut trades: Vec<Fill> = Vec::new();
    let mut all = false;
    let mut cursor = String::new();
    for _ in 0..PAGES {
        let page = broker::read("TradesHistory", &format!("with_cursor=true&limit=100{cursor}")).await?;
        for (id, trade) in entries(&page["trades"])? {
            trades.push(fill(id, trade, names)?);
        }
        if let Some(before) = before
            && trades.iter().any(|trade| known.contains(trade.id.as_str()))
        {
            let new: HashSet<String> = trades.iter().map(|trade| trade.id.clone()).collect();
            trades.extend(before.trades.iter().filter(|trade| !new.contains(&trade.id)).cloned());
            all = before.all_trades;
            break;
        }
        match page["cursor"]["next"].as_str() {
            Some(next) => cursor = format!("&cursor={}", encode(next)),
            None => {
                all = true;
                break;
            }
        }
    }
    trades.sort_by(|a, b| (b.time, &b.id).cmp(&(a.time, &a.id)));
    trades.dedup_by(|a, b| a.id == b.id);
    all &= trades.len() <= KEEP_TRADES;
    trades.truncate(KEEP_TRADES);

    Ok((trades, all))
}

fn fill(id: &str, trade: &Value, names: &Names) -> laravel::Result<Fill> {
    let (code, quote) = names.pair(&text(&trade["pair"]));

    Ok(Fill {
        id: id.to_owned(),
        time: seconds(&trade["time"]),
        name: friendly(&code),
        code,
        quote,
        side: text(&trade["type"]),
        amount: broker::held(&trade["vol"])?,
        price: broker::held(&trade["price"])?,
        cost: broker::held(&trade["cost"])?,
        fee: broker::held(&trade["fee"])?,
    })
}

/// Bid and ask for each market needed. One unknown market makes Kraken refuse them all, so only
/// markets it lists are asked for.
async fn prices(assets: &[Asset], names: &Names) -> laravel::Result<HashMap<String, (i64, i64)>> {
    let wanted: Vec<&str> = names
        .market("GBP", "USD")
        .into_iter()
        .chain(assets.iter().filter_map(|asset| {
            names
                .market(&asset.code, "GBP")
                .or_else(|| names.market(&asset.code, "USD"))
        }))
        .map(|pair| pair.key.as_str())
        .collect();
    if assets.iter().all(|asset| asset.code == "GBP") {
        return Ok(HashMap::new());
    }
    let (tickers, _) = kraken::ask("Ticker", vec![("pair", &wanted.join(","))]).await?;

    Ok(entries(&tickers)?
        .filter_map(|(key, ticker)| {
            let price = |side: &str| broker::held(&ticker[side][0]).ok().filter(|price| *price > 0);
            Some((key.clone(), (price("b")?, price("a")?)))
        })
        .collect())
}

/// What it would sell for in pounds, before fees.
fn value(asset: &Asset, names: &Names, prices: &HashMap<String, (i64, i64)>) -> Option<i64> {
    let price = |base: &str, quote: &str| prices.get(&names.market(base, quote)?.key).copied();
    let from_dollars = |dollars: i64| {
        let (_, ask) = price("GBP", "USD")?;
        i64::try_from(i128::from(dollars) * i128::from(SCALE) / i128::from(ask)).ok()
    };
    let times = |bid: i64| scaled(i128::from(asset.amount) * i128::from(bid));

    match asset.code.as_str() {
        "GBP" => Some(asset.amount),
        "USD" => from_dollars(asset.amount),
        code => match price(code, "GBP") {
            Some((bid, _)) => Some(times(bid)),
            None => from_dollars(times(price(code, "USD")?.0)),
        },
    }
}

/// Follows every trade from the first. Gives up when they can't explain what is held, for example
/// after a deposit, or when the coin was bought with something other than pounds.
fn paid(asset: &Asset, trades: &[Fill]) -> Option<i64> {
    if asset.code == "GBP" || trades.iter().any(|trade| trade.quote.is_empty()) {
        return None;
    }
    let (mut units, mut cost) = (0_i128, 0_i128);
    for trade in trades.iter().rev() {
        if trade.quote == asset.code {
            return None;
        }
        if trade.code != asset.code {
            continue;
        }
        if trade.quote != "GBP" {
            return None;
        }
        let amount = i128::from(trade.amount);
        if trade.side == "buy" {
            units += amount;
            cost += i128::from(trade.cost + trade.fee);
        } else if amount > units {
            return None;
        } else {
            cost -= cost * amount / units.max(1);
            units -= amount;
        }
    }
    // Small rewards, and fees taken in the coin itself, may move it by up to 1%.
    let held = i128::from(asset.amount);
    if units == 0 || (held - units).abs() * 100 > held {
        return None;
    }

    i64::try_from(cost).ok()
}

fn friendly(code: &str) -> String {
    match code {
        "GBP" => "Pounds",
        "USD" => "US dollars",
        "EUR" => "Euros",
        "XBT" => "Bitcoin",
        "ETH" => "Ethereum",
        "SOL" => "Solana",
        "ADA" => "Cardano",
        "DOT" => "Polkadot",
        "LTC" => "Litecoin",
        "XDG" => "Dogecoin",
        "LINK" => "Chainlink",
        other => other,
    }
    .to_owned()
}

fn entries(value: &Value) -> laravel::Result<serde_json::map::Iter<'_>> {
    value
        .as_object()
        .map(serde_json::Map::iter)
        .ok_or_else(|| Error::msg("Kraken left out a list"))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Kraken sends times with a fraction.
fn seconds(value: &Value) -> i64 {
    value.as_f64().unwrap_or_default() as i64
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
