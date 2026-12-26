//! What some settings would have done on past daily prices. `plan::decide` makes every decision here too.
//!
//! It looks once a day, at the finishing price. The real check looks every five minutes, so this is a rough guide.

use std::collections::{BTreeSet, HashMap};

use laravel::db;
use serde::{Deserialize, Serialize};

use super::DAY;
use super::account::scaled;
use super::plan::{self, Action, Coin, Held, Money, in_pounds};
use crate::models::Rules;

/// Days kept back at the start, enough for the longest average. The same for every test, so any two compare.
const WARM_UP: usize = 200;
/// Fewer days than this say nothing.
const FEWEST: usize = 60;
/// How far above the finishing price it buys, in hundredths of a percent.
const GAP: i64 = 10;

/// Pounds are scaled, like everywhere else. Gains are after fees, and count what is still held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, db::Json)]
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
}

impl Past {
    /// Whether finished trades lost money overall. One unfinished trade that is a little down says nothing yet.
    pub fn lost_money(&self) -> bool {
        self.trades > 0 && self.made < 0
    }
}

/// A coin as it is now, with its finished days as (day, price), oldest first.
pub struct Market {
    pub coin: Coin,
    pub days: Vec<(i64, i64)>,
}

struct Open {
    held: Held,
    paid: i64,
}

struct Keeping {
    units: i64,
    paid: i64,
}

/// `None` when there aren't enough days to say anything. `moods` is the Fear & Greed Index by day.
pub fn run(
    rules: &Rules,
    markets: Vec<Market>,
    moods: &HashMap<i64, i64>,
    start: i64,
    cap: Option<i64>,
    fee_bps: i64,
) -> laravel::Result<Option<Past>> {
    let all: BTreeSet<i64> = markets
        .iter()
        .flat_map(|one| one.days.iter().map(|day| day.0))
        .collect();
    let days: Vec<i64> = all.into_iter().collect();
    if days.len() < WARM_UP + FEWEST {
        return Ok(None);
    }
    let tried = &days[WARM_UP..];

    let prices: Vec<HashMap<i64, i64>> = markets.iter().map(|one| one.days.iter().copied().collect()).collect();
    let mut coins: Vec<Coin> = markets
        .into_iter()
        .map(|Market { coin, days }| Coin {
            closes: days.iter().filter(|day| day.0 < tried[0]).map(|day| day.1).collect(),
            held: None,
            held_back: None,
            ..coin
        })
        .collect();
    let mut open: Vec<Option<Open>> = coins.iter().map(|_| None).collect();
    let mut kept: Vec<Option<Keeping>> = coins.iter().map(|_| None).collect();

    let mut past = Past {
        from: tried[0],
        to: tried[tried.len() - 1],
        start,
        ..Past::default()
    };
    let (mut cash, mut closed, mut last_trade) = (start, 0, None);
    let (mut best, mut kept_best) = (0, 0);

    for &day in tried {
        for (at, coin) in coins.iter_mut().enumerate() {
            let price = prices[at].get(&day);
            coin.open = price.is_some();
            if let Some(&price) = price {
                coin.bid = price;
                coin.ask = with_percent(price, GAP);
            }
            if let Some(open) = &mut open[at] {
                open.held.peak = open.held.peak.max(coin.bid);
            }
            coin.held = open[at].as_ref().map(|open| open.held);
            coin.free = coin.held.map_or(0, |held| held.units);
            coin.worth = worth(coin, coin.free);
            if kept[at].is_none() && coin.open {
                let paid = rules.biggest_buy * super::SCALE;
                kept[at] = Some(Keeping {
                    units: units_for(coin, paid, fee_bps),
                    paid,
                });
            }
        }

        let in_coins: i64 = coins.iter().map(|coin| coin.worth).sum();
        let paid: i64 = open.iter().flatten().map(|open| open.paid).sum();
        let money = Money {
            total: cash + in_coins,
            in_coins,
            free: cash,
            // There is one check a day, so the last one's buy is always 24 hours old.
            bought_today: 0,
            at_work: paid,
            cap: Some(cap.unwrap_or(start)),
            lost: -(closed + in_coins - paid),
            last_trade: last_trade.map(|then| day - then),
            last_miss: None,
            greed: moods.get(&day).copied(),
        };
        if past.stopped.is_none() && money.lost >= rules.max_loss * super::SCALE {
            past.stopped = Some(day);
        }

        let decisions = plan::decide(rules, &money, &coins)?;
        let selling = decisions.iter().any(|one| one.action == Action::Sell);
        for (at, decision) in decisions.iter().enumerate() {
            let coin = &coins[at];
            match decision.action {
                Action::Sell => {
                    let Some(sold) = open[at].take_if(|_| coin.open) else {
                        continue;
                    };
                    let got = with_percent(worth(coin, sold.held.units), -fee_bps);
                    cash += got;
                    closed += got - sold.paid;
                    past.trades += 1;
                    past.good += i64::from(got > sold.paid);
                    last_trade = Some(day);
                }
                Action::Buy if !selling && past.stopped.is_none() => {
                    let units = plan::buy_size(coin, decision.spend)?.volume;
                    let paid = with_percent(cost(coin, units, coin.ask), fee_bps);
                    cash -= paid;
                    open[at] = Some(Open {
                        held: Held {
                            units,
                            price: coin.ask,
                            peak: coin.ask,
                        },
                        paid,
                    });
                    last_trade = Some(day);
                }
                _ => {}
            }
        }

        let holding: i64 = open
            .iter()
            .zip(&coins)
            .filter_map(|(open, coin)| Some(worth(coin, open.as_ref()?.held.units)))
            .sum();
        past.made = cash + holding - start;
        best = best.max(past.made);
        past.worst_fall = past.worst_fall.max(best - past.made);
        past.kept = kept
            .iter()
            .zip(&coins)
            .filter_map(|(kept, coin)| kept.as_ref().map(|kept| worth(coin, kept.units) - kept.paid))
            .sum();
        kept_best = kept_best.max(past.kept);
        past.kept_worst_fall = past.kept_worst_fall.max(kept_best - past.kept);

        for coin in coins.iter_mut().filter(|coin| coin.open) {
            coin.closes.push(coin.bid);
        }
    }
    past.still_open = open.iter().flatten().count() as i64;
    // The last day is over when it finishes.
    past.to += DAY;

    Ok(Some(past))
}

/// Pounds for some of a coin at a price.
fn cost(coin: &Coin, units: i64, price: i64) -> i64 {
    in_pounds(scaled(i128::from(units) * i128::from(price)), coin.rate)
}

fn worth(coin: &Coin, units: i64) -> i64 {
    cost(coin, units, coin.bid)
}

/// How much of a coin this many pounds would have bought, fee included.
fn units_for(coin: &Coin, pounds: i64, fee_bps: i64) -> i64 {
    let each = with_percent(cost(coin, super::SCALE, coin.ask), fee_bps).max(1);

    (i128::from(pounds) * i128::from(super::SCALE) / i128::from(each)) as i64
}

fn with_percent(amount: i64, hundredths: i64) -> i64 {
    (i128::from(amount) * i128::from(10_000 + hundredths) / 10_000) as i64
}
