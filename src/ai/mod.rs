//! The assistant: the Ask button, and its regular comments beside the chart.

pub mod assistant;
pub mod chat;
pub mod ideas;
pub mod news;
pub mod watcher;

pub use assistant::Assistant;
pub use news::News;
pub use watcher::Watcher;
