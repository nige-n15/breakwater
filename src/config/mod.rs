use laravel::config::Section;

/// Practice pots. Real trading is not built yet.
#[derive(Clone, Section)]
pub struct Pilot {
    /// Pounds each pot starts with.
    #[env("PILOT_CAPITAL", default = 200)]
    pub capital: i64,

    /// `size:drop` pairs in percent, such as `25:35,55:50`.
    #[env("PILOT_POTS", default = "25:35,55:50")]
    pub pots: String,

    /// Kraken's taker fee in hundredths of a percent.
    #[env("PILOT_FEE_BPS", default = 80)]
    pub fee_bps: i64,
}
