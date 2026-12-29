use laravel::db::Transaction;
use serde_json::json;

// The strategy a new website starts with gets a take-profit and a trailing stop, so it can be used with real money. Once
// anyone has an account the strategies are theirs, and no update changes them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let signals = json!({
        "average_days": 50, "above_average": 1, "calm": 15, "dip": null, "greed": 75, "wait_hours": 24,
        "second_look": true, "stop_loss": 8, "below_average": 1, "trail": 10, "take_profit": 16,
    });
    tx.query("UPDATE strategies SET signals = ? WHERE id = 1 AND NOT EXISTS (SELECT 1 FROM users)")
        .bind(signals.to_string())
        .statement()
        .await?;

    Ok(())
}
