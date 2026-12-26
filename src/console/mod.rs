use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use laravel::console::{Console, command};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::{Error, task};

use crate::models::{Control, Settings, User};
use crate::trading::archive::{self, Archive};
use crate::trading::{SCALE, broker, history, kraken, live, pilot, portfolio};

/// Add someone who can sign in, or reset their password.
#[command("user:add")]
async fn add_user(
    email: String,
    /// Can look but not change anything (the default for new people).
    #[arg(long, conflicts_with = "full_access")]
    read_only: bool,
    /// Can also make changes.
    #[arg(long)]
    full_access: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.to_lowercase();
    if !email
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
    {
        console.error("Enter a valid email address.");

        return Ok(1);
    }

    let user = User::first_where(User::email.eq(&email)).await?;
    // Without an option, resetting a password keeps the person's current access.
    let read_only = read_only || (!full_access && user.as_ref().is_none_or(|user| user.read_only));
    let mut name = console.ask("Name").required(true);
    if let Some(user) = &user {
        name = name.default(&user.name);
    }
    let name = name.await?;
    let password = console
        .password("Password (at least 12 characters)")
        .required(true)
        .validate(|password: &String| match password.chars().count() {
            0..12 => Err("Use at least 12 characters."),
            _ => Ok(()),
        })
        .await?;

    match user {
        // The new password also ends every session the person had open.
        Some(mut user) => {
            update!(user {
                name: &name,
                password: &password,
                read_only: read_only
            })
            .await?;
        }
        None => {
            create!(User {
                name: &name,
                email: &email,
                password: &password,
                read_only
            })
            .await?;
        }
    }
    let access = if read_only { "read-only" } else { "full" };
    console.success(format!("{name} can now sign in with {access} access."));

    Ok(0)
}

/// Turn off someone's two-step sign-in, for when their phone and recovery codes are both lost.
#[command("user:reset-two-factor")]
async fn reset_two_factor(email: String, console: &mut Console) -> laravel::Result<u8> {
    let email = email.to_lowercase();
    let question = format!("Are you sure it is really {email} asking? They will only need their password to sign in.");
    if !console.confirm(question).default(false).await? {
        return Ok(1);
    }
    let found = update!(User::query().filter(User::email.eq(&email)) {
        two_factor_since: None::<Timestamp>,
        two_factor_key: None::<String>,
        recovery_codes: None::<Vec<String>>
    })
    .await?;
    if found == 0 {
        console.error("Nobody signs in with that email address.");

        return Ok(1);
    }
    console.success("Two-step sign-in is off. If the phone was stolen, change their password too, with user:add.");

    Ok(0)
}

/// Let the practice pots buy. The first run also opens them.
#[command("pilot:start")]
async fn start(console: &mut Console) -> laravel::Result<()> {
    set_buying(true).await?;
    console.success("Buying is on. The pots update within five minutes.");

    Ok(())
}

/// Stop the practice pots buying. Bitcoin already held is still sold when the rule says so.
#[command("pilot:pause")]
async fn pause(console: &mut Console) -> laravel::Result<()> {
    set_buying(false).await?;
    console.success("Buying is paused.");

    Ok(())
}

/// Value the practice pots and apply the daily rule now.
#[command("pilot:tick")]
async fn tick(console: &mut Console) -> laravel::Result<()> {
    pilot::tick().await?;
    console.success("Practice pots checked.");

    Ok(())
}

/// Let a practice pot buy again after its drop limit.
#[command("pilot:unlock")]
async fn unlock(size: i64, console: &mut Console) -> laravel::Result<u8> {
    let question = format!("The {size}% pot hit its drop limit. Let it buy again?");
    if !console.confirm(question).default(false).await? {
        return Ok(1);
    }
    pilot::unlock(size).await?;
    console.success(format!(
        "The {size}% pot can buy again. Its drop limit now counts from today's value."
    ));

    Ok(0)
}

/// Let the fund buy again after it hit its floor and sold everything.
#[command("fund:restart")]
async fn restart(console: &mut Console) -> laravel::Result<u8> {
    let question = "The fund hit its floor and sold everything. Start buying again?";
    if !console.confirm(question).default(false).await? {
        return Ok(1);
    }
    pilot::restart().await?;
    console.success("The fund can buy again. Its floor now counts from today's value.");

    Ok(0)
}

/// Check the Kraken key, balance and order settings. Never trades.
#[command("live:check")]
async fn check_live(console: &mut Console) -> laravel::Result<()> {
    live::rehearse().await?;
    console.success("Kraken accepts the key and a test order. Nothing was bought.");

    Ok(())
}

/// Let the real-money fund buy. The first run also opens it.
#[command("live:start")]
async fn start_live(console: &mut Console) -> laravel::Result<u8> {
    let pounds = broker::limit()? / SCALE;
    let size = Settings::current().await?.size;
    console.line(format!(
        "The limit is £{pounds}. Each buy puts up to {size}% of the fund into Bitcoin, at most £{}.",
        pounds * size / 100
    ));
    if !console
        .confirm("This uses REAL money. Switch it on?")
        .default(false)
        .await?
    {
        return Ok(1);
    }
    live::start().await?;
    console.success("Real trading is on. It checks every five minutes.");

    Ok(0)
}

/// Stop the real-money fund buying. Bitcoin already held is still sold when the rule says so.
#[command("live:pause")]
async fn pause_live(console: &mut Console) -> laravel::Result<()> {
    live::pause().await?;
    console.success("Real buying is paused.");

    Ok(())
}

/// Emergency stop: sell all the fund's Bitcoin and stay out.
#[command("live:stop")]
async fn stop_live(console: &mut Console) -> laravel::Result<()> {
    live::stop().await?;
    console.success("Stopped. Anything not sold yet is tried again every five minutes.");

    Ok(())
}

/// Record that you sold the fund's Bitcoin on Kraken yourself.
#[command("live:record-sale")]
async fn record_sale(
    /// Pounds you received after fees, such as 49.25.
    pounds: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let received = kraken::amount(&pounds)?;
    let question = format!("Did you sell all of the fund's Bitcoin yourself for £{pounds} after fees?");
    if !console.confirm(question).default(false).await? {
        return Ok(1);
    }
    live::record_sale(received).await?;
    console.success("Recorded. Buying stays off until you run live:start.");

    Ok(0)
}

/// Allow real trading again after it halted itself.
#[command("live:clear")]
async fn clear_live(console: &mut Console) -> laravel::Result<u8> {
    console.line("This accepts Kraken's records as correct. An order Kraken doesn't show is treated as never placed.");
    if !console
        .confirm("Have you checked your orders on Kraken?")
        .default(false)
        .await?
    {
        return Ok(1);
    }
    live::clear().await?;
    console.success("Cleared. Buying stays off until you run live:start.");

    Ok(0)
}

/// Load years of past prices from Kraken's own archives. Safe to run again, and carries on if it stopped partway.
#[command("prices:import")]
async fn import_prices(
    /// Coins to load, in pounds, dollars and euros where Kraken has them.
    #[arg(long, default_value = "BTC,ETH,SOL,XRP")]
    coins: String,
    /// Read files such as XBTGBP_1440.csv from this folder instead of downloading them.
    #[arg(long)]
    folder: Option<PathBuf>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let names = portfolio::names().await?;
    let markets: Vec<_> = coins
        .split(',')
        .map(portfolio::code)
        .flat_map(|coin| ["GBP", "USD", "EUR"].map(|currency| names.market(&coin, currency)))
        .flatten()
        .collect();
    if markets.is_empty() {
        console.error("Kraken has no market for those coins.");

        return Ok(1);
    }
    let files: Vec<_> = markets
        .iter()
        .flat_map(|market| {
            [history::DAILY, history::HOURLY]
                .map(|minutes| (format!("{}_{minutes}.csv", market.alt), market.key.as_str(), minutes))
        })
        .collect();

    let loaded = match folder {
        Some(folder) => import_folder(&folder, &files, console).await?,
        None => {
            let mut loaded = 0;
            for archive in archive::archives().await? {
                loaded += import_archive(&archive, &files, console).await?;
            }
            loaded
        }
    };
    if loaded == 0 {
        console.error("None of those prices were there. Nothing was loaded.");

        return Ok(1);
    }

    for (name, pair, minutes) in &files {
        // Kraken allows about one public question a second.
        match history::top_up(pair, *minutes).await {
            Ok(true) => task::sleep(1.second()).await,
            Ok(false) => {}
            Err(error) => console.error(format!("{name}: the latest prices are missing. {error}")),
        }
        let candles = history::saved(pair, *minutes).await?;
        let (Some(first), Some(last)) = (candles.first(), candles.last()) else {
            continue;
        };
        let gaps = history::gaps(&candles, *minutes);
        let mut line = format!(
            "{name}: {} candles, {} to {}",
            candles.len(),
            when(first.start)?,
            when(last.start)?
        );
        if let Some(longest) = gaps.iter().max_by_key(|gap| gap.missing) {
            line += &format!(
                ". {} missing in {} gaps, the longest {} from {}",
                gaps.iter().map(|gap| gap.missing).sum::<i64>(),
                gaps.len(),
                longest.missing,
                when(longest.start)?
            );
        }
        console.line(line);
    }
    console.success("Past prices are loaded. The site keeps them up to date.");

    Ok(0)
}

/// The file's name, Kraken's key for its market, and how many minutes each candle lasts.
type PriceFile<'a> = (String, &'a str, i64);

/// How many of the files were there, counting any loaded before.
async fn import_archive(archive: &Archive, files: &[PriceFile<'_>], console: &mut Console) -> laravel::Result<usize> {
    let entries = archive.entries().await?;
    let mut found = 0;
    for (file, pair, minutes) in files {
        let Some(entry) = entries.iter().find(|entry| entry.name == *file) else {
            continue;
        };
        found += 1;
        let name = format!("{}/{file}", archive.name);
        if !history::is_loaded(&name, entry.checksum).await? {
            let text = archive.read(entry).await?;
            let loaded = history::load(&name, entry.checksum, pair, *minutes, &text).await?;
            say_loaded(&name, loaded, console);
        }
    }

    Ok(found)
}

async fn import_folder(folder: &Path, files: &[PriceFile<'_>], console: &mut Console) -> laravel::Result<usize> {
    let mut found = 0;
    for (file, pair, minutes) in files {
        let path = folder.join(file);
        let size = match tokio::fs::metadata(&path).await {
            Ok(about) => about.len(),
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if size > archive::LARGEST {
            return Err(Error::msg(format!("{file} is too big to be Kraken's prices")));
        }
        found += 1;
        let text = tokio::fs::read_to_string(&path).await?;
        let checksum = archive::checksum(text.as_bytes());
        if !history::is_loaded(file, checksum).await? {
            let loaded = history::load(file, checksum, pair, *minutes, &text).await?;
            say_loaded(file, loaded, console);
        }
    }

    Ok(found)
}

fn say_loaded(name: &str, loaded: history::Loaded, console: &mut Console) {
    // The quarters repeat what the full archive already had.
    if loaded == history::Loaded::default() {
        return;
    }
    let mut line = format!("{name}: {} new", loaded.saved);
    if loaded.refused > 0 {
        line += &format!(", {} lines left out because they make no sense", loaded.refused);
    }
    console.line(line);
}

fn when(time: i64) -> laravel::Result<String> {
    Ok(Timestamp::from_second(time)?.strftime("%Y-%m-%d %H:%M").to_string())
}

async fn set_buying(buying: bool) -> laravel::Result<()> {
    let mut control = Control::find_or_fail(1).await?;
    update!(control { buying: buying }).await?;

    Ok(())
}
