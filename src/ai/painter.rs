//! A picture of the market's mood, just for fun.
//!
//! Chance picks the scene and the style, Claude writes the words, and Grok Imagine paints them. Both are
//! given public prices only, never anything from the account, and nothing here can trade.

use laravel::ai::{self, Agent, ProviderError, ReasoningEffort, Schema};
use laravel::config::ai::Xai;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::watcher;
use crate::config::{Ask, X};
use crate::models::Watch;
use crate::trading::markets;

/// Coins mentioned to the writer. More than a few would crowd the picture.
const COINS: usize = 4;

const SCENES: [&str; 16] = [
    "a harbour at the edge of the world",
    "a lighthouse keeper's kitchen",
    "a night market run by animals",
    "an orchard growing on the back of a whale",
    "a railway station in the clouds",
    "a village inside a teapot",
    "a library slowly filling with seawater",
    "a chess game between two weather fronts",
    "a clockmaker's workshop on the moon",
    "a garden party in a snowstorm",
    "a fleet of paper boats on a lake",
    "a mountain that has fallen asleep",
    "a desert where umbrellas grow wild",
    "a brass band marching along the sea bed",
    "an allotment on a small green planet",
    "a balloon race over a patchwork valley",
];

const STYLES: [&str; 14] = [
    "a loose watercolour",
    "a Japanese woodblock print",
    "a 1930s railway poster",
    "a thickly painted oil",
    "a stained glass window",
    "a paper cut-out diorama",
    "a medieval manuscript illustration",
    "a linocut in three colours",
    "a needle-felted model, photographed up close",
    "a surrealist painting",
    "a faded botanical plate",
    "a storybook illustration in ink and wash",
    "a mosaic of tiny tiles",
    "a pastel drawing on dark paper",
];

const LIGHTS: [&str; 8] = [
    "first light",
    "a bright, windy noon",
    "golden evening",
    "deep blue dusk",
    "thick fog",
    "moonlight",
    "the minute after rain",
    "distant lightning",
];

const INSTRUCTIONS: &str = "\
You turn today's cryptocurrency market into an imaginary picture for Breakwater, a small private website that helps \
people stay calm about their investments. It is only for fun. You are given the day's figures, and a scene, a style \
and a light that were picked at random. Use all three, however odd they are together.

- `title` is a short name for the picture, eight words at most.
- `prose` is two or three sentences of imaginative prose about the scene, sixty words at most, for the person to \
read beside it. Weave in one or two of the figures exactly as given, and the fear and greed index if there is one.
- `prompt` is what the painter is told, 120 words at most. Describe one clear scene in the style and light given. \
Turn the figures into things that can be seen: fear and greed into the weather and how the characters behave, a \
coin's rise or fall into something climbing or sinking, a large move into something large.
- The picture has no writing, numbers, logos or price charts in it, and no real people or characters owned by \
anyone.
- Be playful, strange and kind. Never make losing money look frightening or making money look thrilling: no rockets, \
piles of cash, sports cars or ruin.
- Never predict, advise or hint at what to do. Write plain text without Markdown.";

#[derive(Clone, Debug, Serialize, Deserialize, Schema)]
pub struct Idea {
    #[validate(min_length = 1, max_length = 120)]
    pub title: String,
    #[validate(min_length = 1, max_length = 800)]
    pub prose: String,
    #[validate(min_length = 1, max_length = 2000)]
    pub prompt: String,
}

#[ai::agent(
    provider = "anthropic",
    model = "claude-opus-5-6",
    instructions = INSTRUCTIONS,
    output = Idea,
    // Thinking counts towards this.
    max_tokens = 4_000,
    timeout = 60.seconds(),
)]
pub struct Painter;

#[derive(Serialize)]
pub struct Picture {
    title: String,
    prose: String,
    prompt: String,
    /// The whole picture as a `data:` address. It isn't kept here.
    image: String,
}

pub fn is_set_up() -> bool {
    let claude = laravel::config().section::<Ask>().key.clone();

    claude.is_some_and(|key| !key.is_empty()) && key().is_some()
}

fn key() -> Option<String> {
    let key = laravel::config().section::<X>().pictures.clone()?;

    Some(key.trim().to_owned()).filter(|key| !key.is_empty())
}

pub async fn paint() -> laravel::Result<Picture> {
    let key = key().ok_or_else(|| laravel::abort_with(503, "Pictures aren't set up yet."))?;
    let idea = imagine().await.map_err(|error| {
        laravel::report(error);
        laravel::abort_with(424, "Claude couldn't think of a picture just now. Please try again.")
    })?;
    let painted = ai::image(&idea.prompt)
        .provider(Xai::with_api_key(key))
        .size("3:4")
        .timeout(90.seconds())
        .await
        .map_err(|error| {
            let refused = error
                .downcast_ref::<ProviderError>()
                .is_some_and(|error| matches!(error.status, Some(401 | 403)) || error.message.contains("API key"));
            laravel::report(error);
            laravel::abort_with(
                424,
                if refused {
                    "Grok turned down the key for pictures. It needs one from console.x.ai, with credit on it."
                } else {
                    "Grok couldn't paint this one. Please try again."
                },
            )
        })?;

    Ok(Picture {
        image: painted.to_data_url(),
        title: idea.title,
        prose: idea.prose,
        prompt: idea.prompt,
    })
}

async fn imagine() -> laravel::Result<Idea> {
    let watch = Watch::current().await?;
    let sentiment = watcher::sentiment()
        .await
        .inspect_err(|error| tracing::warn!(%error, "No fear and greed index"))
        .ok();
    let coins: Vec<_> = markets::quotes(&watch.coins, &watch.currency)
        .await?
        .into_iter()
        .filter(|quote| quote.price.is_some())
        .take(COINS)
        .map(|quote| {
            json!({
                "name": quote.name,
                "price_now": quote.price,
                "percent_change_today": quote.change.map(|change| (change * 100.0).round() / 100.0),
            })
        })
        .collect();
    let facts = json!({
        "scene": pick(&SCENES)?,
        "style": pick(&STYLES)?,
        "light": pick(&LIGHTS)?,
        "prices_are_in": watch.currency,
        "coins": coins,
        "fear_and_greed_index_from_0_to_100": sentiment,
    });

    Ok(Painter
        .prompt(format!("Imagine today's picture.\n\n{facts}"))
        .reasoning(ReasoningEffort::Low)
        .await?
        .output)
}

fn pick(from: &[&'static str]) -> laravel::Result<&'static str> {
    let chance = getrandom::u32().map_err(|error| laravel::Error::msg(error.to_string()))?;

    Ok(from[chance as usize % from.len()])
}
