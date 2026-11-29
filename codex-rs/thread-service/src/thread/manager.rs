use crate::StateDbHandle;
use crate::agent::AgentControl;
use crate::agent::control::root_agent_path_from_cwd;
use crate::agent::external::ExternalSpawnConfig;
use crate::agent::external::SharedExternalAgentRegistry;
use crate::environment_selection::default_thread_environment_selections;
use crate::environment_selection::resolve_environment_selections;
use crate::runtime_shell_snapshot::ShellSnapshot;
use crate::session::Codex;
use crate::session::CodexSpawnArgs;
use crate::session::CodexSpawnOk;
use crate::session::INITIAL_SUBMIT_ID;
use crate::session::SteerInputError;
use crate::tasks::interrupted_turn_history_marker_from_config;
use crate::thread::CodexThread;
use chrono::Utc;
use codex_agent_runtime::AgentMetadata;
use codex_agent_runtime::AgentRegistry;
use codex_agent_runtime::LiveAgentShutdownAction;
use codex_agent_runtime::SpawnAgentProvider;
use codex_agent_runtime::live_agent_shutdown_action;
use codex_analytics_api::AnalyticsEventsClient;
use codex_approval_service_api::ApprovalServiceApi;
use codex_auth_types::SharedAuthRuntime;
use codex_code_mode_api::CodeModeRuntimeFactory;
use codex_extension_api::ExtensionRegistry;
#[cfg(any(test, feature = "test-support"))]
use codex_extension_api::empty_extension_registry;
use codex_features::Feature;
#[cfg(any(test, feature = "test-support"))]
use codex_login::AuthManager;
#[cfg(any(test, feature = "test-support"))]
use codex_login::CodexAuth;
#[cfg(any(test, feature = "test-support"))]
use codex_login::model_provider_auth_manager;
use codex_network_proxy_api::DisabledNetworkProxyRuntimeFactory;
use codex_network_proxy_api::SharedNetworkProxyRuntimeFactory;
use codex_openai_files_api::DisabledOpenAiFileUploader;
use codex_openai_files_api::SharedOpenAiFileUploader;
use codex_sandboxing_api::DisabledSandboxRuntime;
use codex_sandboxing_api::SharedSandboxRuntime;
use codex_utils_absolute_path::AbsolutePathBuf;
use command_service_api::CommandServiceApi;
use config_service::Config;
use config_service::ConfigLayerStackOrdering;
use config_service::skill_config_layer_stack_from_config_layer_stack;
use exec_server_api::ExecEnvironmentProvider;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use goal_service_api::GoalServiceApi;
use hooks_api::DisabledHookRuntimeFactory;
use hooks_api::SharedHookRuntimeFactory;
use mcp_service_api::DisabledMcpAuthRuntime;
use mcp_service_api::DisabledMcpConnectionRuntimeFactory;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpServiceApi;
use memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider;
use memory_service_api::SharedMemoryToolDeveloperInstructionsProvider;
use model_service::AttestationProvider;
use model_service::ModelService;
use model_service::ModelServiceRuntimeDeps;
use model_service::ModelTransportStateRegistry;
use model_service_api::DisabledApiRuntimeFactory;
use model_service_api::ListModelsRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelServiceApi;
#[cfg(any(test, feature = "test-support"))]
use model_service_api::OPENAI_PROVIDER_ID;
use model_service_api::SharedApiRuntimeFactory;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelProviderFactory;
use model_service_api::SharedModelServiceApi;
use permissions_service::EmptyExecPolicyLoader;
use permissions_service::ExecPolicyLoader;
use plugin_service_api::DisabledPluginRuntime;
use plugin_service_api::SharedPluginRuntime;
use protocol::ThreadId;
use protocol::config_types::CollaborationModeMask;
use protocol::error::CodexErr;
use protocol::error::Result as CodexResult;
use protocol::mcp::CallToolResult;
use protocol::models::BaseInstructions;
use protocol::models::ResponseItem;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ModelsResponse;
use protocol::protocol::AgentStatus;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::InitialHistory;
use protocol::protocol::Op;
use protocol::protocol::ResumedHistory;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadMemoryMode;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::protocol::W3cTraceContext;
use protocol::user_input::UserInput;
use rollout_api::ForkSnapshot;
use rollout_api::fork_history_from_snapshot;
use session_telemetry_api::DisabledSessionTelemetryFactory;
use session_telemetry_api::SharedSessionTelemetryFactory;
use skill_service_api::DisabledSkillService;
use skill_service_api::SharedSkillServiceApi;
use skill_service_api::SkillWatchPath;
use skill_service_api::SkillsLoadInput;
use state_api::ExternalGoalSet;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock as StdRwLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use thread_service_api::ActiveEventSubscriptionTracker;
use thread_service_api::ExternalThreadInputRoute;
use thread_service_api::ExternalThreadRuntime;
use thread_service_api::LiveThreadSnapshot;
use thread_service_api::PersistedExternalThreadFacts;
use thread_service_api::PersistedThreadProviderFactsSelector;
use thread_service_api::ThreadCreatedEvent;
use thread_service_api::ThreadShutdownReport;
#[cfg(any(test, feature = "test-support"))]
use thread_store::LocalThreadStore;
#[cfg(any(test, feature = "test-support"))]
use thread_store::LocalThreadStoreConfig;
use thread_store_api::ArchiveThreadParams;
use thread_store_api::CreateThreadParams;
use thread_store_api::LiveThreadFactory;
use thread_store_api::ReadThreadByRolloutPathParams;
use thread_store_api::ReadThreadProviderFactsParams;
use thread_store_api::ReadThreadParams;
use thread_store_api::ResumeThreadParams;
use thread_store_api::SharedLiveThread;
use thread_store_api::StoredThread;
use thread_store_api::ThreadEventPersistenceMode;
use thread_store_api::ThreadMetadataPatch;
use thread_store_api::ThreadPersistenceMetadata;
use thread_store_api::ThreadStore;
use thread_store_api::ThreadStoreError;
use thread_store_api::UpdateThreadMetadataParams;
use thread_store_api::external_live_restore_eligibility;
use thread_store_api::persisted_external_provider_id;
use tokio::sync::Mutex;
use tokio::sync::OwnedRwLockReadGuard;
use tokio::sync::OwnedRwLockWriteGuard;
use tokio::sync::RwLock;
use tokio::sync::broadcast;
use tracing::warn;

const THREAD_CREATED_CHANNEL_CAPACITY: usize = 1024;
const DEFAULT_TERMINAL_TYPE: &str = "unknown";

/// Upper bound on waiting for a session loop to terminate when the caller
/// cannot rely on app-server's outer timeout.
///
/// This covers subtree deletion, the rejected-spawn cleanup that reuses the
/// same shutdown helper, and reclaiming a stale session before resuming the
/// same thread. The shared `shutdown_live_thread` path (normal close/unload)
/// keeps its original unbounded wait so app-server's own timeout still reports
/// a wedged loop as `TimedOut`. These callers have no outer timeout and observed
/// multi-minute stalls, so a missing termination confirmation must not block
/// teardown (or resume) forever.
const AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT: Duration = Duration::from_secs(10);

/// Test-only override for enabling thread service behaviors used by integration
/// tests.
///
/// In production builds this value should remain at its default (`false`) and
/// must not be toggled.
static FORCE_TEST_THREAD_SERVICE_BEHAVIOR: AtomicBool = AtomicBool::new(false);

type CapturedOps = Vec<(ThreadId, Op)>;
type SharedCapturedOps = Arc<std::sync::Mutex<CapturedOps>>;

#[derive(Clone)]
struct ExternalLiveThreadRecord {
    snapshot: LiveThreadSnapshot,
    session_layers: Vec<config_service::ConfigLayerEntry>,
    _live_thread: Option<SharedLiveThread>,
    display_items: Vec<Arc<RolloutItem>>,
    /// Monotonic revision of `display_items`, bumped on every append so a
    /// reader can cache its projection against it.
    display_items_revision: u64,
    presentation: thread_service_api::LiveThreadPresentationSnapshot,
    features: codex_features::Features,
    status: AgentStatus,
    status_tx: tokio::sync::watch::Sender<AgentStatus>,
}

fn external_agent_status_to_thread_runtime_status(
    status: &AgentStatus,
) -> thread_service_api::ThreadRuntimeStatus {
    match status {
        AgentStatus::PendingInit | AgentStatus::Running => {
            thread_service_api::ThreadRuntimeStatus::Active
        }
        AgentStatus::Interrupted
        | AgentStatus::Completed(_)
        | AgentStatus::Errored(_)
        | AgentStatus::Shutdown
        | AgentStatus::NotFound => thread_service_api::ThreadRuntimeStatus::Complete,
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn set_thread_service_test_mode_for_tests(enabled: bool) {
    FORCE_TEST_THREAD_SERVICE_BEHAVIOR.store(enabled, Ordering::Relaxed);
}

fn should_use_test_thread_service_behavior() -> bool {
    FORCE_TEST_THREAD_SERVICE_BEHAVIOR.load(Ordering::Relaxed)
}

/// Represents a newly created Codex thread (formerly called a conversation), including the first event
/// (which is [`EventMsg::SessionConfigured`]).
pub struct NewThread {
    pub thread_id: ThreadId,
    pub thread: Arc<CodexThread>,
    pub session_configured: SessionConfiguredEvent,
}

pub struct NewExternalRootThread {
    pub thread_id: ThreadId,
    pub session_configured: SessionConfiguredEvent,
}

enum ShutdownOutcome {
    Complete,
    SubmitFailed,
    TimedOut,
}

fn merge_thread_shutdown_report(
    report: &mut ThreadShutdownReport,
    mut other: ThreadShutdownReport,
) {
    report.completed.append(&mut other.completed);
    report.submit_failed.append(&mut other.submit_failed);
    report.timed_out.append(&mut other.timed_out);
}

fn sort_thread_shutdown_report(report: &mut ThreadShutdownReport) {
    report
        .completed
        .sort_by_key(std::string::ToString::to_string);
    report
        .submit_failed
        .sort_by_key(std::string::ToString::to_string);
    report
        .timed_out
        .sort_by_key(std::string::ToString::to_string);
}

/// [`ThreadService`] is responsible for creating threads and maintaining
/// them in memory.
pub struct ThreadService {
    state: Arc<ThreadServiceState>,
}

pub struct StartThreadOptions {
    pub config: Config,
    pub initial_history: InitialHistory,
    pub session_source: Option<SessionSource>,
    pub agent_metadata: Option<AgentMetadata>,
    pub thread_source: Option<ThreadSource>,
    pub dynamic_tools: Vec<protocol::dynamic_tools::DynamicToolSpec>,
    pub persist_extended_history: bool,
    pub metrics_service_name: Option<String>,
    pub parent_trace: Option<W3cTraceContext>,
    pub environments: Vec<TurnEnvironmentSelection>,
}

fn agent_metadata_for_materialization(
    config: &Config,
    session_source: &SessionSource,
    root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    mut agent_metadata: Option<AgentMetadata>,
) -> Option<AgentMetadata> {
    if session_source.is_non_root_agent() {
        return agent_metadata;
    }
    if matches!(
        root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project)
    ) {
        return agent_metadata;
    }
    let metadata = agent_metadata.get_or_insert_with(AgentMetadata::default);
    if metadata.agent_path.is_none() {
        metadata.agent_path = root_agent_path_from_cwd(config.cwd.as_path());
    }
    agent_metadata
}

/// Authentication runtime handles needed by thread/session construction.
///
/// The concrete login runtime owns token storage and refresh behavior. Thread
/// management should only keep these projected traits so `codex-core` does not
/// depend on the full login implementation in its normal dependency graph.
#[derive(Clone)]
pub struct ThreadAuthRuntimes {
    pub auth_runtime: SharedAuthRuntime,
    pub provider_auth_manager: Option<SharedModelProviderAuthManager>,
}

impl ThreadAuthRuntimes {
    pub fn new(
        auth_runtime: SharedAuthRuntime,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> Self {
        Self {
            auth_runtime,
            provider_auth_manager,
        }
    }

    pub fn from_auth_runtime(
        auth_runtime: SharedAuthRuntime,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> Self {
        Self::new(auth_runtime, provider_auth_manager)
    }
}

pub(crate) struct ResumeThreadWithHistoryOptions {
    pub(crate) config: Config,
    pub(crate) initial_history: InitialHistory,
    pub(crate) agent_control: AgentControl,
    pub(crate) session_source: SessionSource,
    pub(crate) inherited_shell_snapshot: Option<Arc<ShellSnapshot>>,
    pub(crate) inherited_exec_policy: Option<Arc<permissions_service::ExecPolicyManager>>,
}

/// Shared, `Arc`-owned state for [`ThreadService`]. This `Arc` is required to have a single
/// `Arc` reference that can be downgraded to by `AgentControl` while preventing every single
/// function to require an `Arc<&Self>`.
pub(crate) struct ThreadServiceState {
    restart_prepare_gate: Arc<RestartPrepareGate>,
    threads: Arc<RwLock<HashMap<ThreadId, Arc<CodexThread>>>>,
    resumed_thread_materializations: std::sync::Mutex<HashSet<ThreadId>>,
    #[cfg(test)]
    resume_before_claim_hook: std::sync::Mutex<Option<Arc<ResumeBeforeClaimHook>>>,
    #[cfg(test)]
    spawn_permit_hook: std::sync::Mutex<Option<Arc<SpawnPermitHook>>>,
    external_live_threads: Arc<RwLock<HashMap<ThreadId, ExternalLiveThreadRecord>>>,
    external_agents: SharedExternalAgentRegistry,
    thread_created_tx: broadcast::Sender<ThreadCreatedEvent>,
    auth_runtime: SharedAuthRuntime,
    provider_auth_manager: Option<SharedModelProviderAuthManager>,
    model_service: SharedModelServiceApi,
    model_transport_state: Arc<ModelTransportStateRegistry>,
    environment_manager: Arc<dyn ExecEnvironmentProvider>,
    skill_service: SharedSkillServiceApi,
    plugin_runtime: SharedPluginRuntime,
    mcp_service: Arc<dyn McpServiceApi>,
    mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
    mcp_connection_runtime_factory: Arc<dyn McpConnectionRuntimeFactory>,
    api_runtime_factory: SharedApiRuntimeFactory,
    network_proxy_runtime_factory: SharedNetworkProxyRuntimeFactory,
    sandbox_runtime: SharedSandboxRuntime,
    command_service_api: Arc<dyn CommandServiceApi>,
    session_telemetry_factory: SharedSessionTelemetryFactory,
    hook_runtime_factory: SharedHookRuntimeFactory,
    memory_tool_developer_instructions_provider: SharedMemoryToolDeveloperInstructionsProvider,
    extensions: Arc<ExtensionRegistry<Config>>,
    thread_store: Arc<dyn ThreadStore>,
    live_thread_factory: Arc<dyn LiveThreadFactory>,
    root_agent_registry: Arc<AgentRegistry>,
    attestation_provider: Option<Arc<dyn AttestationProvider>>,
    session_source: SessionSource,
    terminal_type: StdRwLock<String>,
    installation_id: String,
    analytics_events_client: Option<AnalyticsEventsClient>,
    state_db: Option<StateDbHandle>,
    active_event_subscriptions: Arc<ActiveEventSubscriptionTracker>,
    model_provider_factory: SharedModelProviderFactory,
    code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
    approval_service: Arc<dyn ApprovalServiceApi>,
    goal_service: Arc<dyn GoalServiceApi>,
    openai_file_uploader: SharedOpenAiFileUploader,
    exec_policy_loader: Arc<dyn ExecPolicyLoader>,
    tool_service: Arc<crate::ToolServiceApi>,
    // Captures submitted ops for testing purpose when test mode is enabled.
    ops_log: Option<SharedCapturedOps>,
}

pub(crate) struct RuntimeRestartPermit {
    _guard: RuntimeRestartGuard,
}

// The guards are held purely for their RAII `Drop`; the inner values are never
// read, so silence the "field is never read" lint for the wrapper variants.
#[allow(dead_code)]
enum RuntimeRestartGuard {
    Shared(OwnedRwLockReadGuard<()>),
    Exclusive(OwnedRwLockWriteGuard<()>),
}

struct RestartPrepareGate {
    closed: AtomicBool,
    // Admission (spawn, turn admission, agent creation) takes a *read* guard so
    // independent sessions may be created concurrently; a runtime restart
    // prepare takes the *write* guard so it still excludes every admission for
    // the whole drain. The previous plain mutex serialized unrelated resumes
    // against each other, which is what made concurrent `thread/read` restores
    // queue behind one another for the full spawn duration.
    //
    // Responsibility split: correctness (a spawn arriving during a drain is
    // rejected, never runs ahead) is enforced by `closed` in `acquire`. The
    // first `closed` check fails *before* touching this lock, so a spawn that
    // arrives after a drain started is rejected without ever queuing; the
    // post-`read` recheck covers the narrower race where a drain starts
    // mid-admission. The RwLock only adds liveness: an admission that already
    // passed the first `closed` check and is parked on `read` cannot be starved
    // by later readers (FIFO/write-preferring ordering), and independent
    // admissions still run concurrently.
    lock: Arc<RwLock<()>>,
    pending_turns: Mutex<HashMap<ThreadId, (Arc<CodexThread>, String)>>,
    accepted_operations: Mutex<HashMap<ThreadId, (Arc<CodexThread>, String)>>,
    #[cfg(test)]
    fail_status_persistence_once: AtomicBool,
}

impl RestartPrepareGate {
    fn new() -> Self {
        Self {
            closed: AtomicBool::new(false),
            lock: Arc::new(RwLock::new(())),
            pending_turns: Mutex::new(HashMap::new()),
            accepted_operations: Mutex::new(HashMap::new()),
            #[cfg(test)]
            fail_status_persistence_once: AtomicBool::new(false),
        }
    }

    async fn acquire(&self) -> CodexResult<RuntimeRestartPermit> {
        if self.closed.load(Ordering::Acquire) {
            return Err(CodexErr::RuntimeRestartPreparing);
        }
        let guard = Arc::clone(&self.lock).read_owned().await;
        if self.closed.load(Ordering::Acquire) {
            return Err(CodexErr::RuntimeRestartPreparing);
        }
        Ok(RuntimeRestartPermit {
            _guard: RuntimeRestartGuard::Shared(guard),
        })
    }
}

pub(crate) struct ResumedThreadMaterializationReservation<'a> {
    state: &'a ThreadServiceState,
    thread_id: ThreadId,
}

/// Outer-lap timer for `spawn_thread_with_source`.
///
/// The inner `session_spawn_phases` event covers only `Codex::spawn`, so the
/// wrapper work around it (restart permit, stale-session teardown, env
/// resolution, finalize, resume lifecycle) was unmeasured. These laps tile that
/// wrapper in call order, so their sum is bounded by `spawn_thread`. The clock
/// is read only when `enabled` (provider-phase gate on) is true; otherwise the
/// whole struct is inert and `start()` reads no clock.
struct RestoreSpawnThreadLaps {
    enabled: bool,
    lap: Option<std::time::Instant>,
    permit: Option<std::time::Duration>,
    live: Option<std::time::Duration>,
    env: Option<std::time::Duration>,
    codex_spawn: Option<std::time::Duration>,
    finalize: Option<std::time::Duration>,
    lifecycle: Option<std::time::Duration>,
}

impl RestoreSpawnThreadLaps {
    fn start(enabled: bool) -> Self {
        Self {
            enabled,
            lap: enabled.then(std::time::Instant::now),
            permit: None,
            live: None,
            env: None,
            codex_spawn: None,
            finalize: None,
            lifecycle: None,
        }
    }

    fn take(&mut self) -> Option<std::time::Duration> {
        let started = self.lap?;
        let elapsed = started.elapsed();
        self.lap = Some(std::time::Instant::now());
        Some(elapsed)
    }

    fn mark_permit(&mut self) {
        self.permit = self.take();
    }

    fn mark_live(&mut self) {
        self.live = self.take();
    }

    fn mark_env(&mut self) {
        self.env = self.take();
    }

    fn mark_codex_spawn(&mut self) {
        self.codex_spawn = self.take();
    }

    fn mark_finalize(&mut self) {
        self.finalize = self.take();
    }

    fn mark_lifecycle(&mut self) {
        self.lifecycle = self.take();
    }

    fn write_into(
        self,
        timings: &mut thread_service_api::RestoreTimings,
        spawn_id: Option<ThreadId>,
    ) {
        if !self.enabled {
            return;
        }
        timings.spawn_thread_permit = self.permit;
        timings.spawn_thread_live = self.live;
        timings.spawn_thread_env = self.env;
        timings.spawn_thread_codex_spawn = self.codex_spawn;
        timings.spawn_thread_finalize = self.finalize;
        timings.spawn_thread_lifecycle = self.lifecycle;
        timings.spawn_id = spawn_id;
    }
}

#[cfg(test)]
pub(crate) struct ResumeBeforeClaimHook {
    pub(crate) missed_tx: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub(crate) continue_rx: tokio::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

/// Test-only rendezvous placed immediately after `spawn_thread_with_source`
/// acquires its restart permit. Every spawn that holds the permit waits on the
/// shared barrier before proceeding. A barrier of `N` therefore only completes
/// if `N` spawns hold the permit *simultaneously*: a plain mutex deadlocks the
/// suite (each spawn waits for the next while still holding the lock), whereas
/// shared read guards let all `N` arrive and the barrier release them together.
#[cfg(test)]
pub(crate) struct SpawnPermitHook {
    pub(crate) barrier: Arc<tokio::sync::Barrier>,
}

impl Drop for ResumedThreadMaterializationReservation<'_> {
    fn drop(&mut self) {
        self.state
            .resumed_thread_materializations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.thread_id);
    }
}

impl ThreadService {
    /// Sample native registry cardinality for a single, bounded diagnostic window.
    /// The caller owns opt-in. Only the first invocation per process samples.
    pub fn start_native_registry_count_diagnostic(&self, delay: Duration) {
        const INTERVAL: Duration = Duration::from_secs(15);
        const LAST_SAMPLE: u32 = 20;
        static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if STARTED.set(()).is_err() {
            return;
        }
        let registry = Arc::downgrade(&self.state.threads);
        let started = tokio::time::Instant::now();
        tokio::spawn(async move {
            if !delay.is_zero() {
                tokio::time::sleep_until(started + delay).await;
            }
            for sample_index in 0..=LAST_SAMPLE {
                if sample_index != 0 {
                    tokio::time::sleep(INTERVAL).await;
                }
                let Some(registry) = registry.upgrade() else {
                    break;
                };
                let native_registry_count = registry.try_read().ok().map(|entries| entries.len());
                drop(registry);
                tracing::warn!(
                    target: "app_server.performance",
                    parent: None,
                    event = "native_registry_count",
                    sample_index,
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    native_registry_count,
                    registry_busy = native_registry_count.is_none(),
                    final_sample = sample_index == LAST_SAMPLE,
                    "bounded native thread registry sample"
                );
            }
        });
    }

    pub async fn update_live_thread_preferred_terminal_size(
        &self,
        thread_id: ThreadId,
        size: thread_service_api::PreferredTerminalSize,
    ) -> CodexResult<()> {
        let thread = self.state.get_thread(thread_id).await?;
        thread.codex.session.set_preferred_terminal_size(size);
        Ok(())
    }

    pub async fn append_live_thread_conversation_item(
        &self,
        thread_id: ThreadId,
        item: ResponseItem,
    ) -> CodexResult<String> {
        let thread = self.state.get_thread(thread_id).await?;
        thread.append_message(item).await
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: &Config,
        auth_runtimes: ThreadAuthRuntimes,
        session_source: SessionSource,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        extensions: Arc<ExtensionRegistry<Config>>,
        analytics_events_client: Option<AnalyticsEventsClient>,
        thread_store: Arc<dyn ThreadStore>,
        state_db: Option<StateDbHandle>,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
        installation_id: String,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
        model_provider_factory: SharedModelProviderFactory,
        code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
        command_service_api: Arc<dyn CommandServiceApi>,
        approval_service: Arc<dyn ApprovalServiceApi>,
        goal_service: Arc<dyn GoalServiceApi>,
        tool_service: Arc<crate::ToolServiceApi>,
        mcp_service: Arc<dyn McpServiceApi>,
    ) -> Self {
        Self::new_with_mcp_auth_runtime(
            config,
            auth_runtimes,
            session_source,
            environment_manager,
            extensions,
            analytics_events_client,
            thread_store,
            state_db,
            live_thread_factory,
            installation_id,
            attestation_provider,
            model_provider_factory,
            code_mode_runtime_factory,
            command_service_api,
            approval_service,
            goal_service,
            tool_service,
            mcp_service,
            Arc::new(DisabledMcpAuthRuntime),
            Arc::new(DisabledMcpConnectionRuntimeFactory),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_mcp_auth_runtime(
        config: &Config,
        auth_runtimes: ThreadAuthRuntimes,
        session_source: SessionSource,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        extensions: Arc<ExtensionRegistry<Config>>,
        analytics_events_client: Option<AnalyticsEventsClient>,
        thread_store: Arc<dyn ThreadStore>,
        state_db: Option<StateDbHandle>,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
        installation_id: String,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
        model_provider_factory: SharedModelProviderFactory,
        code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
        command_service_api: Arc<dyn CommandServiceApi>,
        approval_service: Arc<dyn ApprovalServiceApi>,
        goal_service: Arc<dyn GoalServiceApi>,
        tool_service: Arc<crate::ToolServiceApi>,
        mcp_service: Arc<dyn McpServiceApi>,
        mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
        mcp_connection_runtime_factory: Arc<dyn McpConnectionRuntimeFactory>,
    ) -> Self {
        Self::new_with_openai_file_uploader(
            config,
            auth_runtimes,
            session_source,
            environment_manager,
            extensions,
            analytics_events_client,
            thread_store,
            state_db,
            live_thread_factory,
            installation_id,
            attestation_provider,
            model_provider_factory,
            code_mode_runtime_factory,
            command_service_api,
            approval_service,
            goal_service,
            mcp_auth_runtime,
            mcp_connection_runtime_factory,
            Arc::new(DisabledOpenAiFileUploader),
            Arc::new(EmptyExecPolicyLoader),
            Arc::new(DisabledApiRuntimeFactory),
            Arc::new(DisabledNetworkProxyRuntimeFactory),
            Arc::new(DisabledSandboxRuntime),
            Arc::new(DisabledSessionTelemetryFactory),
            Arc::new(DisabledHookRuntimeFactory),
            Arc::new(DisabledMemoryToolDeveloperInstructionsProvider),
            Arc::new(DisabledSkillService),
            Arc::new(DisabledPluginRuntime),
            tool_service,
            mcp_service,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_openai_file_uploader(
        config: &Config,
        auth_runtimes: ThreadAuthRuntimes,
        session_source: SessionSource,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        extensions: Arc<ExtensionRegistry<Config>>,
        analytics_events_client: Option<AnalyticsEventsClient>,
        thread_store: Arc<dyn ThreadStore>,
        state_db: Option<StateDbHandle>,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
        installation_id: String,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
        model_provider_factory: SharedModelProviderFactory,
        code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
        command_service_api: Arc<dyn CommandServiceApi>,
        approval_service: Arc<dyn ApprovalServiceApi>,
        goal_service: Arc<dyn GoalServiceApi>,
        mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
        mcp_connection_runtime_factory: Arc<dyn McpConnectionRuntimeFactory>,
        openai_file_uploader: SharedOpenAiFileUploader,
        exec_policy_loader: Arc<dyn ExecPolicyLoader>,
        api_runtime_factory: SharedApiRuntimeFactory,
        network_proxy_runtime_factory: SharedNetworkProxyRuntimeFactory,
        sandbox_runtime: SharedSandboxRuntime,
        session_telemetry_factory: SharedSessionTelemetryFactory,
        hook_runtime_factory: SharedHookRuntimeFactory,
        memory_tool_developer_instructions_provider: SharedMemoryToolDeveloperInstructionsProvider,
        skills_runtime: SharedSkillServiceApi,
        plugin_runtime: SharedPluginRuntime,
        tool_service: Arc<crate::ToolServiceApi>,
        mcp_service: Arc<dyn McpServiceApi>,
    ) -> Self {
        let (thread_created_tx, _) = broadcast::channel(THREAD_CREATED_CHANNEL_CAPACITY);
        let ThreadAuthRuntimes {
            auth_runtime,
            provider_auth_manager,
        } = auth_runtimes;
        let model_transport_state = Arc::new(ModelTransportStateRegistry::default());
        let model_service: SharedModelServiceApi =
            Arc::new(ModelService::from_runtime_deps_with_transport_state(
                ModelServiceRuntimeDeps {
                    codex_home: config.codex_home.to_path_buf(),
                    config_model_catalog: config.model_catalog.clone(),
                    api_runtime_factory: Arc::clone(&api_runtime_factory),
                    provider_auth_manager: provider_auth_manager.clone(),
                    model_provider_factory: Arc::clone(&model_provider_factory),
                    default_provider_id: Some(config.model_provider_id.clone()),
                    default_provider: Some(config.model_provider.clone()),
                    providers_by_id: config.model_providers.clone(),
                    model_metadata_overrides: config
                        .to_models_manager_config()
                        .model_metadata_overrides,
                    model_supports_reasoning_summaries: config
                        .model_supports_reasoning_summaries,
                    attestation_provider: attestation_provider.clone(),
                },
                Arc::clone(&model_transport_state),
            ));
        Self {
            state: Arc::new(ThreadServiceState {
                restart_prepare_gate: Arc::new(RestartPrepareGate::new()),
                threads: Arc::new(RwLock::new(HashMap::new())),
                resumed_thread_materializations: std::sync::Mutex::new(HashSet::new()),
                #[cfg(test)]
                resume_before_claim_hook: std::sync::Mutex::new(None),
                #[cfg(test)]
                spawn_permit_hook: std::sync::Mutex::new(None),
                external_live_threads: Arc::new(RwLock::new(HashMap::new())),
                external_agents: SharedExternalAgentRegistry::default(),
                thread_created_tx,
                model_service,
                model_transport_state,
                provider_auth_manager,
                environment_manager,
                skill_service: skills_runtime,
                plugin_runtime,
                mcp_service,
                mcp_auth_runtime,
                mcp_connection_runtime_factory,
                api_runtime_factory,
                network_proxy_runtime_factory,
                sandbox_runtime,
                command_service_api,
                session_telemetry_factory,
                hook_runtime_factory,
                memory_tool_developer_instructions_provider,
                extensions,
                thread_store,
                live_thread_factory,
                root_agent_registry: Arc::new(AgentRegistry::default()),
                attestation_provider,
                auth_runtime,
                session_source,
                terminal_type: StdRwLock::new(DEFAULT_TERMINAL_TYPE.to_string()),
                installation_id,
                analytics_events_client,
                state_db,
                active_event_subscriptions: Arc::new(ActiveEventSubscriptionTracker::default()),
                model_provider_factory,
                code_mode_runtime_factory,
                approval_service,
                goal_service,
                openai_file_uploader,
                exec_policy_loader,
                tool_service,
                ops_log: should_use_test_thread_service_behavior()
                    .then(|| Arc::new(std::sync::Mutex::new(Vec::new()))),
            }),
        }
    }

    /// Construct with a dummy AuthManager containing the provided CodexAuth and codex home.
    /// Used for integration tests: should not be used by ordinary business logic.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_models_provider_and_home_for_tests(
        auth: CodexAuth,
        provider: ModelProviderInfo,
        model_provider_factory: SharedModelProviderFactory,
        codex_home: PathBuf,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
    ) -> Self {
        Self::with_models_provider_home_and_state_for_tests(
            auth,
            provider,
            model_provider_factory,
            codex_home,
            environment_manager,
            /*state_db*/ None,
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_models_provider_home_and_state_for_tests(
        auth: CodexAuth,
        provider: ModelProviderInfo,
        model_provider_factory: SharedModelProviderFactory,
        codex_home: PathBuf,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        state_db: Option<StateDbHandle>,
    ) -> Self {
        Self::with_models_provider_home_state_and_live_thread_factory_for_tests(
            auth,
            provider,
            model_provider_factory,
            codex_home,
            environment_manager,
            state_db,
            Arc::new(thread_store::DefaultLiveThreadFactory),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_models_provider_home_state_and_live_thread_factory_for_tests(
        auth: CodexAuth,
        provider: ModelProviderInfo,
        model_provider_factory: SharedModelProviderFactory,
        codex_home: PathBuf,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        state_db: Option<StateDbHandle>,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
    ) -> Self {
        set_thread_service_test_mode_for_tests(/*enabled*/ true);
        assert_eq!(
            provider,
            ModelProviderInfo::create_openai_provider(provider.base_url.clone()),
            "with_models_provider_*_for_tests is restricted to built-in OpenAI provider metadata"
        );
        let auth_manager = AuthManager::from_auth_for_testing(auth);
        let installation_id = uuid::Uuid::new_v4().to_string();
        let skills_codex_home = match AbsolutePathBuf::from_absolute_path_checked(&codex_home) {
            Ok(codex_home) => codex_home,
            Err(err) => panic!("test codex_home should be absolute: {err}"),
        };
        let (thread_created_tx, _) = broadcast::channel(THREAD_CREATED_CHANNEL_CAPACITY);
        let restriction_product = SessionSource::Exec.restriction_product();
        let plugin_runtime: SharedPluginRuntime = Arc::new(DisabledPluginRuntime);
        let skill_service: SharedSkillServiceApi =
            Arc::new(skill_service::SkillService::new_with_restriction_product(
                skills_codex_home,
                /*bundled_skills_enabled*/ true,
                restriction_product,
            ));
        // This test constructor has no Config input. Tests that need a non-local
        // process store should construct ThreadService::new with an explicit store.
        let thread_store: Arc<dyn ThreadStore> = Arc::new(LocalThreadStore::new(
            LocalThreadStoreConfig {
                codex_home: codex_home.clone(),
                sqlite_home: codex_home.clone(),
                default_model_provider_id: OPENAI_PROVIDER_ID.to_string(),
            },
            state_db
                .clone()
                .map(|state_db| state_db as state_api::SharedStateDbRuntime),
        ));
        let provider_auth_manager = model_provider_auth_manager(Some(Arc::clone(&auth_manager)));
        let model_transport_state = Arc::new(ModelTransportStateRegistry::default());
        let model_service: SharedModelServiceApi =
            Arc::new(ModelService::from_runtime_deps_with_transport_state(
                ModelServiceRuntimeDeps {
                    codex_home,
                    config_model_catalog: None,
                    api_runtime_factory: Arc::new(model_service::DefaultApiRuntimeFactory),
                    provider_auth_manager: provider_auth_manager.clone(),
                    model_provider_factory: Arc::clone(&model_provider_factory),
                    default_provider_id: Some(OPENAI_PROVIDER_ID.to_string()),
                    default_provider: Some(provider),
                    providers_by_id: std::collections::HashMap::new(),
                    model_metadata_overrides: Vec::new(),
                    model_supports_reasoning_summaries: None,
                    attestation_provider: None,
                },
                Arc::clone(&model_transport_state),
            ));
        let auth_runtime: SharedAuthRuntime = auth_manager;
        Self {
            state: Arc::new(ThreadServiceState {
                restart_prepare_gate: Arc::new(RestartPrepareGate::new()),
                threads: Arc::new(RwLock::new(HashMap::new())),
                resumed_thread_materializations: std::sync::Mutex::new(HashSet::new()),
                #[cfg(test)]
                resume_before_claim_hook: std::sync::Mutex::new(None),
                #[cfg(test)]
                spawn_permit_hook: std::sync::Mutex::new(None),
                external_live_threads: Arc::new(RwLock::new(HashMap::new())),
                external_agents: SharedExternalAgentRegistry::default(),
                thread_created_tx,
                model_service,
                model_transport_state,
                provider_auth_manager,
                environment_manager,
                skill_service,
                plugin_runtime,
                mcp_service: Arc::new(mcp_service::McpService::new(Arc::new(
                    approval_service::ApprovalService,
                ))),
                mcp_auth_runtime: Arc::new(mcp_service::DefaultMcpAuthRuntime),
                mcp_connection_runtime_factory: Arc::new(
                    mcp_service::DefaultMcpConnectionRuntimeFactory,
                ),
                api_runtime_factory: Arc::new(DisabledApiRuntimeFactory),
                network_proxy_runtime_factory: Arc::new(
                    codex_network_proxy::DefaultNetworkProxyRuntimeFactory,
                ),
                sandbox_runtime: Arc::new(DisabledSandboxRuntime),
                command_service_api: Arc::new(command_service::CommandService::new()),
                session_telemetry_factory: Arc::new(DisabledSessionTelemetryFactory),
                hook_runtime_factory: Arc::new(DisabledHookRuntimeFactory),
                memory_tool_developer_instructions_provider: Arc::new(
                    DisabledMemoryToolDeveloperInstructionsProvider,
                ),
                extensions: empty_extension_registry(),
                thread_store,
                live_thread_factory,
                root_agent_registry: Arc::new(AgentRegistry::default()),
                attestation_provider: None,
                auth_runtime,
                session_source: SessionSource::Exec,
                terminal_type: StdRwLock::new(DEFAULT_TERMINAL_TYPE.to_string()),
                installation_id,
                analytics_events_client: None,
                state_db,
                active_event_subscriptions: Arc::new(ActiveEventSubscriptionTracker::default()),
                model_provider_factory,
                code_mode_runtime_factory: Arc::new(
                    codex_code_mode_api::DisabledCodeModeRuntimeFactory,
                ),
                approval_service: Arc::new(approval_service::ApprovalService),
                goal_service: Arc::new(goal_service::GoalService),
                openai_file_uploader: Arc::new(DisabledOpenAiFileUploader),
                exec_policy_loader: Arc::new(EmptyExecPolicyLoader),
                tool_service: Arc::new(crate::test_support::DisabledToolServiceForTests),
                ops_log: should_use_test_thread_service_behavior()
                    .then(|| Arc::new(std::sync::Mutex::new(Vec::new()))),
            }),
        }
    }

    pub fn session_source(&self) -> SessionSource {
        self.state.session_source.clone()
    }

    pub fn with_terminal_type(self, terminal_type: impl Into<String>) -> Self {
        self.state.set_terminal_type(terminal_type.into());
        self
    }

    pub fn active_event_subscriptions(&self) -> Arc<ActiveEventSubscriptionTracker> {
        Arc::clone(&self.state.active_event_subscriptions)
    }

    pub async fn maybe_notify_parent_of_final_status(&self, thread_id: ThreadId) {
        let Ok(thread) = self.state.get_thread(thread_id).await else {
            return;
        };
        Box::pin(
            thread
                .codex
                .session
                .maybe_notify_parent_of_final_status_for_current_source(),
        )
        .await;
    }

    pub fn auth_runtime(&self) -> SharedAuthRuntime {
        self.state.auth_runtime.clone()
    }

    pub fn skill_service(&self) -> SharedSkillServiceApi {
        self.state.skill_service.clone()
    }

    pub fn plugin_runtime(&self) -> SharedPluginRuntime {
        self.state.plugin_runtime.clone()
    }

    pub fn mcp_service(&self) -> Arc<dyn McpServiceApi> {
        self.state.mcp_service.clone()
    }

    pub fn environment_provider(&self) -> Arc<dyn ExecEnvironmentProvider> {
        self.state.environment_manager.clone()
    }

    pub fn default_environment_selections(
        &self,
        cwd: &AbsolutePathBuf,
    ) -> Vec<TurnEnvironmentSelection> {
        default_thread_environment_selections(self.state.environment_manager.as_ref(), cwd)
    }

    pub fn validate_environment_selections(
        &self,
        environments: &[TurnEnvironmentSelection],
    ) -> CodexResult<()> {
        resolve_environment_selections(self.state.environment_manager.as_ref(), environments)
            .map(|_| ())
    }

    pub fn model_service(&self) -> SharedModelServiceApi {
        Arc::clone(&self.state.model_service)
    }

    pub async fn list_models(&self, refresh: ModelCatalogRefresh) -> Vec<ModelPreset> {
        self.state
            .model_service
            .list_models(ListModelsRequest {
                include_hidden: true,
                refresh,
            })
            .await
            .unwrap_or_default()
    }

    pub async fn list_models_for_provider(
        &self,
        config: &Config,
        provider_id: &str,
        provider_info: ModelProviderInfo,
        model_catalog: Option<ModelsResponse>,
        refresh: ModelCatalogRefresh,
    ) -> Vec<ModelPreset> {
        let mut config = config.clone();
        config.model_provider = provider_info;
        config.model_catalog = model_catalog;
        let model_service = ModelService::from_runtime_deps(ModelServiceRuntimeDeps {
            codex_home: config.codex_home.to_path_buf(),
            config_model_catalog: config.model_catalog.clone(),
            api_runtime_factory: Arc::clone(&self.state.api_runtime_factory),
            provider_auth_manager: self.state.provider_auth_manager.clone(),
            model_provider_factory: Arc::clone(&self.state.model_provider_factory),
            default_provider_id: Some(provider_id.to_string()),
            default_provider: Some(config.model_provider.clone()),
            providers_by_id: config.model_providers.clone(),
            model_metadata_overrides: config.to_models_manager_config().model_metadata_overrides,
            model_supports_reasoning_summaries: config.model_supports_reasoning_summaries,
            attestation_provider: self.state.attestation_provider.clone(),
        });
        model_service
            .list_models(ListModelsRequest {
                include_hidden: true,
                refresh,
            })
            .await
            .unwrap_or_default()
    }

    pub fn list_collaboration_modes(&self) -> Vec<CollaborationModeMask> {
        self.state.model_service.list_collaboration_modes()
    }

    pub async fn list_thread_ids(&self) -> Vec<ThreadId> {
        self.state.list_thread_ids().await
    }

    pub fn subscribe_thread_created(&self) -> broadcast::Receiver<ThreadCreatedEvent> {
        self.state.thread_created_tx.subscribe()
    }

    pub async fn get_thread(&self, thread_id: ThreadId) -> CodexResult<Arc<CodexThread>> {
        self.state.get_thread(thread_id).await
    }

    pub async fn live_terminal_commands(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<Vec<command_service_api::RunningCommandSnapshot>> {
        Ok(self
            .get_thread(thread_id)
            .await?
            .running_terminal_commands()
            .await)
    }

    pub async fn write_live_terminal(
        &self,
        thread_id: ThreadId,
        process_id: i32,
        expected_call_id: &str,
        input: Vec<u8>,
    ) -> CodexResult<()> {
        self.get_thread(thread_id)
            .await?
            .write_terminal_bytes(process_id, expected_call_id, input)
            .await
            .map_err(|err| CodexErr::InvalidRequest(err.to_string()))
    }

    pub async fn resize_live_terminal(
        &self,
        thread_id: ThreadId,
        process_id: i32,
        expected_call_id: &str,
        rows: u16,
        cols: u16,
    ) -> CodexResult<()> {
        self.get_thread(thread_id)
            .await?
            .resize_terminal(process_id, expected_call_id, rows, cols)
            .await
            .map_err(|err| CodexErr::InvalidRequest(err.to_string()))
    }

    pub async fn terminate_live_terminal(
        &self,
        thread_id: ThreadId,
        process_id: i32,
        expected_call_id: &str,
    ) -> CodexResult<()> {
        self.get_thread(thread_id)
            .await?
            .terminate_terminal(process_id, expected_call_id)
            .await
            .map_err(|err| CodexErr::InvalidRequest(err.to_string()))
    }

    pub async fn live_thread_config(&self, thread_id: ThreadId) -> CodexResult<Arc<Config>> {
        let thread = self.state.get_thread(thread_id).await?;
        Ok(thread.config().await)
    }

    pub async fn refresh_live_threads_runtime_config(&self, next_config: Config) {
        for thread_id in self.state.list_thread_ids().await {
            let Ok(thread) = self.state.get_thread(thread_id).await else {
                continue;
            };
            thread.refresh_runtime_config(next_config.clone()).await;
        }
    }

    pub async fn read_thread_mcp_resource(
        &self,
        thread_id: ThreadId,
        server: &str,
        uri: &str,
    ) -> anyhow::Result<serde_json::Value> {
        let thread = self.state.get_thread(thread_id).await?;
        thread.read_mcp_resource(server, uri).await
    }

    pub async fn call_thread_mcp_tool(
        &self,
        thread_id: ThreadId,
        server: &str,
        tool: &str,
        arguments: Option<serde_json::Value>,
        meta: Option<serde_json::Value>,
    ) -> anyhow::Result<CallToolResult> {
        let thread = self.state.get_thread(thread_id).await?;
        thread.call_mcp_tool(server, tool, arguments, meta).await
    }

    pub async fn inject_thread_conversation_items(
        &self,
        thread_id: ThreadId,
        items: Vec<ResponseItem>,
    ) -> CodexResult<()> {
        let thread = self.state.get_thread(thread_id).await?;
        thread.inject_conversation_items(items).await
    }

    pub async fn steer_thread_input(
        &self,
        thread_id: ThreadId,
        input: Vec<UserInput>,
        expected_turn_id: Option<&str>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> CodexResult<Result<String, SteerInputError>> {
        let thread = self.state.get_thread(thread_id).await?;
        Ok(thread
            .steer_input(input, expected_turn_id, responsesapi_client_metadata)
            .await)
    }

    pub async fn read_thread(&self, params: ReadThreadParams) -> CodexResult<StoredThread> {
        self.state.read_stored_thread(params).await
    }

    pub async fn read_thread_subscriptions(
        &self,
        thread_id: ThreadId,
        include_archived: bool,
    ) -> CodexResult<Option<Vec<protocol::subscriptions::PersistedSubscription>>> {
        self.state
            .thread_store
            .read_thread_subscriptions(thread_id, include_archived)
            .await
            .map_err(|err| match err {
                ThreadStoreError::ThreadNotFound { thread_id } => {
                    CodexErr::ThreadNotFound(thread_id)
                }
                err => CodexErr::Fatal(format!(
                    "failed to read thread subscriptions for {thread_id}: {err}"
                )),
            })
    }

    pub async fn persisted_external_thread_facts(
        &self,
        selector: PersistedThreadProviderFactsSelector,
    ) -> CodexResult<Option<PersistedExternalThreadFacts>> {
        self.state.persisted_external_thread_facts(selector).await
    }

    /// Updates metadata for loaded and cold threads through one entrypoint.
    ///
    /// Loaded threads route through `CodexThread`/`LiveThread`, so metadata changes stay ordered
    /// with live rollout writes. Cold threads go directly to the store, which owns unloaded JSONL
    /// compatibility and SQLite metadata updates.
    pub async fn update_thread_metadata(
        &self,
        thread_id: ThreadId,
        patch: ThreadMetadataPatch,
        include_archived: bool,
    ) -> CodexResult<StoredThread> {
        if let Ok(thread) = self.get_thread(thread_id).await {
            if thread.config_snapshot().await.ephemeral {
                return Err(CodexErr::InvalidRequest(format!(
                    "ephemeral thread does not support metadata updates: {thread_id}"
                )));
            }
            return thread
                .update_thread_metadata(patch, include_archived)
                .await
                .map_err(|err| thread_store_metadata_update_error(thread_id, err));
        }
        let stored_thread = self
            .state
            .thread_store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch,
                include_archived,
            })
            .await
            .map_err(|err| match err {
                ThreadStoreError::ThreadNotFound { thread_id } => {
                    CodexErr::ThreadNotFound(thread_id)
                }
                err => thread_store_metadata_update_error(thread_id, err),
            })?;
        if let Some(record) = self
            .state
            .external_live_threads
            .write()
            .await
            .get_mut(&thread_id)
        {
            record.presentation =
                crate::live_thread_presentation::presentation_from_stored_thread(&stored_thread);
        }
        Ok(stored_thread)
    }

    pub async fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: String,
        include_archived: bool,
    ) -> CodexResult<thread_store_api::ThreadTitleUpdate> {
        if let Ok(thread) = self.get_thread(thread_id).await {
            if thread.config_snapshot().await.ephemeral {
                return Err(CodexErr::InvalidRequest(format!(
                    "ephemeral thread does not support metadata updates: {thread_id}"
                )));
            }
            return thread
                .set_thread_title_if_absent(title, include_archived)
                .await
                .map_err(|err| thread_store_metadata_update_error(thread_id, err));
        }
        let update = self
            .state
            .thread_store
            .set_thread_title_if_absent(thread_id, title, include_archived)
            .await
            .map_err(|err| match err {
                ThreadStoreError::ThreadNotFound { thread_id } => {
                    CodexErr::ThreadNotFound(thread_id)
                }
                err => thread_store_metadata_update_error(thread_id, err),
            })?;
        if let Some(record) = self
            .state
            .external_live_threads
            .write()
            .await
            .get_mut(&thread_id)
        {
            record.presentation =
                crate::live_thread_presentation::presentation_from_stored_thread(&update.thread);
        }
        Ok(update)
    }

    /// List `thread_id` plus all known descendants in its spawn subtree.
    pub async fn list_agent_subtree_thread_ids(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<Vec<ThreadId>> {
        self.agent_control()
            .list_agent_subtree_thread_ids(thread_id)
            .await
    }

    pub async fn start_thread(&self, config: Config) -> CodexResult<NewThread> {
        // Box delegated thread-spawn futures so these convenience wrappers do
        // not inline the full spawn path into every caller's async state.
        Box::pin(self.start_thread_with_tools(
            config,
            Vec::new(),
            /*persist_extended_history*/ false,
        ))
        .await
    }

    pub async fn start_thread_with_tools(
        &self,
        config: Config,
        dynamic_tools: Vec<protocol::dynamic_tools::DynamicToolSpec>,
        persist_extended_history: bool,
    ) -> CodexResult<NewThread> {
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        Box::pin(self.start_thread_with_options(StartThreadOptions {
            config,
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: None,
            dynamic_tools,
            persist_extended_history,
            metrics_service_name: None,
            parent_trace: None,
            environments,
        }))
        .await
    }

    pub async fn start_thread_with_options(
        &self,
        options: StartThreadOptions,
    ) -> CodexResult<NewThread> {
        self.start_thread_with_options_and_root_mode(options, None)
            .await
    }

    pub(crate) async fn start_thread_with_options_and_root_mode(
        &self,
        options: StartThreadOptions,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> CodexResult<NewThread> {
        self.start_thread_with_options_root_mode_and_prewarm(
            options,
            root_thread_mode,
            crate::StartupPrewarmPolicy::Schedule,
            None,
        )
        .await
    }

    async fn start_thread_with_options_root_mode_and_prewarm(
        &self,
        options: StartThreadOptions,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        mut timings: Option<&mut thread_service_api::RestoreTimings>,
    ) -> CodexResult<NewThread> {
        // Cold-restore sub-laps. Each clock is read only when the caller passed
        // a sink (i.e. under the existing phase-timing gate), so a normal
        // install never reads a clock here.
        let resume_probe_started = timings.as_ref().map(|_| std::time::Instant::now());
        if let Some(new_thread) = self
            .state
            .resume_live_thread_if_running(&options.initial_history)
            .await?
        {
            if let (Some(timings), Some(started)) = (timings.as_deref_mut(), resume_probe_started) {
                timings.resume_probe = Some(started.elapsed());
            }
            return Ok(new_thread);
        }
        #[cfg(test)]
        self.state.pause_resume_before_claim_for_test().await;
        let _resumed_thread_materialization = self
            .state
            .reserve_resumed_thread_materialization(&options.initial_history)?;
        if let Some(new_thread) = self
            .state
            .resume_live_thread_if_running(&options.initial_history)
            .await?
        {
            if let (Some(timings), Some(started)) = (timings.as_deref_mut(), resume_probe_started) {
                timings.resume_probe = Some(started.elapsed());
            }
            return Ok(new_thread);
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), resume_probe_started) {
            timings.resume_probe = Some(started.elapsed());
        }
        let prepare_started = timings.as_ref().map(|_| std::time::Instant::now());
        let session_source = options
            .session_source
            .unwrap_or_else(|| self.state.session_source.clone());
        let thread_source = options
            .thread_source
            .or_else(|| options.initial_history.get_resumed_thread_source());
        let agent_metadata = agent_metadata_for_materialization(
            &options.config,
            &session_source,
            root_thread_mode,
            options.agent_metadata,
        );
        let root_agent_metadata = agent_metadata.clone();
        let expected_thread_id = match &options.initial_history {
            InitialHistory::Resumed(history) => Some(history.conversation_id),
            InitialHistory::New | InitialHistory::Cleared | InitialHistory::Forked(_) => None,
        };
        let mut agent_path_reservation = agent_metadata
            .as_ref()
            .and_then(|metadata| metadata.agent_path.as_ref())
            .map(|agent_path| {
                self.agent_control()
                    .reserve_root_scope_agent_path(agent_path)
            })
            .transpose()?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), prepare_started) {
            timings.resume_prepare = Some(started.elapsed());
        }
        let agent_path_started = timings.as_ref().map(|_| std::time::Instant::now());
        if let Some(agent_path) = agent_metadata
            .as_ref()
            .and_then(|metadata| metadata.agent_path.as_ref())
        {
            self.agent_control()
                .ensure_persisted_agent_path_materialization(agent_path, expected_thread_id)
                .await?;
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), agent_path_started) {
            timings.agent_path_materialization = Some(started.elapsed());
        }
        let materialized_cwd = options.config.cwd.to_path_buf();
        // Ephemeral roots already carry identity in their session configuration
        // and registry; they intentionally have no durable LiveThread handle.
        let persist_root_metadata = !options.config.ephemeral
            && (agent_metadata.is_some() || root_thread_mode.is_some());
        let spawn_thread_started = timings.as_ref().map(|_| std::time::Instant::now());
        let new_thread = Box::pin(self.state.spawn_thread_with_source(
            options.config,
            options.initial_history,
            self.agent_control(),
            session_source,
            root_agent_metadata,
            root_thread_mode,
            thread_source,
            options.dynamic_tools,
            options.persist_extended_history,
            options.metrics_service_name,
            /*inherited_shell_snapshot*/ None,
            /*inherited_exec_policy*/ None,
            options.parent_trace,
            options.environments,
            /*user_shell_override*/ None,
            startup_prewarm_policy,
            timings.as_deref_mut(),
        ))
        .await?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), spawn_thread_started) {
            timings.spawn_thread = Some(started.elapsed());
        }
        let persist_metadata_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut agent_metadata = agent_metadata;
        if let Some(agent_metadata) = agent_metadata.as_mut() {
            agent_metadata.agent_id = Some(new_thread.thread_id);
        }
        if persist_root_metadata {
            if let Err(err) = new_thread
                .thread
                .update_thread_metadata(
                    ThreadMetadataPatch {
                        root_thread_mode,
                        agent_role: agent_metadata
                            .as_ref()
                            .map(|metadata| metadata.agent_role.clone()),
                        agent_path: agent_metadata
                            .as_ref()
                            .map(|metadata| metadata.agent_path.clone().map(Into::into)),
                        cwd: Some(materialized_cwd),
                        ..Default::default()
                    },
                    /*include_archived*/ false,
                )
                .await
            {
                let _ = self.state.shutdown_live_thread(new_thread.thread_id).await;
                self.state.remove_live_thread(new_thread.thread_id).await;
                return Err(CodexErr::Fatal(format!(
                    "failed to persist root agent metadata: {err}"
                )));
            }
        }
        if let Some(agent_metadata) = agent_metadata {
            if let Some(reservation) = agent_path_reservation.take() {
                reservation.commit(agent_metadata)?;
            } else {
                self.agent_control()
                    .register_root_scope_agent_metadata(agent_metadata)?;
            }
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), persist_metadata_started) {
            timings.persist_metadata = Some(started.elapsed());
        }
        Ok(new_thread)
    }

    /// Fork a loaded live thread after first materializing and flushing its latest rollout.
    pub async fn fork_live_thread_from_current_history<S>(
        &self,
        forked_from_thread_id: ThreadId,
        snapshot: S,
        config: Config,
        session_source: Option<SessionSource>,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread>
    where
        S: Into<ForkSnapshot>,
    {
        let fork_source = self.get_thread(forked_from_thread_id).await?;
        fork_source.ensure_rollout_materialized().await;
        fork_source.flush_rollout().await?;
        let stored_thread = self
            .state
            .thread_store
            .read_thread(ReadThreadParams {
                thread_id: forked_from_thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to read fork source {forked_from_thread_id}: {err}"
                ))
            })?;
        let root_thread_mode = stored_thread.root_thread_mode;
        let history = stored_thread_to_initial_history(stored_thread, fork_source.rollout_path())?;
        self.fork_thread_with_initial_history(
            snapshot.into(),
            config,
            history,
            session_source,
            /*agent_metadata*/ None,
            root_thread_mode,
            thread_source,
            persist_extended_history,
            parent_trace,
        )
        .await
    }

    pub async fn resume_thread_from_rollout(
        &self,
        config: Config,
        rollout_path: PathBuf,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        let initial_history = self.initial_history_from_rollout_path(rollout_path).await?;
        Box::pin(self.resume_thread_with_history(
            config,
            initial_history,
            /*persist_extended_history*/ false,
            parent_trace,
        ))
        .await
    }

    pub async fn resume_thread_with_history(
        &self,
        config: Config,
        initial_history: InitialHistory,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        self.resume_thread_with_history_and_root_mode(
            config,
            initial_history,
            None,
            persist_extended_history,
            parent_trace,
        )
        .await
    }

    pub(crate) async fn resume_thread_with_history_and_root_mode(
        &self,
        config: Config,
        initial_history: InitialHistory,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        let thread_source = initial_history.get_resumed_thread_source();
        Box::pin(self.start_thread_with_options_and_root_mode(
            StartThreadOptions {
                config,
                initial_history,
                session_source: None,
                agent_metadata: None,
                thread_source,
                dynamic_tools: Vec::new(),
                persist_extended_history,
                metrics_service_name: None,
                parent_trace,
                environments,
            },
            root_thread_mode,
        ))
        .await
    }

    pub async fn resume_thread_with_history_and_source(
        &self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        self.resume_thread_with_history_source_and_agent_metadata(
            config,
            initial_history,
            session_source,
            None,
            parent_trace,
        )
        .await
    }

    pub async fn resume_thread_with_history_source_and_agent_metadata(
        &self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        self.resume_thread_with_history_source_agent_metadata_and_root_mode(
            config,
            initial_history,
            session_source,
            agent_metadata,
            None,
            parent_trace,
        )
        .await
    }

    pub(crate) async fn resume_thread_with_history_source_agent_metadata_and_root_mode(
        &self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        self.resume_thread_with_history_source_agent_metadata_root_mode_and_prewarm(
            config,
            initial_history,
            session_source,
            agent_metadata,
            root_thread_mode,
            parent_trace,
            crate::StartupPrewarmPolicy::Schedule,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn resume_thread_with_history_source_agent_metadata_root_mode_and_prewarm(
        &self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        mut timings: Option<&mut thread_service_api::RestoreTimings>,
    ) -> CodexResult<NewThread> {
        let preamble_started = timings.as_ref().map(|_| std::time::Instant::now());
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        let thread_source = initial_history.get_resumed_thread_source();
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), preamble_started) {
            timings.resume_preamble = Some(started.elapsed());
        }
        Box::pin(self.start_thread_with_options_root_mode_and_prewarm(
            StartThreadOptions {
                config,
                initial_history,
                session_source: Some(session_source),
                agent_metadata,
                thread_source,
                dynamic_tools: Vec::new(),
                persist_extended_history: false,
                metrics_service_name: None,
                parent_trace,
                environments,
            },
            root_thread_mode,
            startup_prewarm_policy,
            timings,
        ))
        .await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) async fn start_thread_with_user_shell_override_for_tests(
        &self,
        config: Config,
        user_shell_override: crate::runtime_shell_model::Shell,
    ) -> CodexResult<NewThread> {
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        Box::pin(self.state.spawn_thread(
            config,
            InitialHistory::New,
            self.agent_control(),
            /*thread_source*/ None,
            Vec::new(),
            /*persist_extended_history*/ false,
            /*metrics_service_name*/ None,
            /*parent_trace*/ None,
            environments,
            /*user_shell_override*/ Some(user_shell_override),
            crate::StartupPrewarmPolicy::Schedule,
        ))
        .await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) async fn resume_thread_from_rollout_with_user_shell_override_for_tests(
        &self,
        config: Config,
        rollout_path: PathBuf,
        user_shell_override: crate::runtime_shell_model::Shell,
    ) -> CodexResult<NewThread> {
        self.resume_thread_from_rollout_with_policy_inner(
            config,
            rollout_path,
            Some(user_shell_override),
            crate::StartupPrewarmPolicy::Schedule,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn resume_thread_from_rollout_with_prewarm_policy_for_tests(
        &self,
        config: Config,
        rollout_path: PathBuf,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
    ) -> CodexResult<NewThread> {
        self.resume_thread_from_rollout_with_policy_inner(
            config,
            rollout_path,
            /*user_shell_override*/ None,
            startup_prewarm_policy,
        )
        .await
    }

    #[cfg(any(test, feature = "test-support"))]
    async fn resume_thread_from_rollout_with_policy_inner(
        &self,
        config: Config,
        rollout_path: PathBuf,
        user_shell_override: Option<crate::runtime_shell_model::Shell>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
    ) -> CodexResult<NewThread> {
        let initial_history = self.initial_history_from_rollout_path(rollout_path).await?;
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        let thread_source = initial_history.get_resumed_thread_source();
        Box::pin(self.state.spawn_thread(
            config,
            initial_history,
            self.agent_control(),
            thread_source,
            Vec::new(),
            /*persist_extended_history*/ false,
            /*metrics_service_name*/ None,
            /*parent_trace*/ None,
            environments,
            user_shell_override,
            startup_prewarm_policy,
        ))
        .await
    }

    /// Removes the thread from the manager's internal map, though the thread is stored
    /// as `Arc<CodexThread>`, it is possible that other references to it exist elsewhere.
    /// Returns the thread if the thread was found and removed.
    pub async fn remove_thread(&self, thread_id: &ThreadId) -> Option<Arc<CodexThread>> {
        let removed = self.state.threads.write().await.remove(thread_id);
        if removed.is_some() {
            self.state
                .root_agent_registry
                .release_uncounted_thread_metadata(*thread_id);
        }
        removed
    }

    pub async fn remove_live_thread(&self, thread_id: ThreadId) -> bool {
        self.state.remove_live_thread(thread_id).await
    }

    pub async fn shutdown_live_thread(&self, thread_id: ThreadId) -> CodexResult<String> {
        if self.live_external_thread_facts(thread_id).is_some() {
            return ExternalThreadRuntime::close_external_thread(self, thread_id).await;
        }
        self.state.shutdown_live_thread(thread_id).await
    }

    pub async fn start_external_root_thread(
        &self,
        config: Config,
        provider: SpawnAgentProvider,
    ) -> CodexResult<NewExternalRootThread> {
        let config = ExternalSpawnConfig::from_config(&config);
        self.start_external_root_thread_with_spawn_config(config, provider, None, None)
            .await
    }

    pub(crate) async fn start_external_root_thread_with_spawn_config(
        &self,
        config: ExternalSpawnConfig,
        provider: SpawnAgentProvider,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> CodexResult<NewExternalRootThread> {
        self.root_external_agent_control()
            .start_external_root_thread(
                config,
                provider,
                self.state.session_source.clone(),
                agent_metadata,
                root_thread_mode,
            )
            .await
    }

    pub async fn submit_external_input(
        &self,
        thread_id: ThreadId,
        input: thread_service_api::ExternalThreadInput,
    ) -> CodexResult<String> {
        self.agent_control()
            .send_external_input(thread_id, input)
            .await
    }

    pub fn has_external_root_thread(&self, thread_id: ThreadId) -> bool {
        self.root_external_agent_control()
            .has_external_root_thread(thread_id)
    }

    pub fn live_external_thread_facts(
        &self,
        thread_id: ThreadId,
    ) -> Option<thread_service_api::LiveExternalThreadFacts> {
        self.agent_control().live_external_thread_facts(thread_id)
    }

    pub async fn external_thread_input_route(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<ExternalThreadInputRoute> {
        if let Some(facts) = self.live_external_thread_facts(thread_id) {
            return Ok(ExternalThreadInputRoute::LiveExternal {
                thread_id: facts.thread_id,
                provider: facts.provider,
            });
        }
        if thread_service_api::LiveThreadInspectionRuntime::is_live_thread_loaded(self, thread_id)
            .await
        {
            return Ok(ExternalThreadInputRoute::NativeRequired);
        }
        if let Some((thread_id, provider_id)) = self
            .state
            .persisted_external_thread_route_facts(thread_id)
            .await?
        {
            return Ok(ExternalThreadInputRoute::PersistedExternal {
                thread_id,
                provider_id,
            });
        }
        Ok(ExternalThreadInputRoute::NativeRequired)
    }

    pub async fn close_external_thread(&self, thread_id: ThreadId) -> CodexResult<String> {
        self.agent_control().close_external_thread(thread_id).await
    }

    pub async fn live_thread_agent_status(&self, thread_id: ThreadId) -> CodexResult<AgentStatus> {
        self.state.live_thread_agent_status(thread_id).await
    }

    pub async fn live_thread_runtime_status(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<thread_service_api::ThreadRuntimeStatus> {
        self.state.live_thread_runtime_status(thread_id).await
    }

    pub async fn subscribe_live_thread_status(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<tokio::sync::watch::Receiver<AgentStatus>> {
        self.state.subscribe_live_thread_status(thread_id).await
    }

    /// Tries to shut down all tracked threads concurrently within the provided timeout.
    /// Threads that complete shutdown are removed from the manager; incomplete shutdowns
    /// remain tracked so callers can retry or inspect them later.
    pub async fn shutdown_all_threads_bounded(&self, timeout: Duration) -> ThreadShutdownReport {
        let mut report = self.state.shutdown_native_threads_bounded(timeout).await;
        let external_report = self
            .root_external_agent_control()
            .shutdown_all_live_external_threads_bounded(timeout)
            .await;
        merge_thread_shutdown_report(&mut report, external_report);
        sort_thread_shutdown_report(&mut report);
        report
    }

    pub async fn shutdown_for_runtime_restart(
        &self,
        request: thread_service_api::RuntimeRestartPrepareRequest,
    ) -> thread_service_api::RuntimeRestartPrepareReport {
        self.shutdown_for_runtime_restart_with_timeout(request, Duration::from_secs(10))
            .await
    }

    pub async fn shutdown_for_runtime_restart_with_observer(
        &self,
        request: thread_service_api::RuntimeRestartPrepareRequest,
        observer: Option<thread_service_api::RuntimeRestartInterruptionObserver>,
    ) -> thread_service_api::RuntimeRestartPrepareReport {
        let (report, _restart_shutdown_permit) =
            self.state.prepare_runtime_restart(request, observer).await;
        report
    }

    /// Failure recovery belongs to the live Host request, not to preparation.
    /// No session was torn down: settle only writes preparation actually started,
    /// release admission, then submit one new error input to the original thread.
    pub async fn report_runtime_restart_pending(
        &self,
        thread_id: ThreadId,
        call_id: String,
        message: String,
    ) -> CodexResult<()> {
        let origin = self.state.get_thread(thread_id).await?;
        origin.codex.session.deliver_event_raw(Event {
            id: call_id,
            msg: EventMsg::Error(protocol::protocol::ErrorEvent {
                message,
                codex_error_info: Some(protocol::protocol::CodexErrorInfo::Other),
            }),
        }).await;
        Ok(())
    }

    pub async fn notify_runtime_restart_failure(
        &self,
        thread_id: ThreadId,
        call_id: String,
        message: String,
    ) -> CodexResult<()> {
        let origin = self.state.get_thread(thread_id).await?;
        origin.codex.session.deliver_event_raw(Event {
            id: call_id.clone(),
            msg: EventMsg::Error(protocol::protocol::ErrorEvent {
                message: format!("Runtime restart failed: {message}. Waiting for pending persistence to settle."),
                codex_error_info: Some(protocol::protocol::CodexErrorInfo::Other),
            }),
        }).await;
        let guard = Arc::clone(&self.state.restart_prepare_gate.lock)
            .write_owned()
            .await;
        let pending = self.state.restart_prepare_gate.accepted_operations.lock().await
            .values().cloned().collect::<Vec<_>>();
        for (thread, operation_id) in pending {
            let mut completion = thread.codex.session.runtime_restart_operation_settled.subscribe();
            loop {
                if completion.borrow().as_ref() == Some(&operation_id) {
                    break;
                }
                tokio::select! {
                    changed = completion.changed() => {
                        if changed.is_err() { break; }
                    }
                    _ = thread.wait_until_terminated() => break,
                }
            }
        }
        let threads = self.state.threads.read().await.values().cloned().collect::<Vec<_>>();
        for thread in threads {
            // Errors are settled outcomes. Do not retry preparation or require a
            // successful checkpoint merely to restore the notification route.
            let _ = thread.codex.session.join_code_mode_output_commit().await;
            let _ = thread.codex.session.flush_rollout().await;
        }

        let text = format!("Runtime restart request {call_id} failed: {message}. The original process is still running; this is a new failure notification, not a replay of the previous input.");
        let items = vec![protocol::user_input::UserInput::Text { text, text_elements: Vec::new() }];
        let projected = codex_model_input::project_user_input(items.clone());
        let should_start = origin.codex.session.enqueue_async_input(crate::PendingInputItem::user_message(
            items, projected.response_input_item.into(), projected.model_input_provenance,
        )).await;
        self.state.restart_prepare_gate.pending_turns.lock().await.clear();
        self.state.restart_prepare_gate.accepted_operations.lock().await.clear();
        self.state.restart_prepare_gate.closed.store(false, Ordering::Release);
        drop(guard);
        if should_start {
            origin.codex.session.maybe_start_turn_for_pending_work().await;
        }
        Ok(())
    }

    async fn shutdown_for_runtime_restart_with_timeout(
        &self,
        request: thread_service_api::RuntimeRestartPrepareRequest,
        _timeout: Duration,
    ) -> thread_service_api::RuntimeRestartPrepareReport {
        let (report, _restart_shutdown_permit) =
            self.state.prepare_runtime_restart(request, None).await;
        report
    }

    pub async fn shutdown_all_threads_for_runtime_teardown_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let mut report = self.state.shutdown_native_threads_bounded(timeout).await;
        let external_report = self
            .root_external_agent_control()
            .shutdown_all_live_external_threads_for_runtime_teardown_bounded(timeout)
            .await;
        merge_thread_shutdown_report(&mut report, external_report);
        sort_thread_shutdown_report(&mut report);
        report
    }

    async fn shutdown_all_threads_for_runtime_restart_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let mut report = self
            .state
            .shutdown_native_threads_for_runtime_restart_bounded(timeout)
            .await;
        let external_report = self
            .root_external_agent_control()
            .shutdown_all_live_external_threads_for_runtime_teardown_bounded(timeout)
            .await;
        merge_thread_shutdown_report(&mut report, external_report);
        sort_thread_shutdown_report(&mut report);
        report
    }

    /// Fork an existing thread by snapshotting rollout history according to
    /// `snapshot` and starting a new thread with identical configuration
    /// (unless overridden by the caller's `config`). The new thread will have
    /// a fresh id.
    pub async fn fork_thread<S>(
        &self,
        snapshot: S,
        config: Config,
        path: PathBuf,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread>
    where
        S: Into<ForkSnapshot>,
    {
        let snapshot = snapshot.into();
        let history = self.initial_history_from_rollout_path(path).await?;
        self.fork_thread_from_history(
            snapshot,
            config,
            history,
            /*agent_metadata*/ None,
            /*root_thread_mode*/ None,
            thread_source,
            persist_extended_history,
            parent_trace,
        )
        .await
    }

    async fn initial_history_from_rollout_path(
        &self,
        rollout_path: PathBuf,
    ) -> CodexResult<InitialHistory> {
        let requested_rollout_path = rollout_path.clone();
        let stored_thread = self
            .state
            .thread_store
            .read_thread_by_rollout_path(ReadThreadByRolloutPathParams {
                rollout_path,
                include_archived: true,
                include_history: true,
            })
            .await
            .map_err(thread_store_rollout_read_error)?;
        stored_thread_to_initial_history(stored_thread, Some(requested_rollout_path))
    }

    /// Fork an existing thread from already-loaded store history.
    pub async fn fork_thread_from_history<S>(
        &self,
        snapshot: S,
        config: Config,
        history: InitialHistory,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread>
    where
        S: Into<ForkSnapshot>,
    {
        self.fork_thread_with_initial_history(
            snapshot.into(),
            config,
            history,
            /*session_source*/ None,
            agent_metadata,
            root_thread_mode,
            thread_source,
            persist_extended_history,
            parent_trace,
        )
        .await
    }

    async fn fork_thread_with_initial_history(
        &self,
        snapshot: ForkSnapshot,
        config: Config,
        history: InitialHistory,
        session_source: Option<SessionSource>,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> CodexResult<NewThread> {
        let interrupted_marker = interrupted_turn_history_marker_from_config(&config);
        let history = fork_history_from_snapshot(snapshot, history, interrupted_marker);
        let environments = default_thread_environment_selections(
            self.state.environment_manager.as_ref(),
            &config.cwd,
        );
        Box::pin(self.start_thread_with_options_and_root_mode(
            StartThreadOptions {
                config,
                initial_history: history,
                session_source,
                agent_metadata,
                thread_source,
                dynamic_tools: Vec::new(),
                persist_extended_history,
                metrics_service_name: None,
                parent_trace,
                environments,
            },
            root_thread_mode,
        ))
        .await
    }

    pub(crate) fn agent_control(&self) -> AgentControl {
        AgentControl::new_with_external_registry(
            Arc::downgrade(&self.state),
            Arc::clone(&self.state.root_agent_registry),
            self.state.external_agents.clone(),
        )
    }

    fn root_external_agent_control(&self) -> AgentControl {
        self.agent_control()
    }

    #[cfg(test)]
    pub(crate) fn root_external_agent_control_for_tests(&self) -> AgentControl {
        self.root_external_agent_control()
    }

    #[cfg(test)]
    pub(crate) fn captured_ops(&self) -> Vec<(ThreadId, Op)> {
        self.state
            .ops_log
            .as_ref()
            .and_then(|ops_log| ops_log.lock().ok().map(|log| log.clone()))
            .unwrap_or_default()
    }
}

impl ThreadServiceState {
    pub(crate) async fn acquire_runtime_restart_permit(&self) -> CodexResult<RuntimeRestartPermit> {
        self.restart_prepare_gate.acquire().await
    }

    pub(crate) async fn acquire_runtime_restart_completion_permit(&self) -> RuntimeRestartPermit {
        // Existing tasks may finish while prepare drains in-flight scheduling.
        // Once prepare owns the write guard they wait, cancellably, for its outcome.
        RuntimeRestartPermit {
            _guard: RuntimeRestartGuard::Exclusive(
                Arc::clone(&self.restart_prepare_gate.lock)
                    .write_owned()
                    .await,
            ),
        }
    }

    async fn shutdown_for_runtime_restart_with_timeout(
        &self,
        request: thread_service_api::RuntimeRestartPrepareRequest,
        _timeout: Duration,
    ) -> thread_service_api::RuntimeRestartPrepareReport {
        let (report, _restart_shutdown_permit) = self.prepare_runtime_restart(request, None).await;
        report
    }

    async fn prepare_runtime_restart(
        &self,
        _request: thread_service_api::RuntimeRestartPrepareRequest,
        observer: Option<thread_service_api::RuntimeRestartInterruptionObserver>,
    ) -> (
        thread_service_api::RuntimeRestartPrepareReport,
        Option<RuntimeRestartPermit>,
    ) {
        use thread_service_api::RuntimeRestartPrepareStatus;

        let observed_closed = self
            .restart_prepare_gate
            .closed
            .swap(true, Ordering::AcqRel);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let Ok(drained) = tokio::time::timeout_at(
            deadline,
            Arc::clone(&self.restart_prepare_gate.lock).write_owned(),
        )
        .await
        else {
            if !observed_closed {
                self.restart_prepare_gate
                    .closed
                    .store(false, Ordering::Release);
            }
            return (
                thread_service_api::RuntimeRestartPrepareReport {
                    status: RuntimeRestartPrepareStatus::Blocked,
                    reason: Some("admission stage: timed out draining in-flight scheduling".into()),
                },
                None,
            );
        };
        let restart_shutdown_permit = RuntimeRestartPermit {
            _guard: RuntimeRestartGuard::Exclusive(drained),
        };
        let fresh = if self.restart_prepare_gate.closed.load(Ordering::Acquire) {
            !observed_closed
        } else {
            self.restart_prepare_gate
                .closed
                .store(true, Ordering::Release);
            true
        };
        let retrying_persistence = !self
            .restart_prepare_gate
            .pending_turns
            .lock()
            .await
            .is_empty();

        if !fresh && !retrying_persistence {
            let has_live_native = !self.threads.read().await.is_empty();
            let has_live_external = !self.external_live_threads.read().await.is_empty();
            if !has_live_native && !has_live_external {
                return (
                    thread_service_api::RuntimeRestartPrepareReport {
                        status: RuntimeRestartPrepareStatus::Blocked,
                        reason: Some("admission stage: no loaded runtime remains to prepare".into()),
                    },
                    Some(restart_shutdown_permit),
                );
            }
        }

        let external = self.external_live_threads.read().await;
        let has_active_external = external.iter().any(|(_, record)| {
            matches!(
                record.status,
                AgentStatus::PendingInit | AgentStatus::Running
            )
        });
        drop(external);
        if has_active_external {
            if fresh {
                self.restart_prepare_gate
                    .closed
                    .store(false, Ordering::Release);
            }
            return (
                thread_service_api::RuntimeRestartPrepareReport {
                    status: RuntimeRestartPrepareStatus::Blocked,
                    reason: Some("snapshot stage: an external agent is still active".into()),
                },
                None,
            );
        }

        if !retrying_persistence {
            let threads: Vec<_> = self
                .threads
                .read()
                .await
                .iter()
                .map(|(id, thread)| (*id, Arc::clone(thread)))
                .collect();
            let mut snapshots = Vec::new();
            for (thread_id, thread) in &threads {
                if let Some(turn_id) = thread.codex.session.active_turn_id().await {
                    snapshots.push((*thread_id, (Arc::clone(thread), turn_id)));
                }
            }
            self.restart_prepare_gate
                .pending_turns
                .lock()
                .await
                .extend(snapshots);
        }
        let pending_turns = self
            .restart_prepare_gate
            .pending_turns
            .lock()
            .await
            .iter()
            .map(|(thread_id, (thread, turn_id))| (*thread_id, Arc::clone(thread), turn_id.clone()))
            .collect::<Vec<_>>();
        // Dispatch every snapshot before waiting for any session's persistence or
        // teardown. One slow teardown must not starve the other interruption ops.
        let mut submitted = Vec::with_capacity(pending_turns.len());
        let mut dispatch_failed = false;
        let mut failures = Vec::new();
        for (thread_id, thread, turn_id) in pending_turns {
            let previous = self.restart_prepare_gate.accepted_operations.lock().await
                .get(&thread_id).map(|(_, id)| id.clone());
            if let Some(operation_id) = previous {
                if thread.codex.session.runtime_restart_operation_settled.borrow().as_ref() != Some(&operation_id) {
                    submitted.push((thread_id, thread, turn_id));
                    continue;
                }
                self.restart_prepare_gate.accepted_operations.lock().await.remove(&thread_id);
            }
            let acknowledged = thread.codex.session.runtime_restart_interruption.borrow()
                .as_ref().is_some_and(|(ack_turn, result)| ack_turn == &turn_id && result.is_ok());
            if acknowledged && !matches!(
                thread.codex.session.runtime_restart_interruption.borrow().as_ref(),
                Some((_, Ok(crate::session::session::RuntimeRestartTurnCompletion::CompletedAwaitingFlush)))
            ) {
                submitted.push((thread_id, thread, turn_id));
                continue;
            }
            if let Err(err) = {
                    let op = Op::RuntimeRestartPrepare {
                        turn_id: turn_id.clone(),
                    };
                    if !acknowledged {
                        thread.codex.session.runtime_restart_interruption.send_replace(None);
                    }
                    self.record_submitted_op(thread_id, &op);
                    // Hold the existing occurrence owner before a non-suspending send.
                    // No cancellation point separates accepted delivery from registration.
                    let mut accepted = self.restart_prepare_gate.accepted_operations.lock().await;
                    let operation_id = uuid::Uuid::now_v7().to_string();
                    match thread.codex.tx_sub.try_send(crate::session::QueuedSubmission::new(
                        protocol::protocol::Submission { id: operation_id.clone(), op, trace: None },
                        &thread.codex.session,
                    )) {
                        Ok(()) => {
                            accepted.insert(thread_id, (Arc::clone(&thread), operation_id));
                            Ok(())
                        }
                        Err(error) => Err(CodexErr::InvalidRequest(format!(
                            "restart prepare submission was not accepted: {error}"
                        ))),
                    }
                }
            {
                warn!(%thread_id, "failed to prepare active turn for runtime restart: {err}");
                if !acknowledged {
                    dispatch_failed = true;
                    failures.push(format!("dispatch stage: thread {thread_id}: {err}"));
                    continue;
                }
            }
            submitted.push((thread_id, thread, turn_id));
        }
        for (thread_id, thread, turn_id) in submitted {
            let operation = self.restart_prepare_gate.accepted_operations.lock().await
                .get(&thread_id).map(|(_, id)| id.clone());
            if let Some(operation_id) = operation {
                let mut settled = thread.codex.session.runtime_restart_operation_settled.subscribe();
                let wait = async {
                    loop {
                        if settled.borrow().as_ref() == Some(&operation_id) { return; }
                        if settled.changed().await.is_err() { return; }
                    }
                };
                if tokio::time::timeout_at(deadline, wait).await.is_err() {
                    failures.push(format!("terminal persistence stage: thread {thread_id} operation is still settling"));
                    continue;
                }
            }
            let mut completion = thread
                .codex
                .session
                .runtime_restart_interruption
                .subscribe();
            let persistence = tokio::time::timeout_at(deadline, async {
                loop {
                    if let Some((ack_turn, result)) = completion.borrow().as_ref()
                        && ack_turn == &turn_id
                        && !matches!(result, Ok(crate::session::session::RuntimeRestartTurnCompletion::CompletedAwaitingFlush))
                    {
                        return result.clone();
                    }
                    if completion.changed().await.is_err() {
                        return Err("session interruption completion closed".to_string());
                    }
                }
            })
            .await;
            let completion = match persistence {
                Ok(Ok(completion)) => completion,
                Ok(Err(error)) => {
                    warn!(%thread_id, %error, "failed to persist runtime restart interruption");
                    failures.push(format!("terminal persistence stage: thread {thread_id}: {error}"));
                    continue;
                }
                Err(_) => {
                    warn!(%thread_id, "timed out waiting for runtime restart interruption persistence");
                    failures.push(format!("terminal persistence stage: thread {thread_id} acknowledgement timed out"));
                    continue;
                }
            };
            if completion == crate::session::session::RuntimeRestartTurnCompletion::Completed {
                // The snapshot completed normally before prepare reached its loop.
                // Keep its real lifecycle rather than manufacturing an interruption.
                self.restart_prepare_gate.pending_turns.lock().await.remove(&thread_id);
                continue;
            }
            let receipt_found = thread
                .codex
                .session
                .display_rollout_items
                .lock()
                .await
                .stored_items()
                .any(|item| {
                    matches!(
                        item,
                        RolloutItem::EventMsg(EventMsg::TurnAborted(event))
                            if event.turn_id.as_deref() == Some(turn_id.as_str())
                                && matches!(
                                    &event.reason,
                                    protocol::protocol::TurnAbortReason::RuntimeRestartInterrupted
                                )
                    )
                });
            if !receipt_found {
                warn!(%thread_id, %turn_id, "active turn ended without a durable runtime restart interruption");
                failures.push(format!("terminal persistence stage: thread {thread_id} has no matching interruption"));
                continue;
            }
            if let Some(observer) = &observer {
                match tokio::time::timeout_at(deadline, observer(thread_id)).await {
                    Ok(Ok(())) => {}
                    result => {
                        failures.push(format!("watch publication stage: thread {thread_id}: {result:?}"));
                        continue;
                    }
                }
            }
            let interrupted = protocol::protocol::ThreadLifecycleStatus::Final {
                result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
            };
            #[cfg(test)]
            if self
                .restart_prepare_gate
                .fail_status_persistence_once
                .swap(false, Ordering::AcqRel)
            {
                warn!(%thread_id, "simulated runtime restart lifecycle projection failure");
                self.restart_prepare_gate.pending_turns.lock().await.remove(&thread_id);
                continue;
            }
            match self.state_db.as_ref() {
                // The canonical interruption is the durable authority. Local
                // history storage also supports operation without the optional
                // SQLite metadata projection.
                None => {}
                Some(state_db)
                    if matches!(
                        state_db
                            .set_thread_status(thread_id, Some(&interrupted))
                            .await,
                        Ok(true)
                    ) => {}
                _ => {
                    warn!(%thread_id, "failed to update optional runtime restart lifecycle projection");
                }
            }
            self.restart_prepare_gate
                .pending_turns
                .lock()
                .await
                .remove(&thread_id);
        }
        // Include idle loaded writers: their necessary writes need the same
        // final durability barrier even though they had no active turn snapshot.
        let writers = self.threads.read().await.values().cloned().collect::<Vec<_>>();
        let mut flushed = true;
        for thread in writers {
            // This owner can append canonical tool output after its calling task
            // is cancelled. Await that write, not the cell/MCP/resource teardown.
            if !matches!(tokio::time::timeout_at(
                deadline, thread.codex.session.join_code_mode_output_commit(),
            ).await, Ok(Ok(()))) {
                warn!(thread_id = %thread.codex.session.conversation_id,
                    "failed to settle in-flight runtime restart canonical output");
                flushed = false;
                failures.push(format!("canonical output stage: thread {} commit failed or timed out", thread.codex.session.conversation_id));
                continue;
            }
            match tokio::time::timeout_at(deadline, thread.codex.session.flush_rollout()).await {
                Ok(Ok(())) => {}
                result => {
                    warn!(thread_id = %thread.codex.session.conversation_id, ?result, "failed final runtime restart durability barrier");
                    flushed = false;
                    failures.push(format!("final flush stage: thread {}: {result:?}", thread.codex.session.conversation_id));
                }
            }
        }
        let prepared = !dispatch_failed && flushed && self
            .restart_prepare_gate
            .pending_turns
            .lock()
            .await
            .is_empty();
        (
            thread_service_api::RuntimeRestartPrepareReport {
                status: if prepared {
                    RuntimeRestartPrepareStatus::Prepared
                } else {
                    RuntimeRestartPrepareStatus::Blocked
                },
                reason: (!prepared).then(|| failures.join("; ")),
            },
            Some(restart_shutdown_permit),
        )
    }

    #[cfg(test)]
    async fn pause_resume_before_claim_for_test(&self) {
        let hook = self
            .resume_before_claim_hook
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(hook) = hook else {
            return;
        };
        if let Some(missed_tx) = hook
            .missed_tx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = missed_tx.send(());
        }
        if let Some(continue_rx) = hook.continue_rx.lock().await.take() {
            let _ = continue_rx.await;
        }
    }

    #[cfg(test)]
    async fn pause_spawn_after_permit_for_test(&self) {
        let hook = self
            .spawn_permit_hook
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(hook) = hook else {
            return;
        };
        hook.barrier.wait().await;
    }

    pub(crate) fn reserve_resumed_thread_id_materialization(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<ResumedThreadMaterializationReservation<'_>> {
        let mut materializations = self
            .resumed_thread_materializations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !materializations.insert(thread_id) {
            return Err(CodexErr::InvalidRequest(format!(
                "thread {thread_id} is already being resumed"
            )));
        }
        Ok(ResumedThreadMaterializationReservation {
            state: self,
            thread_id,
        })
    }

    pub(crate) fn reserve_resumed_thread_materialization(
        &self,
        initial_history: &InitialHistory,
    ) -> CodexResult<Option<ResumedThreadMaterializationReservation<'_>>> {
        let InitialHistory::Resumed(resumed) = initial_history else {
            return Ok(None);
        };
        self.reserve_resumed_thread_id_materialization(resumed.conversation_id)
            .map(Some)
    }

    pub(crate) async fn resume_live_thread_if_running(
        &self,
        initial_history: &InitialHistory,
    ) -> CodexResult<Option<NewThread>> {
        let InitialHistory::Resumed(resumed) = initial_history else {
            return Ok(None);
        };
        // An entry whose session loop already exited is stale: drop it so the
        // caller materializes a fresh session. Remove it under the lock, but
        // shut it down only after releasing the lock, since a bare removal
        // leaves its MCP child processes orphaned (dropping a Session does not
        // terminate them).
        let stale_thread = {
            let mut threads = self.threads.write().await;
            let Some(thread) = threads.get(&resumed.conversation_id).cloned() else {
                return Ok(None);
            };
            if thread.is_running() {
                if let Some(requested_rollout_path) = resumed.rollout_path.as_deref()
                    && thread.rollout_path().as_deref() != Some(requested_rollout_path)
                {
                    return Err(CodexErr::InvalidRequest(format!(
                        "thread {} is already running with a different rollout path",
                        resumed.conversation_id
                    )));
                }
                return Ok(Some(NewThread {
                    thread_id: resumed.conversation_id,
                    session_configured: thread.session_configured(),
                    thread,
                }));
            }
            threads.remove(&resumed.conversation_id)
        };
        if let Some(stale_thread) = stale_thread {
            // The shutdown op is already submitted inside `shutdown_and_wait`;
            // only the termination confirmation is bounded here. A stale
            // session that will not confirm termination must not wedge the
            // resume, and a resume must not fail because an already-dead
            // session could not be reaped. Report and continue.
            if tokio::time::timeout(
                AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT,
                stale_thread.shutdown_and_wait(),
            )
            .await
            .is_err()
            {
                let timeout_ms =
                    u64::try_from(AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT.as_millis())
                        .unwrap_or(u64::MAX);
                warn!(
                    thread_id = %resumed.conversation_id,
                    timeout_ms,
                    "stale thread session did not confirm termination before resume"
                );
            }
        }
        Ok(None)
    }

    fn terminal_type(&self) -> String {
        self.terminal_type
            .read()
            .map(|terminal_type| terminal_type.clone())
            .unwrap_or_else(|_| DEFAULT_TERMINAL_TYPE.to_string())
    }

    fn set_terminal_type(&self, terminal_type: String) {
        let terminal_type = terminal_type.trim();
        let terminal_type = if terminal_type.is_empty() {
            DEFAULT_TERMINAL_TYPE
        } else {
            terminal_type
        };
        match self.terminal_type.write() {
            Ok(mut stored) => *stored = terminal_type.to_string(),
            Err(err) => warn!("failed to store terminal type: {err}"),
        }
    }

    pub(crate) async fn list_thread_ids(&self) -> Vec<ThreadId> {
        self.threads
            .read()
            .await
            .iter()
            .filter_map(|(thread_id, thread)| {
                (!thread.session_source.is_internal()).then_some(*thread_id)
            })
            .collect()
    }

    /// Fetch a thread by ID or return ThreadNotFound.
    pub(crate) async fn get_thread(&self, thread_id: ThreadId) -> CodexResult<Arc<CodexThread>> {
        let threads = self.threads.read().await;
        match threads.get(&thread_id) {
            Some(thread) if !thread.session_source.is_internal() => Ok(thread.clone()),
            Some(_) | None => Err(CodexErr::ThreadNotFound(thread_id)),
        }
    }

    /// List `thread_id` plus all known descendants in its spawn subtree.
    pub(crate) async fn list_agent_subtree_thread_ids(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<Vec<ThreadId>> {
        let thread = self.get_thread(thread_id).await?;

        let mut subtree_thread_ids = Vec::new();
        let mut seen_thread_ids = HashSet::new();
        subtree_thread_ids.push(thread_id);
        seen_thread_ids.insert(thread_id);

        if let Some(state_db_ctx) = thread.state_db() {
            for descendant_id in state_db_ctx
                .list_thread_spawn_descendants(thread_id)
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!("failed to load thread-spawn descendants: {err}"))
                })?
            {
                if seen_thread_ids.insert(descendant_id) {
                    subtree_thread_ids.push(descendant_id);
                }
            }
        }

        for descendant_id in thread
            .codex
            .session
            .services
            .agent_control
            .list_live_agent_subtree_thread_ids(thread_id)
            .await?
        {
            if seen_thread_ids.insert(descendant_id) {
                subtree_thread_ids.push(descendant_id);
            }
        }

        Ok(subtree_thread_ids)
    }

    pub(crate) async fn read_for_known_live_lifecycle(&self, thread_id: ThreadId) {
        self.thread_store.read_for_known_live_lifecycle(thread_id).await;
    }

    pub(crate) async fn read_stored_thread(
        &self,
        params: ReadThreadParams,
    ) -> CodexResult<StoredThread> {
        let thread_id = params.thread_id;
        self.thread_store
            .read_thread(params)
            .await
            .map_err(|err| match err {
                ThreadStoreError::ThreadNotFound { thread_id } => {
                    CodexErr::ThreadNotFound(thread_id)
                }
                ThreadStoreError::InvalidRequest { message } => {
                    if message.starts_with("no rollout found for thread id ") {
                        CodexErr::ThreadNotFound(thread_id)
                    } else {
                        CodexErr::Fatal(format!(
                            "failed to read stored thread {thread_id}: invalid thread-store request: {message}"
                        ))
                    }
                }
                err => CodexErr::Fatal(format!("failed to read stored thread {thread_id}: {err}")),
            })
    }

    /// Returns whether a thread is a persisted external provider thread and its
    /// rollout path, for choosing the status-read strategy.
    ///
    /// This runs once per turn end inside the child-status probe, so the fast
    /// path reads only the SQLite metadata row: the classification fields
    /// (`source` / `thread_source` / `model_provider` / `agent_role` /
    /// `agent_nickname`) and `rollout_path` all live there. It deliberately
    /// skips the rollout head read that `read_thread(include_history: false)`
    /// performs.
    ///
    /// Intentional behavior change: `read_thread(include_history: false)` has
    /// two branches. When `head_window_may_contain_preview` proves the head
    /// carries no preview marker it returns the pure SQLite projection (what
    /// this fast path now always does). Otherwise it reads the rollout head and
    /// takes `source` / `thread_source` from that head's `session_meta`, using
    /// SQLite only to fill gaps. A corrupted head can therefore disagree with
    /// SQLite (for example a compaction segment that carried the parent's
    /// `session_meta` into a child's head). This fast path classifies from
    /// SQLite only, so such a thread is classified by its durable identity
    /// instead of a possibly foreign head. That is the intended convergence.
    ///
    /// The convergence cannot change the returned status: the caller tail-scans
    /// first and returns early on a decisive status, so a classification
    /// difference only matters for a non-decisive external thread, which then
    /// reads the full history either way.
    ///
    /// Falls back to the full read when the metadata row is missing, belongs to
    /// another thread, or cannot be projected (for example an unknown
    /// `thread_source` string, which makes `get_thread` fail).
    pub(crate) async fn thread_external_and_rollout_path(
        &self,
        thread_id: ThreadId,
    ) -> Option<(bool, Option<std::path::PathBuf>)> {
        // Fast path: both facts come straight from the SQLite metadata row
        // (`source` / `thread_source` / `model_provider` / `agent_role` /
        // `agent_nickname` / `rollout_path`), so the lifecycle probe does not
        // pay for a rollout head scan just to classify the thread. This runs on
        // every turn end, so the per-child file read matters.
        if let Some(state_db) = self.state_db.as_ref()
            && let Ok(Some(metadata)) = state_db.get_thread(thread_id).await
            && let Some(is_external) = metadata_external_thread(thread_id, &metadata)
        {
            return Some((is_external, Some(metadata.rollout_path)));
        }
        // Slow path: the metadata row was missing or held values the typed
        // projection rejects (e.g. an unknown `thread_source` string). Fall back
        // to the full read, which is the authority on these fields.
        let stored_thread = self
            .thread_store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .ok()?;
        Some((
            thread_store_api::is_persisted_external_thread(&stored_thread),
            stored_thread.rollout_path,
        ))
    }

    /// Reads only the last status-bearing rollout event at a known path,
    /// without materializing full history or scanning the session directory.
    ///
    /// Stores that cannot scan a rollout (for example the in-memory store) fall
    /// back to a full history read so the returned status is identical to the
    /// previous full-history path.
    pub(crate) async fn read_last_agent_status_item(
        &self,
        thread_id: ThreadId,
        path: std::path::PathBuf,
    ) -> Option<protocol::protocol::RolloutItem> {
        match self
            .thread_store
            .read_last_agent_status_item_at_path(path)
            .await
        {
            Ok(item) => item,
            // Unsupported stores cannot scan; a failed scan usually means the
            // stored path is stale or moved. Both fall back to the full read,
            // which re-resolves the rollout location and so can still recover a
            // terminal status the tail scan could not reach.
            Err(_) => {
                let stored_thread = self
                    .thread_store
                    .read_thread(ReadThreadParams {
                        thread_id,
                        include_archived: true,
                        include_history: true,
                    })
                    .await
                    .ok()?;
                stored_thread.history.and_then(|history| {
                    history
                        .items
                        .into_iter()
                        .filter(rollout::is_agent_status_item)
                        .next_back()
                })
            }
        }
    }

    pub(crate) async fn persisted_external_thread_facts(
        &self,
        selector: PersistedThreadProviderFactsSelector,
    ) -> CodexResult<Option<PersistedExternalThreadFacts>> {
        let stored_thread = match selector {
            PersistedThreadProviderFactsSelector::ThreadId(thread_id) => match self
                .thread_store
                .read_thread(ReadThreadParams {
                    thread_id,
                    include_archived: true,
                    include_history: true,
                })
                .await
            {
                Ok(stored_thread) => stored_thread,
                Err(ThreadStoreError::ThreadNotFound { .. }) => return Ok(None),
                Err(ThreadStoreError::InvalidRequest { message })
                    if message == format!("no rollout found for thread id {thread_id}") =>
                {
                    return Ok(None);
                }
                Err(err) => return Err(persisted_provider_facts_read_error(thread_id, err)),
            },
            PersistedThreadProviderFactsSelector::RolloutPath(rollout_path) => match self
                .thread_store
                .read_thread_by_rollout_path(ReadThreadByRolloutPathParams {
                    rollout_path,
                    include_archived: true,
                    include_history: true,
                })
                .await
            {
                Ok(stored_thread) => stored_thread,
                Err(ThreadStoreError::ThreadNotFound { .. }) => return Ok(None),
                Err(err) => return Err(persisted_provider_facts_rollout_read_error(err)),
            },
        };

        let Some(provider_id) = persisted_external_provider_id(&stored_thread) else {
            return Ok(None);
        };
        Ok(Some(PersistedExternalThreadFacts {
            thread_id: stored_thread.thread_id,
            provider_id: provider_id.to_string(),
            restore_eligibility: external_live_restore_eligibility(&stored_thread),
        }))
    }

    /// Resolves the persisted external provider facts that turn routing consumes.
    ///
    /// Routing only consumes the provider id, so it reads provider-facts metadata instead of the
    /// full stored thread. Classification still goes through the shared
    /// `persisted_external_provider_id` predicate, so the rule cannot drift from
    /// [`Self::persisted_external_thread_facts`].
    async fn persisted_external_thread_route_facts(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<Option<(ThreadId, String)>> {
        let stored_thread = match self
            .thread_store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
        {
            Ok(stored_thread) => stored_thread,
            Err(ThreadStoreError::ThreadNotFound { .. }) => return Ok(None),
            Err(ThreadStoreError::InvalidRequest { message })
                if message == format!("no rollout found for thread id {thread_id}") =>
            {
                return Ok(None);
            }
            Err(err) => return Err(persisted_provider_facts_read_error(thread_id, err)),
        };
        Ok(persisted_external_provider_id(&stored_thread)
            .map(|provider_id| (stored_thread.thread_id, provider_id.to_string())))
    }

    pub(crate) async fn create_external_thread_persistence(
        &self,
        cwd: &AbsolutePathBuf,
        model_provider_id: String,
        generate_memories: bool,
        thread_id: ThreadId,
        session_source: SessionSource,
        thread_source: ThreadSource,
        agent_metadata: AgentMetadata,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> CodexResult<SharedLiveThread> {
        self.live_thread_factory
            .create(
                Arc::clone(&self.thread_store),
                CreateThreadParams {
                    thread_id,
                    forked_from_id: None,
                    source: session_source,
                    thread_source: Some(thread_source),
                    base_instructions: BaseInstructions {
                        text: String::new(),
                    },
                    dynamic_tools: Vec::new(),
                    metadata: ThreadPersistenceMetadata {
                        cwd: Some(cwd.to_path_buf()),
                        model_provider: model_provider_id,
                        memory_mode: if generate_memories {
                            ThreadMemoryMode::Enabled
                        } else {
                            ThreadMemoryMode::Disabled
                        },
                        root_agent_role: agent_metadata.agent_role,
                        root_agent_path: agent_metadata
                            .agent_path
                            .as_ref()
                            .map(ToString::to_string),
                        root_thread_mode,
                    },
                    event_persistence_mode: ThreadEventPersistenceMode::Limited,
                },
            )
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to create persisted external thread {thread_id}: {err}"
                ))
            })
    }

    pub(crate) async fn resume_external_thread_persistence(
        &self,
        config: &crate::agent::external::ExternalSpawnConfig,
        stored_thread: &StoredThread,
    ) -> CodexResult<SharedLiveThread> {
        if stored_thread.history.is_none() {
            return Err(
                CodexErr::Fatal(format!(
                    "persisted external thread {} did not include history",
                    stored_thread.thread_id
                ))
            );
        }
        self.live_thread_factory
            .resume(
                Arc::clone(&self.thread_store),
                ResumeThreadParams {
                    thread_id: stored_thread.thread_id,
                    rollout_path: stored_thread.rollout_path.clone(),
                    // The local writer only consults whether history was already
                    // loaded; it resumes from rollout_path and must not clone the
                    // complete stored history just to mark it present.
                    history: Some(Vec::new()),
                    include_archived: false,
                    metadata: ThreadPersistenceMetadata {
                        cwd: Some(config.cwd.to_path_buf()),
                        model_provider: stored_thread.model_provider.clone(),
                        memory_mode: if config.generate_memories {
                            ThreadMemoryMode::Enabled
                        } else {
                            ThreadMemoryMode::Disabled
                        },
                        root_agent_role: stored_thread.agent_role.clone(),
                        root_agent_path: stored_thread.agent_path.clone(),
                        root_thread_mode: stored_thread.root_thread_mode,
                    },
                    event_persistence_mode: ThreadEventPersistenceMode::Limited,
                },
            )
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to reopen persisted external thread {}: {err}",
                    stored_thread.thread_id
                ))
            })
    }

    pub(crate) async fn register_external_live_thread_snapshot_with_features(
        &self,
        thread_id: ThreadId,
        snapshot: LiveThreadSnapshot,
        session_layers: Vec<config_service::ConfigLayerEntry>,
        live_thread: Option<SharedLiveThread>,
        features: codex_features::Features,
        status: AgentStatus,
        initial_display_items: Vec<RolloutItem>,
    ) {
        let (status_tx, _status_rx) = tokio::sync::watch::channel(status.clone());
        let now = Utc::now().timestamp();
        let stored_presentation = self
            .thread_store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .ok()
            .map(|stored_thread| {
                crate::live_thread_presentation::presentation_from_stored_thread(&stored_thread)
            });
        let has_stored_presentation = stored_presentation.is_some();
        let mut presentation = match stored_presentation {
            Some(presentation) => presentation,
            None => {
                let mut presentation = thread_service_api::LiveThreadPresentationSnapshot {
                    forked_from_id: None,
                    preview: String::new(),
                    name: None,
                    created_at: 0,
                    updated_at: now,
                    cli_version: String::new(),
                    git_info: None,
                    skills: Vec::new(),
                };
                crate::live_thread_presentation::hydrate_presentation_from_rollout_items(
                    &mut presentation,
                    &initial_display_items,
                );
                if presentation.created_at == 0 {
                    presentation.created_at = now;
                }
                if presentation.cli_version.is_empty() {
                    presentation.cli_version = env!("CARGO_PKG_VERSION").to_string();
                }
                presentation
            }
        };
        if !has_stored_presentation {
            crate::live_thread_presentation::replace_live_fields_from_rollout_items(
                &mut presentation,
                &initial_display_items,
            );
        }
        self.external_live_threads.write().await.insert(
            thread_id,
            ExternalLiveThreadRecord {
                snapshot,
                session_layers,
                _live_thread: live_thread,
                display_items: initial_display_items.into_iter().map(Arc::new).collect(),
                // A fresh record must not reuse a retired instance's revision,
                // or the projection cache would serve its stale turns.
                display_items_revision: crate::session::next_display_revision(),
                presentation,
                features,
                status,
                status_tx,
            },
        );
    }

    pub(crate) async fn update_external_live_thread_status(
        &self,
        thread_id: ThreadId,
        status: AgentStatus,
    ) {
        if let Some(record) = self.external_live_threads.write().await.get_mut(&thread_id) {
            record.status = status.clone();
            record.status_tx.send_replace(status);
        }
    }

    pub(crate) async fn append_external_live_thread_display_items(
        &self,
        thread_id: ThreadId,
        items: &[RolloutItem],
        stored_thread: Option<&StoredThread>,
    ) {
        if let Some(record) = self.external_live_threads.write().await.get_mut(&thread_id) {
            record
                .display_items
                .extend(items.iter().cloned().map(Arc::new));
            // Draw from the shared monotonic source so this owner can never
            // collide with a rebuilt one (see `next_display_revision`).
            record.display_items_revision = crate::session::next_display_revision();
            crate::live_thread_presentation::apply_live_rollout_items_to_presentation(
                &mut record.presentation,
                items,
            );
            if record.presentation.name.is_none()
                && let Some(stored_thread) = stored_thread
                && stored_thread.name.is_some()
            {
                record.presentation.name.clone_from(&stored_thread.name);
            }
            record.presentation.updated_at = Utc::now().timestamp();
        }
    }

    /// Send an operation to a thread by ID.
    pub(crate) async fn send_op(&self, thread_id: ThreadId, op: Op) -> CodexResult<String> {
        let thread = self.get_thread(thread_id).await?;
        self.record_submitted_op(thread_id, &op);
        thread.submit(op).await
    }

    fn record_submitted_op(&self, thread_id: ThreadId, op: &Op) {
        if let Some(ops_log) = &self.ops_log
            && let Ok(mut log) = ops_log.lock()
        {
            log.push((thread_id, op.clone()));
        }
    }

    #[cfg(test)]
    /// Append a prebuilt message to a thread by ID outside the normal user-input path.
    pub(crate) async fn append_message(
        &self,
        thread_id: ThreadId,
        message: ResponseItem,
    ) -> CodexResult<String> {
        let thread = self.get_thread(thread_id).await?;
        thread.append_message(message).await
    }

    pub(crate) async fn remove_live_thread(&self, thread_id: ThreadId) -> bool {
        let native_removed = self.threads.write().await.remove(&thread_id).is_some();
        if native_removed {
            self.root_agent_registry
                .release_uncounted_thread_metadata(thread_id);
        }
        let external_removed = self
            .external_live_threads
            .write()
            .await
            .remove(&thread_id)
            .is_some();
        if external_removed {
            self.root_agent_registry
                .release_uncounted_thread_metadata(thread_id);
        }
        native_removed || external_removed
    }

    pub(crate) async fn shutdown_native_threads_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let threads = {
            let threads = self.threads.read().await;
            threads
                .iter()
                .map(|(thread_id, thread)| (*thread_id, Arc::clone(thread)))
                .collect::<Vec<_>>()
        };

        let mut shutdowns = threads
            .into_iter()
            .map(|(thread_id, thread)| async move {
                let agent_control = thread.codex.session.services.agent_control.clone();
                let native_shutdown = tokio::time::timeout(timeout, thread.shutdown_and_wait());
                let external_shutdown =
                    agent_control.shutdown_all_live_external_threads_bounded(timeout);
                let (native_shutdown, external_report) =
                    tokio::join!(native_shutdown, external_shutdown);
                let outcome = match native_shutdown {
                    Ok(Ok(())) => ShutdownOutcome::Complete,
                    Ok(Err(_)) => ShutdownOutcome::SubmitFailed,
                    Err(_) => ShutdownOutcome::TimedOut,
                };
                (thread_id, outcome, external_report)
            })
            .collect::<FuturesUnordered<_>>();
        let mut report = ThreadShutdownReport::default();

        while let Some((thread_id, outcome, external_report)) = shutdowns.next().await {
            merge_thread_shutdown_report(&mut report, external_report);
            match outcome {
                ShutdownOutcome::Complete => report.completed.push(thread_id),
                ShutdownOutcome::SubmitFailed => report.submit_failed.push(thread_id),
                ShutdownOutcome::TimedOut => report.timed_out.push(thread_id),
            }
        }

        let mut tracked_threads = self.threads.write().await;
        for thread_id in &report.completed {
            if tracked_threads.remove(thread_id).is_some() {
                self.root_agent_registry
                    .release_uncounted_thread_metadata(*thread_id);
            }
        }

        sort_thread_shutdown_report(&mut report);
        report
    }

    async fn shutdown_native_threads_for_runtime_restart_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let threads = {
            let threads = self.threads.read().await;
            threads
                .iter()
                .map(|(thread_id, thread)| (*thread_id, Arc::clone(thread)))
                .collect::<Vec<_>>()
        };

        let mut shutdowns = threads
            .into_iter()
            .map(|(thread_id, thread)| async move {
                let agent_control = thread.codex.session.services.agent_control.clone();
                let native_shutdown =
                    tokio::time::timeout(timeout, thread.shutdown_for_runtime_restart_and_wait());
                let external_shutdown = agent_control
                    .shutdown_all_live_external_threads_for_runtime_teardown_bounded(timeout);
                let (native_shutdown, external_report) =
                    tokio::join!(native_shutdown, external_shutdown);
                let outcome = match native_shutdown {
                    Ok(Ok(())) => ShutdownOutcome::Complete,
                    Ok(Err(_)) => ShutdownOutcome::SubmitFailed,
                    Err(_) => ShutdownOutcome::TimedOut,
                };
                (thread_id, outcome, external_report)
            })
            .collect::<FuturesUnordered<_>>();
        let mut report = ThreadShutdownReport::default();

        while let Some((thread_id, outcome, external_report)) = shutdowns.next().await {
            merge_thread_shutdown_report(&mut report, external_report);
            match outcome {
                ShutdownOutcome::Complete => report.completed.push(thread_id),
                ShutdownOutcome::SubmitFailed => report.submit_failed.push(thread_id),
                ShutdownOutcome::TimedOut => report.timed_out.push(thread_id),
            }
        }

        let mut tracked_threads = self.threads.write().await;
        for thread_id in &report.completed {
            if tracked_threads.remove(thread_id).is_some() {
                self.root_agent_registry
                    .release_uncounted_thread_metadata(*thread_id);
            }
        }

        sort_thread_shutdown_report(&mut report);
        report
    }

    pub(crate) async fn shutdown_live_thread(&self, thread_id: ThreadId) -> CodexResult<String> {
        // Opt-in split of the archive-critical shutdown wait: the durable flush
        // before submitting the op, the op submission, and the session loop
        // termination that follows. A real archive blocked 5.4s here with no
        // instrumentation, so this says which of the three it was.
        let trace_enabled = model_service::ProviderPhase::enabled();
        let total_started = trace_enabled.then(std::time::Instant::now);
        if let Ok(thread) = self.get_thread(thread_id).await {
            thread.codex.session.ensure_rollout_materialized().await;
            let started = trace_enabled.then(std::time::Instant::now);
            thread.codex.session.flush_rollout().await?;
            let flush_rollout = started.map(|started| started.elapsed());
            let status = thread.agent_status().await;
            let started = trace_enabled.then(std::time::Instant::now);
            let result = match live_agent_shutdown_action(/*thread_found*/ true, Some(&status)) {
                LiveAgentShutdownAction::SubmitWithoutWait
                | LiveAgentShutdownAction::SubmitAndWait => {
                    self.send_op(thread_id, Op::Shutdown {}).await
                }
                LiveAgentShutdownAction::AlreadyShutdownWait => Ok(String::new()),
            };
            let submit_op = started.map(|started| started.elapsed());
            let started = trace_enabled.then(std::time::Instant::now);
            wait_for_shared_shutdown_termination(thread.wait_until_terminated()).await;
            let wait_terminated = started.map(|started| started.elapsed());
            if let Some(total) = total_started.map(|started| started.elapsed())
                && total >= std::time::Duration::from_millis(200)
            {
                let ms = |value: Option<std::time::Duration>| {
                    value.map(|duration| duration.as_secs_f64() * 1000.0)
                };
                tracing::warn!(
                    target: "app_server.performance",
                    event = "thread_shutdown_live_thread_phases",
                    %thread_id,
                    total_ms = ms(Some(total)),
                    flush_rollout_ms = ms(flush_rollout),
                    submit_shutdown_op_ms = ms(submit_op),
                    wait_terminated_ms = ms(wait_terminated),
                    "live thread shutdown wait phase timing"
                );
            }
            return match result {
                Err(CodexErr::InternalAgentDied) => Ok(String::new()),
                result => result,
            };
        }

        match live_agent_shutdown_action(/*thread_found*/ false, None) {
            LiveAgentShutdownAction::SubmitWithoutWait => {
                self.send_op(thread_id, Op::Shutdown {}).await
            }
            LiveAgentShutdownAction::SubmitAndWait
            | LiveAgentShutdownAction::AlreadyShutdownWait => Ok(String::new()),
        }
    }

    /// Shuts down a live thread for agent deletion, bounding the termination
    /// wait.
    ///
    /// The shared [`Self::shutdown_live_thread`] keeps its original unbounded
    /// wait so app-server's own timeout can still surface a wedged loop as
    /// `TimedOut`. Agent deletion has no such outer timeout and observed
    /// multi-minute stalls, so only here is the wait capped: the shutdown op is
    /// already submitted, and a missing confirmation must not block the rest of
    /// the subtree teardown forever. A timed-out wait is reported as a warning,
    /// not an error, matching the fact that shutdown was already requested.
    pub(crate) async fn shutdown_live_thread_for_agent_delete(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<String> {
        let Ok(thread) = self.get_thread(thread_id).await else {
            return self.shutdown_live_thread(thread_id).await;
        };
        thread.codex.session.ensure_rollout_materialized().await;
        thread.codex.session.flush_rollout().await?;
        let status = thread.agent_status().await;
        let result = match live_agent_shutdown_action(/*thread_found*/ true, Some(&status)) {
            LiveAgentShutdownAction::SubmitWithoutWait
            | LiveAgentShutdownAction::SubmitAndWait => {
                self.send_op(thread_id, Op::Shutdown {}).await
            }
            LiveAgentShutdownAction::AlreadyShutdownWait => Ok(String::new()),
        };
        wait_for_agent_delete_termination(thread_id, thread.wait_until_terminated()).await;
        match result {
            Err(CodexErr::InternalAgentDied) => Ok(String::new()),
            result => result,
        }
    }

    pub(crate) async fn archive_thread_for_agent_delete(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<bool> {
        // Deletion only needs the durable archived fact. Reading it from the
        // metadata index avoids parsing a rollout head (or name index) just to
        // learn whether the file still needs to move.
        match self.thread_store.read_thread_archive_status(thread_id).await {
            Ok(Some(status)) if status.archived => return Ok(false),
            Ok(Some(_)) => return self.archive_existing_thread_for_agent_delete(thread_id).await,
            Ok(None) => {}
            Err(err) => return Err(thread_store_rollout_read_error(err)),
        }

        match self
            .thread_store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
        {
            Ok(thread) if thread.archived_at.is_some() => Ok(false),
            Ok(_) => self.archive_existing_thread_for_agent_delete(thread_id).await,
            Err(ThreadStoreError::ThreadNotFound { .. }) => Ok(false),
            Err(ThreadStoreError::InvalidRequest { message })
                if message.contains("no rollout found for thread id") =>
            {
                Ok(false)
            }
            Err(err) => Err(thread_store_rollout_read_error(err)),
        }
    }

    async fn archive_existing_thread_for_agent_delete(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<bool> {
        match self
            .thread_store
            .archive_thread(ArchiveThreadParams { thread_id })
            .await
        {
            Ok(()) => Ok(true),
            // A metadata row can outlive its rollout. The previous read-then-
            // archive path reported that case as "nothing to archive", so keep
            // the same outcome for the metadata fast path.
            Err(ThreadStoreError::InvalidRequest { message })
                if message.contains("no rollout found for thread id") =>
            {
                Ok(false)
            }
            Err(err) => Err(thread_store_rollout_read_error(err)),
        }
    }

    pub(crate) async fn unarchive_thread_after_failed_agent_delete(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<()> {
        self.thread_store
            .unarchive_thread(ArchiveThreadParams { thread_id })
            .await
            .map(|_| ())
            .map_err(thread_store_rollout_read_error)
    }

    pub(crate) async fn live_thread_agent_status(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<AgentStatus> {
        if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
            return Ok(record.status.clone());
        }
        let thread = self.get_thread(thread_id).await?;
        Ok(thread.agent_status().await)
    }

    pub(crate) async fn live_thread_runtime_status(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<thread_service_api::ThreadRuntimeStatus> {
        match self.get_thread(thread_id).await {
            Ok(thread) => Ok(thread.runtime_thread_status().await),
            Err(CodexErr::ThreadNotFound(_)) => self
                .external_live_threads
                .read()
                .await
                .get(&thread_id)
                .map(|record| external_agent_status_to_thread_runtime_status(&record.status))
                .ok_or(CodexErr::ThreadNotFound(thread_id)),
            Err(err) => Err(err),
        }
    }

    pub(crate) async fn subscribe_live_thread_status(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<tokio::sync::watch::Receiver<AgentStatus>> {
        match self.get_thread(thread_id).await {
            Ok(thread) => Ok(thread.subscribe_status()),
            Err(CodexErr::ThreadNotFound(_)) => self
                .external_live_threads
                .read()
                .await
                .get(&thread_id)
                .map(|record| record.status_tx.subscribe())
                .ok_or(CodexErr::ThreadNotFound(thread_id)),
            Err(err) => Err(err),
        }
    }

    /// Spawn a new thread with no history using a provided config.
    pub(crate) async fn spawn_new_thread(
        &self,
        config: Config,
        agent_control: AgentControl,
    ) -> CodexResult<NewThread> {
        Box::pin(self.spawn_new_thread_with_source(
            config,
            agent_control,
            self.session_source.clone(),
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*metrics_service_name*/ None,
            /*inherited_shell_snapshot*/ None,
            /*inherited_exec_policy*/ None,
            /*environments*/ None,
        ))
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn spawn_new_thread_with_source(
        &self,
        config: Config,
        agent_control: AgentControl,
        session_source: SessionSource,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        metrics_service_name: Option<String>,
        inherited_shell_snapshot: Option<Arc<ShellSnapshot>>,
        inherited_exec_policy: Option<Arc<permissions_service::ExecPolicyManager>>,
        environments: Option<Vec<TurnEnvironmentSelection>>,
    ) -> CodexResult<NewThread> {
        let environments = environments.unwrap_or_else(|| {
            default_thread_environment_selections(self.environment_manager.as_ref(), &config.cwd)
        });
        Box::pin(self.spawn_thread_with_source(
            config,
            InitialHistory::New,
            agent_control,
            session_source,
            /*root_agent_metadata*/ None,
            /*root_thread_mode*/ None,
            thread_source,
            Vec::new(),
            persist_extended_history,
            metrics_service_name,
            inherited_shell_snapshot,
            inherited_exec_policy,
            /*parent_trace*/ None,
            environments,
            /*user_shell_override*/ None,
            crate::StartupPrewarmPolicy::Schedule,
            /*timings*/ None,
        ))
        .await
    }

    pub(crate) async fn resume_thread_with_history_with_source(
        &self,
        options: ResumeThreadWithHistoryOptions,
    ) -> CodexResult<NewThread> {
        let ResumeThreadWithHistoryOptions {
            config,
            initial_history,
            agent_control,
            session_source,
            inherited_shell_snapshot,
            inherited_exec_policy,
        } = options;
        let environments =
            default_thread_environment_selections(self.environment_manager.as_ref(), &config.cwd);
        let thread_source = initial_history.get_resumed_thread_source();
        Box::pin(self.spawn_thread_with_source(
            config,
            initial_history,
            agent_control,
            session_source,
            /*root_agent_metadata*/ None,
            /*root_thread_mode*/ None,
            thread_source,
            Vec::new(),
            /*persist_extended_history*/ false,
            /*metrics_service_name*/ None,
            inherited_shell_snapshot,
            inherited_exec_policy,
            /*parent_trace*/ None,
            environments,
            /*user_shell_override*/ None,
            crate::StartupPrewarmPolicy::Schedule,
            /*timings*/ None,
        ))
        .await
    }

    /// Spawn a new thread with optional history and register it with the manager.
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn spawn_thread(
        &self,
        config: Config,
        initial_history: InitialHistory,
        agent_control: AgentControl,
        thread_source: Option<ThreadSource>,
        dynamic_tools: Vec<protocol::dynamic_tools::DynamicToolSpec>,
        persist_extended_history: bool,
        metrics_service_name: Option<String>,
        parent_trace: Option<W3cTraceContext>,
        environments: Vec<TurnEnvironmentSelection>,
        user_shell_override: Option<crate::runtime_shell_model::Shell>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
    ) -> CodexResult<NewThread> {
        Box::pin(self.spawn_thread_with_source(
            config,
            initial_history,
            agent_control,
            self.session_source.clone(),
            /*root_agent_metadata*/ None,
            /*root_thread_mode*/ None,
            thread_source,
            dynamic_tools,
            persist_extended_history,
            metrics_service_name,
            /*inherited_shell_snapshot*/ None,
            /*inherited_exec_policy*/ None,
            parent_trace,
            environments,
            user_shell_override,
            startup_prewarm_policy,
            /*timings*/ None,
        ))
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn spawn_thread_with_source(
        &self,
        config: Config,
        initial_history: InitialHistory,
        agent_control: AgentControl,
        session_source: SessionSource,
        root_agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        thread_source: Option<ThreadSource>,
        dynamic_tools: Vec<protocol::dynamic_tools::DynamicToolSpec>,
        persist_extended_history: bool,
        metrics_service_name: Option<String>,
        inherited_shell_snapshot: Option<Arc<ShellSnapshot>>,
        inherited_exec_policy: Option<Arc<permissions_service::ExecPolicyManager>>,
        parent_trace: Option<W3cTraceContext>,
        environments: Vec<TurnEnvironmentSelection>,
        user_shell_override: Option<crate::runtime_shell_model::Shell>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        mut timings: Option<&mut thread_service_api::RestoreTimings>,
    ) -> CodexResult<NewThread> {
        // Outer-lap timing sink. The `session_spawn_phases` event only covers
        // `Codex::spawn`; everything in this wrapper around it (restart permit,
        // stale-session teardown, env resolution, finalize, resume lifecycle)
        // was previously invisible. Each clock is read only when the
        // provider-phase gate is on, so a normal install reads none. The shared
        // `spawn_id` ties these laps to the inner event without wall-clock joins.
        let trace = timings.is_some() && model_service::ProviderPhase::enabled();
        let spawn_id = trace.then(protocol::ThreadId::new);
        let mut laps = RestoreSpawnThreadLaps::start(trace);
        let _restart_permit = self.acquire_runtime_restart_permit().await?;
        laps.mark_permit();
        #[cfg(test)]
        self.pause_spawn_after_permit_for_test().await;
        let is_resumed_thread = matches!(&initial_history, InitialHistory::Resumed(_));
        if let Some(new_thread) = self.resume_live_thread_if_running(&initial_history).await? {
            return Ok(new_thread);
        }
        laps.mark_live();
        let environment_selections =
            resolve_environment_selections(self.environment_manager.as_ref(), &environments)?;
        let parent_rollout_thread_trace = self
            .parent_rollout_thread_trace_for_source(&session_source, &initial_history)
            .await;
        laps.mark_env();
        let tracked_session_source = session_source.clone();
        let environment_manager: Arc<dyn ExecEnvironmentProvider> =
            self.environment_manager.clone();
        let CodexSpawnOk {
            codex, thread_id, ..
        } = Codex::spawn(CodexSpawnArgs {
            config,
            installation_id: self.installation_id.clone(),
            terminal_type: self.terminal_type(),
            auth_runtime: Arc::clone(&self.auth_runtime),
            provider_auth_manager: self.provider_auth_manager.clone(),
            model_transport_state: Arc::clone(&self.model_transport_state),
            model_provider_factory: Arc::clone(&self.model_provider_factory),
            api_runtime_factory: Arc::clone(&self.api_runtime_factory),
            session_telemetry_factory: Arc::clone(&self.session_telemetry_factory),
            memory_tool_developer_instructions_provider: Arc::clone(
                &self.memory_tool_developer_instructions_provider,
            ),
            hook_runtime_factory: Arc::clone(&self.hook_runtime_factory),
            environment_manager,
            skill_service: Arc::clone(&self.skill_service),
            plugins_manager: self.plugin_runtime.clone(),
            mcp_service: Arc::clone(&self.mcp_service),
            mcp_auth_runtime: Arc::clone(&self.mcp_auth_runtime),
            mcp_connection_runtime_factory: Arc::clone(&self.mcp_connection_runtime_factory),
            network_proxy_runtime_factory: Arc::clone(&self.network_proxy_runtime_factory),
            sandbox_runtime: Arc::clone(&self.sandbox_runtime),
            command_service_api: Arc::clone(&self.command_service_api),
            extensions: Arc::clone(&self.extensions),
            conversation_history: initial_history,
            session_source,
            thread_source,
            root_thread_mode,
            root_agent_metadata,
            agent_control,
            dynamic_tools,
            persist_extended_history,
            metrics_service_name,
            inherited_shell_snapshot,
            inherited_exec_policy,
            exec_policy_loader: Arc::clone(&self.exec_policy_loader),
            parent_rollout_thread_trace,
            user_shell_override,
            parent_trace,
            environment_selections,
            analytics_events_client: self.analytics_events_client.clone(),
            thread_store: Arc::clone(&self.thread_store),
            state_db: self.state_db.clone(),
            live_thread_factory: Arc::clone(&self.live_thread_factory),
            attestation_provider: self.attestation_provider.clone(),
            active_event_subscriptions: Arc::clone(&self.active_event_subscriptions),
            openai_file_uploader: Arc::clone(&self.openai_file_uploader),
            code_mode_service: self.code_mode_runtime_factory.create_service(),
            code_mode_runtime_factory: Arc::clone(&self.code_mode_runtime_factory),
            approval_service: Arc::clone(&self.approval_service),
            goal_service: Arc::clone(&self.goal_service),
            tool_service: Arc::clone(&self.tool_service),
            startup_prewarm_policy,
            spawn_id,
        })
        .await?;
        laps.mark_codex_spawn();
        let new_thread = self
            .finalize_thread_spawn(codex, thread_id, tracked_session_source)
            .await?;
        laps.mark_finalize();
        if is_resumed_thread {
            new_thread.thread.emit_thread_resume_lifecycle();
            if let Err(err) = new_thread.thread.apply_goal_resume_runtime_effects().await {
                warn!("failed to apply goal resume runtime effects: {err}");
            }
        }
        laps.mark_lifecycle();
        if let Some(timings) = timings.as_deref_mut() {
            laps.write_into(timings, spawn_id);
        }
        Ok(new_thread)
    }

    async fn finalize_thread_spawn(
        &self,
        codex: Codex,
        thread_id: ThreadId,
        session_source: SessionSource,
    ) -> CodexResult<NewThread> {
        let event = codex.next_event().await?;
        let session_configured = match event {
            Event {
                id,
                msg: EventMsg::SessionConfigured(session_configured),
            } if id == INITIAL_SUBMIT_ID => session_configured,
            _ => {
                return Err(CodexErr::SessionConfiguredNotFirstEvent);
            }
        };

        {
            let mut threads = self.threads.write().await;
            if let std::collections::hash_map::Entry::Vacant(e) = threads.entry(thread_id) {
                let thread = Arc::new(CodexThread::new(
                    codex,
                    session_configured.clone(),
                    session_configured.rollout_path.clone(),
                    session_source,
                ));
                e.insert(thread.clone());
                return Ok(NewThread {
                    thread_id,
                    thread,
                    session_configured,
                });
            }
        }

        if let Err(err) = codex.shutdown_and_wait().await {
            warn!("failed to shut down duplicate thread {thread_id}: {err}");
        }
        Err(CodexErr::InvalidRequest(format!(
            "thread {thread_id} is already running"
        )))
    }

    pub(crate) fn notify_thread_started(&self, thread_id: ThreadId) {
        let _ = self
            .thread_created_tx
            .send(ThreadCreatedEvent::Started(thread_id));
    }

    pub(crate) fn notify_thread_resumed(&self, thread_id: ThreadId) {
        let _ = self
            .thread_created_tx
            .send(ThreadCreatedEvent::Resumed(thread_id));
    }

    pub(crate) fn notify_thread_live_event(
        &self,
        thread_id: ThreadId,
        turn_id: String,
        event: protocol::protocol::EventMsg,
    ) {
        let _ = self.thread_created_tx.send(ThreadCreatedEvent::LiveEvent {
            thread_id,
            turn_id,
            event,
        });
    }

    pub(crate) fn notify_thread_status_changed_with_status(
        &self,
        thread_id: ThreadId,
        agent_status: Option<AgentStatus>,
    ) {
        let _ = self
            .thread_created_tx
            .send(ThreadCreatedEvent::StatusChanged {
                thread_id,
                agent_status,
            });
    }

    async fn parent_rollout_thread_trace_for_source(
        &self,
        session_source: &SessionSource,
        initial_history: &InitialHistory,
    ) -> rollout_trace_api::ThreadTraceContext {
        // A fresh v2 child belongs to the same rollout tree as its parent, so
        // session startup derives its child trace from the parent's thread
        // context. Resumed children already have a prior `ThreadStarted` event
        // for this thread id; deriving a child trace during resume would write
        // that start event again and make the bundle unreplayable.
        let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id, ..
        }) = session_source
        else {
            return rollout_trace_api::ThreadTraceContext::disabled();
        };
        if matches!(initial_history, InitialHistory::Resumed(_)) {
            return rollout_trace_api::ThreadTraceContext::disabled();
        }
        // Parent lookup can fail if the parent was closed or released between
        // spawn preparation and session construction. Tracing is diagnostic, so
        // that race should not block child creation; the child simply starts
        // without a parent rollout trace.
        self.get_thread(*parent_thread_id)
            .await
            .ok()
            .map(|thread| thread.codex.session.services.rollout_thread_trace.clone())
            .unwrap_or_else(rollout_trace_api::ThreadTraceContext::disabled)
    }
}

#[allow(clippy::manual_async_fn)]
impl thread_service_api::LiveThreadActivitySource for ThreadServiceState {
    fn live_thread_activity_snapshot(
        &self,
        thread_id: ThreadId,
    ) -> impl std::future::Future<Output = thread_service_api::LiveThreadActivitySnapshot> + Send + '_
    {
        async move {
            let active_event_subscription_count =
                self.active_event_subscriptions.active_count(thread_id);
            let Ok(thread) = self.get_thread(thread_id).await else {
                return thread_service_api::LiveThreadActivitySnapshot {
                    active_event_subscription_count,
                    has_active_turn: false,
                    status: None,
                };
            };
            let has_active_turn = {
                let active_turn = thread.codex.session.active_turn.lock().await;
                active_turn.is_some()
            };
            thread_service_api::LiveThreadActivitySnapshot {
                active_event_subscription_count,
                has_active_turn,
                status: Some(thread.agent_status().await),
            }
        }
    }
}

impl thread_service_api::ThreadLifecycleRuntime for ThreadServiceState {
    fn shutdown_for_runtime_restart<'a>(
        &'a self,
        request: thread_service_api::RuntimeRestartPrepareRequest,
        observer: Option<thread_service_api::RuntimeRestartInterruptionObserver>,
    ) -> thread_service_api::ThreadServiceFuture<'a, thread_service_api::RuntimeRestartPrepareReport>
    {
        Box::pin(async move {
            let (report, _permit) = self.prepare_runtime_restart(request, observer).await;
            report
        })
    }

    fn shutdown_all_threads_bounded<'a>(
        &'a self,
        timeout: Duration,
    ) -> thread_service_api::ThreadServiceFuture<'a, ThreadShutdownReport> {
        Box::pin(ThreadServiceState::shutdown_native_threads_bounded(
            self, timeout,
        ))
    }

    fn shutdown_all_threads_for_runtime_teardown_bounded<'a>(
        &'a self,
        timeout: Duration,
    ) -> thread_service_api::ThreadServiceFuture<'a, ThreadShutdownReport> {
        Box::pin(ThreadServiceState::shutdown_native_threads_bounded(
            self, timeout,
        ))
    }

    fn shutdown_live_thread<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<String>> {
        Box::pin(ThreadServiceState::shutdown_live_thread(self, thread_id))
    }

    fn remove_live_thread<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, bool> {
        Box::pin(ThreadServiceState::remove_live_thread(self, thread_id))
    }

    fn subscribe_thread_created(&self) -> broadcast::Receiver<ThreadCreatedEvent> {
        self.thread_created_tx.subscribe()
    }

    fn live_thread_agent_status<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<AgentStatus>> {
        Box::pin(ThreadServiceState::live_thread_agent_status(
            self, thread_id,
        ))
    }

    fn live_thread_runtime_status<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::ThreadRuntimeStatus>,
    > {
        Box::pin(ThreadServiceState::live_thread_runtime_status(
            self, thread_id,
        ))
    }

    fn subscribe_live_thread_status<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<tokio::sync::watch::Receiver<AgentStatus>>,
    > {
        Box::pin(ThreadServiceState::subscribe_live_thread_status(
            self, thread_id,
        ))
    }

    fn active_event_subscriptions(&self) -> Arc<ActiveEventSubscriptionTracker> {
        Arc::clone(&self.active_event_subscriptions)
    }
}

impl thread_service_api::LiveThreadCommandRuntime for ThreadServiceState {
    fn submit_live_thread_op<'a>(
        &'a self,
        thread_id: ThreadId,
        op: Op,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<String>> {
        Box::pin(self.send_op(thread_id, op))
    }

    fn submit_live_thread_op_with_trace<'a>(
        &'a self,
        thread_id: ThreadId,
        op: Op,
        trace: Option<W3cTraceContext>,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<String>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.submit_with_trace(op, trace).await
        })
    }

    fn set_live_thread_app_server_client_info<'a>(
        &'a self,
        thread_id: ThreadId,
        info: thread_service_api::AppServerClientInfo,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread
                .set_app_server_client_info(
                    info.app_server_client_name,
                    info.app_server_client_version,
                    info.mcp_elicitations_auto_deny,
                )
                .await
                .map_err(|err| {
                    CodexErr::InvalidRequest(format!(
                        "failed to set app server client info for thread {thread_id}: {err}"
                    ))
                })
        })
    }
}

impl thread_service_api::LiveThreadClientRecoveryRuntime for ThreadServiceState {
    fn record_live_thread_client_recovery<'a>(
        &'a self,
        thread_id: ThreadId,
        event: protocol::protocol::ClientRecoveryEvent,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<bool>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.record_client_recovery(event).await
        })
    }
}

impl thread_service_api::LiveThreadHistoryRuntime for ThreadServiceState {
    fn live_thread_display_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::LiveThreadDisplaySnapshot>,
    > {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                let active_subscription_events_start = record
                    .display_items
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(index, item)| match item.as_ref() {
                        RolloutItem::SessionMeta(meta) if meta.meta.subscriptions.is_some() => {
                            Some(index + 1)
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                return Ok(thread_service_api::LiveThreadDisplaySnapshot {
                    cache_usage: Some(crate::cache_usage::cache_usage_from_rollout_refs(
                        &thread_id.to_string(),
                        record.display_items.iter().map(Arc::as_ref),
                    )),
                    items: record.display_items.clone(),
                    items_revision: record.display_items_revision,
                    token_usage: None,
                    context_usage: None,
                    active_subscription_events_start,
                    presentation: record.presentation.clone(),
                });
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.live_display_snapshot().await)
        })
    }
}

impl thread_service_api::LiveThreadPresentationRuntime for ThreadServiceState {
    fn live_thread_presentation_identity<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::LiveThreadPresentationIdentity>,
    > {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(thread_service_api::LiveThreadPresentationIdentity {
                    name: record.presentation.name.clone(),
                    forked_from_id: record.presentation.forked_from_id,
                });
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.presentation_identity().await)
        })
    }

    fn live_thread_name<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Option<String>>> {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(record.presentation.name.clone());
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.presentation_name().await)
        })
    }
}

impl thread_service_api::LiveThreadListenerRuntime for ThreadServiceState {
    fn live_thread_listener_handle<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>>,
    > {
        Box::pin(async move {
            if self
                .external_live_threads
                .read()
                .await
                .contains_key(&thread_id)
            {
                return Ok(None);
            }
            let thread = self.get_thread(thread_id).await?;
            let listener: Arc<dyn thread_service_api::LiveThreadListenerHandle> = thread;
            Ok(Some(listener))
        })
    }
}

impl thread_service_api::LiveThreadTurnRuntime for ThreadServiceState {
    fn update_live_thread_run_config<'a>(
        &'a self,
        thread_id: ThreadId,
        run_config: protocol::protocol::ThreadRunConfig,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.update_run_config(run_config).await
        })
    }

    fn validate_live_thread_turn_context_overrides<'a>(
        &'a self,
        thread_id: ThreadId,
        overrides: thread_service_api::CodexThreadTurnContextOverrides,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread
                .validate_turn_context_overrides(overrides)
                .await
                .map_err(|err| {
                    CodexErr::InvalidRequest(format!("invalid turn context override: {err}"))
                })
        })
    }

    fn apply_live_thread_persisted_resume_metadata<'a>(
        &'a self,
        thread_id: ThreadId,
        expected_owner: Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>,
        resume_config: thread_service_api::LiveThreadResumeConfig,
        cwd: AbsolutePathBuf,
        root_agent_path: Option<String>,
        root_agent_role: Option<String>,
        hooks_policy: thread_service_api::LiveThreadHooksPolicy,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            if let Some(expected) = expected_owner.as_ref() {
                let current: Arc<dyn thread_service_api::LiveThreadListenerHandle> = thread.clone();
                if !Arc::ptr_eq(expected, &current) {
                    return Err(CodexErr::ThreadNotFound(thread_id));
                }
            }
            let result = thread_service_api::LiveThreadHandle::apply_persisted_resume_metadata(
                thread.as_ref(),
                resume_config,
                cwd,
                root_agent_path,
                root_agent_role,
                hooks_policy,
            )
            .await;
            if let Some(expected) = expected_owner.as_ref() {
                let current: Arc<dyn thread_service_api::LiveThreadListenerHandle> =
                    self.get_thread(thread_id).await?;
                if !Arc::ptr_eq(expected, &current) {
                    return Err(CodexErr::ThreadNotFound(thread_id));
                }
            }
            result.map_err(|err| {
                CodexErr::InvalidRequest(format!(
                    "failed to apply persisted resume metadata: {err}"
                ))
            })
        })
    }

    fn ensure_live_thread_startup_prewarm<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            // The prewarm is an optimization. A thread that vanished between
            // the caller's liveness check and here must not fail the turn: the
            // turn's own tool build is still correct, just slower.
            let thread = match self.get_thread(thread_id).await {
                Ok(thread) => thread,
                Err(err) => {
                    warn!(
                        thread_id = %thread_id,
                        "skipping MCP prewarm: {err}"
                    );
                    return Ok(());
                }
            };
            thread
                .codex
                .session
                .ensure_startup_prewarm_scheduled()
                .await;
            Ok(())
        })
    }
}

impl thread_service_api::LiveThreadInspectionRuntime for ThreadServiceState {
    fn live_running_command_process_ids(
        &self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'_, Vec<i32>> {
        Box::pin(async move {
            let Ok(thread) = self.get_thread(thread_id).await else {
                return Vec::new();
            };
            thread
                .running_commands()
                .await
                .into_iter()
                .map(|command| command.process_id)
                .collect()
        })
    }

    fn native_admission_revision(&self) -> usize {
        crate::session::NATIVE_ADMISSION_REVISION.load(std::sync::atomic::Ordering::Acquire)
    }

    fn has_live_turn_or_pending_input(&self, thread_id: ThreadId) -> thread_service_api::ThreadServiceFuture<'_, bool> {
        Box::pin(async move {
            let Ok(thread) = self.get_thread(thread_id).await else { return false };
            thread.codex.session.has_native_turn_or_pending_input().await
        })
    }

    fn list_live_thread_ids<'a>(
        &'a self,
    ) -> thread_service_api::ThreadServiceFuture<'a, Vec<ThreadId>> {
        Box::pin(async move {
            let mut thread_ids = self.list_thread_ids().await;
            let mut seen: HashSet<ThreadId> = thread_ids.iter().copied().collect();
            for thread_id in self.external_live_threads.read().await.keys().copied() {
                if seen.insert(thread_id) {
                    thread_ids.push(thread_id);
                }
            }
            thread_ids
        })
    }

    fn is_live_thread_loaded<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, bool> {
        Box::pin(async move {
            self.get_thread(thread_id).await.is_ok()
                || self
                    .external_live_threads
                    .read()
                    .await
                    .contains_key(&thread_id)
        })
    }

    fn live_thread_info<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<thread_service_api::LiveThreadInfo>>
    {
        Box::pin(async move {
            match self.get_thread(thread_id).await {
                Ok(thread) => Ok(thread_service_api::LiveThreadInfo {
                    session_id: thread.session_configured().session_id,
                    rollout_path: thread.rollout_path(),
                }),
                Err(CodexErr::ThreadNotFound(_)) => self
                    .external_live_threads
                    .read()
                    .await
                    .get(&thread_id)
                    .map(|record| record.snapshot.info.clone())
                    .ok_or(CodexErr::ThreadNotFound(thread_id)),
                Err(err) => Err(err),
            }
        })
    }

    fn live_thread_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::LiveThreadSnapshot>,
    > {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(record.snapshot.clone());
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread_service_api::LiveThreadSnapshot {
                info: thread_service_api::LiveThreadInfo {
                    session_id: thread.session_configured().session_id,
                    rollout_path: thread.rollout_path(),
                },
                config_snapshot: thread.config_snapshot().await,
            })
        })
    }

    fn live_thread_config_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::ThreadConfigSnapshot>,
    > {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(record.snapshot.config_snapshot.clone());
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.config_snapshot().await)
        })
    }

    fn live_thread_config_refresh_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::LiveThreadConfigRefreshSnapshot>,
    > {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(thread_service_api::LiveThreadConfigRefreshSnapshot {
                    cwd: record.snapshot.config_snapshot.cwd.clone(),
                    session_layers: record.session_layers.clone(),
                });
            }
            let thread = self.get_thread(thread_id).await?;
            let config = thread.config().await;
            let session_layers = config
                .config_layer_stack
                .get_layers(
                    ConfigLayerStackOrdering::LowestPrecedenceFirst,
                    /*include_disabled*/ true,
                )
                .into_iter()
                .filter(|layer| {
                    matches!(
                        layer.name,
                        codex_config_types::ConfigLayerSource::SessionFlags
                    )
                })
                .cloned()
                .collect();
            Ok(thread_service_api::LiveThreadConfigRefreshSnapshot {
                cwd: config.cwd.clone(),
                session_layers,
            })
        })
    }

    fn live_thread_feature_enabled<'a>(
        &'a self,
        thread_id: ThreadId,
        feature: Feature,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<bool>> {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(record.features.enabled(feature));
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.enabled(feature))
        })
    }
}

impl thread_service_api::LiveThreadFeedbackRuntime for ThreadServiceState {
    fn list_agent_subtree_thread_ids<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Vec<ThreadId>>> {
        Box::pin(ThreadServiceState::list_agent_subtree_thread_ids(
            self, thread_id,
        ))
    }

    fn live_thread_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Option<PathBuf>>> {
        Box::pin(async move {
            if let Some(record) = self.external_live_threads.read().await.get(&thread_id) {
                return Ok(record.snapshot.info.rollout_path.clone());
            }
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.rollout_path())
        })
    }

    fn thread_guardian_trunk_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Option<PathBuf>>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.guardian_trunk_rollout_path().await)
        })
    }
}

impl thread_service_api::LiveThreadSkillWatchRuntime for ThreadServiceState {
    fn thread_skill_watch_paths<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Vec<SkillWatchPath>>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            let environments = thread.environment_selections().await;
            let Some(environment_selection) = environments.first() else {
                return Ok(Vec::new());
            };
            let Some(environment) = self
                .environment_manager
                .get_environment(&environment_selection.environment_id)
            else {
                warn!(
                    "failed to register skills watcher for unknown environment `{}`",
                    environment_selection.environment_id
                );
                return Ok(Vec::new());
            };
            if environment.is_remote() {
                return Ok(Vec::new());
            }

            let config = thread.config().await;
            let plugins_input = config.plugins_config_input();
            let skills_input = SkillsLoadInput::new(
                config.cwd.clone(),
                self.plugin_runtime
                    .effective_skill_roots_for_config(&plugins_input)
                    .await,
                skill_config_layer_stack_from_config_layer_stack(&config.config_layer_stack),
                config.bundled_skills_enabled(),
            );
            let paths = self
                .skill_service
                .skill_root_paths_for_config(&skills_input, Some(environment.get_filesystem()))
                .await
                .into_iter()
                .map(|root| SkillWatchPath {
                    path: root.into_path_buf(),
                    recursive: true,
                })
                .collect();
            Ok(paths)
        })
    }
}

impl thread_service_api::LiveThreadUsageRuntime for ThreadServiceState {
    fn thread_usage_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
        context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<thread_service_api::LiveThreadUsageSnapshot>,
    > {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            Ok(thread.usage_snapshot(context_usage_mode).await)
        })
    }
}

impl thread_service_api::LiveThreadGoalRuntime for ThreadServiceState {
    fn prepare_thread_external_goal_mutation<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.prepare_external_goal_mutation().await;
            Ok(())
        })
    }

    fn apply_thread_external_goal_set<'a>(
        &'a self,
        thread_id: ThreadId,
        external_set: ExternalGoalSet,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.apply_external_goal_set(external_set).await;
            Ok(())
        })
    }

    fn apply_thread_external_goal_clear<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.apply_external_goal_clear().await;
            Ok(())
        })
    }

    fn apply_thread_goal_resume_runtime_effects<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread_service_api::LiveThreadHandle::apply_goal_resume_runtime_effects(thread.as_ref())
                .await
        })
    }

    fn continue_thread_active_goal_if_idle<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<()>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread_service_api::LiveThreadHandle::continue_active_goal_if_idle(thread.as_ref())
                .await
        })
    }
}

impl thread_service_api::LiveThreadElicitationRuntime for ThreadServiceState {
    fn increment_thread_out_of_band_elicitation_count<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<u64>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.increment_out_of_band_elicitation_count().await
        })
    }

    fn decrement_thread_out_of_band_elicitation_count<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<u64>> {
        Box::pin(async move {
            let thread = self.get_thread(thread_id).await?;
            thread.decrement_out_of_band_elicitation_count().await
        })
    }
}

impl thread_service_api::LiveThreadStateRuntimeSource for ThreadServiceState {
    fn thread_state_runtime(&self) -> Option<state_api::SharedStateDbRuntime> {
        self.state_db
            .as_ref()
            .map(|state_db| Arc::clone(state_db) as state_api::SharedStateDbRuntime)
    }
}

macro_rules! delegate_thread_service_state_runtime {
    (
        $runtime:path {
            $(
                fn $method:ident($($arg:ident : $arg_ty:ty),* $(,)?) -> $ret:ty;
            )*
        }
    ) => {
        #[allow(clippy::manual_async_fn)]
        impl $runtime for ThreadService {
            $(
                fn $method(&self, $($arg: $arg_ty),*) -> $ret {
                    <ThreadServiceState as $runtime>::$method(self.state.as_ref() $(, $arg)*)
                }
            )*
        }
    };
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadCommandRuntime {
        fn submit_live_thread_op(thread_id: ThreadId, op: Op)
            -> thread_service_api::ThreadServiceFuture<'_, CodexResult<String>>;

        fn submit_live_thread_op_with_trace(
            thread_id: ThreadId,
            op: Op,
            trace: Option<W3cTraceContext>,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<String>>;

        fn set_live_thread_app_server_client_info(
            thread_id: ThreadId,
            info: thread_service_api::AppServerClientInfo,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadClientRecoveryRuntime {
        fn record_live_thread_client_recovery(
            thread_id: ThreadId,
            event: protocol::protocol::ClientRecoveryEvent,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<bool>>;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadHistoryRuntime {
        fn live_thread_display_snapshot(thread_id: ThreadId)
            -> thread_service_api::ThreadServiceFuture<
                '_,
                CodexResult<thread_service_api::LiveThreadDisplaySnapshot>,
            >;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadPresentationRuntime {
        fn live_thread_presentation_identity(thread_id: ThreadId)
            -> thread_service_api::ThreadServiceFuture<
                '_,
                CodexResult<thread_service_api::LiveThreadPresentationIdentity>,
            >;
        fn live_thread_name(thread_id: ThreadId)
            -> thread_service_api::ThreadServiceFuture<'_, CodexResult<Option<String>>>;
    }
}

impl thread_service_api::LiveThreadListenerRuntime for ThreadService {
    fn live_thread_listener_handle<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<
        'a,
        CodexResult<Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>>,
    > {
        thread_service_api::LiveThreadListenerRuntime::live_thread_listener_handle(
            self.state.as_ref(),
            thread_id,
        )
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadTurnRuntime {
        fn update_live_thread_run_config(
            thread_id: ThreadId,
            run_config: protocol::protocol::ThreadRunConfig,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn validate_live_thread_turn_context_overrides(
            thread_id: ThreadId,
            overrides: thread_service_api::CodexThreadTurnContextOverrides,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn apply_live_thread_persisted_resume_metadata(
            thread_id: ThreadId,
            expected_owner: Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>,
            resume_config: thread_service_api::LiveThreadResumeConfig,
            cwd: AbsolutePathBuf,
            root_agent_path: Option<String>,
            root_agent_role: Option<String>,
            hooks_policy: thread_service_api::LiveThreadHooksPolicy,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn ensure_live_thread_startup_prewarm(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadInspectionRuntime {
        fn native_admission_revision() -> usize;

        fn has_live_turn_or_pending_input(thread_id: ThreadId)
            -> thread_service_api::ThreadServiceFuture<'_, bool>;

        fn list_live_thread_ids()
            -> thread_service_api::ThreadServiceFuture<'_, Vec<ThreadId>>;

        fn is_live_thread_loaded(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool>;

        fn live_thread_info(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<thread_service_api::LiveThreadInfo>>;

        fn live_thread_snapshot(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<thread_service_api::LiveThreadSnapshot>>;

        fn live_thread_config_snapshot(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<thread_service_api::ThreadConfigSnapshot>>;

        fn live_thread_config_refresh_snapshot(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<thread_service_api::LiveThreadConfigRefreshSnapshot>>;

        fn live_thread_feature_enabled(
            thread_id: ThreadId,
            feature: Feature,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<bool>>;
    }
}

impl thread_service_api::LiveThreadFeedbackRuntime for ThreadService {
    fn list_agent_subtree_thread_ids<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Vec<ThreadId>>> {
        Box::pin(async move {
            self.agent_control()
                .list_agent_subtree_thread_ids(thread_id)
                .await
        })
    }

    fn live_thread_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Option<PathBuf>>> {
        thread_service_api::LiveThreadFeedbackRuntime::live_thread_rollout_path(
            self.state.as_ref(),
            thread_id,
        )
    }

    fn thread_guardian_trunk_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Option<PathBuf>>> {
        thread_service_api::LiveThreadFeedbackRuntime::thread_guardian_trunk_rollout_path(
            self.state.as_ref(),
            thread_id,
        )
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadSkillWatchRuntime {
        fn thread_skill_watch_paths(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<Vec<SkillWatchPath>>>;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadUsageRuntime {
        fn thread_usage_snapshot(
            thread_id: ThreadId,
            context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<thread_service_api::LiveThreadUsageSnapshot>,
        >;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadGoalRuntime {
        fn prepare_thread_external_goal_mutation(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn apply_thread_external_goal_set(
            thread_id: ThreadId,
            external_set: ExternalGoalSet,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn apply_thread_external_goal_clear(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn apply_thread_goal_resume_runtime_effects(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;

        fn continue_thread_active_goal_if_idle(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>>;
    }
}

delegate_thread_service_state_runtime! {
    thread_service_api::LiveThreadElicitationRuntime {
        fn increment_thread_out_of_band_elicitation_count(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<u64>>;

        fn decrement_thread_out_of_band_elicitation_count(
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<u64>>;
    }
}

fn stored_thread_to_initial_history(
    stored_thread: StoredThread,
    rollout_path: Option<PathBuf>,
) -> CodexResult<InitialHistory> {
    let thread_id = stored_thread.thread_id;
    let history = stored_thread.history.ok_or_else(|| {
        CodexErr::Fatal(format!(
            "thread {thread_id} did not include persisted history"
        ))
    })?;
    Ok(InitialHistory::Resumed(ResumedHistory {
        conversation_id: thread_id,
        history: history.items,
        rollout_path: rollout_path.or(stored_thread.rollout_path),
    }))
}

/// Waits for a shutdown session loop to terminate, unbounded.
///
/// The shared shutdown path must never time out on its own: app-server wraps it
/// in its own timeout and classifies a wedged loop as `TimedOut` (leaving the
/// thread loaded). Returning early here would instead look like `Complete`, let
/// the caller drop the thread while its session loop still runs, and let a
/// later resume open a second writer on the same rollout. Keep this unbounded
/// so that distinction stays intact; only the deletion path bounds its wait.
async fn wait_for_shared_shutdown_termination(terminated: impl std::future::Future<Output = ()>) {
    terminated.await;
}

/// Waits for a deleted thread's session loop to terminate, bounded by
/// [`AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT`].
///
/// A timeout only drops the confirmation wait; the shutdown op was already
/// submitted, so deletion proceeds. This never applies to the shared shutdown
/// path, which must keep its unbounded wait for app-server to classify
/// `TimedOut` correctly.
async fn wait_for_agent_delete_termination(
    thread_id: ThreadId,
    terminated: impl std::future::Future<Output = ()>,
) {
    if tokio::time::timeout(AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT, terminated)
        .await
        .is_err()
    {
        let timeout_ms = u64::try_from(AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT.as_millis())
            .unwrap_or(u64::MAX);
        warn!(
            %thread_id,
            timeout_ms,
            "agent deletion shutdown did not confirm session loop termination before deadline"
        );
    }
}

/// Extracts the identity fields that classify an external provider thread from
/// a SQLite metadata row.
///
/// Returns `None` when the row cannot be projected faithfully, so the caller
/// falls back to the full read. The strictness is deliberate:
/// - `source` is a serialized `SessionSource`; an unparseable value falls back
///   to `SessionSource::Unknown`, matching the store's projection.
/// - `thread_source` is already a typed `Option<ThreadSource>` here (the store
///   projection rejects unknown strings before we see them), so a blank/unknown
///   stored string never reaches this function as `Some(User)`.
fn metadata_external_thread(
    thread_id: ThreadId,
    metadata: &state_api::ThreadMetadata,
) -> Option<bool> {
    if metadata.id != thread_id {
        return None;
    }
    let source = thread_store_api::parse_session_source(&metadata.source);
    Some(thread_store_api::is_external_thread_facts(
        thread_store_api::PersistedExternalThreadFacts {
            model_provider: metadata.model_provider.as_str(),
            source: &source,
            thread_source: metadata.thread_source,
            agent_role: metadata.agent_role.as_deref(),
            agent_nickname: metadata.agent_nickname.as_deref(),
        },
    ))
}

#[allow(clippy::manual_async_fn)]
fn thread_store_rollout_read_error(err: ThreadStoreError) -> CodexErr {
    match err {
        ThreadStoreError::ThreadNotFound { thread_id } => CodexErr::ThreadNotFound(thread_id),
        ThreadStoreError::InvalidRequest { message } => CodexErr::InvalidRequest(message),
        err => CodexErr::Fatal(format!("failed to read thread by rollout path: {err}")),
    }
}

fn persisted_provider_facts_read_error(thread_id: ThreadId, err: ThreadStoreError) -> CodexErr {
    match err {
        ThreadStoreError::ThreadNotFound { thread_id } => CodexErr::ThreadNotFound(thread_id),
        ThreadStoreError::InvalidRequest { message }
            if message == format!("no rollout found for thread id {thread_id}") =>
        {
            CodexErr::ThreadNotFound(thread_id)
        }
        ThreadStoreError::InvalidRequest { message } => CodexErr::InvalidRequest(message),
        err => CodexErr::Fatal(format!(
            "failed to read persisted provider facts for thread {thread_id}: {err}"
        )),
    }
}

fn persisted_provider_facts_rollout_read_error(err: ThreadStoreError) -> CodexErr {
    match err {
        ThreadStoreError::ThreadNotFound { thread_id } => CodexErr::ThreadNotFound(thread_id),
        ThreadStoreError::InvalidRequest { message } => CodexErr::InvalidRequest(message),
        err => CodexErr::Fatal(format!(
            "failed to read persisted provider facts by rollout path: {err}"
        )),
    }
}

fn thread_store_metadata_update_error(thread_id: ThreadId, err: ThreadStoreError) -> CodexErr {
    match err {
        ThreadStoreError::ThreadNotFound { thread_id } => CodexErr::ThreadNotFound(thread_id),
        ThreadStoreError::InvalidRequest { message } => CodexErr::InvalidRequest(message),
        ThreadStoreError::Unsupported { operation } => CodexErr::UnsupportedOperation(format!(
            "thread metadata update is not supported by this store: {operation}"
        )),
        err => CodexErr::Fatal(format!(
            "failed to update thread metadata {thread_id}: {err}"
        )),
    }
}

#[cfg(test)]
impl ThreadServiceState {
    pub(crate) async fn register_external_live_thread_snapshot(
        &self,
        thread_id: ThreadId,
        snapshot: LiveThreadSnapshot,
        status: AgentStatus,
    ) {
        self.register_external_live_thread_snapshot_with_features(
            thread_id,
            snapshot,
            Vec::new(),
            None,
            codex_features::Features::with_defaults(),
            status,
            Vec::new(),
        )
        .await;
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
