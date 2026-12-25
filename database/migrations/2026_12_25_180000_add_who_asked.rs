use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("funds", |table| {
            table.boolean("asked_to_stop").default(false);
        })
        .await?;
    tx.schema()
        .alter("orders", |table| {
            table.boolean("asked").default(false);
        })
        .await
}
