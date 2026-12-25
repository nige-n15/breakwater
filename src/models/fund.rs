use laravel::model::model;

/// The one real-money fund. There is no row until `live:start`.
#[model]
pub struct Fund {
    pub id: i64,
    /// May buy. Turned on only from the terminal.
    pub buying: bool,
    /// Sell everything and stay out: the floor was hit, or someone pressed stop.
    pub stopped: bool,
    /// Whether a person pressed stop, rather than the floor being hit.
    pub asked_to_stop: bool,
    /// Something does not add up, so nothing is sent to Kraken until `live:clear`.
    pub halted: Option<String>,
    /// Why the last check failed, if it did.
    pub problem: Option<String>,
    pub capital: i64,
    /// What the floor is measured from.
    pub floor_from: i64,
    pub cash: i64,
    pub units: i64,
    pub fees: i64,
    pub value: i64,
    /// Bitcoin in the whole Kraken account at the last check, the owner's included.
    pub held: i64,
    pub started_at: i64,
    pub marked_at: i64,
}

/// Saved before it is sent. `state` is `sent` until Kraken confirms what happened, then
/// `done`, `refused` or `not_placed`.
#[model]
pub struct Order {
    pub id: i64,
    pub client_id: String,
    /// Whether a person asked for it, rather than the rule deciding.
    pub asked: bool,
    pub side: String,
    pub state: String,
    pub volume: i64,
    pub limit_price: i64,
    /// Bitcoin in the whole Kraken account just before sending.
    pub held_before: i64,
    pub filled: i64,
    pub cost: i64,
    pub fee: i64,
    pub sent_at: i64,
}
