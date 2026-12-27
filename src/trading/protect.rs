//! What one buy could lose or make, in pounds. The person, the page and the assistant all see these same figures.

use serde::Serialize;

use super::SCALE;
use super::markets::money;
use super::plan::Coin;
use crate::models::Rules;

const WHOLE: i128 = 10_000;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub code: String,
    pub name: String,
    pub amount: String,
    pub price: String,
    pub loss: Exit,
    /// `None` when there is no fixed gain to sell at.
    pub profit: Option<Exit>,
    /// Percent below its best price at which it sells, when it follows the price up.
    pub trail: Option<i64>,
    /// How many sell triggers it takes, when one isn't enough. The two above are then `None`.
    pub together: Option<i64>,
    pub break_even: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Exit {
    pub at: String,
    pub amount: String,
}

/// The biggest buy these rules allow, at the price now. `None` without a price.
pub fn plan(rules: &Rules, coin: &Coin, fee_bps: i64) -> Option<Plan> {
    if coin.ask <= 0 {
        return None;
    }
    let together = Some(rules.sells_at()).filter(|needs| *needs > 1);
    let rules = &rules.selling_alone();
    let show = |bps: i128| {
        let price = (i128::from(coin.ask) * bps / WHOLE) as i64;
        money(price, &coin.currency, coin.decimals)
    };
    let pounds = |amount: i64| money(amount, "GBP", 2);
    let stake = rules.biggest_buy * SCALE;
    let result = |percent: i64| result(stake, percent, fee_bps);
    // Until the price has risen, whichever is closer sells first.
    let fall = rules.trail.map_or(rules.stop_loss, |trail| trail.min(rules.stop_loss));

    Some(Plan {
        code: coin.code.clone(),
        name: coin.name.clone(),
        amount: pounds(stake),
        price: show(WHOLE),
        loss: Exit {
            at: show(i128::from(100 - fall) * 100),
            amount: pounds(-result(-fall)),
        },
        profit: rules.take_profit.map(|rise| Exit {
            at: show(i128::from(100 + rise) * 100),
            amount: pounds(result(rise)),
        }),
        trail: rules.trail,
        together,
        break_even: show(WHOLE + i128::from(super::sense::break_even_bps(fee_bps))),
    })
}

/// Whether anything takes a gain: a fixed target, or following the price up. Real money needs one.
pub fn takes_gains(rules: &Rules) -> bool {
    rules.take_profit.is_some() || rules.trail.is_some()
}

/// Pounds made on `stake`, which includes the fee for buying, if the price moves this many percent and it sells.
fn result(stake: i64, percent: i64, fee_bps: i64) -> i64 {
    let fee = i128::from(fee_bps);
    let sold = i128::from(stake) * i128::from(100 + percent) * (WHOLE - fee) / (100 * (WHOLE + fee));

    sold as i64 - stake
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_both_fees() {
        let pence = |percent| (result(10 * SCALE, percent, 80) as f64 / 1e6).round() as i64;
        // £10 buys £9.92 of a coin. Selling costs 0.8% again.
        assert_eq!((pence(-8), pence(0), pence(10)), (-95, -16, 83));
    }
}
