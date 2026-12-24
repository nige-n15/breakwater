use laravel::db::Transaction;

// Practice money traded by asking. Amounts are whole numbers scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("desks", |table| {
            table.id();
            for column in ["capital", "cash", "units", "fees", "value", "started_at", "marked_at"] {
                table.big_integer(column);
            }
        })
        .await?;
    tx.schema()
        .create("desk_trades", |table| {
            table.id();
            table.string("side");
            for column in ["time", "price", "quantity", "fee", "cash", "units"] {
                table.big_integer(column);
            }
        })
        .await
}
