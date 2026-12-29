//! Settings that can't work, or probably don't do what the person thinks. This only looks at how the settings fit
//! together and what the fees cost. Finding nothing doesn't mean they will make money.

use serde::Serialize;

use crate::models::Rules;

const WHOLE: i64 = 10_000;
/// What a gain must leave after the fees, in hundredths of a percent, to cover the gap between buying and selling
/// prices.
const MARGIN: i64 = 20;
/// Percent. Gains up to this are mostly eaten by fees, and falls below this happen on ordinary days.
const SMALL_GAIN: i64 = 5;
const SMALL_FALL: i64 = 5;
const SHORT_AVERAGE: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Not saved, unless it was saved before this was checked.
    Refuse,
    Warn,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub level: Level,
    /// The setting in `Rules` it is about.
    pub field: &'static str,
    pub message: String,
}

/// Everything worth saying about these settings, refusals first.
pub fn review(rules: &Rules, fee_bps: i64) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(always_buys(rules));
    findings.extend(counts(rules));
    findings.extend(gain(rules, fee_bps));
    findings.extend(falls(rules));
    findings.extend(average(rules, fee_bps));
    findings.extend(idle_signals(rules));
    findings.sort_by_key(|one| one.level == Level::Warn);

    findings
}

/// The first reason to refuse these settings that none of the `saved` ones has already. Someone with an old problem
/// can still make their settings safer without having to put it right first.
pub fn refusal(rules: &Rules, saved: &[Rules], fee_bps: i64) -> Option<Finding> {
    let old: Vec<Finding> = saved.iter().flat_map(|one| review(one, fee_bps)).collect();

    review(rules, fee_bps)
        .into_iter()
        .find(|one| one.level == Level::Refuse && !old.contains(one))
}

/// How far a price must rise to cover the fees for buying and selling, in hundredths of a percent.
pub fn break_even_bps(fee_bps: i64) -> i64 {
    up(2 * fee_bps * WHOLE, WHOLE - fee_bps)
}

/// Hundredths of a percent in words, such as "1.6%".
pub fn percent(bps: i64) -> String {
    let tenths = (bps + 5) / 10;

    format!("{}.{}%", tenths / 10, tenths % 10)
}

fn refuse(field: &'static str, message: impl Into<String>) -> Finding {
    Finding {
        level: Level::Refuse,
        field,
        message: message.into(),
    }
}

fn warn(field: &'static str, message: impl Into<String>) -> Finding {
    Finding {
        level: Level::Warn,
        field,
        message: message.into(),
    }
}

/// A limit of 100 on the Fear & Greed Index is always met, so it never stands between the bot and a buy.
fn always_buys(rules: &Rules) -> Option<Finding> {
    if rules.buy_triggers() == 0 {
        return Some(refuse(
            "above_average",
            "Keep at least one of these on, or it would buy all the time.",
        ));
    }
    let always = i64::from(rules.greed.is_some_and(|most| most >= 100));

    (rules.buys_at() <= always).then(|| {
        refuse(
            "greed",
            "A Fear & Greed limit of 100 never stops a buy, so it would buy all the time. Lower it, or switch on \
             another reason to buy.",
        )
    })
}

/// What asking for some of the triggers, and not all or any one of them, changes.
fn counts(rules: &Rules) -> Vec<Finding> {
    let mut findings = Vec::new();
    let (needs, all) = (rules.buys_at(), rules.buy_triggers());
    if needs < all {
        findings.push(warn(
            "buy_needs",
            format!("It buys when any {needs} of your {all} buy triggers are met, even if the others say no."),
        ));
    }
    let needs = rules.sells_at();
    if needs > 1 {
        findings.push(warn(
            "sell_needs",
            format!(
                "It takes {needs} sell triggers at the same time to sell, so a gain can slip away. Only your stop-loss \
                 sells alone, and only that waits on Kraken."
            ),
        ));
    }

    findings
}

fn gain(rules: &Rules, fee_bps: i64) -> Option<Finding> {
    let gain = rules.take_profit?;
    let rise = break_even_bps(fee_bps);
    if gain * 100 < rise + MARGIN {
        return Some(refuse(
            "take_profit",
            format!(
                "Selling after a {gain}% rise would lose money. The price must rise about {} just to cover the fees. \
                 Choose {}% or more.",
                percent(rise),
                up(rise + MARGIN, 100),
            ),
        ));
    }
    if gain > SMALL_GAIN {
        return None;
    }
    let left = (WHOLE + gain * 100) * (WHOLE - fee_bps) / (WHOLE + fee_bps) - WHOLE;
    let fall = most_it_falls(rules);
    // Of 100 trades that each end at the gain or at the fall, how many gains it takes to lose nothing.
    let wins = up(
        100 * (WHOLE * (WHOLE + fee_bps) - (WHOLE - fall * 100) * (WHOLE - fee_bps)),
        (gain + fall) * 100 * (WHOLE - fee_bps),
    );

    Some(warn(
        "take_profit",
        format!(
            "Selling after a {gain}% rise leaves you about {} after fees. If your other trades each fall {fall}%, \
             about {wins} in every 100 must gain just to break even.",
            percent(left),
        ),
    ))
}

/// Percent below what it paid at which it always sells. Its best price is never below what it paid.
fn most_it_falls(rules: &Rules) -> i64 {
    rules
        .selling_alone()
        .trail
        .map_or(rules.stop_loss, |trail| trail.min(rules.stop_loss))
}

/// The settings that sell after a fall. `Exit` in `plan.rs` says when each one acts.
fn falls(rules: &Rules) -> Vec<Finding> {
    let stop = rules.stop_loss;
    let mut findings = Vec::new();
    let mut stop_is_used = true;

    if rules.below_average.or(rules.trail).or(rules.take_profit).is_none() {
        findings.push(warn(
            "stop_loss",
            "Your stop-loss is the only thing that makes it sell, so it can only ever sell at a loss. Switch on \
             another reason to sell.",
        ));
    }
    if let Some(trail) = rules.selling_alone().trail {
        if trail <= stop {
            stop_is_used = false;
            findings.push(warn(
                "stop_loss",
                format!(
                    "Your {stop}% stop-loss changes nothing. It always sells by the time the price has fallen \
                     {trail}% from its best."
                ),
            ));
        } else if let Some(gain) = rules.take_profit
            // The best price it can see and still hold is just under the gain, so this is as high as `trail` reaches.
            && (100 + gain) * (100 - trail) <= 100 * (100 - stop)
        {
            findings.push(warn(
                "trail",
                format!(
                    "Selling {trail}% below its best price will never happen. It sells first, either after a {gain}% \
                     rise or at your {stop}% stop-loss."
                ),
            ));
        }
        if trail < SMALL_FALL {
            findings.push(warn(
                "trail",
                format!(
                    "A coin can easily fall {trail}% in an ordinary day, so it will often sell soon after buying, \
                     before the price has had time to rise."
                ),
            ));
        }
    }
    if stop_is_used && stop < SMALL_FALL {
        findings.push(warn(
            "stop_loss",
            format!("A coin can easily fall {stop}% in an ordinary day, so your stop-loss will often sell at a loss."),
        ));
    }

    findings
}

fn average(rules: &Rules, fee_bps: i64) -> Vec<Finding> {
    let mut findings = Vec::new();
    let days = rules.average_days;
    if rules.above_average.or(rules.below_average).is_some() && days < SHORT_AVERAGE {
        findings.push(warn(
            "average_days",
            format!(
                "A {days}-day average follows every small move, so it may buy and sell often. Each time costs fees."
            ),
        ));
    }
    let sells_below = rules.selling_alone().below_average;
    // Unless it must be climbing, only `market` in `plan.rs` limits how low it buys, by refusing what it would sell at once.
    let climbs = rules.above_average.is_some() && rules.buys_at() == rules.buy_triggers();
    if let Some(below) = sells_below
        && !climbs
        && always_buys(rules).is_none()
    {
        let (most, cost) = (format!("{below}% below its average"), percent(break_even_bps(fee_bps)));
        findings.push(warn(
            "below_average",
            match rules.dip {
                Some(dip) => format!(
                    "It never buys a coin more than {most}, because it would sell it again at once. A coin that has \
                     fallen {dip}% is often that low, so it may miss most dips. If it does buy, a small fall can make \
                     it sell."
                ),
                None => format!(
                    "It can buy a coin that is already {most}, and it sells below that. So a small fall can make it \
                     sell soon after buying. Each time costs about {cost} in fees."
                ),
            },
        ));
    } else if let (Some(above), Some(below)) = (rules.above_average, sells_below) {
        let (apart, rise) = (above + below, break_even_bps(fee_bps));
        if apart * 100 < rise + MARGIN {
            let levels = if apart == 0 {
                "It buys and sells at the same level".into()
            } else {
                format!("Its levels for buying and selling are only {apart}% apart")
            };
            findings.push(warn(
                "below_average",
                format!(
                    "{levels}, so small ups and downs can make it buy and sell again and again. Each time costs \
                     about {} in fees.",
                    percent(rise),
                ),
            ));
        }
    }
    if let (Some(above), Some(dip)) = (rules.above_average, rules.dip)
        && rules.buys_at() == rules.buy_triggers()
    {
        findings.push(warn(
            "dip",
            format!(
                "To buy, the price must be {dip}% below its recent high and {above}% above its average at the same \
                 time. That is rare, so it may hardly ever buy."
            ),
        ));
    }

    findings
}

/// Signals set so loosely that they stop nothing.
fn idle_signals(rules: &Rules) -> Vec<Finding> {
    let mut findings = Vec::new();
    let others = rules.above_average.or(rules.calm).or(rules.dip).is_some();
    if others && rules.greed.is_some_and(|most| most >= 100) {
        findings.push(warn(
            "greed",
            "The Fear & Greed Index is never above 100, so this is always met.",
        ));
    }
    if rules.calm.is_some_and(|most| most >= 50) {
        findings.push(warn(
            "calm",
            "Hardly any day moves more than 5 times the usual, so this is almost always met.",
        ));
    }

    findings
}

fn up(amount: i64, by: i64) -> i64 {
    (amount + by - 1) / by
}
