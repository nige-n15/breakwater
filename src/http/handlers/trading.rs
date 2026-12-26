//! The settings that decide when automatic trading opens and closes a trade.

use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::{Position, Rules, Strategy, Suggestion, Trader, TraderOrder, User, Watch};
use crate::trading::markets::money;
use crate::trading::verdict::Answer;
use crate::trading::{CHECK_MINUTES, DAY, SCALE, broker, guards, pilot, portfolio, protect, sense, trader};
use crate::two_factor;

#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    #[validate(required)]
    pub(super) rules: Rules,
    /// Only for a riskier change.
    #[validate(max_length(40))]
    code: Option<String>,
    /// The strategy to use from now on, if that changed. It is kept the same as these settings.
    #[validate(exists(Strategy::id))]
    strategy: Option<i64>,
    /// They have seen that these lost money on past prices.
    anyway: Option<bool>,
}

#[laravel::query]
pub struct Fill {
    /// A strategy to fill in. Nothing is saved.
    strategy: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct Choice {
    code: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Waiting<'a> {
    rules: &'a Rules,
    at: i64,
}

impl From<String> for Choice {
    fn from(code: String) -> Choice {
        Choice {
            name: portfolio::friendly(&code),
            code,
        }
    }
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

pub async fn edit(user: Authenticated<User>, Query(fill): Query<Fill>) -> laravel::Result<Page> {
    let trader = Trader::current().await?;
    let rules = trader.rules_now().await?;
    let waiting = trader.waiting();
    let later = waiting.map(|(rules, _)| rules.coins.clone()).unwrap_or_default();
    let coins = choices(&rules, later).await?;
    let suggestion = Suggestion::waiting_for(&user, &trader.asked().await?).await?;
    // The page is still useful if Kraken can't be reached to name them.
    let guards = guards::shown()
        .await
        .inspect_err(|error| tracing::warn!(%error, "No stop-losses to show"))
        .unwrap_or_default();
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
            strategies => Strategy::query().order_by(Strategy::id).get().await?,
            using => trader.strategy_id,
            fill => fill.strategy,
            coins => coins,
            buying => trader.buying,
            lostOut => trader.lost_out,
            halted => &trader.halted,
            problem => &trader.problem,
            started => trader.started_at.is_some(),
            holding => Position::query().exists().await?,
            guards => guards,
            // Pounds. No page can change it.
            cap => broker::limit().ok().map(|cap| cap / SCALE),
            nextCheck => trader.checked_at.map(|at| at + CHECK_MINUTES * 60),
            made => trader.started_at.map(|_| trader.made as f64 / SCALE as f64),
            orders => orders.into_iter().map(done).collect::<Vec<_>>(),
        },
    ))
}

/// The coins that can be chosen: any already in use, then the watched ones. Only watched coins can be added, so a coin
/// is seen on the desk before it is traded.
pub(super) async fn choices(rules: &Rules, later: impl IntoIterator<Item = String>) -> laravel::Result<Vec<Choice>> {
    let mut codes = rules.coins.clone();
    for code in later.into_iter().chain(Watch::current().await?.coins.to_vec()) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }

    Ok(codes.into_iter().map(Choice::from).collect())
}

/// Safer changes start at once. Riskier ones need a code and wait a day, so nobody loosens a limit in the heat of
/// the moment.
pub async fn update(Authenticated(user): Authenticated<User>, form: Valid<Change>) -> laravel::Result<Redirect> {
    let Valid(Change {
        rules: new,
        code,
        strategy,
        anyway,
    }) = form;
    let mut trader = Trader::current().await?;
    check(&new, &trader).await?;
    let now = laravel::now().timestamp().as_second();
    let current = trader.settled().await?;
    let strategy_id = strategy.or(trader.strategy_id);
    let signals = new.signals();
    // The first change to wait has the one to go back to.
    let previous = trader.waiting().and(trader.previous_strategy_id).or(trader.strategy_id);

    if !trader.delays(&current, &new) {
        update!(trader {
            rules: Some(new),
            next_rules: None::<Rules>,
            next_at: None::<i64>,
            strategy_id: strategy_id,
            previous_strategy_id: None::<i64>
        })
        .await?;
    } else {
        let waited = trader.already_waiting(&new);
        if waited.is_none() {
            needs_a_gain(&new)?;
            warn_if_lost(&new, anyway).await?;
            confirm(&user, code.as_deref()).await?;
        }
        update!(trader {
            rules: Some(current.while_waiting_for(&new)),
            next_rules: Some(new),
            next_at: Some(waited.unwrap_or(now + DAY)),
            strategy_id: strategy_id,
            previous_strategy_id: previous
        })
        .await?;
    }
    // The strategy and what runs it never differ, except while a riskier part waits its day.
    if let Some(id) = strategy_id
        && let Some(mut strategy) = Strategy::find(id).await?
    {
        update!(strategy { signals: signals }).await?;
    }
    Suggestion::forget(user.id).await?;
    tracing::info!(user = user.id, rules = ?trader.rules, next = ?trader.next_rules, "Automatic trading settings changed");

    // Not back, which could fill a strategy in again over what was just saved.
    Ok(redirect!(edit))
}

/// What one setting's own limits can't see.
pub(crate) async fn check(rules: &Rules, trader: &Trader) -> laravel::Result<()> {
    check_signals(rules, &[trader.asked().await?, trader.settled().await?])?;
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

/// The same, for the part that says when to trade. A problem one of the `saved` settings has already is let through.
pub(super) fn check_signals(rules: &Rules, saved: &[Rules]) -> laravel::Result<()> {
    if let Some(problem) = sense::refusal(rules, saved, pilot::settings()?.fee_bps) {
        invalid!(format!("rules.{}", problem.field) => problem.message);
    }

    Ok(())
}

/// Real money always has a stop-loss. It also needs something that takes a gain. Only for switching on and for taking
/// more risk, so a bot that is running already is never stuck.
pub(super) fn needs_a_gain(rules: &Rules) -> laravel::Result<()> {
    if !protect::takes_gains(rules) {
        invalid!("rules.take_profit" => "Real money needs a way to take a profit. Switch this on, or “Falls this far from its best price”.");
    }

    Ok(())
}

/// Says so before real money follows settings that lost money on past prices. Only for switching on and for taking more
/// risk, so stopping and safer changes never wait for a test.
pub(super) async fn warn_if_lost(rules: &Rules, anyway: Option<bool>) -> laravel::Result<()> {
    if anyway == Some(true) {
        return Ok(());
    }
    let judged = async { trader::bench(rules, rules.greed.is_some()).await?.judge(rules).await };
    let verdict = judged.await.map_err(super::past_prices::unavailable)?;
    if let Some(verdict) = verdict.filter(|verdict| verdict.answer == Answer::LostMoney) {
        invalid!(lost => format!("{} A practice bot can try them without risking real money.", verdict.summary));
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
