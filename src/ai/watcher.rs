//! The assistant's regular comments on the markets and the account, with ideas for orders.
//!
//! It has no tools and nothing here can trade. It returns the parts of an idea, and `ideas.rs`
//! checks them and writes the words.

use laravel::ai::{self, Agent, ReasoningEffort, Schema};
use laravel::http::client;
use laravel::model::create;
use laravel::prelude::*;
use laravel::{Error, cache};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::assistant::{kraken_account, kraken_orders, looked_after, time};
use super::ideas::{self, Proposal};
use crate::config::Ask;
use crate::models::{Briefing, Sentiment, Watch};
use crate::trading::markets::{self, Quote, STEADY};
use crate::trading::{SCALE, broker, kraken, market, portfolio};

/// Seconds between comments.
const EVERY: i64 = 600;
/// Comments stop this long after the last person closes the page, so nobody pays for unread ones.
const LOOKING: i64 = 180;
const KEEP_DAYS: i64 = 30;

const INSTRUCTIONS: &str = "\
You write the short market comment beside the chart on Breakwater, a small private website for looking after one \
Kraken account. Every ten minutes or so you are given fresh figures. The person reading may be in their late \
sixties and new to trading. The website exists to stop people losing money by trading on their emotions, so make \
things calmer and clearer, never more exciting.

The comment:
- `headline` is at most eight words, about whatever matters most to this person now. If little is going on, say \
that.
- `comment` is one or two short sentences, thirty words at most. The page beside it already shows every price, \
today's move, their orders, how far away each one is and what they have made or lost, so don't read those out. \
Say what they couldn't see at a glance, such as whether a move is unusual for that coin or whether an ordinary \
day could set off one of their orders. If there is nothing like that, one sentence saying so is enough.
- Write the way a sensible friend would in a text message: everyday words, no throat-clearing, no summing up. \
Say \"your order to sell at US$49.60\" rather than naming the kind of order.
- `mood` describes the last day across the watched coins. Use `jumpy` for large moves both ways.
- Use only the figures you are given, and as few as you can. Write money like £49.60 or US$49.60. Write plain \
text without Markdown.
- Describe what has happened. Never predict, hint at what comes next, or give a reason for a move, because you \
can't see the news. The fear and greed index is only a daily measure of other people's mood, not a signal.

Ideas:
- Most of the time the right number of ideas is none. Leave the list empty unless a careful friend would agree it \
is worth acting on today rather than waiting. A price having moved is not a reason by itself.
- Good reasons are about safety or tidiness: coins that are free to sell and have no stop-loss, a stop-loss closer \
than the coin's usual daily move that an ordinary day could set off, two orders that work against each other, or \
an old order so far from the price that it may have been forgotten.
- Never suggest buying because a price is rising or has fallen a lot, or to win back a loss. If you ever suggest \
buying, use a limit order at or below the price now and a small part of the free cash.
- Never suggest moving a stop-loss to a lower price, or anything with borrowed money.
- Don't change your mind from one comment to the next without a clear reason. Repeat an idea from your last comment \
only if it still matters, with the same price.
- Automatic trading looks after some coins by itself, with its own stop-loss. Never suggest an order for those, \
because it would tie them up.
- Coins tied up in waiting orders can't be used in a new order. Look at the amount that is free.
- `amount` is in the coin, and `price` is in the currency of that market. Write both as plain decimals.
- `why` is one short sentence giving the reason. `risk` is one short sentence on what could go wrong or what they \
would give up. Never say an order has been placed or changed, because only they can do that.";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Schema)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    Calm,
    Rising,
    Falling,
    Jumpy,
}

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Report {
    pub mood: Mood,
    #[validate(min_length = 1, max_length = 160)]
    pub headline: String,
    #[validate(min_length = 1, max_length = 1200)]
    pub comment: String,
    /// Usually empty.
    #[validate(max_items = 3)]
    pub ideas: Vec<Proposal>,
}

#[ai::agent(
    provider = "anthropic",
    model = "claude-opus-5-6",
    instructions = INSTRUCTIONS,
    output = Report,
    // Thinking counts towards this.
    max_tokens = 8_000,
    timeout = 2.minutes(),
    cache_instructions,
)]
pub struct Watcher;

/// Whether comments can be made at all.
pub fn is_set_up() -> bool {
    let key = laravel::config().section::<Ask>().key.clone();

    key.is_some_and(|key| !key.is_empty()) && broker::key_name().is_some()
}

pub async fn someone_is_looking() -> laravel::Result<()> {
    cache::put("desk:looking", &now(), LOOKING.seconds()).await?;

    Ok(())
}

/// Comments if it is time to and somebody is there to read it.
pub async fn tick() -> laravel::Result<()> {
    if !is_set_up() || cache::get::<i64>("desk:looking").await?.is_none() {
        return Ok(());
    }
    let lock = cache::lock("briefing", 5.minutes())?;
    lock.get(async || {
        let watch = Watch::current().await?;
        let last = Briefing::query().order_by(Briefing::id.desc()).first().await?;
        if !watch.commenting || last.is_some_and(|last| now() - last.time < EVERY) {
            return Ok(());
        }

        brief(&watch).await
    })
    .await?;

    Ok(())
}

async fn brief(watch: &Watch) -> laravel::Result<()> {
    let sentiment = sentiment()
        .await
        .inspect_err(|error| tracing::warn!(%error, "No fear and greed index"))
        .ok();
    let time = now();
    // A failure is saved too, so a fault can't be retried every minute at a cost each time.
    match report(watch, sentiment.as_ref()).await {
        Ok((report, ideas)) => {
            create!(Briefing {
                time: time,
                mood: serde_json::to_value(report.mood)?.as_str().map(str::to_owned),
                headline: report.headline,
                comment: report.comment,
                ideas: ideas,
                sentiment: sentiment,
                problem: None,
            })
            .await?;
        }
        Err(error) => {
            laravel::report(error);
            create!(Briefing {
                time: time,
                mood: None,
                headline: "",
                comment: "",
                ideas: Vec::new(),
                sentiment: sentiment,
                problem: Some("The assistant couldn't check the market this time. It tries again every ten minutes."),
            })
            .await?;
        }
    }
    Briefing::query()
        .filter(Briefing::time.lt(time - KEEP_DAYS * 86_400))
        .delete()
        .await?;

    Ok(())
}

async fn report(watch: &Watch, sentiment: Option<&Sentiment>) -> laravel::Result<(Report, Vec<crate::models::Idea>)> {
    let snapshot = portfolio::latest().await?.unwrap_or_default();
    let Some(account) = snapshot.account.filter(|account| now() - account.checked_at < 900) else {
        return Err(Error::msg(
            "The Kraken account can't be read, so there is nothing to comment on",
        ));
    };

    let mut coins = watch.coins.to_vec();
    let held = account
        .assets
        .iter()
        .filter(|asset| asset.value.is_some_and(|value| value >= SCALE))
        .map(|asset| &asset.code);
    for code in held.chain(account.orders.iter().map(|order| &order.code)) {
        if !coins.contains(code) && !STEADY.contains(&code.as_str()) {
            coins.push(code.clone());
        }
    }
    let quotes = markets::quotes(&coins, &watch.currency).await?;
    let names = portfolio::names().await?;
    let mut figures = Vec::new();
    for quote in quotes.iter().filter(|quote| quote.available) {
        if let Some(pair) = names.market(&quote.code, &watch.currency) {
            figures.push(coin(quote, &pair.key, watch.coins.contains(&quote.code)).await);
        }
    }
    let last = Briefing::query()
        .filter(Briefing::problem.is_null())
        .order_by(Briefing::id.desc())
        .first()
        .await?
        .filter(|last| now() - last.time < 86_400);

    let facts = json!({
        "time_now": time(now()),
        "currency_they_trade_in": watch.currency,
        "coins": figures,
        "their_account": kraken_account(&account),
        "looked_after_by_automatic_trading": looked_after().await?,
        "their_orders": kraken_orders(None, now() - 30 * 86_400, 10).await?,
        "fear_and_greed_index_from_0_to_100": sentiment,
        "your_last_comment": last.map(|last| json!({
            "minutes_ago": (now() - last.time) / 60,
            "headline": last.headline,
            "comment": last.comment,
            "ideas": last.ideas.iter().map(|idea| &idea.detail).collect::<Vec<_>>(),
        })),
    });
    let report = Watcher
        .prompt(format!("Here are the latest figures.\n\n{facts}"))
        .reasoning(ReasoningEffort::Medium)
        .await?
        .output;

    let ideas = report
        .ideas
        .iter()
        .filter_map(
            |idea| match ideas::check(idea, &account, &quotes, &names, &watch.currency) {
                Ok(idea) => Some(idea),
                Err(why) => {
                    tracing::warn!(why, ?idea, "Dropped an idea");
                    None
                }
            },
        )
        .collect();

    Ok((report, ideas))
}

/// What one coin has been doing. Either kind of history can be missing.
pub(super) async fn coin(quote: &Quote, key: &str, watched: bool) -> Value {
    let hours: Vec<f64> = markets::candles(key, 60)
        .await
        .inspect_err(|error| tracing::warn!(%error, "No hourly prices"))
        .unwrap_or_default()
        .iter()
        .map(|candle| candle.4)
        .collect();
    let since = |ago: usize| {
        let (now, before) = (quote.price?, *hours.get(hours.len().checked_sub(ago + 1)?)?);
        Some(((now / before - 1.0) * 10_000.0).round() / 100.0)
    };
    let closes: Vec<(i64, i64)> = kraken::history(key)
        .await
        .inspect_err(|error| tracing::warn!(%error, "No daily prices"))
        .unwrap_or_default()
        .iter()
        .map(|&(day, close, _)| (day, close))
        .collect();
    let past = market::analyse(&closes, 90);

    json!({
        "code": quote.code,
        "name": quote.name,
        "on_their_watch_list": watched,
        "price_now": quote.price,
        "highest_since_midnight_utc": quote.high,
        "lowest_since_midnight_utc": quote.low,
        "percent_change": {
            "1_hour": since(1), "4_hours": since(4), "24_hours": since(24),
            "7_days": past.as_ref().and_then(|past| past.percent_change_7_days),
            "30_days": past.as_ref().and_then(|past| past.percent_change_30_days),
        },
        "usual_daily_move_percent": past.as_ref().map(|past| past.usual_daily_move_percent),
        "highest_daily_finish_in_90_days": past.as_ref().map(|past| &past.period_highest_finish),
        "lowest_daily_finish_in_90_days": past.as_ref().map(|past| &past.period_lowest_finish),
    })
}

/// Changes once a day. The page credits alternative.me beside it, as its terms ask.
pub(crate) async fn sentiment() -> laravel::Result<Sentiment> {
    cache::remember("fear-and-greed", 1.hour(), async || {
        let body: Value = client::get("https://api.alternative.me/fng/")
            .timeout(5.seconds())
            .ensure_successful()
            .await?
            .json()?;
        let today = &body["data"][0];
        let value = today["value"].as_str().and_then(|value| value.parse().ok());

        match (value, today["value_classification"].as_str()) {
            (Some(value @ 0..=100), Some(label)) if label.len() <= 40 => Ok(Sentiment {
                value,
                label: label.to_owned(),
            }),
            _ => Err(Error::msg("The fear and greed index could not be read")),
        }
    })
    .await
}

/// The same index for every past day, as (day start, value).
pub(crate) async fn past_sentiment() -> laravel::Result<Vec<(i64, i64)>> {
    cache::remember("fear-and-greed:past", 6.hours(), async || {
        let body: Value = client::get("https://api.alternative.me/fng/?limit=0")
            .timeout(10.seconds())
            .ensure_successful()
            .await?
            .json()?;
        let number = |value: &Value| value.as_str().and_then(|value| value.parse::<i64>().ok());

        body["data"]
            .as_array()
            .map(|days| {
                days.iter()
                    .filter_map(|day| Some((number(&day["timestamp"])?, number(&day["value"])?)))
                    .collect()
            })
            .ok_or_else(|| Error::msg("The past fear and greed index could not be read"))
    })
    .await
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
