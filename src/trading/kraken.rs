use std::collections::HashMap;

use laravel::http::client;
use laravel::prelude::*;
use laravel::time::civil::DateTime;
use laravel::{Error, cache};
use serde_json::Value;

use super::account::Quote;
use super::{DAY, SCALE};

const TICK: i64 = SCALE / 10;
/// Enough for the longest average, 200 days, plus the 120 days the page draws.
const HISTORY: usize = 320;

/// The last `HISTORY` completed UTC days of BTC/USD, oldest first, as (day start, close).
pub async fn daily_closes() -> laravel::Result<Vec<(i64, i64)>> {
    let today = today();

    cache::remember(&closes_key(today), 2.days(), async || fetch_closes(today).await).await
}

/// Whatever `daily_closes` last fetched. Never calls Kraken.
pub async fn saved_closes() -> laravel::Result<Option<Vec<(i64, i64)>>> {
    let today = today();

    match cache::get(&closes_key(today)).await? {
        Some(closes) => Ok(Some(closes)),
        None => cache::get(&closes_key(today - DAY)).await,
    }
}

/// Completed days of any market, oldest first, as (day start, close, number of trades).
pub async fn history(pair: &str) -> laravel::Result<Vec<(i64, i64, i64)>> {
    let today = today();

    cache::remember(&format!("kraken:{pair}:history:{today}"), 1.day(), async || {
        let (rows, _) = ask("OHLC", vec![("pair", pair), ("interval", "1440")]).await?;
        let rows = rows[pair]
            .as_array()
            .ok_or_else(|| Error::msg("Kraken sent no daily prices"))?;

        Ok(rows
            .iter()
            .filter_map(|row| Some((row[0].as_i64()?, super::broker::held(&row[4]).ok()?, row[7].as_i64()?)))
            .filter(|(day, close, _)| *day < today && *close >= 100)
            .collect())
    })
    .await
}

/// The live price of any market.
pub struct Live {
    pub bid: i64,
    pub ask: i64,
    /// Bought and sold in the last 24 hours, in the market's currency.
    pub traded: f64,
}

pub async fn live(pair: &str) -> laravel::Result<Live> {
    let (tickers, _) = ask("Ticker", vec![("pair", pair)]).await?;
    let ticker = &tickers[pair];
    let number = |field: &str| ticker[field][1].as_str().and_then(|text| text.parse::<f64>().ok());
    let price = |side: &str| super::broker::held(&ticker[side][0]);
    let (bid, ask) = (price("b")?, price("a")?);
    if bid < 100 || ask < bid {
        return Err(Error::msg("Kraken sent a price that can't be used"));
    }

    Ok(Live {
        bid,
        ask,
        traded: number("v").unwrap_or_default() * number("p").unwrap_or_default(),
    })
}

/// Buying and selling prices of several markets, by Kraken's names for them. For deciding trades, so an old
/// answer is an error.
pub async fn prices(pairs: &[String]) -> laravel::Result<HashMap<String, (i64, i64)>> {
    let (tickers, sent) = ask("Ticker", vec![("pair", &pairs.join(","))]).await?;
    check_time(sent)?;

    Ok(pairs
        .iter()
        .filter_map(|pair| {
            let price = |side: &str| super::broker::held(&tickers[pair][side][0]).ok();
            let (bid, ask) = (price("b")?, price("a")?);

            (bid >= 100 && ask >= bid).then(|| (pair.clone(), (bid, ask)))
        })
        .collect())
}

/// The price of the last trade, which is what sets off a stop-loss, and the most anyone offers now. For deciding,
/// so an old answer is an error.
pub async fn last_and_bid(pair: &str) -> laravel::Result<(i64, i64)> {
    let (tickers, sent) = ask("Ticker", vec![("pair", pair)]).await?;
    check_time(sent)?;
    let price = |field: &str| super::broker::held(&tickers[pair][field][0]);
    let (last, bid) = (price("c")?, price("b")?);
    if last < 100 || bid < 100 {
        return Err(Error::msg("Kraken sent a price that can't be used"));
    }

    Ok((last, bid))
}

/// The live BTC/GBP price and Kraken's order minimums.
pub async fn quote() -> laravel::Result<Quote> {
    let (min_units, min_cost) = cache::remember("kraken:XBTGBP:minimums", 5.minutes(), fetch_minimums).await?;
    let (ticker, time) = fetch("Ticker", "XBTGBP", &[]).await?;
    let bid = field(&ticker["b"][0])?;
    let ask = field(&ticker["a"][0])?;
    if bid < SCALE || ask < bid || bid % TICK != 0 || ask % TICK != 0 {
        return Err(Error::msg("Kraken sent an impossible price"));
    }
    check_time(time)?;

    Ok(Quote {
        bid,
        ask,
        min_units,
        min_cost,
        time,
    })
}

fn check_time(sent: i64) -> laravel::Result<()> {
    // A few seconds ahead only means this server's clock is slightly slow.
    if !(-5..=90).contains(&(laravel::now().timestamp().as_second() - sent)) {
        return Err(Error::msg("Kraken's price is out of date"));
    }

    Ok(())
}

pub fn today() -> i64 {
    laravel::now().timestamp().as_second().div_euclid(DAY) * DAY
}

async fn fetch_closes(today: i64) -> laravel::Result<Vec<(i64, i64)>> {
    let (rows, _) = fetch("OHLC", "XBTUSD", &[("interval", "1440")]).await?;
    let mut closes = Vec::new();
    for row in rows
        .as_array()
        .ok_or_else(|| Error::msg("Kraken sent no daily prices"))?
    {
        let day = row[0]
            .as_i64()
            .ok_or_else(|| Error::msg("Kraken sent a price without a day"))?;
        // The last row is the day still in progress.
        if day < today {
            closes.push((day, field(&row[4])?));
        }
    }

    let closes = closes.split_off(closes.len().saturating_sub(HISTORY));
    let complete = closes.len() == HISTORY
        && closes
            .iter()
            .rev()
            .zip(1..)
            .all(|(&(day, close), ago)| day == today - ago * DAY && close >= SCALE);
    if !complete {
        return Err(Error::msg("Kraken's daily history has a gap"));
    }

    Ok(closes)
}

async fn fetch_minimums() -> laravel::Result<(i64, i64)> {
    let (pair, _) = fetch("AssetPairs", "XBTGBP", &[]).await?;
    // The sizing in `account` assumes this precision.
    if !matches!(pair["status"].as_str(), Some("online" | "limit_only"))
        || pair["lot_decimals"] != 8
        || field(&pair["tick_size"])? != TICK
    {
        return Err(Error::msg("Kraken's BTC/GBP market is closed or has changed"));
    }

    Ok((field(&pair["ordermin"])?, field(&pair["costmin"])?))
}

/// The answer for one pair, and when Kraken sent it.
async fn fetch(endpoint: &str, pair: &str, extra: &[(&str, &str)]) -> laravel::Result<(Value, i64)> {
    let mut query = vec![("pair", pair)];
    query.extend(extra);
    let (mut result, sent) = ask(endpoint, query).await?;

    Ok((result[format!("XXBTZ{}", &pair[3..])].take(), sent))
}

/// A public answer, and when Kraken sent it.
pub(super) async fn ask(endpoint: &str, query: Vec<(&str, &str)>) -> laravel::Result<(Value, i64)> {
    let response = client::get(format!("https://api.kraken.com/0/public/{endpoint}"))
        .query(query)
        .timeout(10.seconds())
        .ensure_successful()
        .await?;

    let sent = response
        .headers()
        .get("date")
        .and_then(|date| date.to_str().ok())
        .ok_or_else(|| Error::msg("Kraken's answer has no date"))?;
    let sent = DateTime::strptime("%a, %d %b %Y %H:%M:%S GMT", sent)?
        .in_tz("UTC")?
        .timestamp()
        .as_second();

    let mut body: Value = response.json()?;
    if body["error"].as_array().is_none_or(|errors| !errors.is_empty()) {
        return Err(Error::msg(format!("Kraken refused {endpoint}")));
    }

    Ok((body["result"].take(), sent))
}

fn closes_key(day: i64) -> String {
    format!("kraken:XBTUSD:daily:{HISTORY}:{day}")
}

pub(super) fn field(value: &Value) -> laravel::Result<i64> {
    amount(value.as_str().ok_or_else(|| Error::msg("Kraken left out a number"))?)
}

/// Reads a plain decimal exactly. Anything else is an error, never a guess.
pub fn amount(text: &str) -> laravel::Result<i64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || fraction.len() > 8 {
        return Err(Error::msg("Kraken sent a malformed number"));
    }

    format!("{whole}{fraction:0<8}")
        .parse()
        .context("Kraken sent a number that is too large")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_prices_exactly_and_refuses_anything_odd() {
        assert_eq!(amount("47965.6").unwrap(), 4_796_560_000_000);
        assert_eq!(amount("0.00006000").unwrap(), 6_000);
        assert_eq!(amount("12").unwrap(), 12 * SCALE);
        for odd in [
            "",
            ".",
            "-1",
            "+1",
            "1e5",
            "1.123456789",
            "1.2.3",
            " 1",
            "NaN",
            "99999999999999",
        ] {
            assert!(amount(odd).is_err(), "{odd}");
        }
    }
}
