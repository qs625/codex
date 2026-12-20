//! Core-independent live thread operation API.
//!
//! `thread-store-api` owns persisted thread storage. This crate is the
//! unified public API surface for live thread runtime access, including the
//! previous session-facing traits that are now treated as part of the thread
//! runtime boundary.

mod exec_runtime;
mod session_contracts;
mod turn_diff_tracker;

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;

use config_state::ConfigLayerEntry;
use config_types::ConstraintResult;
use features::Feature;
use utils_absolute_path::AbsolutePathBuf;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::config_types::ApprovalsReviewer;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::config_types::ReasoningSummary;
use protocol::error::ProtocolResult;
use protocol::models::ActivePermissionProfile;
use protocol::models::PermissionProfile;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::AgentStatus;
use protocol::protocol::AskForApproval;
use protocol::protocol::Event;
use protocol::protocol::GitInfo;
use protocol::protocol::Op;
use protocol::protocol::RolloutItem;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadContextUsage;
use protocol::protocol::ThreadRunConfig;
use protocol::protocol::ThreadSkill;
use protocol::protocol::ThreadSource;
use protocol::protocol::TokenUsageInfo;
use protocol::protocol::W3cTraceContext;
use skill_service_api::SkillWatchPath;
use state_api::ExternalGoalSet;
use state_api::SharedStateDbRuntime;
use thread_store_api::StoredThreadHistory;
use thread_store_api::ThreadStoreResult;

pub use exec_runtime::*;
pub use session_contracts::*;
pub use turn_diff_tracker::TurnDiffTracker;

/// Live thread configuration data needed by clients and persisted metadata paths.
///
/// This DTO intentionally contains only copied configuration values. Runtime
/// helpers that require sandbox, permission, or service implementations should
/// live in the consumer crate instead of pulling those implementations into this
/// API crate.
#[derive(Clone, Debug)]
pub struct ThreadConfigSnapshot {
    pub model: String,
    pub model_provider_id: String,
    pub service_tier: Option<String>,
    pub approval_policy: AskForApproval,
    pub approvals_reviewer: ApprovalsReviewer,
    pub permission_profile: PermissionProfile,
    pub active_permission_profile: Option<ActivePermissionProfile>,
    pub cwd: AbsolutePathBuf,
    pub workspace_roots: Vec<AbsolutePathBuf>,
    pub ephemeral: bool,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub personality: Option<Personality>,
    pub session_source: SessionSource,
    pub root_agent_role: Option<String>,
    /// One-line description of the durable root agent role, when present.
    pub root_agent_role_description: Option<String>,
    /// Developer instructions of the durable root agent role, when present.
    pub root_agent_role_instructions: Option<String>,
    pub thread_source: Option<ThreadSource>,
}

impl ThreadConfigSnapshot {
    /// Provider id for a user-facing root thread execution context.
    ///
    /// This is provider-neutral identity metadata: callers still decide whether
    /// the provider id is native or external by consulting their provider
    /// catalog/capabilities.
    pub fn root_execution_provider_id(&self) -> Option<&str> {
        if !self.session_source.is_non_root_agent()
            && self.thread_source == Some(ThreadSource::User)
            && self.root_agent_role.is_none()
        {
            return Some(self.model_provider_id.as_str());
        }
        None
    }
}

/// Copied live thread config context needed to refresh app-server-owned MCP config.
///
/// This carries only the working directory and session config layers needed to
/// rebuild the latest effective app-server config while preserving
/// session-scoped overrides. It does not expose the concrete runtime `Config`.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveThreadConfigRefreshSnapshot {
    pub cwd: AbsolutePathBuf,
    pub session_layers: Vec<ConfigLayerEntry>,
}

/// Opaque effective config resolved by the app-server for a persisted native
/// thread resume. Concrete live-thread runtimes downcast it internally without
/// forcing this API crate to depend on the native config crate.
pub type LiveThreadResumeConfig = Arc<dyn Any + Send + Sync>;

/// Turn context overrides that a caller wants to apply to the next live turn.
///
/// This is a data-only request shape. Validation and application belong to the
/// concrete live thread runtime.
#[derive(Clone, Default)]
pub struct ThreadTurnContextOverrides {
    pub cwd: Option<PathBuf>,
    pub workspace_roots: Option<Vec<AbsolutePathBuf>>,
    pub profile_workspace_roots: Option<Vec<AbsolutePathBuf>>,
    pub approval_policy: Option<AskForApproval>,
    pub approvals_reviewer: Option<ApprovalsReviewer>,
    pub sandbox_policy: Option<SandboxPolicy>,
    pub permission_profile: Option<PermissionProfile>,
    pub active_permission_profile: Option<ActivePermissionProfile>,
    pub model_provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<Option<ReasoningEffort>>,
    pub summary: Option<ReasoningSummary>,
    pub service_tier: Option<Option<String>>,
    pub collaboration_mode: Option<CollaborationMode>,
    pub personality: Option<Personality>,
}

/// Canonical coarse runtime state for a live thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadRuntimeStatus {
    Active,
    IdleWaitCommand,
    IdleWaitChild,
    IdleWaitEventSubscription,
    Complete,
}

/// Lightweight identity metadata for a loaded live thread.
///
/// This intentionally excludes config snapshots, stores, and runtime services so
/// app/server consumers can avoid depending on concrete core thread types for
/// basic identity checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveThreadInfo {
    pub session_id: SessionId,
    pub rollout_path: Option<PathBuf>,
}

/// Lightweight live thread snapshot for presentation and status caches.
///
/// This intentionally excludes live history, config handles, stores, and event
/// streams. Consumers that need those runtime capabilities should use a
/// concrete owner crate API instead of growing this DTO.
#[derive(Clone, Debug)]
pub struct LiveThreadSnapshot {
    pub info: LiveThreadInfo,
    pub config_snapshot: ThreadConfigSnapshot,
}

/// One user input that is still waiting in the live thread's next-turn queue.
///
/// This is a runtime projection of `Session::idle_pending_input`, not durable
/// state: it is only available while the thread is loaded and is empty after a
/// cold read or a runtime restart. It never carries durable schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingInputSummary {
    pub id: String,
    pub preview: String,
    pub queued_at_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct LiveThreadUsageSnapshot {
    pub cache_usage: Option<protocol::protocol::CacheUsageSnapshot>,
    pub token_usage: Option<TokenUsageInfo>,
    pub context_usage: Option<ThreadContextUsage>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveThreadContextUsageMode {
    Exclude,
    Include,
    IncludeIfTokenUsagePresent,
}

/// Ordered display facts owned by a loaded live thread.
///
/// This is the authoritative source for reconstructing the current conversation
/// view of a loaded thread. Persisted history is a durability/cold-restore
/// source and must not be merged into this snapshot by consumers.
#[derive(Clone, Debug, Default)]
pub struct LiveThreadDisplaySnapshot {
    pub cache_usage: Option<protocol::protocol::CacheUsageSnapshot>,
    /// Shared display items. Callers that only read may project from this
    /// without cloning payloads; callers that need owned mutations must
    /// materialize.
    pub items: Vec<std::sync::Arc<RolloutItem>>,
    /// Monotonic revision of `items`, bumped on every mutation of the visible
    /// item sequence. Callers that project the whole sequence can cache their
    /// result against this value instead of re-deriving it on every read.
    pub items_revision: u64,
    pub token_usage: Option<TokenUsageInfo>,
    pub context_usage: Option<ThreadContextUsage>,
    pub active_subscription_events_start: usize,
    pub presentation: LiveThreadPresentationSnapshot,
}

#[derive(Clone, Debug, Default)]
pub struct LiveThreadPresentationSnapshot {
    pub forked_from_id: Option<ThreadId>,
    pub preview: String,
    pub name: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub cli_version: String,
    pub git_info: Option<GitInfo>,
    pub skills: Vec<ThreadSkill>,
}

/// Identity facts read atomically from the current live presentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveThreadPresentationIdentity {
    pub name: Option<String>,
    pub forked_from_id: Option<ThreadId>,
}

/// Runtime facts needed to decide whether a live thread is still active.
///
/// This is intentionally data-only so agent orchestration can consume thread
/// activity without depending on concrete session or thread implementation
/// types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveThreadActivitySnapshot {
    pub active_event_subscription_count: usize,
    pub has_active_turn: bool,
    pub status: Option<AgentStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppServerClientInfo {
    pub app_server_client_name: Option<String>,
    pub app_server_client_version: Option<String>,
    pub mcp_elicitations_auto_deny: bool,
}

#[derive(Clone, Debug)]
pub enum ThreadCreatedEvent {
    Started(ThreadId),
    Resumed(ThreadId),
    LiveEvent {
        thread_id: ThreadId,
        turn_id: String,
        event: protocol::protocol::EventMsg,
    },
    StatusChanged {
        thread_id: ThreadId,
        agent_status: Option<AgentStatus>,
    },
}

impl ThreadCreatedEvent {
    pub fn thread_id(&self) -> ThreadId {
        match self {
            Self::Started(thread_id) | Self::Resumed(thread_id) => *thread_id,
            Self::LiveEvent { thread_id, .. } => *thread_id,
            Self::StatusChanged { thread_id, .. } => *thread_id,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ThreadShutdownReport {
    pub completed: Vec<ThreadId>,
    pub submit_failed: Vec<ThreadId>,
    pub timed_out: Vec<ThreadId>,
}

#[derive(Default)]
pub struct ActiveEventSubscriptionTracker {
    counts_by_thread_id: Mutex<HashMap<ThreadId, usize>>,
}

impl ActiveEventSubscriptionTracker {
    pub fn set_active_count(&self, thread_id: ThreadId, active_count: usize) {
        let mut counts_by_thread_id = self.counts_by_thread_id();
        if active_count == 0 {
            counts_by_thread_id.remove(&thread_id);
        } else {
            counts_by_thread_id.insert(thread_id, active_count);
        }
    }

    pub fn active_count(&self, thread_id: ThreadId) -> usize {
        self.counts_by_thread_id()
            .get(&thread_id)
            .copied()
            .unwrap_or(0)
    }

    fn counts_by_thread_id(&self) -> MutexGuard<'_, HashMap<ThreadId, usize>> {
        match self.counts_by_thread_id.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Read-only activity surface for agent/thread lifecycle decisions.
///
/// Implementations should gather copied runtime facts from the concrete thread
/// owner and must not expose session or thread implementation handles through
/// this API.
pub trait LiveThreadActivitySource: Send + Sync {
    fn live_thread_activity_snapshot(
        &self,
        thread_id: ThreadId,
    ) -> impl Future<Output = LiveThreadActivitySnapshot> + Send + '_;
}

/// Command surface for live thread operations that do not need concrete handles.
///
/// Implementations own thread lookup, operation submission, and client-info
/// writes. Lifecycle teardown/status callers should use `ThreadLifecycleRuntime`
/// so command runtime stays focused on driving live operations during the
/// provider boundary migration.
pub trait LiveThreadCommandRuntime: Send + Sync {
    fn submit_live_thread_op<'a>(
        &'a self,
        thread_id: ThreadId,
        op: Op,
    ) -> ThreadServiceFuture<'a, ProtocolResult<String>>;

    fn submit_live_thread_op_with_trace<'a>(
        &'a self,
        thread_id: ThreadId,
        op: Op,
        trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<String>>;

    fn set_live_thread_app_server_client_info<'a>(
        &'a self,
        thread_id: ThreadId,
        info: AppServerClientInfo,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;
}

/// Trusted host surface for recording a typed, durable client recovery fact.
pub trait LiveThreadClientRecoveryRuntime: Send + Sync {
    /// Persist and publish the recovery event. Returns false when recovery_id
    /// was already present in the thread rollout.
    fn record_live_thread_client_recovery<'a>(
        &'a self,
        thread_id: ThreadId,
        event: protocol::protocol::ClientRecoveryEvent,
    ) -> ThreadServiceFuture<'a, ProtocolResult<bool>>;
}

/// Display snapshot surface for loaded live threads.
pub trait LiveThreadHistoryRuntime: Send + Sync {
    /// Return the complete authoritative display snapshot for a loaded thread.
    fn live_thread_display_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadDisplaySnapshot>>;
}

/// Copied presentation facts owned by loaded live threads.
pub trait LiveThreadPresentationRuntime: Send + Sync {
    /// Return identity without copying display history or consulting cold storage.
    fn live_thread_presentation_identity<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadPresentationIdentity>>;

    /// Return the current user-facing name without loading persisted thread history.
    fn live_thread_name<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Option<String>>>;
}

/// Live thread surface needed by listener/event-stream orchestration.
pub trait LiveThreadListenerHandle: Send + Sync {
    fn next_event<'a>(&'a self) -> ThreadServiceFuture<'a, ProtocolResult<Event>>;
}

impl<T> LiveThreadListenerHandle for T
where
    T: LiveThreadHandle + ?Sized,
{
    fn next_event<'a>(&'a self) -> ThreadServiceFuture<'a, ProtocolResult<Event>> {
        Box::pin(LiveThreadHandle::next_event(self))
    }
}

/// Listener/event-stream lookup surface for loaded live threads.
pub trait LiveThreadListenerRuntime: Send + Sync {
    fn live_thread_listener_handle<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Option<Arc<dyn LiveThreadListenerHandle>>>>;
}

/// Turn preflight surface for live threads without exposing concrete handles.
///
/// Implementations validate turn-scoped inputs against the live thread but do
/// not enqueue or apply those inputs.
/// Whether a persisted-resume metadata application must also rebuild the
/// session hook runtime.
///
/// Only turn admission consumes the session hook runtime; a read-only refresh
/// publishes the same session settings without paying for a hook rebuild. The
/// next turn admission still rebuilds hooks, so hook and skill freshness is
/// unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveThreadHooksPolicy {
    Rebuild,
    Skip,
}

pub trait LiveThreadTurnRuntime: Send + Sync {
    /// Persist and apply one atomic current run configuration update.
    fn update_live_thread_run_config<'a>(
        &'a self,
        thread_id: ThreadId,
        run_config: ThreadRunConfig,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Validate turn context overrides before accepting new turn input.
    fn validate_live_thread_turn_context_overrides<'a>(
        &'a self,
        thread_id: ThreadId,
        overrides: ThreadTurnContextOverrides,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Reapply persisted root-thread metadata to an already-loaded native
    /// thread before accepting input for a resumed thread.
    fn apply_live_thread_persisted_resume_metadata<'a>(
        &'a self,
        thread_id: ThreadId,
        expected_owner: Option<Arc<dyn LiveThreadListenerHandle>>,
        resume_config: LiveThreadResumeConfig,
        cwd: AbsolutePathBuf,
        root_agent_role: Option<String>,
        root_agent_role_description: Option<String>,
        root_agent_role_instructions: Option<String>,
        root_applied_base_instructions: Option<String>,
        hooks_policy: LiveThreadHooksPolicy,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Schedule the background turn prewarm for an already-loaded thread.
    ///
    /// A thread restored only to serve `thread/read` defers its prewarm but
    /// stays loaded, so the later `turn/start` joins it and never rebuilds the
    /// session. This gives that path a way to request the prewarm before the
    /// first turn runs. Implementations must be idempotent.
    fn ensure_live_thread_startup_prewarm<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;
}

/// Read-only inspection surface for live threads without exposing concrete handles.
///
/// Implementations should return copied snapshots derived from the concrete
/// thread owner. Consumers should use this trait when they only need feature
/// flags, configuration, or the loaded live thread set.
pub trait LiveThreadInspectionRuntime: Send + Sync {
    /// Ordered user messages still waiting for the next turn of a loaded
    /// thread.
    ///
    /// Reads only the session-owned idle next-turn queue; input already steered
    /// into an active turn is not reported. Defaults to empty so runtimes that
    /// never queue next-turn input need no implementation. The value is a live
    /// runtime projection and is intentionally empty for cold or restarted
    /// threads (no durable schema backs it).
    fn live_thread_pending_input(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<'_, Vec<PendingInputSummary>> {
        Box::pin(async { Vec::new() })
    }

    /// Process ids of commands that are still running for this thread right now.
    ///
    /// This is the authoritative liveness source for persisted command display
    /// facts: a persisted `active-commands` projection can keep an in-progress
    /// item whose process already exited (a background command with no durable
    /// end event). Callers that render "running" facts must reconcile against
    /// this set instead of trusting the projection alone.
    fn live_running_command_process_ids(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<'_, Vec<i32>> {
        Box::pin(async { Vec::new() })
    }

    /// A process-local change detector that survives removal of a live thread.
    fn native_admission_revision(&self) -> usize {
        0
    }

    fn has_live_turn_or_pending_input(&self, _thread_id: ThreadId) -> ThreadServiceFuture<'_, bool> {
        Box::pin(async { false })
    }

    fn list_live_thread_ids<'a>(&'a self) -> ThreadServiceFuture<'a, Vec<ThreadId>>;

    fn is_live_thread_loaded<'a>(&'a self, thread_id: ThreadId) -> ThreadServiceFuture<'a, bool>;

    fn live_thread_info<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadInfo>>;

    fn live_thread_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadSnapshot>>;

    fn live_thread_config_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<ThreadConfigSnapshot>>;

    fn live_thread_config_refresh_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadConfigRefreshSnapshot>>;

    fn live_thread_feature_enabled<'a>(
        &'a self,
        thread_id: ThreadId,
        feature: Feature,
    ) -> ThreadServiceFuture<'a, ProtocolResult<bool>>;
}

/// Feedback collection surface for live thread metadata without exposing handles.
///
/// Implementations own any provider-specific lookup required to gather copied
/// thread ids and rollout paths used by feedback uploads.
pub trait LiveThreadFeedbackRuntime: Send + Sync {
    /// List `thread_id` plus all known live/persisted descendants in its agent subtree.
    fn list_agent_subtree_thread_ids<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Vec<ThreadId>>>;

    /// Return the rollout path currently owned by a loaded live thread.
    ///
    /// This does not consult cold storage. Callers own any persisted fallback
    /// policy needed when the thread is not loaded or has no rollout path.
    fn live_thread_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Option<PathBuf>>>;

    /// Return the guardian trunk rollout path for a specific live thread.
    fn thread_guardian_trunk_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Option<PathBuf>>>;
}

/// Skill watch path resolution surface without exposing concrete thread handles.
///
/// Implementations return copied watch path data for a live thread. Listener
/// setup should fall back independently if this resolution fails.
pub trait LiveThreadSkillWatchRuntime: Send + Sync {
    /// Return file-system paths that should be watched for skill changes.
    fn thread_skill_watch_paths<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<Vec<SkillWatchPath>>>;
}

/// Usage read surface without exposing concrete thread handles.
///
/// Implementations return copied usage snapshots for live threads. Persisted
/// history and live turn merge behavior should stay with their own runtimes.
pub trait LiveThreadUsageRuntime: Send + Sync {
    /// Return a copied usage snapshot for a specific live thread.
    ///
    /// Context usage requires scanning live history, so callers must request it
    /// only when persisted usage facts cannot satisfy their policy.
    fn thread_usage_snapshot<'a>(
        &'a self,
        thread_id: ThreadId,
        context_usage_mode: LiveThreadContextUsageMode,
    ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadUsageSnapshot>>;
}

/// Goal runtime side-effect surface without exposing concrete thread handles.
///
/// App-server owns the persisted goal mutation. Implementations should only
/// prepare or apply live runtime effects around that externally persisted fact.
pub trait LiveThreadGoalRuntime: Send + Sync {
    /// Prepare a specific live thread for an externally persisted goal mutation.
    fn prepare_thread_external_goal_mutation<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Apply runtime effects for an externally persisted goal set/update.
    fn apply_thread_external_goal_set<'a>(
        &'a self,
        thread_id: ThreadId,
        external_set: ExternalGoalSet,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Apply runtime effects for an externally persisted goal clear.
    fn apply_thread_external_goal_clear<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Restore goal runtime state after a caller has replayed or resumed a thread.
    fn apply_thread_goal_resume_runtime_effects<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;

    /// Continue an active goal for a specific live thread if that thread is idle.
    fn continue_thread_active_goal_if_idle<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<()>>;
}

/// Out-of-band elicitation pause counter surface for live threads.
///
/// Implementations own the live counter state transitions. Callers should use
/// the returned count to report paused state instead of deriving or mutating
/// session pause state directly.
pub trait LiveThreadElicitationRuntime: Send + Sync {
    /// Increment the out-of-band elicitation pause counter for a live thread.
    fn increment_thread_out_of_band_elicitation_count<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<u64>>;

    /// Decrement the out-of-band elicitation pause counter for a live thread.
    fn decrement_thread_out_of_band_elicitation_count<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<u64>>;
}

/// Source for optional persistent thread state runtime owned by the live thread manager.
///
/// Consumers that need spawn-edge or thread metadata persistence should depend
/// on the `state-api` trait returned here instead of reaching through a
/// concrete live thread handle to find the state database implementation.
pub trait LiveThreadStateRuntimeSource: Send + Sync {
    fn thread_state_runtime(&self) -> Option<SharedStateDbRuntime>;
}

/// Minimal command/status surface for a live thread.
///
/// Implementations should delegate to the underlying session runtime instead of
/// reimplementing turn or pending-input behavior at the thread layer.
pub trait LiveThreadHandle: SessionCommandHandle + Send + Sync {
    /// Return the immutable session configured event captured when the thread started.
    fn session_configured(&self) -> SessionConfiguredEvent;

    /// Receive the next core event emitted by this live thread.
    fn next_event(&self) -> impl Future<Output = ProtocolResult<Event>> + Send + '_;

    /// Submit an operation to this thread's session.
    fn submit_thread_op(&self, op: Op) -> impl Future<Output = ProtocolResult<String>> + Send + '_;

    /// Return the latest agent lifecycle status for this thread.
    fn agent_status(&self) -> impl Future<Output = AgentStatus> + Send + '_;

    /// Return the coarse runtime status used by thread tree clients.
    fn runtime_thread_status(&self) -> impl Future<Output = ThreadRuntimeStatus> + Send + '_;

    /// Return whether a feature is enabled for this live thread.
    fn feature_enabled(&self, feature: Feature) -> bool;

    /// Return the current copied configuration snapshot for this live thread.
    fn config_snapshot(&self) -> impl Future<Output = ThreadConfigSnapshot> + Send + '_;

    /// Return the guardian trunk rollout path currently associated with this live thread.
    fn guardian_trunk_rollout_path(&self) -> impl Future<Output = Option<PathBuf>> + Send + '_;

    /// Set per-client metadata used by turn/runtime behavior.
    fn set_app_server_client_info(
        &self,
        info: AppServerClientInfo,
    ) -> impl Future<Output = ConstraintResult<()>> + Send + '_;

    /// Validate turn context overrides without committing them.
    fn validate_turn_context_overrides(
        &self,
        overrides: ThreadTurnContextOverrides,
    ) -> impl Future<Output = ConstraintResult<()>> + Send + '_;

    /// Reapply persisted root-thread metadata to this live native thread.
    fn apply_persisted_resume_metadata(
        &self,
        resume_config: LiveThreadResumeConfig,
        cwd: AbsolutePathBuf,
        root_agent_role: Option<String>,
        root_agent_role_description: Option<String>,
        root_agent_role_instructions: Option<String>,
        root_applied_base_instructions: Option<String>,
        hooks_policy: LiveThreadHooksPolicy,
    ) -> impl Future<Output = ConstraintResult<()>> + Send + '_;

    /// Return a copied usage snapshot from this live thread's session state.
    fn usage_snapshot(
        &self,
        context_usage_mode: LiveThreadContextUsageMode,
    ) -> impl Future<Output = LiveThreadUsageSnapshot> + Send + '_;

    /// Return the live persisted history owned by this thread runtime.
    fn load_history(
        &self,
        include_archived: bool,
    ) -> impl Future<Output = ThreadStoreResult<StoredThreadHistory>> + Send + '_;

    /// Request shutdown and wait until the runtime has terminated.
    fn shutdown_and_wait(&self) -> impl Future<Output = ProtocolResult<()>> + Send + '_;

    /// Wait until the runtime terminates without issuing a shutdown request.
    fn wait_until_terminated(&self) -> impl Future<Output = ()> + Send + '_;

    /// Prepare the live runtime for an externally persisted goal mutation.
    fn prepare_external_goal_mutation(&self) -> impl Future<Output = ()> + Send + '_;

    /// Apply runtime effects after a caller has replayed or resumed this thread.
    fn apply_goal_resume_runtime_effects(
        &self,
    ) -> impl Future<Output = ProtocolResult<()>> + Send + '_;

    /// Continue an active goal if the thread is currently idle.
    fn continue_active_goal_if_idle(&self) -> impl Future<Output = ProtocolResult<()>> + Send + '_;

    /// Apply runtime effects after an externally persisted goal set/update.
    fn apply_external_goal_set(
        &self,
        external_set: ExternalGoalSet,
    ) -> impl Future<Output = ()> + Send + '_;

    /// Apply runtime effects after an externally persisted goal clear.
    fn apply_external_goal_clear(&self) -> impl Future<Output = ()> + Send + '_;

    /// Increment the out-of-band elicitation pause counter.
    fn increment_out_of_band_elicitation_count(
        &self,
    ) -> impl Future<Output = ProtocolResult<u64>> + Send + '_;

    /// Decrement the out-of-band elicitation pause counter.
    fn decrement_out_of_band_elicitation_count(
        &self,
    ) -> impl Future<Output = ProtocolResult<u64>> + Send + '_;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn snapshot() -> ThreadConfigSnapshot {
        ThreadConfigSnapshot {
            model: "model".to_string(),
            model_provider_id: "opencode".to_string(),
            service_tier: None,
            approval_policy: AskForApproval::Never,
            approvals_reviewer: ApprovalsReviewer::default(),
            permission_profile: PermissionProfile::default(),
            active_permission_profile: None,
            cwd: AbsolutePathBuf::try_from(PathBuf::from("/tmp")).expect("absolute cwd"),
            workspace_roots: Vec::new(),
            ephemeral: false,
            reasoning_effort: None,
            personality: None,
            session_source: SessionSource::default(),
            root_agent_role: None,
            root_agent_role_description: None,
            root_agent_role_instructions: None,
            thread_source: Some(ThreadSource::User),
        }
    }

    #[test]
    fn root_execution_provider_id_returns_user_root_provider() {
        assert_eq!(snapshot().root_execution_provider_id(), Some("opencode"));
    }

    #[test]
    fn root_execution_provider_id_rejects_non_root_or_non_user_contexts() {
        let mut subagent = snapshot();
        subagent.session_source = SessionSource::SubAgent(
            protocol::protocol::SubAgentSource::Other("worker".to_string()),
        );
        assert_eq!(subagent.root_execution_provider_id(), None);

        let mut role_root = snapshot();
        role_root.root_agent_role = Some("reviewer".to_string());
        assert_eq!(role_root.root_execution_provider_id(), None);

        let mut non_user = snapshot();
        non_user.thread_source = None;
        assert_eq!(non_user.root_execution_provider_id(), None);
    }

    #[test]
    fn narrow_live_thread_runtime_contracts_remain_object_safe() {
        let _: Option<&dyn LiveThreadCommandRuntime> = None;
        let _: Option<&dyn LiveThreadClientRecoveryRuntime> = None;
        let _: Option<&dyn LiveThreadHistoryRuntime> = None;
        let _: Option<&dyn LiveThreadListenerHandle> = None;
        let _: Option<&dyn LiveThreadListenerRuntime> = None;
        let _: Option<&dyn LiveThreadTurnRuntime> = None;
        let _: Option<&dyn LiveThreadInspectionRuntime> = None;
        let _: Option<&dyn LiveThreadFeedbackRuntime> = None;
        let _: Option<&dyn LiveThreadSkillWatchRuntime> = None;
        let _: Option<&dyn LiveThreadUsageRuntime> = None;
        let _: Option<&dyn LiveThreadGoalRuntime> = None;
        let _: Option<&dyn LiveThreadElicitationRuntime> = None;
    }
}
