use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("settings", |table| {
            table.id();
            for column in [
                "average_days",
                "size",
                "max_loss",
                "buy_slip",
                "sell_slip",
                "buys_per_day",
            ] {
                table.big_integer(column);
            }
        })
        .await?;
    // The settings tested in docs/research/fifty-day-rule.md.
    tx.query(
        "INSERT INTO settings (id, average_days, size, max_loss, buy_slip, sell_slip, buys_per_day) VALUES (1, 50, 25, 22, 50, 200, 3)",
    )
    .statement()
    .await?;

    Ok(())
}
