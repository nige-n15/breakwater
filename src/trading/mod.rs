pub mod account;
pub mod kraken;
pub mod pilot;

/// Money and Bitcoin are whole numbers scaled by 10^8, never floats.
pub const SCALE: i64 = 100_000_000;
pub const DAY: i64 = 86_400;
