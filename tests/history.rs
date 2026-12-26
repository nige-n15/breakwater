//! Past prices: loading Kraken's files, and keeping them current. Every price here is made up.

use std::sync::{Arc, Mutex};

use app::trading::archive::checksum;
use app::trading::history::{self, Candle, DAILY, Gap, HOURLY};
use app::trading::{DAY, SCALE};
use laravel::db;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const BTC: &str = "XXBTZGBP";
/// 10 June 2026.
const TODAY: i64 = 1_781_049_600;

/// Kraken's public API and its downloads.
#[derive(Clone, Default)]
struct Kraken {
    /// What the API has, as (start, price, trades).
    rows: Arc<Mutex<Vec<(i64, i64, i64)>>>,
    down: Arc<Mutex<bool>>,
    /// Downloads by the end of their address.
    archives: Vec<(&'static str, Vec<u8>)>,
}

impl Kraken {
    fn open(&self) -> HttpFake {
        let kraken = self.clone();

        client::fake()
            .with("*", move |request: &Request| kraken.reply(request))
            .prevent_stray_requests()
    }

    fn reply(&self, request: &Request) -> FakeResponse {
        let url = request.url();
        if url.contains("support.kraken.com") {
            let links: String = self
                .archives
                .iter()
                .map(|(name, _)| format!("<a href=\"{LINK}{name}\">{LINK}{name}</a>"))
                .collect();
            return client::response().body(format!("{links}<a href=\"{LINK}../../other.zip\">"));
        }
        if let Some(name) = url.strip_prefix(LINK) {
            let (_, bytes) = self.archives.iter().find(|archive| archive.0 == name).unwrap();
            let Some(range) = request.header("range") else {
                return client::response().header("content-length", &bytes.len().to_string());
            };
            let (from, to) = range.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
            let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
            return client::response().status(206).body(bytes[from..=to].to_vec());
        }
        if *self.down.lock().unwrap() {
            return client::response().status(502);
        }

        let result = if url.contains("OHLC") {
            let rows: Vec<Value> = self
                .rows
                .lock()
                .unwrap()
                .iter()
                .map(|(start, price, trades)| {
                    let price = price.to_string();
                    json!([start, price, price, price, price, price, "1", trades])
                })
                .collect();
            json!({ BTC: rows, "last": 0 })
        } else if url.contains("AssetPairs") {
            json!({ BTC: { "altname": "XBTGBP", "base": "XXBT", "quote": "ZGBP" } })
        } else {
            json!({ "XXBT": { "altname": "XBT" }, "ZGBP": { "altname": "GBP" } })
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

    fn set(&self, rows: Vec<(i64, i64, i64)>) {
        *self.rows.lock().unwrap() = rows;
    }
}

const LINK: &str = "https://assets.kraken.com/marketing/institutions/Kraken_OHLCVT_";

fn asked(http: &HttpFake, part: &str) -> usize {
    http.sent()
        .iter()
        .filter(|request| request.url().contains(part))
        .count()
}

fn midday(app: &Application) {
    app.travel_to(Timestamp::from_second(TODAY + DAY / 2).unwrap());
}

fn flat(start: i64, price: i64) -> Candle {
    let price = price * SCALE;

    Candle {
        start,
        open: price,
        high: price,
        low: price,
        close: price,
    }
}

/// A zip as Kraken makes them. `large` keeps the figures where archives over 4 GB have them.
fn zip(files: &[(&str, &str)], large: bool) -> Vec<u8> {
    let (mut zip, mut list) = (Vec::new(), Vec::new());
    for (at, (name, text)) in files.iter().enumerate() {
        // Kraken compresses every file, but storing one as it is is also allowed.
        let (method, packed) = match at % 2 {
            0 => (8_u16, miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6)),
            _ => (0, text.as_bytes().to_vec()),
        };
        let start = zip.len() as u64;
        let mut about = Vec::new();
        about.extend(method.to_le_bytes());
        about.extend([0; 4]);
        about.extend(checksum(text.as_bytes()).to_le_bytes());
        about.extend((packed.len() as u32).to_le_bytes());
        about.extend((text.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());

        zip.extend(b"PK\x03\x04\x14\0\0\0");
        zip.extend(&about);
        zip.extend([0; 2]);
        zip.extend(name.as_bytes());
        zip.extend(&packed);

        list.extend(b"PK\x01\x02\x14\0\x14\0\0\0");
        list.extend(&about);
        list.extend(if large { 12_u16 } else { 0 }.to_le_bytes());
        list.extend([0; 10]);
        list.extend(if large { u32::MAX } else { start as u32 }.to_le_bytes());
        list.extend(name.as_bytes());
        if large {
            list.extend([1, 0, 8, 0]);
            list.extend(start.to_le_bytes());
        }
    }

    let (at, length) = (zip.len() as u64, list.len() as u64);
    zip.extend(list);
    if large {
        zip.extend(b"PK\x06\x06");
        zip.extend([0; 36]);
        zip.extend(length.to_le_bytes());
        zip.extend(at.to_le_bytes());
    }
    zip.extend(b"PK\x05\x06");
    zip.extend([0; 8]);
    zip.extend((length as u32).to_le_bytes());
    zip.extend(if large { u32::MAX } else { at as u32 }.to_le_bytes());
    zip.extend([0; 2]);

    zip
}

fn lines(candles: &[(i64, i64)]) -> String {
    candles
        .iter()
        .map(|(start, price)| format!("{start},{price}.5,{price}.9,{price}.1,{price}.5,1.25,3\n"))
        .collect()
}

#[laravel::test]
async fn past_prices_work_before_anything_is_imported(app: Application) -> laravel::Result<()> {
    midday(&app);
    let kraken = Kraken::default();
    let http = kraken.open();
    kraken.set(vec![
        (TODAY - 4 * DAY, 100, 5),
        (TODAY - 3 * DAY, 110, 5),
        // Kraken makes one up when nobody traded.
        (TODAY - 2 * DAY, 110, 0),
        (TODAY - DAY, 120, 5),
        // Still going.
        (TODAY, 130, 5),
    ]);

    let days = history::daily(BTC).await?;
    assert_eq!(
        days,
        [
            flat(TODAY - 4 * DAY, 100),
            flat(TODAY - 3 * DAY, 110),
            flat(TODAY - DAY, 120)
        ]
    );
    assert_eq!(
        history::gaps(&days, DAILY),
        [Gap {
            start: TODAY - 2 * DAY,
            missing: 1
        }]
    );
    history::daily(BTC).await?;
    assert_eq!(asked(&http, "OHLC"), 1);

    // The next day adds one, and keeps days Kraken no longer sends.
    app.travel(1.day());
    kraken.set(vec![(TODAY, 135, 5), (TODAY + DAY, 1, 5)]);
    assert_eq!(
        history::daily(BTC).await?[2..],
        [flat(TODAY - DAY, 120), flat(TODAY, 135)]
    );

    // Without Kraken there are still the saved ones, but never an empty answer.
    app.travel(1.day());
    *kraken.down.lock().unwrap() = true;
    assert_eq!(history::daily(BTC).await?.len(), 4);
    assert!(history::hourly(BTC).await.is_err());
    Ok(())
}

#[laravel::test]
async fn the_daily_timer_tops_up_only_what_is_saved(app: Application) -> laravel::Result<()> {
    midday(&app);
    let kraken = Kraken::default();
    let http = kraken.open();
    history::tick().await?;
    http.assert_nothing_sent();

    kraken.set(vec![(TODAY, 100, 5)]);
    history::hourly(BTC).await?;
    app.travel(1.day());
    kraken.set(vec![(TODAY + DAY, 110, 5)]);
    history::tick().await?;
    assert_eq!(
        history::saved(BTC, HOURLY).await?,
        [flat(TODAY, 100), flat(TODAY + DAY, 110)]
    );
    Ok(())
}

#[laravel::test]
async fn imports_only_the_wanted_files_and_never_the_same_one_twice(app: Application) -> laravel::Result<()> {
    midday(&app);
    let day = |ago: i64| TODAY - ago * DAY;
    let (days, hours) = (
        lines(&[(day(900), 100), (day(899), 110)]),
        lines(&[(day(900), 100), (day(900) + 7200, 105)]),
    );
    let whole = zip(
        &[
            ("../../XBTGBP_1440.csv", "not this one"),
            ("XBTGBP_1440.csv", &days),
            ("XBTGBP_60.csv", &hours),
            ("NOPEGBP_60.csv", "nor this"),
        ],
        true,
    );
    // The full archive is cut into parts without regard to what is where.
    let (first, second) = whole.split_at(whole.len() / 3);
    let quarter = zip(
        &[("XBTGBP_1440.csv", &lines(&[(day(899), 111), (day(800), 120)]))],
        false,
    );
    let kraken = Kraken {
        archives: vec![
            ("2026Q1.zip", quarter),
            ("Full.zip.part01", second.to_vec()),
            ("Full.zip.part00", first.to_vec()),
        ],
        ..Kraken::default()
    };
    let http = kraken.open();
    kraken.set(vec![(day(1), 200, 5)]);

    app.command("prices:import")
        .await
        .assert_successful()
        .assert_output_contains("Full/XBTGBP_1440.csv: 2 new")
        .assert_output_contains("Full/XBTGBP_60.csv: 2 new")
        // Newer archives win.
        .assert_output_contains("2026Q1/XBTGBP_1440.csv: 2 new")
        .assert_output_contains("XBTGBP_1440.csv: 4 candles, 2023-12-23 00:00 to 2026-06-09 00:00");

    let saved = history::daily(BTC).await?;
    assert_eq!(
        saved.iter().map(|day| day.close / SCALE).collect::<Vec<_>>(),
        [100, 111, 120, 200]
    );
    assert_eq!(saved[0].low, 10_010_000_000);
    assert_eq!(
        history::gaps(&history::hourly(BTC).await?[..2], HOURLY),
        [Gap {
            start: day(900) + 3600,
            missing: 1
        }]
    );

    let downloads = asked(&http, ".zip");
    app.command("prices:import")
        .await
        .assert_successful()
        .assert_output_missing("new");
    // Sizes and lists of contents again, but none of the three files.
    assert!(asked(&http, ".zip") - downloads <= downloads - 3);
    Ok(())
}

#[laravel::test]
async fn a_damaged_archive_loads_nothing(app: Application) -> laravel::Result<()> {
    midday(&app);
    let mut damaged = zip(
        &[("other", ""), ("XBTGBP_1440.csv", &lines(&[(TODAY - DAY, 100)]))],
        false,
    );
    let at = damaged.windows(5).position(|bytes| bytes == b"100.5").unwrap();
    damaged[at] = b'9';
    let kraken = Kraken {
        archives: vec![("2026Q1.zip", damaged)],
        ..Kraken::default()
    };
    let _http = kraken.open();

    app.command("prices:import").await.assert_failed();
    assert!(history::saved(BTC, DAILY).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn imports_a_folder_and_leaves_out_lines_that_make_no_sense(app: Application) -> laravel::Result<()> {
    midday(&app);
    let kraken = Kraken::default();
    let _http = kraken.open();
    let folder = std::env::temp_dir().join(format!("breakwater-history-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("XBTGBP_1440.csv");
    let import = format!("prices:import --folder={}", folder.display());

    app.command(&import).await.assert_failed();

    let good: Vec<(i64, i64)> = (1..=200).rev().map(|ago| (TODAY - ago * DAY, 100)).collect();
    // The high is below the low.
    let odd = format!("{}{},100,90,95,100,1,1\n", lines(&good[..199]), TODAY - DAY);
    std::fs::write(&path, odd)?;
    app.command(&import)
        .await
        .assert_successful()
        .assert_output_contains("199 new, 1 lines left out");
    assert_eq!(db::table("candles").count().await?, 199);

    for wrong in [
        "start,open,high,low,close,volume,trades\n".to_owned(),
        lines(&[(TODAY - DAY + 60, 100)]),
        lines(&[(TODAY, 100)]),
        format!("{},1,1,0,1,1,1\n", TODAY - DAY),
        format!("{},1,1,1\n", TODAY - DAY),
    ] {
        std::fs::write(&path, wrong)?;
        app.command(&import).await.assert_failed();
    }
    assert_eq!(db::table("candles").count().await?, 199);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
