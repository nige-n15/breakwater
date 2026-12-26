use laravel::model::model;

/// A stop-loss, a take-profit or a pair of them, on coins the person already had. Saved before it is sent.
///
/// `state` is `sent` until Kraken confirms it, `waiting` until it sells or is cancelled, and then `done`. It is
/// `refused` or `not_placed` if Kraken never took it.
#[model]
pub struct Exit {
    pub id: i64,
    pub user_id: u64,
    /// The assistant's request that this person said Yes to. One Yes never sends two orders.
    pub call_id: String,
    pub coin: String,
    pub currency: String,
    pub volume: i64,
    pub stop_id: Option<String>,
    pub stop_price: Option<i64>,
    pub take_id: Option<String>,
    pub take_price: Option<i64>,
    pub state: String,
    /// How much of it had sold when Kraken was last asked.
    pub sold: i64,
    /// How much of that automatic trading has allowed for, so it doesn't look like its own coins going missing.
    pub counted: i64,
    pub sent_at: i64,
}

impl Exit {
    pub fn client_ids(&self) -> Vec<&str> {
        [&self.stop_id, &self.take_id]
            .into_iter()
            .filter_map(Option::as_deref)
            .collect()
    }
}
