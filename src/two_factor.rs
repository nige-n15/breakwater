//! Six-digit sign-in codes from an authenticator app (TOTP, RFC 6238), and the recovery codes for
//! when the phone is lost.

use hmac::{Hmac, KeyInit, Mac};
use laravel::cookie::Cookie;
use laravel::model::update;
use laravel::prelude::*;
use laravel::{Error, cache};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::Serialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::models::User;

/// Seconds each code lasts.
const STEP: i64 = 30;
/// Codes either side of the current one that still work, for a phone whose clock is slightly out.
const DRIFT: i64 = 1;
/// Wrong codes allowed before a wait, and how long that is in minutes.
const TRIES: u32 = 5;
const WAIT: i64 = 15;
/// Hours a code counts for when someone trades with real money. Staying signed in can last far longer.
const RECENT: i64 = 12;
/// The same for automatic trading's settings. Longer, because a riskier one waits a day before it starts.
const RECENT_FOR_SETTINGS: i64 = 24;
/// Kept by the browser, encrypted, because a session can end long before that.
const TYPED: &str = "code_typed";
const RECOVERY_CODES: usize = 10;
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Debug, PartialEq)]
pub enum Answer {
    Right,
    Wrong,
    TooMany,
}

impl Answer {
    /// What to tell the person, unless the code was right.
    pub fn problem(&self) -> Option<String> {
        match self {
            Answer::Right => None,
            Answer::Wrong => Some("That code didn't work. Wait for the next one, then try again.".into()),
            Answer::TooMany => Some(format!("Too many wrong codes. Try again in {WAIT} minutes.")),
        }
    }
}

/// What an authenticator app needs.
#[derive(Serialize)]
pub struct Setup {
    /// For typing in by hand.
    key: String,
    /// Opens the app when pressed on the phone itself.
    link: String,
    /// The same link as a QR code: an SVG path of one-unit squares, and how many fit across.
    path: String,
    size: i32,
}

pub fn new_key() -> laravel::Result<String> {
    let mut bytes = [0; 20];
    getrandom::fill(&mut bytes).map_err(|_| Error::msg("The server has no random numbers"))?;

    Ok(base32(&bytes))
}

pub fn setup(user: &User, key: &str) -> laravel::Result<Setup> {
    let email: String = user
        .email
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => char::from(byte).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect();
    let link = format!("otpauth://totp/Breakwater:{email}?secret={key}&issuer=Breakwater");
    let code =
        QrCode::encode_text(&link, QrCodeEcc::Medium).map_err(|_| Error::msg("The link is too long for a QR code"))?;
    let size = code.size();
    let path = (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .filter(|&(x, y)| code.get_module(x, y))
        .map(|(x, y)| format!("M{x} {y}h1v1h-1z"))
        .collect();

    Ok(Setup {
        key: key.to_owned(),
        link,
        path,
        size,
    })
}

/// New recovery codes to show once, and the hashes to keep.
pub fn new_recovery_codes() -> laravel::Result<(Vec<String>, Vec<String>)> {
    let codes = (0..RECOVERY_CODES)
        .map(|_| {
            let code = new_key()?;
            Ok(format!("{}-{}", &code[..5], &code[5..10]))
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let hashes = codes.iter().map(|code| hash(&tidy(code))).collect();

    Ok((codes, hashes))
}

/// Goes with the answer when this person has just typed a code that works.
pub fn note_code(user: &User) -> Cookie {
    let now = laravel::now().timestamp().as_second();

    Cookie::new(TYPED, format!("{} {now}", user.id)).max_age(RECENT_FOR_SETTINGS.hours())
}

/// Whether this person typed a code on this device in the last 12 hours. Real trades from the chat need one.
pub fn has_recent_code(request: &Request, user: &User) -> bool {
    typed_within(RECENT, request, user)
}

/// The same in the last 24 hours, for changing automatic trading's settings. Never enough to switch it on.
pub fn has_code_for_settings(request: &Request, user: &User) -> bool {
    typed_within(RECENT_FOR_SETTINGS, request, user)
}

fn typed_within(hours: i64, request: &Request, user: &User) -> bool {
    let typed = request.cookie(TYPED).and_then(|typed| {
        let (id, at) = typed.split_once(' ')?;
        Some((id.parse::<u64>().ok()?, at.parse::<i64>().ok()?))
    });
    let age = |at: i64| laravel::now().timestamp().as_second() - at;

    user.has_two_factor() && typed.is_some_and(|(id, at)| id == user.id && age(at) <= hours * 3_600)
}

/// Checks a code from the app, or a recovery code, and uses it up.
pub async fn check(user: &User, code: &str) -> laravel::Result<Answer> {
    let tries = format!("two-factor:tries:{}", user.id);
    // One at a time, so two requests can't both use the same code or slip past the limit.
    cache::lock(&format!("two-factor:{}", user.id), 10.seconds())?
        .block(5.seconds())
        .get(async || {
            let wrong = cache::get::<u32>(&tries).await?.unwrap_or(0);
            if wrong >= TRIES {
                return Ok(Answer::TooMany);
            }
            if use_up(user.id, &tidy(code)).await? {
                cache::forget(&tries).await?;
                return Ok(Answer::Right);
            }
            cache::put(&tries, &(wrong + 1), WAIT.minutes()).await?;
            if wrong + 1 >= TRIES {
                tracing::warn!(user = user.id, "Too many wrong sign-in codes");
                return Ok(Answer::TooMany);
            }

            Ok(Answer::Wrong)
        })
        .await
}

async fn use_up(id: u64, code: &str) -> laravel::Result<bool> {
    let mut user = User::find_or_fail(id).await?;
    let Some(key) = &user.two_factor_key else {
        return Ok(false);
    };
    let now = laravel::now().timestamp().as_second().div_euclid(STEP);
    if code.len() == 6
        && let Ok(code) = code.parse::<u32>()
    {
        let key = unbase32(key).ok_or_else(|| Error::msg("A saved two-factor key can't be read"))?;
        let unused = |step: &i64| user.two_factor_step.is_none_or(|last| *step > last);
        let mut steps = (now - DRIFT..=now + DRIFT).filter(unused);
        let Some(step) = steps.find(|&step| totp(&key, step) == code) else {
            return Ok(false);
        };
        update!(user {
            two_factor_step: Some(step)
        })
        .await?;
        return Ok(true);
    }

    let mut left = user.recovery_codes.as_deref().cloned().unwrap_or_default();
    let before = left.len();
    let hash = hash(code);
    left.retain(|saved| *saved != hash);
    if left.len() == before {
        return Ok(false);
    }
    update!(user { recovery_codes: left }).await?;

    Ok(true)
}

/// People add spaces and dashes, and phones add capitals.
fn tidy(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|letter| letter.to_ascii_uppercase())
        .collect()
}

fn hash(code: &str) -> String {
    Sha256::digest(code).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn totp(key: &[u8], step: i64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("any key length works");
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let at = usize::from(digest[19] & 15);
    let number = u32::from_be_bytes([digest[at], digest[at + 1], digest[at + 2], digest[at + 3]]);

    (number & 0x7fff_ffff) % 1_000_000
}

fn base32(bytes: &[u8]) -> String {
    let bits: Vec<u8> = bytes
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |at| byte >> at & 1))
        .collect();

    bits.chunks(5)
        .map(|five| {
            let index = (0..5).fold(0, |all, at| all << 1 | five.get(at).copied().unwrap_or(0));
            char::from(ALPHABET[usize::from(index)])
        })
        .collect()
}

fn unbase32(text: &str) -> Option<Vec<u8>> {
    let bits = text
        .bytes()
        .map(|letter| ALPHABET.iter().position(|&one| one == letter))
        .collect::<Option<Vec<usize>>>()?
        .into_iter()
        .flat_map(|five| (0..5).rev().map(move |at| (five >> at & 1) as u8))
        .collect::<Vec<u8>>();

    Some(
        bits.as_chunks::<8>()
            .0
            .iter()
            .map(|eight| eight.iter().fold(0, |all, bit| all << 1 | bit))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples in RFC 6238, cut to six digits, and in RFC 4648.
    #[test]
    fn matches_the_published_examples() {
        for (time, code) in [
            (59, 287_082),
            (1_111_111_109, 81_804),
            (1_234_567_890, 5_924),
            (20_000_000_000_i64, 353_130),
        ] {
            assert_eq!(totp(b"12345678901234567890", time / STEP), code);
        }
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(unbase32("MZXW6YTBOI").unwrap(), b"foobar");
        assert_eq!(unbase32("not base32"), None);
    }
}
