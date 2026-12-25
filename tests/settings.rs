mod support;

use std::sync::Arc;

use app::models::{Fund, Settings, User};
use app::trading::{SCALE, pilot};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use support::{Market, flat};

const TESTED: [(&str, &str); 6] = [
    ("average_days", "50"),
    ("size", "25"),
    ("max_loss", "22"),
    ("buy_slip", "50"),
    ("sell_slip", "200"),
    ("buys_per_day", "3"),
];

fn with(name: &str, value: &str) -> Vec<(String, String)> {
    TESTED
        .iter()
        .map(|&(key, tested)| (key.into(), if key == name { value } else { tested }.into()))
        .collect()
}

async fn owner() -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user { read_only: false }).await?;
    Ok(user)
}

async fn saved() -> laravel::Result<[i64; 6]> {
    let now = Settings::current().await?;
    Ok([
        now.average_days,
        now.size,
        now.max_loss,
        now.buy_slip,
        now.sell_slip,
        now.buys_per_day,
    ])
}

#[laravel::test]
async fn starts_with_the_tested_settings_and_saves_changes(app: Application) -> laravel::Result<()> {
    assert_eq!(saved().await?, [50, 25, 22, 50, 200, 3]);
    let owner = owner().await?;
    let new = ["100", "40", "30", "80", "300", "5"];
    let form: Vec<_> = TESTED.iter().zip(new).map(|((key, _), value)| (*key, value)).collect();
    app.put("/settings")
        .acting_as(&owner)
        .form(form)
        .await
        .assert_redirect();
    assert_eq!(saved().await?, [100, 40, 30, 80, 300, 5]);
    Ok(())
}

#[laravel::test]
async fn refuses_settings_outside_their_limits(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    for (name, lowest, highest) in [
        ("average_days", 5, 200),
        ("size", 5, 100),
        ("max_loss", 5, 90),
        ("buy_slip", 10, 200),
        ("sell_slip", 50, 1000),
        ("buys_per_day", 1, 10),
    ] {
        for bad in [lowest - 1, highest + 1] {
            app.put("/settings")
                .acting_as(&owner)
                .form(with(name, &bad.to_string()))
                .await
                .assert_invalid(&[name]);
        }
        assert_eq!(saved().await?, [50, 25, 22, 50, 200, 3], "{name}");
        for good in [lowest, highest] {
            app.put("/settings")
                .acting_as(&owner)
                .form(with(name, &good.to_string()))
                .await
                .assert_valid(&[]);
        }
        app.put("/settings")
            .acting_as(&owner)
            .form(TESTED)
            .await
            .assert_valid(&[]);
    }
    Ok(())
}

#[laravel::test]
async fn only_full_access_people_can_change_settings(app: Application) -> laravel::Result<()> {
    app.put("/settings")
        .form(with("size", "40"))
        .await
        .assert_redirect_to("/login");
    let mut viewer = User::factory().create().await?;
    update!(viewer { read_only: true }).await?;
    app.put("/settings")
        .acting_as(&viewer)
        .form(with("size", "40"))
        .await
        .assert_forbidden();
    assert_eq!(saved().await?[1], 25);
    Ok(())
}

#[laravel::test]
async fn a_tighter_loss_limit_cannot_sell_everything_by_surprise(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    create!(Fund {
        id: 1,
        buying: true,
        stopped: false,
        asked_to_stop: false,
        halted: None::<String>,
        problem: None::<String>,
        capital: 200 * SCALE,
        floor_from: 200 * SCALE,
        cash: 180 * SCALE,
        units: 0,
        fees: 0,
        value: 180 * SCALE,
        held: 0,
        started_at: 0,
        marked_at: 0,
    })
    .await?;
    // The fund is down 10%.
    app.put("/settings")
        .acting_as(&owner)
        .form(with("max_loss", "10"))
        .await
        .assert_invalid(&["max_loss"]);
    assert_eq!(saved().await?[2], 22);
    app.put("/settings")
        .acting_as(&owner)
        .form(with("max_loss", "11"))
        .await
        .assert_valid(&[]);
    assert_eq!(saved().await?[2], 11);
    Ok(())
}

#[laravel::test]
async fn the_longest_average_still_has_enough_history(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let mut market = Market::new();
    let replies = market.clone();
    let http = client::fake()
        .with("api.kraken.com/*", move |request: &Request| replies.reply(request))
        .prevent_stray_requests();
    market.1 = Some(Arc::new(http));
    app.put("/settings")
        .acting_as(&owner)
        .form(with("average_days", "200"))
        .await
        .assert_valid(&[]);
    app.put("/buying").acting_as(&owner).form([("on", "1")]).await;
    // Above its 50-day average but below its 200-day one.
    let mut closes = flat();
    closes[200..350].fill(60_000);
    closes[399] = 50_001;
    market.closes(closes);
    pilot::tick().await?;
    assert_eq!(app::models::Trade::query().count().await?, 0);
    app.put("/settings")
        .acting_as(&owner)
        .form(TESTED)
        .await
        .assert_valid(&[]);
    app.travel(1.day());
    let mut closes = flat();
    closes[200..350].fill(60_000);
    closes[399] = 50_001;
    market.closes(closes);
    pilot::tick().await?;
    assert_eq!(app::models::Trade::query().count().await?, 2);
    Ok(())
}
