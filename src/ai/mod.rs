//! The assistant: the Ask button, and its regular comments beside the chart.

pub mod advice;
pub mod assistant;
pub mod chat;
pub mod ideas;
pub mod news;
pub mod painter;
pub mod protection;
pub mod second_look;
pub mod watcher;

pub use assistant::Assistant;
pub use news::News;
pub use painter::Painter;
pub use protection::Protection;
pub use second_look::SecondLook;
pub use watcher::Watcher;
