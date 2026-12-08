//! Pure command construction for the local `lark-cli`.
//!
//! Every tool call is translated into a `lark-cli` argv here. The argv builders
//! are deliberately pure so they can be unit-tested without executing the CLI.
//! The sending identity is fixed per server process from `LARK_AS` and is never
//! accepted from a tool argument.
//!
//! Message bodies are always passed via `--content` with a JSON payload, never
//! via `--text`/`--markdown`. `lark-cli` treats those two flags as `@file`/`-`
//! capable inputs, so a body starting with `@` would read a local file and a
//! body equal to `-` would read the parent's stdin. JSON `--content` values
//! start with `{` and are treated as literals, closing both holes.

use std::process::Stdio;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;
use serde_json::json;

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

impl MessageBody {
    /// Render this body into `--content`/`--msg-type` arguments.
    ///
    /// Text is sent as `{"text": ...}` with the default `text` message type.
    /// Markdown is sent as a `post` message whose single block is a `md` tag.
    fn push_content_args(&self, argv: &mut Vec<String>) {
        match self {
            MessageBody::Text(text) => {
                let content = json!({ "text": text }).to_string();
                argv.push("--content".to_string());
                argv.push(content);
            }
            MessageBody::Markdown(markdown) => {
                let content = json!({
                    "zh_cn": {
                        "content": [[{ "tag": "md", "text": markdown }]]
                    }
                })
                .to_string();
                argv.push("--msg-type".to_string());
                argv.push("post".to_string());
                argv.push("--content".to_string());
                argv.push(content);
            }
        }
    }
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
/// `DEFAULT_LIST_LIMIT`. A request of `0` (or absent) becomes the default floor
/// of 1 for explicit values and 20 when omitted.
pub fn clamp_limit(requested: Option<usize>) -> usize {
    requested
        .unwrap_or(DEFAULT_LIST_LIMIT)
        .clamp(1, MAX_LIST_LIMIT)
}

fn base_argv(subcommand: &[&str], identity: Identity, with_json_format: bool) -> Vec<String> {
    let mut argv: Vec<String> = vec!["lark-cli".to_string()];
    argv.extend(subcommand.iter().copied().map(str::to_string));
    argv.push("--as".to_string());
    argv.push(identity.as_str().to_string());
    if with_json_format {
        argv.push("--format".to_string());
        argv.push("json".to_string());
    }
    argv
}

/// Append `--profile <name>` so a call targets one specific app's credentials.
/// `lark-cli --profile` accepts either a profile name or an app id; created apps
/// use a unique `morpheus-bot-*` profile name, while older bindings use the app id.
fn push_profile(argv: &mut Vec<String>, app_id: &str) {
    argv.push("--profile".to_string());
    argv.push(app_id.to_string());
}

/// Insert `--profile <appId>` for the IM argv builders, keeping the `--as`
/// identity selection intact.
pub fn with_profile(mut argv: Vec<String>, app_id: &str) -> Vec<String> {
    push_profile(&mut argv, app_id);
    argv
}

/// `auth` commands do not accept `--as` (they operate on the app's token store,
/// not a sending identity), so build their argv without it.
fn auth_base_argv(subcommand: &[&str]) -> Vec<String> {
    let mut argv: Vec<String> = vec!["lark-cli".to_string()];
    argv.extend(subcommand.iter().copied().map(str::to_string));
    argv
}

/// `lark-cli auth status --json --profile <appId>`.
pub fn auth_status_argv(app_id: &str) -> Vec<String> {
    let mut argv = auth_base_argv(&["auth", "status"]);
    argv.push("--json".to_string());
    push_profile(&mut argv, app_id);
    argv
}

/// `lark-cli profile list` — the apps `lark-cli` knows about, used to discover
/// the app a `config init --new` child just created.
pub fn profile_list_argv() -> Vec<String> {
    auth_base_argv(&["profile", "list"])
}

/// `lark-cli config init --new --name <profile>` — create a brand-new app
/// (the equivalent of the interactive `config init --new`). The child blocks
/// until the user completes setup in the browser, so callers must run it in the
/// background and read the verification URL from its output.
///
/// This is run against the user's real `~/.lark-cli` (appended as a unique named
/// profile), with Agent-context vars stripped so it does not refuse or redirect.
pub fn config_init_new_argv(profile_name: &str, brand: &str) -> Vec<String> {
    let mut argv = auth_base_argv(&["config", "init"]);
    argv.push("--new".to_string());
    argv.push("--name".to_string());
    argv.push(profile_name.to_string());
    argv.push("--brand".to_string());
    argv.push(brand.to_string());
    // The user explicitly wants a separate app; bypass the Agent-context refusal.
    argv.push("--force-init".to_string());
    argv
}

/// `lark_send_message` -> `lark-cli im +messages-send`.
pub fn send_message_argv(
    identity: Identity,
    recipient: &Recipient,
    body: &MessageBody,
) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "+messages-send"],
        identity,
        /*with_json_format*/ true,
    );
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
    body.push_content_args(&mut argv);
    argv
}

/// `lark_reply_message` -> `lark-cli im +messages-reply`.
pub fn reply_message_argv(
    identity: Identity,
    message_id: &str,
    body: &MessageBody,
    reply_in_thread: bool,
) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "+messages-reply"],
        identity,
        /*with_json_format*/ true,
    );
    argv.push("--message-id".to_string());
    argv.push(message_id.to_string());
    if reply_in_thread {
        argv.push("--reply-in-thread".to_string());
    }
    body.push_content_args(&mut argv);
    argv
}

/// `lark_list_messages` -> `lark-cli im +chat-messages-list`.
pub fn list_messages_argv(
    identity: Identity,
    chat_id: &str,
    limit: usize,
    order: MessageOrder,
) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "+chat-messages-list"],
        identity,
        /*with_json_format*/ true,
    );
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
    let mut argv = base_argv(
        &["im", "+messages-search"],
        identity,
        /*with_json_format*/ true,
    );
    argv.push("--query".to_string());
    argv.push(query.to_string());
    argv.push("--page-size".to_string());
    argv.push(limit.to_string());
    argv
}

/// `lark_get_chat` -> `lark-cli im chats get`.
pub fn get_chat_argv(identity: Identity, chat_id: &str) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "chats", "get"],
        identity,
        /*with_json_format*/ true,
    );
    argv.push("--chat-id".to_string());
    argv.push(chat_id.to_string());
    argv
}

/// Build the `lark-cli event consume` argv for the inbound push subscriber.
///
/// `event consume` rejects `--format`, so this builder omits it.
pub fn event_consume_argv(identity: Identity, profile: Option<&str>) -> Vec<String> {
    let mut argv = base_argv(
        &["event", "consume", "im.message.receive_v1"],
        identity,
        /*with_json_format*/ false,
    );
    if let Some(profile) = profile {
        push_profile(&mut argv, profile);
    }
    argv
}

/// Hard ceiling for a single `lark-cli` tool invocation.
pub const TOOL_TIMEOUT: Duration = Duration::from_secs(120);

/// Agent-context variables that make `lark-cli` refuse `config init` and/or
/// redirect its config to a per-agent subdirectory. Stripping them makes every
/// call agree on the user's real `~/.lark-cli` config.
pub const AGENT_CONTEXT_ENV: &[&str] = &[
    "OPENCLAW_HOME",
    "OPENCLAW_STATE_DIR",
    "OPENCLAW_CONFIG_PATH",
    "OPENCLAW_SERVICE_MARKER",
    "OPENCLAW_SERVICE_VERSION",
    "OPENCLAW_SHELL",
    "OPENCLAW_CLI",
    "OPENCLAW_GATEWAY_PORT",
    "HERMES_HOME",
    "HERMES_SESSION_KEY",
    "HERMES_GATEWAY_TOKEN",
    "HERMES_QUIET",
    "HERMES_EXEC_ASK",
];

/// Strip every Agent-context variable from a `lark-cli` command. With
/// `OPENCLAW_*`/`HERMES_*` set, `lark-cli` refuses `config init` and redirects
/// config reads to a per-agent subdirectory; stripping them makes every call
/// agree on the user's real `~/.lark-cli` config.
pub fn strip_agent_context(command: &mut tokio::process::Command) {
    for key in AGENT_CONTEXT_ENV {
        command.env_remove(key);
    }
}

/// Execute a `lark-cli` argv and parse its JSON stdout, stripping Agent-context
/// variables so it reads the user's real config.
///
/// stdin is set to null so the child can never read (and thereby steal) the
/// MCP server's JSON-RPC stream, and the call is bounded by [`TOOL_TIMEOUT`] so a
/// wedged CLI cannot hang the tool forever.
pub async fn run_json(argv: &[String]) -> Result<Value> {
    let (program, args) = argv
        .split_first()
        .context("lark-cli argv must not be empty")?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    strip_agent_context(&mut command);
    let child = command
        .spawn()
        .with_context(|| format!("failed to spawn {program}"))?;
    let output = match tokio::time::timeout(TOOL_TIMEOUT, child.wait_with_output()).await {
        Ok(result) => result.with_context(|| format!("failed to run {program}"))?,
        Err(_) => return Err(anyhow::Error::new(LarkCliTimeout)),
    };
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

/// Marker error for a bounded `lark-cli` timeout.
#[derive(Debug)]
pub struct LarkCliTimeout;

impl std::fmt::Display for LarkCliTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("lark-cli timed out")
    }
}

impl std::error::Error for LarkCliTimeout {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_init_new_argv_requests_a_new_app_and_force_init() {
        let argv = config_init_new_argv("morpheus-bot", "feishu");
        assert_eq!(argv[0], "lark-cli");
        assert_eq!(argv[1], "config");
        assert_eq!(argv[2], "init");
        assert!(argv.iter().any(|a| a == "--new"));
        assert!(argv.iter().any(|a| a == "--force-init"));
        assert!(argv.windows(2).any(|w| w == ["--name", "morpheus-bot"]));
    }

    #[test]
    fn text_body_uses_content_not_text_flag() {
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Text("@probe_secret.txt".to_string()),
        );
        assert!(argv.iter().any(|part| part == "--content"));
        assert!(!argv.iter().any(|part| part == "--text"));
        assert!(!argv.iter().any(|part| part == "--markdown"));
        let content = argv
            .iter()
            .position(|p| p == "--content")
            .map(|i| &argv[i + 1])
            .unwrap();
        assert_eq!(content, "{\"text\":\"@probe_secret.txt\"}");
    }

    #[test]
    fn dash_body_is_literal_in_content() {
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Text("-".to_string()),
        );
        let content = argv
            .iter()
            .position(|p| p == "--content")
            .map(|i| &argv[i + 1])
            .unwrap();
        assert_eq!(content, "{\"text\":\"-\"}");
    }

    #[test]
    fn markdown_body_uses_post_and_content() {
        let argv = reply_message_argv(
            Identity::Bot,
            "om_1",
            &MessageBody::Markdown("**hi** @x".to_string()),
            false,
        );
        let msg_type = argv
            .iter()
            .position(|p| p == "--msg-type")
            .map(|i| &argv[i + 1])
            .unwrap();
        assert_eq!(msg_type, "post");
        let content = argv
            .iter()
            .position(|p| p == "--content")
            .map(|i| &argv[i + 1])
            .unwrap();
        assert_eq!(
            content,
            "{\"zh_cn\":{\"content\":[[{\"tag\":\"md\",\"text\":\"**hi** @x\"}]]}}"
        );
    }
}
