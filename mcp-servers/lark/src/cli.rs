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
            _ => Identity::Bot,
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
///
/// Every variant is rendered into flags whose values cannot be interpreted by
/// `lark-cli` as `@file`/stdin input: JSON payloads start with `{`, and media
/// values are restricted by the server to pre-uploaded keys or http(s) URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageBody {
    Text(String),
    /// Markdown rendered as a `post` message, optionally with an attachment zone.
    Markdown {
        markdown: String,
        attachments: Vec<String>,
    },
    /// Raw `post` content JSON, optionally with an attachment zone.
    Post {
        post_json: String,
        attachments: Vec<String>,
    },
    /// Pre-uploaded `img_...` key or http(s) URL.
    Image(String),
    /// Pre-uploaded `file_...` key or http(s) URL.
    File(String),
    /// Pre-uploaded `file_...` key or http(s) URL (Opus only).
    Audio(String),
    /// Pre-uploaded `file_...` key plus a required `img_...` cover.
    Video {
        video: String,
        cover: String,
    },
    /// Raw interactive card JSON.
    Interactive(String),
}

impl MessageBody {
    /// Render this body into `--content`/`--msg-type`/media arguments.
    ///
    /// Text is sent as `{"text": ...}` with the default `text` message type.
    /// Markdown is sent as a `post` message whose single block is a `md` tag.
    /// Media variants use the dedicated `--image`/`--file`/`--audio`/`--video`
    /// flags so `lark-cli` infers the effective message type itself.
    fn push_content_args(&self, argv: &mut Vec<String>) {
        match self {
            MessageBody::Text(text) => {
                push_flag(argv, "--content", json!({ "text": text }).to_string());
            }
            MessageBody::Markdown {
                markdown,
                attachments,
            } => {
                let content = json!({
                    "zh_cn": {
                        "content": [[{ "tag": "md", "text": markdown }]]
                    }
                })
                .to_string();
                push_flag(argv, "--msg-type", "post".to_string());
                push_flag(argv, "--content", content);
                push_attachments(argv, attachments);
            }
            MessageBody::Post {
                post_json,
                attachments,
            } => {
                push_flag(argv, "--msg-type", "post".to_string());
                push_flag(argv, "--content", post_json.clone());
                push_attachments(argv, attachments);
            }
            MessageBody::Image(reference) => push_flag(argv, "--image", reference.clone()),
            MessageBody::File(reference) => push_flag(argv, "--file", reference.clone()),
            MessageBody::Audio(reference) => push_flag(argv, "--audio", reference.clone()),
            MessageBody::Video { video, cover } => {
                push_flag(argv, "--video", video.clone());
                push_flag(argv, "--video-cover", cover.clone());
            }
            MessageBody::Interactive(card_json) => {
                push_flag(argv, "--msg-type", "interactive".to_string());
                push_flag(argv, "--content", card_json.clone());
            }
        }
    }
}

fn push_flag(argv: &mut Vec<String>, flag: &str, value: String) {
    argv.push(flag.to_string());
    argv.push(value);
}

fn push_attachments(argv: &mut Vec<String>, attachments: &[String]) {
    for attachment in attachments {
        push_flag(argv, "--attachment", attachment.clone());
    }
}

/// Upload target for [`upload_file_argv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadKind {
    /// `im images create` -> `img_...` key, usable as `image`/`video_cover`.
    Image,
    /// `im files create` with `file_type=stream` -> generic `file_...` key.
    File,
    /// `im files create` with `file_type=opus` -> voice-message key.
    Audio,
    /// `im files create` with `file_type=mp4` -> video key.
    Video,
}

impl UploadKind {
    fn file_type(self) -> &'static str {
        match self {
            UploadKind::Image => "message",
            UploadKind::File => "stream",
            UploadKind::Audio => "opus",
            UploadKind::Video => "mp4",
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

/// Base `lark-cli <subcommand...>` argv. `auth` commands do not accept `--as`
/// (they operate on the app's token store, not a sending identity), so they
/// build their argv from this without the `--as` prefix [`base_argv`] adds.
fn lark_argv(subcommand: &[&str]) -> Vec<String> {
    let mut argv: Vec<String> = vec!["lark-cli".to_string()];
    argv.extend(subcommand.iter().copied().map(str::to_string));
    argv
}

fn base_argv(subcommand: &[&str], identity: Identity, with_json_format: bool) -> Vec<String> {
    let mut argv = lark_argv(subcommand);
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

/// `lark-cli auth status --json --profile <appId>`.
pub fn auth_status_argv(app_id: &str) -> Vec<String> {
    let mut argv = lark_argv(&["auth", "status"]);
    argv.push("--json".to_string());
    push_profile(&mut argv, app_id);
    argv
}

/// `lark-cli profile list` — the apps `lark-cli` knows about, used to discover
/// the app a `config init --new` child just created.
pub fn profile_list_argv() -> Vec<String> {
    lark_argv(&["profile", "list"])
}

/// `lark-cli config init --new --name <profile>` — create a brand-new app
/// (the equivalent of the interactive `config init --new`). The child blocks
/// until the user completes setup in the browser, so callers must run it in the
/// background and read the verification URL from its output.
///
/// This is run against the user's real `~/.lark-cli` (appended as a unique named
/// profile), with Agent-context vars stripped so it does not refuse or redirect.
pub fn config_init_new_argv(profile_name: &str, brand: &str) -> Vec<String> {
    let mut argv = lark_argv(&["config", "init"]);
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
    idempotency_key: Option<&str>,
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
    push_idempotency_key(&mut argv, idempotency_key);
    argv
}

/// `lark_reply_message` -> `lark-cli im +messages-reply`.
pub fn reply_message_argv(
    identity: Identity,
    message_id: &str,
    body: &MessageBody,
    reply_in_thread: bool,
    idempotency_key: Option<&str>,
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
    push_idempotency_key(&mut argv, idempotency_key);
    argv
}

fn push_idempotency_key(argv: &mut Vec<String>, key: Option<&str>) {
    if let Some(key) = key {
        push_flag(argv, "--idempotency-key", key.to_string());
    }
}

/// Maximum `--idempotency-key` length accepted by `lark-cli`.
pub const MAX_IDEMPOTENCY_KEY_LEN: usize = 50;

/// `lark_upload_file` -> `lark-cli im images create` / `im files create`.
///
/// `path` must already be validated by [`resolve_upload_path`]. Uploading via
/// the IM endpoints (instead of `drive +upload`) yields the exact `img_...` /
/// `file_...` keys that send/reply accept, and needs no Drive folder.
///
/// The `--file` value is always the explicit `field=path` form: the bare form is
/// parsed as `[field=]path`, so a path containing `=` would be split and the
/// upload would target the wrong file.
pub fn upload_file_argv(
    identity: Identity,
    kind: UploadKind,
    path: &std::path::Path,
    file_name: &str,
) -> Vec<String> {
    let path = path.to_string_lossy().to_string();
    match kind {
        UploadKind::Image => {
            let mut argv = base_argv(&["im", "images", "create"], identity, true);
            push_flag(
                &mut argv,
                "--data",
                json!({ "image_type": "message" }).to_string(),
            );
            push_flag(&mut argv, "--file", format!("image={path}"));
            argv
        }
        UploadKind::File | UploadKind::Audio | UploadKind::Video => {
            let mut argv = base_argv(&["im", "files", "create"], identity, true);
            let data = json!({ "file_name": file_name, "file_type": kind.file_type() });
            push_flag(&mut argv, "--data", data.to_string());
            push_flag(&mut argv, "--file", format!("file={path}"));
            argv
        }
    }
}

/// `lark_add_reaction` -> `lark-cli im reactions create`.
///
/// The reaction payload rides `--data` as a JSON object, so `emoji_type` is
/// never interpreted as a flag or file reference.
pub fn add_reaction_argv(identity: Identity, message_id: &str, emoji_type: &str) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "reactions", "create"],
        identity,
        /*with_json_format*/ true,
    );
    argv.push("--message-id".to_string());
    argv.push(message_id.to_string());
    push_flag(
        &mut argv,
        "--data",
        json!({ "reaction_type": { "emoji_type": emoji_type } }).to_string(),
    );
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
///
/// `query` may be empty when a structured filter (`chat_id`/`start`/`end`) is
/// supplied; `lark-cli` accepts `--query ""` together with those filters.
pub fn search_messages_argv(
    identity: Identity,
    query: &str,
    limit: usize,
    chat_id: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "+messages-search"],
        identity,
        /*with_json_format*/ true,
    );
    argv.push("--query".to_string());
    argv.push(query.to_string());
    for (flag, value) in [("--chat-id", chat_id), ("--start", start), ("--end", end)] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            push_flag(&mut argv, flag, value.to_string());
        }
    }
    argv.push("--page-size".to_string());
    argv.push(limit.to_string());
    argv
}

/// `lark_get_messages` -> `lark-cli im +messages-mget`.
///
/// `message_ids` must already be validated (non-empty, at most
/// [`MAX_GET_MESSAGES`]); they are passed as one comma-separated value.
pub fn get_messages_argv(identity: Identity, message_ids: &[String]) -> Vec<String> {
    let mut argv = base_argv(
        &["im", "+messages-mget"],
        identity,
        /*with_json_format*/ true,
    );
    push_flag(&mut argv, "--message-ids", message_ids.join(","));
    argv
}

/// Maximum number of message ids accepted by `lark_get_messages` (and by
/// `lark-cli im +messages-mget`).
pub const MAX_GET_MESSAGES: usize = 50;

/// Append `--profile <name>` only when a profile is known (the legacy default
/// consumer has none and relies on `lark-cli`'s active profile).
pub fn with_optional_profile(mut argv: Vec<String>, profile: Option<&str>) -> Vec<String> {
    if let Some(profile) = profile.map(str::trim).filter(|profile| !profile.is_empty()) {
        push_profile(&mut argv, profile);
    }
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

/// Tenant scopes a Morpheus bot needs at creation time. `lark-cli config init
/// --new` only prints a verification link carrying `user_code`; the Feishu
/// landing page reads requested scopes/events from an `addons` query parameter
/// (`gzip + base64url JSON`), so we append them to the link ourselves.
pub const BOT_CREATE_SCOPES: [&str; 7] = [
    "im:message.p2p_msg:readonly",
    "im:message.group_at_msg:readonly",
    "im:message:readonly",
    "im:message:send_as_bot",
    "im:chat:read",
    "search:message",
    "im:message.reactions:read",
];

/// Tenant event subscriptions requested at creation time.
pub const BOT_CREATE_EVENTS: [&str; 1] = ["im.message.receive_v1"];

/// The `addons` payload the verification link carries: the tenant scopes and
/// event subscription a Morpheus bot needs.
pub fn bot_create_addons_payload() -> Value {
    json!({
        "scopes": {
            "tenant": BOT_CREATE_SCOPES,
            "user": [],
        },
        "events": {
            "items": {
                "tenant": BOT_CREATE_EVENTS,
                "user": [],
            },
        },
    })
}

/// Encodes an `addons` JSON payload the way the landing page expects:
/// `JSON -> gzip -> base64url (no padding)`.
///
/// The gzip container is built here (10-byte header, raw DEFLATE body from
/// `miniz_oxide`, CRC32 + ISIZE trailer) so the only new dependency is a
/// pure-Rust deflate implementation.
pub fn encode_addons(payload: &Value) -> String {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    // `Value` always serializes; fall back to an empty object rather than
    // panicking if serde ever fails here.
    let json = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let deflated = miniz_oxide::deflate::compress_to_vec(&json, 9);
    let mut gz = Vec::with_capacity(10 + deflated.len() + 8);
    // ID1 ID2 CM FLG MTIME(4) XFL OS — fixed zero mtime so the encoding is
    // deterministic (tests assert on it, and a stable URL is nicer to debug).
    gz.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff]);
    gz.extend_from_slice(&deflated);
    gz.extend_from_slice(&crc32(&json).to_le_bytes());
    gz.extend_from_slice(&(json.len() as u32).to_le_bytes());
    URL_SAFE_NO_PAD.encode(&gz)
}

/// Decodes an `addons` parameter the way the landing page does
/// (`base64url -> gunzip -> JSON`). Exposed for tests that assert on the link
/// we hand out.
#[cfg(test)]
pub(crate) fn decode_addons(encoded: &str) -> Result<Value, String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    let gz = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|err| format!("addons is not base64url: {err}"))?;
    if gz.len() < 18 || gz[..3] != [0x1f, 0x8b, 0x08] {
        return Err("addons is not a gzip stream".to_string());
    }
    let body = &gz[10..gz.len() - 8];
    // The landing page rejects a decoded payload over 1 MiB; cap the inflate
    // at the same size so a hostile/huge `addons` cannot balloon memory.
    let inflated = miniz_oxide::inflate::decompress_to_vec_with_limit(body, ADDONS_MAX_BYTES)
        .map_err(|err| format!("addons deflate body is unreadable: {err:?}"))?;
    let crc = gz[gz.len() - 8..gz.len() - 4]
        .try_into()
        .map(u32::from_le_bytes)
        .unwrap_or(0);
    let size = gz[gz.len() - 4..]
        .try_into()
        .map(u32::from_le_bytes)
        .unwrap_or(0);
    if crc != crc32(&inflated) {
        return Err("addons gzip CRC32 mismatch".to_string());
    }
    if size as usize != inflated.len() {
        return Err("addons gzip ISIZE mismatch".to_string());
    }
    serde_json::from_slice(&inflated).map_err(|err| format!("addons JSON is unreadable: {err}"))
}

/// Landing page cap for a decoded `addons` payload.
pub const ADDONS_MAX_BYTES: usize = 1_048_576;

/// Standard CRC-32 (IEEE 802.3, reflected polynomial 0xEDB88320), the gzip
/// trailer checksum.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Appends the `addons` query parameter (and nothing else) to a verification
/// link, replacing any `addons` already present. Returns the link unchanged if
/// it cannot be parsed as a URL.
pub fn verification_url_with_addons(verification_url: &str, addons: &str) -> String {
    let mut url = match url::Url::parse(verification_url) {
        Ok(url) => url,
        Err(err) => {
            tracing::warn!(
                verification_url = %verification_url,
                error = %err,
                "failed to parse verification_url; returning it without addons"
            );
            return verification_url.to_string();
        }
    };
    let existing: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| key.as_ref() != "addons")
        .map(|(key, value)| (key.as_ref().to_string(), value.as_ref().to_string()))
        .collect();
    url.set_query(None);
    {
        let mut query = url.query_pairs_mut();
        for (key, value) in existing {
            query.append_pair(&key, &value);
        }
        query.append_pair("addons", addons);
    }
    url.to_string()
}

/// Attach the bot's creation-time scopes/events to a verification link.
pub fn verification_url_with_bot_addons(verification_url: &str) -> String {
    let addons = encode_addons(&bot_create_addons_payload());
    verification_url_with_addons(verification_url, &addons)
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
    fn add_reaction_argv_carries_message_id_and_json_data() {
        let argv = add_reaction_argv(Identity::Bot, "om_1", "OnIt");
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "reactions",
                "create",
                "--as",
                "bot",
                "--format",
                "json",
                "--message-id",
                "om_1",
                "--data",
                "{\"reaction_type\":{\"emoji_type\":\"OnIt\"}}",
            ]
        );
    }

    #[test]
    fn add_reaction_argv_with_profile_appends_profile_flag() {
        let argv = with_profile(add_reaction_argv(Identity::Bot, "om_1", "OK"), "cli_app");
        assert_eq!(
            argv.windows(2)
                .find(|window| window[0] == "--profile")
                .map(|window| window[1].as_str()),
            Some("cli_app")
        );
    }

    #[test]
    fn text_body_uses_content_not_text_flag() {
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Text("@probe_secret.txt".to_string()),
            None,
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
            None,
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
            &MessageBody::Markdown {
                markdown: "**hi** @x".to_string(),
                attachments: Vec::new(),
            },
            false,
            None,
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

    #[test]
    fn markdown_with_attachments_emits_repeatable_attachment_flags() {
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Markdown {
                markdown: "hi".to_string(),
                attachments: vec!["file_a".to_string(), "file_b".to_string()],
            },
            None,
        );
        let attachments: Vec<&String> = argv
            .iter()
            .enumerate()
            .filter(|(index, _)| *index > 0 && argv[index - 1] == "--attachment")
            .map(|(_, value)| value)
            .collect();
        assert_eq!(attachments, vec!["file_a", "file_b"]);
    }

    #[test]
    fn post_body_passes_raw_json_and_attachments() {
        let post =
            "{\"zh_cn\":{\"title\":\"T\",\"content\":[[{\"tag\":\"text\",\"text\":\"x\"}]]}}";
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Post {
                post_json: post.to_string(),
                attachments: vec!["file_a".to_string()],
            },
            None,
        );
        assert!(argv.windows(2).any(|w| w == ["--msg-type", "post"]));
        assert!(argv.windows(2).any(|w| w == ["--content", post]));
        assert!(argv.windows(2).any(|w| w == ["--attachment", "file_a"]));
    }

    #[test]
    fn media_bodies_use_dedicated_flags() {
        let image = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Image("img_v3_a".to_string()),
            None,
        );
        assert!(image.windows(2).any(|w| w == ["--image", "img_v3_a"]));
        assert!(!image.iter().any(|p| p == "--content"));

        let file = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::File("file_v3_a".to_string()),
            None,
        );
        assert!(file.windows(2).any(|w| w == ["--file", "file_v3_a"]));

        let audio = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Audio("file_v3_a".to_string()),
            None,
        );
        assert!(audio.windows(2).any(|w| w == ["--audio", "file_v3_a"]));

        let video = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Video {
                video: "file_v3_a".to_string(),
                cover: "img_v3_b".to_string(),
            },
            None,
        );
        assert!(video.windows(2).any(|w| w == ["--video", "file_v3_a"]));
        assert!(video.windows(2).any(|w| w == ["--video-cover", "img_v3_b"]));
    }

    #[test]
    fn interactive_body_passes_raw_card_json() {
        let card = "{\"schema\":\"2.0\",\"body\":{}}";
        let argv = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Interactive(card.to_string()),
            None,
        );
        assert!(argv.windows(2).any(|w| w == ["--msg-type", "interactive"]));
        assert!(argv.windows(2).any(|w| w == ["--content", card]));
    }

    #[test]
    fn idempotency_key_is_appended_for_send_and_reply() {
        let send = send_message_argv(
            Identity::Bot,
            &Recipient::ChatId("oc_1".to_string()),
            &MessageBody::Text("hi".to_string()),
            Some("key-1"),
        );
        assert!(send.windows(2).any(|w| w == ["--idempotency-key", "key-1"]));

        let reply = reply_message_argv(
            Identity::Bot,
            "om_1",
            &MessageBody::Text("hi".to_string()),
            false,
            Some("key-2"),
        );
        assert!(
            reply
                .windows(2)
                .any(|w| w == ["--idempotency-key", "key-2"])
        );
    }

    #[test]
    fn upload_file_argv_targets_im_upload_endpoints() {
        let path = std::path::Path::new("/tmp/pic.png");
        let image = upload_file_argv(Identity::Bot, UploadKind::Image, path, "pic.png");
        assert_eq!(
            image,
            vec![
                "lark-cli",
                "im",
                "images",
                "create",
                "--as",
                "bot",
                "--format",
                "json",
                "--data",
                "{\"image_type\":\"message\"}",
                "--file",
                "image=/tmp/pic.png"
            ]
        );

        let file = upload_file_argv(Identity::Bot, UploadKind::File, path, "report.pdf");
        assert!(file.windows(2).any(|w| w
            == [
                "--data",
                "{\"file_name\":\"report.pdf\",\"file_type\":\"stream\"}"
            ]));
        assert!(
            file.windows(2)
                .any(|w| w == ["--file", "file=/tmp/pic.png"])
        );

        let audio = upload_file_argv(Identity::Bot, UploadKind::Audio, path, "v.opus");
        assert!(audio.windows(2).any(|w| w
            == [
                "--data",
                "{\"file_name\":\"v.opus\",\"file_type\":\"opus\"}"
            ]));

        let video = upload_file_argv(Identity::Bot, UploadKind::Video, path, "v.mp4");
        assert!(
            video
                .windows(2)
                .any(|w| w == ["--data", "{\"file_name\":\"v.mp4\",\"file_type\":\"mp4\"}"])
        );
    }

    #[test]
    fn search_messages_argv_adds_optional_filters_and_allows_empty_query() {
        let plain = search_messages_argv(Identity::Bot, "needle", 20, None, None, None);
        assert_eq!(
            plain,
            vec![
                "lark-cli",
                "im",
                "+messages-search",
                "--as",
                "bot",
                "--format",
                "json",
                "--query",
                "needle",
                "--page-size",
                "20",
            ]
        );

        let filtered = search_messages_argv(
            Identity::Bot,
            "",
            5,
            Some("oc_1"),
            Some("2026-03-24T00:00:00+08:00"),
            Some("2026-03-25T23:59:59+08:00"),
        );
        assert!(filtered.windows(2).any(|w| w == ["--query", ""]));
        assert!(filtered.windows(2).any(|w| w == ["--chat-id", "oc_1"]));
        assert!(
            filtered
                .windows(2)
                .any(|w| w == ["--start", "2026-03-24T00:00:00+08:00"])
        );
        assert!(
            filtered
                .windows(2)
                .any(|w| w == ["--end", "2026-03-25T23:59:59+08:00"])
        );
        assert!(filtered.windows(2).any(|w| w == ["--page-size", "5"]));

        // Blank filters are dropped instead of passing empty flag values.
        let blank = search_messages_argv(Identity::Bot, "q", 20, Some("  "), Some(""), None);
        assert!(!blank.iter().any(|part| part == "--chat-id"));
        assert!(!blank.iter().any(|part| part == "--start"));
        assert!(!blank.iter().any(|part| part == "--end"));
    }

    #[test]
    fn get_messages_argv_passes_comma_separated_ids() {
        let argv = get_messages_argv(Identity::Bot, &["om_a".to_string(), "om_b".to_string()]);
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "+messages-mget",
                "--as",
                "bot",
                "--format",
                "json",
                "--message-ids",
                "om_a,om_b",
            ]
        );
    }

    #[test]
    fn with_optional_profile_skips_absent_or_blank_profile() {
        let base = vec!["lark-cli".to_string()];
        assert_eq!(with_optional_profile(base.clone(), None), base);
        assert_eq!(with_optional_profile(base.clone(), Some(" ")), base);
        let scoped = with_optional_profile(base, Some("cli_a"));
        assert!(scoped.windows(2).any(|w| w == ["--profile", "cli_a"]));
    }

    #[test]
    fn bot_addons_payload_requests_required_scopes_and_event() {
        let payload = bot_create_addons_payload();
        let tenant = payload["scopes"]["tenant"]
            .as_array()
            .expect("tenant scopes");
        let scopes: Vec<&str> = tenant.iter().filter_map(Value::as_str).collect();
        assert_eq!(
            scopes,
            vec![
                "im:message.p2p_msg:readonly",
                "im:message.group_at_msg:readonly",
                "im:message:readonly",
                "im:message:send_as_bot",
                "im:chat:read",
                "search:message",
                "im:message.reactions:read",
            ]
        );
        assert_eq!(payload["scopes"]["user"], json!([]));
        assert_eq!(
            payload["events"]["items"]["tenant"],
            json!(["im.message.receive_v1"])
        );
        assert_eq!(payload["events"]["items"]["user"], json!([]));
    }

    #[test]
    fn encode_addons_round_trips_through_decode_addons() {
        let payload = bot_create_addons_payload();
        let encoded = encode_addons(&payload);
        assert!(!encoded.contains('='), "base64url must be unpadded");
        assert!(!encoded.contains('+') && !encoded.contains('/'));
        assert_eq!(decode_addons(&encoded).expect("decode"), payload);
        // Deterministic: same payload yields the same link fragment.
        assert_eq!(encoded, encode_addons(&payload));
    }

    #[test]
    fn verification_url_with_addons_appends_next_to_user_code() {
        let addons = encode_addons(&bot_create_addons_payload());
        let url = verification_url_with_addons(
            "https://open.feishu.cn/page/cli?user_code=ABCD-1234&lpv=1",
            &addons,
        );
        let parsed = url::Url::parse(&url).expect("url");
        let params: std::collections::HashMap<String, String> =
            parsed.query_pairs().into_owned().collect();
        assert_eq!(
            params.get("user_code").map(String::as_str),
            Some("ABCD-1234")
        );
        assert_eq!(params.get("lpv").map(String::as_str), Some("1"));
        assert_eq!(
            params.get("addons").map(String::as_str),
            Some(addons.as_str())
        );
        let decoded = decode_addons(params.get("addons").expect("addons")).expect("decode");
        assert_eq!(decoded, bot_create_addons_payload());
    }

    #[test]
    fn verification_url_with_addons_replaces_existing_addons() {
        let url = verification_url_with_addons(
            "https://open.feishu.cn/page/cli?user_code=U&addons=old",
            "fresh",
        );
        let parsed = url::Url::parse(&url).expect("url");
        let addons: Vec<String> = parsed
            .query_pairs()
            .filter(|(key, _)| key == "addons")
            .map(|(_, value)| value.into_owned())
            .collect();
        assert_eq!(addons, vec!["fresh".to_string()]);
    }

    #[test]
    fn verification_url_with_addons_returns_unparseable_url_unchanged() {
        // Not a valid absolute URL: warn and pass it through untouched.
        let raw = "not a url";
        assert_eq!(verification_url_with_addons(raw, "fresh"), raw);
    }
}
