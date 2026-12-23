//! `morpheus-lark-mcp` server: semantic Feishu IM tools over stdio/HTTP.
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
use crate::cli::MAX_IDEMPOTENCY_KEY_LEN;
use crate::cli::MessageBody;
use crate::cli::MessageOrder;
use crate::cli::Recipient;
use crate::cli::UploadKind;
use crate::cli::add_reaction_argv as add_reaction_argv_for;
use crate::cli::clamp_limit;
use crate::cli::get_chat_argv;
use crate::cli::get_messages_argv;
use crate::cli::list_messages_argv;
use crate::cli::reply_message_argv;
use crate::cli::run_json;
use crate::cli::search_messages_argv;
use crate::cli::send_message_argv;
use crate::cli::upload_file_argv;
use crate::router::InboundRouter;
use crate::schema;
use crate::subscription::mcp_input_declared;

pub const SEND_MESSAGE_TOOL: &str = "lark_send_message";
pub const REPLY_MESSAGE_TOOL: &str = "lark_reply_message";
pub const ADD_REACTION_TOOL: &str = "lark_add_reaction";
pub const LIST_MESSAGES_TOOL: &str = "lark_list_messages";
pub const SEARCH_MESSAGES_TOOL: &str = "lark_search_messages";
pub const GET_MESSAGES_TOOL: &str = "lark_get_messages";
pub const GET_CHAT_TOOL: &str = "lark_get_chat";
pub const UPLOAD_FILE_TOOL: &str = "lark_upload_file";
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
    /// Plain-text body. Mutually exclusive with every other content field.
    text: Option<String>,
    /// Markdown body, sent as a `post` message. Mutually exclusive with every
    /// other content field.
    markdown: Option<String>,
    /// Raw `post` content JSON (e.g. `{"zh_cn":{"title":"T","content":[...]}}`).
    /// Mutually exclusive with every other content field.
    post: Option<String>,
    /// Raw interactive card JSON, sent with `--msg-type interactive`.
    /// Mutually exclusive with every other content field.
    interactive: Option<String>,
    /// Pre-uploaded `img_...` image key or http(s) URL.
    image: Option<String>,
    /// Pre-uploaded `file_...` key or http(s) URL, sent as a file message.
    file: Option<String>,
    /// Pre-uploaded `file_...` key or http(s) URL, sent as a video. Requires
    /// `video_cover`.
    video: Option<String>,
    /// Pre-uploaded `img_...` cover key or http(s) URL for `video`.
    video_cover: Option<String>,
    /// Pre-uploaded `file_...` Opus key or http(s) URL, sent as a voice message.
    audio: Option<String>,
    /// Attachment-zone file/folder keys (`file_...`) for a markdown or post body.
    #[serde(default)]
    attachments: Vec<String>,
    /// Idempotency key, max 50 characters (dedupes sends within 1 hour).
    idempotency_key: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplyMessageArgs {
    /// Message id to reply to (`om_...`).
    message_id: String,
    /// Plain-text body. Mutually exclusive with every other content field.
    text: Option<String>,
    /// Markdown body, sent as a `post` message. Mutually exclusive with every
    /// other content field.
    markdown: Option<String>,
    /// Raw `post` content JSON. Mutually exclusive with every other content field.
    post: Option<String>,
    /// Raw interactive card JSON, sent with `--msg-type interactive`.
    /// Mutually exclusive with every other content field.
    interactive: Option<String>,
    /// Pre-uploaded `img_...` image key or http(s) URL.
    image: Option<String>,
    /// Pre-uploaded `file_...` key or http(s) URL, sent as a file message.
    file: Option<String>,
    /// Pre-uploaded `file_...` key or http(s) URL, sent as a video. Requires
    /// `video_cover`.
    video: Option<String>,
    /// Pre-uploaded `img_...` cover key or http(s) URL for `video`.
    video_cover: Option<String>,
    /// Pre-uploaded `file_...` Opus key or http(s) URL, sent as a voice message.
    audio: Option<String>,
    /// Attachment-zone file/folder keys (`file_...`) for a markdown or post body.
    #[serde(default)]
    attachments: Vec<String>,
    /// Idempotency key, max 50 characters (dedupes sends within 1 hour).
    idempotency_key: Option<String>,
    /// Reply inside the message thread instead of the main chat stream.
    #[serde(default)]
    reply_in_thread: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum UploadKindArg {
    /// Image, returned as an `img_...` key.
    Image,
    /// Generic file attachment, returned as a `file_...` key.
    File,
    /// Opus voice audio, returned as a `file_...` key.
    Audio,
    /// MP4 video, returned as a `file_...` key.
    Video,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddReactionArgs {
    /// Message id to react to (`om_...`).
    message_id: String,
    /// Feishu emoji type name, e.g. `OnIt`, `OK`, `DONE`, `SMILE`.
    emoji_type: String,
}

impl From<UploadKindArg> for UploadKind {
    fn from(value: UploadKindArg) -> Self {
        match value {
            UploadKindArg::Image => UploadKind::Image,
            UploadKindArg::File => UploadKind::File,
            UploadKindArg::Audio => UploadKind::Audio,
            UploadKindArg::Video => UploadKind::Video,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UploadFileArgs {
    /// Local file path to upload. Resolved against the server's working
    /// directory; must be an existing regular file.
    path: String,
    /// What the file is for; picks the upload endpoint and key prefix.
    kind: UploadKindArg,
    /// Uploaded file name. Defaults to the path's file name.
    file_name: Option<String>,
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
    /// Keyword to search for. May be empty (or omitted) when `chat_id`/`start`/
    /// `end` filters are supplied.
    #[serde(default)]
    query: String,
    /// Max messages to return. Defaults to 20, clamped to 50.
    limit: Option<usize>,
    /// Restrict to chat ids (`oc_...`, comma-separated for several chats).
    chat_id: Option<String>,
    /// Start of the time range, ISO 8601 with local timezone offset
    /// (e.g. `2026-03-24T00:00:00+08:00`).
    start: Option<String>,
    /// End of the time range, ISO 8601 with local timezone offset
    /// (e.g. `2026-03-25T23:59:59+08:00`).
    end: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetMessagesArgs {
    /// Message ids to fetch (`om_...`). Max 50 ids across `message_ids` and
    /// `message_ids_csv`.
    #[serde(default)]
    message_ids: Vec<String>,
    /// Comma-separated message ids (`om_a,om_b`), merged with `message_ids`.
    message_ids_csv: Option<String>,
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
    /// The global push peer this session registered (if it is the push
    /// channel), so `Drop` can clear exactly this one without removing a newer
    /// reconnected channel.
    push_registration: std::sync::Mutex<Option<Arc<dyn crate::router::Delivery>>>,
    /// Whether the client declared the `mcp-input` capability. Captured during
    /// `initialize` (where the client capabilities are authoritative) so that
    /// `on_initialized` does not depend on peer-info timing.
    mcp_input_declared: AtomicBool,
    /// Whether this session is the app-server's single global push channel,
    /// captured from `initialize`'s `_meta.mcpInputRole == "push"`.
    ///
    /// A push channel serves many threads: it does not belong to one thread,
    /// registers as the router's global delivery target, and receives pushes
    /// tagged with `_meta.threadId`. Business sessions leave this `false` and
    /// keep the per-thread behavior.
    is_push_channel: AtomicBool,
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
                add_reaction_tool(),
                list_messages_tool(),
                search_messages_tool(),
                get_messages_tool(),
                get_chat_tool(),
                upload_file_tool(),
                auth_status_tool(),
                auth_login_tool(),
                auth_poll_tool(),
            ]),
            router,
            creator,
            store,
            thread_id: Mutex::new(None),
            registration: std::sync::Mutex::new(None),
            push_registration: std::sync::Mutex::new(None),
            mcp_input_declared: AtomicBool::new(false),
            is_push_channel: AtomicBool::new(false),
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

    /// Resolve the thread a request operates on.
    ///
    /// The caller's thread identity travels on every `tools/call` as
    /// `params._meta.threadId` (written by the MCP client, see
    /// `mcp_types::tool_call::MCP_TOOL_THREAD_ID_META_KEY`), so a single server
    /// session can serve several threads when the transport is shared. The
    /// per-request value is authoritative; the identity captured at
    /// `initialize` is only a fallback for clients that still send it once
    /// (e.g. older stdio sessions). A request without either is rejected with a
    /// typed error rather than borrowing a global app.
    async fn require_thread_id(
        &self,
        request_thread_id: Option<String>,
    ) -> Result<String, McpError> {
        if let Some(thread_id) = request_thread_id {
            return Ok(thread_id);
        }
        self.thread_id().await.ok_or_else(|| {
            McpError::invalid_request(
                "no thread identity: this server binds a bot per thread and needs \
                 params._meta.threadId on the request (or initialize meta.threadId)",
                None,
            )
        })
    }

    /// Build a typed `lark_not_bound` tool error for an unbound thread. Creating
    /// a new bot is driven by `lark_auth_login`, not by business tools, so this
    /// just tells the caller to log in first.
    fn not_bound_result(&self, thread_id: &str) -> Result<CallToolResult, McpError> {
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
        thread_id: String,
        peer: rmcp::service::Peer<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        match tool_name {
            AUTH_STATUS_TOOL => {
                let binding = self
                    .store
                    .get_binding(&thread_id)
                    .await
                    .map_err(store_error)?;
                let (summary, auth_error) = match binding.as_ref() {
                    Some(b) => match crate::auth::status(b.profile_name_or_app_id()).await {
                        Ok(summary) => (Some(summary), None),
                        Err(err) => {
                            tracing::warn!(
                                thread_id = %thread_id,
                                app_id = %b.app_id,
                                error = %err,
                                "lark-cli auth status failed for bound app"
                            );
                            (None, Some(err.to_string()))
                        }
                    },
                    None => (None, None),
                };
                let mut payload = serde_json::json!({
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
                if let Some(err) = auth_error {
                    payload["auth_error"] = serde_json::json!(err);
                }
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
                    self.store
                        .delete_pending(&thread_id)
                        .await
                        .map_err(store_error)?;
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
                        self.retarget_subscriber(
                            thread_id.clone(),
                            app_id.clone(),
                            Some(profile_name),
                            peer,
                        )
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
                        self.store
                            .delete_pending(&thread_id)
                            .await
                            .map_err(store_error)?;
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

    /// Re-register this thread with the shared router under `app_id`. Used when
    /// a thread binds to an app mid-session, so inbound push matches outbound
    /// immediately.
    async fn retarget_subscriber(
        &self,
        thread_id: String,
        app_id: String,
        profile_name: Option<String>,
        peer: rmcp::service::Peer<RoleServer>,
    ) {
        // The binding was already persisted; refresh the router's bound-app
        // cache first so this app's inbound consumer is (re)started regardless
        // of whether *this* session can receive pushes. The consumer is a
        // service-level channel for the app, not tied to a capable session.
        self.router.refresh_bound_apps().await;
        // Respect the capability gate: a session that never declared `mcp-input`
        // must not become a delivery target (its client would drop the pushes).
        if !self.mcp_input_declared_cached() {
            return;
        }
        let handle = self
            .router
            .register_thread(&thread_id, Some(app_id), profile_name, peer);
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
        // If this session was the global push channel, clear exactly its slot so
        // a newer reconnected channel (registered under a different Arc) is not
        // removed.
        if let Ok(mut guard) = self.push_registration.lock()
            && let Some(delivery) = guard.take()
        {
            self.router.clear_push_peer_if(&delivery);
        }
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
                 message_id set to message.id (the client `reply` tool only answers App inputs and \
                 rejects source=\"lark\"); \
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
        let value = Value::Object(request.arguments.unwrap_or_default());
        // The thread identity travels per request as `params._meta.threadId`,
        // so one shared server session can serve several threads. rmcp hoists
        // the request-level `_meta` into the context, so read it there.
        let request_thread_id = thread_id_from_meta(&context.meta);

        // Auth tools operate on the thread's own pending/binding state; they do
        // not require an existing binding (that is the whole point).
        if matches!(
            tool_name.as_str(),
            AUTH_STATUS_TOOL | AUTH_LOGIN_TOOL | AUTH_POLL_TOOL
        ) {
            let thread_id = self.require_thread_id(request_thread_id).await?;
            return self
                .call_auth_tool(&tool_name, value, thread_id, context.peer)
                .await;
        }

        // Every IM tool resolves the app from the thread binding. An unbound
        // thread gets a typed `lark_not_bound` telling it to run
        // `lark_auth_login` (which creates a new bot), never a silent fallback
        // to a global default app.
        let thread_id = self.require_thread_id(request_thread_id).await?;
        let binding = match self.store.get_binding(&thread_id).await {
            Ok(Some(binding)) => binding,
            Ok(None) => return self.not_bound_result(&thread_id),
            Err(err) => {
                return Err(McpError::internal_error(
                    format!("lark binding lookup failed: {err}"),
                    None,
                ));
            }
        };

        // Argument validation errors are returned as typed tool errors (not
        // JSON-RPC errors) for every IM tool, so the model can see the stable
        // `code` and correct the call.
        let argv = match tool_name.as_str() {
            SEND_MESSAGE_TOOL => match send_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            REPLY_MESSAGE_TOOL => match reply_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            ADD_REACTION_TOOL => match add_reaction_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            UPLOAD_FILE_TOOL => match upload_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            LIST_MESSAGES_TOOL => match list_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            SEARCH_MESSAGES_TOOL => match search_argv(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            GET_MESSAGES_TOOL => match get_messages_argv_for(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            GET_CHAT_TOOL => match get_chat_argv_for(self.identity, value) {
                Ok(argv) => argv,
                Err(err) => return Ok(err.into_tool_error()),
            },
            other => {
                return Err(McpError::invalid_params(
                    format!("unknown tool: {other}"),
                    None,
                ));
            }
        };
        let argv = crate::cli::with_profile(argv, binding.profile_name_or_app_id());
        let structured = run_json(&argv).await.map_err(|err| {
            McpError::internal_error(format!("lark-cli invocation failed: {err}"), None)
        })?;
        Ok(CallToolResult::structured(structured))
    }

    fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<InitializeResult, McpError>> + Send + '_ {
        // Capture the client capabilities here: `initialize` is the authoritative
        // source, and `on_initialized` may fire before peer info is readable.
        self.record_initialize_capabilities(request.capabilities.extensions.as_ref());
        // A dedicated push channel marks itself in `initialize._meta`; it is the
        // app-server's single global delivery target and belongs to no thread.
        let is_push_channel = request
            .meta
            .as_ref()
            .and_then(|meta| meta.0.get("mcpInputRole"))
            .and_then(Value::as_str)
            .or_else(|| context.meta.0.get("mcpInputRole").and_then(Value::as_str))
            == Some("push");
        self.is_push_channel
            .store(is_push_channel, Ordering::SeqCst);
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
        tracing::info!(
            ?thread_id,
            is_push_channel,
            "lark initialize captured thread identity"
        );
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
        let is_push_channel = self.is_push_channel.load(Ordering::SeqCst);
        async move {
            if !declared {
                tracing::info!(
                    "client declared no mcp-input capability; inbound Lark push disabled"
                );
                return;
            }
            // The global push channel belongs to no thread: it registers as the
            // router's single delivery target and receives pushes tagged with
            // `_meta.threadId`. It does not consume a per-thread slot.
            if is_push_channel {
                let delivery: Arc<dyn crate::router::Delivery> = Arc::new(context.peer.clone());
                self.router.register_push_peer(Arc::clone(&delivery));
                if let Ok(mut guard) = self.push_registration.lock() {
                    *guard = Some(delivery);
                }
                tracing::info!("global inbound Lark push channel registered");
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
            let binding = match self.store.get_binding(&thread_id).await {
                Ok(binding) => binding,
                Err(err) => {
                    tracing::warn!(
                        thread_id = %thread_id,
                        error = %err,
                        "failed to read thread binding; inbound Lark push not registered"
                    );
                    return;
                }
            };
            let Some(binding) = binding else {
                // Unbound thread: nothing to consume yet. Auth retarget will
                // register once an app is bound.
                tracing::info!(
                    thread_id = %thread_id,
                    "inbound Lark push deferred until the thread binds an app"
                );
                return;
            };
            let profile = binding.profile_name_or_app_id().to_string();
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

fn parse_im_args<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, ArgError> {
    serde_json::from_value(value).map_err(|err| ArgError::MalformedArgs(err.to_string()))
}

/// The thread identity a tool call targets, read from request `_meta`.
///
/// The MCP client attaches `threadId` to every `tools/call` (see
/// `mcp_types::tool_call::MCP_TOOL_THREAD_ID_META_KEY`), so a single shared
/// server session can serve several threads. Empty values are ignored so a
/// blank `_meta.threadId` never masquerades as a real thread.
fn thread_id_from_meta(meta: &rmcp::model::Meta) -> Option<String> {
    meta.0
        .get("threadId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn typed_tool_ok(payload: Value) -> CallToolResult {
    CallToolResult::structured(payload)
}

fn typed_tool_error(payload: Value) -> CallToolResult {
    CallToolResult::structured_error(payload)
}

fn store_error(err: anyhow::Error) -> McpError {
    McpError::internal_error(format!("lark state store error: {err}"), None)
}

/// Typed validation failure for a send/reply/upload argument set.
///
/// Each variant carries a stable machine-readable `code` so callers can branch
/// on the failure without parsing prose. The message tells the model exactly
/// how to correct the call.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ArgError {
    RecipientMissing,
    RecipientConflict,
    BodyMissing,
    BodyConflict,
    BodyEmpty,
    VideoCoverMissing,
    VideoCoverWithoutVideo,
    AttachmentsNeedPost,
    AttachmentsConflictFiles,
    IdempotencyKeyEmpty,
    IdempotencyKeyTooLong(usize),
    ReactionMessageMissing,
    ReactionEmojiMissing,
    InvalidMedia {
        field: &'static str,
        expected: &'static str,
    },
    InvalidJson {
        field: &'static str,
    },
    MalformedArgs(String),
    MessageIdsMissing,
    MessageIdsTooMany {
        max: usize,
        count: usize,
    },
    UploadNotFound(String),
    UploadNotAFile(String),
    UploadOutsideAllowedRoot(String),
    UploadMissingName,
}

impl ArgError {
    fn code(&self) -> &'static str {
        match self {
            ArgError::RecipientMissing
            | ArgError::RecipientConflict
            | ArgError::BodyMissing
            | ArgError::BodyConflict
            | ArgError::BodyEmpty
            | ArgError::VideoCoverMissing
            | ArgError::VideoCoverWithoutVideo
            | ArgError::AttachmentsNeedPost
            | ArgError::AttachmentsConflictFiles
            | ArgError::IdempotencyKeyEmpty
            | ArgError::IdempotencyKeyTooLong(_)
            | ArgError::ReactionMessageMissing
            | ArgError::ReactionEmojiMissing
            | ArgError::InvalidMedia { .. }
            | ArgError::InvalidJson { .. }
            | ArgError::MalformedArgs(_)
            | ArgError::MessageIdsMissing
            | ArgError::MessageIdsTooMany { .. } => "lark_invalid_argument",
            ArgError::UploadNotFound(_)
            | ArgError::UploadNotAFile(_)
            | ArgError::UploadOutsideAllowedRoot(_)
            | ArgError::UploadMissingName => "lark_upload_invalid_path",
        }
    }

    fn message(&self) -> String {
        match self {
            ArgError::RecipientMissing => "one of `chat_id` or `user_id` is required".to_string(),
            ArgError::RecipientConflict => {
                "provide exactly one of `chat_id` or `user_id`, not both".to_string()
            }
            ArgError::BodyMissing => {
                "one content field is required: `text`, `markdown`, `post`, `interactive`, \
                 `image`, `file`, `video`, or `audio`"
                    .to_string()
            }
            ArgError::BodyConflict => {
                "provide exactly one content field (`text`, `markdown`, `post`, `interactive`, \
                 `image`, `file`, `video`, or `audio`), not several"
                    .to_string()
            }
            ArgError::BodyEmpty => "message body must not be empty".to_string(),
            ArgError::VideoCoverMissing => {
                "`video` requires `video_cover` (an `img_...` key or http(s) URL)".to_string()
            }
            ArgError::VideoCoverWithoutVideo => {
                "`video_cover` is only valid together with `video`".to_string()
            }
            ArgError::AttachmentsNeedPost => {
                "`attachments` is only valid with `markdown` or `post` (the post attachment zone)"
                    .to_string()
            }
            ArgError::AttachmentsConflictFiles => {
                "`post` JSON already has a non-empty top-level `files` array; omit \
                 `attachments` or remove `files` from `post`"
                    .to_string()
            }
            ArgError::IdempotencyKeyEmpty => "`idempotency_key` must not be empty".to_string(),
            ArgError::IdempotencyKeyTooLong(len) => format!(
                "`idempotency_key` is {len} characters; the maximum is {MAX_IDEMPOTENCY_KEY_LEN}"
            ),
            ArgError::ReactionMessageMissing => {
                "`message_id` is required to add a reaction".to_string()
            }
            ArgError::ReactionEmojiMissing => {
                "`emoji_type` must not be empty (e.g. OnIt, OK, DONE, SMILE)".to_string()
            }
            ArgError::InvalidMedia { field, expected } => format!(
                "`{field}` must be {expected}; upload the file first with lark_upload_file \
                 and pass the returned key"
            ),
            ArgError::InvalidJson { field } => {
                format!("`{field}` must be a JSON object string")
            }
            ArgError::MalformedArgs(detail) => format!("invalid arguments: {detail}"),
            ArgError::MessageIdsMissing => {
                "`message_ids` or `message_ids_csv` must provide at least one message id"
                    .to_string()
            }
            ArgError::MessageIdsTooMany { max, count } => {
                format!("at most {max} message ids may be requested at once (got {count})")
            }
            ArgError::UploadNotFound(path) => {
                format!("upload path does not exist: {path}")
            }
            ArgError::UploadNotAFile(path) => {
                format!("upload path is not a regular file: {path}")
            }
            ArgError::UploadOutsideAllowedRoot(path) => format!(
                "upload path {path} is outside the allowed roots (current dir or system temp dir)"
            ),
            ArgError::UploadMissingName => {
                "could not derive a file name; pass `file_name`".to_string()
            }
        }
    }

    fn into_tool_error(self) -> CallToolResult {
        typed_tool_error(serde_json::json!({
            "ok": false,
            "error": { "code": self.code(), "message": self.message() }
        }))
    }
}

impl std::fmt::Display for ArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Validate a pre-uploaded media reference: a lark key of `prefix` or an
/// http(s) URL. Local paths (absolute or relative) are rejected so the send
/// tools never read arbitrary local files.
fn validate_media(field: &'static str, prefix: &str, value: String) -> Result<String, ArgError> {
    let trimmed = value.trim();
    let is_key = trimmed.starts_with(prefix);
    let is_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if is_key || is_url {
        // Return the trimmed value so surrounding whitespace never reaches the
        // CLI as part of a key/URL.
        Ok(trimmed.to_string())
    } else {
        Err(ArgError::InvalidMedia {
            field,
            expected: if prefix == "img_" {
                "an `img_...` key or an http(s) URL"
            } else {
                "a `file_...` key or an http(s) URL"
            },
        })
    }
}

/// Require that `field` is a JSON object string. This also guarantees the value
/// starts with `{`, so `lark-cli` never treats it as `@file`/stdin.
fn validate_json_object(field: &'static str, value: String) -> Result<String, ArgError> {
    match serde_json::from_str::<Value>(&value) {
        Ok(Value::Object(_)) => Ok(value),
        _ => Err(ArgError::InvalidJson { field }),
    }
}

fn validate_attachments(attachments: Vec<String>) -> Result<Vec<String>, ArgError> {
    for attachment in &attachments {
        if !attachment.starts_with("file_") {
            return Err(ArgError::InvalidMedia {
                field: "attachments",
                expected: "`file_...` keys",
            });
        }
    }
    Ok(attachments)
}

/// Reject `attachments` on content kinds that have no attachment zone.
fn ensure_no_attachments(attachments: &[String]) -> Result<(), ArgError> {
    if attachments.is_empty() {
        Ok(())
    } else {
        Err(ArgError::AttachmentsNeedPost)
    }
}

/// Reject a `post` body that already carries a non-empty top-level `files`
/// attachment zone while `attachments` are also supplied: `lark-cli` rejects
/// the double declaration, so catch it locally with a typed error.
fn ensure_post_has_no_files(post_json: &str) -> Result<(), ArgError> {
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(post_json)
        && map
            .get("files")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty())
    {
        return Err(ArgError::AttachmentsConflictFiles);
    }
    Ok(())
}

fn validate_idempotency_key(key: Option<String>) -> Result<Option<String>, ArgError> {
    match key {
        None => Ok(None),
        Some(key) => {
            let len = key.chars().count();
            if key.trim().is_empty() {
                Err(ArgError::IdempotencyKeyEmpty)
            } else if len > MAX_IDEMPOTENCY_KEY_LEN {
                Err(ArgError::IdempotencyKeyTooLong(len))
            } else {
                Ok(Some(key))
            }
        }
    }
}

/// The content fields a caller may set, collected before mutual-exclusion
/// checks. Kept as a struct so send and reply share one validator.
struct ContentArgs {
    text: Option<String>,
    markdown: Option<String>,
    post: Option<String>,
    interactive: Option<String>,
    image: Option<String>,
    file: Option<String>,
    video: Option<String>,
    video_cover: Option<String>,
    audio: Option<String>,
    attachments: Vec<String>,
}

impl ContentArgs {
    fn message_body(self) -> Result<MessageBody, ArgError> {
        let ContentArgs {
            text,
            markdown,
            post,
            interactive,
            image,
            file,
            video,
            video_cover,
            audio,
            attachments,
        } = self;

        let content_count = [
            text.is_some(),
            markdown.is_some(),
            post.is_some(),
            interactive.is_some(),
            image.is_some(),
            file.is_some(),
            video.is_some(),
            audio.is_some(),
        ]
        .into_iter()
        .map(usize::from)
        .sum::<usize>();

        match content_count {
            0 => return Err(ArgError::BodyMissing),
            1 => {}
            _ => return Err(ArgError::BodyConflict),
        }

        let has_cover = video_cover.is_some();
        let body = if let Some(text) = text {
            if text.trim().is_empty() {
                return Err(ArgError::BodyEmpty);
            }
            ensure_no_attachments(&attachments)?;
            MessageBody::Text(text)
        } else if let Some(markdown) = markdown {
            if markdown.trim().is_empty() {
                return Err(ArgError::BodyEmpty);
            }
            MessageBody::Markdown {
                markdown,
                attachments: validate_attachments(attachments)?,
            }
        } else if let Some(post) = post {
            let attachments = validate_attachments(attachments)?;
            if !attachments.is_empty() {
                ensure_post_has_no_files(&post)?;
            }
            MessageBody::Post {
                post_json: validate_json_object("post", post)?,
                attachments,
            }
        } else if let Some(card) = interactive {
            ensure_no_attachments(&attachments)?;
            MessageBody::Interactive(validate_json_object("interactive", card)?)
        } else if let Some(image) = image {
            ensure_no_attachments(&attachments)?;
            MessageBody::Image(validate_media("image", "img_", image)?)
        } else if let Some(file) = file {
            ensure_no_attachments(&attachments)?;
            MessageBody::File(validate_media("file", "file_", file)?)
        } else if let Some(video) = video {
            ensure_no_attachments(&attachments)?;
            let cover = video_cover.ok_or(ArgError::VideoCoverMissing)?;
            MessageBody::Video {
                video: validate_media("video", "file_", video)?,
                cover: validate_media("video_cover", "img_", cover)?,
            }
        } else if let Some(audio) = audio {
            ensure_no_attachments(&attachments)?;
            MessageBody::Audio(validate_media("audio", "file_", audio)?)
        } else {
            return Err(ArgError::BodyMissing);
        };

        if has_cover && !matches!(body, MessageBody::Video { .. }) {
            return Err(ArgError::VideoCoverWithoutVideo);
        }

        Ok(body)
    }
}

/// Both `SendMessageArgs` and `ReplyMessageArgs` carry the identical content
/// fields; this expands them into `ContentArgs` without repeating the list.
macro_rules! content_args {
    ($args:expr) => {
        ContentArgs {
            text: $args.text,
            markdown: $args.markdown,
            post: $args.post,
            interactive: $args.interactive,
            image: $args.image,
            file: $args.file,
            video: $args.video,
            video_cover: $args.video_cover,
            audio: $args.audio,
            attachments: $args.attachments,
        }
    };
}

fn send_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: SendMessageArgs =
        serde_json::from_value(value).map_err(|err| ArgError::MalformedArgs(err.to_string()))?;
    let recipient = match (args.chat_id, args.user_id) {
        (Some(chat_id), None) => Recipient::ChatId(chat_id),
        (None, Some(user_id)) => Recipient::UserId(user_id),
        (Some(_), Some(_)) => return Err(ArgError::RecipientConflict),
        (None, None) => return Err(ArgError::RecipientMissing),
    };
    let body = content_args!(args).message_body()?;
    let idempotency_key = validate_idempotency_key(args.idempotency_key)?;
    Ok(send_message_argv(
        identity,
        &recipient,
        &body,
        idempotency_key.as_deref(),
    ))
}

fn reply_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: ReplyMessageArgs =
        serde_json::from_value(value).map_err(|err| ArgError::MalformedArgs(err.to_string()))?;
    let body = content_args!(args).message_body()?;
    let idempotency_key = validate_idempotency_key(args.idempotency_key)?;
    Ok(reply_message_argv(
        identity,
        &args.message_id,
        &body,
        args.reply_in_thread,
        idempotency_key.as_deref(),
    ))
}

fn add_reaction_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: AddReactionArgs =
        serde_json::from_value(value).map_err(|err| ArgError::MalformedArgs(err.to_string()))?;
    let message_id = args.message_id.trim();
    if message_id.is_empty() {
        return Err(ArgError::ReactionMessageMissing);
    }
    let emoji_type = args.emoji_type.trim();
    if emoji_type.is_empty() {
        return Err(ArgError::ReactionEmojiMissing);
    }
    Ok(add_reaction_argv_for(identity, message_id, emoji_type))
}

/// Resolve and validate an upload path: it must exist, be a regular file, and
/// live under the current working directory or the system temp dir. Symlinks
/// are resolved by `canonicalize` before the containment check.
fn resolve_upload_path(path: &str) -> Result<std::path::PathBuf, ArgError> {
    let trimmed = path.trim();
    let resolved = std::path::Path::new(trimmed)
        .canonicalize()
        .map_err(|_| ArgError::UploadNotFound(trimmed.to_string()))?;
    if !resolved.is_file() {
        return Err(ArgError::UploadNotAFile(trimmed.to_string()));
    }
    let allowed = std::env::current_dir()
        .ok()
        .and_then(|cwd| cwd.canonicalize().ok())
        .into_iter()
        .chain(std::env::temp_dir().canonicalize().ok())
        .any(|root| resolved.starts_with(root));
    if !allowed {
        return Err(ArgError::UploadOutsideAllowedRoot(trimmed.to_string()));
    }
    Ok(resolved)
}

fn upload_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: UploadFileArgs =
        serde_json::from_value(value).map_err(|err| ArgError::MalformedArgs(err.to_string()))?;
    let kind: UploadKind = args.kind.into();
    let path = resolve_upload_path(&args.path)?;
    let file_name = match args.file_name {
        Some(name) if !name.trim().is_empty() => name,
        Some(_) => return Err(ArgError::UploadMissingName),
        None => path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .ok_or(ArgError::UploadMissingName)?,
    };
    Ok(upload_file_argv(identity, kind, &path, &file_name))
}

fn list_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: ListMessagesArgs = parse_im_args(value)?;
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

fn search_argv(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: SearchMessagesArgs = parse_im_args(value)?;
    Ok(search_messages_argv(
        identity,
        &args.query,
        clamp_limit(args.limit),
        args.chat_id.as_deref(),
        args.start.as_deref(),
        args.end.as_deref(),
    ))
}

fn get_messages_argv_for(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: GetMessagesArgs = parse_im_args(value)?;
    let mut ids: Vec<String> = args
        .message_ids
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    if let Some(csv) = args.message_ids_csv {
        ids.extend(
            csv.split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string),
        );
    }
    if ids.is_empty() {
        return Err(ArgError::MessageIdsMissing);
    }
    if ids.len() > crate::cli::MAX_GET_MESSAGES {
        return Err(ArgError::MessageIdsTooMany {
            max: crate::cli::MAX_GET_MESSAGES,
            count: ids.len(),
        });
    }
    Ok(get_messages_argv(identity, &ids))
}

fn get_chat_argv_for(identity: Identity, value: Value) -> Result<Vec<String>, ArgError> {
    let args: GetChatArgs = parse_im_args(value)?;
    Ok(get_chat_argv(identity, &args.chat_id))
}

fn send_message_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(SEND_MESSAGE_TOOL),
        Cow::Borrowed(
            "Send a Feishu/Lark message to a chat (chat_id) or a user (user_id). Provide \
             exactly one content field: text, markdown, post (raw post JSON), \
             interactive (raw card JSON), image, file, video (+ video_cover), or \
             audio. `attachments` adds file_... keys to a markdown/post attachment \
             zone; `idempotency_key` (<=50 chars) dedupes sends.",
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
            "Reply to an existing Feishu/Lark message by message_id. Provide exactly one \
             content field (text, markdown, post, interactive, image, file, video \
             +video_cover, or audio); `attachments` adds file_... keys to a \
             markdown/post attachment zone; `idempotency_key` dedupes replies. Set \
             reply_in_thread to answer inside the thread.",
        ),
        Arc::new(schema::input_schema_for::<ReplyMessageArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().destructive(true).open_world(true));
    tool
}

fn add_reaction_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(ADD_REACTION_TOOL),
        Cow::Borrowed(
            "Add an emoji reaction to an existing Feishu/Lark message by message_id. This is \
             a reaction, not a text reply: use it to acknowledge a message (e.g. OnIt while \
             working, DONE when finished). `emoji_type` is the Feishu emoji enum name, such as \
             OnIt, OK, DONE, or SMILE. Use lark_reply_message to send a text reply instead.",
        ),
        Arc::new(schema::input_schema_for::<AddReactionArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().open_world(true));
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
        Cow::Borrowed(
            "Search Feishu/Lark messages by keyword, optionally narrowed by `chat_id`, \
             `start`, and `end` (ISO 8601 with local timezone offset). `query` may be \
             empty when filters are supplied. Limit defaults to 20, max 50.",
        ),
        Arc::new(schema::input_schema_for::<SearchMessagesArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().read_only(true).open_world(true));
    tool
}

fn get_messages_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(GET_MESSAGES_TOOL),
        Cow::Borrowed(
            "Fetch full Feishu/Lark messages by message ids (`om_...`), up to 50 per call. \
             Pass `message_ids` (array) or `message_ids_csv` (comma-separated). Returns \
             sender names, message type, create time, and content.",
        ),
        Arc::new(schema::input_schema_for::<GetMessagesArgs>()),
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

fn upload_file_tool() -> Tool {
    let mut tool = Tool::new(
        Cow::Borrowed(UPLOAD_FILE_TOOL),
        Cow::Borrowed(
            "Upload a local file and return the `img_...`/`file_...` key that \
             lark_send_message / lark_reply_message accept for image, file, video, \
             audio, video_cover, or post `attachments`. `kind` picks the endpoint: \
             image -> img key; file -> generic file key; audio -> Opus voice key; \
             video -> MP4 key. `path` is a local file path; the file name defaults \
             to the path's basename. It must be an existing regular file under the \
             current directory or the system temp dir.",
        ),
        Arc::new(schema::input_schema_for::<UploadFileArgs>()),
    );
    tool.annotations = Some(ToolAnnotations::new().destructive(true).open_world(true));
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

    /// Async variant of [`test_server`] for `#[tokio::test]` cases: the store
    /// opens on the current runtime instead of blocking on a fresh one.
    async fn test_server_async() -> LarkMcpServer {
        let store = Arc::new(
            crate::store::Store::open_in_memory()
                .await
                .expect("in-memory store"),
        );
        let router = Arc::new(InboundRouter::new(Arc::clone(&store)));
        let creator = Arc::new(crate::create::AppCreator::new(
            Arc::clone(&store),
            &std::env::temp_dir(),
        ));
        LarkMcpServer::new(Identity::Bot, store, router, creator)
    }

    #[test]
    fn tools_list_exposes_add_reaction() {
        let server = test_server();
        let names: Vec<&str> = server.tools.iter().map(|tool| tool.name.as_ref()).collect();
        assert!(
            names.contains(&ADD_REACTION_TOOL),
            "tools/list must expose {ADD_REACTION_TOOL}, got {names:?}"
        );
        let tool = server
            .tools
            .iter()
            .find(|tool| tool.name.as_ref() == ADD_REACTION_TOOL)
            .expect("add_reaction tool");
        assert_eq!(
            tool.annotations
                .as_ref()
                .and_then(|annotations| annotations.open_world_hint),
            Some(true)
        );
        assert_eq!(
            tool.annotations
                .as_ref()
                .and_then(|annotations| annotations.read_only_hint),
            None,
            "a reaction is a write, not a read"
        );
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

    /// One shared server session serves two threads bound to different apps:
    /// each `tools/call` resolves the app from its own `_meta.threadId`, so the
    /// two threads never cross over. This is the T1 acceptance behavior.
    #[tokio::test]
    async fn shared_session_routes_two_threads_to_their_own_apps() {
        let server = test_server_async().await;
        // Both threads are bound up front; a shared HTTP session initialized
        // without a thread identity still routes per request.
        server
            .store
            .upsert_binding("thread-a", "cli_a", Some("ou_a"), &crate::store::now_iso())
            .await
            .unwrap();
        server
            .store
            .upsert_binding("thread-b", "cli_b", Some("ou_b"), &crate::store::now_iso())
            .await
            .unwrap();

        let thread_a = server
            .require_thread_id(Some("thread-a".to_string()))
            .await
            .unwrap();
        let binding_a = server.store.get_binding(&thread_a).await.unwrap().unwrap();
        assert_eq!(binding_a.app_id, "cli_a");

        let thread_b = server
            .require_thread_id(Some("thread-b".to_string()))
            .await
            .unwrap();
        let binding_b = server.store.get_binding(&thread_b).await.unwrap().unwrap();
        assert_eq!(binding_b.app_id, "cli_b");
    }

    #[tokio::test]
    async fn require_thread_id_prefers_request_meta_over_initialize() {
        let server = test_server_async().await;
        // A session initialized for `thread-init` still resolves the per-request
        // thread when the tool call carries `_meta.threadId`. This is what lets
        // one shared HTTP session serve several threads.
        *server.thread_id.lock().await = Some("thread-init".to_string());
        let resolved = server
            .require_thread_id(Some("thread-request".to_string()))
            .await
            .unwrap();
        assert_eq!(resolved, "thread-request");
    }

    #[tokio::test]
    async fn require_thread_id_falls_back_to_initialize() {
        let server = test_server_async().await;
        *server.thread_id.lock().await = Some("thread-init".to_string());
        let resolved = server.require_thread_id(None).await.unwrap();
        assert_eq!(resolved, "thread-init");
    }

    #[tokio::test]
    async fn require_thread_id_rejects_when_no_identity() {
        let server = test_server_async().await;
        assert!(server.require_thread_id(None).await.is_err());
    }

    /// `threadId` survives the full JSON-RPC request framing into the request
    /// metadata the server reads.
    ///
    /// This mirrors the real path: rmcp deserializes the whole
    /// `Request<CallToolRequestMethod, _>` and lifts `params._meta` into the
    /// request `extensions` (not into `params.meta`), then the server reads it
    /// via `GetMeta::get_meta()` on the context. Both transports (stdio and
    /// streamable HTTP) share this framing, so this covers the client→server
    /// contract.
    #[test]
    fn thread_id_reads_from_call_tool_request_meta() {
        let raw = serde_json::json!({
            "method": "tools/call",
            "params": {
                "name": "lark_reply_message",
                "arguments": { "message_id": "om_x", "text": "hi" },
                "_meta": { "threadId": "thread-42" }
            }
        });
        let request: rmcp::model::Request<
            rmcp::model::CallToolRequestMethod,
            CallToolRequestParams,
        > = serde_json::from_value(raw).expect("valid tools/call request");
        // The `_meta` is lifted to the request extensions, which is exactly what
        // rmcp hands to the server as `RequestContext.meta`.
        assert!(
            request.params.meta.is_none(),
            "rmcp lifts _meta out of params"
        );
        let meta = request
            .extensions
            .get::<rmcp::model::Meta>()
            .expect("_meta lifted into request extensions");
        assert_eq!(thread_id_from_meta(meta).as_deref(), Some("thread-42"));
    }

    #[test]
    fn thread_id_ignores_blank_and_missing_meta() {
        let blank = serde_json::json!({ "_meta": { "threadId": "" } });
        let blank_meta: rmcp::model::Meta =
            serde_json::from_value(blank.get("_meta").cloned().unwrap()).unwrap();
        assert_eq!(thread_id_from_meta(&blank_meta), None);

        let missing = rmcp::model::Meta::default();
        assert_eq!(thread_id_from_meta(&missing), None);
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
        let result = server.not_bound_result("thread-x").unwrap();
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
        // Body-conflict message, not the recipient-conflict one.
        assert!(both.to_string().contains("exactly one content field"));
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
    fn add_reaction_tool_builds_reaction_argv() {
        let argv = add_reaction_argv(
            Identity::Bot,
            json!({"message_id": "om_1", "emoji_type": "OnIt"}),
        )
        .unwrap();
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
    fn add_reaction_tool_returns_typed_error_for_empty_fields() {
        let missing_message = add_reaction_argv(
            Identity::Bot,
            json!({"message_id": "  ", "emoji_type": "OK"}),
        )
        .unwrap_err();
        assert_eq!(missing_message.code(), "lark_invalid_argument");
        assert!(missing_message.message().contains("message_id"));

        let missing_emoji = add_reaction_argv(
            Identity::Bot,
            json!({"message_id": "om_1", "emoji_type": " "}),
        )
        .unwrap_err();
        assert_eq!(missing_emoji.code(), "lark_invalid_argument");
        assert!(missing_emoji.message().contains("emoji_type"));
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
    fn search_tool_passes_optional_filters_and_accepts_empty_query() {
        let argv = search_argv(
            Identity::Bot,
            json!({
                "query": "",
                "limit": 10,
                "chat_id": "oc_1",
                "start": "2026-03-24T00:00:00+08:00",
                "end": "2026-03-25T23:59:59+08:00"
            }),
        )
        .unwrap();
        assert!(argv.windows(2).any(|w| w == ["--query", ""]));
        assert!(argv.windows(2).any(|w| w == ["--chat-id", "oc_1"]));
        assert!(
            argv.windows(2)
                .any(|w| w == ["--start", "2026-03-24T00:00:00+08:00"])
        );
        assert!(
            argv.windows(2)
                .any(|w| w == ["--end", "2026-03-25T23:59:59+08:00"])
        );
        assert!(argv.windows(2).any(|w| w == ["--page-size", "10"]));

        // `query` may be omitted entirely when filters are given.
        let without_query = search_argv(Identity::Bot, json!({"chat_id": "oc_1"})).unwrap();
        assert!(without_query.windows(2).any(|w| w == ["--query", ""]));
    }

    #[test]
    fn get_messages_tool_merges_ids_and_rejects_empty_or_oversized_lists() {
        let argv = get_messages_argv_for(
            Identity::Bot,
            json!({"message_ids": ["om_a", " om_b "], "message_ids_csv": "om_c,om_d"}),
        )
        .unwrap();
        assert!(
            argv.windows(2)
                .any(|w| w == ["--message-ids", "om_a,om_b,om_c,om_d"])
        );
        assert!(argv.windows(2).any(|w| w == ["--format", "json"]));

        let missing = get_messages_argv_for(Identity::Bot, json!({})).unwrap_err();
        assert_eq!(missing, ArgError::MessageIdsMissing);
        assert_eq!(missing.code(), "lark_invalid_argument");
        let blank_csv =
            get_messages_argv_for(Identity::Bot, json!({"message_ids_csv": " , "})).unwrap_err();
        assert_eq!(blank_csv, ArgError::MessageIdsMissing);
        let too_many: Vec<String> = (0..51).map(|index| format!("om_{index}")).collect();
        let err =
            get_messages_argv_for(Identity::Bot, json!({"message_ids": too_many})).unwrap_err();
        assert_eq!(
            err,
            ArgError::MessageIdsTooMany {
                max: crate::cli::MAX_GET_MESSAGES,
                count: 51
            }
        );
        assert_eq!(err.code(), "lark_invalid_argument");
        assert!(err.message().contains("50"));
    }

    #[test]
    fn list_search_and_get_chat_return_typed_errors_for_unknown_fields() {
        let list = list_argv(Identity::Bot, json!({"chat_id": "oc_1", "bogus": 1})).unwrap_err();
        assert!(matches!(&list, ArgError::MalformedArgs(_)));
        assert_eq!(list.code(), "lark_invalid_argument");

        let search = search_argv(Identity::Bot, json!({"query": "hi", "bogus": 1})).unwrap_err();
        assert!(matches!(&search, ArgError::MalformedArgs(_)));
        assert_eq!(search.code(), "lark_invalid_argument");

        let get_chat =
            get_chat_argv_for(Identity::Bot, json!({"chat_id": "oc_1", "bogus": 1})).unwrap_err();
        assert!(matches!(&get_chat, ArgError::MalformedArgs(_)));
        assert_eq!(get_chat.code(), "lark_invalid_argument");

        let tool_error = list.into_tool_error();
        assert_eq!(tool_error.is_error, Some(true));
        let payload = tool_error.structured_content.expect("structured error");
        assert_eq!(payload["error"]["code"], json!("lark_invalid_argument"));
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
            get_messages_tool(),
            get_chat_tool(),
            upload_file_tool(),
            auth_status_tool(),
            auth_login_tool(),
            auth_poll_tool(),
        ] {
            assert_eq!(tool.input_schema.get("type"), Some(&json!("object")));
        }
    }

    #[test]
    fn send_tool_builds_image_file_audio_video_argv() {
        let image =
            send_argv(Identity::Bot, json!({"chat_id": "oc", "image": "img_v3_a"})).unwrap();
        assert!(image.windows(2).any(|w| w == ["--image", "img_v3_a"]));

        let file = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "file": "https://x/y.pdf"}),
        )
        .unwrap();
        assert!(file.windows(2).any(|w| w == ["--file", "https://x/y.pdf"]));

        let audio = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "audio": "file_v3_a"}),
        )
        .unwrap();
        assert!(audio.windows(2).any(|w| w == ["--audio", "file_v3_a"]));

        let video = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "video": "file_v3_a", "video_cover": "img_v3_b"}),
        )
        .unwrap();
        assert!(video.windows(2).any(|w| w == ["--video", "file_v3_a"]));
        assert!(video.windows(2).any(|w| w == ["--video-cover", "img_v3_b"]));
    }

    #[test]
    fn send_tool_rejects_local_media_paths() {
        for media in ["/tmp/a.png", "./a.png", "a.png", "@file_evil"] {
            let err =
                send_argv(Identity::Bot, json!({"chat_id": "oc", "image": media})).unwrap_err();
            assert_eq!(err.code(), "lark_invalid_argument");
        }
    }

    #[test]
    fn send_tool_requires_video_cover_and_rejects_cover_alone() {
        let missing = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "video": "file_v3_a"}),
        )
        .unwrap_err();
        assert_eq!(missing, ArgError::VideoCoverMissing);

        let alone = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "video_cover": "img_v3_b"}),
        )
        .unwrap_err();
        assert_eq!(alone, ArgError::VideoCoverWithoutVideo);
    }

    #[test]
    fn send_tool_accepts_post_and_interactive_json() {
        let post = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "post": "{\"zh_cn\":{\"content\":[]}}", "attachments": ["file_a"]}),
        )
        .unwrap();
        assert!(post.windows(2).any(|w| w == ["--msg-type", "post"]));
        assert!(post.windows(2).any(|w| w == ["--attachment", "file_a"]));

        let card = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "interactive": "{\"schema\":\"2.0\"}"}),
        )
        .unwrap();
        assert!(card.windows(2).any(|w| w == ["--msg-type", "interactive"]));
    }

    #[test]
    fn send_tool_rejects_invalid_json_and_non_object_payloads() {
        let bad_post =
            send_argv(Identity::Bot, json!({"chat_id": "oc", "post": "not json"})).unwrap_err();
        assert_eq!(bad_post, ArgError::InvalidJson { field: "post" });
        let array_post =
            send_argv(Identity::Bot, json!({"chat_id": "oc", "post": "[1,2]"})).unwrap_err();
        assert_eq!(array_post, ArgError::InvalidJson { field: "post" });
        let bad_card = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "interactive": "@file_card.json"}),
        )
        .unwrap_err();
        assert_eq!(
            bad_card,
            ArgError::InvalidJson {
                field: "interactive"
            }
        );
    }

    #[test]
    fn attachments_require_post_body_and_file_keys() {
        let on_text = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "attachments": ["file_a"]}),
        )
        .unwrap_err();
        assert_eq!(on_text, ArgError::AttachmentsNeedPost);

        let bad_key = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "markdown": "hi", "attachments": ["img_a"]}),
        )
        .unwrap_err();
        assert_eq!(
            bad_key,
            ArgError::InvalidMedia {
                field: "attachments",
                expected: "`file_...` keys"
            }
        );
    }

    #[test]
    fn content_fields_are_mutually_exclusive() {
        let err = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "image": "img_v3_a"}),
        )
        .unwrap_err();
        assert_eq!(err, ArgError::BodyConflict);
        assert_eq!(err.code(), "lark_invalid_argument");
    }

    #[test]
    fn idempotency_key_is_validated_and_passed_through() {
        let ok = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "idempotency_key": "k1"}),
        )
        .unwrap();
        assert!(ok.windows(2).any(|w| w == ["--idempotency-key", "k1"]));

        let long = "x".repeat(51);
        let too_long = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "idempotency_key": long}),
        )
        .unwrap_err();
        assert_eq!(too_long, ArgError::IdempotencyKeyTooLong(51));

        let empty = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "idempotency_key": "  "}),
        )
        .unwrap_err();
        assert_eq!(empty, ArgError::IdempotencyKeyEmpty);
    }

    #[test]
    fn reply_tool_supports_rich_content_and_idempotency() {
        let argv = reply_argv(
            Identity::Bot,
            json!({
                "message_id": "om_1",
                "interactive": "{\"schema\":\"2.0\"}",
                "idempotency_key": "k1"
            }),
        )
        .unwrap();
        assert!(argv.windows(2).any(|w| w == ["--msg-type", "interactive"]));
        assert!(argv.windows(2).any(|w| w == ["--idempotency-key", "k1"]));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let err = send_argv(
            Identity::Bot,
            json!({"chat_id": "oc", "text": "hi", "bogus": 1}),
        )
        .unwrap_err();
        assert!(matches!(&err, ArgError::MalformedArgs(_)));
        assert_eq!(err.code(), "lark_invalid_argument");
    }

    #[test]
    fn upload_tool_builds_argv_and_validates_path() {
        let dir = std::env::temp_dir();
        let file = dir.join("lark_upload_test.png");
        std::fs::write(&file, b"x").unwrap();

        let argv = upload_argv(
            Identity::Bot,
            json!({"path": file.to_string_lossy(), "kind": "image"}),
        )
        .unwrap();
        assert_eq!(argv[1], "im");
        assert_eq!(argv[2], "images");
        assert!(
            argv.windows(2)
                .any(|w| w == ["--data", "{\"image_type\":\"message\"}"])
        );
        assert!(argv.iter().any(|p| p.ends_with("lark_upload_test.png")));

        let named = upload_argv(
            Identity::Bot,
            json!({"path": file.to_string_lossy(), "kind": "file", "file_name": "report.pdf"}),
        )
        .unwrap();
        assert!(named.windows(2).any(|w| w
            == [
                "--data",
                "{\"file_name\":\"report.pdf\",\"file_type\":\"stream\"}"
            ]));

        // The explicit `field=path` form keeps a path containing `=` intact.
        let eq_path = dir.join("lark_eq=name.png");
        std::fs::write(&eq_path, b"x").unwrap();
        let eq_argv = upload_argv(
            Identity::Bot,
            json!({"path": eq_path.to_string_lossy(), "kind": "image"}),
        )
        .unwrap();
        // `resolve_upload_path` canonicalizes (e.g. /var -> /private/var on
        // macOS), so the expected path must be the canonical one too.
        let expected = format!(
            "image={}",
            eq_path.canonicalize().unwrap().to_string_lossy()
        );
        assert!(
            eq_argv
                .windows(2)
                .any(|w| w[0] == "--file" && w[1] == expected)
        );
        std::fs::remove_file(&eq_path).ok();

        let missing = upload_argv(
            Identity::Bot,
            json!({"path": "/definitely/not/here.png", "kind": "image"}),
        )
        .unwrap_err();
        assert_eq!(missing.code(), "lark_upload_invalid_path");

        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn upload_tool_allows_a_file_under_cwd() {
        let cwd = std::env::current_dir().unwrap();
        let file = cwd.join(format!("lark_cwd_probe_{}.png", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let argv = upload_argv(
            Identity::Bot,
            json!({"path": file.to_string_lossy(), "kind": "image"}),
        )
        .unwrap();
        assert!(argv.iter().any(|p| p.starts_with("image=")));
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn upload_tool_rejects_paths_outside_cwd_and_temp() {
        // A real regular file outside both the cwd subtree and the temp dir.
        let Some(outside) = ["/etc/hosts", "/usr/bin/true"]
            .into_iter()
            .find(|p| std::path::Path::new(p).is_file())
        else {
            return;
        };
        let err = upload_argv(Identity::Bot, json!({"path": outside, "kind": "file"})).unwrap_err();
        assert_eq!(err.code(), "lark_upload_invalid_path");
    }
}
