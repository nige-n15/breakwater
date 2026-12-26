use laravel::db::Transaction;

// Bots that trade pretend money at real prices. They have tables of their own, so nothing that trades real money can
// ever mistake their coins for its own. Amounts are whole numbers scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("bots", |table| {
            table.id();
            table.string("name").unique();
            table.foreign_id("strategy_id").constrained();
            table.json("rules");
            table.json("tested");
            table.json("test");
            table.boolean("buying").default(true);
            table.boolean("lost_out").default(false);
            for column in ["capital", "cash", "value"] {
                table.big_integer(column);
            }
            for column in ["made", "fees"] {
                table.big_integer(column).default(0);
            }
            table.big_integer("started_at");
            table.big_integer("checked_at").nullable();
            table.text("problem").nullable();
        })
        .await?;
    tx.schema()
        .create("bot_positions", |table| {
            table.id();
            table.foreign_id("bot_id").constrained().cascade_on_delete();
            table.string("coin");
            table.string("currency");
            for column in ["units", "price", "peak", "paid", "opened_at"] {
                table.big_integer(column);
            }
            table.unique(["bot_id", "coin"]);
        })
        .await?;
    tx.schema()
        .create("bot_trades", |table| {
            table.id();
            table.foreign_id("bot_id").constrained().cascade_on_delete();
            table.string("coin");
            table.string("side");
            for column in ["units", "price", "pounds", "fee", "time"] {
                table.big_integer(column);
            }
            table.text("why");
            table.index(["bot_id", "time"]);
        })
        .await
}
