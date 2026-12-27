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

/// The assistant behind the Ask button. No `Debug`, so the key cannot be printed by accident.
#[derive(Clone, Section)]
pub struct Ask {
    /// Read here only to tell whether the assistant is set up. The framework sends it.
    #[env("ANTHROPIC_API_KEY")]
    pub key: Option<String>,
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

    /// Kraken's taker fee in hundredths of a percent.
    #[env("PILOT_FEE_BPS", default = 80)]
    pub fee_bps: i64,
}

/// Posts from X, and pictures from its Grok Imagine. No `Debug`, so the key cannot be printed by accident.
#[derive(Clone, Section)]
pub struct X {
    #[env("X_BEARER_TOKEN")]
    pub key: Option<String>,

    /// For pictures. It comes from console.x.ai, and isn't the same as the key for posts.
    #[env("X_API_KEY")]
    pub pictures: Option<String>,

    /// Whose posts to show, separated by commas. News sites rather than everyone, because an open
    /// search for a coin is mostly scams and hype.
    #[env("X_ACCOUNTS", default = "CoinDesk,TheBlockCo,decryptmedia,blockworks,dlnews")]
    pub accounts: String,
}
