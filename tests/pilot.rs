use std::sync::{Arc, Mutex};

use app::models::{Control, Mark, Pot, Trade, User};
use app::trading::{DAY, SCALE, pilot};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

/// A pretend Kraken. USD daily closes decide, GBP quotes are what gets traded.
#[derive(Clone)]
struct Market(Arc<Mutex<(Vec<i64>, i64, i64)>>, Option<Arc<client::HttpFake>>);

impl Market {
    fn closes(&self, closes: Vec<i64>) {
        self.0.lock().unwrap().0 = closes;
    }

    fn price(&self, pounds: i64) {
        self.0.lock().unwrap().1 = pounds;
    }

    fn quote_age(&self, seconds: i64) {
        self.0.lock().unwrap().2 = seconds;
    }

    fn reply(&self, request: &Request) -> client::FakeResponse {
        let (closes, price, age) = self.0.lock().unwrap().clone();
        let now = laravel::now().timestamp();
        let (pair, result) = if request.url().contains("OHLC") {
            assert!(request.url().contains("pair=XBTUSD") && request.url().contains("interval=1440"));
            let today = now.as_second().div_euclid(DAY) * DAY;
            let days = closes.len() as i64;
            let mut rows: Vec<_> = (0..days)
                .map(|i| {
                    json!([
                        today - (days - i) * DAY,
                        "1",
                        "1",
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
            ("XXBTZUSD", json!(rows))
        } else {
            assert!(request.url().contains("pair=XBTGBP"));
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

/// Five past midnight on 10 June 2026, with buying switched on and a flat market.
async fn market(app: &Application) -> laravel::Result<Market> {
    app.travel_to("2026-06-10T00:05:00Z".parse::<Timestamp>().unwrap());
    let mut market = Market(Arc::new(Mutex::new((flat(), 40_000, 0))), None);
    let replies = market.clone();
    // Real requests come back as soon as the fake is dropped, so the market keeps it.
    let http = client::fake()
        .with("api.kraken.com/*", move |request: &Request| replies.reply(request))
        .prevent_stray_requests();
    market.1 = Some(Arc::new(http));
    buying(true).await?;
    Ok(market)
}

fn flat() -> Vec<i64> {
    vec![50_000; 200]
}

fn ending(last: i64) -> Vec<i64> {
    let mut closes = flat();
    closes[199] = last;
    closes
}

async fn buying(on: bool) -> laravel::Result<()> {
    let mut control = Control::find_or_fail(1).await?;
    laravel::model::update!(control { buying: on }).await?;
    Ok(())
}

async fn pots() -> laravel::Result<Vec<Pot>> {
    Pot::query().order_by(Pot::size).get().await
}

async fn trades(side: &str) -> laravel::Result<u64> {
    Trade::query().filter(Trade::side.eq(side)).count().await
}

#[laravel::test]
async fn buys_each_pot_at_its_own_size_after_a_close_above_the_average(app: Application) -> laravel::Result<()> {
    let market = market(&app).await?;
    market.closes(ending(50_001));
    pilot::tick().await?;

    let pots = pots().await?;
    assert_eq!(
        pots.iter().map(|p| (p.size, p.max_drop)).collect::<Vec<_>>(),
        [(25, 35), (55, 50)]
    );
    for pot in &pots {
        let spent = 200 * SCALE - pot.cash;
        let share = 2 * pot.size * SCALE;
        assert!(spent <= share && spent > share - SCALE / 100);
    }
    app.travel(5.minutes());
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 2);
    assert_eq!(Mark::query().count().await?, 2);
    Ok(())
}

#[laravel::test]
async fn stays_in_cash_when_the_close_is_not_above_the_average(app: Application) -> laravel::Result<()> {
    let _market = market(&app).await?;
    pilot::tick().await?;
    assert_eq!(Trade::query().count().await?, 0);
    assert!(pots().await?.iter().all(|pot| pot.cash == 200 * SCALE));
    Ok(())
}

#[laravel::test]
async fn sells_the_day_after_a_close_below_the_average(app: Application) -> laravel::Result<()> {
    let market = market(&app).await?;
    market.closes(ending(50_001));
    pilot::tick().await?;
    market.closes(ending(49_999));
    app.travel(6.hours());
    pilot::tick().await?;
    assert_eq!(trades("Sell").await?, 0);
    app.travel(18.hours());
    pilot::tick().await?;
    assert_eq!(trades("Sell").await?, 2);
    assert!(pots().await?.iter().all(|pot| pot.units == 0));
    Ok(())
}

#[laravel::test]
async fn a_buy_held_back_by_a_pause_happens_once_resumed(app: Application) -> laravel::Result<()> {
    let market = market(&app).await?;
    buying(false).await?;
    pilot::tick().await?;
    assert!(pots().await?.is_empty());

    buying(true).await?;
    pilot::tick().await?;
    app.travel(1.day());
    market.closes(ending(50_001));
    buying(false).await?;
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 0);
    buying(true).await?;
    app.travel(5.minutes());
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 2);
    Ok(())
}

#[laravel::test]
async fn a_pot_locks_at_its_own_drop_limit_until_unlocked_by_hand(app: Application) -> laravel::Result<()> {
    let market = market(&app).await?;
    market.closes(ending(50_001));
    pilot::tick().await?;
    // Bitcoin loses 95%. The 55% pot falls about 52% and the 25% pot about 24%.
    market.price(2_000);
    app.travel(5.minutes());
    pilot::tick().await?;
    assert_eq!(
        pots().await?.iter().map(|p| p.locked).collect::<Vec<_>>(),
        [false, true]
    );

    app.command("pilot:unlock 25").await.assert_failed();
    app.command("pilot:unlock 55")
        .expects_confirmation("The 55% pot hit its drop limit. Let it buy again?", true)
        .await
        .assert_successful();
    app.travel(5.minutes());
    pilot::tick().await?;
    assert!(pots().await?.iter().all(|pot| !pot.locked));
    Ok(())
}

#[laravel::test]
async fn refuses_gaps_in_history_and_stale_or_future_quotes(app: Application) -> laravel::Result<()> {
    let market = market(&app).await?;
    market.closes(vec![50_000; 150]);
    assert!(pilot::tick().await.is_err());
    market.closes(ending(50_001));
    for age in [91, -1] {
        market.quote_age(age);
        assert!(pilot::tick().await.is_err());
    }
    assert!(pots().await?.is_empty());
    market.quote_age(90);
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 2);
    Ok(())
}

#[laravel::test]
async fn the_home_page_shows_the_pots_the_reason_and_the_worst_case(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let market = market(&app).await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Home")
        .has_count("pots", 0);

    market.closes(ending(50_001));
    app.tick("pilot").await?;
    let page = app.get("/").acting_as(&user).await.assert_ok().assert_inertia();
    page.equals("signal.rising", true)
        .equals("stale", false)
        .equals("pots.1.size", 55)
        .equals("pots.1.lockAt", 100.0)
        .equals("stopped", false)
        .equals("floor", 312.0)
        .has_count("market", 120)
        .has_count("trades", 2);
    app.travel(1.hour());
    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("stale", true);
    Ok(())
}

#[laravel::test]
async fn the_fund_sells_everything_at_its_floor_and_stays_out_until_restarted_by_hand(
    app: Application,
) -> laravel::Result<()> {
    let market = market(&app).await?;
    market.closes(ending(50_001));
    pilot::tick().await?;
    // Together the pots lose just under 22%, then just over.
    market.price(18_500);
    app.travel(5.minutes());
    pilot::tick().await?;
    assert_eq!(trades("Sell").await?, 0);
    market.price(17_500);
    app.travel(5.minutes());
    pilot::tick().await?;
    assert_eq!(trades("Sell").await?, 2);
    assert!(pots().await?.iter().all(|pot| pot.units == 0));
    assert!(Control::find_or_fail(1).await?.stopped);

    // Neither a new day nor the resume button gets round it.
    buying(true).await?;
    app.travel(1.day());
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 2);

    app.command("fund:restart")
        .expects_confirmation("The fund hit its floor and sold everything. Start buying again?", true)
        .await
        .assert_successful();
    app.travel(1.day());
    pilot::tick().await?;
    assert_eq!(trades("Buy").await?, 4);
    // The floor now counts from the lower value, so it has not tripped again.
    assert!(!Control::find_or_fail(1).await?.stopped);
    app.command("fund:restart").await.assert_failed();
    Ok(())
}
