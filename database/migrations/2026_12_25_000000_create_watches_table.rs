use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("watches", |table| {
            table.id();
            table.string("currency");
            table.json("coins");
            table.boolean("commenting");
        })
        .await?;
    tx.query(
        r#"INSERT INTO watches (id, currency, coins, commenting) VALUES (1, 'GBP', '["XBT","ETH","SOL","XRP"]', true)"#,
    )
    .statement()
    .await?;
    tx.schema()
        .create("briefings", |table| {
            table.id();
            table.big_integer("time").index();
            table.string("mood").nullable();
            table.text("headline");
            table.text("comment");
            table.json("ideas");
            table.json("sentiment").nullable();
            table.text("problem").nullable();
        })
        .await
}
