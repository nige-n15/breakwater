use laravel::db::Transaction;

// Stop-losses and take-profits waiting on Kraken for the coins automatic trading bought. Amounts are whole numbers
// scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("guards", |table| {
            table.id();
            table.string("coin");
            table.string("currency");
            table.big_integer("volume");
            table.string("stop_id").unique();
            table.big_integer("stop_price");
            table.string("take_id").nullable().unique();
            table.big_integer("take_price").nullable();
            table.string("state").index();
            table.boolean("wanted").default(true);
            table.big_integer("sent_at");
        })
        .await?;
    // Two for the same coins could sell some of the owner's.
    tx.query("CREATE UNIQUE INDEX one_guard_for_a_coin ON guards (coin) WHERE state IN ('sent', 'waiting')")
        .statement()
        .await?;
    tx.schema()
        .alter("positions", |table| {
            table.boolean("unguarded").default(false);
        })
        .await?;
    tx.schema()
        .alter("trader_orders", |table| {
            table.boolean("by_kraken").default(false);
        })
        .await
}
