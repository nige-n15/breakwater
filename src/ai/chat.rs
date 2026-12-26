//! One person's saved chat, as the page shows it, and the two ways it moves forward.

use std::collections::{HashMap, HashSet};

use laravel::ai::{
    self, Agent, Decision, Decisions, FinishReason, Message, Participant, Response, Role, ToolCall, ToolOutput,
    ToolResult,
};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::{cache, db, task};
use serde::Serialize;

use super::assistant::{Assistant, describe, uses_real_money};
use super::news::Source;
use crate::models::User;
use crate::trading::exits;

/// Seconds a trade waits for Yes. After that the price may have moved too far.
const APPROVE_WITHIN: i64 = 600;
/// Messages shown when a saved chat is opened.
const SHOWN: u64 = 100;
/// Shown after every real order, whatever the assistant says about it.
const CHECK_KRAKEN: &str = "\
CHECK THIS YOURSELF ON KRAKEN NOW. This was a real order with real money, and this website or its assistant can get \
it wrong. Sign in to Kraken and look at your orders and trades. Make sure the coin, the amount and the price are what \
you agreed to, and that nothing else was traded. If anything is different, or the order isn't there, deal with it on \
Kraken straight away. Don't rely on this page.";

const ALREADY_SENT: &str = "\
You already said Yes to this stop-loss or take-profit, but this website stopped before it could say what happened. \
Press Yes to find out. It won't be sent again.";

#[derive(Default, Serialize)]
pub struct Chat {
    pub conversation: Option<String>,
    pub messages: Vec<Line>,
    /// Trades waiting for this person to press Yes or No.
    pub waiting: Vec<Waiting>,
    /// Why the last question wasn't answered.
    pub problem: Option<String>,
}

#[derive(Serialize)]
pub struct Line {
    pub id: i64,
    pub mine: bool,
    pub text: String,
    /// Written by the server after a real order, not by the assistant.
    pub warning: bool,
    /// Where the news in an answer came from, taken from the search and not from the assistant.
    pub sources: Vec<Source>,
    /// Whether it has just put settings on the person's Trading page, so the page can link there.
    pub suggested: bool,
}

#[derive(Serialize)]
pub struct Waiting {
    pub id: String,
    pub text: String,
    pub real: bool,
}

#[derive(db::FromRow)]
struct Conversation {
    id: String,
}

#[derive(db::FromRow)]
struct Row {
    id: i64,
    payload: String,
    created_at: Timestamp,
}

struct Saved {
    id: i64,
    sent: Timestamp,
    message: Message,
}

impl Chat {
    /// This person's latest chat.
    pub async fn latest(user: &User) -> laravel::Result<Chat> {
        let (kind, id) = user.participant_identity();
        let latest = db::table("agent_conversations")
            .select(["id"])
            .filter(db::col("participant_type").eq(kind))
            .filter(db::col("participant_id").eq(id))
            .order_by(db::col("id").desc())
            .first::<Conversation>()
            .await?;

        match latest {
            Some(latest) => Chat::find(user, &latest.id).await,
            None => Ok(Chat::default()),
        }
    }

    /// 404 for anyone else's chat.
    pub async fn find(user: &User, conversation: &str) -> laravel::Result<Chat> {
        owned(user, conversation).await?;
        let messages = saved(conversation).await?;
        let mut lines = Vec::new();
        let mut warning = None;
        let mut sources = Vec::new();
        let mut suggested = false;
        for Saved { id, message, .. } in &messages {
            // Even a failed order may have reached Kraken. Only one the person refused can't have.
            if message
                .tool_results_iter()
                .any(|result| uses_real_money(&result.name) && !result.denied)
            {
                warning = Some(Line {
                    id: *id,
                    mine: false,
                    text: CHECK_KRAKEN.into(),
                    warning: true,
                    sources: Vec::new(),
                    suggested: false,
                });
            }
            for source in message.tool_results_iter().flat_map(found) {
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
            suggested |= message
                .tool_results_iter()
                .any(|result| result.name == "suggest_trading_settings" && result.is_ok());
            let text = message.text();
            if matches!(message.role, Role::User | Role::Assistant) && !text.trim().is_empty() {
                let mine = message.role == Role::User;
                let sources = std::mem::take(&mut sources);
                let line = Line {
                    id: *id,
                    mine,
                    text,
                    warning: false,
                    sources: if mine { Vec::new() } else { sources },
                    suggested: std::mem::take(&mut suggested) && !mine,
                };
                // After what the assistant says about the order, so it is the last thing read.
                let order = if mine {
                    [warning.take(), Some(line)]
                } else {
                    [Some(line), warning.take()]
                };
                lines.extend(order.into_iter().flatten());
            }
        }
        lines.extend(warning);

        Ok(Chat {
            conversation: Some(conversation.to_owned()),
            messages: lines,
            waiting: waiting(user, &messages).await?,
            problem: None,
        })
    }
}

fn found(result: &ToolResult) -> Vec<Source> {
    let output = match &result.output {
        ToolOutput::Json(output) if result.name == "search_news" && result.is_ok() => output,
        _ => return Vec::new(),
    };

    serde_json::from_value(output["sources"].clone()).unwrap_or_default()
}

async fn owned(user: &User, conversation: &str) -> laravel::Result<()> {
    let (kind, id) = user.participant_identity();
    let found = db::table("agent_conversations")
        .select(["id"])
        .filter(db::col("id").eq(conversation))
        .filter(db::col("participant_type").eq(kind))
        .filter(db::col("participant_id").eq(id))
        .first::<Conversation>()
        .await?;

    laravel::abort_if(found.is_none(), 404)
}

async fn saved(conversation: &str) -> laravel::Result<Vec<Saved>> {
    let rows = db::table("agent_conversation_messages")
        .select(["id", "payload", "created_at"])
        .filter(db::col("conversation_id").eq(conversation))
        .order_by(db::col("id").desc())
        .limit(SHOWN)
        .get::<Row>()
        .await?;

    rows.into_iter()
        .rev()
        .map(|row| {
            Ok(Saved {
                id: row.id,
                sent: row.created_at,
                message: serde_json::from_str(&row.payload)?,
            })
        })
        .collect()
}

async fn waiting(user: &User, messages: &[Saved]) -> laravel::Result<Vec<Waiting>> {
    let now = laravel::now().timestamp().as_second();
    let asked = messages.iter().rfind(|saved| saved.message.role == Role::Assistant);
    if asked.is_none_or(|asked| now - asked.sent.as_second() > APPROVE_WITHIN) {
        return Ok(Vec::new());
    }

    let mut waiting = Vec::new();
    for call in unanswered(messages) {
        // The server stopped before the result could be saved here.
        let text = if exits::was_sent(user.id, &call.id).await? {
            Some(ALREADY_SENT.to_owned())
        } else {
            describe(&call.name, &call.arguments).await?
        };
        if let Some(text) = text {
            waiting.push(Waiting {
                text,
                real: uses_real_money(&call.name),
                id: call.id.clone(),
            });
        }
    }

    Ok(waiting)
}

/// Tools the assistant's last message asked for that have no result yet.
fn unanswered(messages: &[Saved]) -> Vec<&ToolCall> {
    let Some(last) = messages.iter().rposition(|saved| saved.message.role == Role::Assistant) else {
        return Vec::new();
    };
    let answered: HashSet<&str> = messages[last..]
        .iter()
        .flat_map(|saved| saved.message.tool_results_iter())
        .map(|result| result.id.as_str())
        .collect();

    messages[last]
        .message
        .tool_calls()
        .filter(|call| !answered.contains(call.id.as_str()))
        .collect()
}

/// One step forward in a chat.
pub enum Turn {
    Ask(String),
    /// Yes or no for each trade that is waiting.
    Answer(HashMap<String, bool>),
}

/// Runs on its own, so closing the browser can't stop a trade or an answer halfway. The lock stops a
/// second tab or a double press from approving the same trade twice.
pub async fn take(user: User, assistant: Assistant, conversation: Option<String>, turn: Turn) -> laravel::Result<Chat> {
    task::spawn(async move {
        let lock = cache::lock(&format!("chat:{}", user.id), 5.minutes())?;

        lock.get(async || turn.run(&user, &assistant, conversation.as_deref()).await)
            .await?
            .ok_or_else(|| laravel::abort_with(409, "Your last question is still being answered."))
    })
    .await?
}

impl Turn {
    async fn run(self, user: &User, assistant: &Assistant, conversation: Option<&str>) -> laravel::Result<Chat> {
        let answering = matches!(self, Turn::Answer(_));
        let result = match self {
            Turn::Ask(question) => ask(user, assistant, conversation, question).await,
            Turn::Answer(answers) => answer(user, assistant, conversation.unwrap_or_default(), answers).await,
        };
        let result = match result {
            Ok(response) => turn_down(user, assistant, response).await,
            Err(error) => Err(error),
        };

        let (conversation, problem) = match result {
            Ok(response) => (response.conversation_id.clone(), unfinished(&response)),
            Err(error) if error.status().is_client_error() => return Err(error),
            Err(error) => {
                laravel::report(error);
                let problem = if answering {
                    "Something went wrong after you answered. Look at the trades on this page to see what happened."
                } else {
                    "The assistant can't answer just now. Try again in a few minutes, or press New chat."
                };
                (conversation.map(str::to_owned), Some(problem))
            }
        };
        let chat = match conversation {
            Some(id) => Chat::find(user, &id).await?,
            None => Chat::default(),
        };

        Ok(Chat {
            problem: problem.map(str::to_owned),
            ..chat
        })
    }
}

async fn ask(
    user: &User,
    assistant: &Assistant,
    conversation: Option<&str>,
    question: String,
) -> laravel::Result<Response> {
    // A trade nobody answered is dropped first. Claude refuses a chat with a tool left hanging.
    if let Some(id) = conversation {
        owned(user, id).await?;
        loop {
            let messages = saved(id).await?;
            let waiting = unanswered(&messages);
            if waiting.is_empty() {
                break;
            }
            let mut decisions = Decisions {
                fallback: Some(Decision::Reject { reason: None }),
                ..Decisions::new()
            };
            for call in waiting {
                // Too late to drop this one, so find out what happened to it.
                if exits::was_sent(user.id, &call.id).await? {
                    decisions = decisions.with(call.id.clone(), Decision::approve());
                }
            }
            assistant.clone().for_user(user).resume(id).approvals(decisions).await?;
        }
    }

    assistant
        .clone()
        .for_user(user)
        .conversation(conversation)
        .prompt(question)
        .await
}

/// Says no for the person to any trade that can't work, and has the assistant tell them why.
async fn turn_down(user: &User, assistant: &Assistant, mut response: Response) -> laravel::Result<Response> {
    for _ in 0..3 {
        let mut reasons = assistant.turn_down(&response.pending_approvals).await;
        let (Some(conversation), false) = (response.conversation_id.clone(), reasons.is_empty()) else {
            break;
        };
        // They can only be answered together.
        let decisions = response
            .pending_approvals
            .iter()
            .fold(Decisions::new(), |decisions, request| {
                let reason = reasons.remove(&request.id).unwrap_or_else(|| {
                    "Another request made with it can't be done. Make this one again on its own.".into()
                });

                decisions.with(
                    request.id.clone(),
                    Decision::reject(format!("They weren't asked, and nothing was done. {reason}")),
                )
            });
        response = assistant
            .clone()
            .for_user(user)
            .resume(conversation)
            .approvals(decisions)
            .await?;
    }

    Ok(response)
}

/// `answers` must match exactly what is waiting, so nothing is approved that wasn't on the screen.
async fn answer(
    user: &User,
    assistant: &Assistant,
    conversation: &str,
    answers: HashMap<String, bool>,
) -> laravel::Result<Response> {
    let waiting = Chat::find(user, conversation).await?.waiting;
    let same = waiting.len() == answers.len() && waiting.iter().all(|trade| answers.contains_key(&trade.id));
    if waiting.is_empty() || !same {
        return Err(laravel::abort_with(
            409,
            "That trade is no longer waiting. Please ask again.",
        ));
    }

    let mut decisions = Decisions::new();
    for (id, yes) in answers {
        tracing::info!(user = user.id, call = id, yes, "Trade answered in the chat");
        // One already sent can't be refused any more. Yes only looks it up.
        let decision = if yes || exits::was_sent(user.id, &id).await? {
            Decision::approve()
        } else {
            Decision::reject("The person pressed No, so nothing was traded.")
        };
        decisions = decisions.with(id, decision);
    }

    assistant
        .clone()
        .for_user(user)
        .resume(conversation)
        .approvals(decisions)
        .await
}

fn unfinished(response: &Response) -> Option<&'static str> {
    if response.finish_reason == FinishReason::ContentFilter {
        return Some("The assistant can't help with that one. Try asking in a different way.");
    }

    (response.output.trim().is_empty() && !response.is_awaiting_approval())
        .then_some("The assistant didn't finish its answer. Please ask again.")
}

/// Chats nobody has used for three months.
pub async fn prune() -> laravel::Result<()> {
    ai::prune_conversations(90.days()).await?;

    Ok(())
}
