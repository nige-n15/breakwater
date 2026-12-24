use laravel::model::model;

/// The single row of trading settings, changed from the page. Limits are in `handlers/settings.rs`.
#[model]
pub struct Settings {
    pub id: i64,
    /// Completed days in the average the rule follows.
    pub average_days: i64,
    /// Percent of the real fund put into Bitcoin at each buy.
    pub size: i64,
    /// Percent the real fund, or the practice pots together, may lose before everything is sold.
    pub max_loss: i64,
    /// How far past the quoted price a real order may trade, in hundredths of a percent.
    pub buy_slip: i64,
    pub sell_slip: i64,
    pub buys_per_day: i64,
}

impl Settings {
    pub async fn current() -> laravel::Result<Settings> {
        Settings::find_or_fail(1).await
    }

    /// The value at which everything is sold.
    pub fn floor(&self, start: i64) -> i64 {
        floor(start, self.max_loss)
    }
}

pub fn floor(start: i64, max_loss: i64) -> i64 {
    (i128::from(start) * i128::from(100 - max_loss) / 100) as i64
}
