//! The settings that decide when automatic trading opens and closes a trade.

use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::{Position, Rules, Suggestion, Trader, TraderOrder, User, Watch};
use crate::trading::markets::money;
use crate::trading::{CHECK_MINUTES, DAY, SCALE, broker, portfolio};
use crate::two_factor;

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    #[validate(required)]
    pub(super) rules: Rules,
    /// Only for a riskier change.
    #[validate(max_length(40))]
    code: Option<String>,
}

#[derive(Serialize)]
struct Choice {
    code: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Waiting<'a> {
    rules: &'a Rules,
    at: i64,
}

/// From the assistant. Filled in on the page, and saved only if the person presses Save.
#[derive(Serialize)]
struct Suggested<'a> {
    id: i64,
    rules: &'a Rules,
    /// By setting, in the assistant's own words.
    reasons: &'a BTreeMap<String, String>,
}

#[derive(Serialize)]
struct Done {
    id: i64,
    time: i64,
    side: String,
    coin: String,
    name: String,
    /// `None` until Kraken has said what happened.
    amount: Option<String>,
    why: String,
    note: Option<String>,
}

pub async fn edit(user: Authenticated<User>) -> laravel::Result<Page> {
    let trader = Trader::current().await?;
    let rules = trader.rules_now().await?;
    let watch = Watch::current().await?;
    // Only watched coins can be added, so a coin is seen on the desk before it is traded.
    let waiting = trader.waiting();
    let later = waiting.map(|(rules, _)| rules.coins.clone()).unwrap_or_default();
    let mut codes = rules.coins.clone();
    for code in later.into_iter().chain(watch.coins.to_vec()) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    let coins: Vec<Choice> = codes
        .into_iter()
        .map(|code| Choice {
            name: portfolio::friendly(&code),
            code,
        })
        .collect();
    let suggestion = Suggestion::waiting_for(&user, &trader.asked().await?).await?;
    let orders = TraderOrder::query()
        .filter(TraderOrder::filled.gt(0) | TraderOrder::state.eq("sent"))
        .order_by(TraderOrder::id.desc())
        .limit(10)
        .get()
        .await?;

    Ok(inertia::render(
        "Trading",
        props! {
            colours => &user.colours,
            canChange => !user.read_only,
            hasTwoFactor => user.has_two_factor(),
            rules => &rules,
            waiting => waiting.map(|(rules, at)| Waiting { rules, at }),
            suggestion => suggestion.as_ref().map(|one| Suggested {
                id: one.id,
                rules: &one.rules,
                reasons: &one.reasons,
            }),
            coins => coins,
            buying => trader.buying,
            lostOut => trader.lost_out,
            halted => &trader.halted,
            problem => &trader.problem,
            started => trader.started_at.is_some(),
            holding => Position::query().exists().await?,
            // Pounds. No page can change it.
            cap => broker::limit().ok().map(|cap| cap / SCALE),
            nextCheck => trader.checked_at.map(|at| at + CHECK_MINUTES * 60),
            made => trader.started_at.map(|_| trader.made as f64 / SCALE as f64),
            orders => orders.into_iter().map(done).collect::<Vec<_>>(),
        },
    ))
}

/// Safer changes start at once. Riskier ones need a code and wait a day, so nobody loosens a limit in the heat of
/// the moment.
pub async fn update(Authenticated(user): Authenticated<User>, form: Valid<Change>) -> laravel::Result<Redirect> {
    let Valid(Change { rules: new, code }) = form;
    check(&new).await?;
    let mut trader = Trader::current().await?;
    let now = laravel::now().timestamp().as_second();
    let current = trader.rules_now().await?;

    if !trader.delays(&current, &new) {
        update!(trader {
            rules: Some(new),
            next_rules: None::<Rules>,
            next_at: None::<i64>
        })
        .await?;
    } else {
        let waited = trader.already_waiting(&new);
        if waited.is_none() {
            confirm(&user, code.as_deref()).await?;
        }
        update!(trader {
            rules: Some(current.with_safer_parts_of(&new)),
            next_rules: Some(new),
            next_at: Some(waited.unwrap_or(now + DAY))
        })
        .await?;
    }
    Suggestion::forget(user.id).await?;
    tracing::info!(user = user.id, rules = ?trader.rules, next = ?trader.next_rules, "Automatic trading settings changed");

    Ok(Redirect::back())
}

/// What one setting's own limits can't see.
pub(crate) async fn check(rules: &Rules) -> laravel::Result<()> {
    if [rules.above_average, rules.calm, rules.dip, rules.greed]
        .iter()
        .all(Option::is_none)
    {
        invalid!("rules.above_average" => "Keep at least one of these on, or it would buy all the time.");
    }
    if rules.biggest_buy > rules.most_a_day {
        invalid!("rules.biggest_buy" => "One buy can't be more than your limit for a day.");
    }
    if rules.most_in_one > rules.most_in_coins {
        invalid!("rules.most_in_one" => "One coin can't be more than your limit for all coins.");
    }
    let names = portfolio::names().await.map_err(super::markets::unavailable)?;
    if let Some(coin) = rules
        .coins
        .iter()
        .find(|coin| names.market(coin, &rules.currency).is_none())
    {
        let name = portfolio::friendly(coin);
        invalid!("rules.coins" => format!("Kraken has no market for {name} in that currency."));
    }

    Ok(())
}

/// Passes only for someone with two-step sign-in and a code that works.
pub(super) async fn confirm(user: &User, code: Option<&str>) -> laravel::Result<()> {
    if !user.has_two_factor() {
        invalid!(code => "Set up two-step sign-in first.");
    }
    let Some(code) = code.map(str::trim).filter(|code| !code.is_empty()) else {
        invalid!(code => "Type the 6 digits in your authenticator app.");
    };
    if let Some(problem) = two_factor::check(user, code).await?.problem() {
        invalid!(code => problem);
    }

    Ok(())
}

fn done(order: TraderOrder) -> Done {
    Done {
        id: order.id,
        time: order.sent_at,
        name: portfolio::friendly(&order.coin),
        amount: (order.state != "sent").then(|| money(order.pounds, "GBP", 2)),
        side: order.side,
        coin: order.coin,
        why: order.why,
        note: order.note,
    }
}
