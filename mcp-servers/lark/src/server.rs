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
use crate::router::InboundRouter;
use crate::schema;
use crate::subscription::mcp_input_declared;

pub const SEND_MESSAGE_TOOL: &str = "lark_send_message";
pub const REPLY_MESSAGE_TOOL: &str = "lark_reply_message";
pub const LIST_MESSAGES_TOOL: &str = "lark_list_messages";
pub const SEARCH_MESSAGES_TOOL: &str = "lark_search_messages";
pub const GET_CHAT_TOOL: &str = "lark_get_chat";
pub const AUTH_STATUS_TOOL: &str = "lark_auth_status";
pub const AUTH_LOGIN_TOOL: &str = "lark_auth_login";
pub const AUTH_POLL_TOOL: &str = "lark_auth_poll";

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
    /// Process-wide inbound router shared across all sessions. Owns the single
    /// per-app `event consume` consumer and routes messages to threads.
    router: Arc<InboundRouter>,
    /// Process-wide creator for brand-new apps (`lark-cli config init --new`).
    creator: Arc<crate::create::AppCreator>,
    /// Thread-scoped state store, shared across all sessions of one process.
    store: Arc<crate::store::Store>,
    /// The thread this session belongs to, captured from `initialize`'s
    /// `meta.threadId`. `None` in stdio mode or before initialize.
    thread_id: Mutex<Option<String>>,
    /// The (thread_id, handle) this session is registered under, so `Drop`
    /// can unregister without awaiting the tokio mutex and without deleting a
    /// newer session's peer.
    registration: std::sync::Mutex<Option<(String, crate::router::SessionHandle)>>,
    /// Whether the client declared the `mcp-input` capability. Captured during
    /// `initialize` (where the client capabilities are authoritative) so that
    /// `on_initialized` does not depend on peer-info timing.
    mcp_input_declared: AtomicBool,
}

impl LarkMcpServer {
    pub fn new(
        identity: Identity,
        store: Arc<crate::store::Store>,
        router: Arc<InboundRouter>,
        creator: Arc<crate::create::AppCreator>,
    ) -> Self {
        Self {
            identity,
            tools: Arc::new(vec![
                send_message_tool(),
                reply_message_tool(),
                list_messages_tool(),
                search_messages_tool(),
                get_chat_tool(),
                auth_status_tool(),
                auth_login_tool(),
                auth_poll_tool(),
            ]),
            router,
            creator,
            store,
            thread_id: Mutex::new(None),
            registration: std::sync::Mutex::new(None),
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

    async fn thread_id(&self) -> Option<String> {
        self.thread_id.lock().await.clone()
    }

    /// The thread this session is bound to. Stdio sessions have no thread
    /// identity, so they cannot use per-thread bots and must be rejected with a
    /// typed error rather than borrowing a global app.
    async fn require_thread_id(&self) -> Result<String, McpError> {
        self.thread_id().await.ok_or_else(|| {
            McpError::invalid_request(
                "no thread identity: this server binds a bot per thread and needs \
                 initialize meta.threadId (use the streamable HTTP transport)",
                None,
            )
        })
    }

    /// Build a typed `lark_not_bound` tool error for an unbound thread. Creating
    /// a new bot is driven by `lark_auth_login`, not by business tools, so this
    /// just tells the caller to log in first.
    async fn not_bound_result(&self, thread_id: &str) -> Result<CallToolResult, McpError> {
        let payload = serde_json::json!({
            "ok": false,
            "error": {
                "code": "lark_not_bound",
                "message": "This thread has no bound Feishu/Lark app. Call lark_auth_login to create one.",
                "thread_id": thread_id,
            }
        });
        Ok(typed_tool_error(payload))
    }

    async fn call_auth_tool(
        &self,
        tool_name: &str,
        value: Value,
        peer: rmcp::service::Peer<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let thread_id = self.require_thread_id().await?;
        match tool_name {
            AUTH_STATUS_TOOL => {
                let binding = self
                    .store
                    .get_binding(&thread_id)
                    .await
                    .map_err(store_error)?;
                let summary = match binding.as_ref() {
                    Some(b) => {
                        let profile = b.profile_name.clone().unwrap_or_else(|| b.app_id.clone());
                        crate::auth::status(&profile).await.ok()
                    }
                    None => None,
                };
                let payload = serde_json::json!({
                    "ok": true,
                    "thread_id": thread_id,
                    "bound": binding.is_some(),
                    "binding": binding.as_ref().map(|b| serde_json::json!({
                        "app_id": b.app_id,
                        "bot_open_id": b.bot_open_id,
                        "bound_at": b.bound_at,
                    })),
                    "auth": summary.map(|s| serde_json::json!({
                        "app_id": s.app_id,
                        "bot_ready": s.bot_ready,
                        "user_ready": s.user_ready,
                        "user_open_id": s.user_open_id,
                        "expires_at": s.expires_at,
                    })),
                });
                Ok(typed_tool_ok(payload))
            }
            AUTH_LOGIN_TOOL => {
                // `lark_auth_login` takes no arguments: the server decides based
                // on the thread's binding. `deny_unknown_fields` on `NoArgs`
                // already rejects any `app_id` the caller might pass.
                parse_args::<NoArgs>(value)?;
                let existing = self
                    .store
                    .get_binding(&thread_id)
                    .await
                    .map_err(store_error)?;
                if let Some(binding) = existing {
                    // Already bound: do not create a second app.
                    return Ok(typed_tool_ok(serde_json::json!({
                        "ok": true,
                        "status": "already_bound",
                        "thread_id": thread_id,
                        "app_id": binding.app_id,
                    })));
                }
                match self.creator.start(&thread_id).await {
                    Ok(crate::create::StartOutcome::Pending {
                        verification_url,
                        expires_at,
                    }) => Ok(typed_tool_ok(serde_json::json!({
                        "ok": true,
                        "status": "needs_setup",
                        "thread_id": thread_id,
                        "verification_url": verification_url,
                        "expires_at": expires_at,
                    }))),
                    Ok(crate::create::StartOutcome::Busy) => {
                        Ok(typed_tool_error(serde_json::json!({
                            "ok": false,
                            "error": {
                                "code": "lark_create_busy",
                                "message": "Another app creation is already in progress; poll it or retry shortly.",
                            }
                        })))
                    }
                    Err(err) => Ok(typed_tool_error(serde_json::json!({
                        "ok": false,
                        "error": { "code": "lark_auth_failed", "message": err.to_string() }
                    }))),
                }
            }
            AUTH_POLL_TOOL => {
                self.store
                    .cleanup_expired_pending(crate::store::now_unix_seconds())
                    .await
                    .map_err(store_error)?;
                let pending = match self.store.get_pending(&thread_id).await {
                    Ok(Some(pending)) => pending,
                    Ok(None) => {
                        return Ok(typed_tool_error(serde_json::json!({
                            "ok": false,
                            "error": {
                                "code": "lark_auth_pending",
                                "message": "No pending app creation for this thread (start with lark_auth_login).",
                            }
                        })));
                    }
                    Err(err) => return Err(store_error(err)),
                };
                if pending.mode != crate::store::PendingMode::Create {
                    // A leftover device-flow row from an older version has no
                    // creation child to poll; drop it so the caller restarts.
                    let _ = self.store.delete_pending(&thread_id).await;
                    return Ok(typed_tool_error(serde_json::json!({
                        "ok": false,
                        "error": {
                            "code": "lark_auth_pending",
                            "message": "Stale pending authorization cleared; call lark_auth_login again.",
                        }
                    })));
                }
                match self.creator.poll(&thread_id).await {
                    Ok(crate::create::PollOutcome::Created {
                        app_id,
                        profile_name,
                    }) => {
                        if let Err(err) = self
                            .store
                            .complete_auth_with_profile(
                                &thread_id,
                                &app_id,
                                None,
                                &crate::store::now_iso(),
                                Some(&profile_name),
                            )
                            .await
                        {
                            return Err(store_error(err));
                        }
                        // Re-target inbound push to the newly bound app so the
                        // thread immediately receives its own bot's events.
                        self.retarget_subscriber(Some(app_id.clone()), Some(profile_name), peer)
                            .await;
                        Ok(typed_tool_ok(serde_json::json!({
                            "ok": true,
                            "status": "bound",
                            "thread_id": thread_id,
                            "app_id": app_id,
                            "bound": true,
                        })))
                    }
                    Ok(crate::create::PollOutcome::Pending) => {
                        Ok(typed_tool_error(serde_json::json!({
                            "ok": false,
                            "error": {
                                "code": "lark_auth_pending",
                                "message": "App creation is still pending; ask the user to finish and poll again.",
                                "verification_url": pending.verification_url,
                            }
                        })))
                    }
                    Ok(crate::create::PollOutcome::Failed(message)) => {
                        let _ = self.store.delete_pending(&thread_id).await;
                        Ok(typed_tool_error(serde_json::json!({
                            "ok": false,
                            "error": { "code": "lark_auth_failed", "message": message }
                        })))
                    }
                    Err(err) => {
                        // An internal poll error must not destroy the pending
                        // row or its app; the caller can retry.
                        Ok(typed_tool_error(serde_json::json!({
                            "ok": false,
                            "error": { "code": "lark_auth_failed", "message": err.to_string() }
                        })))
                    }
                }
            }
            other => Err(McpError::invalid_params(
                format!("unknown auth tool: {other}"),
                None,
            )),
        }
    }

    /// Re-register this thread with the shared router under `app_id` (or the
    /// legacy default consumer when `None`). Used when a thread binds to an app
    /// mid-session, so inbound push matches outbound immediately.
    async fn retarget_subscriber(
        &self,
        app_id: Option<String>,
        profile_name: Option<String>,
        peer: rmcp::service::Peer<RoleServer>,
    ) {
        // Respect the capability gate: a session that never declared `mcp-input`
        // must not become a delivery target (its client would drop the pushes).
        if !self.mcp_input_declared_cached() {
            return;
        }
        let Some(thread_id) = self.thread_id().await else {
            // No thread identity: nothing to route to.
            return;
        };
        if app_id.is_none() {
            // Unbinding: drop any existing registration for this thread so a
            // stale peer is not left behind. Re-registering `None` is refused
            // by the router anyway, so this is the only way to clear it.
            self.unregister_current();
            return;
        }
        let handle = self
            .router
            .register_thread(&thread_id, app_id, profile_name, peer);
        if let (Some(handle), Ok(mut guard)) = (handle, self.registration.lock()) {
            *guard = Some((thread_id, handle));
        }
        tracing::info!("inbound Lark message push re-targeted to the bound app");
    }

    /// Remove this session's current registration (if any), then forget it.
    fn unregister_current(&self) {
        let registration = match self.registration.lock() {
            Ok(mut guard) => guard.take(),
            Err(_) => return,
        };
        if let Some((thread_id, handle)) = registration {
            self.router.unregister_thread(&thread_id, &handle);
        }
    }
}

impl Drop for LarkMcpServer {
    fn drop(&mut self) {
        // The session is ending; stop routing to its (now dead) peer so the
        // consumer never pushes into a closed session and is reclaimed once the
        // last thread for its app leaves. The session handle ensures an old
        // session never deletes a newer session registered under the same thread.
        self.unregister_current();
    }
}

impl ServerHandler for LarkMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            instructions: Some(
                "Feishu/Lark IM tools backed by the local lark-cli. Each thread is bound to \
                 one Feishu/Lark app; an unbound thread must call lark_auth_login first. \
                 Sending identity defaults to bot (LARK_AS). \
                 Inbound messages arrive as mcp-input with `text` set to a structured JSON \
                 envelope: {source:\"lark\", chat:{id,type}, thread:{thread_id,root_id,reply_to}, \
                 sender:{id,type}, message:{id,type,create_time}, mentions, text}. The human-readable \
                 body is in the `text` field. To reply, use this server's `lark_reply_message` with \
                 message_id set to message.id, or the client `reply` tool with source=\"lark\" and \
                 message_id set to message.id; \
                 if thread.thread_id is non-null, set reply_in_thread=true to answer inside the same \
                 thread, otherwise reply to the chat normally. A reply automatically quotes the parent \
                 message (there is no separate quote field)."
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
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let tool_name = request.name.to_string();
        let value = Value::Object(
            request
                .arguments
                .unwrap_or_default()
                .into_iter()
                .collect::<serde_json::Map<String, Value>>(),
        );

        // Auth tools operate on the thread's own pending/binding state; they do
        // not require an existing binding (that is the whole point).
        if matches!(
            tool_name.as_str(),
            AUTH_STATUS_TOOL | AUTH_LOGIN_TOOL | AUTH_POLL_TOOL
        ) {
            return self.call_auth_tool(&tool_name, value, context.peer).await;
        }

        // Every IM tool resolves the app from the thread binding. An unbound
        // thread gets a typed `lark_not_bound` telling it to run
        // `lark_auth_login` (which creates a new bot), never a silent fallback
        // to a global default app.
        let thread_id = self.require_thread_id().await?;
        let binding = match self.store.get_binding(&thread_id).await {
            Ok(Some(binding)) => binding,
            Ok(None) => return self.not_bound_result(&thread_id).await,
            Err(err) => {
                return Err(McpError::internal_error(
                    format!("lark binding lookup failed: {err}"),
                    None,
                ));
            }
        };

        let argv = match tool_name.as_str() {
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
        let profile = binding
            .profile_name
            .clone()
            .unwrap_or_else(|| binding.app_id.clone());
        let argv = crate::cli::with_profile(argv, &profile);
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
        let thread_id = request
            .meta
            .as_ref()
            .and_then(|meta| meta.0.get("threadId"))
            .and_then(Value::as_str)
            .or_else(|| {
                // Some rmcp versions hoist request-level `_meta` into the
                // context rather than `params.meta`; accept either.
                context.meta.0.get("threadId").and_then(Value::as_str)
            })
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        tracing::info!(?thread_id, "lark initialize captured thread identity");
        if context.peer.peer_info().is_none() {
            context.peer.set_peer_info(request);
        }
        async move {
            *self.thread_id.lock().await = thread_id;
            Ok(self.get_info())
        }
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
            // Only thread-scoped HTTP sessions participate in inbound routing.
            // The legacy stdio transport has no thread identity and is not a
            // delivery target (it is used only for tools/list and transport
            // tests); do not register it.
            let Some(thread_id) = self.thread_id().await else {
                tracing::info!("no thread identity; inbound Lark push not registered");
                return;
            };
            // Scope inbound push to the thread's bound app when one exists, so a
            // per-thread bot receives its own events rather than the CLI's
            // currently-active app.
            let binding = self.store.get_binding(&thread_id).await.ok().flatten();
            let Some(binding) = binding else {
                // Unbound thread: nothing to consume yet. Auth retarget will
                // register once an app is bound.
                tracing::info!(
                    thread_id = %thread_id,
                    "inbound Lark push deferred until the thread binds an app"
                );
                return;
            };
            let profile = binding
                .profile_name
                .clone()
                .unwrap_or(binding.app_id.clone());
            let handle = self.router.register_thread(
                &thread_id,
                Some(binding.app_id),
                Some(profile),
                context.peer.clone(),
            );
            if let (Some(handle), Ok(mut guard)) = (handle, self.registration.lock()) {
                *guard = Some((thread_id.clone(), handle));
            }
            tracing::info!(thread_id = %thread_id, "inbound Lark message push registered");
        }
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, McpError> {
    serde_json::from_value(value).map_err(|err| McpError::invalid_params(err.to_string(), None))
}

fn typed_tool_ok(payload: Value) -> CallToolResult {
    CallToolResult {
        content: vec![Content::text(payload.to_string())],
        structured_content: Some(payload),
        is_error: Some(false),
        meta: None,
    }
}

fn typed_tool_error(payload: Value) -> CallToolResult {
    CallToolResult {
        content: vec![Content::text(payload.to_string())],
        structured_content: Some(payload),
        is_error: Some(true),
        meta: None,
    }
}

fn store_error(err: anyhow::Error) -> McpError {
    McpError::internal_error(format!("lark state store error: {err}"), None)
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

fn auth_status_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(AUTH_STATUS_TOOL),
        Cow::Borrowed(
            "Report this thread's bound Feishu/Lark app and its auth status \
             (bot/user readiness, token expiry).",
        ),
        Arc::new(schema::input_schema_for::<NoArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().read_only(true));
    tool
}

fn auth_login_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(AUTH_LOGIN_TOOL),
        Cow::Borrowed(
            "Create a brand-new Feishu/Lark bot for this thread. Takes no arguments: \
             the server checks whether the thread is already bound. On an unbound \
             thread it starts `lark-cli config init --new` against the real config \
             with a unique profile name and returns status=needs_setup with a verification_url for \
             the user to complete in the browser; finish with lark_auth_poll. On an \
             already-bound thread it returns status=already_bound and creates nothing.",
        ),
        Arc::new(schema::input_schema_for::<NoArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().open_world(true));
    tool
}

fn auth_poll_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(AUTH_POLL_TOOL),
        Cow::Borrowed(
            "Complete a pending app creation for this thread. Succeeds only when \
             the creation child has exited 0 and the new app is visible in \
             `profile list`; then the thread is bound to it and inbound push is \
             re-targeted to it.",
        ),
        Arc::new(schema::input_schema_for::<NoArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().open_world(true));
    tool
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_server() -> LarkMcpServer {
        let store = Arc::new(
            futures_lite_block_on(crate::store::Store::open_in_memory()).expect("in-memory store"),
        );
        let router = Arc::new(InboundRouter::new(Arc::clone(&store)));
        let creator = Arc::new(crate::create::AppCreator::new(
            Arc::clone(&store),
            &std::env::temp_dir(),
        ));
        LarkMcpServer::new(Identity::Bot, store, router, creator)
    }

    #[tokio::test]
    async fn thread_binding_resolves_the_bound_app() {
        let store = crate::store::Store::open_in_memory().await.unwrap();
        store
            .upsert_binding("thread-1", "cli_a", Some("ou_a"), &crate::store::now_iso())
            .await
            .unwrap();
        let binding = store.get_binding("thread-1").await.unwrap().unwrap();
        assert_eq!(binding.app_id, "cli_a");
        // A different thread with no binding is independent.
        assert!(store.get_binding("thread-2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn unbound_thread_payload_is_typed_lark_not_bound() {
        let store = Arc::new(crate::store::Store::open_in_memory().await.unwrap());
        let router = Arc::new(InboundRouter::new(Arc::clone(&store)));
        let creator = Arc::new(crate::create::AppCreator::new(
            Arc::clone(&store),
            &std::env::temp_dir(),
        ));
        let server = LarkMcpServer::new(Identity::Bot, store, router, creator);
        let result = server.not_bound_result("thread-x").await.unwrap();
        let payload = result.structured_content.unwrap();
        assert_eq!(payload["ok"], json!(false));
        assert_eq!(payload["error"]["code"], json!("lark_not_bound"));
        assert_eq!(result.is_error, Some(true));
    }

    fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(future)
    }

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
        let server = test_server();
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
        let server = test_server();
        let declared = server.record_initialize_capabilities(None);
        assert!(!declared);
        assert!(!server.mcp_input_declared_cached());
    }

    #[test]
    fn unrelated_capabilities_leave_subscriber_disabled() {
        use std::collections::BTreeMap;
        let server = test_server();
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
            auth_status_tool(),
            auth_login_tool(),
            auth_poll_tool(),
        ] {
            assert_eq!(tool.input_schema.get("type"), Some(&json!("object")));
        }
    }
}
