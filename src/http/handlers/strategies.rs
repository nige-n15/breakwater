//! Named strategies. Changing one that live bots follow changes them too, through the same checks as a save on the
//! Trading page: `approve` and `put` in `trading.rs`. So taking more risk always needs its code and its wait.

use std::collections::HashMap;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use super::trading::{Choice, approve, check_signals, followers, put};
use crate::models::{Bot, ReadyMade, Rules, Strategy, Suggestion, Trader, User};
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
    /// Only for a riskier change to one that real money follows.
    #[validate(max_length(40))]
    code: Option<String>,
    /// They have seen that these lost money on past prices.
    anyway: Option<bool>,
}

/// A live bot that follows a strategy.
#[derive(Serialize)]
struct Following {
    id: i64,
    name: String,
    /// When the riskier part of a change to it starts.
    waiting: Option<i64>,
    /// The settings last saved, to show what a change could lose or make with its own coins and amounts.
    rules: Rules,
    coins: Vec<Choice>,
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
            let rules = bot.asked().await?;
            using.entry(strategy).or_default().push(Following {
                coins: rules.coins.iter().cloned().map(Choice::from).collect(),
                rules,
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
            hasTwoFactor => user.has_two_factor(),
            // The live bots that follow each one. They change with it.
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

/// Live bots that follow it change too. Safer parts start at once, and riskier ones a day later with a code.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut strategy: Strategy,
    form: ValidRequest<Change>,
) -> laravel::Result<Redirect> {
    let (form, request) = form.into_parts();
    let Change {
        name,
        rules,
        code,
        anyway,
    } = form;
    let signals = rules.as_ref().map(Rules::signals);
    let mut changes = Vec::new();
    if let (Some(rules), Some(signals)) = (&rules, &signals) {
        check_signals(rules, &[rules.with_signals(&strategy.signals)])?;
        changes = followers(strategy.id, signals).await?;
    }
    let typed = approve(&request, &user, &changes, code.as_deref(), anyway).await?;

    // All of it or none, so a strategy never differs from what runs it, except while a riskier part waits its day.
    let id = strategy.id;
    db::transaction(async |_| {
        for (trader, new) in &changes {
            put(trader.clone(), new.clone(), Some(id)).await?;
        }
        let name = name.clone().unwrap_or_else(|| strategy.name.clone());
        let signals = signals.clone().unwrap_or_else(|| strategy.signals.clone());
        update!(strategy {
            name: name,
            signals: signals
        })
        .await
    })
    .await?;
    if !changes.is_empty() {
        Suggestion::forget(user.id).await?;
    }
    let bots: Vec<i64> = changes.iter().map(|(trader, _)| trader.id).collect();
    tracing::info!(user = user.id, strategy = id, ?bots, "Strategy changed");

    let saved = Redirect::back();
    Ok(match typed {
        Some(typed) => saved.with_cookie(typed),
        None => saved,
    })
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
