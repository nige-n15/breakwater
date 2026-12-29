use laravel::db;
use laravel::model::{model, update};
use serde::Serialize;

use super::{Signals, Strategy, Style, Watch};

/// A bot that trades real money, off until a person starts it with a two-step code. The first one is always there.
#[model]
pub struct Trader {
    pub id: i64,
    pub name: String,
    /// May open trades. Open ones are still looked after when this is off.
    pub buying: bool,
    /// Buying stopped because the loss limit was reached.
    pub lost_out: bool,
    /// A person took over what it had bought, so nothing more is its to sell.
    pub hands_off: bool,
    /// `None` until someone saves some. While `next_rules` waits, the ones to go back to if it is cancelled.
    pub rules: Option<Rules>,
    /// Riskier rules, waiting for `next_at`.
    pub next_rules: Option<Rules>,
    pub next_at: Option<i64>,
    /// The strategy it follows. `asked` always has the same signals.
    pub strategy_id: Option<i64>,
    /// The one it followed before the change that is waiting.
    pub previous_strategy_id: Option<i64>,
    pub started_at: Option<i64>,
    pub checked_at: Option<i64>,
    /// An order's result isn't known, so nothing is sent until a person has checked Kraken. Every bot has the same,
    /// because they share one account.
    pub halted: Option<String>,
    /// Why the last check failed, if it did.
    pub problem: Option<String>,
    /// Pounds made or lost on trades that are closed, after fees.
    pub made: i64,
    /// What `made` was when the loss limit began counting.
    pub counted_from: i64,
    /// Deleted by a person. The row stays, so what it made or lost still counts.
    pub retired_at: Option<i64>,
}

/// Coins it bought and hasn't sold. Anything else in the account is the owner's, and never touched.
#[model]
#[derive(PartialEq)]
pub struct Position {
    pub id: i64,
    /// The bot that bought them.
    pub trader_id: i64,
    /// Kraken's code. One open trade for each coin, whichever bot has it.
    pub coin: String,
    pub currency: String,
    pub units: i64,
    /// What each coin cost, before the fee.
    pub price: i64,
    /// The highest price seen since.
    pub peak: i64,
    /// Pounds paid, fee included.
    pub paid: i64,
    /// How much of the coin the whole account had at the last check, the owner's included.
    pub held: i64,
    pub opened_at: i64,
    /// Someone cancelled its stop-loss on Kraken. It isn't put back, as they may want the coins for something else.
    #[default]
    pub unguarded: bool,
}

/// Saved before it is sent. `state` is `sent` until Kraken confirms what happened, then `done`, `refused` or
/// `not_placed`.
#[model]
pub struct TraderOrder {
    pub id: i64,
    pub trader_id: i64,
    pub client_id: String,
    pub coin: String,
    pub currency: String,
    pub side: String,
    pub state: String,
    pub volume: i64,
    pub limit_price: i64,
    /// Pounds for one of the currency when it was sent.
    pub rate: i64,
    pub held_before: i64,
    pub filled: i64,
    pub cost: i64,
    /// Spent or received after the fee. The most it could spend, until the result is known.
    pub pounds: i64,
    pub sent_at: i64,
    pub why: String,
    /// The assistant's own words, for a buy it looked at.
    pub note: Option<String>,
    /// Whether a person says they have checked it on Kraken.
    pub seen: bool,
    /// A stop-loss or take-profit that was waiting on Kraken, not an order sent at a check.
    #[default]
    pub by_kraken: bool,
}

/// Everything that decides whether it opens or closes a trade. A signal is off when it is `None`.
#[laravel::input]
#[derive(Clone, Debug, PartialEq, Serialize, db::Json)]
pub struct Rules {
    #[validate(required, one_of(["GBP", "USD", "EUR"]))]
    pub currency: String,
    /// Kraken's codes. When two could be bought, the first one is.
    #[validate(
        bail,
        required,
        max_items(12),
        distinct,
        each(required, max_length(12), alpha_num),
        label = "coins"
    )]
    pub coins: Vec<String>,

    /// Percent of the whole account.
    #[validate(required, between(1, 100), label = "limit on coins")]
    pub most_in_coins: i64,
    #[validate(required, between(1, 100), label = "limit on one coin")]
    pub most_in_one: i64,
    /// Whole pounds.
    #[validate(required, between(5, 10_000), label = "biggest buy")]
    pub biggest_buy: i64,
    #[validate(required, between(5, 10_000), label = "limit for a day")]
    pub most_a_day: i64,
    /// Percent below what it paid.
    #[validate(required, between(1, 50), label = "stop-loss")]
    pub stop_loss: i64,
    /// Whole pounds.
    #[validate(required, between(1, 10_000), label = "loss limit")]
    pub max_loss: i64,

    #[validate(required, between(5, 200), label = "average")]
    pub average_days: i64,
    /// Buys only this percent above the average, or more.
    #[validate(between(0, 50), label = "distance above the average")]
    pub above_average: Option<i64>,
    /// Buys only if today's move is at most this many tenths of the coin's usual one.
    #[validate(between(5, 50), label = "size of today's move")]
    pub calm: Option<i64>,
    /// Buys only this percent below the recent high, or more.
    #[validate(between(1, 50), label = "fall from the recent high")]
    pub dip: Option<i64>,
    /// Buys only if the Fear & Greed Index is at most this.
    #[validate(between(10, 100), label = "Fear & Greed limit")]
    pub greed: Option<i64>,
    #[validate(required, between(1, 168), label = "wait")]
    pub wait_hours: i64,
    /// Whether the assistant may hold back a buy.
    pub second_look: bool,
    /// How many of the four above, from `above_average` to `greed`, must agree. All that are on when it is `None`.
    #[validate(between(1, 3), label = "number of buy triggers")]
    pub buy_needs: Option<i64>,

    /// Sells this percent below the average.
    #[validate(between(0, 50), label = "distance below the average")]
    pub below_average: Option<i64>,
    /// Sells this percent below the highest price since buying.
    #[validate(between(1, 50), label = "fall from its best price")]
    pub trail: Option<i64>,
    /// Sells this percent above what it paid.
    #[validate(between(1, 200), label = "gain")]
    pub take_profit: Option<i64>,
    /// How many of these three must agree. Any one is enough when it is `None`. The stop-loss always sells alone.
    #[validate(between(2, 3), label = "number of sell triggers")]
    pub sell_needs: Option<i64>,
}

impl Trader {
    /// Every order is one at a time, so more bots only wait longer for each other.
    pub const MOST: usize = 6;

    /// The first bot. Its settings are what new ones start with.
    pub async fn current() -> laravel::Result<Trader> {
        Trader::find_or_fail(1).await
    }

    /// The bot a page asked for, or the first one.
    pub async fn pick(id: Option<i64>) -> laravel::Result<Trader> {
        let trader = Trader::find_or_fail(id.unwrap_or(1)).await?;
        laravel::abort_if(trader.retired_at.is_some(), 404)?;

        Ok(trader)
    }

    /// Every bot that hasn't been deleted, the first one first.
    pub async fn live() -> laravel::Result<Vec<Trader>> {
        Trader::query()
            .filter(Trader::retired_at.is_null())
            .order_by(Trader::id)
            .get()
            .await
    }

    /// The live bots that follow a strategy.
    pub async fn following(strategy: i64) -> laravel::Result<Vec<Trader>> {
        let mut all = Trader::live().await?;
        all.retain(|one| one.strategy_id == Some(strategy));

        Ok(all)
    }

    /// Every coin it may buy, or will when riskier rules start.
    pub async fn coins(&self) -> laravel::Result<Vec<String>> {
        let mut coins = self.settled().await?.coins;
        coins.extend(self.asked().await?.coins);

        Ok(coins)
    }

    /// Coins every other bot buys or still holds, with that bot's name. No two may share one, or neither could say
    /// which coins were its own.
    pub async fn taken(except: Option<i64>) -> laravel::Result<Vec<(String, String)>> {
        let positions = Position::query().get().await?;
        let mut taken = Vec::new();
        for one in Trader::live().await? {
            if Some(one.id) == except {
                continue;
            }
            let held = positions.iter().filter(|held| held.trader_id == one.id);
            for coin in one.coins().await?.into_iter().chain(held.map(|held| held.coin.clone())) {
                taken.push((coin, one.name.clone()));
            }
        }

        Ok(taken)
    }

    /// The rules in force now. While riskier ones wait, their safer parts have started already.
    pub async fn rules_now(&self) -> laravel::Result<Rules> {
        let rules = self.settled().await?;

        Ok(match self.waiting() {
            Some((next, _)) => rules.with_safer_parts_of(next),
            None => rules,
        })
    }

    /// What cancelling a waiting change goes back to, and what any other change is compared with. It has every safer
    /// part of the waiting one, so neither can loosen anything without a code.
    pub async fn settled(&self) -> laravel::Result<Rules> {
        if let (Some(next), Some(at)) = (&self.next_rules, self.next_at)
            && at <= laravel::now().timestamp().as_second()
        {
            return Ok(next.clone());
        }
        match &self.rules {
            Some(rules) => Ok(rules.clone()),
            None => self.untouched().await,
        }
    }

    /// The settings before anyone has saved any. They trade by the strategy it follows, which an update never changes.
    async fn untouched(&self) -> laravel::Result<Rules> {
        let rules = Rules::cautious(Watch::current().await?.currency);
        let strategy = match self.strategy_id {
            Some(id) => Strategy::find(id).await?,
            None => None,
        };

        Ok(strategy.map_or_else(|| rules.clone(), |one| rules.with_signals(&one.signals)))
    }

    /// Riskier rules that haven't started yet, and when they do.
    pub fn waiting(&self) -> Option<(&Rules, i64)> {
        let at = self.next_at.filter(|at| *at > laravel::now().timestamp().as_second())?;

        Some((self.next_rules.as_ref()?, at))
    }

    /// The settings last saved, whether or not all of them have started.
    pub async fn asked(&self) -> laravel::Result<Rules> {
        match self.waiting() {
            Some((rules, _)) => Ok(rules.clone()),
            None => self.rules_now().await,
        }
    }

    /// Drops riskier rules that haven't started. The safer parts stay. The strategy from before that change is used
    /// again and gets the same signals, so the one that was waiting is left as it is unless they are the same one.
    ///
    /// Another live bot may follow that strategy. Then it is left alone and this bot keeps the signals without one,
    /// because cancelling here must not change what another bot does.
    pub async fn cancel_waiting(mut self) -> laravel::Result<Trader> {
        if self.waiting().is_none() {
            return Ok(self);
        }
        let signals = self.settled().await?.signals();
        let mut strategy = None;
        for id in [self.previous_strategy_id, self.strategy_id].into_iter().flatten() {
            if strategy.is_none() {
                strategy = Strategy::find(id).await?;
            }
        }
        if let Some(one) = &strategy
            && one.signals != signals
            && Trader::following(one.id).await?.iter().any(|other| other.id != self.id)
        {
            strategy = None;
        }
        let strategy_id = strategy.as_ref().map(|one| one.id);
        update!(self {
            next_rules: None::<Rules>,
            next_at: None::<i64>,
            strategy_id: strategy_id,
            previous_strategy_id: None::<i64>
        })
        .await?;
        if let Some(mut strategy) = strategy {
            update!(strategy { signals: signals }).await?;
        }

        Ok(self)
    }

    /// Whether part of a change takes on more risk, and so starts later. Nothing can cost anything until it is
    /// first switched on, which needs a code. It waits even while the bot is off, or someone could switch it off, loosen
    /// everything and switch it on again.
    pub fn delays(&self, settled: &Rules, new: &Rules) -> bool {
        self.started_at.is_some() && settled.is_riskier_as(new)
    }

    /// Whether it could buy or sell now. One that is off still sells what it holds, and an order may not be settled.
    pub async fn is_trading(&self) -> laravel::Result<bool> {
        if self.buying || self.halted.is_some() {
            return Ok(true);
        }
        let holding = Position::query()
            .filter(Position::trader_id.eq(self.id))
            .exists()
            .await?;

        Ok(holding
            || TraderOrder::query()
                .filter(TraderOrder::trader_id.eq(self.id))
                .filter(TraderOrder::state.eq("sent"))
                .exists()
                .await?)
    }

    /// When a change starts, if one at least as risky is waiting already. That one has had its code, if it
    /// needed any.
    pub fn already_waiting(&self, new: &Rules) -> Option<i64> {
        self.waiting()
            .filter(|(waiting, _)| !waiting.is_riskier_as(new))
            .map(|(_, at)| at)
    }
}

impl Rules {
    /// What the page starts with. Small amounts, and nothing here has been shown to make money.
    pub fn cautious(currency: String) -> Rules {
        let signals = Signals::from_stop_loss(Style::BALANCED.loss);

        Rules {
            currency,
            coins: vec!["XBT".into()],
            most_in_coins: 60,
            most_in_one: 30,
            biggest_buy: 10,
            most_a_day: 20,
            stop_loss: signals.stop_loss,
            max_loss: 20,
            average_days: signals.average_days,
            above_average: signals.above_average,
            calm: signals.calm,
            dip: signals.dip,
            greed: signals.greed,
            wait_hours: signals.wait_hours,
            second_look: signals.second_look,
            below_average: signals.below_average,
            trail: signals.trail,
            take_profit: signals.take_profit,
            buy_needs: signals.buy_needs,
            sell_needs: signals.sell_needs,
        }
    }

    /// How many buy triggers are on.
    pub fn buy_triggers(&self) -> i64 {
        on(&[self.above_average, self.calm, self.dip, self.greed])
    }

    /// How many buy triggers must be met. With fewer on than were asked for, all of them.
    pub fn buys_at(&self) -> i64 {
        self.buy_needs
            .map_or(self.buy_triggers(), |needs| needs.min(self.buy_triggers()))
    }

    /// How many sell triggers are on, besides the stop-loss.
    pub fn sell_triggers(&self) -> i64 {
        on(&[self.below_average, self.trail, self.take_profit])
    }

    /// How many sell triggers must be met, besides the stop-loss.
    pub fn sells_at(&self) -> i64 {
        self.sell_needs.unwrap_or(1).min(self.sell_triggers())
    }

    /// These rules with only what sells without any other trigger. Kraken can wait for one price but not for two
    /// things at once, so nothing else may wait there.
    pub fn selling_alone(&self) -> Rules {
        let mut alone = self.clone();
        if self.sells_at() > 1 {
            (alone.below_average, alone.trail, alone.take_profit) = (None, None, None);
        }

        alone
    }

    /// These rules with every change in `new` that makes them safer: buying less, or selling sooner.
    pub fn with_safer_parts_of(&self, new: &Rules) -> Rules {
        // Turned round where lower is stricter, so higher always is.
        let buys = |one: &Rules| {
            [
                one.above_average,
                one.dip,
                one.calm.map(|to| -to),
                one.greed.map(|to| -to),
            ]
        };
        let sells = |one: &Rules| [one.below_average, one.trail, one.take_profit].map(|level| level.map(|to| -to));
        let ([above_average, dip, calm, greed], buy_needs) = safer_buys(self, new, buys(self), buys(new));
        let ([below_average, trail, take_profit], sell_needs) = safer_sells(self, new, sells(self), sells(new));
        let back = |level: Option<i64>| level.map(|to| -to);

        Rules {
            // Neither way is safer for these two, so they always wait.
            currency: self.currency.clone(),
            average_days: self.average_days,
            // Empty when every coin is swapped. It then buys nothing, and still looks after what it holds.
            coins: new
                .coins
                .iter()
                .filter(|coin| self.coins.contains(coin))
                .cloned()
                .collect(),
            most_in_coins: self.most_in_coins.min(new.most_in_coins),
            most_in_one: self.most_in_one.min(new.most_in_one),
            biggest_buy: self.biggest_buy.min(new.biggest_buy),
            most_a_day: self.most_a_day.min(new.most_a_day),
            stop_loss: self.stop_loss.min(new.stop_loss),
            max_loss: self.max_loss.min(new.max_loss),
            above_average,
            calm: back(calm),
            dip,
            greed: back(greed),
            wait_hours: self.wait_hours.max(new.wait_hours),
            second_look: self.second_look || new.second_look,
            below_average: back(below_average),
            trail: back(trail),
            take_profit: back(take_profit),
            buy_needs,
            sell_needs,
        }
    }

    /// What stays in force if a change to `new` is cancelled while it waits: its safer parts. If it swaps every coin,
    /// the old ones are kept to go back to, though `rules_now` buys none of them during the wait.
    pub fn while_waiting_for(&self, new: &Rules) -> Rules {
        let safer = self.with_safer_parts_of(new);
        let coins = if safer.coins.is_empty() {
            self.coins.clone()
        } else {
            safer.coins.clone()
        };

        Rules { coins, ..safer }
    }

    /// Whether changing to `new` would take on any more risk.
    pub fn is_riskier_as(&self, new: &Rules) -> bool {
        self.with_safer_parts_of(new) != *new
    }
}

type Triggers<const N: usize> = ([Option<i64>; N], Option<i64>);

fn on(triggers: &[Option<i64>]) -> i64 {
    triggers.iter().flatten().count() as i64
}

/// How many are on in the first and off in the second.
fn only_in(one: &[Option<i64>], two: &[Option<i64>]) -> i64 {
    one.iter()
        .zip(two)
        .filter(|(one, two)| one.is_some() && two.is_none())
        .count() as i64
}

/// Whether every trigger that is on in both is at least as strict in `new`.
fn stricter(old: &[Option<i64>], new: &[Option<i64>]) -> bool {
    old.iter()
        .zip(new)
        .all(|pair| !matches!(pair, (Some(old), Some(new)) if new < old))
}

/// The first ones, each as strict as the stricter of the two where both are on.
fn tightened<const N: usize>(old: [Option<i64>; N], new: [Option<i64>; N]) -> [Option<i64>; N] {
    std::array::from_fn(|at| old[at].map(|level| level.max(new[at].unwrap_or(level))))
}

/// Buy triggers that never buy when the `old` ones wouldn't.
///
/// Met triggers that only `new` has don't help the old ones. The new ones are safer when enough are left after taking
/// those away.
fn safer_buys(from: &Rules, to: &Rules, old: [Option<i64>; 4], new: [Option<i64>; 4]) -> Triggers<4> {
    if stricter(&old, &new) && to.buys_at() - only_in(&new, &old) >= from.buys_at() {
        return (new, to.buy_needs);
    }
    if from.buy_needs.or(to.buy_needs).is_none() {
        // One that is off stops nothing, so any level is safer.
        return (std::array::from_fn(|at| old[at].max(new[at])), None);
    }
    let same = only_in(&old, &new) + only_in(&new, &old) == 0;
    let needs = if same && to.buys_at() > from.buys_at() {
        to.buy_needs
    } else {
        from.buy_needs
    };

    (tightened(old, new), needs)
}

/// Sell triggers that always sell when the `old` ones would.
fn safer_sells(from: &Rules, to: &Rules, old: [Option<i64>; 3], new: [Option<i64>; 3]) -> Triggers<3> {
    let never = from.sell_triggers() == 0;
    let enough = to.sell_triggers() > 0 && from.sells_at() - only_in(&old, &new) >= to.sells_at();
    if never || (stricter(&old, &new) && enough) {
        return (new, to.sell_needs);
    }
    if from.sell_needs.or(to.sell_needs).is_none() {
        return (std::array::from_fn(|at| old[at].max(new[at])), None);
    }
    let same = only_in(&old, &new) + only_in(&new, &old) == 0;
    let needs = if same && to.sells_at() < from.sells_at() {
        to.sell_needs
    } else {
        from.sell_needs
    };

    (tightened(old, new), needs)
}
