use laravel::config::Section;

/// Real trading. With any of these missing, nothing can be bought.
/// No `Debug`, so the key cannot be printed by accident.
#[derive(Clone, Section)]
pub struct Live {
    /// The most real money, in pounds, that can ever be put to work. No screen can change it.
    #[env("LIVE_MAX_GBP")]
    pub max_gbp: Option<i64>,

    #[env("KRAKEN_KEY")]
    pub key: Option<String>,

    #[env("KRAKEN_SECRET")]
    pub secret: Option<String>,
}

/// Practice pots.
#[derive(Clone, Section)]
pub struct Pilot {
    /// Pounds each pot starts with.
    #[env("PILOT_CAPITAL", default = 200)]
    pub capital: i64,

    /// `size:drop` pairs in percent, such as `25:35,55:50`.
    #[env("PILOT_POTS", default = "25:35,55:50")]
    pub pots: String,

    /// Percent the whole fund may lose before everything is sold.
    #[env("FUND_MAX_LOSS", default = 22)]
    pub max_loss: i64,

    /// Kraken's taker fee in hundredths of a percent.
    #[env("PILOT_FEE_BPS", default = 80)]
    pub fee_bps: i64,
}
