//! What the assistant is told, and everything it can do.
//!
//! Tools that trade are marked `approve`, so a person must press Yes before they run. None can buy
//! with real money: that needs two-factor sign-in first, see `docs/roadmap.md`.

use laravel::ai::{self, Agent, Approval, Keep, PendingStep, Prune, Role, Tools};
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{Control, Desk, DeskTrade, Fund, Order, Pot, Settings, Trade, User};
use crate::trading::{CHECK_MINUTES, SCALE, broker, desk, kraken, live, market, pilot, portfolio};

const INSTRUCTIONS: &str = "\
You are the assistant inside Breakwater, a website that trades Bitcoin in pounds on Kraken. The person \
reading may be in their late sixties and new to trading.

How to write:
- Answer the question first, in plain English, usually in two to five short sentences. Explain any trading \
word you have to use.
- Write plain text. The page can't show Markdown, tables or headings. For a list, start each line with \"- \".
- Write money like £49.60 and dates like 3 June.

Where facts come from:
- Get every figure about this website, its trades and Bitcoin's price from your tools, again for each new \
question, because they change. Never guess one or work it out from memory. If a tool fails, say what you \
couldn't find out.
- Say plainly whether something is practice money or real money whenever you mention a balance or a trade.

There are four separate places money can be:
- The person's own Kraken account, if it is connected. This is real money, and it includes every coin, open \
order and trade there, whoever made it. You can only look at it. You can't place, change or cancel an order \
in it, so if they ask you to, say that has to be done on Kraken for now.
- The person's own practice account. You can buy and sell in it when they ask.
- The practice pots. A fixed daily rule trades these to test the rule. You can't trade in them, because that \
would spoil the test.
- The real-money fund, if one has been started. It is a part of the Kraken account that the same rule trades, \
so never add the two together. You can sell everything and stop \
it. You can't buy with real money or start it: that is done from the server's terminal until two-factor \
sign-in is added to the website.

Trading:
- Use a trading tool only when the person clearly asks to buy, sell, open or close. If the amount is missing \
or it isn't clear whether they mean practice or real money, ask first.
- Calling a trading tool doesn't trade. It shows the person exactly what will happen, with Yes and No \
buttons, and it trades only if they press Yes. So don't ask them to confirm in words as well.
- Never say a trade has happened unless the tool's result says so. If a trading tool fails, look at the \
account and orders before saying what happened.
- People with view-only access can't trade. If a tool says so, tell them kindly.

Analysing the market:
- Describe what the price has done and what the rule makes of it. Nobody can know what it will do next, so \
don't predict, and say so if asked to.
- When asked whether to buy or sell, set out the facts on each side, including what could be lost, and leave \
the choice to them. You aren't a financial adviser.

If a question has nothing to do with this website, money or Bitcoin, say briefly that you can't help with it.";

pub struct Assistant {
    can_trade: bool,
}

impl Assistant {
    pub fn new(user: &User) -> Assistant {
        Assistant {
            can_trade: !user.read_only,
        }
    }

    /// Checked again when the tool runs, whatever the page or the model did.
    fn check_can_trade(&self) -> laravel::Result<()> {
        if self.can_trade {
            return Ok(());
        }

        Err(laravel::abort_with(
            403,
            "This person has view-only access, so they can't trade",
        ))
    }

    /// Someone who can't trade is refused at once instead of being asked to approve.
    fn approval(&self) -> Option<Approval> {
        self.can_trade
            .then(|| Approval::required("A person must approve every trade.".to_owned()))
    }
}

#[ai::agent(
    provider = "anthropic",
    model = "claude-opus-5-6",
    // Thinking counts towards this, so it is far longer than any answer.
    max_tokens = 16_000,
    max_steps = 8,
    max_conversation_messages = 60,
    timeout = 2.minutes(),
    cache_instructions,
    cache_tool_definitions,
)]
impl Agent for Assistant {
    // The same for everyone, so the provider can cache it.
    fn instructions(&self) -> String {
        INSTRUCTIONS.into()
    }

    fn tools(&self) -> Tools<Self> {
        ai::tools![
            look_at_accounts,
            look_at_orders,
            analyse_market,
            buy_with_practice_money,
            sell_practice_bitcoin,
            sell_real_bitcoin_and_stop,
        ]
    }

    /// Claude ties its thinking to the exact messages before it, and refuses the chat if those change.
    /// Loading only the latest messages changes them, so no earlier thinking is sent back.
    async fn prepare_step(&self, step: PendingStep) -> laravel::Result<PendingStep> {
        let mut messages = ai::prune_messages(step.messages(), &Prune::new().reasoning(Keep::None));
        let first = messages.iter().position(|message| message.role == Role::User);
        messages.drain(..first.unwrap_or(0));

        Ok(step.with_messages(messages))
    }
}

/// See all the money: the person's own Kraken account with every coin and its value, their practice account, the practice pots, the real-money fund, and the
/// settings and limits the rule uses.
#[ai::tool]
async fn look_at_accounts() -> laravel::Result<Value> {
    let settings = Settings::current().await?;
    let control = Control::find_or_fail(1).await?;
    let pots = Pot::query().order_by(Pot::size).get().await?;
    let practice = match Desk::find(1).await? {
        Some(desk) => json!({
            "started_with_pounds": pounds(desk.capital),
            "value_pounds": pounds(desk.value),
            "cash_pounds": pounds(desk.cash),
            "bitcoin": bitcoin(desk.units),
            "fees_paid_pounds": pounds(desk.fees),
            "valued_at": time(desk.marked_at),
        }),
        None => json!({ "not_used_yet": true, "cash_pounds": pilot::settings()?.capital }),
    };
    let real = Fund::find(1).await?.map(|fund| {
        json!({
            "started_with_pounds": pounds(fund.capital),
            "value_pounds": pounds(fund.value),
            "cash_pounds": pounds(fund.cash),
            "bitcoin": bitcoin(fund.units),
            "fees_paid_pounds": pounds(fund.fees),
            "sells_everything_at_pounds": pounds(settings.floor(fund.floor_from)),
            "may_buy": fund.buying && !fund.stopped && fund.halted.is_none(),
            "stopped": fund.stopped,
            "halted_because": fund.halted,
            "last_check_problem": fund.problem,
            "valued_at": time(fund.marked_at),
        })
    });

    let kraken = match portfolio::latest().await? {
        None => json!({ "connected": false }),
        Some(snapshot) => json!({
            "connected": true,
            "could_not_refresh_because": snapshot.problem,
            "account": snapshot.account.map(|account| json!({
                "checked_at": time(account.checked_at),
                "total_value_pounds": pounds(account.total),
                "total_leaves_out_coins_without_a_known_value": account.assets.iter().any(|asset| asset.value.is_none()),
                "coins_and_cash": account.assets.iter().map(|asset| json!({
                    "code": asset.code, "name": asset.name, "amount": bitcoin(asset.amount),
                    "tied_up_in_open_orders": bitcoin(asset.in_orders),
                    "staked_or_on_hold_so_maybe_not_sellable_now": bitcoin(asset.locked),
                    "value_pounds": asset.value.map(pounds),
                    "paid_pounds_with_fees_or_null_if_unknown": asset.paid.map(pounds),
                })).collect::<Vec<_>>(),
                "open_orders": account.orders.len(),
            })),
        }),
    };

    Ok(json!({
        "own_kraken_account_real_money": kraken,
        "own_practice_account": practice,
        "practice_pots": {
            "buying": control.buying,
            "stopped_at_loss_limit": control.stopped,
            "sell_everything_at_pounds": pounds(settings.floor(control.fund_start)),
            "pots": pots.iter().map(|pot| json!({
                "name": format!("{}% pot", pot.size),
                "started_with_pounds": pounds(pot.capital),
                "value_pounds": pounds(pot.value),
                "cash_pounds": pounds(pot.cash),
                "bitcoin": bitcoin(pot.units),
                "stopped_buying_at_drop_limit": pot.locked,
                "valued_at": time(pot.marked_at),
            })).collect::<Vec<_>>(),
        },
        "real_money_fund": real,
        "rule": {
            "holds_bitcoin_while_last_daily_finish_is_above_average_of_days": settings.average_days,
            "checks_every_minutes": CHECK_MINUTES,
            "sells_everything_after_losing_percent": settings.max_loss,
            "real_buy_size_percent": settings.size,
            "most_real_money_pounds": broker::limit().ok().map(pounds),
            "practice_fee_percent": pilot::settings()?.fee_bps as f64 / 100.0,
        },
    }))
}

/// See orders and trades with their full details, newest first.
#[ai::tool]
pub async fn look_at_orders(
    /// Which money: "kraken" for all open orders and past trades in the person's own Kraken account,
    /// "own_practice" for practice trades the person asked for, "practice_pots" for the rule's practice trades,
    /// or "real_fund" for every order the real-money fund sent, including any that failed.
    #[validate(pattern = "^(kraken|own_practice|practice_pots|real_fund)$")]
    account: String,
    /// One order's number, to see only that order. Leave it out to see the latest. Not used for "kraken".
    order: Option<i64>,
    /// How many to show.
    #[validate(min = 1, max = 50)]
    limit: u64,
) -> laravel::Result<Value> {
    if account == "kraken" {
        return kraken_orders(limit as usize).await;
    }
    let orders: Vec<Value> = match account.as_str() {
        "own_practice" => DeskTrade::query()
            .when(order.is_some(), |query| {
                query.filter(DeskTrade::id.eq(order.unwrap_or_default()))
            })
            .order_by(DeskTrade::id.desc())
            .limit(limit)
            .get()
            .await?
            .iter()
            .map(|trade| {
                json!({
                    "order": trade.id, "time": time(trade.time), "side": trade.side,
                    "bitcoin": bitcoin(trade.quantity), "price_pounds": pounds(trade.price),
                    "amount_pounds": cost(trade.price, trade.quantity), "fee_pounds": pounds(trade.fee),
                    "cash_after_pounds": pounds(trade.cash), "bitcoin_after": bitcoin(trade.units),
                })
            })
            .collect(),
        "practice_pots" => Trade::query()
            .with(Trade::pot)
            .when(order.is_some(), |query| {
                query.filter(Trade::id.eq(order.unwrap_or_default()))
            })
            .order_by(Trade::id.desc())
            .limit(limit)
            .get()
            .await?
            .iter()
            .map(|trade| {
                json!({
                    "order": trade.id, "pot": format!("{}% pot", trade.pot.size), "time": time(trade.time),
                    "side": trade.side, "bitcoin": bitcoin(trade.quantity), "price_pounds": pounds(trade.price),
                    "amount_pounds": cost(trade.price, trade.quantity), "fee_pounds": pounds(trade.fee),
                    "cash_after_pounds": pounds(trade.cash), "bitcoin_after": bitcoin(trade.units),
                })
            })
            .collect(),
        _ => Order::query()
            .when(order.is_some(), |query| {
                query.filter(Order::id.eq(order.unwrap_or_default()))
            })
            .order_by(Order::id.desc())
            .limit(limit)
            .get()
            .await?
            .iter()
            .map(|order| {
                json!({
                    "order": order.id, "time": time(order.sent_at), "side": order.side,
                    "state": match order.state.as_str() {
                        "sent" => "sent, waiting for Kraken to confirm",
                        "done" => "finished",
                        "refused" => "refused by Kraken",
                        _ => "never reached Kraken",
                    },
                    "bitcoin_asked_for": bitcoin(order.volume), "bitcoin_traded": bitcoin(order.filled),
                    "limit_price_pounds": pounds(order.limit_price), "amount_pounds": pounds(order.cost),
                    "fee_pounds": pounds(order.fee),
                })
            })
            .collect(),
    };

    Ok(json!({ "account": account, "orders": orders }))
}

async fn kraken_orders(limit: usize) -> laravel::Result<Value> {
    let Some(snapshot) = portfolio::latest().await? else {
        return Err(laravel::abort_with(422, "No Kraken account is connected"));
    };
    let Some(account) = snapshot.account else {
        return Err(laravel::abort_with(
            422,
            snapshot
                .problem
                .unwrap_or_else(|| "The Kraken account hasn't been read yet".into()),
        ));
    };

    Ok(json!({
        "account": "kraken",
        "checked_at": time(account.checked_at),
        "could_not_refresh_because": snapshot.problem,
        "open_orders": account.orders.iter().map(|order| json!({
            "id": order.id, "placed_at": time(order.placed_at), "side": order.side, "kind": order.kind,
            "coin": order.name, "priced_in": order.quote, "amount": bitcoin(order.amount),
            "amount_traded_so_far": bitcoin(order.filled), "price": order.price.map(bitcoin),
            "second_price": order.limit.map(bitcoin), "uses_borrowed_money": order.borrowed,
            "in_krakens_words": order.text,
        })).collect::<Vec<_>>(),
        "trades": account.trades.iter().take(limit).map(|trade| json!({
            "id": trade.id, "time": time(trade.time), "side": trade.side, "coin": trade.name,
            "amount": bitcoin(trade.amount), "priced_in": trade.quote, "price": bitcoin(trade.price),
            "cost": bitcoin(trade.cost), "fee": bitcoin(trade.fee),
        })).collect::<Vec<_>>(),
        "trades_known": account.trades.len(),
        "older_trades_exist": !account.all_trades,
    }))
}

/// Analyse Bitcoin's price: the latest price in pounds, daily finishes in US dollars, the rule's average,
/// changes over 7, 30 and 90 days, highs and lows, and how much it moves in a day.
#[ai::tool]
async fn analyse_market(
    /// Days to look back over for the highs, lows and daily moves. Use 90 unless the question needs another.
    #[validate(min = 7, max = 300)]
    days: u64,
) -> laravel::Result<Value> {
    let settings = Settings::current().await?;
    let closes = kraken::daily_closes().await?;
    let analysis = market::analyse(&closes, settings.average_days as usize, days as usize);
    // The daily figures are still worth having if the live price can't be fetched.
    let live = kraken::quote().await.ok();

    Ok(json!({
        "price_now_pounds": live.map(|quote| json!({
            "to_buy": pounds(quote.ask), "to_sell": pounds(quote.bid), "at": time(quote.time),
        })),
        "daily_finishes_in_us_dollars": analysis,
    }))
}

/// Buy Bitcoin in the person's own practice account at the current price. No real money is used.
#[ai::tool(sequential, approve = approve_buy)]
async fn buy_with_practice_money(
    assistant: &Assistant,
    /// Whole pounds to spend, fee included.
    #[validate(min = 1, max = 1_000_000)]
    pounds: i64,
) -> laravel::Result<Value> {
    assistant.check_can_trade()?;

    Ok(traded(&desk::buy(pounds).await?))
}

/// Sell all the Bitcoin in the person's own practice account at the current price. No real money is used.
#[ai::tool(sequential, approve = approve_sale)]
async fn sell_practice_bitcoin(assistant: &Assistant) -> laravel::Result<Value> {
    assistant.check_can_trade()?;

    Ok(traded(&desk::sell().await?))
}

/// Sell all of the REAL-money fund's Bitcoin on Kraken and stop real trading. It then stays in cash until
/// someone starts it again from the server's terminal.
#[ai::tool(sequential, approve = approve_sale)]
async fn sell_real_bitcoin_and_stop(assistant: &Assistant) -> laravel::Result<Value> {
    assistant.check_can_trade()?;
    if Fund::find(1).await?.is_none() {
        return Err(laravel::abort_with(422, "No real-money fund has been started"));
    }
    // Runs on its own, so nothing can interrupt a sale.
    task::spawn(live::stop()).await??;
    let fund = Fund::find_or_fail(1).await?;

    Ok(json!({
        "real_trading_stopped": true,
        "bitcoin_still_to_sell": bitcoin(fund.units),
        "note": "If any is left, the website keeps trying to sell it every five minutes.",
        "halted_because": fund.halted,
        "cash_pounds": pounds(fund.cash),
    }))
}

fn approve_buy(assistant: &Assistant, _pounds: &i64) -> Option<Approval> {
    assistant.approval()
}

fn approve_sale(assistant: &Assistant) -> Option<Approval> {
    assistant.approval()
}

/// What the Yes button will do, written here so the model can't describe it wrongly. `None` for tools
/// that never need approval.
pub fn describe(tool: &str, arguments: &Value) -> Option<String> {
    Some(match tool {
        "buy_with_practice_money" => format!(
            "Buy Bitcoin with £{} of practice money, at the price when you press Yes.",
            arguments["pounds"].as_i64()?
        ),
        "sell_practice_bitcoin" => {
            "Sell all the Bitcoin in your practice account, at the price when you press Yes.".into()
        }
        "sell_real_bitcoin_and_stop" => {
            "Sell all the fund's real Bitcoin on Kraken now, and stop real trading. This website can't start it again."
                .into()
        }
        _ => return None,
    })
}

pub fn uses_real_money(tool: &str) -> bool {
    tool == "sell_real_bitcoin_and_stop"
}

fn traded(trade: &DeskTrade) -> Value {
    json!({
        "traded_with": "practice money",
        "order": trade.id,
        "side": trade.side,
        "bitcoin": bitcoin(trade.quantity),
        "price_pounds": pounds(trade.price),
        "amount_pounds": cost(trade.price, trade.quantity),
        "fee_pounds": pounds(trade.fee),
        "cash_after_pounds": pounds(trade.cash),
        "bitcoin_after": bitcoin(trade.units),
    })
}

/// For reading only. Nothing is ever traded from one of these.
fn pounds(amount: i64) -> f64 {
    (amount as f64 / SCALE as f64 * 100.0).round() / 100.0
}

fn cost(price: i64, quantity: i64) -> f64 {
    pounds((i128::from(price) * i128::from(quantity) / i128::from(SCALE)) as i64)
}

fn bitcoin(units: i64) -> String {
    format!("{}.{:08}", units / SCALE, units % SCALE)
}

fn time(seconds: i64) -> String {
    Timestamp::from_second(seconds).map_or_else(|_| String::new(), |time| time.to_string())
}
