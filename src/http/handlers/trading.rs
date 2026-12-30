//! The settings that decide when automatic trading opens and closes a trade.

use std::collections::BTreeMap;

use laravel::cookie::Cookie;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidRequest, invalid};
use serde::Serialize;

use crate::models::{Position, ReadyMade, Rules, Signals, Strategy, Suggestion, Trader, TraderOrder, User, Watch};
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
    /// Which live bot. The first one if it is left out.
    pub(super) bot: Option<i64>,
    /// They have seen that these lost money on past prices.
    anyway: Option<bool>,
}

#[laravel::query]
pub struct Fill {
    /// Which live bot. The first one if it is left out.
    bot: Option<i64>,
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

/// A live bot, for choosing between them.
#[derive(Serialize)]
struct Other {
    id: i64,
    name: String,
    strategy: Option<i64>,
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
pub(super) struct Done {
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
    let trader = Trader::pick(fill.bot).await?;
    let rules = trader.rules_now().await?;
    let waiting = trader.waiting();
    let later = waiting.map(|(rules, _)| rules.coins.clone()).unwrap_or_default();
    let taken = Trader::taken(Some(trader.id)).await?;
    let mut coins = choices(&rules, later).await?;
    coins.retain(|coin| !taken.iter().any(|(taken, _)| *taken == coin.code));
    // The assistant only knows the first bot's settings.
    let suggestion = if trader.id == 1 {
        Suggestion::waiting_for(&user, &trader.asked().await?).await?
    } else {
        None
    };
    let bots: Vec<Other> = Trader::live()
        .await?
        .into_iter()
        .map(|one| Other {
            id: one.id,
            name: one.name,
            strategy: one.strategy_id,
        })
        .collect();
    let holding = Position::query()
        .filter(Position::trader_id.eq(trader.id))
        .exists()
        .await?;
    // The page is still useful if Kraken can't be reached to name them.
    let guards = guards::shown(trader.id)
        .await
        .inspect_err(|error| tracing::warn!(%error, "No stop-losses to show"))
        .unwrap_or_default();

    Ok(inertia::render(
        "Trading",
        props! {
            colours => &user.colours,
            canChange => !user.read_only,
            hasTwoFactor => user.has_two_factor(),
            bot => trader.id,
            bots => bots,
            rules => &rules,
            // Nobody has chosen any settings yet, so the page may suggest a currency.
            untouched => trader.rules.is_none(),
            mostCash => portfolio::most_cash().await?,
            waiting => waiting.map(|(rules, at)| Waiting { rules, at }),
            suggestion => suggestion.as_ref().map(|one| Suggested {
                id: one.id,
                rules: &one.rules,
                reasons: &one.reasons,
            }),
            strategies => Strategy::query().order_by(Strategy::id).get().await?,
            ready => ReadyMade::all(),
            using => trader.strategy_id,
            fill => fill.strategy,
            coins => coins,
            buying => trader.buying,
            lostOut => trader.lost_out,
            halted => &trader.halted,
            problem => &trader.problem,
            started => trader.started_at.is_some(),
            holding => holding,
            guards => guards,
            // Pounds. No page can change it.
            cap => broker::limit().ok().map(|cap| cap / SCALE),
            nextCheck => trader.checked_at.map(|at| at + CHECK_MINUTES * 60),
            made => trader.started_at.map(|_| trader.made as f64 / SCALE as f64),
            orders => latest(trader.id).await?,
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

/// Safer changes start at once. Riskier ones wait a day, so nobody loosens a limit in the heat of the moment. They also
/// need a code typed on this device in the last day, unless the bot is off and holds nothing.
pub async fn update(Authenticated(user): Authenticated<User>, form: ValidRequest<Change>) -> laravel::Result<Redirect> {
    let (form, request) = form.into_parts();
    let Change {
        rules: new,
        code,
        strategy,
        bot,
        anyway,
    } = form;
    let trader = Trader::pick(bot).await?;
    check(&new, &trader).await?;
    check_coins(&new, Some(trader.id)).await?;
    let id = trader.id;
    let strategy_id = strategy.or(trader.strategy_id);
    let signals = new.signals();
    let mut changes = vec![(trader, new)];
    // Every other live bot that follows the strategy changes with it, by the same rules.
    if let Some(strategy) = strategy_id {
        let others = followers(strategy, &signals).await?;
        changes.extend(others.into_iter().filter(|(other, _)| other.id != id));
    }
    let typed = approve(&request, &user, &changes, code.as_deref(), anyway).await?;

    // All of them or none, so a strategy never differs from what runs it, except while a riskier part waits its day.
    db::transaction(async |_| {
        for (trader, new) in &changes {
            let strategy = if trader.id == id {
                strategy_id
            } else {
                trader.strategy_id
            };
            put(trader.clone(), new.clone(), strategy).await?;
        }
        if let Some(id) = strategy_id
            && let Some(mut strategy) = Strategy::find(id).await?
        {
            update!(strategy {
                signals: signals.clone()
            })
            .await?;
        }

        Ok(())
    })
    .await?;
    Suggestion::forget(user.id).await?;
    for (trader, new) in &changes {
        tracing::info!(user = user.id, bot = trader.id, rules = ?new, "Automatic trading settings changed");
    }

    // Not back, which could fill a strategy in again over what was just saved.
    let saved = Redirect::to(page(id));
    Ok(match typed {
        Some(typed) => saved.with_cookie(typed),
        None => saved,
    })
}

/// Every live bot that a change to a strategy reaches, with the settings it gives them. Their coins and amounts stay.
pub(super) async fn followers(strategy: i64, signals: &Signals) -> laravel::Result<Vec<(Trader, Rules)>> {
    let mut changes = Vec::new();
    for trader in Trader::following(strategy).await? {
        let asked = trader.asked().await?;
        let new = asked.with_signals(signals);
        if new != asked {
            check_signals(&new, &[asked, trader.settled().await?])?;
            changes.push((trader, new));
        }
    }

    Ok(changes)
}

/// Everything a person must do before any of these settings are saved: a way to take a gain, the warning about past
/// prices, then a code. Call it before `put`. The cookie notes a code that was just typed, so send it back.
pub(super) async fn approve(
    request: &Request,
    user: &User,
    changes: &[(Trader, Rules)],
    code: Option<&str>,
    anyway: Option<bool>,
) -> laravel::Result<Option<Cookie>> {
    let (mut needs_code, mut lost) = (false, None);
    for (trader, new) in changes {
        if trader.delays(&trader.settled().await?, new) && trader.already_waiting(new).is_none() {
            needs_a_gain(new)?;
            needs_code |= trader.is_trading().await?;
            if anyway != Some(true) && lost.is_none() {
                lost = lost_money(new, Some(&trader.rules_now().await?)).await?;
            }
        }
    }
    let needs_code = needs_code && !two_factor::has_code_for_settings(request, user);
    if let Some(lost) = lost {
        return Err(still_to_do(lost, needs_code.then_some((user, code))));
    }

    Ok(if needs_code {
        Some(confirm(user, code).await?)
    } else {
        None
    })
}

/// Saves one bot's settings. Whoever calls this must have called `approve` first.
pub(super) async fn put(mut trader: Trader, new: Rules, strategy_id: Option<i64>) -> laravel::Result<()> {
    let current = trader.settled().await?;
    if !trader.delays(&current, &new) {
        return update!(trader {
            rules: Some(new),
            next_rules: None::<Rules>,
            next_at: None::<i64>,
            strategy_id: strategy_id,
            previous_strategy_id: None::<i64>
        })
        .await;
    }
    // The first change to wait has the one to go back to.
    let previous = trader.waiting().and(trader.previous_strategy_id).or(trader.strategy_id);
    let at = trader
        .already_waiting(&new)
        .unwrap_or_else(|| laravel::now().timestamp().as_second() + DAY);

    update!(trader {
        rules: Some(current.while_waiting_for(&new)),
        next_rules: Some(new),
        next_at: Some(at),
        strategy_id: strategy_id,
        previous_strategy_id: previous
    })
    .await
}

/// Where a live bot's settings are.
pub(super) fn page(bot: i64) -> String {
    match bot {
        1 => "/settings/trading".into(),
        bot => format!("/settings/trading?bot={bot}"),
    }
}

/// No two live bots may trade the same coin, or neither could say which were its own.
pub(crate) async fn check_coins(rules: &Rules, bot: Option<i64>) -> laravel::Result<()> {
    let taken = Trader::taken(bot).await?;
    if let Some((coin, name)) = taken.iter().find(|(coin, _)| rules.coins.contains(coin)) {
        let coin = portfolio::friendly(coin);
        invalid!("rules.coins" => format!("The live bot “{name}” already trades {coin}. No two can share a coin."));
    }

    Ok(())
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

/// What to say before real money follows settings that lost money on past prices, beside the ones in use `now`. Only for
/// switching on and for taking more risk, so stopping and safer changes never wait for a test.
pub(super) async fn lost_money(rules: &Rules, now: Option<&Rules>) -> laravel::Result<Option<String>> {
    let judged = async { trader::bench(rules, rules.greed.is_some()).await?.judge(rules).await };
    let verdict = judged.await.map_err(super::past_prices::unavailable)?;
    let Some(verdict) = verdict.filter(|verdict| verdict.answer == Answer::LostMoney) else {
        return Ok(None);
    };
    let before = match now {
        Some(now) => trader::try_on_past(now)
            .await
            .map_err(super::past_prices::unavailable)?,
        None => None,
    };
    let beside = before.map_or_else(String::new, |past| {
        let made = if past.made < 0 { "lost" } else { "made" };
        format!(" The settings you use now {made} {}.", money(past.made.abs(), "GBP", 2))
    });

    Ok(Some(format!(
        "{}{beside} A practice bot can try them without risking real money.",
        verdict.summary
    )))
}

/// Everything a save still needs, at once. A code that was typed isn't checked, so it isn't used up. `code` is `None`
/// when none is needed.
pub(super) fn still_to_do(lost: String, code: Option<(&User, Option<&str>)>) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("lost", lost);
    if let Some((user, code)) = code
        && let Some(missing) = missing_code(user, code)
    {
        errors.add("code", missing);
    }

    errors.into()
}

fn missing_code(user: &User, code: Option<&str>) -> Option<&'static str> {
    if !user.has_two_factor() {
        return Some("Set up two-step sign-in first.");
    }

    code.is_none_or(|code| code.trim().is_empty())
        .then_some("Type the 6 digits in your authenticator app.")
}

/// Passes only for someone with two-step sign-in and a code that works. Send the cookie back, so this device is known to
/// have typed one.
pub(super) async fn confirm(user: &User, code: Option<&str>) -> laravel::Result<Cookie> {
    if let Some(missing) = missing_code(user, code) {
        invalid!(code => missing);
    }
    if let Some(problem) = two_factor::check(user, code.unwrap_or_default().trim())
        .await?
        .problem()
    {
        invalid!(code => problem);
    }

    Ok(two_factor::note_code(user))
}

/// The last few orders of a live bot, leaving out any that bought or sold nothing.
pub(super) async fn latest(trader: i64) -> laravel::Result<Vec<Done>> {
    let orders = TraderOrder::query()
        .filter(TraderOrder::trader_id.eq(trader))
        .filter(TraderOrder::filled.gt(0) | TraderOrder::state.eq("sent"))
        .order_by(TraderOrder::id.desc())
        .limit(10)
        .get()
        .await?;

    Ok(orders.into_iter().map(done).collect())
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
