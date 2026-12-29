//! Gets past prices ready and tries settings on them. Real money, practice bots and the Strategies page all come here,
//! so the same settings always get the same answer.

use std::collections::HashMap;
use std::sync::Arc;

use laravel::{db, task};

use super::past::{self, Chances, Market, Past};
use super::plan::Coin;
use super::verdict::{self, Verdict};
use super::{history, pilot};
use crate::ai::watcher;
use crate::models::Rules;

#[derive(Clone)]
pub struct Bench(Arc<Prices>);

struct Prices {
    markets: Vec<Market>,
    moods: HashMap<i64, i64>,
    start: i64,
    cap: Option<i64>,
    fee_bps: i64,
}

impl Bench {
    /// `coins` in the order they are chosen, and `start` in scaled pounds.
    pub async fn new(coins: Vec<Coin>, moods: bool, start: i64, cap: Option<i64>) -> laravel::Result<Bench> {
        let mut markets = Vec::new();
        for coin in coins {
            markets.push(Market {
                daily: history::daily(&coin.pair).await?,
                hourly: history::hourly(&coin.pair).await?,
                coin,
            });
        }
        let moods = if moods {
            watcher::past_sentiment().await?.into_iter().collect()
        } else {
            HashMap::new()
        };

        Ok(Bench(Arc::new(Prices {
            markets,
            moods,
            start,
            cap,
            fee_bps: pilot::settings()?.fee_bps,
        })))
    }

    /// What they would have done. `None` without enough prices.
    pub async fn replay(&self, rules: &Rules) -> laravel::Result<Option<Past>> {
        count(rules).await?;
        let (Bench(prices), rules) = (self.clone(), rules.clone());

        task::spawn_blocking(move || {
            past::run(
                &rules,
                &prices.markets,
                &prices.moods,
                prices.start,
                prices.cap,
                prices.fee_bps,
            )
        })
        .await?
    }

    /// How often they could have bought. `None` without enough prices.
    pub async fn chances(&self, rules: &Rules) -> laravel::Result<Option<Chances>> {
        let (Bench(prices), rules) = (self.clone(), rules.clone());

        task::spawn_blocking(move || past::chances(&rules, &prices.markets, &prices.moods, prices.fee_bps)).await?
    }

    /// What they would have done, and how far to believe it. Takes a few seconds.
    pub async fn judge(&self, rules: &Rules) -> laravel::Result<Option<Verdict>> {
        let tries = count(rules).await?;
        let (Bench(prices), rules) = (self.clone(), rules.clone());

        task::spawn_blocking(move || {
            verdict::judge(
                &rules,
                &prices.markets,
                &prices.moods,
                prices.start,
                prices.cap,
                prices.fee_bps,
                tries,
            )
        })
        .await?
    }
}

/// How many different settings have been tried, these included. Only when to trade and what with: a different amount
/// is not another try.
async fn count(rules: &Rules) -> laravel::Result<i64> {
    let settings = serde_json::to_string(&(rules.signals(), &rules.coins, &rules.currency))?;
    db::query!("INSERT OR IGNORE INTO trials (settings) VALUES ({settings})")
        .insert()
        .await?;

    Ok(db::query!("SELECT COUNT(*) FROM trials")
        .scalar::<i64>()
        .await?
        .unwrap_or(1))
}
