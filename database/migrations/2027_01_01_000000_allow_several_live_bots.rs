use laravel::db::Transaction;

// Several bots can trade real money, each a row in `traders`. Everything there already belongs to the first one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("traders", |table| {
            table.string("name").default("First bot");
            table.big_integer("retired_at").nullable();
        })
        .await?;
    for name in ["positions", "trader_orders", "guards"] {
        tx.schema()
            .alter(name, |table| {
                table.big_integer("trader_id").default(1);
            })
            .await?;
    }
    // The limit on what all of them may lose together. One row, and no limit of its own until there is a second bot.
    tx.schema()
        .create("live_limits", |table| {
            table.id();
            table.big_integer("max_loss").nullable();
            table.big_integer("next_max_loss").nullable();
            table.big_integer("next_at").nullable();
            table.big_integer("counted_from").default(0);
            table.boolean("lost_out").default(false);
        })
        .await?;
    tx.query("INSERT INTO live_limits (id) VALUES (1)").statement().await?;

    Ok(())
}
