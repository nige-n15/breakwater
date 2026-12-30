pub mod account;
pub mod archive;
pub mod bench;
pub mod bots;
pub mod broker;
pub mod desk;
pub mod exits;
pub mod guards;
pub mod history;
pub mod holdings;
pub mod kraken;
pub mod live;
pub mod market;
pub mod markets;
pub mod past;
pub mod pilot;
pub mod plan;
pub mod portfolio;
pub mod posts;
pub mod protect;
pub mod sense;
pub mod trader;
pub mod verdict;

/// Money and Bitcoin are whole numbers scaled by 10^8, never floats.
pub const SCALE: i64 = 100_000_000;
pub const DAY: i64 = 86_400;
/// How often the pots and the real fund are checked.
pub const CHECK_MINUTES: i64 = 5;
