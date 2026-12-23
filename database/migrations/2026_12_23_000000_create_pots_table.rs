use laravel::db::Transaction;

// Money and Bitcoin are whole numbers scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row. Writing to it first also stops two ticks from trading at once.
    tx.schema()
        .create("controls", |table| {
            table.id();
            table.boolean("buying").default(false);
            table.big_integer("ticked_at").default(0);
        })
        .await?;
    tx.schema()
        .create("pots", |table| {
            table.id();
            table.big_integer("size").unique();
            table.big_integer("max_drop");
            for column in ["capital", "cash", "units", "fees", "peak", "value"] {
                table.big_integer(column);
            }
            table.boolean("locked").default(false);
            table.big_integer("decided_day").nullable();
            table.big_integer("started_at");
            table.big_integer("marked_at");
        })
        .await?;
    tx.schema()
        .create("trades", |table| {
            table.id();
            table.foreign_id("pot_id").constrained();
            table.big_integer("time");
            table.string("side");
            for column in ["price", "quantity", "fee", "cash", "units"] {
                table.big_integer(column);
            }
            table.unique(["pot_id", "time"]);
        })
        .await?;
    // Hourly values, kept so the practice run can be judged later.
    tx.schema()
        .create("marks", |table| {
            table.id();
            table.foreign_id("pot_id").constrained();
            table.big_integer("hour");
            table.big_integer("value");
            table.unique(["pot_id", "hour"]);
        })
        .await?;

    tx.query("INSERT INTO controls (id, buying, ticked_at) VALUES (1, false, 0)")
        .statement()
        .await?;

    Ok(())
}
