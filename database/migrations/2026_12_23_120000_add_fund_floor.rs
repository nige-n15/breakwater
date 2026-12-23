use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("controls", |table| {
            table.boolean("stopped").default(false);
            table.big_integer("fund_start").default(0);
        })
        .await?;
    tx.query("UPDATE controls SET fund_start = (SELECT COALESCE(SUM(capital), 0) FROM pots)")
        .statement()
        .await?;

    Ok(())
}
