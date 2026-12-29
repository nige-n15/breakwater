use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::ai::{painter, watcher};
use crate::models::{
    Bot, Briefing, Desk, DeskTrade, Fund, LiveLimit, Order, Settings, Trader, TraderOrder, User, Watch,
};
use crate::trading::markets::{self, CURRENCIES};
use crate::trading::portfolio::{self, Asset, Fill, OpenOrder, Origin};
use crate::trading::{CHECK_MINUTES, broker, kraken, posts};

const SCALE: f64 = crate::trading::SCALE as f64;

#[derive(Clone, Serialize)]
struct Day {
    day: i64,
    close: f64,
    average: f64,
}

#[derive(Serialize)]
struct Signal {
    #[serde(flatten)]
    day: Day,
    rising: bool,
}

#[derive(Serialize)]
struct BotView {
    id: i64,
    name: String,
    start: f64,
    value: f64,
    since: i64,
}

#[derive(Serialize)]
struct TradeView {
    id: i64,
    size: i64,
    time: i64,
    side: String,
    amount: f64,
    fee: f64,
}

/// Every setting that can trigger or hold back a trade, taken from the code that uses it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Rules {
    average_days: i64,
    check_minutes: i64,
    max_loss: i64,
    real: RealRules,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RealRules {
    size: i64,
    limit: Option<f64>,
    buy_slip_percent: f64,
    sell_slip_percent: f64,
    buys_per_day: i64,
}

#[derive(Serialize)]
struct LiveView {
    start: f64,
    value: f64,
    cash: f64,
    bitcoin: f64,
    floor: f64,
    since: i64,
    updated: i64,
    stale: bool,
    buying: bool,
    stopped: bool,
    /// Why trading halted, or why the last check failed.
    problem: Option<String>,
    halted: bool,
    trades: Vec<TradeView>,
}

/// Automatic trading with real money, and anything about it that needs a person.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AutomaticView {
    /// Whether any live bot is on, and how many are.
    on: bool,
    count: usize,
    lost_out: bool,
    halted: Option<String>,
    problem: Option<String>,
    /// Orders nobody has said they checked on Kraken, newest first.
    unchecked: Vec<Unchecked>,
    /// Riskier settings that start later, so whoever didn't ask for them can cancel.
    waiting: Vec<WaitingView>,
}

#[derive(Serialize)]
struct WaitingView {
    bot: i64,
    name: String,
    at: i64,
}

#[derive(Serialize)]
struct Unchecked {
    id: i64,
    time: i64,
    side: String,
    name: String,
    amount: String,
}

/// Practice trades someone asked the assistant for.
#[derive(Serialize)]
struct DeskView {
    start: f64,
    value: f64,
    cash: f64,
    bitcoin: f64,
    since: i64,
    trades: Vec<TradeView>,
}

/// What the desk shows, shared by everyone.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WatchView {
    currency: String,
    currencies: [&'static str; 3],
    coins: Vec<String>,
    commenting: bool,
    /// False without a Claude key or a Kraken account.
    can_comment: bool,
    /// False without a key for X.
    can_show_posts: bool,
    /// False without the keys for pictures.
    can_paint: bool,
}

/// The person's own Kraken account. Only there when a key is set.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountView {
    /// `None` until the first check finishes.
    checked: Option<i64>,
    stale: bool,
    problem: Option<String>,
    total: f64,
    cash: f64,
    coins: f64,
    assets: Vec<AssetView>,
    orders: Vec<OpenOrderView>,
    trades: Vec<FillView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetView {
    code: String,
    name: String,
    amount: f64,
    in_orders: f64,
    locked: f64,
    value: Option<f64>,
    paid: Option<f64>,
}

#[derive(Serialize)]
struct OpenOrderView {
    id: String,
    code: String,
    name: String,
    quote: String,
    side: String,
    kind: String,
    amount: f64,
    filled: f64,
    price: Option<f64>,
    limit: Option<f64>,
    /// What it could trade at now.
    now: Option<f64>,
    borrowed: bool,
    placed: i64,
    text: String,
}

#[derive(Serialize)]
struct FillView {
    id: String,
    code: String,
    time: i64,
    name: String,
    quote: String,
    side: String,
    amount: f64,
    price: f64,
    cost: f64,
    fee: f64,
    origin: Option<Origin>,
}

#[laravel::auth::page(home)]
pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let now = laravel::now().timestamp().as_second();
    let settings = Settings::current().await?;
    let (signal, market) = market(settings.average_days as usize).await?;
    let bots = Bot::query().order_by(Bot::id).get().await?;

    Ok(inertia::render(
        "Home",
        props! {
            name => &user.name,
            colours => &user.colours,
            account => account_view(now).await?,
            watch => watch_view().await?,
            briefings => Briefing::query().order_by(Briefing::id.desc()).limit(6).get().await?,
            live => live_view(now, &settings).await?,
            automatic => automatic_view().await?,
            desk => desk_view().await?,
            rules => rules(&settings)?,
            canChange => !user.read_only,
            signal => signal,
            market => market,
            bots => bots
                .into_iter()
                .map(|bot| BotView {
                    id: bot.id,
                    start: money(bot.capital),
                    value: money(bot.value),
                    since: bot.started_at,
                    name: bot.name,
                })
                .collect::<Vec<_>>(),
        },
    ))
}

fn rules(settings: &Settings) -> laravel::Result<Rules> {
    let percent = |hundredths: i128| hundredths as f64 / 100.0;

    Ok(Rules {
        average_days: settings.average_days,
        check_minutes: CHECK_MINUTES,
        max_loss: settings.max_loss,
        real: RealRules {
            size: settings.size,
            limit: broker::limit().ok().map(money),
            buy_slip_percent: percent(settings.buy_slip.into()),
            sell_slip_percent: percent(settings.sell_slip.into()),
            buys_per_day: settings.buys_per_day,
        },
    })
}

async fn live_view(now: i64, settings: &Settings) -> laravel::Result<Option<LiveView>> {
    let Some(fund) = Fund::find(1).await? else {
        return Ok(None);
    };
    let orders = Order::query()
        .filter(Order::filled.gt(0))
        .order_by(Order::id.desc())
        .limit(20)
        .get()
        .await?;
    let trades = orders.iter().map(|order| TradeView {
        id: order.id,
        size: settings.size,
        time: order.sent_at,
        side: if order.side == "buy" { "Buy" } else { "Sell" }.into(),
        amount: money(order.cost),
        fee: money(order.fee),
    });

    Ok(Some(LiveView {
        start: money(fund.capital),
        value: money(fund.value),
        cash: money(fund.cash),
        bitcoin: (money(fund.value) - money(fund.cash)).max(0.0),
        floor: money(settings.floor(fund.floor_from)),
        since: fund.started_at,
        updated: fund.marked_at,
        stale: now - fund.marked_at > 900,
        buying: fund.buying,
        stopped: fund.stopped,
        halted: fund.halted.is_some(),
        problem: fund.halted.or(fund.problem),
        trades: trades.collect(),
    }))
}

async fn automatic_view() -> laravel::Result<AutomaticView> {
    let all = Trader::live().await?;
    let limit = LiveLimit::current().await?;
    let mut problems: Vec<String> = Vec::new();
    for one in &all {
        if let Some(problem) = &one.problem
            && !problems.contains(problem)
        {
            problems.push(problem.clone());
        }
    }
    let unchecked = TraderOrder::query()
        .filter(TraderOrder::seen.eq(false) & TraderOrder::filled.gt(0))
        .order_by(TraderOrder::id.desc())
        .limit(5)
        .get()
        .await?;

    Ok(AutomaticView {
        on: all.iter().any(|one| one.buying),
        count: all.iter().filter(|one| one.buying).count(),
        lost_out: limit.lost_out || all.iter().any(|one| one.lost_out),
        halted: all.iter().find_map(|one| one.halted.clone()),
        problem: (!problems.is_empty()).then(|| problems.join(" ")),
        unchecked: unchecked
            .into_iter()
            .map(|order| Unchecked {
                id: order.id,
                time: order.sent_at,
                side: order.side,
                name: portfolio::friendly(&order.coin),
                amount: markets::money(order.pounds, "GBP", 2),
            })
            .collect(),
        waiting: all
            .iter()
            .filter_map(|one| {
                Some(WaitingView {
                    bot: one.id,
                    name: one.name.clone(),
                    at: one.waiting()?.1,
                })
            })
            .collect(),
    })
}

async fn watch_view() -> laravel::Result<WatchView> {
    let watch = Watch::current().await?;

    Ok(WatchView {
        currency: watch.currency,
        currencies: CURRENCIES,
        coins: watch.coins.to_vec(),
        commenting: watch.commenting,
        can_comment: watcher::is_set_up(),
        can_show_posts: posts::is_set_up(),
        can_paint: painter::is_set_up(),
    })
}

/// What the timer last fetched, like everything else on this page.
async fn account_view(now: i64) -> laravel::Result<Option<AccountView>> {
    let Some(snapshot) = portfolio::saved().await? else {
        return Ok(None);
    };
    let checked = snapshot.account.as_ref().map(|account| account.checked_at);
    let (total, assets, orders, trades) = snapshot
        .account
        .map(|account| (account.total, account.assets, account.orders, account.trades))
        .unwrap_or_default();

    let cash: i64 = assets
        .iter()
        .filter(|asset| CURRENCIES.contains(&asset.code.as_str()))
        .filter_map(|asset| asset.value)
        .sum();

    Ok(Some(AccountView {
        checked,
        stale: checked.is_some_and(|checked| now - checked > 600),
        problem: snapshot.problem,
        total: money(total),
        cash: money(cash),
        coins: money(total - cash),
        assets: assets.into_iter().map(asset_view).collect(),
        orders: orders.into_iter().map(open_order_view).collect(),
        trades: trades.into_iter().take(20).map(fill_view).collect(),
    }))
}

fn asset_view(asset: Asset) -> AssetView {
    AssetView {
        amount: money(asset.amount),
        in_orders: money(asset.in_orders),
        locked: money(asset.locked),
        value: asset.value.map(money),
        paid: asset.paid.map(money),
        code: asset.code,
        name: asset.name,
    }
}

fn open_order_view(order: OpenOrder) -> OpenOrderView {
    OpenOrderView {
        amount: money(order.amount),
        filled: money(order.filled),
        price: order.price.map(money),
        limit: order.limit.map(money),
        now: order.now.map(money),
        borrowed: order.borrowed,
        placed: order.placed_at,
        id: order.id,
        code: order.code,
        name: order.name,
        quote: order.quote,
        side: order.side,
        kind: order.kind,
        text: order.text,
    }
}

fn fill_view(trade: Fill) -> FillView {
    FillView {
        time: trade.time,
        amount: money(trade.amount),
        price: money(trade.price),
        cost: money(trade.cost),
        fee: money(trade.fee),
        origin: trade.origin.filter(|origin| *origin != Origin::Unknown),
        id: trade.id,
        code: trade.code,
        name: trade.name,
        quote: trade.quote,
        side: trade.side,
    }
}

async fn desk_view() -> laravel::Result<Option<DeskView>> {
    let Some(desk) = Desk::find(1).await? else {
        return Ok(None);
    };
    let trades = DeskTrade::query()
        .order_by(DeskTrade::id.desc())
        .limit(20)
        .get()
        .await?;
    let trades = trades.into_iter().map(|trade| TradeView {
        id: trade.id,
        size: 100,
        time: trade.time,
        amount: money(trade.price) * money(trade.quantity),
        fee: money(trade.fee),
        side: trade.side,
    });

    Ok(Some(DeskView {
        start: money(desk.capital),
        value: money(desk.value),
        cash: money(desk.cash),
        bitcoin: money(desk.value - desk.cash),
        since: desk.started_at,
        trades: trades.collect(),
    }))
}

/// What the timer last fetched. Opening the page never calls Kraken.
async fn market(average: usize) -> laravel::Result<(Option<Signal>, Vec<Day>)> {
    let closes = kraken::saved_closes().await?.unwrap_or_default();
    let days: Vec<Day> = closes
        .windows(average)
        .map(|window| Day {
            day: window[average - 1].0,
            close: money(window[average - 1].1),
            average: window.iter().map(|(_, close)| money(*close)).sum::<f64>() / average as f64,
        })
        .collect();
    let days = days[days.len().saturating_sub(120)..].to_vec();
    // The rule itself decides, so the page can never disagree with the pots.
    let prices: Vec<i64> = closes.iter().map(|(_, close)| *close).collect();
    let rising = crate::trading::account::rising(&prices, average);

    Ok((days.last().cloned().map(|day| Signal { day, rising }), days))
}

fn money(amount: i64) -> f64 {
    amount as f64 / SCALE
}
