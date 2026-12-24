use laravel::model::model;

/// The one practice account a person trades by asking. The rule never touches it, so these
/// trades cannot change the pots' record. There is no row until the first buy.
#[model]
pub struct Desk {
    pub id: i64,
    pub capital: i64,
    pub cash: i64,
    pub units: i64,
    pub fees: i64,
    pub value: i64,
    pub started_at: i64,
    pub marked_at: i64,
}

#[model]
pub struct DeskTrade {
    pub id: i64,
    pub time: i64,
    pub side: String,
    pub price: i64,
    pub quantity: i64,
    pub fee: i64,
    pub cash: i64,
    pub units: i64,
}
