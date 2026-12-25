use laravel::auth::{Authenticatable, RememberToken};
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::Serialize;

/// The colours one person has chosen for their own pages. `colours.ts` holds the ones we start with.
/// Rows already saved won't have a colour added here later, so make any new one an `Option`.
#[laravel::input]
#[validate(authenticated)]
#[derive(Clone, Debug, PartialEq, Serialize, db::Json)]
pub struct Colours {
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "button colour")]
    pub main: String,
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "assistant colour")]
    pub accent: String,
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "cash colour")]
    pub cash: String,
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "Bitcoin colour")]
    pub bitcoin: String,
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "Ethereum colour")]
    pub ethereum: String,
    #[validate(required, regex(r"\A#[0-9a-f]{6}\z"), label = "other coins colour")]
    pub other: String,
}

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// Can look at everything but change only their own colours.
    pub read_only: bool,
    /// `None` until they choose some.
    pub colours: Option<Colours>,
    /// Shared with the person's authenticator app. Set while they are still setting it up.
    #[serde(skip)]
    pub two_factor_key: Option<Encrypted<String>>,
    /// When two-step sign-in was turned on.
    pub two_factor_since: Option<Timestamp>,
    /// The last 30 seconds a code was used for, so none works twice.
    #[serde(skip)]
    pub two_factor_step: Option<i64>,
    /// Hashes of the ones not used yet.
    #[serde(skip)]
    pub recovery_codes: Option<Encrypted<Vec<String>>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    pub fn has_two_factor(&self) -> bool {
        self.two_factor_since.is_some()
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            password: "password",
            read_only: true,
        })
    }
}
