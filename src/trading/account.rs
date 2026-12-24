use super::SCALE;

const BPS: i128 = 10_000;
/// Every simulated fill is worse than the quote by this much, then rounded to the next tick.
pub const SLIPPAGE: i128 = 5;
const TICK: i128 = SCALE as i128 / 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Account {
    pub cash: i64,
    pub units: i64,
    pub fees: i64,
    pub peak: i64,
    pub locked: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub bid: i64,
    pub ask: i64,
    pub min_units: i64,
    pub min_cost: i64,
    pub time: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub size: i64,
    pub max_drop: i64,
    pub fee_bps: i64,
    pub buying: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    pub side: Side,
    pub price: i64,
    pub quantity: i64,
    pub fee: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing to do.
    Hold,
    /// Wanted to buy, but buying is paused.
    Paused,
    /// Wanted to buy, but the pot reached its drop limit.
    Locked,
    /// The trade is smaller than Kraken accepts.
    TooSmall,
    Filled(Fill),
}

/// Hold Bitcoin only while the last completed close is above its average.
pub fn rising(closes: &[i64], days: usize) -> bool {
    closes.windows(days).next_back().is_some_and(|last| {
        let total: i128 = last.iter().map(|&close| i128::from(close)).sum();

        i128::from(last[days - 1]) * days as i128 > total
    })
}

impl Account {
    pub fn value(&self, bid: i64) -> i64 {
        self.cash + scaled(i128::from(self.units) * i128::from(bid))
    }

    /// Values the pot, then trades if the rule asks for a change. `None` means it was already asked today.
    /// The pause and the drop limit only ever stop buying. Selling is always allowed.
    pub fn step(&mut self, quote: Quote, rules: Rules, rising: Option<bool>) -> Outcome {
        self.mark(quote, rules);

        let buying = self.units == 0;
        if rising != Some(buying) {
            return Outcome::Hold;
        }
        if buying && !rules.buying {
            return Outcome::Paused;
        }
        if buying && self.locked {
            return Outcome::Locked;
        }

        let fill = if buying {
            self.buy(quote, rules)
        } else {
            self.sell(quote, rules)
        };
        let Some(fill) = fill else {
            return Outcome::TooSmall;
        };
        self.mark(quote, rules);

        Outcome::Filled(fill)
    }

    fn mark(&mut self, quote: Quote, rules: Rules) {
        let value = self.value(quote.bid);
        self.peak = self.peak.max(value);
        self.locked |= i128::from(value) * 100 <= i128::from(self.peak) * i128::from(100 - rules.max_drop);
    }

    fn buy(&mut self, quote: Quote, rules: Rules) -> Option<Fill> {
        let budget = i128::from(self.cash) * i128::from(rules.size) / 100;

        self.spend(quote, rules, budget)
    }

    /// Buys with `budget`, fee included, on top of anything already held.
    pub(super) fn spend(&mut self, quote: Quote, rules: Rules, budget: i128) -> Option<Fill> {
        let price = ceil(i128::from(quote.ask) * (BPS + SLIPPAGE), BPS * TICK) * TICK;
        let quantity = budget * BPS * i128::from(SCALE) / ((BPS + i128::from(rules.fee_bps)) * price);
        let (cost, fee) = charge(price, quantity, quote, rules)?;

        self.cash -= cost + fee;
        self.units += quantity as i64;
        self.fees += fee;

        Some(Fill {
            side: Side::Buy,
            price: price as i64,
            quantity: quantity as i64,
            fee,
        })
    }

    pub(super) fn sell(&mut self, quote: Quote, rules: Rules) -> Option<Fill> {
        let price = i128::from(quote.bid) * (BPS - SLIPPAGE) / (BPS * TICK) * TICK;
        let quantity = self.units;
        let (proceeds, fee) = charge(price, i128::from(quantity), quote, rules)?;

        self.cash += proceeds - fee;
        self.units = 0;
        self.fees += fee;

        Some(Fill {
            side: Side::Sell,
            price: price as i64,
            quantity,
            fee,
        })
    }
}

/// The money that changes hands and the fee on it, or `None` when Kraken would refuse the order.
fn charge(price: i128, quantity: i128, quote: Quote, rules: Rules) -> Option<(i64, i64)> {
    let gross = scaled(price * quantity);
    let fee = ceil(i128::from(gross) * i128::from(rules.fee_bps), BPS) as i64;

    (quantity >= i128::from(quote.min_units) && gross >= quote.min_cost).then_some((gross, fee))
}

pub(super) fn ceil(amount: i128, divisor: i128) -> i128 {
    (amount + divisor - 1) / divisor
}

pub(super) fn scaled(product: i128) -> i64 {
    (product / i128::from(SCALE)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Account = Account {
        cash: 200 * SCALE,
        units: 0,
        fees: 0,
        peak: 200 * SCALE,
        locked: false,
    };
    const QUOTE: Quote = Quote {
        bid: 40_000 * SCALE,
        ask: 40_010 * SCALE,
        min_units: 6_000,
        min_cost: 43_000_000,
        time: 0,
    };
    const RULES: Rules = Rules {
        size: 55,
        max_drop: 50,
        fee_bps: 80,
        buying: true,
    };

    fn at(price: i64) -> Quote {
        Quote {
            bid: price * SCALE,
            ask: (price + 10) * SCALE,
            ..QUOTE
        }
    }

    #[test]
    fn rises_only_when_the_last_close_beats_its_own_fifty_day_average() {
        // Older, higher prices must not count.
        let mut closes = vec![1_000; 130];
        closes.extend([100; 49]);
        closes.push(101);
        assert!(rising(&closes, 50));
        closes[179] = 100;
        assert!(!rising(&closes, 50));
        closes[179] = 99;
        assert!(!rising(&closes, 50));
    }

    #[test]
    fn a_buy_and_its_fee_never_cost_more_than_the_pots_share() {
        let mut account = START;
        let Outcome::Filled(fill) = account.step(QUOTE, RULES, Some(true)) else {
            panic!("expected a buy");
        };
        assert_eq!(fill.side, Side::Buy);
        // 40,010 plus 0.05% is 40,030.005, rounded up to the next 0.1.
        assert_eq!(fill.price, 40_030 * SCALE + SCALE / 10);
        let spent = START.cash - account.cash;
        assert!(spent <= 110 * SCALE && spent > 110 * SCALE - SCALE / 100);
        assert_eq!((account.units, account.fees), (fill.quantity, fill.fee));

        let Outcome::Filled(fill) = account.step(QUOTE, RULES, Some(false)) else {
            panic!("expected a sale");
        };
        assert_eq!((fill.side, fill.price), (Side::Sell, 39_980 * SCALE));
        assert_eq!(account.units, 0);
        assert!(account.cash < START.cash);
    }

    #[test]
    fn does_nothing_without_a_new_decision_or_when_already_in_position() {
        let mut account = START;
        assert_eq!(account.step(QUOTE, RULES, None), Outcome::Hold);
        assert_eq!(account.step(QUOTE, RULES, Some(false)), Outcome::Hold);
        assert_eq!(account, START);
        account.step(QUOTE, RULES, Some(true));
        let held = account;
        assert_eq!(account.step(QUOTE, RULES, Some(true)), Outcome::Hold);
        assert_eq!(account, held);
    }

    #[test]
    fn pausing_blocks_buys_but_never_sales() {
        let paused = Rules { buying: false, ..RULES };
        let mut account = START;
        assert_eq!(account.step(QUOTE, paused, Some(true)), Outcome::Paused);
        account.step(QUOTE, RULES, Some(true));
        assert!(matches!(account.step(QUOTE, paused, Some(false)), Outcome::Filled(_)));
    }

    #[test]
    fn the_drop_limit_blocks_buys_but_never_sales() {
        let mut account = START;
        account.step(QUOTE, RULES, Some(true));
        account.step(at(3_000), RULES, None);
        assert!(account.locked);
        assert!(matches!(
            account.step(at(3_000), RULES, Some(false)),
            Outcome::Filled(_)
        ));
        assert_eq!(account.step(at(3_000), RULES, Some(true)), Outcome::Locked);
    }

    #[test]
    fn refuses_trades_below_krakens_minimums() {
        for quote in [
            Quote {
                min_units: SCALE,
                ..QUOTE
            },
            Quote {
                min_cost: 150 * SCALE,
                ..QUOTE
            },
        ] {
            let mut account = START;
            assert_eq!(account.step(quote, RULES, Some(true)), Outcome::TooSmall);
            assert_eq!(account, START);
        }
    }
}
