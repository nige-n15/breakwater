//! Bots that trade pretend money. The one that trades real money is set up in `trading.rs`.

use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use serde::Serialize;

use super::past_prices::unavailable;
use super::trading::{Choice, check, choices};
use crate::models::{Bot, BotPosition, BotTrade, Rules, Strategy, Trader, User};
use crate::trading::markets::money;
use crate::trading::past::Past;
use crate::trading::{SCALE, bots, portfolio};

#[laravel::input]
#[validate(authenticated)]
pub struct NewBot {
    #[validate(bail, required, max_length(40), unique(Bot::name), label = "name")]
    name: String,
    #[validate(required, exists(Strategy::id), label = "strategy")]
    strategy: i64,
    /// Pretend pounds.
    #[validate(required, between(10, 100_000), label = "practice money")]
    pounds: i64,
    /// Its coins and amounts. The strategy says when to trade.
    rules: Rules,
    /// They have seen that it lost money on past prices, and want to watch it anyway.
    anyway: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    buying: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BotView {
    id: i64,
    name: String,
    strategy: String,
    strategy_id: i64,
    buying: bool,
    lost_out: bool,
    problem: Option<String>,
    start: f64,
    value: f64,
    since: i64,
    checked: Option<i64>,
    coins: Vec<Choice>,
    holding: Vec<String>,
    test: Past,
    /// What it lost in the test, if it did.
    lost: Option<String>,
    /// Whether its strategy has changed since the test.
    changed: bool,
    trades: Vec<Done>,
}

#[derive(Serialize)]
struct Done {
    id: i64,
    time: i64,
    side: String,
    coin: String,
    name: String,
    amount: String,
    why: String,
}

#[derive(Serialize)]
struct Real {
    on: bool,
    halted: bool,
    strategy: Option<String>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Page> {
    let strategies = Strategy::query().order_by(Strategy::id).get().await?;
    let trader = Trader::current().await?;
    let name = |id: Option<i64>| {
        strategies
            .iter()
            .find(|one| Some(one.id) == id)
            .map(|one| one.name.clone())
    };
    let real = Real {
        on: trader.buying,
        halted: trader.halted.is_some(),
        strategy: name(trader.strategy_id),
    };
    let mut views = Vec::new();
    for bot in Bot::query().order_by(Bot::id).get().await? {
        views.push(view(bot, &strategies).await?);
    }
    let rules = trader.asked().await?;

    Ok(inertia::render(
        "Bots",
        props! {
            colours => &user.colours,
            canChange => !user.read_only,
            bots => views,
            real => real,
            coins => choices(&rules, []).await?,
            strategies => &strategies,
            // What a new one starts with.
            rules => &rules,
        },
    ))
}

/// Tries it on past prices first. One that would have lost money needs a second, deliberate press. Losses
/// are part of the market, so it is a warning and not a ban.
pub async fn store(user: Authenticated<User>, form: Valid<NewBot>) -> laravel::Result<Redirect> {
    let Valid(NewBot {
        name,
        strategy,
        pounds,
        rules,
        anyway,
    }) = form;
    let strategy = Strategy::find_or_fail(strategy).await?;
    let rules = rules.with_signals(&strategy.signals);
    check(&rules, &Trader::current().await?).await?;
    if Bot::query().count().await? >= Bot::MOST {
        invalid!(name => format!("You can have {} practice bots. Delete one first.", Bot::MOST));
    }
    let Some(test) = bots::try_on_past(&rules, pounds).await.map_err(unavailable)? else {
        invalid!(test => "There aren't enough past prices for those coins to test it.");
    };
    if test.lost_money() && anyway != Some(true) {
        invalid!(lost => format!(
            "On past prices this lost {} after fees. Another strategy may do better.",
            money(-test.made, "GBP", 2)
        ));
    }

    let now = laravel::now().timestamp().as_second();
    let capital = pounds * SCALE;
    let bot = create!(Bot {
        name: name,
        strategy_id: strategy.id,
        rules: rules,
        tested: (strategy.signals),
        test: (test),
        buying: true,
        lost_out: false,
        capital: capital,
        cash: capital,
        value: capital,
        made: 0,
        fees: 0,
        started_at: now,
        checked_at: None::<i64>,
        problem: None::<String>,
    })
    .await?;
    tracing::info!(user = user.id, bot = bot.id, "Practice bot started");
    task::spawn(bots::tick());

    Ok(redirect!(index))
}

pub async fn update(mut bot: Bot, form: Valid<Change>) -> laravel::Result<Redirect> {
    if form.buying && bot.lost_out {
        invalid!(bot => "It reached its loss limit. Start a new one instead.");
    }
    update!(bot { buying: form.buying }).await?;

    Ok(Redirect::back())
}

pub async fn destroy(user: Authenticated<User>, bot: Bot) -> laravel::Result<Redirect> {
    tracing::info!(user = user.id, bot = bot.id, "Practice bot deleted");
    bot.delete().await?;

    Ok(Redirect::back())
}

async fn view(bot: Bot, strategies: &[Strategy]) -> laravel::Result<BotView> {
    let strategy = strategies.iter().find(|one| one.id == bot.strategy_id);
    let trades = BotTrade::query()
        .filter(BotTrade::bot_id.eq(bot.id))
        .order_by(BotTrade::id.desc())
        .limit(10)
        .get()
        .await?;
    let holding = BotPosition::query()
        .filter(BotPosition::bot_id.eq(bot.id))
        .order_by(BotPosition::id)
        .get()
        .await?;
    let pounds = |amount: i64| amount as f64 / SCALE as f64;

    Ok(BotView {
        id: bot.id,
        strategy: strategy.map(|one| one.name.clone()).unwrap_or_default(),
        strategy_id: bot.strategy_id,
        changed: strategy.is_some_and(|one| one.signals != bot.tested),
        name: bot.name,
        buying: bot.buying,
        lost_out: bot.lost_out,
        problem: bot.problem,
        start: pounds(bot.capital),
        value: pounds(bot.value),
        since: bot.started_at,
        checked: bot.checked_at,
        coins: bot.rules.coins.iter().cloned().map(Choice::from).collect(),
        holding: holding.iter().map(|one| portfolio::friendly(&one.coin)).collect(),
        lost: bot.test.lost_money().then(|| money(-bot.test.made, "GBP", 2)),
        test: bot.test,
        trades: trades
            .into_iter()
            .map(|one| Done {
                id: one.id,
                time: one.time,
                name: portfolio::friendly(&one.coin),
                amount: money(one.pounds, "GBP", 2),
                side: one.side,
                coin: one.coin,
                why: one.why,
            })
            .collect(),
    })
}
