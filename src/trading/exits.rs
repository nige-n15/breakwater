//! Stop-losses and take-profits with real money, on coins the person already holds. They ask the assistant for one
//! and press Yes. It then waits at Kraken, which sells even while this server is down.
//!
//! Every one is saved before it is sent. If its result is unclear it is looked up, never sent again.

use std::collections::HashMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{Error, cache, db, str, task};

use super::account::scaled;
use super::broker::{self, Found, Instruction, Leg, Placed};
use super::markets::{CURRENCIES, money};
use super::portfolio::{self, Account, Pair};
use super::{guards, kraken, live, pilot, trader};
use crate::ai::ideas::{self, away, coins};
use crate::models::{Exit, Fund, Position};

/// Seconds after which one Kraken doesn't list was never placed. Kraken refuses it after 30.
const LOST_AFTER: i64 = 240;

/// What the assistant was asked for, in its own words, so nothing here is trusted yet.
#[derive(Clone, Debug)]
pub struct Wish {
    pub coin: String,
    pub currency: String,
    pub amount: String,
    pub stop_loss_price: Option<String>,
    pub take_profit_price: Option<String>,
}

/// Exactly what a Yes would send, checked against the account and the price now.
pub struct Offer {
    pair: Pair,
    name: String,
    volume: i64,
    stop: Option<i64>,
    take: Option<i64>,
    price_now: i64,
    /// How much of the coin no order has a hold on, whoever it belongs to.
    free: i64,
}

/// What one has sold since automatic trading last allowed for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    exit: i64,
    pub coin: String,
    pub new: i64,
    all: i64,
}

/// A reason to give the person, rather than something going wrong here.
fn no(why: impl Into<String>) -> Error {
    laravel::abort_with(422, why.into())
}

/// What to tell the person when one can't be placed.
pub fn reason(error: Error) -> String {
    if error.status().is_client_error() {
        return error.to_string();
    }
    laravel::report(error);

    "Kraken couldn't be reached just now, so nothing was placed. Try again in a few minutes.".into()
}

/// Works out the order, or says why it can't be placed. Never trades.
pub async fn offer(wish: &Wish) -> laravel::Result<Offer> {
    if live::is_busy().await? {
        return Err(no(
            "The real-money fund is running, and this could confuse it. The fund has to be stopped first.",
        ));
    }
    if let Some(last) = in_flight().await?
        && look_up(last).await?.state == "sent"
    {
        return Err(no(
            "Kraken hasn't said yet what happened to the last stop-loss or take-profit. They should look on Kraken, \
             then try again in a few minutes.",
        ));
    }
    let (coin, currency) = (portfolio::code(&wish.coin), portfolio::code(&wish.currency));
    let name = portfolio::friendly(&coin);
    let names = portfolio::names().await?;
    let pair = names
        .market(&coin, &currency)
        .filter(|pair| pair.open)
        .ok_or_else(|| no(format!("Kraken has no open market for {name} in {currency}.")))?
        .clone();
    let smallest = 10_i64.pow(8 - pair.lot_decimals);
    let volume = number(&wish.amount, "amount")? / smallest * smallest;
    let stop = price(wish.stop_loss_price.as_deref(), pair.tick)?;
    let take = price(wish.take_profit_price.as_deref(), pair.tick)?;
    if stop.is_none() && take.is_none() {
        return Err(no("There is no price. Ask what price should set it off."));
    }

    let account = trader::account().await?;
    can_place().await?;
    let free = trader::free(&account, &coin);
    let theirs = theirs(&coin, free).await?;
    if volume > theirs {
        return Err(no(not_enough(&account, &coin, &name, free, theirs, pair.decimals)));
    }
    let lowest = stop.into_iter().chain(take).min().unwrap_or_default();
    if volume == 0 || volume < pair.min_amount || times(volume, lowest) < pair.min_cost {
        return Err(no(format!(
            "That is less than Kraken accepts. The smallest order is {} {name}, worth at least {}.",
            coins(pair.min_amount),
            written(pair.min_cost, &currency, 2)
        )));
    }

    // The last trade sets it off, but it sells at what someone offers. It must be the right side of both.
    let (last, bid) = kraken::last_and_bid(&pair.key).await?;
    let now = written(last, &currency, pair.decimals);
    if stop.is_some_and(|stop| stop >= last.min(bid)) {
        return Err(no(format!(
            "A stop-loss has to be below the price now, which is {now}. This one would sell straight away."
        )));
    }
    if take.is_some_and(|take| take <= last.max(bid)) {
        return Err(no(format!(
            "A take-profit has to be above the price now, which is {now}. This one would sell straight away."
        )));
    }

    Ok(Offer {
        pair,
        name,
        volume,
        stop,
        take,
        price_now: last,
        free,
    })
}

/// Places it, once a person has said Yes. `call` is the request they said Yes to, and it never sends a second
/// order: asked again, this only looks up the first.
pub async fn place(user: u64, call: &str, wish: &Wish) -> laravel::Result<Exit> {
    if let Some(exit) = find(user, call).await? {
        return Ok(wait_for(exit).await);
    }
    let offer = offer(wish).await.map_err(|error| no(reason(error)))?;
    let sent_at = now();
    let exit = db::transaction_with_attempts(3, async |_| {
        trader::lock().await?;
        if find(user, call).await?.is_some() || in_flight().await?.is_some() {
            return Err(no(
                "Another one is being sent just now. Look at the orders before trying again.",
            ));
        }
        if theirs(&offer.pair.base, offer.free).await? < offer.volume {
            return Err(no(
                "Automatic trading has just used some of these coins. Nothing was placed.",
            ));
        }

        create!(Exit {
            user_id: user,
            call_id: call,
            coin: offer.pair.base.clone(),
            currency: offer.pair.quote.clone(),
            volume: offer.volume,
            stop_id: offer.stop.map(|_| str::uuid().to_string()),
            stop_price: offer.stop,
            take_id: offer.take.map(|_| str::uuid().to_string()),
            take_price: offer.take,
            state: "sent",
            sold: 0,
            counted: 0,
            sent_at: sent_at,
        })
        .await
    })
    .await?;

    let request = broker::Exit {
        pair: offer.pair.key,
        volume: exit.volume,
        legs: legs(&exit),
        sent_at,
    };
    if let Placed::Refused(why) = broker::place(Instruction::AtPrice(&request)).await? {
        let mut exit = exit;
        update!(exit { state: "refused" }).await?;
        return Err(no(format!(
            "Kraken refused it, so nothing was placed. Its reason: {why}"
        )));
    }
    let exit = wait_for(exit).await;
    // So the page and the next question see it, and its coins as tied up.
    if let Err(error) = portfolio::newest().await {
        tracing::warn!(%error, "The account wasn't read again after an order");
    }

    Ok(exit)
}

/// Whether a Yes to this request has already been acted on.
pub async fn was_sent(user: u64, call: &str) -> laravel::Result<bool> {
    Ok(find(user, call).await?.is_some())
}

/// Whether one may still sell, after asking Kraken.
pub async fn any_waiting() -> laravel::Result<bool> {
    refresh().await?;

    Exit::query().filter(unfinished()).exists().await
}

/// What has sold since automatic trading last allowed for it, after asking Kraken.
pub(super) async fn new_sales() -> laravel::Result<Vec<Sale>> {
    refresh().await?;
    let exits = Exit::query().order_by(Exit::id).get().await?;

    Ok(exits
        .into_iter()
        .filter(|exit| exit.sold > exit.counted)
        .map(|exit| Sale {
            exit: exit.id,
            coin: exit.coin,
            new: exit.sold - exit.counted,
            all: exit.sold,
        })
        .collect())
}

/// Automatic trading has allowed for these.
pub(super) async fn count(sales: &[Sale]) -> laravel::Result<()> {
    for sale in sales {
        let mut exit = Exit::find_or_fail(sale.exit).await?;
        update!(exit { counted: sale.all }).await?;
    }

    Ok(())
}

impl Offer {
    /// The card a person says Yes to.
    pub fn words(&self) -> String {
        let (name, pair) = (&self.name, &self.pair);
        let amount = coins(self.volume);
        let now = written(self.price_now, &pair.quote, pair.decimals);
        let fee_bps = pilot::settings().map_or(0, |settings| settings.fee_bps);
        let part = |price: i64, moves: &str, less: &str| {
            let worth = times(self.volume, price);
            format!(
                "If it {moves} to {}, {}, Kraken sells at once for the best price it can get. You would get about {} \
                 after fees, {less}. ",
                written(price, &pair.quote, pair.decimals),
                away(price, self.price_now),
                written(worth - worth / 10_000 * fee_bps, &pair.quote, 2),
            )
        };
        let what = match (self.stop, self.take) {
            (Some(_), Some(_)) => format!("a stop-loss and a take-profit on the same {amount} {name}"),
            (Some(_), None) => format!("a stop-loss on {amount} {name}"),
            _ => format!("a take-profit on {amount} {name}"),
        };
        let falls = self.stop.map(|price| part(price, "falls", "or less in a fast fall"));
        let rises = self.take.map(|price| part(price, "rises", "or a little less"));
        let both = falls.is_some() && rises.is_some();
        let only_one = if both {
            "Only one of them can sell. When it does, or if you cancel one, Kraken cancels the other. "
        } else {
            ""
        };

        format!(
            "Put {what}. The price is {now} now. {}{}{only_one}Nothing is sold until then. It waits on Kraken, and \
             these coins are tied up until it sells or you cancel it there.",
            falls.unwrap_or_default(),
            rises.unwrap_or_default(),
        )
    }
}

/// How much of a coin's free amount is the person's own. Automatic trading and the fund look after the rest.
async fn theirs(coin: &str, free: i64) -> laravel::Result<i64> {
    if live::is_busy().await? {
        return Err(no("The real-money fund has just started, so nothing was placed."));
    }
    if trader::in_flight().await?.is_some_and(|order| order.coin == coin) {
        return Err(no(
            "Automatic trading is in the middle of an order for this coin. Try again in a few minutes.",
        ));
    }
    let bought: i64 = Position::query()
        .filter(Position::coin.eq(coin))
        .get()
        .await?
        .iter()
        .map(|one| one.units)
        .sum();
    // Those with a stop-loss of their own on Kraken aren't in the free amount.
    let bought = (bought - guards::tied_up(coin).await?).max(0);
    // A few pence too small for the fund to sell.
    let fund = Fund::find(1)
        .await?
        .filter(|_| coin == "XBT")
        .map_or(0, |fund| fund.units);

    Ok((free - bought - fund).max(0))
}

/// Why there isn't enough of the coin, and what is in the way.
fn not_enough(account: &Account, coin: &str, name: &str, free: i64, theirs: i64, decimals: u32) -> String {
    let Some(asset) = account.assets.iter().find(|asset| asset.code == coin) else {
        return format!("There is no {name} in the Kraken account.");
    };
    let mut why = format!(
        "Only {} of the {} {name} in the account can be used for this.",
        coins(theirs),
        coins(asset.amount)
    );
    if asset.in_orders > 0 {
        let orders: Vec<String> = account
            .orders
            .iter()
            .filter(|order| order.code == coin && order.side == "sell")
            .map(|order| ideas::describe(order, decimals))
            .collect();
        why += &format!(
            " {} is tied up in orders already waiting on Kraken",
            coins(asset.in_orders)
        );
        if !orders.is_empty() {
            why += &format!(": {}", orders.join(", and "));
        }
        why += ". The same coins can't be in two orders, unless a stop-loss and a take-profit are placed together. To \
                use them for this instead, that order has to be cancelled on Kraken first. If it is a stop-loss, \
                nothing protects those coins until the new one is placed.";
    }
    if asset.locked > 0 {
        why += &format!(" {} is staked or on hold.", coins(asset.locked));
    }
    if free > theirs {
        why += &format!(" Automatic trading is looking after {}.", coins(free - theirs));
    }

    why
}

/// Whether the key in use may place orders. The answer is kept for a few minutes.
async fn can_place() -> laravel::Result<()> {
    let key = format!("kraken:trade-key:{}", broker::key_name().unwrap_or_default());
    let checked = cache::remember(&key, 10.minutes(), async || {
        broker::check_key().await?;
        Ok(true)
    });

    checked.await.map(|_| ()).map_err(|error| {
        no(format!(
            "This website's Kraken key can't be used to place orders just now. {error}. The key needs Kraken's \"Create \
             & modify orders\" permission, and must be locked to this server's address."
        ))
    })
}

fn legs(exit: &Exit) -> Vec<Leg> {
    [
        ("stop-loss", &exit.stop_id, exit.stop_price),
        ("take-profit", &exit.take_id, exit.take_price),
    ]
    .into_iter()
    .filter_map(|(kind, id, price)| {
        Some(Leg {
            client_id: id.clone()?,
            kind,
            price: price?,
        })
    })
    .collect()
}

/// Kraken can take a moment to list an order it has just taken.
async fn wait_for(exit: Exit) -> Exit {
    for seconds in [0, 1, 2] {
        task::sleep(seconds.seconds()).await;
        match look_up(exit.clone()).await {
            Ok(exit) if exit.state != "sent" => return exit,
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "A new order couldn't be looked up"),
        }
    }

    exit
}

async fn look_up(mut exit: Exit) -> laravel::Result<Exit> {
    if ["sent", "waiting"].contains(&&*exit.state) {
        let found = broker::find_all(&exit.client_ids()).await?;
        record(&mut exit, &found).await?;
    }

    Ok(exit)
}

async fn refresh() -> laravel::Result<()> {
    let mut exits = Exit::query().filter(unfinished()).get().await?;
    if exits.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = exits.iter().flat_map(Exit::client_ids).collect();
    let found = broker::find_all(&ids).await?;
    for exit in &mut exits {
        record(exit, &found).await?;
    }

    Ok(())
}

/// Saves what Kraken says about each half of one.
async fn record(exit: &mut Exit, found: &HashMap<String, Found>) -> laravel::Result<()> {
    let halves: Vec<Found> = exit
        .client_ids()
        .into_iter()
        .map(|id| found.get(id).copied().unwrap_or(Found::Missing))
        .collect();
    let sold: i64 = halves
        .iter()
        .map(|half| match half {
            Found::Working(sold) => *sold,
            Found::Done(done) => done.filled,
            Found::Missing => 0,
        })
        .sum();
    let new = exit.state == "sent";
    let missing = halves.iter().filter(|half| **half == Found::Missing).count();
    let state = if new && missing > 0 && now() - exit.sent_at < LOST_AFTER {
        "sent"
    } else if new && missing == halves.len() {
        "not_placed"
    } else if halves.iter().any(|half| matches!(half, Found::Working(_))) {
        "waiting"
    } else {
        // Kraken forgets old orders that never traded, so a missing one is finished too.
        "done"
    };
    let sold = sold.max(exit.sold);
    update!(exit {
        state: state,
        sold: sold
    })
    .await
}

fn unfinished() -> db::Condition {
    Exit::state.eq("sent") | Exit::state.eq("waiting")
}

async fn find(user: u64, call: &str) -> laravel::Result<Option<Exit>> {
    Exit::query()
        .filter(Exit::user_id.eq(user) & Exit::call_id.eq(call))
        .first()
        .await
}

async fn in_flight() -> laravel::Result<Option<Exit>> {
    Exit::query().filter(Exit::state.eq("sent")).first().await
}

/// A plain number. "45,000" or "all of it" is sent back to be asked again, never guessed at.
fn number(text: &str, what: &str) -> laravel::Result<i64> {
    kraken::amount(text)
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| no(format!("The {what} must be a plain number, such as 0.0015 or 45000.")))
}

/// The nearest price Kraken takes for this market.
fn price(text: Option<&str>, tick: i64) -> laravel::Result<Option<i64>> {
    text.map(|text| Ok((number(text, "price")? + tick / 2) / tick * tick))
        .transpose()
}

fn times(amount: i64, price: i64) -> i64 {
    scaled(i128::from(amount) * i128::from(price))
}

/// Money in the market's own currency, which may itself be a coin.
fn written(amount: i64, currency: &str, decimals: u32) -> String {
    if CURRENCIES.contains(&currency) {
        money(amount, currency, decimals)
    } else {
        format!("{} {}", coins(amount), portfolio::friendly(currency))
    }
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
