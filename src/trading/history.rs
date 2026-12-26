//! Years of past prices, kept in the app's own database.
//!
//! Only periods with trades have a candle. Kraken's files leave the others out and its public API fills them
//! with a made-up flat candle, which is dropped here. So nothing is ever filled in: whoever reads these must
//! expect missing periods, and `gaps` finds them. A long gap can also mean the prices were never loaded,
//! because the API only goes back 720 periods: about two years of days, but only 30 days of hours.

use laravel::prelude::*;
use laravel::{Error, cache, db, task};
use serde_json::Value;

use super::{broker, kraken};

/// How long each candle lasts, in minutes.
pub const DAILY: i64 = 1440;
pub const HOURLY: i64 = 60;

/// 1 January 2011, before Kraken opened.
const EARLIEST: i64 = 1_293_840_000;
/// Prices below this have lost too many digits to be useful.
const SMALLEST: i64 = 100;
/// SQLite has one write lock and trading needs it too, so a long save is many short ones with a rest between.
const BATCH: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, db::FromRow)]
pub struct Candle {
    /// UTC seconds.
    pub start: i64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
}

/// Periods in a row with no candle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// When the first missing candle would have started.
    pub start: i64,
    pub missing: i64,
}

/// What came of loading one file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loaded {
    /// Candles that were new or different.
    pub saved: u64,
    /// Lines that made no sense and were left out.
    pub refused: usize,
}

/// Finished UTC days, oldest first. `pair` is Kraken's own key, such as `XXBTZGBP`.
///
/// If Kraken can't be reached, this is whatever is saved, so check the last candle before trading on it.
pub async fn daily(pair: &str) -> laravel::Result<Vec<Candle>> {
    finished(pair, DAILY).await
}

/// Finished hours, oldest first. Otherwise the same as `daily`.
pub async fn hourly(pair: &str) -> laravel::Result<Vec<Candle>> {
    finished(pair, HOURLY).await
}

/// Where candles are missing between the first and the last.
pub fn gaps(candles: &[Candle], minutes: i64) -> Vec<Gap> {
    let seconds = minutes * 60;

    candles
        .windows(2)
        .map(|pair| Gap {
            start: pair[0].start + seconds,
            missing: (pair[1].start - pair[0].start) / seconds - 1,
        })
        .filter(|gap| gap.missing > 0)
        .collect()
}

/// Keeps every saved market current. More than 30 days without this leaves a gap in the hours.
pub async fn tick() -> laravel::Result<()> {
    let markets: Vec<(String, i64)> = db::query!("SELECT DISTINCT pair, interval FROM candles")
        .select_as()
        .await?;
    for (pair, minutes) in markets {
        match top_up(&pair, minutes).await {
            // Kraken allows about one public question a second.
            Ok(true) => task::sleep(1.second()).await,
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, pair, minutes, "Past prices not topped up");
                task::sleep(1.second()).await;
            }
        }
    }

    Ok(())
}

/// Adds what Kraken's public API has. `false` when it was already asked since the last candle finished.
pub async fn top_up(pair: &str, minutes: i64) -> laravel::Result<bool> {
    let seconds = minutes * 60;
    let current = |time: i64| time.div_euclid(seconds) * seconds;
    let key = format!("candles:{pair}:{minutes}");
    let asked: Option<i64> = cache::get(&key).await?;
    if asked.is_some_and(|asked| asked >= current(now())) {
        return Ok(false);
    }

    let (rows, sent) = kraken::ask("OHLC", vec![("pair", pair), ("interval", &minutes.to_string())]).await?;
    let rows = rows[pair]
        .as_array()
        .ok_or_else(|| Error::msg("Kraken sent no past prices"))?;
    let traded = rows.iter().filter(|row| row[7].as_i64() != Some(0));
    let candles: Vec<Candle> = traded
        .filter_map(|row| candle(row[0].as_i64()?, [&row[1], &row[2], &row[3], &row[4]], seconds, sent))
        .collect();
    save(pair, minutes, &candles).await?;
    // Kraken's clock, not this server's. If this one is fast, the newest candle is asked for again.
    cache::put(&key, &current(sent), 2.days()).await?;

    Ok(true)
}

pub async fn is_loaded(name: &str, checksum: u32) -> laravel::Result<bool> {
    let checksum = i64::from(checksum);
    let found = db::query!("SELECT COUNT(*) FROM candle_files WHERE name = {name} AND checksum = {checksum}")
        .scalar::<i64>()
        .await?;

    Ok(found.is_some_and(|found| found > 0))
}

/// Loads one of Kraken's files: `start,open,high,low,close,volume,trades` on each line, without a heading.
pub async fn load(name: &str, checksum: u32, pair: &str, minutes: i64, text: &str) -> laravel::Result<Loaded> {
    let now = now();
    let lines = text.lines().count();
    let mut candles: Vec<Candle> = Vec::with_capacity(lines);
    for line in text.lines() {
        let cells: Vec<&str> = line.split(',').collect();
        let read = match cells[..] {
            [start, open, high, low, close, _, _] => start.parse().ok().and_then(|start| {
                let prices = [open, high, low, close].map(Value::from);
                candle(start, prices.each_ref(), minutes * 60, now)
            }),
            _ => None,
        };
        candles.extend(read.filter(|read| candles.last().is_none_or(|last| last.start < read.start)));
    }
    let refused = lines - candles.len();
    // A line or two can be odd. More than that and it isn't the file it should be.
    if candles.is_empty() || refused > lines / 100 {
        return Err(Error::msg(format!(
            "{name} doesn't look like Kraken's prices: {refused} of {lines} lines make no sense"
        )));
    }

    let saved = save(pair, minutes, &candles).await?;
    let checksum = i64::from(checksum);
    db::query!("INSERT OR IGNORE INTO candle_files (name, checksum) VALUES ({name}, {checksum})")
        .insert()
        .await?;

    Ok(Loaded { saved, refused })
}

/// What is in the database, oldest first. Never calls Kraken.
pub async fn saved(pair: &str, minutes: i64) -> laravel::Result<Vec<Candle>> {
    db::query!(
        "SELECT start, open, high, low, close FROM candles
         WHERE pair = {pair} AND interval = {minutes} ORDER BY start"
    )
    .select_as()
    .await
}

async fn finished(pair: &str, minutes: i64) -> laravel::Result<Vec<Candle>> {
    let topped_up = top_up(pair, minutes).await;
    let candles = saved(pair, minutes).await?;
    if let Err(error) = topped_up {
        if candles.is_empty() {
            return Err(error);
        }
        tracing::warn!(%error, pair, minutes, "Using saved prices only");
    }

    Ok(candles)
}

/// Returns how many were new or different.
async fn save(pair: &str, minutes: i64, candles: &[Candle]) -> laravel::Result<u64> {
    struct Row<'a> {
        pair: &'a str,
        minutes: i64,
        candle: Candle,
    }

    let mut saved = 0;
    for (at, batch) in candles.chunks(BATCH).enumerate() {
        if at > 0 {
            task::sleep(20.milliseconds()).await;
        }
        let rows: Vec<Row> = batch.iter().map(|&candle| Row { pair, minutes, candle }).collect();
        saved += db::query!(
            "INSERT INTO candles (pair, interval, start, open, high, low, close)
             VALUES {...rows(pair, minutes, candle.start, candle.open, candle.high, candle.low, candle.close)}
             ON CONFLICT (pair, interval, start) DO UPDATE
             SET open = excluded.open, high = excluded.high, low = excluded.low, close = excluded.close
             WHERE (candles.open, candles.high, candles.low, candles.close)
                IS NOT (excluded.open, excluded.high, excluded.low, excluded.close)"
        )
        .insert()
        .await?
        .rows_affected();
    }

    Ok(saved)
}

/// `None` unless it had finished by `now` and its times and prices make sense.
fn candle(start: i64, prices: [&Value; 4], seconds: i64, now: i64) -> Option<Candle> {
    let [open, high, low, close] = prices.map(|price| broker::held(price).ok());
    let (open, high, low, close) = (open?, high?, low?, close?);
    let sensible = start >= EARLIEST
        && start % seconds == 0
        && start <= now - seconds
        && low >= SMALLEST
        && low <= open.min(close)
        && high >= open.max(close);

    sensible.then_some(Candle {
        start,
        open,
        high,
        low,
        close,
    })
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
