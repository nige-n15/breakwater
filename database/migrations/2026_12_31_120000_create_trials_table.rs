use laravel::db::Transaction;

// One row for each different set of settings tried on past prices. The more there are, the likelier the best is luck.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("trials", |table| {
            table.string("settings").primary();
        })
        .await
}
