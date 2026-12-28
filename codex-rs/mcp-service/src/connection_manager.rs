//! Aggregates MCP server connections for Codex.
//!
//! [`McpConnectionManager`] owns the set of running async RMCP clients keyed by
//! MCP server name. It coordinates startup status events, keeps server origin
//! metadata, aggregates tools/resources/templates across servers, routes tool
//! calls to the right client, and exposes the public manager API used by
//! `codex-core`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use crate::McpAuthStatusEntry;
use crate::elicitation::ElicitationRequestManager;
use crate::rmcp_client::AsyncManagedClient;
use crate::rmcp_client::DEFAULT_STARTUP_TIMEOUT;
use crate::rmcp_client::ManagedClient;
use crate::rmcp_client::McpServerLaunchSpec;
use crate::rmcp_client::StartupOutcomeError;
use crate::server::McpServerMetadata;
use crate::tools::normalize_tools_for_model;
use anyhow::Context;
use anyhow::Result;

/// How many in-place relaunches an entry may spend on auth-required startup
/// failures within one recovery episode. Kept at one: an in-place relaunch
/// cannot fix a stale static credential (that needs a manager rebuild after
/// re-login), so more than one only multiplies the failure without helping.
/// The budget is refilled only by an explicit re-auth signal, never by
/// `catalog()` cadence.
const AUTH_RECOVERY_RELAUNCH_BUDGET: u32 = 1;
/// Hard cap on paginated `resources/list` / `resources/templates/list` rounds.
///
/// A misbehaving server that keeps returning a fresh cursor would otherwise
/// loop forever and grow the collected list without bound. Hitting the cap is
/// reported as an error for that server rather than silently truncating.
const MAX_RESOURCE_LIST_PAGES: usize = 1000;
/// Upper bound on waiting for every MCP client to acknowledge shutdown.
///
/// Shutdown cancels each child first, so a child that never answers (a wedged
/// handshake or a stuck stdio server) must not hold the caller open. Callers
/// also wrap the whole manager shutdown in a budget; this inner bound keeps the
/// manager itself from serializing one stalled child ahead of the others.
const MCP_CLIENT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
use anyhow::anyhow;
use async_channel::Sender;
use config_types::Constrained;
use config_types::McpServerTransportConfig;
use config_types::OAuthCredentialsStoreMode;
use mcp_service_api::McpChildShutdownReason;
use mcp_service_api::McpConnectionRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpConnectionRuntimeStart;
use mcp_service_api::McpConnectionRuntimeStartRequest;
use mcp_service_api::McpIdleReleasePolicy;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_service_api::McpRuntimeFuture;
use mcp_service_api::McpToolRuntime;
use mcp_types::EffectiveMcpServer;
use mcp_types::ElicitationResponse;
use mcp_types::ElicitationReviewerHandle;
use mcp_types::McpClientElicitationSupport;
use mcp_types::ToolInfo;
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
use tracing::debug;
use tracing::instrument;
use tracing::warn;

/// A thin wrapper around a set of running [`RmcpClient`] instances.
pub struct McpConnectionManager {
    servers: HashMap<String, ServerEntry>,
    server_metadata: HashMap<String, McpServerMetadata>,
    /// One-shot gate for the first launch of every configured server.
    ///
    /// Construction only records what to launch. Nothing forks until a caller
    /// that actually needs MCP (tool/resource listing, a real request, a
    /// required-server wait) drives this gate, so loading a thread for a pure
    /// read does not start a child per configured server.
    ///
    /// This is an async lock around the whole first launch, not a `OnceCell`.
    /// Two properties matter:
    ///
    /// - A first launch can be cancelled mid-flight (turn assembly races the
    ///   caller's `or_cancel`). Dropping the guard leaves the state
    ///   `NotStarted`, so the next caller really launches instead of
    ///   short-circuiting on a stale "already tried" flag.
    /// - A concurrent caller waits for the in-flight launch instead of
    ///   returning early with an empty catalog.
    startup: Arc<tokio::sync::Mutex<StartupState>>,
    /// Inputs the first launch needs. `None` for managers built by
    /// `new_uninitialized`, which never launch anything on their own.
    startup_plan: Arc<std::sync::Mutex<Option<McpStartupPlan>>>,
    /// Last time each server was actually used for a tool/resource request.
    ///
    /// Distinct from "is the thread loaded": this is the signal an idle
    /// release policy needs, and it is diagnostics-only until that policy
    /// exists. Missing entries mean "never used since startup".
    last_used_at: Arc<std::sync::Mutex<HashMap<String, Instant>>>,
    /// Manager start, used as the "not used yet" baseline for idle time.
    started_at: Instant,
    /// Last `mcp_child_idle` state emitted per server.
    ///
    /// The idle snapshot is a transition log, not a sampler: a server is only
    /// re-reported when the idle clock enters or leaves the release window, so
    /// a steady idle fleet stays silent instead of writing one line per server
    /// per scan. A child's first sighting and its `ready` flip are silent too;
    /// `mcp_child_lifecycle`/`mcp_child_ready` already record those.
    last_idle_sample: Arc<std::sync::Mutex<HashMap<String, IdleSampleState>>>,
    elicitation_requests: ElicitationRequestManager,
    startup_cancellation_token: CancellationToken,
    closed: Arc<AtomicBool>,
    /// Whether dropping this instance owns the shared server state.
    ///
    /// Snapshots share the manager's state but must not cancel it when they
    /// are dropped; only the original manager tears down children.
    owns_state: bool,
    /// Owning thread, recorded once at construction so the lifecycle events for
    /// both `start` and `shutdown` carry the same identity. Diagnostics only.
    thread_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupState {
    NotStarted,
    Done,
}

/// Whether a child has entered the idle-release window, as of the last sample.
///
/// This is the only fact `mcp_child_idle` reports. `ready` is deliberately not
/// tracked: `mcp_child_ready` already records the false->true transition once
/// per child, so logging it here too double-counted the same fact once per
/// server per new thread.
///
/// The value starts as `None` because turn assembly samples without a release
/// policy. The first policy-bearing sample only *establishes* the baseline
/// (`None -> Some(_)`); that is not a transition either.
///
/// `Some(true)` uses the same `min(idle, child_age)` clamp as the release
/// decision, so it means "the next scan would release it", not "it was
/// released this scan": an in-flight request still postpones the release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IdleSampleState {
    past_threshold: Option<bool>,
}

impl IdleSampleState {
    /// Whether moving from `self` to `next` is a transition worth logging.
    ///
    /// Only a change between two known verdicts is news. `None -> Some(_)` is
    /// baseline establishment and stays silent.
    fn is_transition_to(self, next: Self) -> bool {
        match (self.past_threshold, next.past_threshold) {
            (Some(previous), Some(next)) => previous != next,
            // `None -> Some(_)` is baseline establishment, not news.
            (None, Some(_)) => false,
            // `Some(_) -> None` is unreachable: `emit_idle_samples` refills a
            // missing verdict from the recorded state, so a known value never
            // regresses to unknown. Treat it as "changed" only to stay safe if
            // that refill is ever removed.
            (Some(_), None) => true,
            (None, None) => false,
        }
    }
}

/// Everything the deferred first launch needs that is not already on the
/// entries themselves.
#[derive(Clone)]
struct McpStartupPlan {
    tx_event: Sender<Event>,
    submit_id: String,
    auth_entries: HashMap<String, McpAuthStatusEntry>,
}

/// One configured MCP server, which may or may not have a live child.
#[derive(Clone)]
pub(crate) struct ServerEntry {
    /// Name and owning thread, kept so a restart can record the same
    /// lifecycle event shape as the first launch. Diagnostics only.
    server_name: String,
    thread_id: Option<String>,
    /// Startup seam, retained so a released child can be restarted through the
    /// exact path used at session startup.
    starter: Arc<dyn ServerStarter>,
    /// Live client and last known tool catalog.
    ///
    /// The catalog is kept across a release so turn assembly still sees the
    /// full tool set; dropping it would make the model lose tools until the
    /// next real request, and would also force an immediate reconnect.
    state: Arc<tokio::sync::Mutex<ServerState>>,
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

    /// The persisted tool catalog for this server, if it has one.
    ///
    /// A turn's tool directory can be assembled from this snapshot without
    /// forking the child; only a server with no snapshot must be launched to
    /// learn its tools. Default `None` keeps test starters and uncached servers
    /// on the existing launch path.
    fn cached_catalog(&self) -> Option<Arc<Vec<ToolInfo>>> {
        None
    }
}

impl ServerStarter for McpServerLaunchSpec {
    fn start(&self, cancel_token: CancellationToken) -> AsyncManagedClient {
        McpServerLaunchSpec::start(self, cancel_token)
    }

    fn cached_catalog(&self) -> Option<Arc<Vec<ToolInfo>>> {
        let cache = self.tools_cache.as_ref()?;
        let tools = cache.startup_snapshot()?;
        // Mirror `AsyncManagedClient::new`: the seeded snapshot is filtered by
        // the server's configured tool filter, so a snapshot-served turn must
        // apply the same `enabled_tools`/`disabled_tools` selection the live
        // path would. Without this, a skipped server could expose tools the
        // config disabled.
        let filter = self
            .server
            .configured_config()
            .map(crate::tools::ToolFilter::from_config)
            .unwrap_or_default();
        Some(crate::tools::filter_tools_shared(tools, &filter))
    }
}

struct ServerState {
    client: Option<AsyncManagedClient>,
    catalog: Option<Arc<Vec<ToolInfo>>>,
    /// When the current child was (re)started.
    ///
    /// A restart triggered by a non-request path (resource listing, connector
    /// probe) does not record a "use", so without this the child's idle clock
    /// would fall back to manager start and the very next scan could release a
    /// child that was just started. Release clamps idle by this age.
    spawned_at: Instant,
    /// Set once the current child's launch has been logged as failed.
    ///
    /// A failed launch is observed from two places that share the same child:
    /// the detached startup task in `launch_all_servers` and every later
    /// `ensure_client` caller (which re-awaits the same dead client). The flag
    /// is shared via `Arc` so exactly one of them logs the failure, and is
    /// replaced with a fresh flag on each new start so a retry that fails again
    /// is still reported.
    failure_logged: Arc<std::sync::atomic::AtomicBool>,
    /// Remaining in-place auth-recovery relaunches for this *recovery episode*.
    ///
    /// An auth-required startup failure is recoverable, but the codex_apps
    /// credential is a static snapshot taken when the connection manager was
    /// built, so an in-place relaunch keeps failing until a real re-login
    /// rebuilds the manager with fresh auth. Allowing a relaunch on every
    /// `catalog()` call (which runs on every turn and tool refresh) turns that
    /// into a restart storm. This budget is consumed at most once per manager
    /// instance: after the single relaunch the failed child is left cached
    /// (visible, not retried). It is refilled only when a re-login rebuilds the
    /// manager (which constructs fresh entries), never by `catalog()` cadence.
    auth_recovery_remaining: u32,
}

impl ServerState {
    /// Record that a fresh child was launched.
    ///
    /// The single place that installs a new client, so the client, its age, and
    /// the failure-dedupe flag can never drift: a new launch always starts with
    /// `failure_logged == false`, even if the previous child's launch failed.
    fn record_launch(&mut self, client: AsyncManagedClient) {
        self.client = Some(client);
        self.spawned_at = Instant::now();
        self.failure_logged = Arc::new(std::sync::atomic::AtomicBool::new(false));
    }
}

impl ServerEntry {
    #[cfg(test)]
    fn new(
        starter: Arc<dyn ServerStarter>,
        client: AsyncManagedClient,
        cancel_root: CancellationToken,
    ) -> Self {
        Self::new_named("test-server", None, starter, client, cancel_root)
    }

    #[cfg(test)]
    fn new_named(
        server_name: impl Into<String>,
        thread_id: Option<String>,
        starter: Arc<dyn ServerStarter>,
        client: AsyncManagedClient,
        cancel_root: CancellationToken,
    ) -> Self {
        Self {
            server_name: server_name.into(),
            thread_id,
            starter,
            state: Arc::new(tokio::sync::Mutex::new(ServerState {
                client: Some(client),
                catalog: None,
                spawned_at: Instant::now(),
                failure_logged: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                auth_recovery_remaining: AUTH_RECOVERY_RELAUNCH_BUDGET,
            })),
            in_flight: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            restart: Arc::new(tokio::sync::Mutex::new(())),
            cancel_root,
        }
    }

    /// Build an entry that has a starter but no child yet.
    ///
    /// The child is launched on first use through [`ServerEntry::ensure_client`]
    /// (or by the manager's one-shot startup), so configuration alone does not
    /// fork a process.
    fn from_spec_unstarted(spec: McpServerLaunchSpec, cancel_root: CancellationToken) -> Self {
        let server_name = spec.server_name.clone();
        let thread_id = spec.thread_id.clone();
        Self::unstarted(server_name, thread_id, Arc::new(spec), cancel_root)
    }

    /// The single "configured but not launched" shape.
    ///
    /// Both the production path ([`ServerEntry::from_spec_unstarted`]) and the
    /// test-only [`McpConnectionManager::insert_unstarted`] build through this,
    /// so a test that asserts "construction forks nothing" exercises the same
    /// state the real manager installs.
    fn unstarted(
        server_name: String,
        thread_id: Option<String>,
        starter: Arc<dyn ServerStarter>,
        cancel_root: CancellationToken,
    ) -> Self {
        Self {
            server_name,
            thread_id,
            starter,
            state: Arc::new(tokio::sync::Mutex::new(ServerState {
                client: None,
                catalog: None,
                spawned_at: Instant::now(),
                failure_logged: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                auth_recovery_remaining: AUTH_RECOVERY_RELAUNCH_BUDGET,
            })),
            in_flight: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            restart: Arc::new(tokio::sync::Mutex::new(())),
            cancel_root,
        }
    }

    fn live_client(&self) -> Option<AsyncManagedClient> {
        // Non-blocking peek: only used for diagnostics (pid/RSS), where a
        // momentary `None` during a restart is acceptable.
        self.state
            .try_lock()
            .ok()
            .and_then(|state| state.client.clone())
    }

    /// Whether this server's child exists and is still handshaking.
    ///
    /// Non-blocking peek used only to classify a `None` catalog in turn
    /// assembly: a child that is merely still starting (deferred after the
    /// tool-assembly grace) is not a failure and must not be logged as one. A
    /// momentary lock conflict reports `false`, which just keeps the stricter
    /// failure wording.
    fn is_starting(&self) -> bool {
        self.live_client()
            .is_some_and(|client| !client.startup_completed() && client.startup_error().is_none())
    }

    /// `initialize` instructions from an already-settled child, if any.
    ///
    /// Never awaits startup: a child that is still initializing (or was served
    /// from a persisted catalog without being forked) simply reports `None`, so
    /// this cannot pull MCP startup onto a caller's critical path.
    fn ready_server_instructions(&self) -> Option<String> {
        self.live_client()
            .and_then(|client| client.ready_server_instructions())
    }

    /// How long the current child has existed, or `None` if there is none.
    ///
    /// Diagnostics-only twin of the clamp in [`ServerEntry::release_if_idle`]:
    /// a just-restarted child cannot have been idle longer than it has
    /// existed. `try_lock` keeps this callable from a synchronous sampler; a
    /// momentary lock conflict reports `None` and simply skips this sample.
    fn child_age(&self) -> Option<Duration> {
        self.state
            .try_lock()
            .ok()
            .filter(|state| state.client.is_some())
            .map(|state| state.spawned_at.elapsed())
    }

    /// Start this server's child if it has not been started yet, without
    /// awaiting readiness.
    ///
    /// Mirrors the per-entry setup in `launch_all_servers` for one server. The
    /// synchronous cost here is parsing this server's on-disk catalog snapshot
    /// (inside `starter.start`), which is why callers that need one server
    /// should prefer this over `ensure_started` (which pays it for every
    /// server). Idempotent: an already-started entry is left untouched.
    ///
    /// The `restart` guard is intentionally held across the `state` lock so
    /// concurrent callers serialize on a single startup (see the field docs on
    /// `restart`); releasing it between the two locks would allow a double start.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "restart guard must serialize the full startup, so it is held across the state lock"
    )]
    async fn start_client_if_needed(&self, manager_closed: &AtomicBool) {
        let _restart = self.restart.lock().await;
        let mut state = self.state.lock().await;
        if manager_closed.load(Ordering::Acquire)
            || self.cancel_root.is_cancelled()
            || state.client.is_some()
        {
            return;
        }
        emit_mcp_child_lifecycle(
            McpChildLifecycleAction::Start,
            &self.server_name,
            self.thread_id.as_deref(),
            McpChildLifecycleReason::Start(McpChildStartReason::Initial),
        );
        let client = self.starter.start(self.fresh_launch_token());
        state.record_launch(client);
    }

    /// Current tool catalog, from the live client if it has started, else the
    /// catalog captured at the last release.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the restart guard must serialize the auth-recovery relaunch, so it is held across the state lock"
    )]
    async fn catalog(&self) -> Option<Arc<Vec<ToolInfo>>> {
        // A child that failed at startup with `Auth required` is recoverable,
        // but only by a real re-login that rebuilds the connection manager with
        // fresh credentials — an in-place relaunch reuses the same static auth
        // snapshot and keeps failing. `catalog()` runs on every turn and tool
        // refresh, so relaunching on every call is a restart storm. Instead,
        // spend a one-shot per-manager budget: the first call after an auth
        // failure relaunches once; after that the failed child stays cached
        // (visible, not retried) until a re-login rebuilds the manager. This is
        // bounded by construction, not by how often `catalog()` is called.
        // Non-auth failures are untouched.
        {
            let _restart = self.restart.lock().await;
            let mut state = self.state.lock().await;
            if self.cancel_root.is_cancelled() {
                return state.catalog.clone();
            }
            let auth_failed = state.client.as_ref().is_some_and(|client| {
                client.startup_failed.load(std::sync::atomic::Ordering::Acquire)
                    && client
                        .startup_error()
                        .is_some_and(|error| is_mcp_client_auth_required_error(&error))
            });
            if auth_failed && state.auth_recovery_remaining > 0 {
                state.auth_recovery_remaining -= 1;
                emit_mcp_child_lifecycle(
                    McpChildLifecycleAction::Start,
                    &self.server_name,
                    self.thread_id.as_deref(),
                    McpChildLifecycleReason::Start(McpChildStartReason::Restart),
                );
                let client = self.starter.start(self.fresh_launch_token());
                state.record_launch(client);
            }
        }
        // Read the handle under the lock, but never await startup while
        // holding it: turn assembly calls this on every turn, and a child that
        // is still initializing can take seconds. Holding the lock here would
        // stall `ensure_client`/`release_if_idle` for the same server.
        let (client, cached) = {
            let state = self.state.lock().await;
            (state.client.clone(), state.catalog.clone())
        };
        match client {
            Some(client) => client.listed_tools_shared().await.or(cached),
            None => cached,
        }
    }

    /// Return a usable client, restarting a released child on demand.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "restart guard must serialize the full startup, so it is held across the state lock"
    )]
    async fn ensure_client(&self) -> Result<ManagedClient, StartupOutcomeError> {
        let _restart = self.restart.lock().await;
        let (client, failure_logged) = {
            let mut state = self.state.lock().await;
            if self.cancel_root.is_cancelled() {
                return Err(StartupOutcomeError::Cancelled);
            }
            match state.client.clone() {
                Some(client) => (client, Arc::clone(&state.failure_logged)),
                None => {
                    emit_mcp_child_lifecycle(
                        McpChildLifecycleAction::Start,
                        &self.server_name,
                        self.thread_id.as_deref(),
                        McpChildLifecycleReason::Start(McpChildStartReason::Restart),
                    );
                    let client = self.starter.start(self.fresh_launch_token());
                    state.record_launch(client.clone());
                    (client, Arc::clone(&state.failure_logged))
                }
            }
        };
        match client.client().await {
            Ok(managed_client) => Ok(managed_client),
            Err(error) => {
                // An auth-required failure is recoverable only by a re-login
                // that rebuilds the manager with fresh credentials; an in-place
                // relaunch reuses the same static auth snapshot. Drop the
                // failed child so a relaunch can happen, but only within the
                // one-shot per-manager budget — otherwise every `ensure_client`
                // caller would relaunch forever. Once the budget is spent the
                // failed child stays cached (visible, not retried) until a
                // re-login rebuilds the manager with fresh entries.
                if is_mcp_client_auth_required_error(&error) {
                    let mut state = self.state.lock().await;
                    // Only clear the child this call observed: a concurrent
                    // restart may already have installed a fresh one.
                    if state
                        .client
                        .as_ref()
                        .is_some_and(|current| current.startup_failed.load(std::sync::atomic::Ordering::Acquire))
                        && state.auth_recovery_remaining > 0
                    {
                        state.auth_recovery_remaining -= 1;
                        state.client = None;
                    }
                }
                // A launch that never became ready is otherwise invisible: the
                // caller only sees an error it may swallow. Log it once with
                // the server name and cause. The shared flag dedupes against the
                // startup task and concurrent callers awaiting the same child.
                // A cancelled launch is teardown, not a failure, so it is not
                // logged as one (matching `launch_all_servers`, which reports
                // cancellation as its own status).
                if matches!(error, StartupOutcomeError::Failed { .. })
                    && !failure_logged.swap(true, std::sync::atomic::Ordering::AcqRel)
                {
                    let error_summary = bounded_lifecycle_error(&error.to_string());
                    emit_mcp_child_lifecycle(
                        McpChildLifecycleAction::Failed,
                        &self.server_name,
                        self.thread_id.as_deref(),
                        McpChildLifecycleReason::Failed(error_summary),
                    );
                }
                Err(error)
            }
        }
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
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "restart guard must serialize taking the client against concurrent startup, so it is held across the state lock (but not across catalog refresh or shutdown)"
    )]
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
        // Hold the restart guard only long enough to take the client out of
        // state, so a concurrent `ensure_client` cannot observe the old child
        // and also cannot be blocked behind a slow catalog refresh or shutdown.
        let client = {
            let _restart = self.restart.lock().await;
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
        // Capture the catalog after releasing the restart lock so a slow
        // listing cannot block a concurrent `ensure_client` for this server.
        // Only do it for a child that already finished startup: otherwise
        // `listed_tools` would wait on `initialize` for up to the startup
        // timeout. A server idle past the threshold is essentially always
        // ready, so skipping the refresh just keeps the previous catalog.
        let catalog = if client.startup_completed() {
            client.listed_tools_shared().await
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
                client_elicitation_support,
                elicitation_reviewer,
                mcp_input_sink,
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
                client_elicitation_support,
                elicitation_reviewer,
                mcp_input_sink,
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
    #[cfg(test)]
    fn new_uninitialized(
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
            startup: Arc::new(tokio::sync::Mutex::new(StartupState::NotStarted)),
            startup_plan: Arc::new(std::sync::Mutex::new(None)),
            last_used_at: Arc::new(std::sync::Mutex::new(HashMap::new())),
            started_at: Instant::now(),
            last_idle_sample: Arc::new(std::sync::Mutex::new(HashMap::new())),
            elicitation_requests: ElicitationRequestManager::new(
                approval_policy.value(),
                permission_profile.clone(),
                /*reviewer*/ None,
            ),
            startup_cancellation_token: CancellationToken::new(),
            closed: Arc::new(AtomicBool::new(false)),
            owns_state: true,
            thread_id: None,
        }
    }

    pub fn has_servers(&self) -> bool {
        !self.closed.load(Ordering::Acquire) && !self.servers.is_empty()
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
        let server_name = server.into();
        self.servers.insert(
            server_name.clone(),
            ServerEntry::new_named(server_name, None, starter, client, CancellationToken::new()),
        );
    }

    /// Test-only: install an entry that has a starter but no child, mirroring
    /// what `new` builds before the first launch.
    #[cfg(test)]
    fn insert_unstarted(&mut self, server: impl Into<String>, starter: Arc<dyn ServerStarter>) {
        let server_name = server.into();
        self.servers.insert(
            server_name.clone(),
            ServerEntry::unstarted(server_name, None, starter, CancellationToken::new()),
        );
    }

    /// Test-only: make `ensure_started` able to launch the installed entries.
    #[cfg(test)]
    fn install_startup_plan(&mut self, tx_event: Sender<Event>) {
        *self
            .startup_plan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(McpStartupPlan {
            tx_event,
            submit_id: "test-submit".to_string(),
            auth_entries: HashMap::new(),
        });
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

    fn close_shared_state(&self) {
        self.closed.store(true, Ordering::Release);
        self.startup_cancellation_token.cancel();
        for entry in self.servers.values() {
            entry.cancel_root.cancel();
        }
    }

    /// Drain all MCP clients from this manager and return a future that stops
    /// them and terminates their stdio server processes.
    ///
    /// `reason` is recorded on each shutdown event. Callers must pass the real
    /// cause: labelling a config refresh or a connector probe as a thread
    /// unload would make an idle-release measurement overstate what thread
    /// teardown actually reclaims.
    fn begin_shutdown(
        &mut self,
        reason: McpChildShutdownReason,
    ) -> impl std::future::Future<Output = ()> + Send + 'static {
        self.close_shared_state();
        // Answer every pending server elicitation with `Cancel` so an rmcp
        // request task cannot stay blocked on a responder whose UI/thread is
        // already gone. The map is cleared before any client shutdown is
        // awaited.
        self.elicitation_requests.cancel_all();
        let servers = std::mem::take(&mut self.servers);
        self.server_metadata.clear();
        // Nothing may launch after a shutdown: drop the plan so a later
        // `ensure_started` is a no-op instead of spawning an empty completion.
        *self
            .startup_plan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        let thread_id = self.thread_id.clone();
        async move {
            // Cancel every child and collect its shutdown future first so a
            // stalled child cannot serialize behind another: all clients get
            // the same deadline.
            let mut clients = Vec::new();
            for (server, entry) in servers {
                let mut state = entry.state.lock().await;
                let client = state.client.take();
                let Some(client) = client else {
                    continue;
                };
                emit_mcp_child_lifecycle(
                    McpChildLifecycleAction::Shutdown,
                    &server,
                    thread_id.as_deref(),
                    McpChildLifecycleReason::Shutdown(reason),
                );
                client.cancel_token.cancel();
                clients.push(client);
            }
            if clients.is_empty() {
                return;
            }
            let shutdown_all =
                futures::future::join_all(clients.iter().map(|client| client.shutdown()));
            let shutdown_result =
                tokio::time::timeout(MCP_CLIENT_SHUTDOWN_TIMEOUT, shutdown_all).await;
            if shutdown_result.is_err() {
                warn!(
                    "timed out waiting for {} MCP client shutdown(s) after {}ms; continuing",
                    clients.len(),
                    MCP_CLIENT_SHUTDOWN_TIMEOUT.as_millis()
                );
            }
        }
    }

    /// Stop all MCP clients owned by this manager and terminate stdio server processes.
    pub async fn shutdown(&mut self, reason: McpChildShutdownReason) {
        self.begin_shutdown(reason).await;
    }

    pub fn server_origin(&self, server_name: &str) -> Option<&str> {
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        self.server_metadata
            .get(server_name)
            .and_then(|metadata| metadata.origin.as_ref())
            .map(super::server::McpServerOrigin::as_str)
    }

    pub fn server_pollutes_memory(&self, server_name: &str) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        self.server_metadata
            .get(server_name)
            .is_none_or(|metadata| metadata.pollutes_memory)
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
    fn idle_since_last_use(&self) -> HashMap<String, Duration> {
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
    ///
    /// Emits only on a state change (see [`IdleSampleState`]); a fleet that is
    /// simply sitting idle writes nothing.
    fn emit_idle_snapshot(&self) {
        if !model_service::ProviderPhase::enabled() {
            return;
        }
        self.emit_idle_samples(None);
    }

    /// Emit an `mcp_child_idle` line only when a live child crosses the idle
    /// release window.
    ///
    /// RSS is only sampled for children that finished startup; a freshly
    /// `exec`ed child sits at a few hundred KB, which is not the steady-state
    /// footprint an idle-release decision should be argued from.
    ///
    /// The comparison is against the last recorded state, not a timer, so a
    /// steady fleet writes nothing no matter how often this is called. The
    /// only transitions worth a line are the idle clock entering or leaving
    /// the release window (computable only when `policy` is supplied). Starts,
    /// readiness, and releases are already covered by
    /// `mcp_child_lifecycle`/`mcp_child_ready`, so neither a child's first
    /// sighting nor a `ready` flip is logged here.
    fn emit_idle_samples(&self, policy: Option<&McpIdleReleasePolicy>) {
        let idle = self.idle_since_last_use();
        let mut last = match self.last_idle_sample.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut current = HashMap::with_capacity(idle.len());
        for (server, idle) in idle {
            let Some(entry) = self.servers.get(&server) else {
                continue;
            };
            let client = entry.live_client();
            // A released/never-started server has no child to describe; drop
            // its remembered state so a restart is treated as a fresh child.
            let Some(client) = client else {
                continue;
            };
            let ready = client.startup_completed();
            let pid = client.child_pid();
            // Mirror `release_if_idle` exactly: a child cannot have been idle
            // longer than it has existed, so the release window opens at
            // `min(idle, child_age) >= threshold`. Using raw `idle` here would
            // report "past threshold" for a freshly restarted child that the
            // release path deliberately keeps alive.
            //
            // When this caller has no policy (turn assembly), or the child
            // age cannot be read without blocking, carry the last known
            // verdict so mixing call sites does not make `past_threshold` flap.
            let past_threshold = policy
                .and_then(|policy| {
                    entry.child_age().map(|child_age| {
                        let threshold = policy.threshold_for(&server);
                        !threshold.is_zero() && idle.min(child_age) >= threshold
                    })
                })
                .or_else(|| last.get(&server).and_then(|state| state.past_threshold));
            let state = IdleSampleState {
                past_threshold,
            };
            let changed = last
                .get(&server)
                .copied()
                .is_some_and(|previous| previous.is_transition_to(state));
            if changed {
                let rss_bytes = if ready {
                    pid.and_then(crate::runtime::process_rss_bytes)
                } else {
                    None
                };
                // Idle sampling is opt-in diagnostics, not a failure, so it is
                // INFO under the `app_server.performance` target.
                tracing::info!(
                    target: "app_server.performance",
                    event = "mcp_child_idle",
                    server,
                    thread_id = self.thread_id.as_deref(),
                    pid = pid.map(i64::from),
                    ready,
                    past_threshold = state.past_threshold,
                    rss_bytes = rss_bytes.map(|bytes| bytes as i64),
                    idle_ms = idle.as_secs_f64() * 1000.0,
                    "mcp child idle"
                );
            }
            current.insert(server, state);
        }
        // Dropping servers that disappeared (shutdown) also clears their
        // remembered state, so a later restart reports as a fresh sighting.
        *last = current;
    }

    /// Release every MCP child that has been idle past its threshold.
    ///
    /// Cheap by construction: it only compares in-memory `last_used_at`
    /// against `Instant::now()` and reads RSS only when it emits. It also emits
    /// this scan's `mcp_child_idle` transitions, so a single periodic scan
    /// covers both the release decision and the state changes that
    /// turn-assembly sampling can never see.
    ///
    /// Returns the servers that were released.
    pub async fn release_idle_servers(&self, policy: &McpIdleReleasePolicy) -> Vec<String> {
        if model_service::ProviderPhase::enabled() {
            self.emit_idle_samples(Some(policy));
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
                McpChildLifecycleReason::Shutdown(McpChildShutdownReason::IdleRelease),
            );
            released.push(server);
        }
        if !released.is_empty() {
            {
                // A released child's idle clock is meaningless until it
                // restarts; drop the timestamp so the next scan does not
                // re-report it. Scoped so this lock is released before the
                // idle-sample lock below is taken.
                let mut last_used = match self.last_used_at.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                for server in &released {
                    last_used.remove(server);
                }
            }
            // Drop the remembered idle sample too, so the restarted child
            // re-baselines silently instead of reporting a `true -> false`
            // flip that never happened.
            let mut last_sample = match self.last_idle_sample.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            for server in &released {
                last_sample.remove(server);
            }
        }
        released
    }

    pub fn set_approval_policy(&self, approval_policy: &Constrained<AskForApproval>) {
        self.elicitation_requests
            .set_approval_policy(approval_policy.value());
    }

    pub fn set_permission_profile(&self, permission_profile: PermissionProfile) {
        self.elicitation_requests
            .set_permission_profile(permission_profile);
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
        client_elicitation_support: McpClientElicitationSupport,
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
        mcp_input_sink: Option<mcp_types::McpInputSinkHandle>,
    ) -> (Self, CancellationToken) {
        let cancel_token = CancellationToken::new();
        let mut servers = HashMap::new();
        let mut server_metadata = HashMap::new();
        let elicitation_requests = ElicitationRequestManager::new(
            approval_policy.value(),
            initial_permission_profile,
            elicitation_reviewer,
        );
        let client_elicitation_capability =
            client_elicitation_capability(client_elicitation_support);
        let mcp_servers = mcp_servers.clone();
        for (server_name, server) in mcp_servers
            .into_iter()
            .filter(|(_, server)| server.enabled())
        {
            server_metadata.insert(server_name.clone(), McpServerMetadata::from(&server));
            let cancel_token = cancel_token.child_token();
            // Only servers with a proven-static, expensive catalog opt in. The
            // key is derived from version/content facts, never from a clock.
            let tools_cache = server.configured_config().and_then(|config| {
                crate::mcp_server_tools_cache::cached_server_tools(
                    &codex_home,
                    &server_name,
                    &config.transport,
                )
            });
            let spec = McpServerLaunchSpec {
                server_name: server_name.clone(),
                server,
                store_mode,
                elicitation_requests: elicitation_requests.clone(),
                tools_cache,
                runtime_environment: runtime_environment.clone(),
                client_elicitation_capability: client_elicitation_capability.clone(),
                thread_id: thread_id.clone(),
                tx_event: tx_event.clone(),
                mcp_input_sink: mcp_input_sink.clone(),
            };
            servers.insert(
                server_name,
                ServerEntry::from_spec_unstarted(spec, cancel_token),
            );
        }
        let manager = Self {
            servers,
            server_metadata,
            startup: Arc::new(tokio::sync::Mutex::new(StartupState::NotStarted)),
            startup_plan: Arc::new(std::sync::Mutex::new(Some(McpStartupPlan {
                tx_event,
                submit_id,
                auth_entries,
            }))),
            last_used_at: Arc::new(std::sync::Mutex::new(HashMap::new())),
            started_at: Instant::now(),
            last_idle_sample: Arc::new(std::sync::Mutex::new(HashMap::new())),
            elicitation_requests: elicitation_requests,
            startup_cancellation_token: cancel_token.clone(),
            closed: Arc::new(AtomicBool::new(false)),
            owns_state: true,
            thread_id,
        };
        (manager, cancel_token)
    }

    /// Launch every configured server the first time MCP is actually needed.
    ///
    /// Construction is deliberately lazy: a thread that is only read never
    /// forks a child. Every entry point that consumes MCP calls this first, so
    /// the observable startup notifications, ordering and completion event are
    /// the same as the eager path, just deferred to first use.
    ///
    /// The state is only advanced to `Done` after the launch returns, so a
    /// cancelled attempt leaves `NotStarted` behind and is retried. Waiting on
    /// the lock also means a concurrent caller observes a completed launch
    /// rather than an empty catalog. Re-entry is safe because
    /// `launch_all_servers` re-checks each entry under its restart lock, so no
    /// child is forked twice; a repeated `Starting` and a second
    /// `McpStartupComplete` are harmless because the update consumer only maps
    /// status and nothing consumes the complete event yet.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "startup guard must serialize the whole startup sequence, so it is held across nested awaits"
    )]
    async fn ensure_started(&self) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let Some(plan) = self
            .startup_plan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        else {
            return;
        };
        let mut state = self.startup.lock().await;
        if self.closed.load(Ordering::Acquire) || *state == StartupState::Done {
            return;
        }
        self.launch_all_servers(&plan).await;
        *state = StartupState::Done;
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "per-entry restart guard must serialize startup, so it is held across the state lock"
    )]
    async fn launch_all_servers(&self, plan: &McpStartupPlan) {
        let mut join_set = JoinSet::new();
        // Servers served from a persisted snapshot are not forked, but they are
        // still part of this startup round: report them as ready in the
        // completion summary so a consumer that keys off it sees a settled
        // round rather than a server that silently never finished.
        let mut snapshot_ready = Vec::new();
        for (server_name, entry) in &self.servers {
            if self.closed.load(Ordering::Acquire) {
                break;
            }
            let cancel_token = entry.cancel_root.clone();
            // A server whose catalog is persisted can serve this turn's tool
            // directory without a child. Skipping the fork here is what keeps
            // an unused, expensive server (e.g. `rea` at ~290MB RSS) off the
            // first-turn critical path; it still starts lazily on `call_tool`.
            if let Some(catalog) = entry.starter.cached_catalog() {
                {
                    let mut state = entry.state.lock().await;
                    if state.client.is_none() && state.catalog.is_none() {
                        state.catalog = Some(catalog);
                    }
                }
                // Report `Ready` even though no child was forked: `Ready` is
                // the client-visible "this server's tools are usable" state,
                // and they are — the snapshot is what the turn will send.
                // Clients settle their startup round only when every expected
                // server reports a non-`Starting` status, so staying silent
                // would hang the round (and queued input) for a cached server
                // that is deliberately not launched. The real child still
                // starts on first use.
                let _ = emit_update(
                    plan.submit_id.as_str(),
                    &plan.tx_event,
                    McpStartupUpdateEvent {
                        server: server_name.clone(),
                        status: McpStartupStatus::Ready,
                    },
                )
                .await;
                snapshot_ready.push(server_name.clone());
                continue;
            }
            let _ = emit_update(
                plan.submit_id.as_str(),
                &plan.tx_event,
                McpStartupUpdateEvent {
                    server: server_name.clone(),
                    status: McpStartupStatus::Starting,
                },
            )
            .await;
            // The root is stored on the entry and never cancelled by a single
            // shutdown; each launch (including the first) gets a child token so
            // `AsyncManagedClient::shutdown` cannot poison future restarts.
            //
            // Take the per-entry restart lock and re-check under it: a request
            // that raced this first launch may already have started the child
            // through `ensure_client`, and starting twice would leak one.
            let async_managed_client = {
                let _restart = entry.restart.lock().await;
                let mut state = entry.state.lock().await;
                if self.closed.load(Ordering::Acquire) || entry.cancel_root.is_cancelled() {
                    break;
                }
                match state.client.clone() {
                    Some(client) => (client, Arc::clone(&state.failure_logged)),
                    None => {
                        // Emit only when this really forks a child: the
                        // lifecycle stream is used to map processes to threads,
                        // so a duplicate `Start` for an entry another path
                        // already started would be misleading.
                        emit_mcp_child_lifecycle(
                            McpChildLifecycleAction::Start,
                            server_name,
                            self.thread_id.as_deref(),
                            McpChildLifecycleReason::Start(McpChildStartReason::Initial),
                        );
                        let client = entry.starter.start(cancel_token.child_token());
                        state.record_launch(client.clone());
                        (client, Arc::clone(&state.failure_logged))
                    }
                }
            };
            let tx_event = plan.tx_event.clone();
            let submit_id = plan.submit_id.clone();
            let auth_entry = plan.auth_entries.get(server_name).cloned();
            let server_name = server_name.clone();
            let thread_id = self.thread_id.clone();
            let (async_managed_client, failure_logged) = async_managed_client;
            join_set.spawn(async move {
                let mut outcome = async_managed_client.client().await;
                if cancel_token.is_cancelled() {
                    outcome = Err(StartupOutcomeError::Cancelled);
                }
                let status = match &outcome {
                    Ok(_) => McpStartupStatus::Ready,
                    Err(StartupOutcomeError::Cancelled) => McpStartupStatus::Cancelled,
                    Err(error) => {
                        // Log the launch failure once, with the server name and
                        // the raw cause, so the log explains why the server is
                        // missing instead of only that it never became ready.
                        // The shared flag makes the startup task and any
                        // concurrent `ensure_client` log it exactly once.
                        if !failure_logged.swap(true, std::sync::atomic::Ordering::AcqRel) {
                            let error_summary = bounded_lifecycle_error(&error.to_string());
                            emit_mcp_child_lifecycle(
                                McpChildLifecycleAction::Failed,
                                server_name.as_str(),
                                thread_id.as_deref(),
                                McpChildLifecycleReason::Failed(error_summary),
                            );
                        }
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
        let tx_event = plan.tx_event.clone();
        let startup_submit_id = plan.submit_id.clone();
        tokio::spawn(async move {
            let outcomes = join_set.join_all().await;
            let mut summary = McpStartupCompleteEvent::default();
            summary.ready.extend(snapshot_ready);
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
        self.ensure_started().await;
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
        self.ensure_started().await;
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
        if self.closed.load(Ordering::Acquire) {
            return Vec::new();
        }
        self.ensure_started().await;
        if self.closed.load(Ordering::Acquire) {
            return Vec::new();
        }
        // Turn assembly already walks every client; piggyback the diagnostics
        // snapshot here instead of adding a second polling task. Gated by the
        // opt-in marker, so a normal install only pays one atomic load.
        self.emit_idle_snapshot();
        // Gather every server's catalog concurrently. A cold server without a
        // persisted snapshot waits only a short grace (see
        // `listed_tools_shared`) before falling back to its snapshot, so
        // awaiting sequentially would stack that grace once per slow server.
        // Concurrent gathering bounds the whole directory to a single grace no
        // matter how many servers are still starting, which is what keeps the
        // first model request prompt. Results are collected in iteration order
        // to keep this equivalent to the previous sequential walk.
        let entries: Vec<(&String, &ServerEntry)> = self.servers.iter().collect();
        let catalogs =
            futures::future::join_all(entries.iter().map(|(_, entry)| entry.catalog())).await;
        let mut tools = Vec::new();
        for ((server_name, entry), catalog) in entries.into_iter().zip(catalogs) {
            let Some(server_tools) = catalog else {
                // A `None` here is either a child that is still handshaking
                // (deferred after the tool-assembly grace, not a failure) or one
                // that genuinely failed to start / was released. This is the
                // model's tool directory, so a real failure must be loud; a
                // deferred slow server is expected on a cold first turn and is
                // only logged at debug to avoid a misleading WARN every turn.
                if entry.is_starting() {
                    debug!(
                        server = server_name.as_str(),
                        "MCP server is still starting; its tools are deferred from this turn"
                    );
                } else {
                    warn!(
                        server = server_name.as_str(),
                        "MCP server exposed no tool catalog; its tools are missing from this turn"
                    );
                }
                continue;
            };
            tools.extend(
                server_tools
                    .iter()
                    .cloned()
                    .map(|tool| self.with_server_metadata(tool)),
            );
        }
        normalize_tools_for_model(tools)
    }

    /// List and normalize the tools of a single server.
    ///
    /// The apps/connectors initial-context section only consumes the
    /// `codex_apps` catalog, but the generic `list_all_tools` deep-clones every
    /// server's catalog (including the ~10MB `rea` schema) before that section
    /// filters it back down to one server. On the new-thread cold path that
    /// clone dominated `initial_context_build`. This variant clones only the
    /// requested server. The apps section reads only connector metadata
    /// (`connector_id`, `connector_name`, `namespace_description`),
    /// never `callable_name` or `callable_namespace`,
    /// so the rendered section is unchanged. The returned tools are not
    /// necessarily byte-identical to the filtered `list_all_tools` subset:
    /// `normalize_tools_for_model` hashes names that collide across servers, so
    /// the full listing may rename a tool that this single-server listing
    /// leaves unrenamed.
    pub async fn list_tools_for_server(&self, server_name: &str) -> Vec<ToolInfo> {
        let Some(entry) = self.servers.get(server_name) else {
            return Vec::new();
        };
        if self.closed.load(Ordering::Acquire) {
            return Vec::new();
        }
        // Start only this server instead of `ensure_started()`, which launches
        // every server and synchronously parses each one's on-disk catalog
        // (the ~10MB `rea` schema costs ~130ms). The apps/connectors section
        // only reads this server; the full launch still happens later for the
        // turn's tool set, so starting it here just keeps the initial-context
        // build off unrelated servers. This mirrors the per-entry setup in
        // `launch_all_servers` but for a single server and without awaiting
        // child readiness: `catalog()` then serves the just-parsed disk
        // snapshot while the child initializes in the background.
        //
        // `ensure_started` is a no-op when no startup plan is installed (a
        // disabled or already-shut-down manager), so keep that property here:
        // never fork a child that the manager would not have launched anyway.
        let has_startup_plan = self
            .startup_plan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some();
        if has_startup_plan && !self.closed.load(Ordering::Acquire) {
            entry.start_client_if_needed(self.closed.as_ref()).await;
        }
        let Some(server_tools) = entry.catalog().await else {
            warn!(
                server = server_name,
                "MCP server exposed no tool catalog; its tools are missing from this turn"
            );
            return Vec::new();
        };
        let tools: Vec<ToolInfo> = server_tools
            .iter()
            .cloned()
            .map(|tool| self.with_server_metadata(tool))
            .collect();
        normalize_tools_for_model(tools)
    }

    /// `initialize` instructions for every configured server whose child has
    /// already finished starting, sorted by server name.
    ///
    /// This is a read-only snapshot: it never starts a child, never awaits
    /// startup, and never touches the tools cache. Callers use it after a turn
    /// has already listed tools, so a server that is still initializing is
    /// simply omitted and picked up on a later turn. Servers without non-empty
    /// instructions are omitted too.
    fn settled_server_instructions(&self) -> Vec<(String, String)> {
        let mut servers = self
            .servers
            .iter()
            .filter_map(|(name, entry)| {
                entry
                    .ready_server_instructions()
                    .filter(|instructions| !instructions.trim().is_empty())
                    .map(|instructions| (name.clone(), instructions))
            })
            .collect::<Vec<_>>();
        servers.sort_by(|left, right| left.0.cmp(&right.0));
        servers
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
        self.ensure_started().await;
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
            let client = managed_client.client;

            join_set.spawn(async move {
                let _guard = guard;
                let mut collected: Vec<Resource> = Vec::new();
                let mut cursor: Option<String> = None;
                let mut pages = 0usize;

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
                    pages += 1;
                    match paginated_next_cursor(
                        "resources/list",
                        pages,
                        cursor.as_deref(),
                        response.next_cursor,
                    ) {
                        Ok(Some(next)) => cursor = Some(next),
                        Ok(None) => return (server_name, Ok(collected)),
                        Err(err) => return (server_name, Err(err)),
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
        self.ensure_started().await;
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
                let mut pages = 0usize;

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
                    pages += 1;
                    match paginated_next_cursor(
                        "resources/templates/list",
                        pages,
                        cursor.as_deref(),
                        response.next_cursor,
                    ) {
                        Ok(Some(next)) => cursor = Some(next),
                        Ok(None) => return (server_name_cloned, Ok(collected)),
                        Err(err) => return (server_name_cloned, Err(err)),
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
        self.ensure_started().await;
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
        self.ensure_started().await;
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
        self.ensure_started().await;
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
        self.ensure_started().await;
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
        self.ensure_started().await;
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

    fn snapshot(&self) -> Arc<dyn McpConnectionRuntime> {
        Arc::new(Self {
            servers: self.servers.clone(),
            server_metadata: self.server_metadata.clone(),
            startup: Arc::clone(&self.startup),
            startup_plan: Arc::clone(&self.startup_plan),
            last_used_at: Arc::clone(&self.last_used_at),
            started_at: self.started_at,
            last_idle_sample: Arc::clone(&self.last_idle_sample),
            elicitation_requests: self.elicitation_requests.clone(),
            startup_cancellation_token: self.startup_cancellation_token.clone(),
            closed: Arc::clone(&self.closed),
            owns_state: false,
            thread_id: self.thread_id.clone(),
        })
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

    fn ready_server_instructions(&self) -> Vec<(String, String)> {
        McpConnectionManager::settled_server_instructions(self)
    }

    fn list_tools_for_server<'a>(
        &'a self,
        server_name: &'a str,
    ) -> McpRuntimeFuture<'a, Vec<ToolInfo>> {
        Box::pin(
            async move { McpConnectionManager::list_tools_for_server(self, server_name).await },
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

    fn shutdown<'a>(&'a mut self, reason: McpChildShutdownReason) -> McpRuntimeFuture<'a, ()> {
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
    /// A launch was *attempted*: the child handle was created but has not
    /// necessarily reached a ready state yet. `mcp_child_ready` marks success;
    /// `Failed` marks a launch that never became ready.
    Start,
    /// A launch attempt failed to reach a ready state. Emitted once per failed
    /// launch, so a failure is never silent in the logs.
    Failed,
    Shutdown,
}

impl McpChildLifecycleAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Failed => "failed",
            Self::Shutdown => "shutdown",
        }
    }
}

/// Why a child was started.
///
/// Distinguishing first launch from restart matters for diagnostics: a restart
/// after an idle release would otherwise look like an extra "first" start and
/// make the per-thread start count exceed the number of threads.
#[derive(Clone, Copy)]
enum McpChildStartReason {
    /// The manager's one-shot first launch of every configured server.
    Initial,
    /// A child was released and is being started again on demand.
    Restart,
}

impl McpChildStartReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Restart => "restart",
        }
    }
}

/// Record one MCP child lifecycle transition on the shared provider-phase gate.
///
/// This is the only observability hook for MCP child processes: without it the
/// process-to-thread mapping has to be inferred from spawn timings. Start and
/// shutdown events share the existing exact-marker gate with
/// `session_spawn_phases`, so they cost a single relaxed atomic load when
/// tracing is off and add no global state. A failed launch is the exception: it
/// is emitted regardless of the gate (see below) so a startup failure is never
/// silent.
///
/// `reason` explains why the transition happened. Every start carries an
/// [`McpChildStartReason`] so a restart after an idle release is never counted
/// as a first launch; shutdowns carry their [`McpChildShutdownReason`]; a
/// failed launch carries the error summary so the log names the cause.
fn emit_mcp_child_lifecycle(
    action: McpChildLifecycleAction,
    server: &str,
    thread_id: Option<&str>,
    reason: McpChildLifecycleReason,
) {
    // Lifecycle events are opt-in diagnostics and stay behind the phase-trace
    // gate so routine chatter stays out of the log. A failed launch is the
    // exception: it is an actionable error, not routine chatter, and the whole
    // point of this event is that a startup failure is never silent — so it is
    // emitted even when the gate is off (still once per failure, via the
    // caller's dedupe).
    if !matches!(action, McpChildLifecycleAction::Failed)
        && !model_service::ProviderPhase::enabled()
    {
        return;
    }
    match reason.error() {
        Some(error) => {
            tracing::warn!(
                target: "app_server.performance",
                event = "mcp_child_lifecycle",
                action = action.as_str(),
                server,
                thread_id,
                reason = reason.as_str(),
                error,
                "mcp child lifecycle"
            );
        }
        None => {
            tracing::info!(
                target: "app_server.performance",
                event = "mcp_child_lifecycle",
                action = action.as_str(),
                server,
                thread_id,
                reason = reason.as_str(),
                "mcp child lifecycle"
            );
        }
    }
}

/// Reason attached to a lifecycle event, whichever end it describes.
enum McpChildLifecycleReason {
    Start(McpChildStartReason),
    /// A launch attempt failed to reach a ready state. Carries the same
    /// human-readable summary shown to callers, so the log line explains *why*
    /// the server is missing instead of only that it is.
    Failed(String),
    Shutdown(McpChildShutdownReason),
}

impl McpChildLifecycleReason {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Start(reason) => reason.as_str(),
            Self::Failed(_) => "failed",
            Self::Shutdown(reason) => reason.as_str(),
        }
    }

    /// The failure summary, present only for a [`Self::Failed`] event.
    fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(error) => Some(error.as_str()),
            Self::Start(_) | Self::Shutdown(_) => None,
        }
    }
}

/// Cap on the error text written to the lifecycle log.
///
/// A startup error can be a long nested `anyhow` chain (transport, handshake,
/// auth). The persisted log stores the field verbatim, so bound it: the cause
/// (e.g. "Auth required") is at the front, and the tail adds no attribution.
const MCP_LIFECYCLE_ERROR_MAX_CHARS: usize = 512;

fn bounded_lifecycle_error(error: &str) -> String {
    if error.chars().count() <= MCP_LIFECYCLE_ERROR_MAX_CHARS {
        return error.to_string();
    }
    let truncated: String = error.chars().take(MCP_LIFECYCLE_ERROR_MAX_CHARS).collect();
    format!("{truncated}…")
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

/// Advance a paginated listing by one page.
///
/// Returns `Ok(None)` when the server reported no further pages, `Ok(Some)`
/// with the next cursor otherwise. A repeated cursor or a listing that runs
/// past `MAX_RESOURCE_LIST_PAGES` pages is an error so a misbehaving server
/// cannot spin the loop forever.
fn paginated_next_cursor(
    method: &str,
    pages: usize,
    previous_cursor: Option<&str>,
    next_cursor: Option<String>,
) -> Result<Option<String>> {
    let Some(next) = next_cursor else {
        return Ok(None);
    };
    if previous_cursor == Some(next.as_str()) {
        return Err(anyhow!("{method} returned duplicate cursor"));
    }
    if pages >= MAX_RESOURCE_LIST_PAGES {
        return Err(anyhow!("{method} exceeded {MAX_RESOURCE_LIST_PAGES} pages"));
    }
    Ok(Some(next))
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
        if self.owns_state {
            self.close_shared_state();
            self.elicitation_requests.cancel_all();
            self.servers.clear();
        }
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
