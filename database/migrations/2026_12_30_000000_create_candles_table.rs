use laravel::db::Transaction;

// Past prices from Kraken: whole numbers scaled by 10^8, times in UTC seconds, intervals in minutes.
// Written as SQL because the schema builder can't leave out SQLite's row IDs, which would store every key twice.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE candles (
            pair TEXT NOT NULL,
            interval INTEGER NOT NULL,
            start INTEGER NOT NULL,
            open INTEGER NOT NULL,
            high INTEGER NOT NULL,
            low INTEGER NOT NULL,
            close INTEGER NOT NULL,
            PRIMARY KEY (pair, interval, start),
            CHECK (low > 0 AND low <= open AND low <= close AND high >= open AND high >= close)
        ) STRICT, WITHOUT ROWID",
    )
    .statement()
    .await?;

    // Files already loaded, so an import that stopped partway carries on where it left off.
    tx.schema()
        .create("candle_files", |table| {
            table.string("name");
            table.big_integer("checksum");
            table.unique(["name", "checksum"]);
        })
        .await
}
