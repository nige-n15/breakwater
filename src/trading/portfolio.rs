//! Everything in the person's own Kraken account, for looking at only. Nothing here can trade.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use laravel::{Error, cache};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::account::scaled;
use super::markets::{CURRENCIES, Rates};
use super::{SCALE, broker, kraken};
use crate::models::Watch;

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
    /// Pounds made or lost on everything already sold, after fees. `None` if any of it is unknown.
    pub taken: Option<i64>,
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
    pub code: String,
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
    /// What it could trade at now: the asking price for a buy, the bid for a sale.
    pub now: Option<i64>,
    pub borrowed: bool,
    pub placed_at: i64,
    /// Kraken's own description, for kinds this website has no words for.
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Fill {
    pub id: String,
    /// One order can trade in several parts.
    pub order_id: String,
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

/// A coin's market in the currency the desk trades in, or in pounds or dollars when there is none.
pub struct Market {
    pub key: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

/// Finds a coin by the code people or Kraken use for it.
pub async fn market(coin: &str) -> laravel::Result<Option<Market>> {
    let code = &code(coin);
    let names = names().await?;
    let currency = Watch::current().await?.currency;

    Ok([currency.as_str(), "GBP", "USD"]
        .into_iter()
        .find_map(|currency| names.market(code, currency))
        .map(|pair| Market {
            key: pair.key.clone(),
            code: code.to_owned(),
            name: friendly(code),
            currency: pair.quote.clone(),
        }))
}

/// Kraken's code for a coin, whichever common one was used.
pub fn code(coin: &str) -> String {
    match coin.trim().to_uppercase().as_str() {
        "BTC" | "BITCOIN" => "XBT".into(),
        "DOGE" => "XDG".into(),
        other => other.into(),
    }
}

/// What Kraken calls things. Its markets and coins go by several names.
#[derive(Serialize, Deserialize)]
pub struct Names {
    assets: HashMap<String, String>,
    pairs: Vec<Pair>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Pair {
    pub key: String,
    alt: String,
    pub base: String,
    pub quote: String,
    /// Decimal places in its prices.
    pub decimals: u32,
    /// The smallest order, in the coin and in the currency. Zero when Kraken doesn't say.
    pub min_amount: i64,
    pub min_cost: i64,
    /// Whether new orders of every kind are being taken.
    pub open: bool,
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

    let lock = cache::lock(&format!("kraken-account:{key}"), 2.minutes())?;
    // Two questions at once must see the same figures, so the second waits for the first.
    if lock.block(20.seconds()).await.is_err() {
        return Ok(Some(Snapshot {
            problem: Some("a newer check is still running".into()),
            ..before
        }));
    }
    let result = match load(&key).await {
        Ok(snapshot) if fresh(&snapshot) => Ok(snapshot),
        Ok(_) => refresh(&key).await,
        Err(error) => Err(error),
    };
    lock.release().await?;

    result.map(Some)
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
    let names = names().await?;

    let balances = broker::read("BalanceEx", "").await?;
    let mut orders = orders(&broker::read("OpenOrders", "").await?, &names)?;
    let (trades, all_trades) = trades(before, &names).await?;
    let mut assets = assets(&balances, &names)?;
    let prices = prices(&assets, &orders, &names).await?;
    for order in &mut orders {
        order.now = names
            .market(&order.code, &order.quote)
            .and_then(|pair| prices.get(&pair.key))
            .map(|&(bid, ask)| if order.side == "buy" { ask } else { bid });
    }
    let foreign = trades
        .iter()
        .map(|trade| trade.quote.as_str())
        .filter(|quote| ["USD", "EUR"].contains(quote))
        .collect();
    let rates = Rates::fetch(foreign, &names).await;
    for asset in &mut assets {
        asset.value = value(asset, &names, &prices);
        if all_trades && !CURRENCIES.contains(&asset.code.as_str()) {
            asset.paid = Costs::of(&asset.code, &trades, &rates).paid(asset.amount);
        }
    }
    assets.sort_by_key(|asset| Reverse(asset.value));

    let sold: HashSet<&str> = trades
        .iter()
        .map(|trade| trade.code.as_str())
        .filter(|code| !CURRENCIES.contains(code))
        .collect();
    let taken = sold
        .into_iter()
        .map(|code| Costs::of(code, &trades, &rates).taken)
        .sum::<Option<i128>>()
        .filter(|_| all_trades)
        .and_then(|taken| i64::try_from(taken).ok());

    Ok(Account {
        checked_at: now(),
        taken,
        total: assets.iter().filter_map(|asset| asset.value).sum(),
        assets,
        orders,
        trades,
        all_trades,
    })
}

pub async fn names() -> laravel::Result<Names> {
    // The number changes whenever `Pair` does, because saved copies outlive a deploy.
    cache::remember("kraken:names:2", 1.day(), fetch_names).await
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
            decimals: pair["pair_decimals"].as_u64().unwrap_or(2).min(12) as u32,
            min_amount: broker::held(&pair["ordermin"]).unwrap_or(0),
            min_cost: broker::held(&pair["costmin"]).unwrap_or(0),
            open: matches!(pair["status"].as_str(), None | Some("online")),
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

    pub(super) fn pairs(&self) -> impl Iterator<Item = &Pair> {
        self.pairs.iter()
    }

    pub fn market(&self, base: &str, quote: &str) -> Option<&Pair> {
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
                code,
                quote,
                now: None,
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
    // Go back one more page each time until the first trade is reached.
    if !all
        && trades.len() < KEEP_TRADES
        && let Some(oldest) = trades.iter().map(|trade| trade.time).min()
    {
        let known: HashSet<String> = trades.iter().map(|trade| trade.id.clone()).collect();
        let page = broker::read(
            "TradesHistory",
            &format!("with_cursor=true&limit=100&end={}", oldest + 1),
        )
        .await?;
        for (id, trade) in entries(&page["trades"])? {
            if !known.contains(id) {
                trades.push(fill(id, trade, names)?);
            }
        }
        all = page["cursor"]["next"].is_null() || trades.len() == known.len();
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
        order_id: text(&trade["ordertxid"]),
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
async fn prices(assets: &[Asset], orders: &[OpenOrder], names: &Names) -> laravel::Result<HashMap<String, (i64, i64)>> {
    let wanted: HashSet<&str> = names
        .market("GBP", "USD")
        .into_iter()
        .chain(assets.iter().filter_map(|asset| {
            names
                .market(&asset.code, "GBP")
                .or_else(|| names.market(&asset.code, "USD"))
        }))
        .chain(
            orders
                .iter()
                .filter_map(|order| names.market(&order.code, &order.quote)),
        )
        .map(|pair| pair.key.as_str())
        .collect();
    if orders.is_empty() && assets.iter().all(|asset| asset.code == "GBP") {
        return Ok(HashMap::new());
    }
    let wanted: Vec<&str> = wanted.into_iter().collect();
    let (tickers, _) = kraken::ask("Ticker", vec![("pair", &wanted.join(","))]).await?;

    Ok(entries(&tickers)?
        .filter_map(|(key, ticker)| {
            // Below this, dropping Kraken's extra decimals could be more than 1% out.
            let price = |side: &str| broker::held(&ticker[side][0]).ok().filter(|price| *price >= 100);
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

/// What a coin cost in pounds, found by following every trade from the first. Trades in dollars or
/// euros count at that day's exchange rate.
struct Costs {
    units: i128,
    paid: i128,
    /// False while some of what is held has a cost that can't be known in pounds.
    known: bool,
    taken: Option<i128>,
}

impl Costs {
    fn of(code: &str, trades: &[Fill], rates: &Rates) -> Costs {
        let mut costs = Costs {
            units: 0,
            paid: 0,
            known: true,
            taken: Some(0),
        };
        for trade in trades.iter().rev() {
            let (amount, cost, fee) = (i128::from(trade.amount), i128::from(trade.cost), i128::from(trade.fee));
            let buying = trade.side == "buy";
            let pounds = |amount: i64| rates.pounds(&trade.quote, trade.time, amount);
            if trade.code == code
                && let (Some(cost), Some(fee)) = (pounds(trade.cost), pounds(trade.fee))
            {
                if buying {
                    costs.units += amount;
                    costs.paid += cost + fee;
                } else {
                    costs.sell(amount, Some(cost - fee));
                }
            } else if trade.code == code {
                costs.swap(amount, buying);
            } else if trade.quote == code {
                costs.swap(if buying { cost + fee } else { cost - fee }, !buying);
            } else if trade.quote.is_empty() && trade.code.contains(code) {
                costs.lose_track();
            }
        }

        costs
    }

    fn sell(&mut self, amount: i128, received: Option<i128>) {
        // More than the trades explain, so some was sent in from elsewhere.
        if amount > self.units {
            self.lose_track();
            self.units = 0;
        } else {
            // Kraken can take its fee out of the coins themselves, so selling all of them still seems to
            // leave a little. Treat the last 1% as gone.
            let all = (self.units - amount) * 100 <= self.units;
            let share = if all {
                self.paid
            } else {
                self.paid * amount / self.units.max(1)
            };
            self.taken = match (self.taken, received) {
                (Some(taken), Some(received)) if self.known => Some(taken + received - share),
                _ => None,
            };
            self.paid -= share;
            self.units = if all { 0 } else { self.units - amount };
        }
        // Whatever is bought next starts afresh.
        if self.units == 0 {
            self.paid = 0;
            self.known = true;
        }
    }

    /// Bought or sold for something other than pounds.
    fn swap(&mut self, amount: i128, arriving: bool) {
        if arriving {
            self.units += amount;
            self.known = false;
        } else {
            self.sell(amount, None);
        }
    }

    fn lose_track(&mut self) {
        self.known = false;
        self.taken = None;
    }

    /// `None` when the trades don't explain what is held, for example after a deposit.
    fn paid(&self, held: i64) -> Option<i64> {
        // Small rewards, and fees taken in the coin itself, may move it by up to 1%.
        let held = i128::from(held);
        if !self.known || self.units == 0 || (held - self.units).abs() * 100 > held {
            return None;
        }

        i64::try_from(self.paid).ok()
    }
}

pub(super) fn friendly(code: &str) -> String {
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
