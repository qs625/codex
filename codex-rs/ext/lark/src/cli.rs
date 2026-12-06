//! Pure command construction for the local `lark-cli`.
//!
//! Every tool call is translated into a `lark-cli` argv here. The argv builders
//! are deliberately pure so they can be unit-tested without executing the CLI.
//! The sending identity is fixed per server process from `LARK_AS` and is never
//! accepted from a tool argument.

use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;

pub const DEFAULT_IDENTITY: &str = "bot";

/// Sending identity for this server process.
///
/// Fixed from `LARK_AS` at startup; only `bot` and `user` are accepted, and any
/// other value falls back to `bot`. Tool arguments can never override it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    Bot,
    User,
}

impl Identity {
    pub fn from_env_value(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("user") => Identity::User,
            Some("bot") | None | Some("") => Identity::Bot,
            Some(_) => Identity::Bot,
        }
    }

    pub fn from_env() -> Self {
        let raw = std::env::var("LARK_AS").ok();
        let identity = Self::from_env_value(raw.as_deref());
        if raw
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| value != "bot" && value != "user")
        {
            tracing::warn!("ignoring unsupported LARK_AS value; defaulting to bot");
        }
        identity
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Identity::Bot => "bot",
            Identity::User => "user",
        }
    }
}

/// Content shape for a send/reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageBody {
    Text(String),
    Markdown(String),
}

/// Ordering for message listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageOrder {
    Asc,
    Desc,
}

impl MessageOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageOrder::Asc => "asc",
            MessageOrder::Desc => "desc",
        }
    }
}

/// Recipient for a new message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipient {
    ChatId(String),
    UserId(String),
}

pub const DEFAULT_LIST_LIMIT: usize = 20;
pub const MAX_LIST_LIMIT: usize = 50;

/// Clamp a requested limit into `1..=MAX_LIST_LIMIT`, defaulting to
/// `DEFAULT_LIST_LIMIT`.
pub fn clamp_limit(requested: Option<usize>) -> usize {
    requested
        .unwrap_or(DEFAULT_LIST_LIMIT)
        .clamp(1, MAX_LIST_LIMIT)
}

fn base_argv(subcommand: &[&str], identity: Identity) -> Vec<String> {
    let mut argv: Vec<String> = vec!["lark-cli".to_string()];
    argv.extend(subcommand.iter().map(|part| (*part).to_string()));
    argv.push("--as".to_string());
    argv.push(identity.as_str().to_string());
    argv.push("--format".to_string());
    argv.push("json".to_string());
    argv
}

fn push_body(argv: &mut Vec<String>, body: &MessageBody) {
    match body {
        MessageBody::Text(text) => {
            argv.push("--text".to_string());
            argv.push(text.clone());
        }
        MessageBody::Markdown(markdown) => {
            argv.push("--markdown".to_string());
            argv.push(markdown.clone());
        }
    }
}

/// `lark_send_message` -> `lark-cli im +messages-send`.
pub fn send_message_argv(
    identity: Identity,
    recipient: &Recipient,
    body: &MessageBody,
) -> Vec<String> {
    let mut argv = base_argv(&["im", "+messages-send"], identity);
    match recipient {
        Recipient::ChatId(chat_id) => {
            argv.push("--chat-id".to_string());
            argv.push(chat_id.clone());
        }
        Recipient::UserId(user_id) => {
            argv.push("--user-id".to_string());
            argv.push(user_id.clone());
        }
    }
    push_body(&mut argv, body);
    argv
}

/// `lark_reply_message` -> `lark-cli im +messages-reply`.
pub fn reply_message_argv(
    identity: Identity,
    message_id: &str,
    body: &MessageBody,
    reply_in_thread: bool,
) -> Vec<String> {
    let mut argv = base_argv(&["im", "+messages-reply"], identity);
    argv.push("--message-id".to_string());
    argv.push(message_id.to_string());
    if reply_in_thread {
        argv.push("--reply-in-thread".to_string());
    }
    push_body(&mut argv, body);
    argv
}

/// `lark_list_messages` -> `lark-cli im +chat-messages-list`.
pub fn list_messages_argv(
    identity: Identity,
    chat_id: &str,
    limit: usize,
    order: MessageOrder,
) -> Vec<String> {
    let mut argv = base_argv(&["im", "+chat-messages-list"], identity);
    argv.push("--chat-id".to_string());
    argv.push(chat_id.to_string());
    argv.push("--page-size".to_string());
    argv.push(limit.to_string());
    argv.push("--order".to_string());
    argv.push(order.as_str().to_string());
    argv
}

/// `lark_search_messages` -> `lark-cli im +messages-search`.
pub fn search_messages_argv(identity: Identity, query: &str, limit: usize) -> Vec<String> {
    let mut argv = base_argv(&["im", "+messages-search"], identity);
    argv.push("--query".to_string());
    argv.push(query.to_string());
    argv.push("--page-size".to_string());
    argv.push(limit.to_string());
    argv
}

/// `lark_get_chat` -> `lark-cli im chats get`.
pub fn get_chat_argv(identity: Identity, chat_id: &str) -> Vec<String> {
    let mut argv = base_argv(&["im", "chats", "get"], identity);
    argv.push("--chat-id".to_string());
    argv.push(chat_id.to_string());
    argv
}

/// Build the `lark-cli event consume` argv for the inbound push subscriber.
pub fn event_consume_argv(identity: Identity) -> Vec<String> {
    let mut argv = base_argv(&["event", "consume", "im.message.receive_v1"], identity);
    // `event consume` is NDJSON by default; drop the `--format json` that the
    // shared base adds so we never ask it to pretty-print a stream.
    if let Some(format_idx) = argv.iter().position(|part| part == "--format") {
        argv.drain(format_idx..format_idx + 2);
    }
    argv
}

/// Execute a `lark-cli` argv and parse its JSON stdout.
pub async fn run_json(argv: &[String]) -> Result<Value> {
    let (program, args) = argv
        .split_first()
        .context("lark-cli argv must not be empty")?;
    let output = tokio::process::Command::new(program)
        .args(args)
        .output()
        .await
        .with_context(|| format!("failed to run {program}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "lark-cli exited with status {}: {}",
            output.status,
            stderr.trim()
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim())
        .with_context(|| format!("failed to parse lark-cli JSON output: {}", stdout.trim()))
}

/// Execute a `lark-cli` argv (used for non-JSON plumbing and tests' dry runs).
pub fn command(argv: &[String]) -> Result<Command> {
    let (program, args) = argv
        .split_first()
        .context("lark-cli argv must not be empty")?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(command)
}
