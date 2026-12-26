//! Whether some settings held up on past prices, as one of four plain answers.
//!
//! It can only find reasons for doubt. None of this can show that something will make money.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{E, EULER_GAMMA, PI};

use laravel::db;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::account::ceil;
use super::past::{Costs, Entry, Market, Past, Prices, Trade};
use super::{markets, plan};
use crate::models::Rules;

// These are judgement calls, not laws. Raising one makes the best answer harder to get.

/// Fewer finished trades than this can't tell skill from luck.
const FEWEST_TRADES: usize = 30;
/// Costs are tried at this percent of normal.
const DEARER: i64 = 150;
/// How far each setting is moved, in percent. Small whole numbers move by one, which is further.
const NUDGE: i64 = 15;
/// Percent of the nudged versions that must still make money.
const STEADY_ENOUGH: i64 = 70;
/// The most of the gain, in percent, that may come from one trade or one year.
const MOST_FROM_ONE: i64 = 50;
/// Versions that buy at random times, and the percent of them it must do better than.
const RANDOM_VERSIONS: usize = 1_000;
const BETTER_THAN_RANDOM: i64 = 95;
/// Moments to buy at that those versions pick from.
const RANDOM_MOMENTS: usize = 1_000;
/// How sure it must be, in percent, that the gain wasn't luck, after allowing for every version tried.
const SURE_ENOUGH: i64 = 95;
/// Mixes of the same trades used for the likely range, which leaves out this many at each end.
const MIXES: usize = 1_000;
const LEFT_OUT: usize = MIXES / 20;
/// The same random numbers every time, so the same settings always get the same answer.
const SEED: u64 = 20_180_201;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    LostMoney,
    NotEnoughEvidence,
    Fragile,
    HeldUp,
}

/// Pounds are scaled. Shares are whole percents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
pub struct Verdict {
    pub answer: Answer,
    /// The answer in words, and why, the most important first.
    pub summary: String,
    pub reasons: Vec<String>,
    pub past: Past,
    /// What the finished trades could have made with ordinary good or bad luck. `None` with too few of them.
    pub likely: Option<(i64, i64)>,
    /// Versions this person has tried, this one included.
    pub tries: i64,
    /// Only looked at when it made money over enough trades.
    pub checks: Option<Checks>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checks {
    /// Made when every cost is half as much again.
    pub made_if_dearer: i64,
    /// Versions with one setting moved a little, and how many of them made money.
    pub nudged: i64,
    pub nudged_good: i64,
    /// The share of versions buying at random times that did worse. `None` when they couldn't be tried.
    pub better_than_random: Option<i64>,
    /// How sure it is that the gain wasn't luck, allowing for `tries`.
    pub sure: i64,
    /// The year that made the most.
    pub best_year: i64,
    /// Shares of what the finished trades made. `None` when they lost money between them.
    pub from_best_trade: Option<i64>,
    pub from_best_year: Option<i64>,
}

/// `None` when there aren't enough days to try them on. It takes a second or two of hard work, so call it inside
/// `task::spawn_blocking`.
pub fn judge(
    rules: &Rules,
    markets: &[Market],
    moods: &HashMap<i64, i64>,
    start: i64,
    cap: Option<i64>,
    fee_bps: i64,
    tries: i64,
) -> laravel::Result<Option<Verdict>> {
    let nudged = nudged(rules);
    let warm_up = nudged.iter().chain([rules]).map(days_needed).max().unwrap_or_default();
    let Some(prices) = Prices::new(markets, rules.greed.map(|_| moods), warm_up) else {
        return Ok(None);
    };
    let tries = tries.max(1);
    let costs = Costs::normal(fee_bps);
    let made = |rules: &Rules, costs| Ok::<_, laravel::Error>(prices.replay(rules, start, cap, costs)?.past.made);
    let replay = prices.replay(rules, start, cap, costs)?;
    let (past, trades) = (prices.beside_keeping(replay.past, rules, costs), replay.trades);
    let enough = trades.len() >= FEWEST_TRADES;

    let checks = if enough && past.made > 0 {
        let mut nudged_good = 0;
        for rules in &nudged {
            nudged_good += i64::from(made(rules, costs)? > 0);
        }
        let (best_year, from_best_trade, from_best_year) = concentration(&trades);

        Some(Checks {
            made_if_dearer: made(rules, costs.times(DEARER))?,
            nudged: nudged.len() as i64,
            nudged_good,
            better_than_random: better_than_random(
                &trades,
                &prices.entries(rules, costs, RANDOM_MOMENTS)?,
                prices.steps(),
            ),
            sure: sure(&gains(&trades), tries),
            best_year,
            from_best_trade,
            from_best_year,
        })
    } else {
        None
    };

    let (answer, reasons) = answer(rules, &past, checks.as_ref(), tries);
    Ok(Some(Verdict {
        answer,
        summary: summary(answer, past.made),
        reasons,
        past,
        likely: enough.then(|| likely(&trades)),
        tries,
        checks,
    }))
}

fn summary(answer: Answer, made: i64) -> String {
    match answer {
        Answer::LostMoney => return format!("On past prices, this lost {}.", pounds(made.abs())),
        Answer::NotEnoughEvidence => "There isn't enough evidence to say.",
        Answer::Fragile => "This made money, but we found reasons to doubt it.",
        Answer::HeldUp => "This held up in our checks. It may still lose money.",
    }
    .into()
}

/// A few losing trades are as likely to be bad luck as a few winning ones are to be good luck, so both are "not
/// enough evidence". Reaching the loss limit is different. It has stopped for good, so no more trades will ever
/// come, and that is what would have happened to the money.
fn answer(rules: &Rules, past: &Past, checks: Option<&Checks>, tries: i64) -> (Answer, Vec<String>) {
    let few = past.trades < FEWEST_TRADES as i64;
    let mut reasons = Vec::new();
    if past.made <= 0 && past.stopped.is_some() {
        reasons.push(format!(
            "It reached your £{} loss limit and stopped buying.",
            rules.max_loss
        ));
        reasons.push(kept(past));
        return (Answer::LostMoney, reasons);
    }
    if few {
        reasons.push(match past.trades {
            0 => "It never finished a trade.".into(),
            1 => format!("It finished only 1 trade. We look for at least {FEWEST_TRADES}."),
            trades => format!("It finished only {trades} trades. We look for at least {FEWEST_TRADES}."),
        });
        if past.trades > 0 {
            let so_far = if past.made < 0 { "loss" } else { "gain" };
            reasons.push(format!("With so few, a {so_far} may just be luck."));
        }
        return (Answer::NotEnoughEvidence, reasons);
    }
    let Some(checks) = checks else {
        reasons.push(format!(
            "It lost {} over {} finished trades, after fees.",
            pounds(-past.made),
            past.trades
        ));
        reasons.push(kept(past));
        return (Answer::LostMoney, reasons);
    };

    let doubts = doubts(past, checks, tries);
    if !doubts.is_empty() {
        reasons.extend(doubts);
        reasons.push(kept(past));
        return (Answer::Fragile, reasons);
    }
    reasons.push("It still made money with costs half as high again.".into());
    reasons.push(format!(
        "We changed each setting a little, and {} of {} versions still made money.",
        checks.nudged_good, checks.nudged
    ));
    if let Some(share) = checks.better_than_random {
        reasons.push(format!(
            "It did better than {share}% of versions that bought at random times."
        ));
    }
    reasons.push(kept(past));

    (Answer::HeldUp, reasons)
}

/// Every reason not to rely on a gain.
fn doubts(past: &Past, checks: &Checks, tries: i64) -> Vec<String> {
    let mut doubts = Vec::new();
    if checks.made_if_dearer <= 0 {
        doubts.push("It would have lost money with costs half as high again.".into());
    }
    if checks.nudged_good * 100 < checks.nudged * STEADY_ENOUGH {
        doubts.push(format!(
            "We changed each setting a little, and only {} of {} versions still made money.",
            checks.nudged_good, checks.nudged
        ));
    }
    match (checks.from_best_trade, checks.from_best_year) {
        (Some(trade), Some(year)) => {
            if trade > MOST_FROM_ONE {
                doubts.push("More than half of the gain came from one trade.".into());
            }
            if year > MOST_FROM_ONE {
                doubts.push(format!(
                    "More than half of the gain came from one year, {}.",
                    checks.best_year
                ));
            }
        }
        _ => doubts.push("Its finished trades lost money. Only what it still held was ahead.".into()),
    }
    match checks.better_than_random {
        Some(share) if share < BETTER_THAN_RANDOM => doubts.push(format!(
            "Buying at random times often did as well. It beat only {share}% of those versions."
        )),
        None => doubts.push("We couldn't compare it with buying at random times.".into()),
        Some(_) => {}
    }
    if checks.sure < SURE_ENOUGH {
        doubts.push(if tries > 1 {
            format!("The gain could be luck. You have tried {tries} versions, and with more tries one is likelier to look good.")
        } else {
            "The gain is small enough to be luck.".into()
        });
    }
    if past.kept >= past.made && past.kept_worst_fall <= past.worst_fall {
        doubts.push("Buying once and keeping it made more, and fell less.".into());
    }

    doubts
}

fn kept(past: &Past) -> String {
    let did = if past.kept < 0 { "lost" } else { "made" };

    format!(
        "Buying once and keeping it {did} {}, and was down {} at worst. Cash would have stayed the same.",
        pounds(past.kept.abs()),
        pounds(past.kept_worst_fall)
    )
}

fn pounds(amount: i64) -> String {
    markets::money(amount, "GBP", 2)
}

/// Finished days a decision looks back over.
fn days_needed(rules: &Rules) -> usize {
    let average = (uses_average(rules)).then_some(rules.average_days as usize);
    let usual = rules.calm.map(|_| plan::USUAL_DAYS + 1);
    let high = rules.dip.map(|_| plan::HIGH_DAYS);

    [average, usual, high].into_iter().flatten().max().unwrap_or_default()
}

fn uses_average(rules: &Rules) -> bool {
    rules.above_average.is_some() || rules.below_average.is_some()
}

/// The same settings with one signal moved a little, down and then up. Amounts aren't signals, so they stay. The
/// ranges are the ones `Rules` allows.
fn nudged(rules: &Rules) -> Vec<Rules> {
    type Set = fn(&mut Rules, i64);
    let signals: [(Option<i64>, i64, i64, Set); 10] = [
        (
            uses_average(rules).then_some(rules.average_days),
            5,
            200,
            |rules, to| rules.average_days = to,
        ),
        (rules.above_average, 0, 50, |rules, to| rules.above_average = Some(to)),
        (rules.calm, 5, 50, |rules, to| rules.calm = Some(to)),
        (rules.dip, 1, 50, |rules, to| rules.dip = Some(to)),
        (rules.greed, 10, 100, |rules, to| rules.greed = Some(to)),
        (Some(rules.wait_hours), 1, 168, |rules, to| rules.wait_hours = to),
        (Some(rules.stop_loss), 1, 50, |rules, to| rules.stop_loss = to),
        (rules.below_average, 0, 50, |rules, to| rules.below_average = Some(to)),
        (rules.trail, 1, 50, |rules, to| rules.trail = Some(to)),
        (rules.take_profit, 1, 200, |rules, to| rules.take_profit = Some(to)),
    ];

    signals
        .into_iter()
        .flat_map(|(now, least, most, set)| {
            let versions = now.map(|now| {
                let by = ((now * NUDGE + 50) / 100).max(1);
                [now - by, now + by].map(|to| (least..=most).contains(&to).then_some(to))
            });

            versions.into_iter().flatten().flatten().map(move |to| {
                let mut rules = rules.clone();
                set(&mut rules, to);
                rules
            })
        })
        .collect()
}

/// The best year, then the shares of the total from the best trade and from that year.
fn concentration(trades: &[Trade]) -> (i64, Option<i64>, Option<i64>) {
    let made = |trade: &Trade| trade.got - trade.paid;
    let mut years: BTreeMap<i64, i64> = BTreeMap::new();
    for trade in trades {
        *years.entry(year(trade.closed_at)).or_default() += made(trade);
    }
    let total: i64 = trades.iter().map(made).sum();
    let best_trade = trades.iter().map(made).max().unwrap_or_default();
    let (best_year, most) = years.into_iter().max_by_key(|year| year.1).unwrap_or_default();
    // Rounded up, so just over half is never shown as half.
    let share = |part: i64| (total > 0).then(|| ceil(i128::from(part) * 100, i128::from(total)) as i64);

    (best_year, share(best_trade), share(most))
}

fn year(time: i64) -> i64 {
    Timestamp::from_second(time)
        .ok()
        .and_then(|time| time.strftime("%Y").to_string().parse().ok())
        .unwrap_or_default()
}

fn gains(trades: &[Trade]) -> Vec<f64> {
    trades
        .iter()
        .map(|trade| trade.got as f64 / trade.paid.max(1) as f64 - 1.0)
        .collect()
}

/// The percent of random versions that made less on each trade. Each one makes as many trades in each coin, spends
/// about as long out of the market between them, and never has two open in the same coin.
fn better_than_random(trades: &[Trade], entries: &[Vec<Entry>], steps: usize) -> Option<i64> {
    let ours = mean(&gains(trades));
    let mut wanted: Vec<(usize, usize)> = vec![(0, 0); entries.len()];
    for trade in trades {
        wanted[trade.coin].0 += 1;
        wanted[trade.coin].1 += trade.closed - trade.opened;
    }
    if wanted
        .iter()
        .zip(entries)
        .any(|((count, _), entries)| *count > 0 && entries.is_empty())
    {
        return None;
    }

    let mut random = Random(SEED);
    let mut worse = 0;
    for _ in 0..RANDOM_VERSIONS {
        let mut total = 0.0;
        for ((count, held), entries) in wanted.iter().zip(entries).filter(|(wanted, _)| wanted.0 > 0) {
            let longest_gap = 2 * (steps - held.min(&steps)) / count + 1;
            let mut at = random.below(steps);
            for _ in 0..*count {
                at = (at + random.below(longest_gap)) % steps;
                let next = entries.partition_point(|entry| entry.opened < at);
                let entry = entries.get(next).unwrap_or(&entries[0]);
                total += entry.gain;
                at = entry.closed % steps;
            }
        }
        worse += i64::from(total / (trades.len() as f64) < ours);
    }

    Some(worse * 100 / RANDOM_VERSIONS as i64)
}

/// The total of the same number of trades drawn again and again from these, without the best and worst few.
fn likely(trades: &[Trade]) -> (i64, i64) {
    let mut random = Random(SEED);
    let mut totals: Vec<i64> = (0..MIXES)
        .map(|_| {
            (0..trades.len())
                .map(|_| &trades[random.below(trades.len())])
                .map(|trade| trade.got - trade.paid)
                .sum()
        })
        .collect();
    totals.sort_unstable();

    (totals[LEFT_OUT], totals[MIXES - 1 - LEFT_OUT])
}

/// The Deflated Sharpe ratio of Bailey and López de Prado, on the gain of each trade, as a percent rounded down.
///
/// It asks how likely a gain this steady is when the best of `tries` worthless versions would look good too. How
/// much those versions really varied isn't kept, so each counts as wholly separate, with the spread luck alone
/// gives. Real tries are alike, so this is stricter than it need be, never kinder.
fn sure(gains: &[f64], tries: i64) -> i64 {
    let count = gains.len() as f64;
    let average = mean(gains);
    let moment = |power| gains.iter().map(|gain| (gain - average).powi(power)).sum::<f64>() / count;
    let spread = moment(2).sqrt();
    if spread < 1e-12 {
        return if average > 0.0 { 100 } else { 0 };
    }
    let ratio = average / spread;
    let (lean, tails) = (moment(3) / spread.powi(3), moment(4) / spread.powi(4));
    let luck = if tries > 1 {
        let tries = tries as f64;
        let best =
            (1.0 - EULER_GAMMA) * normal_level(1.0 - 1.0 / tries) + EULER_GAMMA * normal_level(1.0 - 1.0 / (tries * E));

        best / (count - 1.0).sqrt()
    } else {
        0.0
    };
    let error = (1.0 - lean * ratio + (tails - 1.0) / 4.0 * ratio * ratio).max(1e-12);

    (normal_share((ratio - luck) * (count - 1.0).sqrt() / error.sqrt()) * 100.0) as i64
}

fn mean(numbers: &[f64]) -> f64 {
    numbers.iter().sum::<f64>() / numbers.len().max(1) as f64
}

/// The share of a normal distribution below `level`. Abramowitz and Stegun, 26.2.17.
fn normal_share(level: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.231_641_9 * level.abs());
    let series = [
        0.319_381_530,
        -0.356_563_782,
        1.781_477_937,
        -1.821_255_978,
        1.330_274_429,
    ];
    let sum = series.iter().rev().fold(0.0, |sum, part| (sum + part) * t);
    let above = (-level * level / 2.0).exp() / (2.0 * PI).sqrt() * sum;

    if level < 0.0 { above } else { 1.0 - above }
}

/// The level with this share below it.
fn normal_level(share: f64) -> f64 {
    let (mut low, mut high) = (-9.0, 9.0);
    for _ in 0..60 {
        let middle = f64::midpoint(low, high);
        if normal_share(middle) < share {
            low = middle;
        } else {
            high = middle;
        }
    }

    low
}

/// `SplitMix64`. It only has to be even and repeatable.
struct Random(u64);

impl Random {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);

        ((mixed ^ (mixed >> 31)) % most.max(1) as u64) as usize
    }
}
