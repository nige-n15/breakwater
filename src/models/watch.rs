use laravel::db::Json;
use laravel::model::model;

/// The single row saying what the desk shows. Everyone shares it, like the account.
#[model]
pub struct Watch {
    pub id: i64,
    /// The one currency markets are priced in: GBP, USD or EUR.
    pub currency: String,
    /// Kraken's codes, in the order shown.
    pub coins: Json<Vec<String>>,
    /// Whether the assistant comments every few minutes.
    pub commenting: bool,
}

impl Watch {
    pub async fn current() -> laravel::Result<Watch> {
        Watch::find_or_fail(1).await
    }
}
