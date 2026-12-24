//! Checks the assistant's ideas against the real account and says what each would do.
//! The assistant supplies the parts and the reasons. Every figure on the card is worked out here.

use laravel::ai::Schema;
use serde::{Deserialize, Serialize};

use crate::models::Idea;
use crate::trading::account::scaled;
use crate::trading::markets::Quote;
use crate::trading::portfolio::{self, Account, Names, OpenOrder};
use crate::trading::{SCALE, kraken, pilot};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Schema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Place a new order.
    Open,
    /// Move a waiting order to a new price.
    Change,
    /// Cancel a waiting order.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Schema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Schema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Trade at this price or better.
    Limit,
    /// Sell if the price falls to this.
    StopLoss,
    /// Sell if the price rises to this.
    TakeProfit,
}

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Proposal {
    pub action: Action,
    /// The waiting order's ID. Only to change or cancel one.
    pub order_id: Option<String>,
    /// The coin's code. Only for a new order.
    pub coin: Option<String>,
    /// Only for a new order.
    pub side: Option<Side>,
    /// Only for a new order. A buy must be a limit order.
    pub kind: Option<Kind>,
    /// How much of the coin, such as 0.0015. Only for a new order.
    pub amount: Option<String>,
    /// The price of a new order, or the new price of a changed one.
    pub price: Option<String>,
    #[validate(min_length = 1, max_length = 400)]
    pub why: String,
    #[validate(min_length = 1, max_length = 400)]
    pub risk: String,
}

/// The idea in plain words, or why it can't be done.
pub fn check(
    idea: &Proposal,
    account: &Account,
    quotes: &[Quote],
    names: &Names,
    currency: &str,
) -> Result<Idea, &'static str> {
    let price = match &idea.price {
        Some(price) => Some(
            kraken::amount(price)
                .ok()
                .filter(|price| *price > 0)
                .ok_or("the price isn't a number")?,
        ),
        None => None,
    };
    let (coin, title, detail) = match idea.action {
        Action::Open => open(idea, price, account, quotes, names, currency)?,
        Action::Change => change(waiting(idea, account)?, price.ok_or("there is no new price")?, names)?,
        Action::Cancel => cancel(waiting(idea, account)?, names),
    };

    Ok(Idea {
        coin,
        title,
        detail,
        why: idea.why.clone(),
        risk: idea.risk.clone(),
    })
}

fn waiting<'a>(idea: &Proposal, account: &'a Account) -> Result<&'a OpenOrder, &'static str> {
    account
        .orders
        .iter()
        .find(|order| Some(&order.id) == idea.order_id.as_ref())
        .ok_or("no such order is waiting")
}

type Card = (String, String, String);

fn open(
    idea: &Proposal,
    price: Option<i64>,
    account: &Account,
    quotes: &[Quote],
    names: &Names,
    currency: &str,
) -> Result<Card, &'static str> {
    let code = portfolio::code(idea.coin.as_deref().ok_or("there is no coin")?);
    let quote = quotes
        .iter()
        .find(|quote| quote.code == code)
        .ok_or("the coin wasn't in the figures")?;
    let pair = names
        .market(&code, currency)
        .filter(|pair| pair.open)
        .ok_or("the coin can't be traded in this currency")?;
    let now = quote
        .price
        .map(|price| (price * SCALE as f64) as i64)
        .ok_or("the coin has no price")?;
    let price = price.ok_or("there is no price")?;
    let (side, kind) = (idea.side.ok_or("no side")?, idea.kind.ok_or("no kind")?);
    let amount = idea
        .amount
        .as_deref()
        .and_then(|amount| kraken::amount(amount).ok())
        .filter(|amount| *amount > 0)
        .ok_or("the amount isn't a number")?;
    let kind_name = match kind {
        Kind::Limit => "limit",
        Kind::StopLoss => "stop-loss",
        Kind::TakeProfit => "take-profit",
    };
    right_side(kind_name, side == Side::Buy, price, now)?;

    let worth = scaled(i128::from(amount) * i128::from(price));
    if amount < pair.min_amount || worth < pair.min_cost {
        return Err("it is smaller than Kraken accepts");
    }
    let fee = worth / 10_000 * pilot::settings().map_err(|_| "the fee isn't known")?.fee_bps;
    let holding = |code: &str| account.assets.iter().find(|asset| asset.code == code);
    let free = holding(if side == Side::Buy { currency } else { &code })
        .map_or(0, |asset| asset.amount - asset.in_orders - asset.locked);
    let (name, size) = (&quote.name, coins(amount));
    let at = money(price, currency, pair.decimals);
    let away = away(price, now);

    let (title, detail) = match side {
        Side::Buy => {
            if worth + fee > free {
                return Err("there isn't enough free cash");
            }
            (
                format!("Buy {name} at a lower price"),
                format!(
                    "Buy {size} {name} at {at} or less, {away}. With about {} in fees, it would use {} of the {} \
                     you have free.",
                    money(fee, currency, 2),
                    money(worth + fee, currency, 2),
                    money(free, currency, 2),
                ),
            )
        }
        Side::Sell => {
            if amount > free {
                return Err("there isn't that much of the coin free to sell");
            }
            let after = money(worth - fee, currency, 2);
            match kind {
                Kind::StopLoss => (
                    format!("Add a stop-loss on {name}"),
                    format!(
                        "Sell {size} {name} if the price falls to {at}, {away}. You would get about {after} after \
                         fees, or less in a fast fall."
                    ),
                ),
                Kind::TakeProfit => (
                    format!("Add a take-profit on {name}"),
                    format!(
                        "Sell {size} {name} if the price rises to {at}, {away}. You would get about {after} after \
                         fees."
                    ),
                ),
                Kind::Limit => (
                    format!("Sell {name} at a higher price"),
                    format!("Sell {size} {name} at {at} or more, {away}. You would get about {after} after fees."),
                ),
            }
        }
    };

    Ok((code, title, detail))
}

fn change(order: &OpenOrder, price: i64, names: &Names) -> Result<Card, &'static str> {
    let (Some(before), Some(now)) = (order.price, order.now) else {
        return Err("the order has no single price to change");
    };
    let buying = order.side == "buy";
    right_side(&order.kind, buying, price, now)?;
    if price == before {
        return Err("the price is already that");
    }
    // This would let a loss grow, which is what a stop-loss is there to prevent.
    if order.kind == "stop-loss" && !buying && price < before {
        return Err("a stop-loss may not be lowered");
    }
    let decimals = decimals(order, names);

    Ok((
        order.code.clone(),
        format!("Move the {} on {}", called(order), order.name),
        format!(
            "Change the price from {} to {}, {}. The order is to {}.",
            money(before, &order.quote, decimals),
            money(price, &order.quote, decimals),
            away(price, now),
            describe(order, decimals),
        ),
    ))
}

fn cancel(order: &OpenOrder, names: &Names) -> Card {
    let protects = order.side != "buy" && order.kind.starts_with("stop-loss") || order.kind.starts_with("trailing");
    let after = if protects {
        format!(" That {} would then have no stop-loss from this order.", order.name)
    } else {
        String::new()
    };

    (
        order.code.clone(),
        format!("Cancel the {} on {}", called(order), order.name),
        format!(
            "Cancel the order to {}.{after}",
            describe(order, decimals(order, names))
        ),
    )
}

/// An order on the wrong side of the price would trade at once, or be refused.
fn right_side(kind: &str, buying: bool, price: i64, now: i64) -> Result<(), &'static str> {
    if price < now / 2 || price > now.saturating_mul(2) {
        return Err("the price is too far from the market");
    }
    let below = match (kind, buying) {
        ("limit", true) | ("stop-loss", false) => true,
        ("limit" | "take-profit", false) => false,
        _ => return Err("that kind of order isn't suggested"),
    };
    if below == (price < now) && price != now {
        Ok(())
    } else {
        Err("the price is on the wrong side of the market")
    }
}

fn decimals(order: &OpenOrder, names: &Names) -> u32 {
    names.market(&order.code, &order.quote).map_or(2, |pair| pair.decimals)
}

fn called(order: &OpenOrder) -> &'static str {
    match order.kind.as_str() {
        kind if kind.starts_with("stop-loss") => "stop-loss",
        kind if kind.starts_with("take-profit") => "take-profit",
        kind if kind.starts_with("trailing") => "trailing stop",
        _ => "waiting order",
    }
}

fn describe(order: &OpenOrder, decimals: u32) -> String {
    let buying = order.side == "buy";
    let what = format!(
        "{} {} {}",
        if buying { "buy" } else { "sell" },
        coins(order.amount - order.filled),
        order.name
    );
    let Some(price) = order.price.map(|price| money(price, &order.quote, decimals)) else {
        return what;
    };
    match (order.kind.as_str(), buying) {
        ("limit", true) => format!("{what} at {price} or less"),
        ("limit", false) => format!("{what} at {price} or more"),
        ("stop-loss" | "stop-loss-limit", false) | ("take-profit" | "take-profit-limit", true) => {
            format!("{what} if the price falls to {price}")
        }
        ("stop-loss" | "stop-loss-limit", true) | ("take-profit" | "take-profit-limit", false) => {
            format!("{what} if the price rises to {price}")
        }
        _ => what,
    }
}

fn away(price: i64, now: i64) -> String {
    let percent = (price as f64 / now as f64 - 1.0) * 100.0;

    format!(
        "{:.1}% {} the price now",
        percent.abs(),
        if percent < 0.0 { "below" } else { "above" }
    )
}

/// Drops the zeros at the end: 0.0015, not 0.00150000.
fn coins(amount: i64) -> String {
    let text = format!("{}.{:08}", amount / SCALE, amount % SCALE);

    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn money(amount: i64, currency: &str, decimals: u32) -> String {
    // Never fewer than pennies, and never more than the eight places kept.
    let decimals = decimals.clamp(2, 8) as usize;
    let text = format!("{:.decimals$}", amount as f64 / SCALE as f64);
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let symbol = match currency {
        "GBP" => "£",
        "USD" => "US$",
        "EUR" => "€",
        _ => "",
    };

    format!("{symbol}{grouped}.{fraction}")
}
