//! What automatic trading does next. The settings decide, and nothing else.
//!
//! The page's preview and the real check both use `decide`, so they can't disagree. It only looks at what it is
//! given, and writes every word and figure it shows.

use std::cmp::Ordering;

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
/// The check that counts the others, when not all of them have to agree.
pub(super) const COUNT: &str = "Buy triggers";
/// The buy triggers: the setting in `Rules` each one is, and what its check is called.
pub(super) const TRIGGERS: [(&str, &str); 4] = [
    ("above_average", CLIMBING),
    ("dip", DIP),
    ("calm", CALM),
    ("greed", GREED),
];
const CLIMBING: &str = "Price against its average";
const DIP: &str = "Fall from its recent high";
pub(super) const CALM: &str = "Today's move";
const GREED: &str = "Fear & Greed";
/// Whether the market is fit to buy in.
pub(super) const MARKET: &str = "The market";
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
    /// The reason as figures. Empty when only words will do.
    pub sums: Vec<Sum>,
    /// Everything looked at before buying.
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    /// False for a trigger that others can stand in for, when not all of them have to agree.
    pub needed: bool,
    pub detail: String,
    /// The same as figures, when there are two to compare.
    pub sum: Option<Sum>,
}

/// Two figures side by side, such as "2.2% < 10%".
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sum {
    /// A name from `Icon.tsx`.
    pub icon: &'static str,
    pub label: String,
    pub now: String,
    pub sign: &'static str,
    pub limit: String,
    /// Where both figures come from.
    pub from: String,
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
            decision.sums.clear();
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
    let decision = |action, reason: String, sums| Decision {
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
        sums,
        checks: Vec::new(),
    };
    if let Some((why, sums)) = reason_to_sell(rules, coin, held) {
        return decision(Action::Sell, why, sums);
    }

    let level = |exit: Exit| Some((exit, exit.level(rules, coin, held)?));
    let (stop, floor) = level(Exit::Stop).expect("there is always a stop-loss");
    if rules.sells_at() > 1 {
        let met = met(rules, coin, held).len();
        return decision(
            Action::Hold,
            format!(
                "It sells if the price falls to {}, {} below now, or if {} of your {} sell triggers are met. Now it is \
                 {met}.",
                price_of(coin, floor),
                percent(gap(floor, coin.bid)),
                rules.sells_at(),
                rules.sell_triggers(),
            ),
            vec![stop.sum(rules, coin, held, floor), sells_met(rules, coin, held)],
        );
    }
    // The highest is the one it would reach first.
    let (stop, floor) = [Exit::Stop, Exit::Trail, Exit::Average]
        .into_iter()
        .filter_map(level)
        .max_by_key(|(_, price)| *price)
        .expect("there is always a stop-loss");
    let target = level(Exit::Gain);
    let gain = target.map_or_else(String::new, |(_, price)| {
        format!(", or rises to {}", price_of(coin, price))
    });

    decision(
        Action::Hold,
        format!(
            "It sells if the price falls to {}, {} below now{gain}.",
            price_of(coin, floor),
            percent(gap(floor, coin.bid)),
        ),
        [Some((stop, floor)), target]
            .into_iter()
            .flatten()
            .map(|(exit, price)| exit.sum(rules, coin, held, price))
            .collect(),
    )
}

fn price_of(coin: &Coin, price: i64) -> String {
    money(price, &coin.currency, coin.decimals)
}

/// What can close an open trade. The stop-loss always can alone. `Rules::sells_at` says how many of the others it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Exit {
    Stop,
    Trail,
    Average,
    Gain,
}

impl Exit {
    const TRIGGERS: [Exit; 3] = [Exit::Trail, Exit::Average, Exit::Gain];

    /// The price it acts at. `None` when it is off, or there isn't enough history.
    fn level(self, rules: &Rules, coin: &Coin, held: Held) -> Option<i64> {
        Some(match self {
            Exit::Stop => part(held.price, 100 - rules.stop_loss),
            Exit::Trail => part(held.peak.max(coin.bid), 100 - rules.trail?),
            Exit::Average => {
                let most = rules.below_average?;
                part(average(&coin.closes, rules.average_days)?, 100 - most)
            }
            Exit::Gain => part(held.price, 100 + rules.take_profit?),
        })
    }

    fn met(self, rules: &Rules, coin: &Coin, held: Held) -> bool {
        self.level(rules, coin, held).is_some_and(|price| match self {
            Exit::Stop | Exit::Trail => coin.bid <= price,
            Exit::Average => coin.bid < price,
            Exit::Gain => coin.bid >= price,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Exit::Stop => "Stop-loss",
            Exit::Trail => "Fall from its best",
            Exit::Average => "Fall below average",
            Exit::Gain => "Take-profit",
        }
    }

    /// Why it sold, once it is met.
    fn why(self, rules: &Rules, coin: &Coin, held: Held) -> String {
        let change = percent(gap(coin.bid, held.price));
        let of = Option::unwrap_or_default;
        match self {
            Exit::Stop => format!(
                "Down {change} since it was bought. Your stop-loss is {}%.",
                rules.stop_loss
            ),
            Exit::Trail => format!(
                "Down {} from its best price since then. Your limit is {}%.",
                percent(gap(coin.bid, held.peak)),
                of(rules.trail)
            ),
            Exit::Average => format!(
                "{} its {}-day average. Your limit is {}% below.",
                above_or_below(gap(coin.bid, of(average(&coin.closes, rules.average_days)))),
                rules.average_days,
                of(rules.below_average)
            ),
            Exit::Gain => format!(
                "Up {change} since it was bought. You asked for {}%.",
                of(rules.take_profit)
            ),
        }
    }

    /// The price now against the one it acts at.
    fn sum(self, rules: &Rules, coin: &Coin, held: Held, price: i64) -> Sum {
        let of = Option::unwrap_or_default;
        let from = match self {
            Exit::Stop => format!(
                "It sells at {}% below the {} it paid. That is your stop-loss.",
                rules.stop_loss,
                price_of(coin, held.price)
            ),
            Exit::Trail => format!(
                "The second is {most}% below {}, the best price since it was bought. The {most}% is your setting.",
                price_of(coin, held.peak.max(coin.bid)),
                most = of(rules.trail)
            ),
            Exit::Average => format!(
                "The second is {}% below its {}-day average of {}. Both are your settings.",
                of(rules.below_average),
                rules.average_days,
                price_of(coin, of(average(&coin.closes, rules.average_days)))
            ),
            Exit::Gain => format!(
                "The second is {}% above the {} it paid. That is your take-profit.",
                of(rules.take_profit),
                price_of(coin, held.price)
            ),
        };

        Sum {
            icon: if self == Exit::Gain { "rising" } else { "falling" },
            label: self.label().into(),
            now: price_of(coin, coin.bid),
            sign: sign(coin.bid, price),
            limit: price_of(coin, price),
            from: format!("The first figure is Kraken's price now. {from}"),
        }
    }
}

/// The sell triggers that are met now, besides the stop-loss.
fn met(rules: &Rules, coin: &Coin, held: Held) -> Vec<Exit> {
    Exit::TRIGGERS
        .into_iter()
        .filter(|exit| exit.met(rules, coin, held))
        .collect()
}

/// How many sell triggers are met, against how many it takes.
fn sells_met(rules: &Rules, coin: &Coin, held: Held) -> Sum {
    let met = met(rules, coin, held);
    let each: Vec<String> = [
        (Exit::Trail, rules.trail),
        (Exit::Average, rules.below_average),
        (Exit::Gain, rules.take_profit),
    ]
    .into_iter()
    .filter(|(_, level)| level.is_some())
    .map(|(exit, _)| format!("{}: {}", exit.label(), if met.contains(&exit) { "yes" } else { "no" }))
    .collect();
    let now = met.len() as i64;

    Sum {
        icon: "choose",
        label: "Sell triggers met".into(),
        now: now.to_string(),
        sign: sign(now, rules.sells_at()),
        limit: rules.sells_at().to_string(),
        from: format!("{}. The second figure is how many you asked for.", each.join(". ")),
    }
}

/// Whether any price between these could close a trade. It may say yes when none would, but never no when one would.
///
/// A fall that isn't enough at the lowest price isn't at any, and nor is a rise at the highest. So counting both at once
/// finds everything that could be met together in between.
pub(super) fn could_sell(rules: &Rules, coin: &mut Coin, held: Held, (low, high): (i64, i64)) -> bool {
    coin.bid = low;
    let stopped = Exit::Stop.met(rules, coin, held);
    let falls = met(rules, coin, held);
    coin.bid = high;
    let rises = met(rules, coin, held);
    let either = Exit::TRIGGERS
        .iter()
        .filter(|exit| falls.contains(exit) || rises.contains(exit))
        .count() as i64;

    stopped || (either > 0 && either >= rules.sells_at())
}

/// Every price at which one more or one fewer sell trigger is met.
pub(super) fn turning_points(rules: &Rules, coin: &Coin, held: Held) -> impl Iterator<Item = i64> {
    Exit::TRIGGERS
        .map(|exit| exit.level(rules, coin, held))
        .into_iter()
        .flatten()
}

/// The first reason to close an open trade, or as many as it takes together.
fn reason_to_sell(rules: &Rules, coin: &Coin, held: Held) -> Option<(String, Vec<Sum>)> {
    let mut reasons = Vec::new();
    if Exit::Stop.met(rules, coin, held) {
        reasons.push(Exit::Stop);
    } else {
        let met = met(rules, coin, held);
        if !met.is_empty() && met.len() as i64 >= rules.sells_at() {
            reasons.extend(met.into_iter().take(rules.sells_at() as usize));
        }
    }
    if reasons.is_empty() {
        return None;
    }
    let why: Vec<String> = reasons.iter().map(|exit| exit.why(rules, coin, held)).collect();
    let sums = reasons
        .iter()
        .filter_map(|exit| Some(exit.sum(rules, coin, held, exit.level(rules, coin, held)?)))
        .collect();

    Some((why.join(" "), sums))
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
            sums: Vec::new(),
            checks: Vec::new(),
        });
    }
    let signals = signals(rules, money, coin);
    let (spend, room) = room(rules, money, coin)?;
    let mut checks = vec![loss(rules, money), wait(rules, money)];
    if !signals.is_empty() && signals.iter().any(|check| !check.needed) {
        checks.push(buys_met(rules, &signals));
    }
    checks.extend(signals.iter().cloned());
    checks.push(room);
    checks.push(market(rules, coin));
    if let Some(why) = &coin.held_back {
        checks.push(Check {
            name: "The assistant",
            ok: false,
            needed: true,
            detail: format!("Held back: {}", why.trim_end_matches('.')),
            sum: None,
        });
    }

    let blocked = checks.iter().find(|check| check.needed && !check.ok);
    let said: Vec<&str> = signals
        .iter()
        .filter(|check| check.ok)
        .map(|check| check.detail.as_str())
        .collect();
    Ok(Decision {
        code: coin.code.clone(),
        name: coin.name.clone(),
        action: if blocked.is_some() { Action::Wait } else { Action::Buy },
        spend,
        amount: blocked.is_none().then(|| self::money(spend, "GBP", 2)),
        reason: blocked.map_or_else(|| format!("{}.", said.join(". ")), |check| format!("{}.", check.detail)),
        sums: match blocked {
            Some(check) => check.sum.iter().cloned().collect(),
            None => signals
                .iter()
                .filter(|check| check.ok)
                .filter_map(|check| check.sum.clone())
                .collect(),
        },
        checks,
    })
}

fn loss(rules: &Rules, money: &Money) -> Check {
    let limit = rules.max_loss * SCALE;
    let lost = self::money(money.lost.max(0), "GBP", 2);

    Check {
        name: "Total loss",
        ok: money.lost < limit,
        needed: true,
        detail: format!("Lost {lost} so far. Your limit is £{}", rules.max_loss),
        sum: Some(Sum {
            icon: "limit",
            label: "Lost so far".into(),
            now: lost,
            sign: sign(money.lost.max(0), limit),
            limit: format!("£{}", rules.max_loss),
            from: "What its trades have lost since the limit began counting, against your loss limit.".into(),
        }),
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

    let sum = money.last_trade.filter(|_| !missed).map(|ago| Sum {
        icon: "clock",
        label: "Last trade".into(),
        now: hours(ago / 3_600),
        sign: sign(ago / 3_600, rules.wait_hours),
        limit: hours(rules.wait_hours),
        from: "Time since its last trade, against the wait you set between trades.".into(),
    });

    Check {
        name: "Time since the last trade",
        ok: !missed && money.last_trade.is_none_or(|ago| ago >= rules.wait_hours * 3_600),
        needed: true,
        detail,
        sum,
    }
}

/// How many buy triggers are met, against how many it takes.
fn buys_met(rules: &Rules, signals: &[Check]) -> Check {
    let met = signals.iter().filter(|check| check.ok).count() as i64;
    let each: Vec<String> = signals
        .iter()
        .map(|check| format!("{}: {}", check.name, if check.ok { "yes" } else { "no" }))
        .collect();
    let needs = rules.buys_at();

    Check {
        name: COUNT,
        ok: met >= needs,
        needed: true,
        detail: format!(
            "{met} of your {} buy triggers are met. You asked for {needs}",
            signals.len()
        ),
        sum: Some(Sum {
            icon: "choose",
            label: "Buy triggers met".into(),
            now: met.to_string(),
            sign: sign(met, needs),
            limit: needs.to_string(),
            from: format!("{}. The second figure is how many you asked for.", each.join(". ")),
        }),
    }
}

/// The signals that are switched on. All of them have to agree, unless the person asked for fewer.
fn signals(rules: &Rules, money: &Money, coin: &Coin) -> Vec<Check> {
    let needed = rules.buys_at() == rules.buy_triggers();
    let unknown = |name, what: &str| Check {
        name,
        ok: false,
        needed,
        detail: format!("There isn't enough history for its {what}"),
        sum: None,
    };
    let mut signals = Vec::new();

    if let Some(least) = rules.above_average {
        let name = CLIMBING;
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
                    needed,
                    detail: format!("{} its {days}-day average{wanted}", above_or_below(away)),
                    sum: Some(percents(
                        "chart",
                        format!("Against {days}-day average"),
                        away,
                        least * 100,
                        format!(
                            "Kraken's price now is {}. Its average over the last {days} days is {}. It buys at {least}% \
                             above that or more, which is your setting.",
                            price_of(coin, coin.bid),
                            price_of(coin, average)
                        ),
                    )),
                }
            }
        });
    }

    if let Some(most) = rules.calm {
        let name = CALM;
        signals.push(match (coin.closes.last(), usual_move(&coin.closes)) {
            (Some(&yesterday), Some(usual)) => {
                let today = gap(coin.bid, yesterday);
                let ok = today.abs() * 10 <= usual * most;
                let sum = percents(
                    "jumpy",
                    "Today's move".into(),
                    today.abs(),
                    usual * most / 10,
                    format!(
                        "Kraken's price now is {}. Yesterday it finished at {}. It usually moves {} a day, and your \
                         setting allows {} times that.",
                        price_of(coin, coin.bid),
                        price_of(coin, yesterday),
                        percent(usual),
                        most as f64 / 10.0
                    ),
                );
                let (up, rise) = if today < 0 { ("Down", "fall") } else { ("Up", "rise") };
                let (today, usual) = (percent(today), percent(usual));
                Check {
                    name,
                    ok,
                    needed,
                    detail: if ok {
                        format!("{up} {today} today, which is normal for it")
                    } else {
                        format!("Today's {rise} is too big: {today}, against a usual {usual}")
                    },
                    sum: Some(sum),
                }
            }
            _ => unknown(name, "usual move"),
        });
    }

    if let Some(least) = rules.dip {
        let name = DIP;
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
                    needed,
                    detail: format!("{} below its {HIGH_DAYS}-day high{wanted}", percent(fall)),
                    sum: Some(percents(
                        "falling",
                        format!("Below {HIGH_DAYS}-day high"),
                        fall,
                        least * 100,
                        format!(
                            "Kraken's price now is {}. Its highest daily finish in {HIGH_DAYS} days, or now if that is \
                             higher, is {}. It buys after a fall of {least}% or more, which is your setting.",
                            price_of(coin, coin.bid),
                            price_of(coin, high.max(coin.bid))
                        ),
                    )),
                }
            }
            _ => unknown(name, &format!("{HIGH_DAYS}-day high")),
        });
    }

    if let Some(most) = rules.greed {
        signals.push(match money.greed {
            None => Check {
                name: GREED,
                ok: false,
                needed,
                detail: "The Fear & Greed Index can't be read".into(),
                sum: None,
            },
            Some(index) => Check {
                name: GREED,
                ok: index <= most,
                needed,
                detail: format!("The Fear & Greed Index is {index}. Your limit is {most}"),
                sum: Some(Sum {
                    icon: "gauge",
                    label: "Fear & Greed".into(),
                    now: index.to_string(),
                    sign: sign(index, most),
                    limit: most.to_string(),
                    from: "Today's Fear & Greed Index, from 0 for fear to 100 for greed, against the most you set."
                        .into(),
                }),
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
    let coins_limit = part(money.total, rules.most_in_coins);
    let one_limit = part(money.total, rules.most_in_one);
    // What is left under each limit, why that can stop a buy, and how to show it.
    let limits = [
        (
            rules.biggest_buy * SCALE,
            format!("Your max order, £{}, is less than Kraken accepts", rules.biggest_buy),
            ("buy", "Max order".into(), "The first figure is your setting.".into()),
        ),
        (
            rules.most_a_day * SCALE - money.bought_today,
            format!(
                "It bought {} in the last 24 hours. Your limit is £{}",
                pounds(money.bought_today),
                rules.most_a_day
            ),
            (
                "clock",
                "Left to spend today".into(),
                format!(
                    "Your limit is £{} a day. It bought {} in the last 24 hours.",
                    rules.most_a_day,
                    pounds(money.bought_today)
                ),
            ),
        ),
        (
            coins_limit - money.in_coins,
            format!(
                "{:.0}% of your account is in coins. Your limit is {}%",
                share(money.in_coins),
                rules.most_in_coins
            ),
            (
                "share",
                "Room for coins".into(),
                format!(
                    "Your limit is {}% of your account, which is {}. You have {} in coins.",
                    rules.most_in_coins,
                    pounds(coins_limit),
                    pounds(money.in_coins)
                ),
            ),
        ),
        (
            one_limit - coin.worth,
            format!(
                "{:.0}% of your account is in {}. Your limit is {}%",
                share(coin.worth),
                coin.name,
                rules.most_in_one
            ),
            (
                "share",
                format!("Room for {}", coin.name),
                format!(
                    "Your limit is {}% of your account, which is {}. You have {} in {}.",
                    rules.most_in_one,
                    pounds(one_limit),
                    pounds(coin.worth),
                    coin.name
                ),
            ),
        ),
        (
            money.free,
            format!("Only {} of your {cash} is free to spend", pounds(money.free)),
            (
                "real",
                "Free to spend".into(),
                format!("The first figure is your {cash} on Kraken that isn't tied up."),
            ),
        ),
        match money.cap {
            Some(cap) => (
                cap - money.at_work,
                format!("The server's limit of £{} is in use", cap / SCALE),
                (
                    "limit",
                    "Left of the server's limit".into(),
                    format!(
                        "The server allows £{} in all. {} is in use.",
                        cap / SCALE,
                        pounds(money.at_work)
                    ),
                ),
            ),
            None => (
                0,
                "LIVE_MAX_GBP isn't set on the server, so it can't buy".into(),
                (
                    "limit",
                    "Server's limit".into(),
                    "LIVE_MAX_GBP isn't set on the server, so it can't buy.".into(),
                ),
            ),
        },
    ];
    let (most, why, (icon, label, from)) = limits
        .into_iter()
        .min_by_key(|(most, ..)| *most)
        .expect("there are always some limits");
    let ok = most > 0 && accepted(coin, buy_size(coin, most)?);
    let least = smallest_buy(coin)?;
    // To the penny, rounded so the figures shown agree with the answer.
    let penny = SCALE / 100;
    let left = most.max(0) / penny * penny;
    let needed = if ok { least / penny } else { (least + penny - 1) / penny } * penny;

    Ok((
        most.max(0),
        Check {
            name: "Your limits",
            ok,
            needed: true,
            detail: if ok {
                format!("There is room to spend {}", pounds(most))
            } else {
                why
            },
            sum: Some(Sum {
                icon,
                label,
                now: pounds(left),
                sign: sign(left, needed),
                limit: pounds(needed),
                from: format!(
                    "{from} The second is about the least Kraken lets you spend on {}, fee included.",
                    coin.name
                ),
            }),
        },
    ))
}

/// About the fewest pounds that buy an order Kraken would take, fee included.
fn smallest_buy(coin: &Coin) -> laravel::Result<i64> {
    let price = i128::from(buy_size(coin, 0)?.limit_price);
    let scale = i128::from(SCALE);
    let step = i128::from(step(coin.lot_decimals));
    let units = ceil(i128::from(coin.min_cost) * scale, price).max(i128::from(coin.min_units));
    let cost = ceil(ceil(units, step) * step * price, scale);
    let with_fee = ceil(cost * i128::from(10_000 + pilot::settings()?.fee_bps), 10_000);

    Ok(ceil(with_fee * i128::from(coin.rate), scale) as i64)
}

/// Whether the market is fit to buy in, and wouldn't be sold again straight away.
fn market(rules: &Rules, coin: &Coin) -> Check {
    let check = |ok, detail: String, sum| Check {
        name: MARKET,
        ok,
        needed: true,
        detail,
        sum,
    };
    let spread = gap(coin.ask, coin.bid);
    let sum = percents(
        "swap",
        "Buy and sell gap".into(),
        spread,
        WIDEST,
        format!(
            "Buying costs {} on Kraken now, and selling brings {}. Breakwater never buys when the gap is over {}%.",
            price_of(coin, coin.ask),
            price_of(coin, coin.bid),
            WIDEST / 100
        ),
    );
    if spread > WIDEST {
        let spread = percent(spread);
        return check(
            false,
            format!("Buying costs {spread} more than selling, which is too much"),
            Some(sum),
        );
    }
    let bought = Held {
        units: 0,
        price: coin.ask,
        peak: coin.ask,
    };
    match reason_to_sell(rules, coin, bought) {
        Some((why, _)) => check(
            false,
            format!("It would sell again at once. {}", why.trim_end_matches('.')),
            None,
        ),
        None => check(true, "Kraken is taking orders for it".into(), Some(sum)),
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

fn sign(now: i64, limit: i64) -> &'static str {
    match now.cmp(&limit) {
        Ordering::Less => "<",
        Ordering::Equal => "=",
        Ordering::Greater => ">",
    }
}

/// Compares two hundredths of a percent. A second decimal place appears when one would make them look equal.
fn percents(icon: &'static str, label: String, now: i64, limit: i64, from: String) -> Sum {
    let show = |value: i64, places: usize| {
        let text = format!("{:.places$}", value.abs() as f64 / 100.0);
        let below = value < 0 && text.contains(|digit: char| ('1'..='9').contains(&digit));
        format!("{}{text}%", if below { "−" } else { "" })
    };
    let places = if now != limit && show(now, 1) == show(limit, 1) {
        2
    } else {
        1
    };

    Sum {
        icon,
        label,
        now: show(now, places),
        sign: sign(now, limit),
        limit: show(limit, places).replace(".0%", "%"),
        from,
    }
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
