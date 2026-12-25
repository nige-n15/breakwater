//! Kraken's public prices for the desk: quotes, candles and the latest trades. For showing only, so
//! plain floats are fine. Each answer is kept for a few seconds and shared by everyone looking.

use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use laravel::{Error, cache};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::kraken;
use super::portfolio::{self, Pair, friendly};

/// The currencies the desk can trade in, one at a time.
pub const CURRENCIES: [&str; 3] = ["GBP", "USD", "EUR"];
/// Minutes in one candle.
pub const INTERVALS: [u32; 5] = [15, 60, 240, 1_440, 10_080];
/// Coins that follow a currency. Nobody watches them for their price.
pub const STEADY: [&str; 12] = [
    "GBP", "USD", "EUR", "AUD", "CAD", "CHF", "JPY", "USDT", "USDC", "EURC", "DAI", "USD1",
];
const SHOWN_TRADES: usize = 12;

/// Figures since midnight UTC.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Quote {
    pub code: String,
    pub name: String,
    /// False when the coin has no market in the chosen currency.
    pub available: bool,
    pub price: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// Percent.
    pub change: Option<f64>,
    pub decimals: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Listed {
    pub code: String,
    pub name: String,
}

/// Time, open, high, low, close and volume.
pub type Candle = (i64, f64, f64, f64, f64, f64);

#[derive(Clone, Serialize, Deserialize)]
pub struct Tick {
    pub time: i64,
    pub side: String,
    pub price: f64,
    pub amount: f64,
}

#[derive(Serialize)]
pub struct Chart {
    /// Oldest first. The last one is still changing.
    pub candles: Vec<Candle>,
    /// Newest first.
    pub trades: Vec<Tick>,
    pub decimals: u32,
}

/// Today's figures for each coin, in the order asked for.
pub async fn quotes(coins: &[String], currency: &str) -> laravel::Result<Vec<Quote>> {
    let names = portfolio::names().await?;
    let pairs: Vec<Option<&Pair>> = coins.iter().map(|coin| names.market(coin, currency)).collect();
    let mut keys: Vec<&str> = pairs.iter().flatten().map(|pair| pair.key.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    let tickers: Value = if keys.is_empty() {
        Value::Null
    } else {
        let asked = keys.join(",");
        cache::remember(&format!("kraken:quotes:{asked}"), 8.seconds(), async || {
            Ok(kraken::ask("Ticker", vec![("pair", &asked)]).await?.0)
        })
        .await?
    };

    Ok(coins
        .iter()
        .zip(pairs)
        .map(|(code, pair)| {
            let mut quote = Quote {
                code: code.clone(),
                name: friendly(code),
                ..Quote::default()
            };
            if let Some(pair) = pair {
                let ticker = &tickers[&pair.key];
                quote.price = number(&ticker["c"][0]);
                quote.open = number(&ticker["o"]);
                quote.high = number(&ticker["h"][0]);
                quote.low = number(&ticker["l"][0]);
                quote.change = quote
                    .price
                    .zip(quote.open)
                    .filter(|(_, open)| *open > 0.0)
                    .map(|(price, open)| ((price / open - 1.0) * 10_000.0).round() / 100.0);
                quote.decimals = pair.decimals;
                quote.available = quote.price.is_some();
            }
            quote
        })
        .collect())
}

/// Every open market in one currency, most traded first.
pub async fn listed(currency: &str) -> laravel::Result<Vec<Listed>> {
    cache::remember(&format!("kraken:listed:{currency}"), 1.hour(), async || {
        let names = portfolio::names().await?;
        let (tickers, _) = kraken::ask("Ticker", vec![]).await?;
        let traded = |pair: &Pair| {
            let ticker = &tickers[&pair.key];
            number(&ticker["v"][1]).unwrap_or_default() * number(&ticker["p"][1]).unwrap_or_default()
        };
        let mut found: Vec<(f64, &Pair)> = names
            .pairs()
            .filter(|pair| pair.quote == currency && pair.open && !STEADY.contains(&pair.base.as_str()))
            .map(|pair| (traded(pair), pair))
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut seen = HashSet::new();

        Ok(found
            .into_iter()
            .filter(|(_, pair)| seen.insert(pair.base.clone()))
            .map(|(_, pair)| Listed {
                code: pair.base.clone(),
                name: friendly(&pair.base),
            })
            .collect())
    })
    .await
}

/// `None` when the coin has no market in that currency.
pub async fn chart(coin: &str, currency: &str, interval: u32) -> laravel::Result<Option<Chart>> {
    let names = portfolio::names().await?;
    let Some(pair) = names.market(coin, currency) else {
        return Ok(None);
    };
    let candles = candles(&pair.key, interval).await?;
    // The chart is still worth having without the latest trades.
    let trades = trades(&pair.key)
        .await
        .inspect_err(|error| tracing::warn!(%error, "No market trades"))
        .unwrap_or_default();

    Ok(Some(Chart {
        candles,
        trades,
        decimals: pair.decimals,
    }))
}

pub async fn candles(key: &str, interval: u32) -> laravel::Result<Vec<Candle>> {
    cache::remember(&format!("kraken:candles:{key}:{interval}"), 15.seconds(), async || {
        let minutes = interval.to_string();
        let (rows, _) = kraken::ask("OHLC", vec![("pair", key), ("interval", &minutes)]).await?;
        let rows = rows[key]
            .as_array()
            .ok_or_else(|| Error::msg("Kraken sent no candles"))?;

        Ok(rows
            .iter()
            .filter_map(|row| {
                let at = |i: usize| number(&row[i]);
                Some((row[0].as_i64()?, at(1)?, at(2)?, at(3)?, at(4)?, at(6)?))
            })
            .collect())
    })
    .await
}

async fn trades(key: &str) -> laravel::Result<Vec<Tick>> {
    cache::remember(&format!("kraken:trades:{key}"), 8.seconds(), async || {
        // Without a starting point Kraken sends the newest ones, oldest first.
        let (rows, _) = kraken::ask("Trades", vec![("pair", key), ("count", "50")]).await?;
        let rows = rows[key]
            .as_array()
            .ok_or_else(|| Error::msg("Kraken sent no trades"))?;

        Ok(rows
            .iter()
            .rev()
            .filter_map(|row| {
                Some(Tick {
                    time: row[2].as_f64()? as i64,
                    side: if row[3] == "b" { "buy" } else { "sell" }.into(),
                    price: number(&row[0])?,
                    amount: number(&row[1])?,
                })
            })
            .take(SHOWN_TRADES)
            .collect())
    })
    .await
}

/// An amount in words fit to show.
pub fn money(amount: i64, currency: &str, decimals: u32) -> String {
    // Never fewer than pennies, and never more than the eight places kept.
    let decimals = decimals.clamp(2, 8) as usize;
    let text = format!("{:.decimals$}", amount as f64 / super::SCALE as f64);
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let symbol = match currency {
        "GBP" => "£",
        "USD" => "US$",
        "EUR" => "€",
        _ => "",
    };

    format!("{symbol}{grouped}.{fraction}")
}

fn number(value: &Value) -> Option<f64> {
    value.as_str()?.parse().ok().filter(|number: &f64| number.is_finite())
}

/// What one unit of a foreign currency was worth in pounds, day by day.
pub struct Rates(HashMap<String, Vec<(i64, f64)>>);

impl Rates {
    /// A currency whose history can't be fetched is left out, so its costs stay unknown.
    pub(super) async fn fetch(currencies: HashSet<&str>, names: &portfolio::Names) -> Rates {
        let mut rates = HashMap::new();
        for currency in currencies {
            let (pair, upside_down) = match (names.market(currency, "GBP"), names.market("GBP", currency)) {
                (Some(pair), _) => (pair, false),
                (None, Some(pair)) => (pair, true),
                (None, None) => continue,
            };
            match kraken::history(&pair.key).await {
                Ok(days) => {
                    let days = days.into_iter().map(|(day, close, _)| {
                        let rate = close as f64 / super::SCALE as f64;
                        (day, if upside_down { 1.0 / rate } else { rate })
                    });
                    rates.insert(currency.to_owned(), days.collect());
                }
                Err(error) => tracing::warn!(%error, currency, "No exchange rates"),
            }
        }

        Rates(rates)
    }

    /// Pounds for an amount on a day, at the newest daily finish known by then.
    pub fn pounds(&self, currency: &str, time: i64, amount: i64) -> Option<i128> {
        if currency == "GBP" {
            return Some(i128::from(amount));
        }
        let days = self.0.get(currency)?;
        let (_, rate) = days[..days.partition_point(|(day, _)| *day <= time)].last()?;

        Some((amount as f64 * rate).round() as i128)
    }
}
