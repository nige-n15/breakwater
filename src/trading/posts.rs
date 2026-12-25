//! What a few news sites are posting on X about a few coins. A post can say anything, so these are only
//! for showing and for the separate reader in `ai/news.rs`. Never give them to the assistant itself.

use laravel::http::client;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::{Error, cache};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::portfolio::friendly;
use crate::config::X;

/// X charges for each post the first time it is fetched in a day, so ask rarely and for its smallest
/// page. Asking afresh also drops anything deleted since, as X requires.
const FRESH: i64 = 30;
const PAGE: usize = 10;
/// Minutes to leave X alone after a failure.
const REST: i64 = 5;
/// The longest search X accepts.
const LONGEST: usize = 512;

#[derive(Clone, Serialize, Deserialize)]
pub struct Post {
    pub id: String,
    pub time: i64,
    pub name: String,
    pub username: String,
    pub picture: Option<String>,
    /// The whole text in order, exactly as written.
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub text: String,
    pub link: Option<String>,
}

pub fn is_set_up() -> bool {
    key().is_some()
}

fn key() -> Option<String> {
    let key = laravel::config().section::<X>().key.clone()?;

    Some(key.trim().to_owned()).filter(|key| !key.is_empty())
}

/// Newest first.
pub async fn latest(coins: &[String]) -> laravel::Result<Vec<Post>> {
    let Some(search) = search(coins, &laravel::config().section::<X>().accounts) else {
        return Ok(vec![]);
    };
    if cache::get::<bool>("x:resting").await?.is_some() {
        return Err(Error::msg("X failed a few minutes ago"));
    }
    let name: String = Sha256::digest(&search)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let posts = cache::remember(&format!("x:posts:{name}"), FRESH.minutes(), async || {
        fetch(&search).await
    })
    .await;
    if posts.is_err() {
        cache::put("x:resting", &true, REST.minutes()).await?;
    }

    posts
}

/// `None` when there is nobody or nothing to look for.
fn search(coins: &[String], accounts: &str) -> Option<String> {
    let accounts: Vec<String> = accounts
        .split(',')
        .map(|name| name.trim().trim_start_matches('@'))
        .filter(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        })
        .map(|name| format!("from:{name}"))
        .collect();
    let mut words: Vec<String> = coins.iter().map(|code| words(code)).collect();
    while !accounts.is_empty() && !words.is_empty() {
        let search = format!(
            "({}) ({}) -is:retweet -is:reply -is:quote -is:nullcast lang:en",
            accounts.join(" OR "),
            words.join(" OR ")
        );
        if search.len() <= LONGEST {
            return Some(search);
        }
        // The coins at the end of the list matter least.
        words.pop();
    }

    None
}

fn words(code: &str) -> String {
    let ticker = match code {
        "XBT" => "BTC",
        "XDG" => "DOGE",
        other => other,
    };
    // X's $ form only takes a few letters, and one bad word would fail the whole search.
    if ticker.len() > 6 || !ticker.chars().all(|letter| letter.is_ascii_alphabetic()) {
        return format!("\"{ticker}\"");
    }
    match friendly(code) {
        // Some codes, such as NEAR, are also everyday words.
        name if name == code && code != "XRP" => format!("${ticker}"),
        name => format!("{name} OR ${ticker}"),
    }
}

async fn fetch(search: &str) -> laravel::Result<Vec<Post>> {
    let key = key().ok_or_else(|| Error::msg("X_BEARER_TOKEN is not set"))?;
    let page = PAGE.to_string();
    let body: Value = client::get("https://api.x.com/2/tweets/search/recent")
        .query([
            ("query", search),
            ("max_results", &page),
            ("tweet.fields", "created_at,entities,paid_partnership"),
            ("expansions", "author_id"),
            ("user.fields", "profile_image_url"),
        ])
        .token(&key)
        .timeout(10.seconds())
        .ensure_successful()
        .await?
        .json()?;
    let users = body["includes"]["users"].as_array().cloned().unwrap_or_default();
    // With no matches X leaves the list out.
    let mut posts: Vec<Post> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|post| post["paid_partnership"] != true)
        .filter_map(|post| read(post, users.iter().find(|user| user["id"] == post["author_id"])?))
        .collect();
    posts.sort_by_key(|post| std::cmp::Reverse(post.time));

    Ok(posts)
}

fn read(post: &Value, author: &Value) -> Option<Post> {
    let picture = author["profile_image_url"]
        .as_str()
        .filter(|url| url.starts_with("https://pbs.twimg.com/") || url.starts_with("https://abs.twimg.com/"));

    Some(Post {
        id: post["id"].as_str()?.to_owned(),
        time: post["created_at"].as_str()?.parse::<Timestamp>().ok()?.as_second(),
        name: author["name"].as_str()?.to_owned(),
        username: author["username"].as_str()?.to_owned(),
        picture: picture.map(str::to_owned),
        parts: parts(post["text"].as_str()?, &post["entities"]),
    })
}

/// Splits a post at its links, mentions and tags, each of which X requires to be linked.
fn parts(text: &str, entities: &Value) -> Vec<Part> {
    let list = |name: &str| entities[name].as_array().into_iter().flatten();
    let named = |name: &'static str, key: &'static str, sign: &'static str, to: &'static str| {
        list(name).filter_map(move |entity| {
            let word = entity[key].as_str().filter(|word| !word.is_empty())?;
            Some((format!("{sign}{word}"), format!("{sign}{word}"), format!("{to}{word}")))
        })
    };
    // What to find, what to show, and where it goes.
    let links: Vec<(String, String, String)> = list("urls")
        .filter_map(|link| {
            let url = link["url"].as_str().filter(|url| url.starts_with("https://t.co/"))?;
            Some((url.into(), link["display_url"].as_str()?.into(), url.into()))
        })
        .chain(named("mentions", "username", "@", "https://x.com/"))
        .chain(named("hashtags", "tag", "#", "https://x.com/hashtag/"))
        .chain(named("cashtags", "tag", "$", "https://x.com/search?q=%24"))
        .collect();

    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((at, (find, show, link))) = links
        .iter()
        .filter_map(|link| Some((rest.find(&link.0)?, link)))
        // Where two start together, the longer one is meant.
        .min_by_key(|(at, link)| (*at, std::cmp::Reverse(link.0.len())))
    {
        if at > 0 {
            parts.push(plain(&rest[..at]));
        }
        parts.push(Part {
            text: show.clone(),
            link: Some(link.clone()),
        });
        rest = &rest[at + find.len()..];
    }
    if !rest.is_empty() {
        parts.push(plain(rest));
    }

    parts
}

/// X sends these three characters in their HTML form.
fn plain(text: &str) -> Part {
    Part {
        text: text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"),
        link: None,
    }
}
