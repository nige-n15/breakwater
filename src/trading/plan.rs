//! What automatic trading does next. The settings decide, and nothing else.
//!
//! The page's preview and the real check both use `decide`, so they can't disagree. It only looks at what it is
//! given, and writes every word and figure it shows.

use serde::{Deserialize, Serialize};

use super::account::{ceil, scaled};
use super::markets::money;
use super::{SCALE, pilot};
use crate::models::Rules;

/// How far past the quoted price an order may trade, in hundredths of a percent.
const BUY_SLIP: i64 = 50;
const SELL_SLIP: i64 = 200;
/// The widest gap between buying and selling prices it will buy at, in hundredths of a percent.
const WIDEST: i64 = 100;
/// Days in the recent high, and in a coin's usual move.
pub(super) const HIGH_DAYS: usize = 30;
pub(super) const USUAL_DAYS: usize = 90;
/// Seconds before it tries again when Kraken didn't fill a buy.
const TRY_AGAIN: i64 = 3_600;

/// The whole account in pounds, and what automatic trading has done so far.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Money {
    pub total: i64,
    pub in_coins: i64,
    /// Cash free to spend in the chosen currency.
    pub free: i64,
    pub bought_today: i64,
    /// Paid for the trades that are open now.
    pub at_work: i64,
    /// `LIVE_MAX_GBP`. Nothing is bought without it.
    pub cap: Option<i64>,
    /// Lost since the loss limit began counting. Below zero is a gain.
    pub lost: i64,
    /// Seconds since the last trade, and since the last buy Kraken didn't fill.
    pub last_trade: Option<i64>,
    pub last_miss: Option<i64>,
    /// The Fear & Greed Index.
    pub greed: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Coin {
    pub code: String,
    pub name: String,
    pub currency: String,
    /// Kraken's name for the market.
    pub pair: String,
    pub open: bool,
    /// Decimal places in its prices and amounts.
    pub decimals: u32,
    pub lot_decimals: u32,
    pub min_units: i64,
    pub min_cost: i64,
    pub bid: i64,
    pub ask: i64,
    /// Pounds for one of the currency.
    pub rate: i64,
    /// Finished days, oldest first.
    pub closes: Vec<i64>,
    /// Pounds of it in the whole account.
    pub worth: i64,
    /// How much of it could be sold now.
    pub free: i64,
    pub held: Option<Held>,
    /// Why the assistant held back a buy, for the few hours that lasts.
    pub held_back: Option<String>,
}

/// An open trade.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub units: i64,
    pub price: i64,
    pub peak: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Buy,
    Sell,
    /// Has an open trade and is keeping it.
    Hold,
    /// Has none, and isn't opening one.
    Wait,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub code: String,
    pub name: String,
    pub action: Action,
    /// The most a buy would spend, fee included.
    #[serde(skip)]
    pub spend: i64,
    /// The same, or about what a sale would bring in.
    pub amount: Option<String>,
    pub reason: String,
    /// Everything looked at before buying.
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// What an order asks Kraken for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub volume: i64,
    pub limit_price: i64,
}

/// One decision for each coin. Sales come first, and at most one coin is bought at a check.
pub fn decide(rules: &Rules, money: &Money, coins: &[Coin]) -> laravel::Result<Vec<Decision>> {
    let mut decisions = coins
        .iter()
        .map(|coin| match coin.held {
            Some(held) => Ok(keep_or_sell(rules, coin, held)),
            None => buy_or_wait(rules, money, coin),
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let selling = decisions.iter().any(|one| one.action == Action::Sell);
    let mut taken = selling;
    for decision in decisions.iter_mut().filter(|one| one.action == Action::Buy) {
        if taken {
            decision.action = Action::Wait;
            decision.amount = None;
            decision.reason = if selling {
                "It sells first.".into()
            } else {
                "It buys one coin at a time, and another comes first.".into()
            };
        }
        taken = true;
    }

    Ok(decisions)
}

fn keep_or_sell(rules: &Rules, coin: &Coin, held: Held) -> Decision {
    let decision = |action, reason: String| Decision {
        code: coin.code.clone(),
        name: coin.name.clone(),
        action,
        spend: 0,
        amount: Some(money(
            scaled(i128::from(scaled(i128::from(held.units) * i128::from(coin.bid))) * i128::from(coin.rate)),
            "GBP",
            2,
        )),
        reason,
        checks: Vec::new(),
    };
    if let Some(why) = reason_to_sell(rules, coin, held) {
        return decision(Action::Sell, why);
    }

    let average = average(&coin.closes, rules.average_days);
    let levels = [
        Some(part(held.price, 100 - rules.stop_loss)),
        rules.trail.map(|percent| part(held.peak.max(coin.bid), 100 - percent)),
        rules
            .below_average
            .and_then(|percent| Some(part(average?, 100 - percent))),
    ];
    let floor = levels.into_iter().flatten().max().unwrap_or_default();
    let show = |price| money(price, &coin.currency, coin.decimals);
    let gain = rules.take_profit.map_or_else(String::new, |percent| {
        format!(", or rises to {}", show(part(held.price, 100 + percent)))
    });

    decision(
        Action::Hold,
        format!(
            "It sells if the price falls to {}, {} below now{gain}.",
            show(floor),
            percent(gap(floor, coin.bid)),
        ),
    )
}

/// The first reason to close an open trade.
fn reason_to_sell(rules: &Rules, coin: &Coin, held: Held) -> Option<String> {
    let change = gap(coin.bid, held.price);
    if coin.bid <= part(held.price, 100 - rules.stop_loss) {
        return Some(format!(
            "Down {} since it was bought. Your stop-loss is {}%.",
            percent(change),
            rules.stop_loss
        ));
    }
    if let Some(most) = rules.trail.filter(|&most| coin.bid <= part(held.peak, 100 - most)) {
        let fall = percent(gap(coin.bid, held.peak));
        return Some(format!(
            "Down {fall} from its best price since then. Your limit is {most}%."
        ));
    }
    if let (Some(most), Some(average)) = (rules.below_average, average(&coin.closes, rules.average_days))
        && coin.bid < part(average, 100 - most)
    {
        return Some(format!(
            "{} its {}-day average. Your limit is {most}% below.",
            above_or_below(gap(coin.bid, average)),
            rules.average_days,
        ));
    }
    if let Some(least) = rules
        .take_profit
        .filter(|&least| coin.bid >= part(held.price, 100 + least))
    {
        return Some(format!(
            "Up {} since it was bought. You asked for {least}%.",
            percent(change)
        ));
    }

    None
}

fn buy_or_wait(rules: &Rules, money: &Money, coin: &Coin) -> laravel::Result<Decision> {
    // Its prices may be missing, so there is nothing else worth saying.
    if !coin.open {
        return Ok(Decision {
            code: coin.code.clone(),
            name: coin.name.clone(),
            action: Action::Wait,
            spend: 0,
            amount: None,
            reason: "Kraken isn't taking new orders for it.".into(),
            checks: Vec::new(),
        });
    }
    let signals = signals(rules, money, coin);
    let (spend, room) = room(rules, money, coin)?;
    let mut checks = vec![loss(rules, money), wait(rules, money)];
    checks.extend(signals.iter().cloned());
    checks.push(room);
    checks.push(market(rules, coin));
    if let Some(why) = &coin.held_back {
        checks.push(Check {
            name: "The assistant",
            ok: false,
            detail: format!("Held back: {}", why.trim_end_matches('.')),
        });
    }

    let blocked = checks.iter().find(|check| !check.ok);
    let said: Vec<&str> = signals.iter().map(|check| check.detail.as_str()).collect();
    Ok(Decision {
        code: coin.code.clone(),
        name: coin.name.clone(),
        action: if blocked.is_some() { Action::Wait } else { Action::Buy },
        spend,
        amount: blocked.is_none().then(|| self::money(spend, "GBP", 2)),
        reason: blocked.map_or_else(|| format!("{}.", said.join(". ")), |check| format!("{}.", check.detail)),
        checks,
    })
}

fn loss(rules: &Rules, money: &Money) -> Check {
    let limit = rules.max_loss * SCALE;
    let lost = self::money(money.lost.max(0), "GBP", 2);

    Check {
        name: "Total loss",
        ok: money.lost < limit,
        detail: format!("Lost {lost} so far. Your limit is £{}", rules.max_loss),
    }
}

fn wait(rules: &Rules, money: &Money) -> Check {
    let missed = money.last_miss.is_some_and(|ago| ago < TRY_AGAIN);
    let detail = match money.last_trade {
        _ if missed => "Kraken didn't fill the last try. It waits an hour".into(),
        None => "It hasn't traded yet".into(),
        Some(ago) => format!(
            "Its last trade was {} ago. Your wait is {}",
            hours(ago / 3_600),
            hours(rules.wait_hours)
        ),
    };

    Check {
        name: "Time since the last trade",
        ok: !missed && money.last_trade.is_none_or(|ago| ago >= rules.wait_hours * 3_600),
        detail,
    }
}

/// The signals that are switched on. All of them have to agree.
fn signals(rules: &Rules, money: &Money, coin: &Coin) -> Vec<Check> {
    let unknown = |name, what: &str| Check {
        name,
        ok: false,
        detail: format!("There isn't enough history for its {what}"),
    };
    let mut signals = Vec::new();

    if let Some(least) = rules.above_average {
        let name = "Price against its average";
        let days = rules.average_days;
        signals.push(match average(&coin.closes, days) {
            None => unknown(name, &format!("{days}-day average")),
            Some(average) => {
                let away = gap(coin.bid, average);
                let ok = away >= least * 100;
                let wanted = if ok {
                    String::new()
                } else {
                    format!(". You asked for {least}% above")
                };
                Check {
                    name,
                    ok,
                    detail: format!("{} its {days}-day average{wanted}", above_or_below(away)),
                }
            }
        });
    }

    if let Some(most) = rules.calm {
        let name = "Today's move";
        signals.push(match (coin.closes.last(), usual_move(&coin.closes)) {
            (Some(&yesterday), Some(usual)) => {
                let today = gap(coin.bid, yesterday);
                let ok = today.abs() * 10 <= usual * most;
                let (up, rise) = if today < 0 { ("Down", "fall") } else { ("Up", "rise") };
                let (today, usual) = (percent(today), percent(usual));
                Check {
                    name,
                    ok,
                    detail: if ok {
                        format!("{up} {today} today, which is normal for it")
                    } else {
                        format!("Today's {rise} is too big: {today}, against a usual {usual}")
                    },
                }
            }
            _ => unknown(name, "usual move"),
        });
    }

    if let Some(least) = rules.dip {
        let name = "Fall from its recent high";
        let recent = &coin.closes[coin.closes.len().saturating_sub(HIGH_DAYS)..];
        signals.push(match recent.iter().max() {
            Some(&high) if recent.len() == HIGH_DAYS => {
                let fall = -gap(coin.bid, high.max(coin.bid));
                let ok = fall >= least * 100;
                let wanted = if ok {
                    String::new()
                } else {
                    format!(". You asked for {least}%")
                };
                Check {
                    name,
                    ok,
                    detail: format!("{} below its {HIGH_DAYS}-day high{wanted}", percent(fall)),
                }
            }
            _ => unknown(name, &format!("{HIGH_DAYS}-day high")),
        });
    }

    if let Some(most) = rules.greed {
        signals.push(match money.greed {
            None => Check {
                name: "Fear & Greed",
                ok: false,
                detail: "The Fear & Greed Index can't be read".into(),
            },
            Some(index) => Check {
                name: "Fear & Greed",
                ok: index <= most,
                detail: format!("The Fear & Greed Index is {index}. Your limit is {most}"),
            },
        });
    }

    signals
}

/// The most it may spend now, and what allows or stops that. Every limit applies at once.
fn room(rules: &Rules, money: &Money, coin: &Coin) -> laravel::Result<(i64, Check)> {
    let share = |part: i64| {
        if money.total > 0 {
            part as f64 * 100.0 / money.total as f64
        } else {
            0.0
        }
    };
    let pounds = |amount: i64| self::money(amount.max(0), "GBP", 2);
    let cash = match coin.currency.as_str() {
        "GBP" => "cash in pounds",
        "USD" => "cash in dollars",
        _ => "cash in euros",
    };
    let limits = [
        (
            rules.biggest_buy * SCALE,
            format!("Your biggest buy, £{}, is less than Kraken accepts", rules.biggest_buy),
        ),
        (
            rules.most_a_day * SCALE - money.bought_today,
            format!(
                "It bought {} in the last 24 hours. Your limit is £{}",
                pounds(money.bought_today),
                rules.most_a_day
            ),
        ),
        (
            part(money.total, rules.most_in_coins) - money.in_coins,
            format!(
                "{:.0}% of your account is in coins. Your limit is {}%",
                share(money.in_coins),
                rules.most_in_coins
            ),
        ),
        (
            part(money.total, rules.most_in_one) - coin.worth,
            format!(
                "{:.0}% of your account is in {}. Your limit is {}%",
                share(coin.worth),
                coin.name,
                rules.most_in_one
            ),
        ),
        (
            money.free,
            format!("Only {} of your {cash} is free to spend", pounds(money.free)),
        ),
        match money.cap {
            Some(cap) => (
                cap - money.at_work,
                format!("The server's limit of £{} is in use", cap / SCALE),
            ),
            None => (0, "LIVE_MAX_GBP isn't set on the server, so it can't buy".into()),
        },
    ];
    let (most, why) = limits
        .into_iter()
        .min_by_key(|(most, _)| *most)
        .expect("there are always some limits");
    let ok = most > 0 && accepted(coin, buy_size(coin, most)?);

    Ok((
        most.max(0),
        Check {
            name: "Your limits",
            ok,
            detail: if ok {
                format!("There is room to spend {}", pounds(most))
            } else {
                why
            },
        },
    ))
}

/// Whether the market is fit to buy in, and wouldn't be sold again straight away.
fn market(rules: &Rules, coin: &Coin) -> Check {
    let check = |ok, detail: String| Check {
        name: "The market",
        ok,
        detail,
    };
    let spread = gap(coin.ask, coin.bid);
    if spread > WIDEST {
        let spread = percent(spread);
        return check(
            false,
            format!("Buying costs {spread} more than selling, which is too much"),
        );
    }
    let bought = Held {
        units: 0,
        price: coin.ask,
        peak: coin.ask,
    };
    match reason_to_sell(rules, coin, bought) {
        Some(why) => check(
            false,
            format!("It would sell again at once. {}", why.trim_end_matches('.')),
        ),
        None => check(true, "Kraken is taking orders for it".into()),
    }
}

/// The most of a coin that `pounds` can buy at the worst price allowed, fee included.
pub fn buy_size(coin: &Coin, pounds: i64) -> laravel::Result<Size> {
    let tick = i128::from(step(coin.decimals));
    let price = ceil(i128::from(coin.ask) * i128::from(10_000 + BUY_SLIP), 10_000 * tick) * tick;
    let budget = i128::from(pounds) * i128::from(SCALE) / i128::from(coin.rate);
    let fee = i128::from(pilot::settings()?.fee_bps);
    let volume = (budget * 10_000 * i128::from(SCALE) / ((10_000 + fee) * price)) as i64;

    Ok(Size {
        volume: down(volume, coin),
        limit_price: price as i64,
    })
}

/// Everything it bought, or as much as isn't tied up in other orders.
pub fn sale_size(coin: &Coin, units: i64) -> Size {
    let tick = i128::from(step(coin.decimals));
    let price = i128::from(coin.bid) * i128::from(10_000 - SELL_SLIP) / (10_000 * tick) * tick;

    Size {
        volume: down(units.min(coin.free), coin),
        limit_price: price as i64,
    }
}

/// Whether Kraken would take an order this small.
pub fn accepted(coin: &Coin, size: Size) -> bool {
    let cost = scaled(i128::from(size.volume) * i128::from(size.limit_price));

    size.volume > 0 && size.volume >= coin.min_units && cost >= coin.min_cost
}

/// Pounds for an amount of the coin's currency.
pub fn in_pounds(amount: i64, rate: i64) -> i64 {
    scaled(i128::from(amount) * i128::from(rate))
}

fn down(volume: i64, coin: &Coin) -> i64 {
    let step = step(coin.lot_decimals);

    volume / step * step
}

/// The smallest change in a number with this many decimal places.
fn step(decimals: u32) -> i64 {
    10_i64.pow(8 - decimals.min(8))
}

fn average(closes: &[i64], days: i64) -> Option<i64> {
    let recent = &closes[closes.len().checked_sub(days as usize)?..];
    let total: i128 = recent.iter().map(|&close| i128::from(close)).sum();

    Some((total / i128::from(days)) as i64)
}

/// How far the coin moves on an ordinary day, in hundredths of a percent.
pub fn usual_move(closes: &[i64]) -> Option<i64> {
    let recent = &closes[closes.len().checked_sub(USUAL_DAYS + 1)?..];
    let mut moves: Vec<i64> = recent.windows(2).map(|pair| gap(pair[1], pair[0]).abs()).collect();
    moves.sort_unstable();

    Some(i64::midpoint(moves[(USUAL_DAYS - 1) / 2], moves[USUAL_DAYS / 2]))
}

/// How far `price` is above `base`, in hundredths of a percent. Negative when it is below.
fn gap(price: i64, base: i64) -> i64 {
    ((i128::from(price) - i128::from(base)) * 10_000 / i128::from(base.max(1))) as i64
}

/// `percent` percent of an amount.
fn part(amount: i64, percent: i64) -> i64 {
    (i128::from(amount) * i128::from(percent) / 100) as i64
}

fn percent(hundredths: i64) -> String {
    format!("{:.1}%", hundredths.abs() as f64 / 100.0)
}

fn above_or_below(hundredths: i64) -> String {
    let side = if hundredths < 0 { "below" } else { "above" };

    format!("{} {side}", percent(hundredths))
}

fn hours(hours: i64) -> String {
    match hours {
        0 => "under an hour".into(),
        1 => "1 hour".into(),
        hours if hours >= 48 && hours % 24 == 0 => format!("{} days", hours / 24),
        hours => format!("{hours} hours"),
    }
}
