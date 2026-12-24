//! What Bitcoin's price has been doing, worked out here so the assistant never does the sums itself.

use laravel::time::Timestamp;
use serde::Serialize;

use super::{SCALE, account};

#[derive(Debug, Serialize)]
pub struct Analysis {
    pub last_finish: Finish,
    pub average_days: usize,
    pub average_usd: f64,
    pub percent_from_average: f64,
    pub rule_says: &'static str,
    /// Finishes in a row on this side of the average, the last one included.
    pub days_on_this_side: usize,
    pub percent_change_7_days: Option<f64>,
    pub percent_change_30_days: Option<f64>,
    pub percent_change_90_days: Option<f64>,
    pub period_days: usize,
    pub period_percent_change: f64,
    pub period_highest: Finish,
    pub period_lowest: Finish,
    pub percent_below_period_highest: f64,
    /// The standard deviation of daily moves over the period.
    pub typical_daily_move_percent: f64,
    pub biggest_daily_rise_percent: f64,
    pub biggest_daily_fall_percent: f64,
    pub recent_finishes: Vec<Finish>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finish {
    pub day: String,
    pub usd: f64,
}

/// `closes` are completed days, oldest first. `None` when there are too few for the average.
pub fn analyse(closes: &[(i64, i64)], average_days: usize, period: usize) -> Option<Analysis> {
    let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
    let usd: Vec<f64> = prices.iter().map(|&close| dollars(close)).collect();
    // The change over a period needs the finish before it.
    let period = period.min(closes.len().saturating_sub(1)).max(1);
    let averages: Vec<f64> = usd
        .windows(average_days)
        .map(|window| window.iter().sum::<f64>() / average_days as f64)
        .collect();
    let (&last, &average) = (usd.last()?, averages.last()?);
    let rising = account::rising(&prices, average_days);
    let days_on_this_side = (average_days..=prices.len())
        .rev()
        .take_while(|&end| account::rising(&prices[..end], average_days) == rising)
        .count();

    let window = closes.get(closes.len().checked_sub(period + 1)?..)?;
    let moves: Vec<f64> = window
        .windows(2)
        .map(|pair| percent(dollars(pair[1].1), dollars(pair[0].1)))
        .collect();
    let mean = moves.iter().sum::<f64>() / moves.len() as f64;
    let variance = moves.iter().map(|one| (one - mean).powi(2)).sum::<f64>() / moves.len() as f64;
    let highest = finish(window.iter().max_by_key(|(_, close)| *close)?);
    let change = |days: usize| {
        let before = usd.len().checked_sub(days + 1)?;
        Some(round(percent(last, usd[before])))
    };

    Some(Analysis {
        last_finish: finish(closes.last()?),
        average_days,
        average_usd: round(average),
        percent_from_average: round(percent(last, average)),
        rule_says: if rising { "hold Bitcoin" } else { "stay in cash" },
        days_on_this_side,
        percent_change_7_days: change(7),
        percent_change_30_days: change(30),
        percent_change_90_days: change(90),
        period_days: period,
        period_percent_change: change(period)?,
        percent_below_period_highest: round(-percent(last, highest.usd)),
        period_highest: highest,
        period_lowest: finish(window.iter().min_by_key(|(_, close)| *close)?),
        typical_daily_move_percent: round(variance.sqrt()),
        biggest_daily_rise_percent: round(moves.iter().copied().fold(0.0, f64::max)),
        biggest_daily_fall_percent: round(-moves.iter().copied().fold(0.0, f64::min)),
        recent_finishes: closes[closes.len().saturating_sub(14)..].iter().map(finish).collect(),
    })
}

fn finish(&(day, close): &(i64, i64)) -> Finish {
    Finish {
        day: Timestamp::from_second(day).map_or_else(|_| String::new(), |day| day.strftime("%Y-%m-%d").to_string()),
        usd: round(dollars(close)),
    }
}

fn dollars(close: i64) -> f64 {
    close as f64 / SCALE as f64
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
    fn works_out_changes_extremes_and_the_run_above_the_average() {
        let mut prices = vec![100; 20];
        prices.extend([200, 150, 180]);
        let found = analyse(&days(&prices), 5, 3).unwrap();

        assert_eq!(
            found.last_finish,
            Finish {
                day: "1970-01-23".into(),
                usd: 180.0
            }
        );
        // (100 + 100 + 200 + 150 + 180) / 5
        assert_eq!((found.average_usd, found.percent_from_average), (146.0, 23.29));
        assert_eq!((found.rule_says, found.days_on_this_side), ("hold Bitcoin", 3));
        assert_eq!((found.period_highest.usd, found.period_lowest.usd), (200.0, 100.0));
        assert_eq!(found.percent_below_period_highest, 10.0);
        assert_eq!(found.period_percent_change, 80.0);
        assert_eq!(
            (found.biggest_daily_rise_percent, found.biggest_daily_fall_percent),
            (100.0, 25.0)
        );
        assert_eq!(
            (found.percent_change_7_days, found.percent_change_30_days),
            (Some(80.0), None)
        );
    }

    #[test]
    fn copes_with_a_flat_or_short_history() {
        let flat = analyse(&days(&[100; 30]), 5, 300).unwrap();
        assert_eq!((flat.period_days, flat.typical_daily_move_percent), (29, 0.0));
        assert_eq!((flat.rule_says, flat.days_on_this_side), ("stay in cash", 26));
        assert!(analyse(&days(&[100; 4]), 5, 3).is_none());
        assert!(analyse(&[], 5, 3).is_none());
    }
}
