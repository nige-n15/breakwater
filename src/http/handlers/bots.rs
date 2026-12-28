//! Bots that trade pretend money, beside a short look at the live ones. Those are set up in `trading.rs` and
//! `live_bots.rs`.

use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use serde::Serialize;

use super::past_prices::unavailable;
use super::trading::{self, Choice, check, choices};
use crate::models::{Bot, BotPosition, BotTrade, LiveLimit, Position, Rules, Strategy, Trader, User};
use crate::trading::markets::money;
use crate::trading::verdict::{Answer, Verdict};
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
    rules: Rules,
    coins: Vec<Choice>,
    holding: Vec<String>,
    test: Verdict,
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
#[serde(rename_all = "camelCase")]
struct Real {
    id: i64,
    name: String,
    on: bool,
    lost_out: bool,
    strategy: Option<String>,
    /// The ones in force now.
    rules: Rules,
    coins: Vec<Choice>,
    holding: Vec<String>,
    trades: Vec<trading::Done>,
    /// Pounds made or lost on closed trades. `None` until it is first switched on.
    made: Option<f64>,
}

/// What they may lose together.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Together {
    max_loss: Option<i64>,
    waiting: Option<Later>,
    lost_out: bool,
    halted: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Later {
    max_loss: i64,
    at: i64,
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
    let held = Position::query().order_by(Position::id).get().await?;
    let mut real = Vec::new();
    for one in Trader::live().await? {
        let rules = one.rules_now().await?;
        real.push(Real {
            strategy: name(one.strategy_id),
            coins: rules.coins.iter().cloned().map(Choice::from).collect(),
            rules,
            trades: trading::latest(one.id).await?,
            holding: held
                .iter()
                .filter(|held| held.trader_id == one.id)
                .map(|held| portfolio::friendly(&held.coin))
                .collect(),
            made: one.started_at.map(|_| one.made as f64 / SCALE as f64),
            id: one.id,
            name: one.name,
            on: one.buying,
            lost_out: one.lost_out,
        });
    }
    let limit = LiveLimit::current().await?;
    let together = Together {
        max_loss: limit.now(),
        waiting: limit.waiting().map(|(max_loss, at)| Later { max_loss, at }),
        lost_out: limit.lost_out,
        halted: trader.halted.clone(),
    };
    let taken: Vec<String> = Trader::taken(None).await?.into_iter().map(|(coin, _)| coin).collect();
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
            together => together,
            hasTwoFactor => user.has_two_factor(),
            // Coins live bots trade already, so a new one can't.
            taken => taken,
            mostReal => Trader::MOST,
            coins => choices(&rules, []).await?,
            strategies => &strategies,
            // What a new one starts with, in the currency with the most cash.
            rules => &rules,
            mostCash => portfolio::most_cash().await?,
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
    let Some(test) = bots::judge(&rules, pounds).await.map_err(unavailable)? else {
        invalid!(test => "There aren't enough past prices for those coins to test it.");
    };
    if test.answer == Answer::LostMoney && anyway != Some(true) {
        invalid!(lost => test.summary);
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
        rules: strategy.map_or_else(|| bot.rules.clone(), |one| bot.rules_with(one)),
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
