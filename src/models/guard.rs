use laravel::db;
use laravel::model::model;

/// A stop-loss waiting on Kraken for coins automatic trading bought, with a take-profit beside it if the settings
/// have one. Saved before it is sent.
///
/// `state` is `sent` until Kraken confirms it, `waiting` until it sells or is cancelled, and then `done`. It is
/// `refused` or `not_placed` if Kraken never took it.
#[model]
pub struct Guard {
    pub id: i64,
    /// The bot that bought the coins.
    pub trader_id: i64,
    pub coin: String,
    pub currency: String,
    pub volume: i64,
    pub stop_id: String,
    pub stop_price: i64,
    pub take_id: Option<String>,
    pub take_price: Option<i64>,
    pub state: String,
    /// False once this website has decided to cancel it. If it goes while this is true, a person cancelled it.
    pub wanted: bool,
    pub sent_at: i64,
}

impl Guard {
    /// Kraken may still sell with it.
    pub fn unfinished() -> db::Condition {
        Guard::state.eq("sent") | Guard::state.eq("waiting")
    }

    pub async fn of(coin: &str) -> laravel::Result<Option<Guard>> {
        Guard::query()
            .filter(Guard::coin.eq(coin) & Guard::unfinished())
            .first()
            .await
    }

    pub fn client_ids(&self) -> Vec<&str> {
        [Some(&*self.stop_id), self.take_id.as_deref()]
            .into_iter()
            .flatten()
            .collect()
    }
}
