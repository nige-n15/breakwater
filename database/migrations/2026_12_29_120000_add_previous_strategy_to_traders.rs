use laravel::db::Transaction;

// The strategy in use before a riskier change that is waiting, to go back to if it is cancelled.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("traders", |table| {
            table.big_integer("previous_strategy_id").nullable();
        })
        .await
}
