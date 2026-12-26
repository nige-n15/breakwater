// Each test file uses a different part of this.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use app::trading::DAY;
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use sha1::Sha1;

/// A pretend Kraken. USD daily closes decide, GBP quotes are what gets traded.
#[derive(Clone)]
pub struct Market(Arc<Mutex<(Vec<i64>, i64, i64)>>, pub Option<Arc<client::HttpFake>>);

impl Market {
    pub fn new() -> Market {
        Market(Arc::new(Mutex::new((flat(), 40_000, 0))), None)
    }

    pub fn pounds(&self) -> i64 {
        self.0.lock().unwrap().1
    }

    pub fn closes(&self, closes: Vec<i64>) {
        self.0.lock().unwrap().0 = closes;
    }

    pub fn price(&self, pounds: i64) {
        self.0.lock().unwrap().1 = pounds;
    }

    pub fn quote_age(&self, seconds: i64) {
        self.0.lock().unwrap().2 = seconds;
    }

    pub fn reply(&self, request: &Request) -> client::FakeResponse {
        let (closes, price, age) = self.0.lock().unwrap().clone();
        let now = laravel::now().timestamp();
        let url = request.url();
        if !url.contains("pair=") {
            let names = json!({
                "XXBT": { "altname": "XBT" }, "ZGBP": { "altname": "GBP" },
                "XXBTZGBP": { "altname": "XBTGBP", "base": "XXBT", "quote": "ZGBP" },
            });
            return client::response()
                .header("date", &now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
                .json(json!({ "error": [], "result": names }));
        }
        let (pair, result) = if url.contains("OHLC") {
            assert!(url.contains("interval=1440"));
            let pair = if url.contains("pair=XXBTZGBP") {
                "XXBTZGBP"
            } else {
                "XXBTZUSD"
            };
            assert!(pair == "XXBTZGBP" || url.contains("pair=XBTUSD"));
            let today = now.as_second().div_euclid(DAY) * DAY;
            let days = closes.len() as i64;
            let mut rows: Vec<_> = (0..days)
                .map(|i| {
                    json!([
                        today - (days - i) * DAY,
                        "1",
                        closes[i as usize].to_string(),
                        "1",
                        closes[i as usize].to_string(),
                        "1",
                        "1",
                        5
                    ])
                })
                .collect();
            // The unfinished day would flip the signal if it were read.
            rows.push(json!([today, "1", "1", "1", "1", "1", "1", 5]));
            (pair, json!(rows))
        } else {
            assert!(url.contains("pair=XBTGBP") || url.contains("pair=XXBTZGBP"));
            let result = if request.url().contains("AssetPairs") {
                json!({ "status": "online", "lot_decimals": 8, "tick_size": "0.1", "ordermin": "0.00006", "costmin": "0.43" })
            } else {
                json!({ "a": [format!("{}.0", price + 10)], "b": [format!("{price}.0")] })
            };
            ("XXBTZGBP", result)
        };
        let sent = Timestamp::from_second(now.as_second() - age).unwrap();
        client::response()
            .header("date", &sent.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
            .json(json!({ "error": [], "result": { pair: result, "last": 1 } }))
    }
}

pub fn flat() -> Vec<i64> {
    vec![50_000; 400]
}

pub fn ending(last: i64) -> Vec<i64> {
    let mut closes = flat();
    closes[399] = last;
    closes
}

/// What the person's authenticator app would show, worked out separately from the app's own code.
pub fn phone(key: &str) -> String {
    let bits: String = key
        .chars()
        .map(|letter| "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".find(letter).unwrap())
        .map(|five| format!("{five:05b}"))
        .collect();
    let bytes: Vec<u8> = (0..bits.len() / 8)
        .map(|at| u8::from_str_radix(&bits[at * 8..at * 8 + 8], 2).unwrap())
        .collect();
    let step = laravel::now().timestamp().as_second() / 30;
    let mut mac = Hmac::<Sha1>::new_from_slice(&bytes).unwrap();
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let at = usize::from(digest[19] & 15);
    let number = digest[at..at + 4]
        .iter()
        .fold(0_u64, |all, &byte| all << 8 | u64::from(byte));
    format!("{:06}", (number & 0x7fff_ffff) % 1_000_000)
}
