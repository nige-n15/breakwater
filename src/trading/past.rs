//! What some settings would have done on past prices. `plan::decide` makes every decision here too.
//!
//! It steps through hourly candles where there are any, and daily ones otherwise. Within a candle nobody knows
//! which price came first, so it takes the worse order: a stop is reached before a gain. Averages, the recent high
//! and the usual move only ever see finished days, as the real check does.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::account::scaled;
use super::history::Candle;
use super::plan::{self, Action, Coin, Decision, Held, Money, in_pounds};
use super::{DAY, SCALE};
use crate::models::Rules;

/// Days kept back at the start, enough for the longest average. The same for every test, so any two compare.
const WARM_UP: usize = 200;
/// Fewer days than this say nothing.
const FEWEST: usize = 60;
/// How far above the last price it buys, in hundredths of a percent.
const GAP: i64 = 10;
/// How far below the price it wanted a sale fills. More than a buy, as most sales are in a falling market, and up
/// to five minutes pass before the real check notices.
const SLIP: i64 = 20;
/// Days the last Fear & Greed reading still counts for when some are missing.
const MOOD_LASTS: i64 = 7;

/// Pounds are scaled, like everywhere else. Gains are after fees, and count what is still held as if it were sold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub from: i64,
    pub to: i64,
    pub start: i64,
    pub made: i64,
    /// The most it was ever down from its best.
    pub worst_fall: i64,
    /// Finished trades, and how many of them gained.
    pub trades: i64,
    pub good: i64,
    pub still_open: i64,
    /// The day it reached the loss limit and stopped buying.
    pub stopped: Option<i64>,
    /// The same for buying the same amount of each coin on the first day and keeping it.
    pub kept: i64,
    pub kept_worst_fall: i64,
    /// Whether most of the days had hourly prices.
    pub by_hour: bool,
}

/// A coin as it is now, with its finished candles, oldest first. Either list may have gaps or be empty.
pub struct Market {
    pub coin: Coin,
    pub daily: Vec<Candle>,
    pub hourly: Vec<Candle>,
}

impl Market {
    /// For when only finishing prices are known, as (day, price). It then looks once a day.
    pub fn from_closes(coin: Coin, days: impl IntoIterator<Item = (i64, i64)>) -> Market {
        let daily = days
            .into_iter()
            .map(|(start, price)| Candle {
                start,
                open: price,
                high: price,
                low: price,
                close: price,
            })
            .collect();

        Market {
            coin,
            daily,
            hourly: Vec::new(),
        }
    }
}

/// `None` when there aren't enough days to say anything. `moods` is the Fear & Greed Index by day.
pub fn run(
    rules: &Rules,
    markets: &[Market],
    moods: &HashMap<i64, i64>,
    start: i64,
    cap: Option<i64>,
    fee_bps: i64,
) -> laravel::Result<Option<Past>> {
    let Some(prices) = Prices::new(markets, rules.greed.map(|_| moods), WARM_UP) else {
        return Ok(None);
    };

    let costs = Costs::normal(fee_bps);
    let past = prices.replay(rules, start, cap, costs)?.past;

    Ok(Some(prices.beside_keeping(past, rules, costs)))
}

/// On how many days a strategy could have bought. This is only its triggers, not its limits or the wait between trades.
/// A day counts when it was so for at least one coin, at any price looked at that day.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chances {
    /// Days with a price and enough history to judge every trigger.
    pub days: i64,
    /// For each buy trigger that is on, the setting it is and the days it was met.
    pub each: Vec<(&'static str, i64)>,
    /// Enough of them were met at the same time.
    pub together: i64,
    /// The same, and it wouldn't have sold again at once, which it never buys for.
    pub buys: i64,
}

/// `None` when there aren't enough days to say anything, as in `run`.
pub fn chances(
    rules: &Rules,
    markets: &[Market],
    moods: &HashMap<i64, i64>,
    fee_bps: i64,
) -> laravel::Result<Option<Chances>> {
    Prices::new(markets, rules.greed.map(|_| moods), WARM_UP)
        .map(|prices| prices.chances(rules, Costs::normal(fee_bps), true))
        .transpose()
}

/// Which triggers were met, for one price or for a whole day.
#[derive(Clone, Copy, Default)]
struct Met {
    each: [bool; plan::TRIGGERS.len()],
    together: bool,
    buys: bool,
}

impl Met {
    /// `None` when something it needs to know is missing.
    fn at(rules: &Rules, money: &Money, coin: &mut Coin, price: i64, costs: Costs) -> laravel::Result<Option<Met>> {
        coin.open = true;
        quote(coin, price, costs);
        let checks = &plan::decide(rules, money, std::slice::from_ref(coin))?[0].checks;
        let mut met = Met {
            together: true,
            ..Met::default()
        };
        for check in checks {
            if let Some(at) = plan::TRIGGERS.iter().position(|(_, name)| *name == check.name) {
                // A trigger without figures couldn't be worked out.
                if check.sum.is_none() {
                    return Ok(None);
                }
                met.each[at] = check.ok;
                met.together &= check.ok || !check.needed;
            } else if check.name == plan::COUNT {
                met.together &= check.ok;
            } else if check.name == plan::MARKET {
                met.buys = check.ok;
            }
        }
        met.buys &= met.together;

        Ok(Some(met))
    }

    fn add(&mut self, other: Met) {
        for (one, other) in self.each.iter_mut().zip(other.each) {
            *one |= other;
        }
        self.together |= other.together;
        self.buys |= other.buys;
    }
}

/// In hundredths of a percent.
#[derive(Clone, Copy)]
pub(super) struct Costs {
    fee: i64,
    gap: i64,
    slip: i64,
}

impl Costs {
    pub fn normal(fee: i64) -> Costs {
        Costs {
            fee,
            gap: GAP,
            slip: SLIP,
        }
    }

    pub fn times(self, percent: i64) -> Costs {
        let more = |cost: i64| cost * percent / 100;

        Costs {
            fee: more(self.fee),
            gap: more(self.gap),
            slip: more(self.slip),
        }
    }

    fn after_sale(self, amount: i64) -> i64 {
        with_percent(with_percent(amount, -self.slip), -self.fee)
    }
}

/// Everything about the past that doesn't depend on the settings, so many can be tried on it.
pub(super) struct Prices {
    /// Their finishes stop before the first day tried.
    coins: Vec<Coin>,
    days: Vec<Day>,
    /// When each step ends.
    ends: Vec<i64>,
    /// For each coin, its candle at each step.
    candles: Vec<Vec<Option<Candle>>>,
    by_hour: bool,
}

struct Day {
    start: i64,
    steps: Range<usize>,
    /// What each coin finished at. Not known until the day is over.
    finishes: Vec<Option<i64>>,
    greed: Option<i64>,
}

/// A finished trade. Steps count from the first one tried.
pub(super) struct Trade {
    pub coin: usize,
    pub opened: usize,
    pub closed: usize,
    pub closed_at: i64,
    pub paid: i64,
    pub got: i64,
}

pub(super) struct Replay {
    pub past: Past,
    pub trades: Vec<Trade>,
}

/// What buying at one moment, for no reason, would have led to under the same reasons to sell.
pub(super) struct Entry {
    pub opened: usize,
    pub closed: usize,
    /// What came back for each pound paid, less that pound.
    pub gain: f64,
}

impl Prices {
    /// `None` without enough days. With `moods`, only days that have a reading are tried.
    pub fn new(markets: &[Market], moods: Option<&HashMap<i64, i64>>, warm_up: usize) -> Option<Prices> {
        let known: Vec<BTreeMap<i64, Known>> = markets.iter().map(by_day).collect();
        let all: BTreeSet<i64> = known.iter().flat_map(|one| one.keys().copied()).collect();
        let days: Vec<i64> = all.into_iter().collect();
        let tried = days.get(warm_up..)?;
        let tried = match moods {
            Some(moods) => with_moods(tried, moods),
            None => tried.iter().map(|&day| (day, None)).collect(),
        };
        if tried.len() < FEWEST {
            return None;
        }

        let first = tried[0].0;
        let mut prices = Prices {
            coins: markets
                .iter()
                .zip(&known)
                .map(|(market, days)| Coin {
                    closes: days.range(..first).map(|(_, day)| day.finish).collect(),
                    held: None,
                    held_back: None,
                    worth: 0,
                    free: 0,
                    ..market.coin.clone()
                })
                .collect(),
            days: Vec::new(),
            ends: Vec::new(),
            candles: vec![Vec::new(); markets.len()],
            by_hour: false,
        };
        let mut hourly = 0;
        for (day, greed) in tried {
            let today: Vec<Option<&Known>> = known.iter().map(|one| one.get(&day)).collect();
            let from = prices.ends.len();
            let ends: BTreeSet<i64> = today.iter().flatten().flat_map(|one| one.ends()).collect();
            for (coin, candles) in today.iter().zip(&mut prices.candles) {
                let found: HashMap<i64, Candle> = coin
                    .iter()
                    .flat_map(|one| one.ends().zip(one.candles.iter().copied()))
                    .collect();
                candles.extend(ends.iter().map(|end| found.get(end).copied()));
            }
            prices.ends.extend(ends);
            hourly += usize::from(prices.ends.len() - from > 1);
            prices.days.push(Day {
                start: day,
                steps: from..prices.ends.len(),
                finishes: today.iter().map(|day| day.map(|day| day.finish)).collect(),
                greed,
            });
        }
        prices.by_hour = hourly * 2 > prices.days.len();

        Some(prices)
    }

    pub fn steps(&self) -> usize {
        self.ends.len()
    }

    pub fn replay(&self, rules: &Rules, start: i64, cap: Option<i64>, costs: Costs) -> laravel::Result<Replay> {
        self.replay_with(rules, start, cap, costs, true)
    }

    /// Without `skips` it asks about every price. The answer is the same, only slower.
    fn replay_with(
        &self,
        rules: &Rules,
        start: i64,
        cap: Option<i64>,
        costs: Costs,
        skips: bool,
    ) -> laravel::Result<Replay> {
        let mut run = Run {
            prices: self,
            rules,
            costs,
            start,
            cap: cap.unwrap_or(start),
            skips,
            coins: self.coins.clone(),
            open: self.coins.iter().map(|_| None).collect(),
            cash: start,
            closed: 0,
            bought: Vec::new(),
            last_trade: None,
            greed: None,
            best: 0,
            trades: Vec::new(),
            past: Past {
                from: self.days[0].start,
                // The last day is over when it finishes.
                to: self.days[self.days.len() - 1].start + DAY,
                start,
                by_hour: self.by_hour,
                ..Past::default()
            },
        };
        for day in &self.days {
            run.day(day)?;
        }
        run.past.still_open = run.open.iter().flatten().count() as i64;

        Ok(Replay {
            past: run.past,
            trades: run.trades,
        })
    }

    /// Adds what buying each coin once, as soon as it had a price, would have made and been down at worst. The same
    /// for every version of a strategy, so it is only worked out when it will be shown.
    pub fn beside_keeping(&self, past: Past, rules: &Rules, costs: Costs) -> Past {
        let pounds = rules.biggest_buy * SCALE;
        let mut units: Vec<Option<i64>> = vec![None; self.coins.len()];
        let mut worth = vec![0; self.coins.len()];
        let (mut paid, mut best, mut worst) = (0, 0, 0);
        for step in 0..self.steps() {
            for (at, coin) in self.coins.iter().enumerate() {
                let Some(candle) = self.candles[at][step] else {
                    continue;
                };
                let units = *units[at].get_or_insert_with(|| {
                    paid += pounds;
                    let each = with_percent(cost(coin, SCALE, with_percent(candle.close, costs.gap)), costs.fee);

                    (i128::from(pounds) * i128::from(SCALE) / i128::from(each.max(1))) as i64
                });
                worth[at] = costs.after_sale(cost(coin, units, candle.close));
            }
            let made = worth.iter().sum::<i64>() - paid;
            best = best.max(made);
            worst = worst.max(best - made);
        }

        Past {
            kept: worth.iter().sum::<i64>() - paid,
            kept_worst_fall: worst,
            ..past
        }
    }

    /// Without `skips` it asks about every price. The answer is the same, only slower.
    fn chances(&self, rules: &Rules, costs: Costs, skips: bool) -> laravel::Result<Chances> {
        let mut coins = self.coins.clone();
        let (mut days, mut each) = (0, [0; plan::TRIGGERS.len()]);
        let (mut together, mut buys) = (0, 0);
        for day in &self.days {
            let money = Money {
                greed: day.greed,
                ..Money::default()
            };
            let mut today: Option<Met> = None;
            for (at, coin) in coins.iter_mut().enumerate() {
                let candles = self.candles[at][day.steps.clone()].iter().flatten();
                let closes: Vec<i64> = candles.map(|candle| candle.close).collect();
                if let Some(met) = met_today(rules, &money, coin, &closes, costs, skips)? {
                    today.get_or_insert_default().add(met);
                }
                coin.closes.extend(day.finishes[at]);
            }
            let Some(met) = today else {
                continue;
            };
            days += 1;
            for (days, met) in each.iter_mut().zip(met.each) {
                *days += i64::from(met);
            }
            together += i64::from(met.together);
            buys += i64::from(met.buys);
        }
        let on = [rules.above_average, rules.dip, rules.calm, rules.greed];

        Ok(Chances {
            days,
            each: plan::TRIGGERS
                .iter()
                .zip(each)
                .zip(on)
                .filter(|(_, on)| on.is_some())
                .map(|(((setting, _), days), _)| (*setting, days))
                .collect(),
            together,
            buys,
        })
    }

    /// Buys at about `count` moments spread evenly over the time tried, whatever the signals say, and sells when
    /// the rules do. For each coin, oldest first. It never buys what would be sold again at once.
    pub fn entries(&self, rules: &Rules, costs: Costs, count: usize) -> laravel::Result<Vec<Vec<Entry>>> {
        let apart = (self.steps() * self.coins.len()).div_ceil(count.max(1)).max(1);
        let mut all = Vec::new();
        for (at, coin) in self.coins.iter().enumerate() {
            let mut coin = coin.clone();
            let candles = &self.candles[at];
            let mut open: Vec<(usize, Held)> = Vec::new();
            let mut entries = Vec::new();
            let mut last = 0;
            let gain = |sold, bought| costs.after_sale(sold) as f64 / with_percent(bought, costs.fee) as f64 - 1.0;
            for day in &self.days {
                let mut buys = day.steps.clone().filter(|step| step.is_multiple_of(apart)).peekable();
                let mut from = day.steps.start;
                loop {
                    let to = buys.peek().map_or(day.steps.end, |step| step + 1);
                    let mut still = Vec::new();
                    for (opened, mut held) in open {
                        match first_sale(rules, &mut coin, candles, from..to, held, true)? {
                            Found::Sale(closed, price) => entries.push(Entry {
                                opened,
                                closed,
                                gain: gain(price, held.price),
                            }),
                            Found::Peak(peak) => {
                                held.peak = peak;
                                still.push((opened, held));
                            }
                        }
                    }
                    open = still;
                    from = to;
                    let Some(step) = buys.next() else {
                        break;
                    };
                    let Some(candle) = candles[step] else {
                        continue;
                    };
                    quote(&mut coin, candle.close, costs);
                    let decision = &plan::decide(rules, &Money::default(), std::slice::from_ref(&coin))?[0];
                    if decision
                        .checks
                        .iter()
                        .any(|check| check.name == plan::MARKET && check.ok)
                    {
                        open.push((
                            step,
                            Held {
                                units: SCALE,
                                price: coin.ask,
                                peak: coin.ask,
                            },
                        ));
                    }
                }
                coin.closes.extend(day.finishes[at]);
                last = candles[day.steps.clone()]
                    .iter()
                    .flatten()
                    .last()
                    .map_or(last, |candle| candle.close);
            }
            entries.extend(open.into_iter().map(|(opened, held)| Entry {
                opened,
                closed: self.steps(),
                gain: gain(last, held.price),
            }));
            entries.sort_by_key(|entry| entry.opened);
            all.push(entries);
        }

        Ok(all)
    }
}

struct Open {
    held: Held,
    paid: i64,
    step: usize,
}

struct Run<'a> {
    prices: &'a Prices,
    rules: &'a Rules,
    costs: Costs,
    start: i64,
    cap: i64,
    skips: bool,
    coins: Vec<Coin>,
    open: Vec<Option<Open>>,
    cash: i64,
    /// Made on finished trades.
    closed: i64,
    /// When, and how many pounds.
    bought: Vec<(i64, i64)>,
    last_trade: Option<i64>,
    greed: Option<i64>,
    best: i64,
    trades: Vec<Trade>,
    past: Past,
}

impl Run<'_> {
    fn day(&mut self, day: &Day) -> laravel::Result<()> {
        self.greed = day.greed;
        let mut at = day.steps.start;
        while at < day.steps.end {
            if self.open.iter().all(Option::is_none) && self.past.stopped.is_some() {
                break;
            }
            at = self.next(day, at)? + 1;
        }
        for (coin, finish) in self.coins.iter_mut().zip(&day.finishes) {
            coin.closes.extend(*finish);
        }

        Ok(())
    }

    /// Goes on to the next thing that happens that day, and returns its step.
    fn next(&mut self, day: &Day, from: usize) -> laravel::Result<usize> {
        let sales = self.next_sales(from..day.steps.end)?;
        let until = sales.first().map_or(day.steps.end, |sale| sale.1);
        let buy = match self.past.stopped {
            None => self.first_buy(from..until)?,
            Some(_) => None,
        };
        let event = buy.map_or(until, |buy| buy.0);
        for step in from..event {
            if self.check_loss(day, step) {
                self.raise_peaks(from..step + 1);
                self.value(step);

                return Ok(step);
            }
            self.value(step);
        }
        if event == day.steps.end {
            self.raise_peaks(from..event);

            return Ok(event);
        }

        self.raise_peaks(from..event + 1);
        if let Some((step, at, spend)) = buy {
            // The limit may have been reached earlier in the same candle.
            if !self.check_loss(day, step) {
                self.buy(step, at, spend)?;
            }
        } else {
            for (at, step, price) in sales {
                self.sell(step, at, price);
            }
            self.check_loss(day, event);
        }
        self.value(event);

        Ok(event)
    }

    /// The first step at which anything held is sold, with every coin sold then, as (coin, step, price).
    fn next_sales(&mut self, steps: Range<usize>) -> laravel::Result<Vec<(usize, usize, i64)>> {
        let mut sales: Vec<(usize, usize, i64)> = Vec::new();
        for (at, open) in self.open.iter().enumerate() {
            let Some(open) = open else {
                continue;
            };
            let coin = &mut self.coins[at];
            let candles = &self.prices.candles[at];
            if let Found::Sale(step, price) =
                first_sale(self.rules, coin, candles, steps.clone(), open.held, self.skips)?
            {
                sales.push((at, step, price));
            }
        }
        let first = sales.iter().map(|sale| sale.1).min();
        sales.retain(|sale| Some(sale.1) == first);

        Ok(sales)
    }

    /// The first step it buys at, with the coin and the most to spend. Nothing may be sold in these steps.
    fn first_buy(&mut self, steps: Range<usize>) -> laravel::Result<Option<(usize, usize, i64)>> {
        if steps.is_empty() {
            return Ok(None);
        }
        if steps.len() > 1 {
            if self.skips && !self.may_buy(steps.clone())? {
                return Ok(None);
            }
            let middle = steps.start + steps.len() / 2;

            return match self.first_buy(steps.start..middle)? {
                Some(buy) => Ok(Some(buy)),
                None => self.first_buy(middle..steps.end),
            };
        }

        let step = steps.start;
        for at in 0..self.coins.len() {
            let price = self.price(at, step);
            let coin = &mut self.coins[at];
            coin.open = self.prices.candles[at][step].is_some();
            quote(coin, price, self.costs);
            coin.held = self.open[at].as_ref().map(|open| open.held);
            coin.free = coin.held.map_or(0, |held| held.units);
            coin.worth = cost(coin, coin.free, coin.bid);
        }
        let worth = self.coins.iter().map(|coin| coin.worth).sum();
        let decisions = plan::decide(self.rules, &self.money(step, worth, worth), &self.coins)?;

        Ok(decisions
            .iter()
            .position(|one| one.action == Action::Buy)
            .map(|at| (step, at, decisions[at].spend)))
    }

    /// False only when no price in these steps could lead to a buy.
    ///
    /// Each check asks for a price above some level or below one. One that fails at both the lowest and the highest
    /// price fails at every price between. Today's move is the exception, as it wants a price near yesterday's.
    fn may_buy(&mut self, steps: Range<usize>) -> laravel::Result<bool> {
        let mut ranges = Vec::new();
        let (mut least, mut most) = (0, 0);
        for (at, open) in self.open.iter().enumerate() {
            let closes = self.prices.candles[at][steps.clone()]
                .iter()
                .flatten()
                .map(|one| one.close);
            let range = closes.fold(None, |range: Option<(i64, i64)>, close| {
                Some(range.map_or((close, close), |(low, high)| (low.min(close), high.max(close))))
            });
            if let Some(open) = open {
                let (low, high) = range.unwrap_or_default();
                // It may have no price for some of the steps, and then the one before still counts.
                let before = self.price(at, steps.start);
                least += cost(&self.coins[at], open.held.units, low.min(before));
                most += cost(&self.coins[at], open.held.units, high.max(before));
            }
            ranges.push(range.filter(|_| open.is_none()));
        }
        if ranges.iter().all(Option::is_none) {
            return Ok(false);
        }
        // As much room as there could be at any of these steps.
        let money = self.money(steps.end - 1, most, least);
        let minimums: Vec<i64> = self.coins.iter().map(|coin| coin.min_cost).collect();
        let mut ask = |side: fn((i64, i64)) -> i64| {
            for (coin, range) in self.coins.iter_mut().zip(&ranges) {
                coin.open = range.is_some();
                coin.held = None;
                (coin.worth, coin.free) = (0, 0);
                quote(coin, range.map_or(0, side), self.costs);
                // Rounding makes the cost of an order waver by a hair, so this leaves some space.
                coin.min_cost = coin.min_cost * 99 / 100;
            }
            let decisions = plan::decide(self.rules, &money, &self.coins);
            for (coin, least) in self.coins.iter_mut().zip(&minimums) {
                coin.min_cost = *least;
            }

            decisions
        };
        let at_high = ask(|range| range.1)?;
        let open = |range: &Option<(i64, i64)>| range.is_some();
        let passes = |decision: &Decision| decision.checks.iter().all(|check| check.ok || !check.needed);
        if at_high
            .iter()
            .zip(&ranges)
            .any(|(one, range)| open(range) && passes(one))
        {
            return Ok(true);
        }
        let at_low = ask(|range| range.0)?;

        Ok(ranges.iter().enumerate().any(|(at, range)| {
            let Some((low, high)) = *range else {
                return false;
            };
            let yesterday = self.coins[at].closes.last().copied().unwrap_or_default();
            let around = low < yesterday && yesterday < high;
            // The count can be higher in between than at either end, so it is taken from the triggers themselves.
            let (mut could, mut never) = (0, false);
            for (low, high) in at_low[at].checks.iter().zip(&at_high[at].checks) {
                let possible = low.ok || high.ok || (around && low.name == plan::CALM);
                if !low.needed {
                    could += i64::from(possible);
                } else if low.name != plan::COUNT {
                    never |= !possible;
                }
            }

            !never && (self.rules.buys_at() == self.rules.buy_triggers() || could >= self.rules.buys_at())
        }))
    }

    /// `worth` and `in_coins` are the same thing, unless asking what is the most there could be room for.
    fn money(&self, step: usize, worth: i64, in_coins: i64) -> Money {
        let now = self.prices.ends[step];
        let paid = self.open.iter().flatten().map(|open| open.paid).sum();

        Money {
            total: self.cash + worth,
            in_coins,
            free: self.cash,
            bought_today: self
                .bought
                .iter()
                .rev()
                .take_while(|buy| now - buy.0 < DAY)
                .map(|buy| buy.1)
                .sum(),
            at_work: paid,
            cap: Some(self.cap),
            lost: -(self.closed + worth - paid),
            last_trade: self.last_trade.map(|then| now - then),
            last_miss: None,
            greed: self.greed,
        }
    }

    fn buy(&mut self, step: usize, at: usize, spend: i64) -> laravel::Result<()> {
        let price = self.price(at, step);
        let coin = &mut self.coins[at];
        quote(coin, price, self.costs);
        let units = plan::buy_size(coin, spend)?.volume;
        let paid = with_percent(cost(coin, units, coin.ask), self.costs.fee);
        let now = self.prices.ends[step];
        self.cash -= paid;
        self.bought.push((now, paid));
        self.last_trade = Some(now);
        self.open[at] = Some(Open {
            held: Held {
                units,
                price: coin.ask,
                peak: coin.ask,
            },
            paid,
            step,
        });

        Ok(())
    }

    fn sell(&mut self, step: usize, at: usize, price: i64) {
        let Some(open) = self.open[at].take() else {
            return;
        };
        let now = self.prices.ends[step];
        let got = self.costs.after_sale(cost(&self.coins[at], open.held.units, price));
        self.cash += got;
        self.closed += got - open.paid;
        self.past.trades += 1;
        self.past.good += i64::from(got > open.paid);
        self.last_trade = Some(now);
        self.trades.push(Trade {
            coin: at,
            opened: open.step,
            closed: step,
            // The end of the last hour of a year is already the next one.
            closed_at: now - 1,
            paid: open.paid,
            got,
        });
    }

    /// Whether it reached the loss limit just now, at the lowest prices of the step.
    fn check_loss(&mut self, day: &Day, step: usize) -> bool {
        if self.past.stopped.is_some() {
            return false;
        }
        let mut made = self.closed;
        for (at, open) in self.open.iter().enumerate() {
            if let Some(open) = open {
                let low = self.prices.candles[at][step].map_or_else(|| self.price(at, step), |candle| candle.low);
                made += cost(&self.coins[at], open.held.units, low) - open.paid;
            }
        }
        let reached = -made >= self.rules.max_loss * SCALE;
        if reached {
            self.past.stopped = Some(day.start);
        }

        reached
    }

    fn value(&mut self, step: usize) {
        let mut worth = 0;
        for (at, open) in self.open.iter().enumerate() {
            if let Some(open) = open {
                let now = cost(&self.coins[at], open.held.units, self.price(at, step));
                worth += self.costs.after_sale(now);
            }
        }
        self.past.made = self.cash + worth - self.start;
        self.best = self.best.max(self.past.made);
        self.past.worst_fall = self.past.worst_fall.max(self.best - self.past.made);
    }

    fn raise_peaks(&mut self, steps: Range<usize>) {
        for (open, candles) in self.open.iter_mut().zip(&self.prices.candles) {
            if let (Some(open), Some((_, high))) = (open, extremes(&candles[steps.clone()])) {
                open.held.peak = open.held.peak.max(high);
            }
        }
    }

    /// The last price known at the end of a step.
    fn price(&self, at: usize, step: usize) -> i64 {
        self.prices.candles[at][..=step]
            .iter()
            .rev()
            .flatten()
            .next()
            .map_or(0, |candle| candle.close)
    }
}

/// What was met at any of one day's prices. `None` without a price, or without enough history.
///
/// Each trigger is met at one of three prices if it is met at all: the lowest, the highest, or the nearest to yesterday's.
/// The rest are only looked at when enough triggers could be met together.
fn met_today(
    rules: &Rules,
    money: &Money,
    coin: &mut Coin,
    closes: &[i64],
    costs: Costs,
    skips: bool,
) -> laravel::Result<Option<Met>> {
    let yesterday = coin.closes.last().copied().unwrap_or_default();
    let ends = [
        closes.iter().min(),
        closes.iter().max(),
        closes.iter().min_by_key(|close| (*close - yesterday).abs()),
    ];
    let mut today = Met::default();
    if skips {
        for price in ends.into_iter().flatten() {
            let Some(met) = Met::at(rules, money, coin, *price, costs)? else {
                return Ok(None);
            };
            today.add(met);
        }
        let could = today.each.iter().filter(|met| **met).count() as i64;
        if could < rules.buys_at() {
            return Ok((!closes.is_empty()).then_some(today));
        }
    }
    for price in closes {
        if skips && today.buys {
            break;
        }
        let Some(met) = Met::at(rules, money, coin, *price, costs)? else {
            return Ok(None);
        };
        today.add(met);
    }

    Ok((!closes.is_empty()).then_some(today))
}

enum Found {
    /// The step and the price.
    Sale(usize, i64),
    /// Never sold, and the highest price seen since it was bought.
    Peak(i64),
}

/// The first of these steps at which an open trade is closed.
fn first_sale(
    rules: &Rules,
    coin: &mut Coin,
    candles: &[Option<Candle>],
    steps: Range<usize>,
    mut held: Held,
    skips: bool,
) -> laravel::Result<Found> {
    let Some((low, high)) = extremes(&candles[steps.clone()]) else {
        return Ok(Found::Peak(held.peak));
    };
    if steps.len() > 1 {
        // A higher peak only raises the stop, so if nothing could sell at the highest one, nothing could before.
        let top = Held {
            peak: held.peak.max(high),
            ..held
        };
        if skips && !plan::could_sell(rules, coin, top, (low, high)) {
            return Ok(Found::Peak(top.peak));
        }
        let middle = steps.start + steps.len() / 2;

        return match first_sale(rules, coin, candles, steps.start..middle, held, skips)? {
            Found::Peak(peak) => {
                held.peak = peak;
                first_sale(rules, coin, candles, middle..steps.end, held, skips)
            }
            sale => Ok(sale),
        };
    }

    let step = steps.start;
    let candle = candles[step].expect("a lone step with extremes has a candle");
    held.peak = held.peak.max(candle.open);
    if sells(rules, coin, held, candle.open)? {
        return Ok(Found::Sale(step, candle.open));
    }
    // When it takes two triggers, one may need a fall and the other a rise, so they can be met only in between.
    let between: Vec<i64> = if rules.sells_at() > 1 {
        plan::turning_points(rules, coin, held)
            .filter(|price| (candle.low..=candle.high).contains(price))
            .collect()
    } else {
        Vec::new()
    };
    for reached in [candle.low].into_iter().chain(between).chain([candle.high]) {
        if sells(rules, coin, held, reached)? {
            return Ok(Found::Sale(step, level(rules, coin, held, candle.open, reached)?));
        }
    }
    // It must have come down to the finish after the high, whatever happened first.
    held.peak = held.peak.max(candle.high);
    if sells(rules, coin, held, candle.close)? {
        return Ok(Found::Sale(step, level(rules, coin, held, candle.high, candle.close)?));
    }

    Ok(Found::Peak(held.peak))
}

fn sells(rules: &Rules, coin: &mut Coin, held: Held, price: i64) -> laravel::Result<bool> {
    coin.open = true;
    coin.bid = price;
    coin.held = Some(held);
    let decisions = plan::decide(rules, &Money::default(), std::slice::from_ref(coin));
    coin.held = None;

    Ok(decisions?[0].action == Action::Sell)
}

/// The price between these at which it starts to sell, or just below. Found by asking, so the rules are never
/// written twice.
fn level(rules: &Rules, coin: &mut Coin, held: Held, mut keeps: i64, mut sold: i64) -> laravel::Result<i64> {
    let tick = 10_i64.pow(8 - coin.decimals.min(8));
    while (keeps - sold).abs() > tick {
        let middle = i64::midpoint(keeps, sold);
        if sells(rules, coin, held, middle)? {
            sold = middle;
        } else {
            keeps = middle;
        }
    }

    Ok(keeps.min(sold))
}

fn extremes(candles: &[Option<Candle>]) -> Option<(i64, i64)> {
    candles.iter().flatten().fold(None, |range, candle| {
        Some(range.map_or((candle.low, candle.high), |(low, high): (i64, i64)| {
            (low.min(candle.low), high.max(candle.high))
        }))
    })
}

/// What is known of one coin on one day.
struct Known {
    candles: Vec<Candle>,
    /// Seconds in each candle.
    length: i64,
    finish: i64,
}

impl Known {
    fn ends(&self) -> impl Iterator<Item = i64> {
        self.candles.iter().map(|candle| candle.start + self.length)
    }
}

/// Hourly candles are used only if they reach as far up and down as the day did, or a missing hour could hide a
/// fall.
fn by_day(market: &Market) -> BTreeMap<i64, Known> {
    let good = |candle: &&Candle| {
        candle.low > 0 && candle.low <= candle.open.min(candle.close) && candle.high >= candle.open.max(candle.close)
    };
    let mut days: BTreeMap<i64, Known> = BTreeMap::new();
    for candle in market.hourly.iter().filter(good) {
        let day = days.entry(candle.start.div_euclid(DAY) * DAY).or_insert(Known {
            candles: Vec::new(),
            length: 3_600,
            finish: 0,
        });
        day.candles.push(*candle);
        day.finish = candle.close;
    }
    for day in market.daily.iter().filter(good) {
        // The two may differ by a hair.
        let near = |price: i64| price / 500;
        match days.get_mut(&day.start).filter(|known| {
            known.candles.iter().any(|hour| hour.low <= day.low + near(day.low))
                && known.candles.iter().any(|hour| hour.high >= day.high - near(day.high))
        }) {
            Some(known) => known.finish = day.close,
            None => {
                days.insert(
                    day.start,
                    Known {
                        candles: vec![*day],
                        length: DAY,
                        finish: day.close,
                    },
                );
            }
        }
    }

    days
}

/// The longest stretch of days with a reading, or one from a few days before.
fn with_moods(days: &[i64], moods: &HashMap<i64, i64>) -> Vec<(i64, Option<i64>)> {
    let greed = |day: i64| (0..=MOOD_LASTS).find_map(|ago| moods.get(&(day - ago * DAY)).copied());
    let known: Vec<(i64, Option<i64>)> = days.iter().map(|&day| (day, greed(day))).collect();

    known
        .split(|day| day.1.is_none())
        .rev()
        .max_by_key(|stretch| stretch.len())
        .unwrap_or_default()
        .to_vec()
}

fn quote(coin: &mut Coin, price: i64, costs: Costs) {
    coin.bid = price;
    coin.ask = with_percent(price, costs.gap);
}

/// Pounds for some of a coin at a price.
fn cost(coin: &Coin, units: i64, price: i64) -> i64 {
    in_pounds(scaled(i128::from(units) * i128::from(price)), coin.rate)
}

fn with_percent(amount: i64, hundredths: i64) -> i64 {
    (i128::from(amount) * i128::from(10_000 + hundredths) / 10_000) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up hourly prices for two coins, with some hours and days missing.
    fn made_up(random: &mut impl FnMut(i64) -> i64) -> Vec<Market> {
        ["XBT", "ETH"]
            .map(|code| {
                let mut price = 100 * SCALE;
                let mut markets = Market::from_closes(coin(code), []);
                for hour in 0..130 * 24 {
                    let open = price;
                    price += price / 10_000 * (random(301) - 150);
                    let (low, high) = (open.min(price), open.max(price));
                    let candle = Candle {
                        start: hour * 3_600,
                        open,
                        high: high + high / 10_000 * random(60),
                        low: low - low / 10_000 * random(60),
                        close: price,
                    };
                    if random(40) > 0 && hour / 24 % 17 != 3 {
                        markets.hourly.push(candle);
                    }
                    if hour % 24 == 0 {
                        markets.daily.push(candle);
                    } else if let Some(day) = markets.daily.last_mut() {
                        day.high = day.high.max(candle.high);
                        day.low = day.low.min(candle.low);
                        day.close = price;
                    }
                }
                markets
            })
            .into()
    }

    fn coin(code: &str) -> Coin {
        Coin {
            code: code.into(),
            name: code.into(),
            currency: "GBP".into(),
            pair: code.into(),
            open: true,
            decimals: 2,
            lot_decimals: 8,
            min_units: 5_000,
            min_cost: SCALE / 2,
            bid: 0,
            ask: 0,
            rate: SCALE,
            closes: Vec::new(),
            worth: 0,
            free: 0,
            held: None,
            held_back: None,
        }
    }

    #[laravel::test(app = crate::testing::create)]
    async fn skipping_prices_that_change_nothing_never_changes_an_answer() -> laravel::Result<()> {
        let mut seed = 11_u64;
        let mut random = |most: i64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % most as u64) as i64
        };
        let (mut trades, mut chances) = (0, 0);
        for round in 0..10 {
            let markets = made_up(&mut random);
            let prices = Prices::new(&markets, None, 30).unwrap();
            let mut maybe = |least: i64, most: i64| (random(2) == 0).then(|| least + random(most - least + 1));
            let rules = Rules {
                coins: vec!["XBT".into(), "ETH".into()],
                average_days: maybe(5, 40).unwrap_or(10),
                above_average: maybe(0, 3),
                calm: maybe(5, 30),
                dip: maybe(1, 10),
                greed: None,
                below_average: maybe(0, 3),
                trail: maybe(1, 10),
                take_profit: maybe(1, 12),
                buy_needs: maybe(1, 3),
                sell_needs: maybe(2, 3),
                stop_loss: maybe(1, 9).unwrap_or(15),
                wait_hours: maybe(1, 60).unwrap_or(1),
                biggest_buy: maybe(5, 60).unwrap_or(20),
                most_a_day: maybe(20, 60).unwrap_or(500),
                most_in_coins: maybe(5, 90).unwrap_or(100),
                most_in_one: maybe(5, 60).unwrap_or(100),
                max_loss: maybe(5, 60).unwrap_or(1_000),
                ..Rules::cautious("GBP".into())
            };
            let [fast, slow] = [true, false].map(|skips| {
                prices
                    .replay_with(&rules, 100 * SCALE, None, Costs::normal(80), skips)
                    .unwrap()
            });
            assert_eq!(fast.past, slow.past, "round {round}: {rules:?}");
            let [quick, whole] = [true, false].map(|skips| prices.chances(&rules, Costs::normal(80), skips).unwrap());
            assert_eq!(quick, whole, "round {round}: {rules:?}");
            assert!(quick.days > 0 && quick.buys <= quick.together);
            chances += quick.buys;
            trades += fast.past.trades;
        }
        assert!(trades > 50, "only {trades} trades were compared");
        assert!(chances > 50, "only {chances} days were compared");
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn what_comes_later_never_changes_an_earlier_decision() -> laravel::Result<()> {
        let mut seed = 5_u64;
        let mut random = |most: i64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % most as u64) as i64
        };
        let rules = Rules {
            coins: vec!["XBT".into(), "ETH".into()],
            average_days: 10,
            above_average: Some(0),
            calm: None,
            greed: None,
            trail: Some(4),
            take_profit: Some(6),
            wait_hours: 2,
            max_loss: 1_000,
            ..Rules::cautious("GBP".into())
        };
        let whole = made_up(&mut random);
        let trades = |markets: &[Market]| -> laravel::Result<_> {
            let prices = Prices::new(markets, None, 10).unwrap();
            let replay = prices.replay(&rules, 100 * SCALE, None, Costs::normal(80))?;
            let all = replay.trades.iter();
            Ok(all
                .map(|one| (one.coin, one.opened, one.closed, one.paid, one.got))
                .collect::<Vec<_>>())
        };
        let all = trades(&whole)?;
        for days in [90, 105, 120] {
            let known: Vec<Market> = whole
                .iter()
                .map(|market| {
                    let cut =
                        |candles: &[Candle]| candles.iter().copied().filter(|one| one.start < days * DAY).collect();

                    Market {
                        coin: market.coin.clone(),
                        daily: cut(&market.daily),
                        hourly: cut(&market.hourly),
                    }
                })
                .collect();
            let some = trades(&known)?;
            assert!(
                some.len() >= 3 && some.len() < all.len(),
                "{} of {}",
                some.len(),
                all.len()
            );
            assert_eq!(some, all[..some.len()], "with {days} days");
        }
        Ok(())
    }
}
