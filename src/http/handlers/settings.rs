use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};

use crate::models::{Fund, Settings, User, floor};

#[laravel::input]
pub struct Change {
    #[validate(required, between(5, 200), label = "average")]
    average_days: i64,
    #[validate(required, between(5, 100), label = "size of each buy")]
    size: i64,
    #[validate(required, between(5, 90), label = "loss limit")]
    max_loss: i64,
    #[validate(required, between(10, 200))]
    buy_slip: i64,
    #[validate(required, between(50, 1000))]
    sell_slip: i64,
    #[validate(required, between(1, 10), label = "tries at buying")]
    buys_per_day: i64,
}

impl ValidatesRequest for Change {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some_and(|user| !user.read_only))
    }

    /// Saving a loss limit the fund has already passed would sell everything at the next check.
    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let Some(fund) = Fund::find(1).await?.filter(|fund| !fund.stopped) else {
            return Ok(rules);
        };
        let lowest = (5..=90)
            .find(|&loss| fund.value > floor(fund.floor_from, loss))
            .unwrap_or(90);
        let why = "The fund has already lost that much, so this would sell everything. To do that, use Stop and sell.";

        Ok(rules.field("max_loss", [Rule::min_value(lowest).message(why)]))
    }
}

pub async fn update(user: Authenticated<User>, form: Valid<Change>) -> laravel::Result<Redirect> {
    let mut settings = Settings::current().await?;
    let Valid(form) = form;
    update!(settings {
        average_days: form.average_days,
        size: form.size,
        max_loss: form.max_loss,
        buy_slip: form.buy_slip,
        sell_slip: form.sell_slip,
        buys_per_day: form.buys_per_day,
    })
    .await?;
    tracing::info!(
        user = user.id,
        average_days = form.average_days,
        size = form.size,
        max_loss = form.max_loss,
        buy_slip = form.buy_slip,
        sell_slip = form.sell_slip,
        buys_per_day = form.buys_per_day,
        "Trading settings changed"
    );

    Ok(Redirect::back())
}
