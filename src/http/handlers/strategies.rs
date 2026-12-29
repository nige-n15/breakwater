//! Named strategies. Nothing here changes automatic trading. Using one, or changing the one in use, is an ordinary
//! save in `trading.rs`, so taking more risk always needs its code and its wait.

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use super::trading::check_signals;
use crate::models::{Bot, ReadyMade, Rules, Strategy, Trader, User};
use crate::trading::sense::Finding;
use crate::trading::{pilot, sense};

#[laravel::input]
#[validate(authenticated)]
pub struct NewStrategy {
    #[validate(bail, required, max_length(40), unique(Strategy::name), label = "name")]
    name: String,
    /// Everything on the Trading page. Only the part that says when to trade is kept.
    rules: Rules,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    #[validate(bail, max_length(40), unique(Strategy::name, ignore = route), label = "name")]
    name: Option<String>,
    rules: Option<Rules>,
}

/// A live bot that follows a strategy.
#[derive(Serialize)]
struct Following {
    id: i64,
    name: String,
    /// When the riskier part of a change to it starts.
    waiting: Option<i64>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Page> {
    let trader = Trader::current().await?;
    let rules = trader.asked().await?;
    let strategies = Strategy::query().order_by(Strategy::id).get().await?;
    let mut bots: HashMap<i64, Vec<String>> = HashMap::new();
    for bot in Bot::query().order_by(Bot::id).get().await? {
        bots.entry(bot.strategy_id).or_default().push(bot.name);
    }
    let mut using: HashMap<i64, Vec<Following>> = HashMap::new();
    for bot in Trader::live().await? {
        if let Some(strategy) = bot.strategy_id {
            using.entry(strategy).or_default().push(Following {
                id: bot.id,
                waiting: bot.waiting().map(|(_, at)| at),
                name: bot.name,
            });
        }
    }
    let fee = pilot::settings()?.fee_bps;
    let findings: HashMap<i64, Vec<Finding>> = strategies
        .iter()
        .map(|one| (one.id, sense::review(&rules.with_signals(&one.signals), fee)))
        .collect();

    Ok(inertia::render(
        "Strategies",
        props! {
            colours => &user.colours,
            canChange => !user.read_only,
            strategies => strategies,
            findings => findings,
            breakEven => sense::percent(sense::break_even_bps(fee)),
            // The live bots that follow each one. Those are changed on the Trading page only.
            using => using,
            // The practice bots that follow each one. They pick up any change to it.
            bots => bots,
            ready => ReadyMade::all(),
            most => Strategy::MOST,
            rules => &rules,
        },
    ))
}

pub async fn store(user: Authenticated<User>, form: Valid<NewStrategy>) -> laravel::Result<Redirect> {
    let Valid(NewStrategy { name, rules }) = form;
    check_signals(&rules, &[])?;
    check_room().await?;
    let strategy = create!(Strategy {
        name: name,
        signals: rules.signals()
    })
    .await?;
    tracing::info!(user = user.id, strategy = strategy.id, "Strategy saved");

    Ok(Redirect::back())
}

pub async fn update(
    user: Authenticated<User>,
    mut strategy: Strategy,
    form: Valid<Change>,
) -> laravel::Result<Redirect> {
    let Valid(Change { name, rules }) = form;
    if let Some(rules) = &rules {
        check_signals(rules, &[rules.with_signals(&strategy.signals)])?;
        if !Trader::following(strategy.id).await?.is_empty() {
            invalid!(strategy => "Automatic trading uses this one. Change it with Save settings.");
        }
    }
    if let Some(name) = name {
        update!(strategy { name: name }).await?;
    }
    if let Some(rules) = rules {
        update!(strategy {
            signals: rules.signals()
        })
        .await?;
    }
    tracing::info!(user = user.id, strategy = strategy.id, "Strategy changed");

    Ok(Redirect::back())
}

pub async fn destroy(user: Authenticated<User>, strategy: Strategy) -> laravel::Result<Redirect> {
    if !Trader::following(strategy.id).await?.is_empty() {
        invalid!(strategy => "Automatic trading uses this one. Choose another for it first.");
    }
    if let Some(bot) = Bot::query().filter(Bot::strategy_id.eq(strategy.id)).first().await? {
        invalid!(strategy => format!("The practice bot “{}” uses this one. Delete the bot first.", bot.name));
    }
    tracing::info!(user = user.id, strategy = strategy.id, "Strategy deleted");
    strategy.delete().await?;

    Ok(Redirect::back())
}

pub(super) async fn check_room() -> laravel::Result<()> {
    if Strategy::query().count().await? >= Strategy::MOST {
        invalid!(name => format!("You can keep {} strategies. Delete one first.", Strategy::MOST));
    }

    Ok(())
}
