use laravel::db::{self, Json};
use laravel::model::model;
use serde::{Deserialize, Serialize};

/// One of the assistant's regular comments on the markets and the account.
#[model]
pub struct Briefing {
    pub id: i64,
    pub time: i64,
    pub mood: Option<String>,
    pub headline: String,
    pub comment: String,
    /// Only ideas that passed the server's checks.
    pub ideas: Json<Vec<Idea>>,
    pub sentiment: Option<Sentiment>,
    /// Why there is no comment, when the check failed.
    pub problem: Option<String>,
}

/// A suggested change to the orders, in words written here. Nothing can act on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Idea {
    pub coin: String,
    pub title: String,
    pub detail: String,
    /// The assistant's own words.
    pub why: String,
    pub risk: String,
}

/// The Fear & Greed index from alternative.me, from 0 to 100.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
pub struct Sentiment {
    pub value: i64,
    pub label: String,
}
