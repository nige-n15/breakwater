use laravel::db::Transaction;

// Trading settings the assistant has suggested. At most one waits for each person.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("suggestions", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.json("before");
            table.json("rules");
            table.json("reasons");
            table.big_integer("made_at");
        })
        .await
}
