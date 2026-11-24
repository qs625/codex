//! Aggregates MCP server connections for Codex.
//!
//! [`McpConnectionManager`] owns the set of running async RMCP clients keyed by
//! MCP server name. It coordinates startup status events, keeps server origin
//! metadata, aggregates tools/resources/templates across servers, routes tool
//! calls to the right client, and exposes the public manager API used by
//! `codex-core`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use crate::McpAuthStatusEntry;
use crate::codex_apps::CodexAppsToolsCacheContext;
use crate::codex_apps::write_cached_codex_apps_tools_if_needed;
use crate::elicitation::ElicitationRequestManager;
use crate::mcp::CODEX_APPS_MCP_SERVER_NAME;
use crate::rmcp_client::AsyncManagedClient;
use crate::rmcp_client::DEFAULT_STARTUP_TIMEOUT;
use crate::rmcp_client::McpServerLaunchSpec;
use crate::rmcp_client::MCP_TOOLS_FETCH_UNCACHED_DURATION_METRIC;
use crate::rmcp_client::MCP_TOOLS_LIST_DURATION_METRIC;
use crate::rmcp_client::ManagedClient;
use crate::rmcp_client::StartupOutcomeError;
use crate::rmcp_client::list_tools_for_client_uncached;
use crate::runtime::emit_duration;
use crate::server::McpServerMetadata;
use crate::tools::filter_tools;
use crate::tools::normalize_tools_for_model;
use anyhow::Context;
use anyhow::Result;
use anyhow::anyhow;
use async_channel::Sender;
use codex_config_types::Constrained;
use codex_config_types::McpServerTransportConfig;
use codex_config_types::OAuthCredentialsStoreMode;
use mcp_service_api::McpChildShutdownReason;
use mcp_service_api::McpConnectionRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpConnectionRuntimeStart;
use mcp_service_api::McpConnectionRuntimeStartRequest;
use mcp_service_api::McpIdleReleasePolicy;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_service_api::McpRuntimeFuture;
use mcp_service_api::McpToolRuntime;
use mcp_service_api::SharedMcpAuthHeaderProvider;
use mcp_types::CodexAppsToolsCacheKey;
use mcp_types::EffectiveMcpServer;
use mcp_types::ElicitationResponse;
use mcp_types::ElicitationReviewerHandle;
use mcp_types::McpClientElicitationSupport;
use mcp_types::ToolInfo;
use mcp_types::ToolPluginProvenance;
use mcp_types::tool_with_model_visible_input_schema;
use protocol::mcp::CallToolResult;
use protocol::mcp::ListResourceTemplatesResult;
use protocol::mcp::ListResourcesResult;
use protocol::mcp::PaginatedRequestParams;
use protocol::mcp::ReadResourceRequestParams;
use protocol::mcp::ReadResourceResult;
use protocol::mcp::Resource;
use protocol::mcp::ResourceContent;
use protocol::mcp::ResourceTemplate;
use protocol::models::PermissionProfile;
use protocol::protocol::AskForApproval;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::McpStartupCompleteEvent;
use protocol::protocol::McpStartupFailure;
use protocol::protocol::McpStartupStatus;
use protocol::protocol::McpStartupUpdateEvent;
use rmcp::model::ElicitationCapability;
use rmcp::model::FormElicitationCapability;
use rmcp::model::ListResourceTemplatesResult as RmcpListResourceTemplatesResult;
use rmcp::model::ListResourcesResult as RmcpListResourcesResult;
use rmcp::model::PaginatedRequestParams as RmcpPaginatedRequestParams;
use rmcp::model::ReadResourceRequestParams as RmcpReadResourceRequestParams;
use rmcp::model::ReadResourceResult as RmcpReadResourceResult;
use rmcp::model::Resource as RmcpResource;
use rmcp::model::ResourceTemplate as RmcpResourceTemplate;
use rmcp::model::UrlElicitationCapability;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::instrument;
use tracing::warn;

/// Minimum spacing between `mcp_child_idle` snapshots.
const IDLE_SNAPSHOT_INTERVAL: Duration = Duration::from_secs(60);

/// A thin wrapper around a set of running [`RmcpClient`] instances.
pub struct McpConnectionManager {
    servers: HashMap<String, ServerEntry>,
    server_metadata: HashMap<String, McpServerMetadata>,
    /// Last time each server was actually used for a tool/resource request.
    ///
    /// Distinct from "is the thread loaded": this is the signal an idle
    /// release policy needs, and it is diagnostics-only until that policy
    /// exists. Missing entries mean "never used since startup".
    last_used_at: std::sync::Mutex<HashMap<String, Instant>>,
    /// Manager start, used as the "not used yet" baseline for idle time.
    started_at: Instant,
    /// Throttles the idle snapshot so turn assembly does not flood the log.
    last_idle_emit: std::sync::Mutex<Option<Instant>>,
    host_owned_codex_apps_enabled: bool,
    elicitation_requests: ElicitationRequestManager,
    startup_cancellation_token: CancellationToken,
    /// Owning thread, recorded once at construction so the lifecycle events for
    /// both `start` and `shutdown` carry the same identity. Diagnostics only.
    thread_id: Option<String>,
}

/// One configured MCP server, which may or may not have a live child.
pub(crate) struct ServerEntry {
    /// Startup seam, retained so a released child can be restarted through the
    /// exact path used at session startup.
    starter: Arc<dyn ServerStarter>,
    /// Live client and last known tool catalog.
    ///
    /// The catalog is kept across a release so turn assembly still sees the
    /// full tool set; dropping it would make the model lose tools until the
    /// next real request, and would also force an immediate reconnect.
    state: tokio::sync::Mutex<ServerState>,
    /// In-flight tool/resource requests. A release must not interrupt these.
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
    /// Serializes restart so concurrent callers share one startup.
    restart: Arc<tokio::sync::Mutex<()>>,
    /// Root token every (re)started child is derived from.
    ///
    /// This must never be cancelled by a release: `AsyncManagedClient::shutdown`
    /// cancels its own per-launch child token, and `child_token()` on an
    /// already-cancelled root yields a child that is cancelled from birth, so a
    /// restart would fail forever. Only the manager's own teardown cancels it.
    cancel_root: CancellationToken,
}

/// Starts one MCP server child.
///
/// Production uses [`McpServerLaunchSpec`]; tests substitute a scripted
/// starter so release/restart can be exercised without spawning processes.
pub(crate) trait ServerStarter: Send + Sync {
    fn start(&self, cancel_token: CancellationToken) -> AsyncManagedClient;
}

impl ServerStarter for McpServerLaunchSpec {
    fn start(&self, cancel_token: CancellationToken) -> AsyncManagedClient {
        McpServerLaunchSpec::start(self, cancel_token)
    }
}

struct ServerState {
    client: Option<AsyncManagedClient>,
    catalog: Option<Vec<ToolInfo>>,
    /// When the current child was (re)started.
    ///
    /// A restart triggered by a non-request path (resource listing, connector
    /// probe) does not record a "use", so without this the child's idle clock
    /// would fall back to manager start and the very next scan could release a
    /// child that was just started. Release clamps idle by this age.
    spawned_at: Instant,
}

impl ServerEntry {
    fn new(
        starter: Arc<dyn ServerStarter>,
        client: AsyncManagedClient,
        cancel_root: CancellationToken,
    ) -> Self {
        Self {
            starter,
            state: tokio::sync::Mutex::new(ServerState {
                client: Some(client),
                catalog: None,
                spawned_at: Instant::now(),
            }),
            in_flight: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            restart: Arc::new(tokio::sync::Mutex::new(())),
            cancel_root,
        }
    }

    fn from_spec(
        spec: McpServerLaunchSpec,
        client: AsyncManagedClient,
        cancel_root: CancellationToken,
    ) -> Self {
        Self::new(Arc::new(spec), client, cancel_root)
    }

    fn live_client(&self) -> Option<AsyncManagedClient> {
        // Non-blocking peek: only used for diagnostics (pid/RSS), where a
        // momentary `None` during a restart is acceptable.
        self.state
            .try_lock()
            .ok()
            .and_then(|state| state.client.clone())
    }

    /// Current tool catalog, from the live client if it has started, else the
    /// catalog captured at the last release.
    async fn catalog(&self) -> Option<Vec<ToolInfo>> {
        // Read the handle under the lock, but never await startup while
        // holding it: turn assembly calls this on every turn, and a child that
        // is still initializing can take seconds. Holding the lock here would
        // stall `ensure_client`/`release_if_idle` for the same server.
        let (client, cached) = {
            let state = self.state.lock().await;
            (state.client.clone(), state.catalog.clone())
        };
        match client {
            Some(client) => client.listed_tools().await.or(cached),
            None => cached,
        }
    }

    /// Return a usable client, restarting a released child on demand.
    async fn ensure_client(&self) -> Result<ManagedClient, StartupOutcomeError> {
        let _restart = self.restart.lock().await;
        let client = {
            let mut state = self.state.lock().await;
            match state.client.clone() {
                Some(client) => client,
                None => {
                    let client = self.starter.start(self.fresh_launch_token());
                    state.client = Some(client.clone());
                    state.spawned_at = Instant::now();
                    client
                }
            }
        };
        client.client().await
    }

    /// A per-launch token whose cancellation must not poison the root.
    ///
    /// `AsyncManagedClient::shutdown` cancels the token it was given. If that
    /// token were the root, every later `child_token()` would be born
    /// cancelled. A detached `child_token()` keeps the root alive while still
    /// propagating a real teardown (`cancel_root.cancel()`).
    fn fresh_launch_token(&self) -> CancellationToken {
        self.cancel_root.child_token()
    }

    /// Release the child if it is idle and nothing is in flight.
    ///
    /// Returns `true` when a live child was released.
    async fn release_if_idle(&self, idle: Duration, threshold: Duration) -> bool {
        // A just-restarted child cannot have been idle longer than it has
        // existed, even if no request has reset `last_used_at` yet.
        let child_age = {
            let state = self.state.lock().await;
            if state.client.is_none() {
                return false;
            }
            state.spawned_at.elapsed()
        };
        if idle.min(child_age) < threshold {
            return false;
        }
        // Check in-flight without holding the state lock so a long call cannot
        // be interrupted by a release.
        if self.in_flight.load(std::sync::atomic::Ordering::Acquire) > 0 {
            return false;
        }
        let _restart = self.restart.lock().await;
        let client = {
            let mut state = self.state.lock().await;
            // Re-check under the lock: a call may have started between the
            // first check and acquiring these locks.
            if self.in_flight.load(std::sync::atomic::Ordering::Acquire) > 0 {
                return false;
            }
            let Some(client) = state.client.take() else {
                return false;
            };
            client
        };
        // Capture the catalog after dropping the lock so a slow listing cannot
        // block a concurrent `ensure_client` for this server. Only do it for a
        // child that already finished startup: otherwise `listed_tools` would
        // wait on `initialize` for up to the startup timeout while holding the
        // restart lock. A server idle past the threshold is essentially always
        // ready, so skipping the refresh just keeps the previous catalog.
        let catalog = if client.startup_completed() {
            client.listed_tools().await
        } else {
            None
        };
        if let Some(tools) = catalog {
            let mut state = self.state.lock().await;
            if state.client.is_none() {
                state.catalog = Some(tools);
            }
        }
        client.shutdown().await;
        true
    }
}

/// RAII marker for an in-flight request so a release never interrupts it.
struct InFlightGuard {
    counter: Arc<std::sync::atomic::AtomicUsize>,
}

impl InFlightGuard {
    fn new(counter: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        counter.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self { counter }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.counter
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

#[derive(Debug, Default)]
pub struct DefaultMcpConnectionRuntimeFactory;

impl McpConnectionRuntimeFactory for DefaultMcpConnectionRuntimeFactory {
    fn uninitialized(
        &self,
        approval_policy: &Constrained<AskForApproval>,
        permission_profile: PermissionProfile,
    ) -> Box<dyn McpConnectionRuntime> {
        Box::new(
            McpConnectionManager::new_uninitialized_with_permission_profile(
                approval_policy,
                &permission_profile,
            ),
        )
    }

    fn start(
        &self,
        request: McpConnectionRuntimeStartRequest,
    ) -> McpRuntimeFuture<'_, McpConnectionRuntimeStart> {
        Box::pin(async move {
            let McpConnectionRuntimeStartRequest {
                mcp_servers,
                thread_id,
                store_mode,
                auth_entries,
                approval_policy,
                submit_id,
                tx_event,
                initial_permission_profile,
                runtime_environment,
                codex_home,
                codex_apps_tools_cache_key,
                host_owned_codex_apps_enabled,
                client_elicitation_support,
                tool_plugin_provenance,
                codex_apps_auth_provider,
                elicitation_reviewer,
            } = request;
            let (manager, startup_cancellation_token) = McpConnectionManager::new(
                &mcp_servers,
                thread_id,
                store_mode,
                auth_entries,
                &approval_policy,
                submit_id,
                tx_event,
                initial_permission_profile,
                runtime_environment,
                codex_home,
                codex_apps_tools_cache_key,
                host_owned_codex_apps_enabled,
                client_elicitation_support,
                tool_plugin_provenance,
                codex_apps_auth_provider,
                elicitation_reviewer,
            )
            .await;
            McpConnectionRuntimeStart {
                runtime: Box::new(manager),
                startup_cancellation_token,
            }
        })
    }
}

impl McpConnectionManager {
    pub fn new_uninitialized(
        approval_policy: &Constrained<AskForApproval>,
        permission_profile: &Constrained<PermissionProfile>,
    ) -> Self {
        Self::new_uninitialized_with_permission_profile(approval_policy, permission_profile.get())
    }

    pub fn new_uninitialized_with_permission_profile(
        approval_policy: &Constrained<AskForApproval>,
        permission_profile: &PermissionProfile,
    ) -> Self {
        Self {
            servers: HashMap::new(),
            server_metadata: HashMap::new(),
            last_used_at: std::sync::Mutex::new(HashMap::new()),
            started_at: Instant::now(),
            last_idle_emit: std::sync::Mutex::new(None),
            host_owned_codex_apps_enabled: false,
            elicitation_requests: ElicitationRequestManager::new(
                approval_policy.value(),
                permission_profile.clone(),
                /*reviewer*/ None,
            ),
            startup_cancellation_token: CancellationToken::new(),
            thread_id: None,
        }
    }

    pub fn has_servers(&self) -> bool {
        !self.servers.is_empty()
    }

    /// Test-only: install a pre-built client under `server`.
    ///
    /// The restart path panics, so this is only for fixtures that never
    /// release/restart. Release tests use `insert_restartable`.
    #[cfg(test)]
    fn insert_test_client(&mut self, server: impl Into<String>, client: AsyncManagedClient) {
        struct PanicStarter;
        impl ServerStarter for PanicStarter {
            fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
                panic!("test fixture client must not be restarted");
            }
        }
        self.servers.insert(
            server.into(),
            ServerEntry::new(Arc::new(PanicStarter), client, CancellationToken::new()),
        );
    }

    /// Test-only: install a client that a release can restart via `starter`.
    #[cfg(test)]
    fn insert_restartable(
        &mut self,
        server: impl Into<String>,
        client: AsyncManagedClient,
        starter: Arc<dyn ServerStarter>,
    ) {
        self.servers.insert(
            server.into(),
            ServerEntry::new(starter, client, CancellationToken::new()),
        );
    }

    /// Test-only: pretend the current child has already existed for `age`, so
    /// release tests are not gated by the "child younger than threshold" clamp.
    #[cfg(test)]
    fn backdate_child(&self, server: &str, age: Duration) {
        let entry = self.servers.get(server).expect("known server");
        let mut state = entry.state.try_lock().expect("state lock free");
        state.spawned_at = Instant::now()
            .checked_sub(age)
            .expect("age within process uptime");
    }

    /// Test-only: point the entry at `root` so release/restart exercises the
    /// same token chain as production.
    #[cfg(test)]
    fn set_cancel_root_for_test(&mut self, server: &str, root: CancellationToken) {
        let entry = self.servers.get_mut(server).expect("known server");
        entry.cancel_root = root;
    }

    /// Drain all MCP clients from this manager and return a future that stops
    /// them and terminates their stdio server processes.
    ///
    /// `reason` is recorded on each shutdown event. Callers must pass the real
    /// cause: labelling a config refresh or a connector probe as a thread
    /// unload would make an idle-release measurement overstate what thread
    /// teardown actually reclaims.
    pub fn begin_shutdown(
        &mut self,
        reason: McpChildShutdownReason,
    ) -> impl std::future::Future<Output = ()> + Send + 'static {
        self.startup_cancellation_token.cancel();
        let servers = std::mem::take(&mut self.servers);
        self.server_metadata.clear();
        let thread_id = self.thread_id.clone();
        async move {
            for (server, entry) in servers {
                let client = entry.state.into_inner().client;
                let Some(client) = client else {
                    continue;
                };
                emit_mcp_child_lifecycle(
                    McpChildLifecycleAction::Shutdown,
                    &server,
                    thread_id.as_deref(),
                    Some(reason),
                );
                client.shutdown().await;
            }
        }
    }

    /// Stop all MCP clients owned by this manager and terminate stdio server processes.
    pub async fn shutdown(&mut self, reason: McpChildShutdownReason) {
        self.begin_shutdown(reason).await;
    }

    pub fn server_origin(&self, server_name: &str) -> Option<&str> {
        self.server_metadata
            .get(server_name)
            .and_then(|metadata| metadata.origin.as_ref())
            .map(super::server::McpServerOrigin::as_str)
    }

    pub fn server_pollutes_memory(&self, server_name: &str) -> bool {
        self.server_metadata
            .get(server_name)
            .is_none_or(|metadata| metadata.pollutes_memory)
    }

    pub fn is_host_owned_codex_apps_server(&self, server_name: &str) -> bool {
        self.host_owned_codex_apps_enabled && server_name == CODEX_APPS_MCP_SERVER_NAME
    }

    /// Record that `server` was just used to serve a real request.
    ///
    /// Only tool and resource traffic counts. Listing tools during turn
    /// assembly is not a use: an idle thread re-lists its tools every turn,
    /// so counting that would make every server look permanently busy and
    /// defeat an idle-release policy.
    ///
    /// This runs unconditionally (not behind the diagnostics marker): the
    /// timestamp is the input to an idle-release policy, so it must be correct
    /// even when tracing is off. The cost is one uncontended mutex lock plus a
    /// short key allocation per real MCP request.
    fn note_server_used(&self, server: &str) {
        let mut last_used = match self.last_used_at.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        last_used.insert(server.to_string(), Instant::now());
    }

    /// Idle time per server since its last real request.
    ///
    /// Servers that have not served anything since startup fall back to the
    /// manager's own start, which is the best available "not recently used"
    /// bound without adding per-server start timestamps.
    pub fn idle_since_last_use(&self) -> HashMap<String, Duration> {
        let last_used = match self.last_used_at.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let now = Instant::now();
        self.servers
            .keys()
            .map(|server| {
                let idle = last_used
                    .get(server)
                    .map(|at| now.saturating_duration_since(*at))
                    .unwrap_or_else(|| now.saturating_duration_since(self.started_at));
                (server.clone(), idle)
            })
            .collect()
    }

    /// Diagnostics-only snapshot of per-server idle time and child RSS.
    ///
    /// Gated like the other MCP child tracing events; without the marker this
    /// is one relaxed atomic load and no allocation. (The duration histograms
    /// in `rmcp_client` are separate and stay always-on, like the existing
    /// MCP tools metrics.)
    pub fn emit_idle_snapshot(&self) {
        if !model_service::ProviderPhase::enabled() {
            return;
        }
        if !self.should_emit_idle_snapshot() {
            return;
        }
        self.emit_idle_samples();
    }

    /// Throttle gate shared by turn-assembly and periodic-scan sampling.
    ///
    /// Returns `true` when the caller may emit; updates the timestamp so a
    /// later call within the interval is suppressed.
    fn should_emit_idle_snapshot(&self) -> bool {
        let now = Instant::now();
        let mut last = match self.last_idle_emit.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if last.is_some_and(|previous| now.duration_since(previous) < IDLE_SNAPSHOT_INTERVAL) {
            return false;
        }
        *last = Some(now);
        true
    }

    /// Emit one `mcp_child_idle` sample per server.
    ///
    /// RSS is only sampled for children that finished startup; a freshly
    /// `exec`ed child sits at a few hundred KB, which is not the steady-state
    /// footprint an idle-release decision should be argued from.
    fn emit_idle_samples(&self) {
        let idle = self.idle_since_last_use();
        for (server, idle) in idle {
            let client = self.servers.get(&server).and_then(ServerEntry::live_client);
            let ready = client.as_ref().is_some_and(|client| client.startup_completed());
            let pid = client.as_ref().and_then(|client| client.child_pid());
            let rss_bytes = if ready {
                pid.and_then(crate::runtime::process_rss_bytes)
            } else {
                None
            };
            tracing::warn!(
                target: "app_server.performance",
                event = "mcp_child_idle",
                server,
                thread_id = self.thread_id.as_deref(),
                pid = pid.map(i64::from),
                ready,
                rss_bytes = rss_bytes.map(|bytes| bytes as i64),
                idle_ms = idle.as_secs_f64() * 1000.0,
                "mcp child idle"
            );
        }
    }

    /// Release every MCP child that has been idle past its threshold.
    ///
    /// Cheap by construction: it only compares in-memory `last_used_at`
    /// against `Instant::now()` and reads RSS only when it emits. It also emits
    /// this scan's `mcp_child_idle` samples (subject to the same throttle), so
    /// a single periodic scan covers both the release decision and the
    /// long-tail idle data that turn-assembly sampling can never see.
    ///
    /// Returns the servers that were released.
    pub async fn release_idle_servers(
        &self,
        policy: &McpIdleReleasePolicy,
    ) -> Vec<String> {
        if model_service::ProviderPhase::enabled() && self.should_emit_idle_snapshot() {
            self.emit_idle_samples();
        }
        let idle_by_server = self.idle_since_last_use();
        let mut released = Vec::new();
        for (server, idle) in idle_by_server {
            let threshold = policy.threshold_for(&server);
            if threshold.is_zero() {
                continue;
            }
            if idle < threshold {
                continue;
            }
            let Some(entry) = self.servers.get(&server) else {
                continue;
            };
            if !entry.release_if_idle(idle, threshold).await {
                continue;
            }
            emit_mcp_child_lifecycle(
                McpChildLifecycleAction::Shutdown,
                &server,
                self.thread_id.as_deref(),
                Some(McpChildShutdownReason::IdleRelease),
            );
            released.push(server);
        }
        if !released.is_empty() {
            // A released child's idle clock is meaningless until it restarts;
            // drop the timestamp so the next scan does not re-report it.
            let mut last_used = match self.last_used_at.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            for server in &released {
                last_used.remove(server);
            }
        }
        released
    }

    pub fn set_approval_policy(&self, approval_policy: &Constrained<AskForApproval>) {
        if let Ok(mut policy) = self.elicitation_requests.approval_policy.lock() {
            *policy = approval_policy.value();
        }
    }

    pub fn set_permission_profile(&self, permission_profile: PermissionProfile) {
        if let Ok(mut profile) = self.elicitation_requests.permission_profile.lock() {
            *profile = permission_profile;
        }
    }

    pub fn elicitations_auto_deny(&self) -> bool {
        self.elicitation_requests.auto_deny()
    }

    pub fn set_elicitations_auto_deny(&self, auto_deny: bool) {
        self.elicitation_requests.set_auto_deny(auto_deny);
    }

    #[allow(clippy::new_ret_no_self, clippy::too_many_arguments)]
    pub async fn new(
        mcp_servers: &HashMap<String, EffectiveMcpServer>,
        thread_id: Option<String>,
        store_mode: OAuthCredentialsStoreMode,
        auth_entries: HashMap<String, McpAuthStatusEntry>,
        approval_policy: &Constrained<AskForApproval>,
        submit_id: String,
        tx_event: Sender<Event>,
        initial_permission_profile: PermissionProfile,
        runtime_environment: McpRuntimeEnvironment,
        codex_home: PathBuf,
        codex_apps_tools_cache_key: CodexAppsToolsCacheKey,
        host_owned_codex_apps_enabled: bool,
        client_elicitation_support: McpClientElicitationSupport,
        tool_plugin_provenance: ToolPluginProvenance,
        codex_apps_auth_provider: Option<SharedMcpAuthHeaderProvider>,
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
    ) -> (Self, CancellationToken) {
        let cancel_token = CancellationToken::new();
        let mut servers = HashMap::new();
        let mut server_metadata = HashMap::new();
        let mut join_set = JoinSet::new();
        let elicitation_requests = ElicitationRequestManager::new(
            approval_policy.value(),
            initial_permission_profile,
            elicitation_reviewer,
        );
        let tool_plugin_provenance = Arc::new(tool_plugin_provenance);
        let client_elicitation_capability =
            client_elicitation_capability(client_elicitation_support);
        let startup_submit_id = submit_id.clone();
        let mcp_servers = mcp_servers.clone();
        for (server_name, server) in mcp_servers
            .into_iter()
            .filter(|(_, server)| server.enabled())
        {
            server_metadata.insert(server_name.clone(), McpServerMetadata::from(&server));
            let cancel_token = cancel_token.child_token();
            emit_mcp_child_lifecycle(
                McpChildLifecycleAction::Start,
                &server_name,
                thread_id.as_deref(),
                None,
            );
            let _ = emit_update(
                startup_submit_id.as_str(),
                &tx_event,
                McpStartupUpdateEvent {
                    server: server_name.clone(),
                    status: McpStartupStatus::Starting,
                },
            )
            .await;
            let codex_apps_tools_cache_context = if server_name == CODEX_APPS_MCP_SERVER_NAME {
                Some(CodexAppsToolsCacheContext {
                    codex_home: codex_home.clone(),
                    user_key: codex_apps_tools_cache_key.clone(),
                })
            } else {
                None
            };
            let uses_env_bearer_token =
                server
                    .configured_config()
                    .is_some_and(|config| match &config.transport {
                        McpServerTransportConfig::StreamableHttp {
                            bearer_token_env_var,
                            ..
                        } => bearer_token_env_var.is_some(),
                        McpServerTransportConfig::Stdio { .. } => false,
                    });
            let runtime_auth_provider =
                if server_name == CODEX_APPS_MCP_SERVER_NAME && !uses_env_bearer_token {
                    codex_apps_auth_provider.clone()
                } else {
                    None
                };
            let spec = McpServerLaunchSpec {
                server_name: server_name.clone(),
                server,
                store_mode,
                elicitation_requests: elicitation_requests.clone(),
                codex_apps_tools_cache_context,
                tool_plugin_provenance: Arc::clone(&tool_plugin_provenance),
                runtime_environment: runtime_environment.clone(),
                runtime_auth_provider,
                client_elicitation_capability: client_elicitation_capability.clone(),
                thread_id: thread_id.clone(),
                tx_event: tx_event.clone(),
            };
            // The root is stored on the entry and never cancelled by a single
            // shutdown; each launch (including the first) gets a child token so
            // `AsyncManagedClient::shutdown` cannot poison future restarts.
            let async_managed_client = spec.start(cancel_token.child_token());
            servers.insert(
                server_name.clone(),
                ServerEntry::from_spec(spec, async_managed_client.clone(), cancel_token.clone()),
            );
            let tx_event = tx_event.clone();
            let submit_id = startup_submit_id.clone();
            let auth_entry = auth_entries.get(&server_name).cloned();
            join_set.spawn(async move {
                let mut outcome = async_managed_client.client().await;
                if cancel_token.is_cancelled() {
                    outcome = Err(StartupOutcomeError::Cancelled);
                }
                let status = match &outcome {
                    Ok(_) => McpStartupStatus::Ready,
                    Err(StartupOutcomeError::Cancelled) => McpStartupStatus::Cancelled,
                    Err(error) => {
                        let error_str = mcp_init_error_display(
                            server_name.as_str(),
                            auth_entry.as_ref(),
                            error,
                        );
                        McpStartupStatus::Failed { error: error_str }
                    }
                };

                let _ = emit_update(
                    submit_id.as_str(),
                    &tx_event,
                    McpStartupUpdateEvent {
                        server: server_name.clone(),
                        status,
                    },
                )
                .await;

                (server_name, outcome)
            });
        }
        let manager = Self {
            servers,
            server_metadata,
            last_used_at: std::sync::Mutex::new(HashMap::new()),
            started_at: Instant::now(),
            last_idle_emit: std::sync::Mutex::new(None),
            host_owned_codex_apps_enabled,
            elicitation_requests: elicitation_requests.clone(),
            startup_cancellation_token: cancel_token.clone(),
            thread_id,
        };
        tokio::spawn(async move {
            let outcomes = join_set.join_all().await;
            let mut summary = McpStartupCompleteEvent::default();
            for (server_name, outcome) in outcomes {
                match outcome {
                    Ok(_) => summary.ready.push(server_name),
                    Err(StartupOutcomeError::Cancelled) => summary.cancelled.push(server_name),
                    Err(StartupOutcomeError::Failed { error }) => {
                        summary.failed.push(McpStartupFailure {
                            server: server_name,
                            error,
                        })
                    }
                }
            }
            let _ = tx_event
                .send(Event {
                    id: startup_submit_id,
                    msg: EventMsg::McpStartupComplete(summary),
                })
                .await;
        });
        (manager, cancel_token)
    }

    pub async fn resolve_elicitation(
        &self,
        server_name: String,
        id: protocol::mcp::RequestId,
        response: ElicitationResponse,
    ) -> Result<()> {
        self.elicitation_requests
            .resolve(server_name, id, response)
            .await
    }

    pub async fn wait_for_server_ready(&self, server_name: &str, timeout: Duration) -> bool {
        let Some(entry) = self.servers.get(server_name) else {
            return false;
        };

        match tokio::time::timeout(timeout, entry.ensure_client()).await {
            Ok(Ok(_)) => true,
            Ok(Err(_)) | Err(_) => false,
        }
    }

    pub async fn required_startup_failures(
        &self,
        required_servers: &[String],
    ) -> Vec<McpStartupFailure> {
        let mut failures = Vec::new();
        for server_name in required_servers {
            let Some(entry) = self.servers.get(server_name) else {
                failures.push(McpStartupFailure {
                    server: server_name.clone(),
                    error: format!("required MCP server `{server_name}` was not initialized"),
                });
                continue;
            };

            match entry.ensure_client().await {
                Ok(_) => {}
                Err(error) => failures.push(McpStartupFailure {
                    server: server_name.clone(),
                    error: startup_outcome_error_message(error),
                }),
            }
        }
        failures
    }

    /// Returns all tools with model-visible names normalized.
    #[instrument(level = "trace", skip_all)]
    pub async fn list_all_tools(&self) -> Vec<ToolInfo> {
        // Turn assembly already walks every client; piggyback the diagnostics
        // snapshot here instead of adding a second polling task. Gated by the
        // opt-in marker, so a normal install only pays one atomic load.
        self.emit_idle_snapshot();
        let mut tools = Vec::new();
        for entry in self.servers.values() {
            let Some(server_tools) = entry.catalog().await else {
                continue;
            };
            tools.extend(
                server_tools
                    .into_iter()
                    .map(|tool| self.with_server_metadata(tool)),
            );
        }
        normalize_tools_for_model(tools)
    }

    /// Force-refresh codex apps tools by bypassing the in-process cache.
    ///
    /// On success, the refreshed tools replace the cache contents and the
    /// latest filtered tools are returned directly to the caller. On
    /// failure, the existing cache remains unchanged.
    pub async fn hard_refresh_codex_apps_tools_cache(&self) -> Result<Vec<ToolInfo>> {
        let managed_client = self
            .servers
            .get(CODEX_APPS_MCP_SERVER_NAME)
            .ok_or_else(|| anyhow!("unknown MCP server '{CODEX_APPS_MCP_SERVER_NAME}'"))?
            .ensure_client()
            .await
            .context("failed to get client")?;

        let list_start = Instant::now();
        let fetch_start = Instant::now();
        let tools = list_tools_for_client_uncached(
            CODEX_APPS_MCP_SERVER_NAME,
            &managed_client.client,
            managed_client.tool_timeout,
            managed_client.server_instructions.as_deref(),
        )
        .await
        .with_context(|| {
            format!("failed to refresh tools for MCP server '{CODEX_APPS_MCP_SERVER_NAME}'")
        })?;
        emit_duration(
            MCP_TOOLS_FETCH_UNCACHED_DURATION_METRIC,
            fetch_start.elapsed(),
            &[],
        );

        write_cached_codex_apps_tools_if_needed(
            CODEX_APPS_MCP_SERVER_NAME,
            managed_client.codex_apps_tools_cache_context.as_ref(),
            &tools,
        );
        emit_duration(
            MCP_TOOLS_LIST_DURATION_METRIC,
            list_start.elapsed(),
            &[("cache", "miss")],
        );
        let tools = filter_tools(tools, &managed_client.tool_filter)
            .into_iter()
            .map(|mut tool| {
                tool.tool = tool_with_model_visible_input_schema(&tool.tool);
                self.with_server_metadata(tool)
            });
        Ok(normalize_tools_for_model(tools))
    }

    fn with_server_metadata(&self, mut tool: ToolInfo) -> ToolInfo {
        let Some(metadata) = self.server_metadata.get(&tool.server_name) else {
            tool.supports_parallel_tool_calls = false;
            tool.server_origin = None;
            return tool;
        };

        tool.supports_parallel_tool_calls = metadata.supports_parallel_tool_calls;
        tool.server_origin = metadata
            .origin
            .as_ref()
            .map(|origin| origin.as_str().to_string());
        tool
    }

    /// Returns a single map that contains all resources. Each key is the
    /// server name and the value is a vector of resources.
    pub async fn list_all_resources(&self) -> HashMap<String, Vec<Resource>> {
        let mut join_set = JoinSet::new();

        let servers_snapshot = &self.servers;

        for (server_name, entry) in servers_snapshot {
            let server_name = server_name.clone();
            // Count the whole paginated listing as in flight so a concurrent
            // idle release cannot shut the child down mid-listing.
            let guard = InFlightGuard::new(Arc::clone(&entry.in_flight));
            let Ok(managed_client) = entry.ensure_client().await else {
                continue;
            };
            let timeout = managed_client.tool_timeout;
            let client = managed_client.client.clone();

            join_set.spawn(async move {
                let _guard = guard;
                let mut collected: Vec<Resource> = Vec::new();
                let mut cursor: Option<String> = None;

                loop {
                    let params = cursor.as_ref().map(|next| RmcpPaginatedRequestParams {
                        meta: None,
                        cursor: Some(next.clone()),
                    });
                    let response = match client.list_resources(params, timeout).await {
                        Ok(result) => result,
                        Err(err) => return (server_name, Err(err)),
                    };

                    let resources = match resources_from_rmcp(response.resources) {
                        Ok(resources) => resources,
                        Err(err) => return (server_name, Err(err)),
                    };
                    collected.extend(resources);

                    match response.next_cursor {
                        Some(next) => {
                            if cursor.as_ref() == Some(&next) {
                                return (
                                    server_name,
                                    Err(anyhow!("resources/list returned duplicate cursor")),
                                );
                            }
                            cursor = Some(next);
                        }
                        None => return (server_name, Ok(collected)),
                    }
                }
            });
        }

        let mut aggregated: HashMap<String, Vec<Resource>> = HashMap::new();

        while let Some(join_res) = join_set.join_next().await {
            match join_res {
                Ok((server_name, Ok(resources))) => {
                    aggregated.insert(server_name, resources);
                }
                Ok((server_name, Err(err))) => {
                    warn!("Failed to list resources for MCP server '{server_name}': {err:#}");
                }
                Err(err) => {
                    warn!("Task panic when listing resources for MCP server: {err:#}");
                }
            }
        }

        aggregated
    }

    /// Returns a single map that contains all resource templates. Each key is the
    /// server name and the value is a vector of resource templates.
    pub async fn list_all_resource_templates(&self) -> HashMap<String, Vec<ResourceTemplate>> {
        let mut join_set = JoinSet::new();

        let servers_snapshot = &self.servers;

        for (server_name, entry) in servers_snapshot {
            let server_name_cloned = server_name.clone();
            let guard = InFlightGuard::new(Arc::clone(&entry.in_flight));
            let Ok(managed_client) = entry.ensure_client().await else {
                continue;
            };
            let client = managed_client.client.clone();
            let timeout = managed_client.tool_timeout;

            join_set.spawn(async move {
                let _guard = guard;
                let mut collected: Vec<ResourceTemplate> = Vec::new();
                let mut cursor: Option<String> = None;

                loop {
                    let params = cursor.as_ref().map(|next| RmcpPaginatedRequestParams {
                        meta: None,
                        cursor: Some(next.clone()),
                    });
                    let response = match client.list_resource_templates(params, timeout).await {
                        Ok(result) => result,
                        Err(err) => return (server_name_cloned, Err(err)),
                    };

                    let templates = match resource_templates_from_rmcp(response.resource_templates)
                    {
                        Ok(templates) => templates,
                        Err(err) => return (server_name_cloned, Err(err)),
                    };
                    collected.extend(templates);

                    match response.next_cursor {
                        Some(next) => {
                            if cursor.as_ref() == Some(&next) {
                                return (
                                    server_name_cloned,
                                    Err(anyhow!(
                                        "resources/templates/list returned duplicate cursor"
                                    )),
                                );
                            }
                            cursor = Some(next);
                        }
                        None => return (server_name_cloned, Ok(collected)),
                    }
                }
            });
        }

        let mut aggregated: HashMap<String, Vec<ResourceTemplate>> = HashMap::new();

        while let Some(join_res) = join_set.join_next().await {
            match join_res {
                Ok((server_name, Ok(templates))) => {
                    aggregated.insert(server_name, templates);
                }
                Ok((server_name, Err(err))) => {
                    warn!(
                        "Failed to list resource templates for MCP server '{server_name}': {err:#}"
                    );
                }
                Err(err) => {
                    warn!("Task panic when listing resource templates for MCP server: {err:#}");
                }
            }
        }

        aggregated
    }

    /// Invoke the tool indicated by the (server, tool) pair.
    pub async fn call_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Option<serde_json::Value>,
        meta: Option<serde_json::Value>,
    ) -> Result<CallToolResult> {
        let (entry, _in_flight) = self.begin_request(server)?;
        self.note_server_used(server);
        let client = entry
            .ensure_client()
            .await
            .context("failed to get client")?;
        if !client.tool_filter.allows(tool) {
            return Err(anyhow!(
                "tool '{tool}' is disabled for MCP server '{server}'"
            ));
        }

        let result: rmcp::model::CallToolResult = client
            .client
            .call_tool(tool.to_string(), arguments, meta, client.tool_timeout)
            .await
            .with_context(|| format!("tool call failed for `{server}/{tool}`"))?;

        let content = result
            .content
            .into_iter()
            .map(|content| {
                serde_json::to_value(content)
                    .unwrap_or_else(|_| serde_json::Value::String("<content>".to_string()))
            })
            .collect();

        Ok(CallToolResult {
            content,
            structured_content: result.structured_content,
            is_error: result.is_error,
            meta: result.meta.and_then(|meta| serde_json::to_value(meta).ok()),
        })
    }

    pub async fn server_supports_sandbox_state_meta_capability(
        &self,
        server: &str,
    ) -> Result<bool> {
        let (entry, _in_flight) = self.begin_request(server)?;
        self.note_server_used(server);
        let client = entry
            .ensure_client()
            .await
            .context("failed to get client")?;
        Ok(client.server_supports_sandbox_state_meta_capability)
    }

    /// List resources from the specified server.
    pub async fn list_resources(
        &self,
        server: &str,
        params: Option<PaginatedRequestParams>,
    ) -> Result<ListResourcesResult> {
        let (entry, _in_flight) = self.begin_request(server)?;
        self.note_server_used(server);
        let managed = entry
            .ensure_client()
            .await
            .context("failed to get client")?;
        let timeout = managed.tool_timeout;

        let result = managed
            .client
            .list_resources(rmcp_paginated_params(params), timeout)
            .await
            .with_context(|| format!("resources/list failed for `{server}`"))?;
        list_resources_result_from_rmcp(result)
    }

    /// List resource templates from the specified server.
    pub async fn list_resource_templates(
        &self,
        server: &str,
        params: Option<PaginatedRequestParams>,
    ) -> Result<ListResourceTemplatesResult> {
        let (entry, _in_flight) = self.begin_request(server)?;
        self.note_server_used(server);
        let managed = entry
            .ensure_client()
            .await
            .context("failed to get client")?;
        let client = managed.client.clone();
        let timeout = managed.tool_timeout;

        client
            .list_resource_templates(rmcp_paginated_params(params), timeout)
            .await
            .with_context(|| format!("resources/templates/list failed for `{server}`"))
            .and_then(list_resource_templates_result_from_rmcp)
    }

    /// Read a resource from the specified server.
    pub async fn read_resource(
        &self,
        server: &str,
        params: ReadResourceRequestParams,
    ) -> Result<ReadResourceResult> {
        let (entry, _in_flight) = self.begin_request(server)?;
        self.note_server_used(server);
        let managed = entry
            .ensure_client()
            .await
            .context("failed to get client")?;
        let client = managed.client.clone();
        let timeout = managed.tool_timeout;
        let uri = params.uri.clone();

        let result = client
            .read_resource(
                RmcpReadResourceRequestParams {
                    meta: None,
                    uri: uri.clone(),
                },
                timeout,
            )
            .await
            .with_context(|| format!("resources/read failed for `{server}` ({uri})"))?;
        read_resource_result_from_rmcp(result)
    }

    /// Borrow the entry for `name` while counting the request as in flight.
    fn begin_request(&self, name: &str) -> Result<(&ServerEntry, InFlightGuard)> {
        let entry = self
            .servers
            .get(name)
            .ok_or_else(|| anyhow!("unknown MCP server '{name}'"))?;
        let guard = InFlightGuard::new(Arc::clone(&entry.in_flight));
        Ok((entry, guard))
    }
}

impl McpToolRuntime for McpConnectionManager {
    fn call_tool<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
        arguments: Option<serde_json::Value>,
        meta: Option<serde_json::Value>,
    ) -> McpRuntimeFuture<'a, anyhow::Result<CallToolResult>> {
        Box::pin(async move {
            McpConnectionManager::call_tool(self, server, tool, arguments, meta).await
        })
    }

    fn server_origin(&self, server_name: &str) -> Option<String> {
        McpConnectionManager::server_origin(self, server_name).map(str::to_string)
    }

    fn server_pollutes_memory(&self, server_name: &str) -> bool {
        McpConnectionManager::server_pollutes_memory(self, server_name)
    }

    fn is_host_owned_codex_apps_server(&self, server_name: &str) -> bool {
        McpConnectionManager::is_host_owned_codex_apps_server(self, server_name)
    }

    fn server_supports_sandbox_state_meta_capability<'a>(
        &'a self,
        server_name: &'a str,
    ) -> McpRuntimeFuture<'a, anyhow::Result<bool>> {
        Box::pin(async move {
            McpConnectionManager::server_supports_sandbox_state_meta_capability(self, server_name)
                .await
        })
    }
}

impl McpConnectionRuntime for McpConnectionManager {
    fn has_servers(&self) -> bool {
        McpConnectionManager::has_servers(self)
    }

    fn set_approval_policy(&self, approval_policy: &Constrained<AskForApproval>) {
        McpConnectionManager::set_approval_policy(self, approval_policy);
    }

    fn set_permission_profile(&self, permission_profile: PermissionProfile) {
        McpConnectionManager::set_permission_profile(self, permission_profile);
    }

    fn elicitations_auto_deny(&self) -> bool {
        McpConnectionManager::elicitations_auto_deny(self)
    }

    fn set_elicitations_auto_deny(&self, auto_deny: bool) {
        McpConnectionManager::set_elicitations_auto_deny(self, auto_deny);
    }

    fn resolve_elicitation<'a>(
        &'a self,
        server_name: String,
        id: protocol::mcp::RequestId,
        response: ElicitationResponse,
    ) -> McpRuntimeFuture<'a, Result<()>> {
        Box::pin(async move {
            McpConnectionManager::resolve_elicitation(self, server_name, id, response).await
        })
    }

    fn list_all_tools<'a>(&'a self) -> McpRuntimeFuture<'a, Vec<ToolInfo>> {
        Box::pin(async move { McpConnectionManager::list_all_tools(self).await })
    }

    fn hard_refresh_codex_apps_tools_cache<'a>(
        &'a self,
    ) -> McpRuntimeFuture<'a, Result<Vec<ToolInfo>>> {
        Box::pin(
            async move { McpConnectionManager::hard_refresh_codex_apps_tools_cache(self).await },
        )
    }

    fn wait_for_server_ready<'a>(
        &'a self,
        server_name: &'a str,
        timeout: Duration,
    ) -> McpRuntimeFuture<'a, bool> {
        Box::pin(async move {
            McpConnectionManager::wait_for_server_ready(self, server_name, timeout).await
        })
    }

    fn required_startup_failures<'a>(
        &'a self,
        required_servers: &'a [String],
    ) -> McpRuntimeFuture<'a, Vec<McpStartupFailure>> {
        Box::pin(async move {
            McpConnectionManager::required_startup_failures(self, required_servers).await
        })
    }

    fn list_all_resources<'a>(&'a self) -> McpRuntimeFuture<'a, HashMap<String, Vec<Resource>>> {
        Box::pin(async move { McpConnectionManager::list_all_resources(self).await })
    }

    fn list_all_resource_templates<'a>(
        &'a self,
    ) -> McpRuntimeFuture<'a, HashMap<String, Vec<ResourceTemplate>>> {
        Box::pin(async move { McpConnectionManager::list_all_resource_templates(self).await })
    }

    fn list_resources<'a>(
        &'a self,
        server: &'a str,
        params: Option<PaginatedRequestParams>,
    ) -> McpRuntimeFuture<'a, Result<ListResourcesResult>> {
        Box::pin(async move { McpConnectionManager::list_resources(self, server, params).await })
    }

    fn list_resource_templates<'a>(
        &'a self,
        server: &'a str,
        params: Option<PaginatedRequestParams>,
    ) -> McpRuntimeFuture<'a, Result<ListResourceTemplatesResult>> {
        Box::pin(async move {
            McpConnectionManager::list_resource_templates(self, server, params).await
        })
    }

    fn read_resource<'a>(
        &'a self,
        server: &'a str,
        params: ReadResourceRequestParams,
    ) -> McpRuntimeFuture<'a, Result<ReadResourceResult>> {
        Box::pin(async move { McpConnectionManager::read_resource(self, server, params).await })
    }

    fn shutdown<'a>(
        &'a mut self,
        reason: McpChildShutdownReason,
    ) -> McpRuntimeFuture<'a, ()> {
        Box::pin(async move { McpConnectionManager::shutdown(self, reason).await })
    }

    fn release_idle_servers<'a>(
        &'a self,
        policy: &'a McpIdleReleasePolicy,
    ) -> McpRuntimeFuture<'a, Vec<String>> {
        Box::pin(async move { McpConnectionManager::release_idle_servers(self, policy).await })
    }
}

/// Which end of an MCP child's lifetime an event describes.
#[derive(Clone, Copy)]
enum McpChildLifecycleAction {
    Start,
    Shutdown,
}

impl McpChildLifecycleAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Shutdown => "shutdown",
        }
    }
}

/// Record one MCP child lifecycle transition on the shared provider-phase gate.
///
/// This is the only observability hook for MCP child processes: without it the
/// process-to-thread mapping has to be inferred from spawn timings. It shares
/// the existing exact-marker gate with `session_spawn_phases`, so it costs a
/// single relaxed atomic load when tracing is off and adds no global state.
///
/// `reason` is only meaningful for shutdown; start events pass `None`.
fn emit_mcp_child_lifecycle(
    action: McpChildLifecycleAction,
    server: &str,
    thread_id: Option<&str>,
    reason: Option<McpChildShutdownReason>,
) {
    if !model_service::ProviderPhase::enabled() {
        return;
    }
    tracing::warn!(
        target: "app_server.performance",
        event = "mcp_child_lifecycle",
        action = action.as_str(),
        server,
        thread_id,
        reason = reason.map(McpChildShutdownReason::as_str),
        "mcp child lifecycle"
    );
}

fn rmcp_paginated_params(
    params: Option<PaginatedRequestParams>,
) -> Option<RmcpPaginatedRequestParams> {
    params.map(|params| RmcpPaginatedRequestParams {
        meta: None,
        cursor: params.cursor,
    })
}

fn list_resources_result_from_rmcp(result: RmcpListResourcesResult) -> Result<ListResourcesResult> {
    Ok(ListResourcesResult {
        resources: resources_from_rmcp(result.resources)?,
        next_cursor: result.next_cursor,
    })
}

fn list_resource_templates_result_from_rmcp(
    result: RmcpListResourceTemplatesResult,
) -> Result<ListResourceTemplatesResult> {
    Ok(ListResourceTemplatesResult {
        resource_templates: resource_templates_from_rmcp(result.resource_templates)?,
        next_cursor: result.next_cursor,
    })
}

fn read_resource_result_from_rmcp(result: RmcpReadResourceResult) -> Result<ReadResourceResult> {
    let contents = result
        .contents
        .into_iter()
        .map(resource_content_from_rmcp)
        .collect::<Result<Vec<_>>>()?;
    Ok(ReadResourceResult { contents })
}

fn resources_from_rmcp(resources: Vec<RmcpResource>) -> Result<Vec<Resource>> {
    resources
        .into_iter()
        .map(resource_from_rmcp)
        .collect::<Result<Vec<_>>>()
}

fn resource_templates_from_rmcp(
    templates: Vec<RmcpResourceTemplate>,
) -> Result<Vec<ResourceTemplate>> {
    templates
        .into_iter()
        .map(resource_template_from_rmcp)
        .collect::<Result<Vec<_>>>()
}

fn resource_from_rmcp(resource: RmcpResource) -> Result<Resource> {
    Resource::from_mcp_value(serde_json::to_value(resource)?).context("failed to convert resource")
}

fn resource_template_from_rmcp(template: RmcpResourceTemplate) -> Result<ResourceTemplate> {
    ResourceTemplate::from_mcp_value(serde_json::to_value(template)?)
        .context("failed to convert resource template")
}

fn resource_content_from_rmcp(content: rmcp::model::ResourceContents) -> Result<ResourceContent> {
    ResourceContent::from_mcp_value(serde_json::to_value(content)?)
        .context("failed to convert resource content")
}

fn client_elicitation_capability(support: McpClientElicitationSupport) -> ElicitationCapability {
    match support {
        McpClientElicitationSupport::Disabled => ElicitationCapability::default(),
        McpClientElicitationSupport::AuthElicitation => ElicitationCapability {
            form: Some(FormElicitationCapability::default()),
            url: Some(UrlElicitationCapability::default()),
        },
    }
}

impl Drop for McpConnectionManager {
    fn drop(&mut self) {
        self.startup_cancellation_token.cancel();
        self.servers.clear();
    }
}

async fn emit_update(
    submit_id: &str,
    tx_event: &Sender<Event>,
    update: McpStartupUpdateEvent,
) -> Result<(), async_channel::SendError<Event>> {
    tx_event
        .send(Event {
            id: submit_id.to_string(),
            msg: EventMsg::McpStartupUpdate(update),
        })
        .await
}

fn mcp_init_error_display(
    server_name: &str,
    entry: Option<&McpAuthStatusEntry>,
    err: &StartupOutcomeError,
) -> String {
    if let Some(McpServerTransportConfig::StreamableHttp {
        url,
        bearer_token_env_var,
        http_headers,
        ..
    }) = entry.and_then(|entry| entry.config.as_ref().map(|config| &config.transport))
        && url == "https://api.githubcopilot.com/mcp/"
        && bearer_token_env_var.is_none()
        && http_headers.as_ref().map(HashMap::is_empty).unwrap_or(true)
    {
        format!(
            "GitHub MCP does not support OAuth. Log in by adding a personal access token (https://github.com/settings/personal-access-tokens) to your environment and config.toml:\n[mcp_servers.{server_name}]\nbearer_token_env_var = CODEX_GITHUB_PERSONAL_ACCESS_TOKEN"
        )
    } else if is_mcp_client_auth_required_error(err) {
        format!(
            "The {server_name} MCP server is not logged in. Run `codex mcp login {server_name}`."
        )
    } else if is_mcp_client_startup_timeout_error(err) {
        let startup_timeout_secs = match entry {
            Some(entry) => match entry
                .config
                .as_ref()
                .and_then(|config| config.startup_timeout_sec)
            {
                Some(timeout) => timeout,
                None => DEFAULT_STARTUP_TIMEOUT,
            },
            None => DEFAULT_STARTUP_TIMEOUT,
        }
        .as_secs();
        format!(
            "MCP client for `{server_name}` timed out after {startup_timeout_secs} seconds. Add or adjust `startup_timeout_sec` in your config.toml:\n[mcp_servers.{server_name}]\nstartup_timeout_sec = XX"
        )
    } else {
        format!("MCP client for `{server_name}` failed to start: {err:#}")
    }
}

fn startup_outcome_error_message(error: StartupOutcomeError) -> String {
    match error {
        StartupOutcomeError::Cancelled => "MCP startup cancelled".to_string(),
        StartupOutcomeError::Failed { error } => error,
    }
}

fn is_mcp_client_auth_required_error(error: &StartupOutcomeError) -> bool {
    match error {
        StartupOutcomeError::Failed { error } => error.contains("Auth required"),
        _ => false,
    }
}

fn is_mcp_client_startup_timeout_error(error: &StartupOutcomeError) -> bool {
    match error {
        StartupOutcomeError::Failed { error } => {
            error.contains("request timed out")
                || error.contains("timed out handshaking with MCP server")
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "connection_manager_tests.rs"]
mod tests;
