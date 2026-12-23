use laravel::console::{Console, command};
use laravel::model::{create, update};

use crate::models::{Control, User};
use crate::trading::pilot;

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

async fn set_buying(buying: bool) -> laravel::Result<()> {
    let mut control = Control::find_or_fail(1).await?;
    update!(control { buying: buying }).await?;

    Ok(())
}
