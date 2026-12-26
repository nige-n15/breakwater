//! Copying a strategy, to change the copy and keep the first.

use laravel::model::create;
use laravel::prelude::*;

use super::strategies::check_room;
use super::trading::check_signals;
use crate::models::{Strategy, Trader};

pub async fn store(strategy: Strategy) -> laravel::Result<Redirect> {
    check_room().await?;
    let rules = Trader::current().await?.asked().await?;
    check_signals(&rules.with_signals(&strategy.signals), &[])?;
    let taken: Vec<String> = Strategy::query().get().await?.into_iter().map(|one| one.name).collect();
    let mut number = 2;
    let name = loop {
        let ending = format!(" ({number})");
        // Names have at most 40 letters.
        let start: String = strategy.name.chars().take(40 - ending.len()).collect();
        let name = format!("{}{ending}", start.trim_end());
        if !taken.contains(&name) {
            break name;
        }
        number += 1;
    };
    create!(Strategy {
        name: name,
        signals: strategy.signals
    })
    .await?;

    Ok(Redirect::back())
}
