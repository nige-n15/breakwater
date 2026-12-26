use laravel::db::Transaction;

// Stop-losses and take-profits people asked the assistant for. Amounts are whole numbers scaled by 10^8.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("exits", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("call_id");
            table.string("coin");
            table.string("currency");
            table.big_integer("volume");
            table.string("stop_id").nullable().unique();
            table.big_integer("stop_price").nullable();
            table.string("take_id").nullable().unique();
            table.big_integer("take_price").nullable();
            table.string("state").index();
            table.big_integer("sold").default(0);
            table.big_integer("counted").default(0);
            table.big_integer("sent_at");
            // One Yes never sends two orders.
            table.unique(["user_id", "call_id"]);
        })
        .await?;
    // The next one waits until it is known what happened to the last.
    tx.query("CREATE UNIQUE INDEX one_exit_in_flight ON exits (state) WHERE state = 'sent'")
        .statement()
        .await?;

    Ok(())
}
