use laravel::db::Transaction;
use serde_json::{Map, Value, json};

// Named sets of the settings that say when to trade. Automatic trading follows one of them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("strategies", |table| {
            table.id();
            table.string("name").unique();
            table.json("signals");
        })
        .await?;
    tx.schema()
        .alter("traders", |table| {
            table.big_integer("strategy_id").nullable();
        })
        .await?;

    // The settings last saved become the first strategy, or the ones the page starts with if there are none.
    let saved = tx
        .query("SELECT COALESCE(next_rules, rules) FROM traders WHERE id = 1")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    let rules: Value = match saved {
        Some(rules) => serde_json::from_str(&rules)?,
        None => json!({
            "average_days": 50, "above_average": 1, "calm": 15, "dip": null, "greed": 75, "wait_hours": 24,
            "second_look": true, "stop_loss": 8, "below_average": 1, "trail": null, "take_profit": null,
        }),
    };
    let signals: Map<String, Value> = [
        "average_days",
        "above_average",
        "calm",
        "dip",
        "greed",
        "wait_hours",
        "second_look",
        "stop_loss",
        "below_average",
        "trail",
        "take_profit",
    ]
    .into_iter()
    .map(|name| (name.to_owned(), rules[name].clone()))
    .collect();
    tx.query("INSERT INTO strategies (id, name, signals) VALUES (1, 'My first strategy', ?)")
        .bind(Value::Object(signals).to_string())
        .statement()
        .await?;
    tx.query("UPDATE traders SET strategy_id = 1").statement().await?;

    Ok(())
}
