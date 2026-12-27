use laravel::db;
use laravel::model::{model, update};
use serde::Serialize;

use super::{Strategy, Watch};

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

    /// Sells this percent below the average.
    #[validate(between(0, 50), label = "distance below the average")]
    pub below_average: Option<i64>,
    /// Sells this percent below the highest price since buying.
    #[validate(between(1, 50), label = "fall from its best price")]
    pub trail: Option<i64>,
    /// Sells this percent above what it paid.
    #[validate(between(1, 200), label = "gain")]
    pub take_profit: Option<i64>,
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
            None => Ok(Rules::cautious(Watch::current().await?.currency)),
        }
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
    /// first switched on, which needs a code.
    pub fn delays(&self, settled: &Rules, new: &Rules) -> bool {
        self.started_at.is_some() && settled.is_riskier_as(new)
    }

    /// When a change starts, if one at least as risky is waiting already. That one has had its code.
    pub fn already_waiting(&self, new: &Rules) -> Option<i64> {
        self.waiting()
            .filter(|(waiting, _)| !waiting.is_riskier_as(new))
            .map(|(_, at)| at)
    }
}

impl Rules {
    /// What the page starts with. Small amounts, and nothing here has been shown to make money.
    pub fn cautious(currency: String) -> Rules {
        Rules {
            currency,
            coins: vec!["XBT".into()],
            most_in_coins: 60,
            most_in_one: 30,
            biggest_buy: 10,
            most_a_day: 20,
            stop_loss: 8,
            max_loss: 20,
            average_days: 50,
            above_average: Some(1),
            calm: Some(15),
            dip: None,
            greed: Some(75),
            wait_hours: 24,
            second_look: true,
            below_average: Some(1),
            trail: None,
            take_profit: None,
        }
    }

    /// These rules with every change in `new` that makes them safer: buying less, or selling sooner.
    pub fn with_safer_parts_of(&self, new: &Rules) -> Rules {
        // A signal that is off stops nothing, so any level is safer.
        let lower = |one: Option<i64>, two: Option<i64>| one.into_iter().chain(two).min();
        let higher = |one: Option<i64>, two: Option<i64>| one.max(two);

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
            above_average: higher(self.above_average, new.above_average),
            calm: lower(self.calm, new.calm),
            dip: higher(self.dip, new.dip),
            greed: lower(self.greed, new.greed),
            wait_hours: self.wait_hours.max(new.wait_hours),
            second_look: self.second_look || new.second_look,
            below_average: lower(self.below_average, new.below_average),
            trail: lower(self.trail, new.trail),
            take_profit: lower(self.take_profit, new.take_profit),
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
