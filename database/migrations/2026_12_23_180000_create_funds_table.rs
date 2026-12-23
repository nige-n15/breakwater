use laravel::db::Transaction;

// Real money. Amounts are whole numbers scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("funds", |table| {
            table.id();
            table.boolean("buying");
            table.boolean("stopped");
            table.text("halted").nullable();
            table.text("problem").nullable();
            for column in ["capital", "floor_from", "cash", "units", "fees", "value", "held"] {
                table.big_integer(column);
            }
            table.big_integer("started_at");
            table.big_integer("marked_at");
        })
        .await?;
    tx.schema()
        .create("orders", |table| {
            table.id();
            table.string("client_id").unique();
            table.string("side");
            table.string("state");
            for column in ["volume", "limit_price", "held_before", "filled", "cost", "fee", "sent_at"] {
                table.big_integer(column);
            }
        })
        .await?;
    // Kraken must never have two of our orders in flight.
    tx.query("CREATE UNIQUE INDEX one_order_in_flight ON orders (state) WHERE state = 'sent'")
        .statement()
        .await?;

    Ok(())
}
