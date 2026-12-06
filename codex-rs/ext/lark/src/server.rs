//! `morpheus-lark-mcp` server: five semantic Feishu IM tools over stdio.
//!
//! Each tool translates to a single `lark-cli` invocation (see [`crate::cli`]).
//! The server never talks to Feishu over HTTP itself; all auth and transport is
//! delegated to the locally installed `lark-cli`.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use rmcp::ErrorData as McpError;
use rmcp::handler::server::ServerHandler;
use rmcp::model::CallToolRequestParams;
use rmcp::model::CallToolResult;
use rmcp::model::Content;
use rmcp::model::ExtensionCapabilities;
use rmcp::model::Implementation;
use rmcp::model::InitializeRequestParams;
use rmcp::model::InitializeResult;
use rmcp::model::ListToolsResult;
use rmcp::model::PaginatedRequestParams;
use rmcp::model::ServerCapabilities;
use rmcp::model::ServerInfo;
use rmcp::model::Tool;
use rmcp::model::ToolAnnotations;
use rmcp::service::NotificationContext;
use rmcp::service::RequestContext;
use rmcp::service::RoleServer;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::cli::Identity;
use crate::cli::MessageBody;
use crate::cli::MessageOrder;
use crate::cli::Recipient;
use crate::cli::clamp_limit;
use crate::cli::get_chat_argv;
use crate::cli::list_messages_argv;
use crate::cli::reply_message_argv;
use crate::cli::run_json;
use crate::cli::search_messages_argv;
use crate::cli::send_message_argv;
use crate::schema;
use crate::subscription::Subscriber;
use crate::subscription::mcp_input_declared;

pub const SEND_MESSAGE_TOOL: &str = "lark_send_message";
pub const REPLY_MESSAGE_TOOL: &str = "lark_reply_message";
pub const LIST_MESSAGES_TOOL: &str = "lark_list_messages";
pub const SEARCH_MESSAGES_TOOL: &str = "lark_search_messages";
pub const GET_CHAT_TOOL: &str = "lark_get_chat";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SendMessageArgs {
    /// Target chat id (`oc_...`). Mutually exclusive with `user_id`.
    chat_id: Option<String>,
    /// Target user open id (`ou_...`). Mutually exclusive with `chat_id`.
    user_id: Option<String>,
    /// Plain-text body. Mutually exclusive with `markdown`.
    text: Option<String>,
    /// Markdown body. Mutually exclusive with `text`.
    markdown: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplyMessageArgs {
    /// Message id to reply to (`om_...`).
    message_id: String,
    /// Plain-text body. Mutually exclusive with `markdown`.
    text: Option<String>,
    /// Markdown body. Mutually exclusive with `text`.
    markdown: Option<String>,
    /// Reply inside the message thread instead of the main chat stream.
    #[serde(default)]
    reply_in_thread: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum OrderArg {
    Asc,
    Desc,
}

impl From<OrderArg> for MessageOrder {
    fn from(value: OrderArg) -> Self {
        match value {
            OrderArg::Asc => MessageOrder::Asc,
            OrderArg::Desc => MessageOrder::Desc,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListMessagesArgs {
    /// Chat id to list messages from (`oc_...`).
    chat_id: String,
    /// Max messages to return. Defaults to 20, clamped to 50.
    limit: Option<usize>,
    /// Sort order. Defaults to `desc`.
    order: Option<OrderArg>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchMessagesArgs {
    /// Keyword to search for.
    query: String,
    /// Max messages to return. Defaults to 20, clamped to 50.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetChatArgs {
    /// Chat id to fetch (`oc_...`).
    chat_id: String,
}

pub struct LarkMcpServer {
    identity: Identity,
    tools: Arc<Vec<Tool>>,
    subscriber: Mutex<Option<Subscriber>>,
    /// Whether the client declared the `mcp-input` capability. Captured during
    /// `initialize` (where the client capabilities are authoritative) so that
    /// `on_initialized` does not depend on peer-info timing.
    mcp_input_declared: AtomicBool,
}

impl LarkMcpServer {
    pub fn new(identity: Identity) -> Self {
        Self {
            identity,
            tools: Arc::new(vec![
                send_message_tool(),
                reply_message_tool(),
                list_messages_tool(),
                search_messages_tool(),
                get_chat_tool(),
            ]),
            subscriber: Mutex::new(None),
            mcp_input_declared: AtomicBool::new(false),
        }
    }

    /// Record the client's `mcp-input` capability from the initialize request.
    /// Returns the declared flag. Kept as a method so the capture path can be
    /// unit-tested without a live peer.
    fn record_initialize_capabilities(&self, extensions: Option<&ExtensionCapabilities>) -> bool {
        let declared = mcp_input_declared(extensions);
        self.mcp_input_declared.store(declared, Ordering::SeqCst);
        declared
    }

    fn mcp_input_declared_cached(&self) -> bool {
        self.mcp_input_declared.load(Ordering::SeqCst)
    }
}

impl ServerHandler for LarkMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            instructions: Some(
                "Feishu/Lark IM tools backed by the local lark-cli. Sending identity is \
                 fixed per process via LARK_AS (default bot)."
                    .to_string(),
            ),
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "morpheus-lark-mcp".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                ..Implementation::default()
            },
            ..ServerInfo::default()
        }
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        let tools = Arc::clone(&self.tools);
        async move {
            Ok(ListToolsResult {
                tools: (*tools).clone(),
                next_cursor: None,
                meta: None,
            })
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let value = Value::Object(
            request
                .arguments
                .unwrap_or_default()
                .into_iter()
                .collect::<serde_json::Map<String, Value>>(),
        );
        let argv = match request.name.as_ref() {
            SEND_MESSAGE_TOOL => send_argv(self.identity, value)?,
            REPLY_MESSAGE_TOOL => reply_argv(self.identity, value)?,
            LIST_MESSAGES_TOOL => list_argv(self.identity, value)?,
            SEARCH_MESSAGES_TOOL => search_argv(self.identity, value)?,
            GET_CHAT_TOOL => get_chat_argv_for(self.identity, value)?,
            other => {
                return Err(McpError::invalid_params(
                    format!("unknown tool: {other}"),
                    None,
                ));
            }
        };
        let structured = run_json(&argv).await.map_err(|err| {
            McpError::internal_error(format!("lark-cli invocation failed: {err}"), None)
        })?;
        Ok(CallToolResult {
            content: vec![Content::text(structured.to_string())],
            structured_content: Some(structured),
            is_error: Some(false),
            meta: None,
        })
    }

    fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<InitializeResult, McpError>> + Send + '_ {
        // Capture the client capabilities here: `initialize` is the authoritative
        // source, and `on_initialized` may fire before peer info is readable.
        self.record_initialize_capabilities(request.capabilities.extensions.as_ref());
        if context.peer.peer_info().is_none() {
            context.peer.set_peer_info(request);
        }
        std::future::ready(Ok(self.get_info()))
    }

    fn on_initialized(
        &self,
        context: NotificationContext<RoleServer>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        let declared = self.mcp_input_declared_cached();
        async move {
            if !declared {
                tracing::info!(
                    "client declared no mcp-input capability; inbound Lark push disabled"
                );
                return;
            }
            let mut guard = self.subscriber.lock().await;
            if guard.is_some() {
                return;
            }
            let subscriber = Subscriber::spawn(context.peer);
            *guard = Some(subscriber);
            tracing::info!("inbound Lark message push enabled");
        }
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, McpError> {
    serde_json::from_value(value).map_err(|err| McpError::invalid_params(err.to_string(), None))
}

fn message_body(text: Option<String>, markdown: Option<String>) -> Result<MessageBody, McpError> {
    match (text, markdown) {
        (Some(text), None) if !text.trim().is_empty() => Ok(MessageBody::Text(text)),
        (None, Some(markdown)) if !markdown.trim().is_empty() => {
            Ok(MessageBody::Markdown(markdown))
        }
        (Some(_), None) | (None, Some(_)) => Err(McpError::invalid_params(
            "message body must not be empty",
            None,
        )),
        (Some(_), Some(_)) => Err(McpError::invalid_params(
            "provide exactly one of `text` or `markdown`, not both",
            None,
        )),
        (None, None) => Err(McpError::invalid_params(
            "one of `text` or `markdown` is required",
            None,
        )),
    }
}

fn send_argv(identity: Identity, value: Value) -> Result<Vec<String>, McpError> {
    let args: SendMessageArgs = parse_args(value)?;
    let recipient = match (args.chat_id, args.user_id) {
        (Some(chat_id), None) => Recipient::ChatId(chat_id),
        (None, Some(user_id)) => Recipient::UserId(user_id),
        (Some(_), Some(_)) => {
            return Err(McpError::invalid_params(
                "provide exactly one of `chat_id` or `user_id`, not both",
                None,
            ));
        }
        (None, None) => {
            return Err(McpError::invalid_params(
                "one of `chat_id` or `user_id` is required",
                None,
            ));
        }
    };
    let body = message_body(args.text, args.markdown)?;
    Ok(send_message_argv(identity, &recipient, &body))
}

fn reply_argv(identity: Identity, value: Value) -> Result<Vec<String>, McpError> {
    let args: ReplyMessageArgs = parse_args(value)?;
    let body = message_body(args.text, args.markdown)?;
    Ok(reply_message_argv(
        identity,
        &args.message_id,
        &body,
        args.reply_in_thread,
    ))
}

fn list_argv(identity: Identity, value: Value) -> Result<Vec<String>, McpError> {
    let args: ListMessagesArgs = parse_args(value)?;
    let order = args
        .order
        .map(MessageOrder::from)
        .unwrap_or(MessageOrder::Desc);
    Ok(list_messages_argv(
        identity,
        &args.chat_id,
        clamp_limit(args.limit),
        order,
    ))
}

fn search_argv(identity: Identity, value: Value) -> Result<Vec<String>, McpError> {
    let args: SearchMessagesArgs = parse_args(value)?;
    Ok(search_messages_argv(
        identity,
        &args.query,
        clamp_limit(args.limit),
    ))
}

fn get_chat_argv_for(identity: Identity, value: Value) -> Result<Vec<String>, McpError> {
    let args: GetChatArgs = parse_args(value)?;
    Ok(get_chat_argv(identity, &args.chat_id))
}

fn send_message_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(SEND_MESSAGE_TOOL),
        Cow::Borrowed(
            "Send a Feishu/Lark message to a chat (chat_id) or a user (user_id). Provide either \
             text or markdown content.",
        ),
        Arc::new(schema::input_schema_for::<SendMessageArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().destructive(true).open_world(true));
    tool
}

fn reply_message_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(REPLY_MESSAGE_TOOL),
        Cow::Borrowed(
            "Reply to an existing Feishu/Lark message by message_id with text or markdown, \
             optionally inside the thread.",
        ),
        Arc::new(schema::input_schema_for::<ReplyMessageArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().destructive(true).open_world(true));
    tool
}

fn list_messages_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(LIST_MESSAGES_TOOL),
        Cow::Borrowed("List recent messages in a Feishu/Lark chat (limit defaults to 20, max 50)."),
        Arc::new(schema::input_schema_for::<ListMessagesArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().read_only(true).open_world(true));
    tool
}

fn search_messages_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(SEARCH_MESSAGES_TOOL),
        Cow::Borrowed("Search Feishu/Lark messages by keyword (limit defaults to 20, max 50)."),
        Arc::new(schema::input_schema_for::<SearchMessagesArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().read_only(true).open_world(true));
    tool
}

fn get_chat_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(GET_CHAT_TOOL),
        Cow::Borrowed("Get details for a Feishu/Lark chat by chat_id."),
        Arc::new(schema::input_schema_for::<GetChatArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().read_only(true).open_world(true));
    tool
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn send_tool_uses_chat_id_and_text() {
        let argv = send_argv(Identity::Bot, json!({"chat_id": "oc_1", "text": "hi"})).unwrap();
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "+messages-send",
                "--as",
                "bot",
                "--format",
                "json",
                "--chat-id",
                "oc_1",
                "--content",
                "{\"text\":\"hi\"}"
            ]
        );
    }

    #[test]
    fn send_tool_supports_user_id_and_markdown() {
        let argv = send_argv(
            Identity::User,
            json!({"user_id": "ou_1", "markdown": "**hi**"}),
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "+messages-send",
                "--as",
                "user",
                "--format",
                "json",
                "--user-id",
                "ou_1",
                "--msg-type",
                "post",
                "--content",
                "{\"zh_cn\":{\"content\":[[{\"tag\":\"md\",\"text\":\"**hi**\"}]]}}"
            ]
        );
    }

    #[test]
    fn send_tool_rejects_both_or_neither_recipient() {
        assert!(send_argv(Identity::Bot, json!({"text": "hi"})).is_err());
        assert!(
            send_argv(
                Identity::Bot,
                json!({"chat_id": "oc", "user_id": "ou", "text": "hi"})
            )
            .is_err()
        );
    }

    #[test]
    fn send_tool_rejects_empty_body() {
        // When both text and markdown are present, the both-provided error wins
        // over the empty-body check; the message still just tells the caller to
        // pick exactly one.
        let both = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "", "markdown": "x"}),
        )
        .unwrap_err();
        assert!(both.to_string().contains("exactly one of"));
        assert!(send_argv(Identity::Bot, json!({"chat_id": "oc", "text": ""})).is_err());
        assert!(send_argv(Identity::Bot, json!({"chat_id": "oc", "text": "   "})).is_err());
        assert!(send_argv(Identity::Bot, json!({"chat_id": "oc", "markdown": ""})).is_err());
    }

    #[test]
    fn send_tool_rejects_both_or_neither_body() {
        assert!(send_argv(Identity::Bot, json!({"chat_id": "oc"})).is_err());
        assert!(
            send_argv(
                Identity::Bot,
                json!({"chat_id": "oc", "text": "a", "markdown": "b"})
            )
            .is_err()
        );
    }

    #[test]
    fn identity_is_fixed_and_not_overridable_by_args() {
        // A stray `as`/`identity` argument is rejected by deny_unknown_fields, so
        // the fixed identity can never be replaced.
        assert!(
            send_argv(
                Identity::Bot,
                json!({"chat_id": "oc", "text": "hi", "as": "user"})
            )
            .is_err()
        );
        let argv = send_argv(Identity::Bot, json!({"chat_id": "oc", "text": "hi"})).unwrap();
        assert_eq!(argv[4], "bot");
    }

    #[test]
    fn reply_tool_sets_thread_flag() {
        let argv = reply_argv(
            Identity::Bot,
            json!({"message_id": "om_1", "text": "ok", "reply_in_thread": true}),
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "+messages-reply",
                "--as",
                "bot",
                "--format",
                "json",
                "--message-id",
                "om_1",
                "--reply-in-thread",
                "--content",
                "{\"text\":\"ok\"}"
            ]
        );
    }

    #[test]
    fn list_tool_defaults_and_clamps_limit() {
        let default = list_argv(Identity::Bot, json!({"chat_id": "oc_1"})).unwrap();
        assert_eq!(default[10], "20");
        assert_eq!(default[12], "desc");

        let clamped = list_argv(Identity::Bot, json!({"chat_id": "oc_1", "limit": 500})).unwrap();
        assert_eq!(clamped[10], "50");

        let asc = list_argv(
            Identity::Bot,
            json!({"chat_id": "oc_1", "limit": 5, "order": "asc"}),
        )
        .unwrap();
        assert_eq!(asc[10], "5");
        assert_eq!(asc[12], "asc");
    }

    #[test]
    fn search_tool_clamps_limit_and_keeps_query() {
        let argv = search_argv(Identity::Bot, json!({"query": "needle", "limit": 0})).unwrap();
        assert_eq!(
            argv,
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
                "1"
            ]
        );
    }

    #[test]
    fn get_chat_tool_builds_get_argv() {
        let argv = get_chat_argv_for(Identity::Bot, json!({"chat_id": "oc_1"})).unwrap();
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "im",
                "chats",
                "get",
                "--as",
                "bot",
                "--format",
                "json",
                "--chat-id",
                "oc_1"
            ]
        );
    }

    #[test]
    fn send_tool_passes_at_and_dash_bodies_as_literal_content() {
        for body in ["@probe_secret.txt", "-", "@all notice"] {
            let argv = send_argv(Identity::Bot, json!({"chat_id": "oc", "text": body})).unwrap();
            assert!(!argv.iter().any(|p| p == "--text"));
            let content = argv
                .iter()
                .position(|p| p == "--content")
                .map(|i| &argv[i + 1])
                .unwrap();
            let parsed: serde_json::Value = serde_json::from_str(content).unwrap();
            assert_eq!(parsed["text"], serde_json::Value::String(body.to_string()));
        }
    }

    #[test]
    fn capabilities_are_captured_from_initialize_not_on_initialized() {
        use std::collections::BTreeMap;
        let server = LarkMcpServer::new(Identity::Bot);
        assert!(!server.mcp_input_declared_cached());

        let mut extensions: ExtensionCapabilities = BTreeMap::new();
        extensions.insert("mcp-input".to_string(), serde_json::Map::new());
        let declared = server.record_initialize_capabilities(Some(&extensions));
        assert!(declared);
        // The cached flag is what on_initialized consumes; it must survive even
        // though no peer_info is involved here.
        assert!(server.mcp_input_declared_cached());
    }

    #[test]
    fn capabilities_absent_leave_subscriber_disabled() {
        let server = LarkMcpServer::new(Identity::Bot);
        let declared = server.record_initialize_capabilities(None);
        assert!(!declared);
        assert!(!server.mcp_input_declared_cached());
    }

    #[test]
    fn unrelated_capabilities_leave_subscriber_disabled() {
        use std::collections::BTreeMap;
        let server = LarkMcpServer::new(Identity::Bot);
        let mut extensions: ExtensionCapabilities = BTreeMap::new();
        extensions.insert("other-extension".to_string(), serde_json::Map::new());
        let declared = server.record_initialize_capabilities(Some(&extensions));
        assert!(!declared);
        assert!(!server.mcp_input_declared_cached());
    }

    #[test]
    fn all_tool_schemas_are_objects() {
        for tool in [
            send_message_tool(),
            reply_message_tool(),
            list_messages_tool(),
            search_messages_tool(),
            get_chat_tool(),
        ] {
            assert_eq!(tool.input_schema.get("type"), Some(&json!("object")));
        }
    }
}
