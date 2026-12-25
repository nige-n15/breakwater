use laravel::db::Transaction;

// Automatic trading with real money. Amounts are whole numbers scaled by 10^8. Times are UTC seconds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("traders", |table| {
            table.id();
            table.boolean("buying").default(false);
            table.boolean("lost_out").default(false);
            table.boolean("hands_off").default(false);
            table.json("rules").nullable();
            table.json("next_rules").nullable();
            table.big_integer("next_at").nullable();
            table.big_integer("started_at").nullable();
            table.big_integer("checked_at").nullable();
            table.text("halted").nullable();
            table.text("problem").nullable();
            for column in ["made", "counted_from"] {
                table.big_integer(column).default(0);
            }
        })
        .await?;
    tx.query("INSERT INTO traders (id) VALUES (1)").statement().await?;
    tx.schema()
        .create("positions", |table| {
            table.id();
            table.string("coin").unique();
            table.string("currency");
            for column in ["units", "price", "peak", "paid", "held", "opened_at"] {
                table.big_integer(column);
            }
        })
        .await?;
    tx.schema()
        .create("trader_orders", |table| {
            table.id();
            table.string("client_id").unique();
            for column in ["coin", "currency", "side", "state"] {
                table.string(column);
            }
            for column in [
                "volume",
                "limit_price",
                "rate",
                "held_before",
                "filled",
                "cost",
                "pounds",
            ] {
                table.big_integer(column);
            }
            table.big_integer("sent_at").index();
            table.text("why");
            table.text("note").nullable();
            table.boolean("seen").default(false);
        })
        .await?;
    // Kraken must never have two of our orders in flight.
    tx.query("CREATE UNIQUE INDEX one_trader_order_in_flight ON trader_orders (state) WHERE state = 'sent'")
        .statement()
        .await?;

    Ok(())
}
