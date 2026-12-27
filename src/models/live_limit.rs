use laravel::model::{model, update};

use super::Trader;
use crate::trading::DAY;

/// The most every live bot together may lose before all of them stop buying. One row. It counts bots that have been
/// deleted too, so deleting one never makes a loss disappear.
#[model]
pub struct LiveLimit {
    pub id: i64,
    /// Whole pounds. `None` until there is a second bot, because one alone has its own limit.
    pub max_loss: Option<i64>,
    /// A higher one, waiting for `next_at`.
    pub next_max_loss: Option<i64>,
    pub next_at: Option<i64>,
    /// What all of them had made when it began counting.
    pub counted_from: i64,
    /// Every bot stopped buying because this was reached.
    pub lost_out: bool,
}

impl LiveLimit {
    pub async fn current() -> laravel::Result<LiveLimit> {
        LiveLimit::find_or_fail(1).await
    }

    /// Whole pounds, now.
    pub fn now(&self) -> Option<i64> {
        match (self.next_max_loss, self.next_at) {
            (Some(next), Some(at)) if at <= laravel::now().timestamp().as_second() => Some(next),
            _ => self.max_loss,
        }
    }

    /// A higher limit that hasn't started, and when it does.
    pub fn waiting(&self) -> Option<(i64, i64)> {
        let at = self.next_at.filter(|at| *at > laravel::now().timestamp().as_second())?;

        Some((self.next_max_loss?, at))
    }

    /// Whether changing to `new` needs a code. A higher one that is waiting has had its own.
    pub fn needs_code(&self, new: i64) -> bool {
        let agreed = self.waiting().map(|(waiting, _)| waiting).or(self.now());

        agreed.is_some_and(|agreed| new > agreed)
    }

    /// A lower limit starts at once, and a higher one the next day. Whoever calls this must have checked the code.
    pub async fn change(mut self, new: i64) -> laravel::Result<()> {
        let now = self.now();
        if now.is_none_or(|now| new <= now) {
            return update!(self {
                max_loss: Some(new),
                next_max_loss: None::<i64>,
                next_at: None::<i64>
            })
            .await;
        }
        let at = if self.needs_code(new) {
            None
        } else {
            self.waiting().map(|(_, at)| at)
        };
        let at = at.unwrap_or_else(|| laravel::now().timestamp().as_second() + DAY);

        update!(self {
            max_loss: now,
            next_max_loss: Some(new),
            next_at: Some(at)
        })
        .await
    }

    /// Pounds every bot there has ever been made or lost on closed trades.
    pub async fn made() -> laravel::Result<i64> {
        Ok(Trader::query().get().await?.iter().map(|one| one.made).sum())
    }
}
