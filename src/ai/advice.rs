//! Helping someone choose automatic trading's settings. These tools look, try and suggest. Only a person's Save
//! on the Trading page changes anything.

use std::collections::BTreeMap;

use laravel::ai::{self, Schema};
use laravel::validation::Validate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::assistant::{Assistant, pounds, time};
use crate::http::handlers::trading::{check, check_coins};
use crate::models::{Rules, Suggestion, Trader, Watch};
use crate::trading::markets::STEADY;
use crate::trading::past::Past;
use crate::trading::{broker, pilot, portfolio, sense, trader};

/// What the assistant is told about a setting that is a number. `trader.rs` in `models` enforces the same range.
pub struct Setting {
    pub name: &'static str,
    pub means: &'static str,
    pub lowest: f64,
    pub highest: f64,
    pub safer: &'static str,
    /// A signal, which can also be "off".
    pub signal: bool,
}

const fn limit(name: &'static str, means: &'static str, range: (f64, f64), safer: &'static str) -> Setting {
    Setting {
        name,
        means,
        lowest: range.0,
        highest: range.1,
        safer,
        signal: false,
    }
}

const fn signal(name: &'static str, means: &'static str, range: (f64, f64), safer: &'static str) -> Setting {
    Setting {
        signal: true,
        ..limit(name, means, range, safer)
    }
}

/// Every setting but the coins, the currency and the second look.
pub const SETTINGS: [Setting; 17] = [
    limit(
        "biggest_buy",
        "The most one buy may spend, in pounds. It has at most one open trade in each coin, so this is also the \
         most it puts into a coin at once",
        (5.0, 10_000.0),
        "lower",
    ),
    limit(
        "most_a_day",
        "The most it may spend in 24 hours, in pounds",
        (5.0, 10_000.0),
        "lower",
    ),
    limit(
        "max_loss",
        "It stops buying for good once it has lost this many pounds, until a person starts it again. What it still \
         holds can lose a little more",
        (1.0, 10_000.0),
        "lower",
    ),
    limit(
        "most_in_coins",
        "It doesn't buy while more than this percent of the whole account is in coins, including coins the person \
         bought themselves",
        (1.0, 100.0),
        "lower",
    ),
    limit(
        "most_in_one",
        "The same for any one coin, in percent. Also counts coins the person bought themselves",
        (1.0, 100.0),
        "lower",
    ),
    limit("wait_hours", "Hours it waits between trades", (1.0, 168.0), "higher"),
    limit(
        "stop_loss",
        "It sells a coin that falls this many percent below what it paid. Always on",
        (1.0, 50.0),
        "lower, but it then sells more often on ordinary ups and downs",
    ),
    limit(
        "average_days",
        "Days in the average that above_average and below_average use. Fewer reacts faster and trades more",
        (5.0, 200.0),
        "neither",
    ),
    signal(
        "above_average",
        "It buys only when the price is at least this many percent above its average",
        (0.0, 50.0),
        "on and higher, which buys less",
    ),
    signal(
        "calm",
        "It buys only when today's move is at most this many times the coin's usual daily move, such as 1.5",
        (0.5, 5.0),
        "on and lower",
    ),
    signal(
        "greed",
        "It buys only when the Fear & Greed Index, from 0 to 100, is at most this",
        (10.0, 100.0),
        "on and lower",
    ),
    signal(
        "dip",
        "It buys only when the price is at least this many percent below its 30-day high. With above_average on too, \
         both must be true, which is rare. With below_average on, it misses most dips",
        (1.0, 50.0),
        "on and higher, which buys less",
    ),
    signal(
        "below_average",
        "It sells when the price is this many percent below its average",
        (0.0, 50.0),
        "on and lower",
    ),
    signal(
        "trail",
        "It sells when the price is this many percent below its best since buying",
        (1.0, 50.0),
        "on and lower",
    ),
    signal(
        "take_profit",
        "It sells when the price is this many percent above what it paid",
        (1.0, 200.0),
        "on and lower, though that gives up larger gains",
    ),
    signal(
        "buy_needs",
        "How many of above_average, calm, greed and dip must be met to buy. Off means all that are on",
        (1.0, 3.0),
        "off, or higher, which buys less",
    ),
    signal(
        "sell_needs",
        "How many of below_average, trail and take_profit must be met together to sell. Off means any one. The \
         stop-loss always sells alone, and with this on, only the stop-loss waits on Kraken",
        (2.0, 3.0),
        "off, which sells sooner",
    ),
];

/// One setting and its new value.
#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct NewValue {
    /// Its name, exactly as look_at_trading_settings writes it.
    pub setting: String,
    /// A plain number with no unit, or "off" for a signal. For coins, every coin it may buy, such as "BTC, ETH".
    #[validate(min_length = 1, max_length = 100)]
    pub to: String,
}

/// One setting, its new value and the reason for it.
#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Suggested {
    /// Its name, exactly as look_at_trading_settings writes it.
    pub setting: String,
    /// A plain number with no unit, or "off" for a signal. For coins, every coin it may buy, such as "BTC, ETH".
    #[validate(min_length = 1, max_length = 100)]
    pub to: String,
    /// One short sentence of plain English saying why this suits this person. Never promise a gain.
    #[validate(min_length = 1, max_length = 200)]
    pub why: String,
}

/// See automatic trading's settings (the first live bot's, if there are several): each one's value now, what it means, its range and which way is safer. Also the
/// account's total and how much of it is in each coin. Use it before helping someone choose settings.
#[ai::tool]
pub async fn look_at_trading_settings(assistant: &Assistant) -> laravel::Result<Value> {
    let trader = Trader::current().await?;
    let rules = trader.asked().await?;
    let watched = Watch::current().await?.coins.to_vec();
    let account = portfolio::latest().await?.and_then(|snapshot| snapshot.account);
    let share = |value: i64, total: i64| (value as f64 * 100.0 / total.max(1) as f64).round();
    let now = serde_json::to_value(&rules)?;

    Ok(json!({
        "this_person_can_save_settings": assistant.can_trade,
        "these_are_for_the_live_bot": trader.name,
        "other_live_bots_trade": Trader::taken(Some(trader.id))
            .await?
            .into_iter()
            .map(|(coin, bot)| json!({ "coin": coin, "bot": bot }))
            .collect::<Vec<_>>(),
        "automatic_trading_is_on": trader.buying,
        "most_it_may_ever_have_in_open_trades_pounds": broker::limit().ok().map(pounds),
        "settings": SETTINGS.iter().map(|one| json!({
            "setting": one.name,
            "now": shown(one, &now),
            "means": one.means,
            "from": one.lowest,
            "to": one.highest,
            "can_be_off": one.signal,
            "safer": one.safer,
        })).collect::<Vec<_>>(),
        "other_settings": [
            {
                "setting": "coins", "now": rules.coins, "can_be": every(&rules, &watched),
                "means": "Coins it may buy. To add another, they watch it on the front page first",
                "safer": "fewer",
            },
            {
                "setting": "currency", "now": rules.currency, "can_be": ["GBP", "USD", "EUR"],
                "means": "Which cash in the Kraken account it spends", "safer": "neither",
            },
            {
                "setting": "second_look", "now": on_or_off(rules.second_look), "can_be": ["on", "off"],
                "means": "You look at each buy first and may hold it back for four hours", "safer": "on",
            },
        ],
        "how_it_buys": {
            "follow_a_rise": "above_average on, dip off",
            "buy_a_dip": "dip on, with above_average and below_average off. A simpler dip rule we tested on past prices \
                          failed",
            "own_mix": "anything else. Prefer one of the two above",
            "with_either": "calm and greed are safety checks",
        },
        "to_buy": "Every signal for buying that is on must agree, unless buy_needs asks for fewer. At least one must stay on.",
        "to_sell": "Any one signal for selling is enough, unless sell_needs asks for more.",
        "riskier_changes": "Once it has been switched on for the first time, a change that takes more risk starts \
                            24 hours after saving, and may need a code from their phone. Safer changes start at once.",
        "saved_but_not_started_yet": trader.waiting().map(|(_, at)| json!({ "starts": time(at) })),
        "account": account.map(|account| json!({
            "total_pounds": pounds(account.total),
            "percent_in_each": account
                .assets
                .iter()
                .filter_map(|asset| Some(json!({
                    "code": asset.code,
                    "percent": share(asset.value?, account.total),
                    "is_cash": STEADY.contains(&asset.code.as_str()),
                })))
                .collect::<Vec<_>>(),
        })),
    }))
}

/// Try some settings without saving them. It returns what they would do at the next check, and what they and the
/// settings now would have done on past daily prices. Give only what you would change from the settings now. The
/// past can't show what comes next, so never pick a value because it did best here.
#[ai::tool]
pub async fn try_trading_settings(
    #[validate(min_items = 1, max_items = 20)] changes: Vec<NewValue>,
) -> laravel::Result<Value> {
    let trader = Trader::current().await?;
    let now = trader.asked().await?;
    let new = change(&now, changes.into_iter().map(|one| (one.setting, one.to)), &trader).await?;
    let unavailable = |error: laravel::Error| {
        let why = error.to_string();
        laravel::report(error);
        laravel::abort_with(
            424,
            format!("It can't be tried just now. {}.", why.trim_end_matches('.')),
        )
    };
    let next = trader::outlook(trader.id, &new).await.map_err(unavailable)?;
    let past = trader::try_on_past(&new).await.map_err(unavailable)?;
    let before = trader::try_on_past(&now).await.map_err(unavailable)?;

    Ok(json!({
        "next_check_with_these_would": next.into_iter().map(|one| json!({
            "coin": one.name, "do": one.action, "amount": one.amount, "because": one.reason,
        })).collect::<Vec<_>>(),
        "takes_more_risk_than_now": now.is_riskier_as(&new),
        "riskier_part_would_wait_a_day": trader.delays(&trader.settled().await?, &new),
        "warnings": warnings(&new)?,
        "on_past_prices": {
            "with_these": past.map(tried),
            "with_the_settings_now": before.map(tried),
            "null_means": "there aren't enough past prices",
            "leaves_out": "It started with the whole account as cash, and looked every hour, or once a day where there were \
                           no hourly prices. The real thing looks every five minutes, so it trades at other times and \
                           prices.",
        },
    }))
}

/// Put settings on this person's Trading page, filled in, with your reason beside each. It saves nothing: they look
/// at them there and press Save, or not. Use it once they have agreed what they want, and give only what would change
/// from the settings now. It replaces your last suggestion.
#[ai::tool(sequential)]
pub async fn suggest_trading_settings(
    assistant: &Assistant,
    #[validate(min_items = 1, max_items = 20)] changes: Vec<Suggested>,
) -> laravel::Result<Value> {
    if !assistant.can_trade {
        return Err(laravel::abort_with(
            403,
            "This person has view-only access, so they can't change settings",
        ));
    }
    let trader = Trader::current().await?;
    let now = trader.asked().await?;
    let new = change(
        &now,
        changes.iter().map(|one| (one.setting.clone(), one.to.clone())),
        &trader,
    )
    .await?;
    if new == now {
        return Err(laravel::abort_with(422, "Those are the settings already"));
    }
    let reasons: BTreeMap<String, String> = changes.into_iter().map(|one| (one.setting, one.why)).collect();
    let warnings = warnings(&new)?;
    Suggestion::put(assistant.user, now, new, reasons).await?;

    Ok(json!({
        "on_their_trading_page": true,
        "saved": false,
        "warnings": warnings,
        "next": "They look at them under Settings, Trading, and press Save if they agree. There is a link to it under \
                 your answer.",
    }))
}

/// The settings with some changed, or why they can't be. They pass every check the Trading page makes.
async fn change(
    rules: &Rules,
    changes: impl Iterator<Item = (String, String)>,
    trader: &Trader,
) -> laravel::Result<Rules> {
    let refuse = |why: String| laravel::abort_with(422, why);
    let mut all = serde_json::to_value(rules)?;
    for (name, to) in changes {
        let to = to.trim();
        let off = to.eq_ignore_ascii_case("off");
        all[&name] = match name.as_str() {
            "coins" => {
                let coins: Vec<String> = to.split(',').map(portfolio::code).collect();
                let allowed = every(rules, &Watch::current().await?.coins);
                if let Some(coin) = coins.iter().find(|coin| !allowed.contains(coin)) {
                    return Err(refuse(format!(
                        "{coin} isn't watched on the front page, so it can't be added yet"
                    )));
                }
                json!(coins)
            }
            "currency" => json!(to.to_uppercase()),
            "second_look" if off || to.eq_ignore_ascii_case("on") => json!(!off),
            "second_look" => return Err(refuse("second_look must be on or off".into())),
            _ => {
                let one = SETTINGS
                    .iter()
                    .find(|one| one.name == name)
                    .ok_or_else(|| refuse(format!("There is no setting called {name}")))?;
                if off && one.signal {
                    Value::Null
                } else {
                    let number = to.parse::<f64>().ok().map(|number| number * scale(one));
                    let number = number.filter(|number| {
                        (one.lowest * scale(one)..=one.highest * scale(one)).contains(number)
                            && (number - number.round()).abs() < 1e-6
                    });
                    let Some(number) = number else {
                        let whole = if scale(one) > 1.0 {
                            "one decimal place"
                        } else {
                            "a whole number"
                        };
                        let off = if one.signal { ", or off" } else { "" };
                        return Err(refuse(format!(
                            "{name} must be {whole} from {} to {}{off}",
                            one.lowest, one.highest
                        )));
                    };
                    json!(number.round() as i64)
                }
            }
        };
    }
    let rules: Rules = serde_json::from_value(all)?;
    rules.validate().await?;
    check(&rules, trader).await?;
    check_coins(&rules, Some(trader.id)).await?;

    Ok(rules)
}

/// The same warnings the page shows beside Save.
fn warnings(rules: &Rules) -> laravel::Result<Value> {
    let fee = pilot::settings()?.fee_bps;

    Ok(json!({
        "about_these_settings": sense::review(rules, fee)
            .into_iter()
            .map(|one| json!({ "setting": one.field, "why": one.message }))
            .collect::<Vec<_>>(),
        "rise_needed_to_cover_the_fees": sense::percent(sense::break_even_bps(fee)),
        "none_means": "nothing here is known to stop them working. It doesn't mean they will make money",
    }))
}

/// `calm` is saved in tenths.
fn scale(setting: &Setting) -> f64 {
    if setting.name == "calm" { 10.0 } else { 1.0 }
}

fn shown(setting: &Setting, rules: &Value) -> Value {
    rules[setting.name]
        .as_i64()
        .map_or(json!("off"), |level| json!(level as f64 / scale(setting)))
}

fn on_or_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Coins that can be chosen: the ones watched, and any it already buys.
fn every(rules: &Rules, watched: &[String]) -> Vec<String> {
    let mut all = rules.coins.clone();
    all.extend(watched.iter().filter(|coin| !rules.coins.contains(coin)).cloned());

    all
}

fn tried(past: Past) -> Value {
    let percent = |part: i64| (part as f64 * 1_000.0 / past.start.max(1) as f64).round() / 10.0;

    json!({
        "from": time(past.from),
        "to": time(past.to),
        "started_with_pounds": pounds(past.start),
        "made_pounds": pounds(past.made),
        "made_percent_of_the_account": percent(past.made),
        "most_it_was_down_pounds": pounds(past.worst_fall),
        "finished_trades": past.trades,
        "trades_that_gained": past.good,
        "trades_still_open": past.still_open,
        "stopped_by_the_loss_limit": past.stopped.map(time),
        "buying_the_same_amount_on_the_first_day_and_keeping_it": {
            "made_pounds": pounds(past.kept),
            "most_it_was_down_pounds": pounds(past.kept_worst_fall),
        },
    })
}
