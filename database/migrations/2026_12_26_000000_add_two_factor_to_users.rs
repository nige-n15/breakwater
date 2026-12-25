use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.text("two_factor_key").nullable();
            table.timestamp("two_factor_since").nullable();
            table.big_integer("two_factor_step").nullable();
            table.text("recovery_codes").nullable();
        })
        .await
}
