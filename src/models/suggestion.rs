use std::collections::BTreeMap;

use laravel::db::Json;
use laravel::model::{create, model};

use super::{Rules, User};
use crate::trading::DAY;

/// Settings the assistant put on one person's Trading page. They change nothing until that person saves them.
#[model]
pub struct Suggestion {
    pub id: i64,
    pub user_id: u64,
    /// The settings it was made from.
    pub before: Rules,
    pub rules: Rules,
    /// The assistant's own words, by setting.
    pub reasons: Json<BTreeMap<String, String>>,
    pub made_at: i64,
}

impl Suggestion {
    /// Replaces this person's last one.
    pub async fn put(
        user_id: u64,
        before: Rules,
        rules: Rules,
        reasons: BTreeMap<String, String>,
    ) -> laravel::Result<()> {
        Suggestion::forget(user_id).await?;
        create!(Suggestion {
            user_id,
            before,
            rules,
            reasons: Json(reasons),
            made_at: laravel::now().timestamp().as_second()
        })
        .await?;

        Ok(())
    }

    /// The one waiting for this person. An old one would undo whatever has been saved since, so that is dropped.
    pub async fn waiting_for(user: &User, now: &Rules) -> laravel::Result<Option<Suggestion>> {
        let made = laravel::now().timestamp().as_second() - 7 * DAY;
        let found = Suggestion::first_where(Suggestion::user_id.eq(user.id) & Suggestion::made_at.gt(made)).await?;

        Ok(found.filter(|one| one.before == *now))
    }

    pub async fn forget(user_id: u64) -> laravel::Result<()> {
        Suggestion::query()
            .filter(Suggestion::user_id.eq(user_id))
            .delete()
            .await?;

        Ok(())
    }
}
