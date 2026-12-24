//! What a coin's price has been doing, worked out here so the assistant never does the sums itself.
//! These figures are only ever shown. Nothing trades on them.

use laravel::time::Timestamp;
use serde::Serialize;

use super::{SCALE, account};

/// The past of one coin in one currency. It says nothing about what comes next.
#[derive(Debug, Serialize)]
pub struct Analysis {
    pub last_finish: Finish,
    pub days_of_history: usize,
    pub percent_change_7_days: Option<f64>,
    pub percent_change_30_days: Option<f64>,
    pub percent_change_90_days: Option<f64>,
    pub period_days: usize,
    pub period_percent_change: f64,
    pub period_average_finish: f64,
    pub period_highest_finish: Finish,
    pub period_lowest_finish: Finish,
    pub percent_below_period_highest_finish: f64,
    /// The largest drop from any finish to a later one.
    pub worst_fall_in_period_percent: f64,
    /// The middle one of all daily moves, up or down. One wild day hardly changes it.
    pub usual_daily_move_percent: f64,
    pub biggest_daily_rise_percent: f64,
    pub biggest_daily_fall_percent: f64,
    pub recent_finishes: Vec<Finish>,
}

/// What the website's daily rule makes of Bitcoin, in dollars.
#[derive(Debug, Serialize)]
pub struct Signal {
    pub average_days: usize,
    pub average_in_us_dollars: f64,
    pub last_finish_in_us_dollars: f64,
    pub percent_from_average: f64,
    pub signal_not_advice: &'static str,
    /// Finishes in a row on this side of the average, the last one included.
    pub days_on_this_side: usize,
    pub may_be_longer: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finish {
    pub day: String,
    pub price: f64,
}

/// `closes` are completed days, oldest first. `None` when there are fewer than two.
pub fn analyse(closes: &[(i64, i64)], period: usize) -> Option<Analysis> {
    let prices: Vec<f64> = closes.iter().map(|(_, close)| plain(*close)).collect();
    let last = *prices.last()?;
    // The change over a period needs the finish before it.
    let period = period.min(closes.len() - 1).max(1);
    let window = closes.get(closes.len().checked_sub(period + 1)?..)?;
    let moves: Vec<f64> = window
        .windows(2)
        .map(|pair| percent(plain(pair[1].1), plain(pair[0].1)))
        .collect();
    let mut sizes: Vec<f64> = moves.iter().map(|one| one.abs()).collect();
    sizes.sort_by(f64::total_cmp);
    let (mut peak, mut worst) = (0.0_f64, 0.0_f64);
    for (_, close) in window {
        peak = peak.max(plain(*close));
        worst = worst.min(percent(plain(*close), peak));
    }
    let (_, highest) = window.iter().max_by_key(|(_, close)| *close)?;
    let change = |days: usize| {
        let before = prices.len().checked_sub(days + 1)?;
        Some(round(percent(last, prices[before])))
    };

    Some(Analysis {
        last_finish: finish(closes.last()?),
        days_of_history: closes.len(),
        percent_change_7_days: change(7),
        percent_change_30_days: change(30),
        percent_change_90_days: change(90),
        period_days: period,
        period_percent_change: change(period)?,
        percent_below_period_highest_finish: round(-percent(last, plain(*highest))),
        period_average_finish: price(
            (window[1..].iter().map(|(_, close)| i128::from(*close)).sum::<i128>() / period as i128) as i64,
        ),
        period_highest_finish: finish(window.iter().max_by_key(|(_, close)| *close)?),
        period_lowest_finish: finish(window.iter().min_by_key(|(_, close)| *close)?),
        worst_fall_in_period_percent: round(-worst),
        usual_daily_move_percent: round((sizes[(sizes.len() - 1) / 2] + sizes[sizes.len() / 2]) / 2.0),
        biggest_daily_rise_percent: round(moves.iter().copied().fold(0.0, f64::max)),
        biggest_daily_fall_percent: round(-moves.iter().copied().fold(0.0, f64::min)),
        recent_finishes: closes[closes.len().saturating_sub(14)..].iter().map(finish).collect(),
    })
}

/// `None` when there are too few days for the average.
pub fn signal(closes: &[(i64, i64)], average_days: usize) -> Option<Signal> {
    let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
    let recent = prices.get(prices.len().checked_sub(average_days)?..)?;
    let average = recent.iter().map(|&close| plain(close)).sum::<f64>() / average_days as f64;
    let last = plain(*recent.last()?);
    let rising = account::rising(&prices, average_days);
    let run = (average_days..=prices.len())
        .rev()
        .take_while(|&end| account::rising(&prices[..end], average_days) == rising)
        .count();

    Some(Signal {
        average_days,
        average_in_us_dollars: round(average),
        last_finish_in_us_dollars: round(last),
        percent_from_average: round(percent(last, average)),
        signal_not_advice: if rising { "hold Bitcoin" } else { "stay in cash" },
        days_on_this_side: run,
        may_be_longer: run == prices.len() + 1 - average_days,
    })
}

/// How far a price must rise before buying now and selling later gets the money back.
pub fn break_even_rise(bid: i64, ask: i64, fee_bps: i64) -> f64 {
    let fee = fee_bps as f64 / 10_000.0;

    round(percent(plain(ask) * (1.0 + fee), plain(bid) * (1.0 - fee)))
}

fn finish(&(day, close): &(i64, i64)) -> Finish {
    Finish {
        day: Timestamp::from_second(day).map_or_else(|_| String::new(), |day| day.strftime("%Y-%m-%d").to_string()),
        price: price(close),
    }
}

/// Small coins cost far less than a penny, so their prices keep every decimal.
pub fn price(amount: i64) -> f64 {
    if amount < SCALE {
        plain(amount)
    } else {
        round(plain(amount))
    }
}

fn plain(amount: i64) -> f64 {
    amount as f64 / SCALE as f64
}

fn percent(now: f64, before: f64) -> f64 {
    (now / before - 1.0) * 100.0
}

/// Two decimals, and never "-0".
fn round(number: f64) -> f64 {
    (number * 100.0).round() / 100.0 + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trading::DAY;

    fn days(prices: &[i64]) -> Vec<(i64, i64)> {
        prices
            .iter()
            .zip(0..)
            .map(|(price, day)| (day * DAY, price * SCALE))
            .collect()
    }

    #[test]
    fn works_out_changes_extremes_and_the_worst_fall() {
        let mut prices = vec![100; 20];
        prices.extend([200, 150, 180]);
        let found = analyse(&days(&prices), 3).unwrap();

        assert_eq!(
            (&*found.last_finish.day, found.last_finish.price),
            ("1970-01-23", 180.0)
        );
        assert_eq!(
            (found.period_highest_finish.price, found.period_lowest_finish.price),
            (200.0, 100.0)
        );
        // (200 + 150 + 180) / 3
        assert_eq!(found.period_average_finish, 176.67);
        assert_eq!(found.percent_below_period_highest_finish, 10.0);
        assert_eq!(
            (found.period_percent_change, found.worst_fall_in_period_percent),
            (80.0, 25.0)
        );
        assert_eq!(
            (found.biggest_daily_rise_percent, found.biggest_daily_fall_percent),
            (100.0, 25.0)
        );
        // The middle of 20, 25 and 100.
        assert_eq!(found.usual_daily_move_percent, 25.0);
        assert_eq!(
            (found.percent_change_7_days, found.percent_change_30_days),
            (Some(80.0), None)
        );
    }

    #[test]
    fn follows_the_run_above_the_average() {
        let mut prices = vec![100; 20];
        prices.extend([200, 150, 180]);
        let found = signal(&days(&prices), 5).unwrap();
        // (100 + 100 + 200 + 150 + 180) / 5
        assert_eq!(
            (found.average_in_us_dollars, found.percent_from_average),
            (146.0, 23.29)
        );
        assert_eq!((found.signal_not_advice, found.days_on_this_side), ("hold Bitcoin", 3));
        assert!(!found.may_be_longer);

        let flat = signal(&days(&[100; 30]), 5).unwrap();
        assert_eq!((flat.signal_not_advice, flat.days_on_this_side), ("stay in cash", 26));
        assert!(flat.may_be_longer);
        assert!(signal(&days(&[100; 4]), 5).is_none());
    }

    #[test]
    fn copes_with_short_histories_and_tiny_prices() {
        assert_eq!(analyse(&days(&[100; 30]), 300).unwrap().period_days, 29);
        assert!(analyse(&days(&[100]), 3).is_none() && analyse(&[], 3).is_none());
        assert_eq!((price(812), price(123_456_789)), (0.00000812, 1.23));
    }

    #[test]
    fn a_round_trip_costs_two_fees_and_the_gap() {
        assert_eq!(break_even_rise(100 * SCALE, 100 * SCALE, 0), 0.0);
        assert_eq!(break_even_rise(100 * SCALE, 101 * SCALE, 80), 2.63);
    }
}
