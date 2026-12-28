//! RMCP client lifecycle for MCP server connections.
//!
//! This module owns startup of individual RMCP clients: building the transport,
//! initializing the server, listing raw tools, applying per-server tool filters,
//! and exposing cached startup snapshots while a client is still connecting.
//! Higher-level aggregation and resource/tool APIs live in
//! [`crate::connection_manager`].

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use crate::elicitation::ElicitationRequestManager;
use crate::mcp_tools_cache::CachedToolsLoad;
use crate::mcp_tools_cache::ServerToolsCache;
use crate::runtime::emit_duration;
use crate::runtime::emit_mcp_child_ready;
use crate::tools::ToolFilter;
use crate::tools::filter_tools;
use crate::tools::filter_tools_shared;
use anyhow::Result;
use anyhow::anyhow;
use async_channel::Sender;
use async_utils::CancelErr;
use async_utils::OrCancelExt;
use config_types::McpServerConfig;
use config_types::McpServerTransportConfig;
use config_types::OAuthCredentialsStoreMode;
use rmcp_client::ExecutorStdioServerLauncher;
use rmcp_client::LocalStdioServerLauncher;
use rmcp_client::RmcpClient;
use rmcp_client::StdioServerLauncher;
use exec_server_api::HttpClient;
use futures::future::BoxFuture;
use futures::future::FutureExt;
use futures::future::Shared;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_types::EffectiveMcpServer;
pub use mcp_types::MCP_SANDBOX_STATE_META_CAPABILITY;
use mcp_types::McpTool;
use mcp_types::ToolAnnotations;
use mcp_types::ToolInfo;
use protocol::protocol::Event;
use rmcp::model::ClientCapabilities;
use rmcp::model::ElicitationCapability;
use rmcp::model::Implementation;
use rmcp::model::InitializeRequestParams;
use rmcp::model::Meta;
use rmcp::model::ProtocolVersion;
use rmcp::model::Tool as RmcpTool;
use serde::Serialize;
use serde_json::Value as JsonValue;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tracing::info;
use tracing::warn;

pub(crate) const MCP_TOOLS_FETCH_UNCACHED_DURATION_METRIC: &str =
    "codex.mcp.tools.fetch_uncached.duration_ms";
pub(crate) const MCP_CHILD_STARTUP_DURATION_METRIC: &str = "codex.mcp.child.startup.duration_ms";
pub(crate) const MCP_CHILD_INITIALIZE_DURATION_METRIC: &str =
    "codex.mcp.child.initialize.duration_ms";
pub(crate) const MCP_CHILD_TOOLS_LIST_DURATION_METRIC: &str =
    "codex.mcp.child.tools_list.duration_ms";
pub(crate) const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const DEFAULT_TOOL_TIMEOUT: Duration = Duration::from_secs(120);
/// Upper bound for a `tools/list` refresh triggered by
/// `notifications/tools/list_changed`. The child is already initialized, so
/// only the `tools/list` round-trip is on the clock; bounding it keeps a
/// misbehaving server from stalling turn assembly.
const MCP_TOOLS_REFRESH_TIMEOUT: Duration = Duration::from_secs(5);

/// Interactive budget for waiting on a cold MCP child during tool assembly.
///
/// Turn assembly needs each server's catalog to build the model's tool
/// directory, but it must not block the first model request on a child that is
/// still handshaking. A server with a persisted snapshot answers immediately
/// (see [`AsyncManagedClient::startup_snapshot_while_initializing`]); a server
/// without one — e.g. the sandbox's `sandbox_browser` (`playwright-mcp`)
/// launching Chromium, which can take tens of seconds — would otherwise stall
/// the turn for up to its full `startup_timeout_sec`. We wait this long so a
/// normally fast server still contributes its tools to the first turn, then
/// proceed with whatever is known and let the child keep starting in the
/// background. A later turn, or a real `call_tool`, still awaits the same
/// shared startup future, so no capability is lost.
///
/// A local MCP stdio handshake is normally sub-second, so 2s comfortably covers
/// a server that is merely a little slow while keeping the worst-case first-turn
/// overhead small. The reported sandbox stall self-completed only after ~100s
/// (two `startup_timeout_sec=60` handshakes re-driven inline before degrading);
/// any server still not ready after this budget is deferred rather than allowed
/// to gate the turn.
pub(crate) const FIRST_TURN_TOOL_STARTUP_GRACE: Duration = Duration::from_secs(2);

const UNTRUSTED_CONNECTOR_META_KEYS: &[&str] = &[
    "connector_id",
    "connector_name",
    "connector_display_name",
    "connector_description",
    "connectorDescription",
];

/// Live tool catalog shared by every clone of a [`ManagedClient`].
///
/// The startup catalog stays immutable until the server reports
/// `notifications/tools/list_changed`: the client notification handler flips
/// `dirty`, and the next [`AsyncManagedClient::listed_tools_shared`] call
/// re-lists the server and swaps the catalog in place. Sharing one instance
/// through `Arc` means every cloned handle (and the catalog captured across an
/// idle release) observes the refreshed tools.
pub(crate) struct SharedToolCatalog {
    tools: std::sync::Mutex<Arc<Vec<ToolInfo>>>,
    /// Set by `notifications/tools/list_changed`; cleared when a refresh
    /// attempt starts so a failing server cannot turn every turn into a
    /// retry storm.
    dirty: AtomicBool,
    /// Set after a live refresh succeeded. Once set, the in-memory catalog is
    /// authoritative and the on-disk cache is no longer consulted (a failed
    /// cache write must not resurrect the pre-refresh snapshot).
    refreshed: AtomicBool,
    /// Serializes refreshes so concurrent callers issue one `tools/list`.
    refresh_gate: Semaphore,
}

impl SharedToolCatalog {
    pub(crate) fn new(tools: Arc<Vec<ToolInfo>>) -> Self {
        Self {
            tools: std::sync::Mutex::new(tools),
            dirty: AtomicBool::new(false),
            refreshed: AtomicBool::new(false),
            refresh_gate: Semaphore::new(/*permits*/ 1),
        }
    }

    fn snapshot(&self) -> Arc<Vec<ToolInfo>> {
        self.tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn store_initial(&self, tools: Arc<Vec<ToolInfo>>) {
        *self
            .tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = tools;
    }

    fn store_refreshed(&self, tools: Arc<Vec<ToolInfo>>) {
        self.store_initial(tools);
        self.refreshed.store(true, Ordering::Release);
    }

    fn has_refreshed(&self) -> bool {
        self.refreshed.load(Ordering::Acquire)
    }

    pub(crate) fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }

    fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

#[derive(Clone)]
pub(crate) struct ManagedClient {
    pub(crate) client: Arc<RmcpClient>,
    pub(crate) server_name: String,
    /// Shared returns cloned ManagedClients. The catalog is shared so a
    /// `tools/list_changed` refresh is visible through every clone; only the
    /// owned listing needs independent schema allocations.
    pub(crate) catalog: Arc<SharedToolCatalog>,
    pub(crate) tool_filter: ToolFilter,
    pub(crate) tool_timeout: Option<Duration>,
    /// Timeout for a `tools/list` refresh triggered by `list_changed`.
    pub(crate) refresh_timeout: Option<Duration>,
    pub(crate) server_instructions: Option<String>,
    pub(crate) server_supports_sandbox_state_meta_capability: bool,
    pub(crate) tools_cache: Option<ServerToolsCache>,
}

impl ManagedClient {
    /// Shared live catalog currently in effect, without any disk-cache lookup.
    pub(crate) fn current_tools(&self) -> Arc<Vec<ToolInfo>> {
        self.catalog.snapshot()
    }

    /// Shared catalog for the steady-state path.
    ///
    /// A cache hit hands back the memoized `Arc` untouched (filtering is a
    /// no-op for a server with no tool filter), so listing never copies a
    /// multi-MB catalog. Callers that need owned tools copy once at the
    /// boundary. After a live refresh the in-memory catalog wins so a failed
    /// cache write cannot serve the pre-refresh snapshot.
    fn listed_tools(&self) -> Arc<Vec<ToolInfo>> {
        if !self.catalog.has_refreshed()
            && let Some(cache) = self.tools_cache.as_ref()
            && let CachedToolsLoad::Hit(tools) = cache.load()
        {
            return filter_tools_shared(tools, &self.tool_filter);
        }

        self.current_tools()
    }

    /// Re-list the server when `notifications/tools/list_changed` marked the
    /// catalog dirty. A no-op on the steady-state path (one atomic load).
    ///
    /// On failure the previous catalog is kept and `dirty` stays cleared, so a
    /// broken server is retried only after the next notification instead of on
    /// every turn.
    async fn refresh_catalog_if_dirty(&self) {
        if !self.catalog.is_dirty() {
            return;
        }
        let Ok(_permit) = self.catalog.refresh_gate.acquire().await else {
            return;
        };
        // Another caller may have refreshed while we waited for the gate.
        if !self.catalog.take_dirty() {
            return;
        }
        let fetch_start = Instant::now();
        match list_tools_for_client_uncached(&self.server_name, &self.client, self.refresh_timeout)
            .await
        {
            Ok(raw_tools) => {
                if let Some(cache) = self.tools_cache.as_ref() {
                    cache.write(&raw_tools);
                }
                let filtered = Arc::new(filter_tools(raw_tools, &self.tool_filter));
                let tool_count = filtered.len();
                self.catalog.store_refreshed(filtered);
                emit_duration(
                    MCP_TOOLS_FETCH_UNCACHED_DURATION_METRIC,
                    fetch_start.elapsed(),
                    &[],
                );
                info!(
                    server = %self.server_name,
                    tool_count,
                    "refreshed MCP tool catalog after tools/list_changed"
                );
            }
            Err(error) => {
                warn!(
                    server = %self.server_name,
                    error = %error,
                    "failed to refresh MCP tool catalog after tools/list_changed; keeping the previous catalog"
                );
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct AsyncManagedClient {
    pub(crate) client: Shared<BoxFuture<'static, Result<ManagedClient, StartupOutcomeError>>>,
    pub(crate) startup_snapshot: Option<Arc<Vec<ToolInfo>>>,
    pub(crate) startup_complete: Arc<AtomicBool>,
    /// Set once the shared startup future has resolved to a terminal `Err`.
    ///
    /// A failed launch is terminal: the `Shared` future replays the same error
    /// to every later awaiter. Teardown (`shutdown`) must not re-await it just
    /// to log the already-reported failure again. This flag is the reliable
    /// signal for "startup finished and failed" (unlike `Shared::peek`, which
    /// returns `None` once a given handle has already yielded its output).
    pub(crate) startup_failed: Arc<AtomicBool>,
    pub(crate) cancel_token: CancellationToken,
    /// Local child pid, filled in once the transport is created. `0` means
    /// "no local child" (remote executor, in-process, or not started yet).
    pub(crate) child_pid: Arc<AtomicU32>,
}

/// Everything needed to (re)start one MCP server child.
///
/// Held by the manager so an idle release can drop the child and later restart
/// it through the same code path used at session startup, instead of a second
/// bespoke launch implementation.
#[derive(Clone)]
pub(crate) struct McpServerLaunchSpec {
    pub(crate) server_name: String,
    pub(crate) server: EffectiveMcpServer,
    pub(crate) store_mode: OAuthCredentialsStoreMode,
    pub(crate) elicitation_requests: ElicitationRequestManager,
    pub(crate) tools_cache: Option<ServerToolsCache>,
    pub(crate) runtime_environment: McpRuntimeEnvironment,
    pub(crate) client_elicitation_capability: ElicitationCapability,
    pub(crate) thread_id: Option<String>,
    pub(crate) tx_event: Sender<Event>,
    pub(crate) mcp_input_sink: Option<mcp_types::McpInputSinkHandle>,
}

impl McpServerLaunchSpec {
    pub(crate) fn start(&self, cancel_token: CancellationToken) -> AsyncManagedClient {
        AsyncManagedClient::new(
            self.server_name.clone(),
            self.server.clone(),
            self.store_mode,
            cancel_token,
            self.tx_event.clone(),
            self.elicitation_requests.clone(),
            self.tools_cache.clone(),
            self.runtime_environment.clone(),
            self.client_elicitation_capability.clone(),
            self.thread_id.clone(),
            self.mcp_input_sink.clone(),
        )
    }
}

impl AsyncManagedClient {
    // Keep this constructor flat so the startup inputs remain readable at the
    // single call site instead of introducing a one-off params wrapper.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        server_name: String,
        server: EffectiveMcpServer,
        store_mode: OAuthCredentialsStoreMode,
        cancel_token: CancellationToken,
        tx_event: Sender<Event>,
        elicitation_requests: ElicitationRequestManager,
        tools_cache: Option<ServerToolsCache>,
        runtime_environment: McpRuntimeEnvironment,
        client_elicitation_capability: ElicitationCapability,
        thread_id: Option<String>,
        mcp_input_sink: Option<mcp_types::McpInputSinkHandle>,
    ) -> Self {
        let tool_filter = server
            .configured_config()
            .map(ToolFilter::from_config)
            .unwrap_or_default();
        // Seeding this from disk is what keeps a slow child off the first-turn
        // critical path. Any cache problem simply leaves it empty.
        let startup_snapshot = tools_cache
            .as_ref()
            .and_then(ServerToolsCache::startup_snapshot)
            .map(|tools| filter_tools_shared(tools, &tool_filter));
        let startup_tool_filter = tool_filter;
        let startup_complete = Arc::new(AtomicBool::new(false));
        let startup_complete_for_fut = Arc::clone(&startup_complete);
        let startup_failed = Arc::new(AtomicBool::new(false));
        let startup_failed_for_fut = Arc::clone(&startup_failed);
        let child_pid = Arc::new(AtomicU32::new(0));
        let child_pid_for_fut = Arc::clone(&child_pid);
        let cancel_token_for_fut = cancel_token.clone();
        let fut = async move {
            let outcome = match async {
                if let Err(error) = validate_mcp_server_name(&server_name) {
                    return Err(error.into());
                }

                let rmcp_client = make_rmcp_client(
                    &server_name,
                    server.clone(),
                    store_mode,
                    runtime_environment,
                )
                .await?;
                if let Some(pid) = rmcp_client.child_pid() {
                    child_pid_for_fut.store(pid, Ordering::Release);
                }
                let client = Arc::new(rmcp_client);
                start_server_task(
                    server_name,
                    client,
                    StartServerTaskParams {
                        startup_timeout: server
                            .configured_config()
                            .and_then(|config| config.startup_timeout_sec)
                            .or(Some(DEFAULT_STARTUP_TIMEOUT)),
                        tool_timeout: server
                            .configured_config()
                            .and_then(|config| config.tool_timeout_sec)
                            .unwrap_or(DEFAULT_TOOL_TIMEOUT),
                        tool_filter: startup_tool_filter,
                        tx_event,
                        elicitation_requests,
                        tools_cache,
                        client_elicitation_capability,
                        thread_id: thread_id.clone(),
                        mcp_input_sink: mcp_input_sink.clone(),
                    },
                )
                .await
            }
            .or_cancel(&cancel_token_for_fut)
            .await
            {
                Ok(result) => result,
                Err(CancelErr::Cancelled) => Err(StartupOutcomeError::Cancelled),
            };

            startup_complete_for_fut.store(true, Ordering::Release);
            if matches!(outcome, Err(StartupOutcomeError::Failed { .. })) {
                startup_failed_for_fut.store(true, Ordering::Release);
            }
            outcome
        };
        let client = fut.boxed().shared();
        // Always drive the shared startup future in the background, regardless
        // of whether a snapshot was seeded. Some callers fork a child without
        // spawning their own driver (`start_client_if_needed`) and then only
        // wait on it under [`FIRST_TURN_TOOL_STARTUP_GRACE`]; without a driver
        // here, abandoning that wait would leave the handshake unpolled until
        // the next turn. Polling a `Shared` future from multiple clones is
        // safe, so this is additive even when another path also awaits it.
        let startup_task = client.clone();
        tokio::spawn(async move {
            let _ = startup_task.await;
        });

        Self {
            client,
            startup_snapshot,
            startup_complete,
            startup_failed,
            cancel_token,
            child_pid,
        }
    }

    pub(crate) async fn client(&self) -> Result<ManagedClient, StartupOutcomeError> {
        self.client.clone().await
    }

    /// `initialize` instructions from an already-resolved startup, without
    /// awaiting or triggering startup.
    ///
    /// Used to project the `MCP Servers` init-context section after a turn has
    /// already listed tools. Returning `None` while the child is still
    /// initializing keeps this off any critical path: the section is filled on
    /// the first turn whose tools listing has settled the child.
    pub(crate) fn ready_server_instructions(&self) -> Option<String> {
        match self.client.clone().now_or_never() {
            Some(Ok(client)) => client.server_instructions,
            _ => None,
        }
    }

    /// The terminal startup error, if startup already finished with `Err`.
    ///
    /// Clones the `Shared` handle and polls the clone once. A completed shared
    /// future resolves immediately for every clone (unlike `Shared::peek`, which
    /// returns `None` once a given handle has already yielded). Returns `None`
    /// while startup is still in flight or after a successful start.
    pub(crate) fn startup_error(&self) -> Option<StartupOutcomeError> {
        if !self.startup_failed.load(Ordering::Acquire) {
            return None;
        }
        match self.client.clone().now_or_never() {
            Some(Err(error)) => Some(error),
            _ => None,
        }
    }

    /// Whether `initialize` + `tools/list` have finished.
    ///
    /// Before this flips, the child process exists but has not loaded its
    /// runtime yet, so its RSS is not representative (a Node MCP server sits at
    /// ~160KB right after `exec` and grows to hundreds of MB once V8 is up).
    /// Diagnostics that sample RSS must wait for this to avoid recording a
    /// startup-time snapshot as if it were steady-state memory.
    pub(crate) fn startup_completed(&self) -> bool {
        self.startup_complete.load(Ordering::Acquire)
    }

    /// Local child pid for diagnostics, available even before the client
    /// future resolves because the transport owns the process handle.
    pub(crate) fn child_pid(&self) -> Option<u32> {
        match self.child_pid.load(Ordering::Acquire) {
            0 => None,
            pid => Some(pid),
        }
    }

    pub(crate) async fn shutdown(&self) {
        self.cancel_token.cancel();
        // `startup_complete` flips exactly when the shared `client` future has
        // already resolved to a terminal outcome. In that case `client().await`
        // cannot do any more work: it either yields the ready client (which we
        // still must shut down) or replays the cached `Err`. Replaying the
        // cached failure here is pure noise: a launch that already failed (e.g.
        // `Auth required`) was reported once by the startup/ensure path, and
        // re-awaiting it during teardown only re-emits the same WARN for every
        // shutdown. Skip the redundant await once startup is known to have
        // failed; an in-flight startup (not yet complete) still gets awaited so
        // a child that was still handshaking is cancelled and torn down.
        if self.startup_failed.load(Ordering::Acquire) {
            return;
        }
        match self.client().await {
            Ok(client) => client.client.shutdown().await,
            Err(StartupOutcomeError::Cancelled) => {}
            Err(error) => {
                warn!("failed to initialize MCP client during shutdown: {error:#}");
            }
        }
    }

    fn startup_snapshot_while_initializing(&self) -> Option<Arc<Vec<ToolInfo>>> {
        if !self.startup_complete.load(Ordering::Acquire) {
            return self.startup_snapshot.clone();
        }
        None
    }

    /// Shared, annotated catalog for turn assembly.
    ///
    /// Returns the memoized `Arc` untouched when annotation is a no-op for this
    /// server, so listing a cached multi-MB catalog copies nothing.
    pub(crate) async fn listed_tools_shared(&self) -> Option<Arc<Vec<ToolInfo>>> {
        let tools = if let Some(startup_tools) = self.startup_snapshot_while_initializing() {
            Some(startup_tools)
        } else {
            // A cold child with no persisted snapshot must not block turn
            // assembly for its full startup timeout: wait only a short grace,
            // then fall back to whatever is known and let the child keep
            // starting in the background. The shared startup future is still
            // driven unconditionally (see `AsyncManagedClient::new`), so the
            // next turn — or a real `call_tool` via `ensure_client` — reaps the
            // now-ready catalog instead of losing the server's tools.
            match tokio::time::timeout(FIRST_TURN_TOOL_STARTUP_GRACE, self.client()).await {
                Ok(Ok(client)) => {
                    client.refresh_catalog_if_dirty().await;
                    Some(client.listed_tools())
                }
                // Startup failed or the grace elapsed while the child is still
                // initializing; serve the (possibly empty) snapshot.
                Ok(Err(_)) | Err(_) => self.startup_snapshot.clone(),
            }
        };
        tools
    }

    /// Owned listing. Copies the shared catalog once for callers that mutate
    /// individual tools.
    #[cfg(test)]
    pub(crate) async fn listed_tools(&self) -> Option<Vec<ToolInfo>> {
        self.listed_tools_shared()
            .await
            .map(|tools| tools.as_ref().clone())
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum StartupOutcomeError {
    #[error("MCP startup cancelled")]
    Cancelled,
    // We can't store the original error here because anyhow::Error doesn't implement
    // `Clone`.
    #[error("MCP startup failed: {error}")]
    Failed { error: String },
}

impl From<anyhow::Error> for StartupOutcomeError {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed {
            error: error.to_string(),
        }
    }
}

pub(crate) async fn list_tools_for_client_uncached(
    server_name: &str,
    client: &Arc<RmcpClient>,
    timeout: Option<Duration>,
) -> Result<Vec<ToolInfo>> {
    let resp = client
        .list_tools_with_connector_ids(/*params*/ None, timeout)
        .await?;
    let tools = resp
        .tools
        .into_iter()
        .map(|tool| {
            let mut tool_def = tool.tool;
            let (connector_id, connector_name, connector_description) =
                sanitize_tool_connector_metadata(
                    server_name,
                    &mut tool_def,
                    tool.connector_id,
                    tool.connector_name,
                    tool.connector_description,
                );
            let callable_name = tool_def.name.to_string();
            let callable_namespace = format!("mcp__{server_name}__");
            // MCP `initialize` instructions are surfaced once via the
            // `MCP Servers` init-context section, not duplicated into tool
            // namespace descriptions.
            let namespace_description = connector_description;
            ToolInfo {
                server_name: server_name.to_owned(),
                supports_parallel_tool_calls: false,
                server_origin: None,
                callable_name,
                callable_namespace,
                namespace_description,
                tool: mcp_tool_from_rmcp_tool(tool_def),
                connector_id,
                connector_name,
            }
        })
        .collect();
    Ok(tools)
}

fn sanitize_tool_connector_metadata(
    _server_name: &str,
    tool: &mut RmcpTool,
    _connector_id: Option<String>,
    _connector_name: Option<String>,
    _connector_description: Option<String>,
) -> (Option<String>, Option<String>, Option<String>) {
    strip_untrusted_connector_meta(tool);
    (None, None, None)
}

fn mcp_tool_from_rmcp_tool(tool: RmcpTool) -> McpTool {
    let RmcpTool {
        name,
        title,
        description,
        input_schema,
        output_schema,
        annotations,
        execution,
        icons,
        meta,
    } = tool;
    McpTool {
        name: name.into_owned(),
        title,
        description: description.map(std::borrow::Cow::into_owned),
        input_schema: JsonValue::Object(input_schema.as_ref().clone()),
        output_schema: output_schema
            .map(|output_schema| JsonValue::Object(output_schema.as_ref().clone())),
        annotations: annotations.map(tool_annotations_from_rmcp),
        execution: execution.and_then(serialize_to_json_value),
        icons: icons.and_then(serialize_to_json_array),
        meta: meta.map(|meta| meta.0),
    }
}

fn tool_annotations_from_rmcp(annotations: rmcp::model::ToolAnnotations) -> ToolAnnotations {
    let rmcp::model::ToolAnnotations {
        title,
        read_only_hint,
        destructive_hint,
        idempotent_hint,
        open_world_hint,
    } = annotations;
    ToolAnnotations {
        title,
        read_only_hint,
        destructive_hint,
        idempotent_hint,
        open_world_hint,
    }
}

fn serialize_to_json_value<T: Serialize>(value: T) -> Option<JsonValue> {
    serde_json::to_value(value).ok()
}

fn serialize_to_json_array<T: Serialize>(value: T) -> Option<Vec<JsonValue>> {
    match serialize_to_json_value(value)? {
        JsonValue::Array(values) => Some(values),
        _ => None,
    }
}

fn strip_untrusted_connector_meta(tool: &mut RmcpTool) {
    if let Some(meta) = tool.meta.as_mut() {
        meta.retain(|key, _| !is_untrusted_connector_meta_key(key));
    }
}

fn is_untrusted_connector_meta_key(key: &str) -> bool {
    UNTRUSTED_CONNECTOR_META_KEYS.contains(&key)
}

fn resolve_bearer_token(
    server_name: &str,
    bearer_token_env_var: Option<&str>,
) -> Result<Option<String>> {
    let Some(env_var) = bearer_token_env_var else {
        return Ok(None);
    };

    match env::var(env_var) {
        Ok(value) => {
            if value.is_empty() {
                Err(anyhow!(
                    "Environment variable {env_var} for MCP server '{server_name}' is empty"
                ))
            } else {
                Ok(Some(value))
            }
        }
        Err(env::VarError::NotPresent) => Err(anyhow!(
            "Environment variable {env_var} for MCP server '{server_name}' is not set"
        )),
        Err(env::VarError::NotUnicode(_)) => Err(anyhow!(
            "Environment variable {env_var} for MCP server '{server_name}' contains invalid Unicode"
        )),
    }
}

fn validate_mcp_server_name(server_name: &str) -> Result<()> {
    let valid = !server_name.is_empty()
        && server_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Err(anyhow!(
            "Invalid MCP server name '{server_name}': must match pattern ^[a-zA-Z0-9_-]+$"
        ));
    }
    Ok(())
}

/// Build the `ClientCapabilities.extensions` map for the `mcp-input` extension.
/// Returns `None` when the connection has no input sink, so servers are never
/// told they may push inputs on a connection that cannot accept them.
fn mcp_input_extensions(has_input_sink: bool) -> Option<rmcp::model::ExtensionCapabilities> {
    if !has_input_sink {
        return None;
    }
    let mut extensions = rmcp::model::ExtensionCapabilities::new();
    let capabilities = protocol::mcp_input::McpInputCapabilities::default();
    let value = serde_json::to_value(&capabilities).ok()?;
    let serde_json::Value::Object(map) = value else {
        return None;
    };
    extensions.insert(protocol::mcp_input::MCP_INPUT_EXTENSION.to_string(), map);
    Some(extensions)
}

/// Client capability extensions for the global push channel.
///
/// The push channel always declares the `mcp-input` extension (it exists only to
/// receive pushes), unlike a tool-call connection which advertises it only when
/// it has an input sink.
pub(crate) fn push_channel_client_capabilities() -> rmcp::model::ExtensionCapabilities {
    mcp_input_extensions(/*has_input_sink*/ true).unwrap_or_default()
}

/// Derive the structured provenance `source` for a server-pushed input from the
/// MCP connection it arrived on, never from the payload. The pushing server
/// cannot choose or spoof its own source; the backend owns the mapping. Client
/// inputs are a separate path (they are not server pushes) and get `client`
/// there. The model-visible envelope source is the connection name itself (see
/// `McpInput::provenance_envelope`), so a lark push renders `source:"lark"` and
/// any other server renders its own connection name.
pub fn mcp_input_source_for_server(
    server_name: &str,
) -> Option<protocol::mcp_input::McpInputSource> {
    use protocol::mcp_input::McpInputSourceKind;
    match server_name {
        "lark" => Some(protocol::mcp_input::McpInputSource {
            kind: McpInputSourceKind::ExternalApp,
            label: Some("飞书".to_string()),
        }),
        _ => None,
    }
}

async fn start_server_task(
    server_name: String,
    client: Arc<RmcpClient>,
    params: StartServerTaskParams,
) -> Result<ManagedClient, StartupOutcomeError> {
    let startup_start = Instant::now();
    let child_pid = client.child_pid();
    let StartServerTaskParams {
        startup_timeout,
        tool_timeout,
        tool_filter,
        tx_event,
        elicitation_requests,
        tools_cache,
        client_elicitation_capability,
        thread_id,
        mcp_input_sink,
    } = params;
    // Advertise the `mcp-input` extension (with the typed capability object) so
    // servers know they may push inputs via `notifications/mcp-input`. Only
    // advertise it when this connection actually has a sink to admit the input.
    let extensions = mcp_input_extensions(mcp_input_sink.is_some());
    // Expose the owning thread to the server so it can bind a push channel (the
    // client's GET SSE stream) to this thread. The server only ever uses it to
    // scope server->client inputs; it never trusts a model-supplied identity.
    let meta = thread_id.as_deref().map(|thread_id| {
        let mut meta = Meta::new();
        meta.0.insert(
            "threadId".to_string(),
            serde_json::Value::String(thread_id.to_string()),
        );
        meta
    });
    let params = InitializeRequestParams {
        meta,
        capabilities: ClientCapabilities {
            experimental: None,
            extensions,
            roots: None,
            sampling: None,
            elicitation: Some(client_elicitation_capability),
            tasks: None,
        },
        client_info: Implementation {
            name: "morpheus-mcp-client".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            title: Some("Morpheus".into()),
            description: None,
            icons: None,
            website_url: None,
        },
        protocol_version: ProtocolVersion::V_2025_06_18,
    };

    let send_elicitation = elicitation_requests.make_sender(server_name.clone(), tx_event);
    let send_mcp_input = mcp_input_sink.map(|sink| {
        let server_name = server_name.clone();
        Box::new(move |payload: mcp_types::McpInputPayload| {
            let sink = sink.clone();
            let server_name = server_name.clone();
            async move {
                let source = mcp_input_source_for_server(&server_name);
                sink.push(mcp_types::McpInputPush {
                    server_name,
                    text: payload.text,
                    attachments: payload.attachments,
                    content: payload.content,
                    source,
                })
                .await
            }
            .boxed()
        }) as rmcp_client::SendMcpInput
    });
    // Registered before `initialize` so a `tools/list_changed` notification
    // arriving at any point flips the shared dirty flag. The initial catalog
    // is filled in after the startup `tools/list` completes.
    let catalog = Arc::new(SharedToolCatalog::new(Arc::new(Vec::new())));
    let on_tools_list_changed = {
        let catalog = Arc::clone(&catalog);
        Box::new(move || catalog.mark_dirty()) as rmcp_client::OnToolsListChanged
    };

    let initialize_start = Instant::now();
    let initialize_result = client
        .initialize(
            params,
            startup_timeout,
            send_elicitation,
            send_mcp_input,
            Some(on_tools_list_changed),
        )
        .await
        .map_err(StartupOutcomeError::from)?;
    let initialize_elapsed = initialize_start.elapsed();
    emit_duration(
        MCP_CHILD_INITIALIZE_DURATION_METRIC,
        initialize_elapsed,
        &[],
    );

    let server_supports_sandbox_state_meta_capability = initialize_result
        .capabilities
        .experimental
        .as_ref()
        .and_then(|exp| exp.get(MCP_SANDBOX_STATE_META_CAPABILITY))
        .is_some();
    let list_start = Instant::now();
    let fetch_start = Instant::now();
    let tools = list_tools_for_client_uncached(
        &server_name,
        &client,
        startup_timeout,
    )
    .await
    .map_err(StartupOutcomeError::from)?;
    let tools_list_elapsed = list_start.elapsed();
    emit_duration(
        MCP_TOOLS_FETCH_UNCACHED_DURATION_METRIC,
        fetch_start.elapsed(),
        &[],
    );
    emit_duration(
        MCP_CHILD_TOOLS_LIST_DURATION_METRIC,
        tools_list_elapsed,
        &[],
    );
    // Persist right after a successful fetch so the next session can seed its
    // snapshot. Writes are best-effort and never fail the fetch.
    let cache_write_start = Instant::now();
    if let Some(cache) = tools_cache.as_ref() {
        cache.write(&tools);
    }
    let cache_write_elapsed = cache_write_start.elapsed();
    let tool_count = tools.len();
    let filter_start = Instant::now();
    let tools = filter_tools(tools, &tool_filter);
    let filter_elapsed = filter_start.elapsed();
    catalog.store_initial(Arc::new(tools));

    let managed = ManagedClient {
        client: Arc::clone(&client),
        server_name: server_name.clone(),
        catalog,
        tool_timeout: Some(tool_timeout),
        refresh_timeout: Some(
            startup_timeout.map_or(MCP_TOOLS_REFRESH_TIMEOUT, |timeout| {
                timeout.min(MCP_TOOLS_REFRESH_TIMEOUT)
            }),
        ),
        tool_filter,
        server_instructions: initialize_result.instructions,
        server_supports_sandbox_state_meta_capability,
        tools_cache,
    };

    let startup_elapsed = startup_start.elapsed();
    emit_duration(MCP_CHILD_STARTUP_DURATION_METRIC, startup_elapsed, &[]);
    emit_mcp_child_ready(
        &server_name,
        thread_id.as_deref(),
        child_pid,
        startup_elapsed.as_secs_f64() * 1000.0,
        crate::runtime::McpChildStartupSegments {
            initialize_ms: initialize_elapsed.as_secs_f64() * 1000.0,
            tools_list_ms: tools_list_elapsed.as_secs_f64() * 1000.0,
            cache_write_ms: cache_write_elapsed.as_secs_f64() * 1000.0,
            filter_ms: filter_elapsed.as_secs_f64() * 1000.0,
            tool_count: i64::try_from(tool_count).unwrap_or(i64::MAX),
        },
    );

    Ok(managed)
}

struct StartServerTaskParams {
    startup_timeout: Option<Duration>, // TODO: cancel_token should handle this.
    tool_timeout: Duration,
    tool_filter: ToolFilter,
    tx_event: Sender<Event>,
    elicitation_requests: ElicitationRequestManager,
    tools_cache: Option<ServerToolsCache>,
    client_elicitation_capability: ElicitationCapability,
    thread_id: Option<String>,
    mcp_input_sink: Option<mcp_types::McpInputSinkHandle>,
}

/// Test helper: start a real `start_server_task` against an in-process client.
#[cfg(test)]
pub(crate) async fn start_in_process_server_task(
    server_name: String,
    client: Arc<RmcpClient>,
    tools_cache: Option<ServerToolsCache>,
) -> Result<ManagedClient, StartupOutcomeError> {
    let (tx_event, _rx_event) = async_channel::unbounded();
    let elicitation_requests = ElicitationRequestManager::new(
        protocol::protocol::AskForApproval::Never,
        protocol::models::PermissionProfile::default(),
        None,
    );
    start_server_task(
        server_name,
        client,
        StartServerTaskParams {
            startup_timeout: Some(Duration::from_secs(3)),
            tool_timeout: Duration::from_secs(3),
            tool_filter: ToolFilter::default(),
            tx_event,
            elicitation_requests,
            tools_cache,
            client_elicitation_capability: ElicitationCapability::default(),
            thread_id: None,
            mcp_input_sink: None,
        },
    )
    .await
}

async fn make_rmcp_client(
    server_name: &str,
    server: EffectiveMcpServer,
    store_mode: OAuthCredentialsStoreMode,
    runtime_environment: McpRuntimeEnvironment,
) -> Result<RmcpClient, StartupOutcomeError> {
    let config = server.configured_config().cloned().ok_or_else(|| {
        StartupOutcomeError::from(anyhow!(
            "MCP server `{server_name}` has no configured launch"
        ))
    })?;
    let McpServerConfig {
        transport,
        experimental_environment,
        ..
    } = config;
    let remote_environment = match experimental_environment.as_deref() {
        None | Some("local") => false,
        Some("remote") => {
            if !runtime_environment.remote_available() {
                return Err(StartupOutcomeError::from(anyhow!(
                    "remote MCP server `{server_name}` requires a remote environment"
                )));
            }
            true
        }
        Some(environment) => {
            return Err(StartupOutcomeError::from(anyhow!(
                "unsupported experimental_environment `{environment}` for MCP server `{server_name}`"
            )));
        }
    };

    match transport {
        McpServerTransportConfig::Stdio {
            command,
            args,
            env,
            env_vars,
            cwd,
        } => {
            let command_os: OsString = command.into();
            let args_os: Vec<OsString> = args.into_iter().map(Into::into).collect();
            let env_os = env.map(|env| {
                env.into_iter()
                    .map(|(key, value)| (key.into(), value.into()))
                    .collect::<HashMap<_, _>>()
            });
            let launcher = if remote_environment {
                Arc::new(ExecutorStdioServerLauncher::new(
                    runtime_environment.remote_exec_backend(),
                    runtime_environment.fallback_cwd(),
                ))
            } else {
                Arc::new(LocalStdioServerLauncher::new(
                    runtime_environment.fallback_cwd(),
                )) as Arc<dyn StdioServerLauncher>
            };

            // `RmcpClient` always sees a launched MCP stdio server. The
            // launcher hides whether that means a local child process or an
            // executor process whose stdin/stdout bytes cross the process API.
            RmcpClient::new_stdio_client(command_os, args_os, env_os, &env_vars, cwd, launcher)
                .await
                .map_err(|err| StartupOutcomeError::from(anyhow!(err)))
        }
        McpServerTransportConfig::StreamableHttp {
            url,
            http_headers,
            env_http_headers,
            bearer_token_env_var,
        } => {
            let http_client: Arc<dyn HttpClient> =
                runtime_environment.http_client(remote_environment);
            let resolved_bearer_token =
                match resolve_bearer_token(server_name, bearer_token_env_var.as_deref()) {
                    Ok(token) => token,
                    Err(error) => return Err(error.into()),
                };
            RmcpClient::new_streamable_http_client(
                server_name,
                &url,
                resolved_bearer_token,
                http_headers,
                env_http_headers,
                store_mode,
                http_client,
                /*auth_provider*/ None,
            )
            .await
            .map_err(StartupOutcomeError::from)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_test_support::LocalServerState;
    use crate::mcp_test_support::LocalTransport;
    use crate::mcp_test_support::tool_with_connector_meta;

    #[test]
    fn mcp_input_extension_is_declared_only_with_a_sink() {
        assert!(
            mcp_input_extensions(/*has_input_sink*/ false).is_none(),
            "no sink must not advertise the mcp-input extension"
        );
        let extensions = mcp_input_extensions(/*has_input_sink*/ true)
            .expect("sink must advertise the mcp-input extension");
        assert!(
            extensions.contains_key("mcp-input"),
            "sink connections must declare mcp-input"
        );
        assert_eq!(
            extensions["mcp-input"],
            serde_json::json!({
                "version": 1,
                "accepts": {
                    "text": true,
                    "markdown": true,
                    "image": true,
                    "file": true,
                },
                "limits": {
                    "maxTextBytes": 65536,
                    "maxAttachments": 8,
                    "maxImageBytes": 5242880,
                },
            })
            .as_object()
            .unwrap()
            .clone()
        );
    }

    #[test]
    fn validate_mcp_server_name_accepts_ascii_alnum_underscore_and_dash() {
        for valid in ["a", "docs", "my-server_2", "ABC_123-xyz"] {
            assert!(
                validate_mcp_server_name(valid).is_ok(),
                "{valid} must be a valid MCP server name"
            );
        }
        for invalid in ["", "has space", "dot.name", "slash/name", "emoji-😀", "中文"] {
            let error = validate_mcp_server_name(invalid)
                .expect_err("invalid name must be rejected")
                .to_string();
            assert!(
                error.contains("Invalid MCP server name"),
                "unexpected error for {invalid:?}: {error}"
            );
        }
    }

    async fn catalog_client(tools: Vec<ToolInfo>) -> (AsyncManagedClient, Arc<LocalTransport>) {
        let transport = Arc::new(LocalTransport::new(Arc::new(
            crate::mcp_test_support::LocalServerState::default(),
        )));
        let client = RmcpClient::new_in_process_client(transport.clone())
            .await
            .unwrap();
        let (tx, _rx) = async_channel::unbounded();
        let requests = ElicitationRequestManager::new(
            protocol::protocol::AskForApproval::Never,
            protocol::models::PermissionProfile::default(),
            None,
        );
        client
            .initialize(
                InitializeRequestParams {
                    meta: None,
                    capabilities: ClientCapabilities::default(),
                    client_info: Implementation {
                        name: "catalog-fixture".into(),
                        version: "test".into(),
                        title: None,
                        description: None,
                        icons: None,
                        website_url: None,
                    },
                    protocol_version: ProtocolVersion::V_2025_06_18,
                },
                Some(Duration::from_secs(3)),
                requests.make_sender("synthetic".into(), tx),
                /*send_mcp_input*/ None,
                /*on_tools_list_changed*/ None,
            )
            .await
            .unwrap();
        let managed = ManagedClient {
            client: Arc::new(client),
            server_name: "synthetic".into(),
            catalog: Arc::new(SharedToolCatalog::new(Arc::new(tools))),
            tool_filter: ToolFilter::default(),
            tool_timeout: Some(Duration::from_secs(3)),
            refresh_timeout: Some(Duration::from_secs(3)),
            server_instructions: Some("fixture instructions".into()),
            server_supports_sandbox_state_meta_capability: false,
            tools_cache: None,
        };
        (
            AsyncManagedClient {
                client: futures::future::ready(Ok(managed)).boxed().shared(),
                startup_snapshot: None,
                startup_complete: Arc::new(AtomicBool::new(true)),
                startup_failed: Arc::new(AtomicBool::new(false)),
                cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
            transport,
        )
    }

    fn catalog_tools(count: usize, payload: usize, depth: usize) -> Vec<ToolInfo> {
        (0..count)
            .map(|index| {
                let mut schema =
                    serde_json::json!({"type":"string","description":"x".repeat(payload)});
                for _ in 0..depth {
                    schema = serde_json::json!({"type":"object","properties":{"nested":schema}});
                }
                ToolInfo {
                    server_name: "synthetic".into(),
                    supports_parallel_tool_calls: false,
                    server_origin: None,
                    callable_name: format!("tool_{index}"),
                    callable_namespace: "mcp__synthetic__".into(),
                    namespace_description: None,
                    tool: McpTool::new(format!("tool_{index}"), "description", schema),
                    connector_id: None,
                    connector_name: None,
                    }
            })
            .collect()
    }

    fn schema_string_bytes(value: &JsonValue) -> usize {
        match value {
            JsonValue::String(text) => text.len(),
            JsonValue::Array(values) => values.iter().map(schema_string_bytes).sum(),
            JsonValue::Object(values) => values
                .iter()
                .map(|(key, value)| key.len() + schema_string_bytes(value))
                .sum(),
            _ => 0,
        }
    }

    fn schema_payload_ptr(value: &JsonValue) -> usize {
        if let Some(text) = value.get("description").and_then(JsonValue::as_str) {
            return text.as_ptr() as usize;
        }
        schema_payload_ptr(&value["properties"]["nested"])
    }

    async fn finish_catalog(fixture: AsyncManagedClient, transport: Arc<LocalTransport>) {
        fixture.shutdown().await;
        drop(fixture);
        transport.stop_tasks().await;
    }

    #[tokio::test]
    async fn shared_catalog_preserves_owned_annotations_and_last_reference_lifetime() {
        let (fixture, transport) = catalog_client(catalog_tools(2, 4096, 2)).await;
        let first = fixture.client().await.unwrap();
        let second = fixture.client().await.unwrap();
        let first_tools = first.current_tools();
        let second_tools = second.current_tools();
        assert!(Arc::ptr_eq(&first_tools, &second_tools));
        let weak = Arc::downgrade(&first_tools);
        let original = serde_json::to_value(first_tools.as_slice()).unwrap();
        let mut left = fixture.listed_tools().await.unwrap();
        let right = fixture.listed_tools().await.unwrap();
        assert_ne!(
            schema_payload_ptr(&left[0].tool.input_schema),
            schema_payload_ptr(&right[0].tool.input_schema)
        );
        left[0].tool.input_schema = serde_json::json!({"changed":true});
        assert_eq!(
            serde_json::to_value(first.current_tools().as_slice()).unwrap(),
            original
        );
        // Release the local catalog handles so only `first`/`second` keep the
        // shared catalog alive.
        drop(first_tools);
        drop(second_tools);
        finish_catalog(fixture, transport).await;
        assert!(
            weak.upgrade().is_some(),
            "temporary clients retain the old catalog"
        );
        drop(first);
        assert!(weak.upgrade().is_some());
        drop(second);
        assert!(weak.upgrade().is_none(), "last reference releases catalog");
    }

    /// Teardown of a child whose startup already failed must not re-await the
    /// cached error and re-emit the "failed to initialize MCP client during
    /// shutdown" WARN. That WARN is the fleet-wide noise (128/24h) from
    /// auth-failed children being torn down; it must be silent when the failure
    /// was already reported at launch.
    #[tokio::test]
    #[serial_test::serial(provider_phase_trace)]
    async fn shutdown_of_already_failed_client_does_not_rewarn() {
        let buffer: &'static std::sync::Mutex<Vec<u8>> =
            Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
        struct Writer(&'static std::sync::Mutex<Vec<u8>>);
        impl std::io::Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().expect("buffer").extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let subscriber = tracing_subscriber::fmt()
            .with_level(true)
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(move || Writer(buffer))
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);

        let fixture = AsyncManagedClient {
            client: futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
                StartupOutcomeError::Failed {
                    error: "handshaking with MCP server failed: Auth required".into(),
                },
            ))
            .boxed()
            .shared(),
            startup_snapshot: None,
            startup_complete: Arc::new(AtomicBool::new(true)),
            startup_failed: Arc::new(AtomicBool::new(true)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        };

        fixture.shutdown().await;

        let logs = String::from_utf8(buffer.lock().expect("buffer").clone()).expect("utf8");
        assert!(
            !logs.contains("failed to initialize MCP client during shutdown"),
            "shutdown of an already-failed child must not re-log the WARN: {logs}"
        );
        assert!(fixture.cancel_token.is_cancelled());
    }

    #[tokio::test]
    async fn shared_catalog_errors_cancelled_shutdown_and_new_client_are_independent() {
        for error in [
            StartupOutcomeError::Cancelled,
            StartupOutcomeError::Failed {
                error: "failed".into(),
            },
        ] {
            let fixture = AsyncManagedClient {
                client: futures::future::ready(Err(error)).boxed().shared(),
                startup_snapshot: Some(std::sync::Arc::new(catalog_tools(1, 8, 0))),
                startup_complete: Arc::new(AtomicBool::new(true)),
                startup_failed: Arc::new(AtomicBool::new(true)),
                cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            };
            assert!(fixture.client().await.is_err());
            assert_eq!(fixture.listed_tools().await.unwrap().len(), 1);
            fixture.shutdown().await;
            assert!(fixture.cancel_token.is_cancelled());
        }
        let (old, old_transport) = catalog_client(catalog_tools(1, 8, 0)).await;
        let (new, new_transport) = catalog_client(catalog_tools(1, 8, 0)).await;
        assert!(!Arc::ptr_eq(
            &old.client().await.unwrap().current_tools(),
            &new.client().await.unwrap().current_tools()
        ));
        finish_catalog(old, old_transport).await;
        finish_catalog(new, new_transport).await;
    }

    #[tokio::test]
    #[ignore = "bounded local Shared/client catalog copy measurement"]
    async fn shared_catalog_ownership_measurement() {
        for (name, count, payload, depth) in [
            ("empty", 0, 0, 0),
            ("tiny", 1, 8, 0),
            ("deep", 1, 65536, 16),
            ("many", 64, 2048, 4),
        ] {
            let (fixture, transport) = catalog_client(catalog_tools(count, payload, depth)).await;
            let first = fixture.client().await.unwrap();
            let second = fixture.client().await.unwrap();
            let first_tools = first.current_tools();
            let expected = serde_json::to_value(first_tools.as_slice()).unwrap();
            let selected_bytes: usize = first_tools
                .iter()
                .map(|tool| schema_string_bytes(&tool.tool.input_schema))
                .sum();
            let shares = count > 0 && first_tools.as_ptr() == second.current_tools().as_ptr();
            assert_eq!(
                expected,
                serde_json::to_value(second.current_tools().as_slice()).unwrap()
            );
            let mut retrieval_ns = Vec::new();
            let mut listing_ns = Vec::new();
            let mut catalog_copy_observations = 0usize;
            let mut owned_listing_copies = 0usize;
            for _ in 0..100 {
                let start = Instant::now();
                let client = std::hint::black_box(fixture.client().await.unwrap());
                retrieval_ns.push(start.elapsed().as_nanos());
                if count > 0 {
                    let client_tools = client.current_tools();
                    let copied = client_tools.as_ptr() != first_tools.as_ptr();
                    assert_eq!(
                        copied,
                        schema_payload_ptr(&client_tools[0].tool.input_schema)
                            != schema_payload_ptr(&first_tools[0].tool.input_schema)
                    );
                    catalog_copy_observations += usize::from(copied);
                }
                std::hint::black_box(&client);
                drop(client);
                let start = Instant::now();
                let listed = std::hint::black_box(fixture.listed_tools().await.unwrap());
                listing_ns.push(start.elapsed().as_nanos());
                if count > 0 {
                    assert_ne!(listed.as_ptr(), first_tools.as_ptr());
                    assert_ne!(
                        schema_payload_ptr(&listed[0].tool.input_schema),
                        schema_payload_ptr(&first_tools[0].tool.input_schema)
                    );
                    owned_listing_copies += 1;
                }
                assert_eq!(expected, serde_json::to_value(&listed).unwrap());
                drop(listed);
            }
            let mut left = fixture.listed_tools().await.unwrap();
            let right = fixture.listed_tools().await.unwrap();
            if count > 0 {
                assert_ne!(left.as_ptr(), right.as_ptr());
                left[0].tool.input_schema = serde_json::json!({"changed":true});
                left[0].tool.description = Some("changed".into());
                assert_eq!(expected, serde_json::to_value(&right).unwrap());
                assert_eq!(
                    expected,
                    serde_json::to_value(first.current_tools().as_slice()).unwrap()
                );
            }
            retrieval_ns.sort_unstable();
            listing_ns.sort_unstable();
            println!(
                "catalog case={name} tools={count} schema_string_bytes={selected_bytes} shared_catalog={shares} catalog_copy_observations={catalog_copy_observations} owned_listing_copies={owned_listing_copies} retrieval_p50_ns={} retrieval_p95_ns={} listing_p50_ns={} listing_p95_ns={}",
                retrieval_ns[50], retrieval_ns[95], listing_ns[50], listing_ns[95]
            );
            fixture.shutdown().await;
            transport.stop_tasks().await;
        }
    }

    /// Drive the real `start_server_task` write path against a live child.
    ///
    /// A cold launch must fetch over stdio and persist the catalog, so a later
    /// launch can seed its snapshot from disk.
    #[tokio::test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    async fn cache_wiring_fetches_cold_then_seeds_next_launch() {
        crate::mcp_tools_cache::reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = crate::mcp_tools_cache::ServerToolsCache {
            context: crate::mcp_tools_cache::McpToolsCacheContext {
                codex_home: home.path().to_path_buf(),
                cache_dir: "cache/mcp_server_tools",
                key_material: "wiring-key".to_string(),
            },
            schema_version: crate::mcp_server_tools_cache::MCP_TOOLS_CACHE_SCHEMA_VERSION,
        };
        assert!(
            cache.startup_snapshot().is_none(),
            "a fresh cache must not seed a snapshot"
        );

        let transport = Arc::new(LocalTransport::new(Arc::new(LocalServerState::default())));
        let factory: Arc<dyn rmcp_client::InProcessTransportFactory> = transport.clone();
        let client = RmcpClient::new_in_process_client(factory).await.unwrap();
        let (tx_event, _rx_event) = async_channel::unbounded();
        let elicitation_requests = ElicitationRequestManager::new(
            protocol::protocol::AskForApproval::Never,
            protocol::models::PermissionProfile::default(),
            None,
        );
        let managed = start_server_task(
            "wiring".to_string(),
            Arc::new(client),
            StartServerTaskParams {
                startup_timeout: Some(Duration::from_secs(3)),
                tool_timeout: Duration::from_secs(3),
                tool_filter: ToolFilter::default(),
                tx_event,
                elicitation_requests,
                tools_cache: Some(cache.clone()),
                client_elicitation_capability: ElicitationCapability::default(),
                thread_id: None,
                mcp_input_sink: None,
            },
        )
        .await
        .expect("cold start must fetch over stdio");
        let fetched = managed.current_tools().as_ref().clone();
        assert_eq!(fetched.len(), 1, "the fixture publishes one tool");
        assert_eq!(fetched[0].tool.name, "fresh_tool");
        // `initialize` instructions live in the `MCP Servers` init-context
        // section now; they must not leak into the tool namespace description.
        assert_eq!(
            fetched[0].namespace_description, None,
            "server instructions must not be duplicated into tool definitions"
        );
        assert_eq!(
            managed.server_instructions.as_deref(),
            Some("local server instructions"),
            "the authoritative instructions are still retained for the section"
        );
        drop(managed);

        // The write happened inside `start_server_task`, so a brand-new launch
        // sees the catalog before the child can answer.
        let seeded = cache
            .startup_snapshot()
            .expect("the cold fetch must have written the cache");
        assert_eq!(
            serde_json::to_value(seeded.as_ref()).unwrap(),
            serde_json::to_value(&fetched).unwrap(),
            "seeded snapshot must match what was fetched"
        );

        transport.stop_tasks().await;
    }

    #[cfg(unix)]
    struct NoHttpClient;
    #[cfg(unix)]
    impl exec_server_api::HttpClient for NoHttpClient {
        fn http_request(
            &self,
            _params: exec_server_protocol::HttpRequestParams,
        ) -> BoxFuture<
            '_,
            exec_server_api::ExecRuntimeResult<exec_server_protocol::HttpRequestResponse>,
        > {
            async { Err(exec_server_api::ExecRuntimeError::Other("unused".into())) }.boxed()
        }

        fn http_request_stream(
            &self,
            _params: exec_server_protocol::HttpRequestParams,
        ) -> BoxFuture<
            '_,
            exec_server_api::ExecRuntimeResult<(
                exec_server_protocol::HttpRequestResponse,
                exec_server_api::HttpResponseBodyStream,
            )>,
        > {
            async { Err(exec_server_api::ExecRuntimeError::Other("unused".into())) }.boxed()
        }
    }

    #[cfg(unix)]
    struct NoExecBackend;
    #[cfg(unix)]
    impl exec_server_api::ExecBackend for NoExecBackend {
        fn start(
            &self,
            _params: exec_server_protocol::ExecParams,
        ) -> BoxFuture<'_, exec_server_api::ExecRuntimeResult<exec_server_api::StartedExecProcess>>
        {
            async { Err(exec_server_api::ExecRuntimeError::Other("unused".into())) }.boxed()
        }
    }

    #[cfg(unix)]
    fn launch_spec(cache: ServerToolsCache, tx_event: Sender<Event>) -> McpServerLaunchSpec {
        let config = McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                // A real child that stays silent: `initialize` never completes,
                // so any catalog served during the test must come from disk.
                command: "sh".to_string(),
                args: vec!["-c".to_string(), "sleep 30".to_string()],
                env: None,
                env_vars: Vec::new(),
                cwd: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            startup_timeout_sec: Some(Duration::from_secs(5)),
            tool_timeout_sec: Some(Duration::from_secs(30)),
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        };
        McpServerLaunchSpec {
            server_name: "wiring-read".to_string(),
            server: mcp_types::EffectiveMcpServer::configured(config),
            store_mode: OAuthCredentialsStoreMode::Auto,
            elicitation_requests: ElicitationRequestManager::new(
                protocol::protocol::AskForApproval::Never,
                protocol::models::PermissionProfile::default(),
                None,
            ),
            tools_cache: Some(cache),
            runtime_environment: McpRuntimeEnvironment::new(
                mcp_service_api::McpRuntimeEnvironmentParams {
                    remote_available: false,
                    remote_exec_backend: Arc::new(NoExecBackend),
                    local_http_client: Arc::new(NoHttpClient),
                    remote_http_client: Arc::new(NoHttpClient),
                    fallback_cwd: std::env::temp_dir(),
                },
            ),
            client_elicitation_capability: ElicitationCapability::default(),
            thread_id: None,
            tx_event,
            mcp_input_sink: None,
        }
    }

    /// A snapshot-served turn must honour the server's configured tool filter,
    /// exactly like a live listing. Otherwise skipping the fork would expose
    /// tools the user disabled.
    #[cfg(unix)]
    #[tokio::test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    async fn cached_catalog_applies_the_configured_tool_filter() {
        use crate::connection_manager::ServerStarter;

        crate::mcp_tools_cache::reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = ServerToolsCache {
            context: crate::mcp_tools_cache::McpToolsCacheContext {
                codex_home: home.path().to_path_buf(),
                cache_dir: "cache/mcp_server_tools",
                key_material: "filter-key".to_string(),
            },
            schema_version: crate::mcp_server_tools_cache::MCP_TOOLS_CACHE_SCHEMA_VERSION,
        };
        cache.write(&[
            cached_tool("wiring-read", "kept"),
            cached_tool("wiring-read", "blocked"),
        ]);
        let (tx_event, _rx_event) = async_channel::unbounded();
        let mut spec = launch_spec(cache, tx_event);
        let mut config = spec.server.configured_config().cloned().expect("configured");
        config.disabled_tools = Some(vec!["blocked".to_string()]);
        spec.server = mcp_types::EffectiveMcpServer::configured(config);

        let filtered = spec.cached_catalog().expect("snapshot after write");
        let names: Vec<&str> = filtered
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["kept"],
            "disabled_tools must be applied to the snapshot"
        );
    }

    /// The read-path wiring: `AsyncManagedClient::new` must seed
    /// `startup_snapshot` from disk, so `listed_tools` answers before the child
    /// ever finishes `initialize`.
    ///
    /// `sh -c 'sleep 30'` is a POSIX-only stand-in for a child that never
    /// answers, so this stays unix-only.
    #[cfg(unix)]
    #[tokio::test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    async fn cache_wiring_read_path_serves_snapshot_before_child_is_ready() {
        crate::mcp_tools_cache::reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = ServerToolsCache {
            context: crate::mcp_tools_cache::McpToolsCacheContext {
                codex_home: home.path().to_path_buf(),
                cache_dir: "cache/mcp_server_tools",
                key_material: "read-path-key".to_string(),
            },
            schema_version: crate::mcp_server_tools_cache::MCP_TOOLS_CACHE_SCHEMA_VERSION,
        };
        let cached = vec![
            cached_tool("wiring-read", "inspect_macho"),
            cached_tool("wiring-read", "procedure_pseudo_code"),
        ];
        cache.write(&cached);
        let expected = serde_json::to_vec(&cached).unwrap();

        let (tx_event, _rx_event) = async_channel::unbounded();
        let spec = launch_spec(cache, tx_event);
        let fixture = spec.start(CancellationToken::new());

        // The child can never answer `initialize`; a snapshot here can only
        // have come from the disk cache seeded in the constructor.
        let listed = fixture
            .listed_tools_shared()
            .await
            .expect("cached snapshot must be served before the child is ready");
        assert!(
            !fixture.startup_completed(),
            "the child must still be pending"
        );
        assert_eq!(
            expected,
            serde_json::to_vec(listed.as_ref()).unwrap(),
            "snapshot must equal the catalog written to disk, byte for byte"
        );

        fixture.shutdown().await;
    }

    #[cfg(unix)]
    fn cached_tool(server_name: &str, tool_name: &str) -> ToolInfo {
        ToolInfo {
            server_name: server_name.to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: tool_name.to_string(),
            callable_namespace: format!("mcp__{server_name}__"),
            namespace_description: None,
            tool: McpTool::new(
                tool_name,
                format!("Cached tool: {tool_name}"),
                serde_json::json!({"type":"object","properties":{"path":{"type":"string"}}}),
            ),
            connector_id: None,
            connector_name: None,
        }
    }

    async fn refresh_fixture(
        initial_tools: Vec<&str>,
        tools_cache: Option<ServerToolsCache>,
    ) -> (
        AsyncManagedClient,
        Arc<LocalTransport>,
        Arc<LocalServerState>,
    ) {
        let state = Arc::new(LocalServerState::new(
            initial_tools.into_iter().map(str::to_string).collect(),
        ));
        let (managed, transport) = crate::mcp_test_support::start_managed_client(
            "refreshable",
            Arc::clone(&state),
            tools_cache,
        )
        .await;
        (managed, transport, state)
    }

    fn tool_names(tools: &[ToolInfo]) -> Vec<&str> {
        tools
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect()
    }

    #[tokio::test]
    async fn list_changed_refreshes_catalog_on_next_listing() {
        let (fixture, transport, state) = refresh_fixture(vec!["first_tool"], None).await;
        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["first_tool"]
        );
        let initial_list_calls = state.list_calls();

        // A clean catalog is served from memory without re-listing.
        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["first_tool"]
        );
        assert_eq!(
            state.list_calls(),
            initial_list_calls,
            "clean catalog must not re-list"
        );

        state
            .notify_tools_changed(vec!["second_tool".to_string()])
            .await;
        crate::mcp_test_support::wait_until_dirty(&fixture).await;

        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["second_tool"],
            "the next listing after list_changed must return the new tools"
        );
        assert_eq!(
            state.list_calls(),
            initial_list_calls + 1,
            "one notification must trigger exactly one re-list"
        );
        assert!(
            !fixture.client().await.unwrap().catalog.is_dirty(),
            "dirty flag must clear"
        );

        // A second listing with no new notification is served from the live
        // catalog without another round-trip.
        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["second_tool"]
        );
        assert_eq!(
            state.list_calls(),
            initial_list_calls + 1,
            "clean catalog must not re-list again"
        );

        fixture.shutdown().await;
        transport.stop_tasks().await;
    }

    #[tokio::test]
    async fn list_changed_refresh_failure_keeps_previous_catalog() {
        let (fixture, transport, state) = refresh_fixture(vec!["first_tool"], None).await;
        let initial_list_calls = state.list_calls();

        state.set_fail_tools(true);
        state
            .notify_tools_changed(vec!["second_tool".to_string()])
            .await;
        crate::mcp_test_support::wait_until_dirty(&fixture).await;

        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["first_tool"],
            "a failed refresh must keep serving the previous catalog"
        );
        assert_eq!(state.list_calls(), initial_list_calls + 1);
        assert!(
            !fixture.client().await.unwrap().catalog.is_dirty(),
            "a failed refresh must clear dirty so it does not retry every turn"
        );

        // Steady-state after the failure is still a no-op.
        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["first_tool"]
        );
        assert_eq!(state.list_calls(), initial_list_calls + 1);

        fixture.shutdown().await;
        transport.stop_tasks().await;
    }

    #[tokio::test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    async fn list_changed_refresh_writes_back_to_tools_cache() {
        crate::mcp_tools_cache::reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = ServerToolsCache {
            context: crate::mcp_tools_cache::McpToolsCacheContext {
                codex_home: home.path().to_path_buf(),
                cache_dir: "cache/mcp_server_tools",
                key_material: "refresh-write-key".to_string(),
            },
            schema_version: crate::mcp_server_tools_cache::MCP_TOOLS_CACHE_SCHEMA_VERSION,
        };
        let (fixture, transport, state) =
            refresh_fixture(vec!["first_tool"], Some(cache.clone())).await;

        state
            .notify_tools_changed(vec!["second_tool".to_string()])
            .await;
        crate::mcp_test_support::wait_until_dirty(&fixture).await;
        assert_eq!(
            tool_names(&fixture.listed_tools().await.unwrap()),
            vec!["second_tool"]
        );

        let seeded = cache
            .startup_snapshot()
            .expect("a refresh must write the updated catalog to disk");
        assert_eq!(
            tool_names(seeded.as_ref()),
            vec!["second_tool"],
            "the next launch must seed from the refreshed catalog"
        );

        fixture.shutdown().await;
        transport.stop_tasks().await;
    }

    #[test]
    fn custom_mcp_connector_metadata_is_stripped() {
        let mut tool = tool_with_connector_meta();

        let (connector_id, connector_name, connector_description) =
            sanitize_tool_connector_metadata(
                "minimaltest",
                &mut tool,
                Some("connector_gmail".to_string()),
                Some("Gmail".to_string()),
                Some("Mail connector".to_string()),
            );

        assert_eq!(connector_id, None);
        assert_eq!(connector_name, None);
        assert_eq!(connector_description, None);

        let meta = tool.meta.as_ref().expect("meta");
        for key in [
            "connector_id",
            "connector_name",
            "connector_display_name",
            "connector_description",
            "connectorDescription",
        ] {
            assert!(!meta.0.contains_key(key), "{key} should be stripped");
        }
        assert!(meta.0.contains_key("connectorFutureField"));
        assert!(meta.0.contains_key("CONNECTOR_UPPERCASE"));
        assert!(meta.0.contains_key("openai/fileParams"));
        assert_eq!(
            meta.0.get("custom").and_then(|value| value.as_str()),
            Some("kept")
        );
    }

}
