use super::*;
#[path = "approval_review_runtime.rs"]
pub(crate) mod approval_review_runtime_impl;
#[path = "approval_review_session.rs"]
pub(crate) mod approval_review_session_impl;
#[path = "approval_support.rs"]
pub(crate) mod approval_support_impl;
#[path = "mcp_session.rs"]
pub(crate) mod mcp_session_impl;
pub(crate) use super::thread_wait::ThreadWaitSource;
use super::thread_wait::ThreadWaitState;
use crate::SessionPermissionProfileUpdate;
use crate::SessionSettingsApplyCurrent;
use crate::build_session_settings_apply_plan;
use crate::initial_thread_skills;
use crate::merge_thread_skills;
use agent_runtime::AgentMetadata;
use agent_runtime::GoalRuntimeState;
use approval_service_api::ApprovalServiceApi;
use approval_service_api::ApprovalSessionCapability;
use auth_types::AuthRuntime;
use auth_types::RequestAuthSnapshot;
use auth_types::SharedAuthRuntime;
use code_mode_api::CodeModeRuntimeFactory;
use code_mode_api::CodeModeRuntimeService;
use config_types::RequirementSource;
use command_service_api::CommandServiceApi;
use config_service::ConstraintError;
use goal_service_api::GoalServiceApi;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpServiceApi;
use mcp_types::EffectiveMcpServer;
use mcp_types::McpAuthStatusEntry;
use memory_service_api::SharedMemoryToolDeveloperInstructionsProvider;
use model_service_api::CreateModelClientRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelSelectionPolicy;
use model_service_api::SharedApiRuntimeFactory;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelServiceApi;
use plugin_service_api::SharedPluginRuntime;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSkill;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnEnvironmentSelection;
use session_telemetry_api::SessionTelemetryCreateParams;
use session_telemetry_api::SharedSessionTelemetryFactory;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::Weak;
use tokio::sync::Semaphore;

/// Context for an initialized model agent
///
/// A session has at most 1 running task at a time, and can be interrupted by user input.
#[cfg(test)]
pub(crate) struct GoalContinuationBeforeLaunchHook {
    pub(crate) started_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub(crate) continue_rx: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    pub(crate) goal_read_count: std::sync::atomic::AtomicUsize,
    pub(crate) allow_missing_restart_permit: bool,
}

/// Test-only rendezvous for the unlocked turn-build phase.
#[cfg(test)]
pub(crate) struct UnlockedTurnBuildHook {
    /// Signalled once per parked unlocked build attempt.
    pub(crate) entered: Arc<tokio::sync::Semaphore>,
    /// Released by the test to let a parked attempt continue.
    pub(crate) release: Arc<tokio::sync::Semaphore>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeRestartTurnCompletion {
    Interrupted,
    CompletedAwaitingFlush,
    Completed,
}

pub struct Session {
    pub(crate) self_weak: OnceLock<Weak<Session>>,
    pub(crate) conversation_id: ThreadId,
    pub(crate) installation_id: String,
    pub(super) tx_event: Sender<Event>,
    pub(super) agent_status: watch::Sender<AgentStatus>,
    pub(super) out_of_band_elicitation_paused: watch::Sender<bool>,
    pub(super) state: Mutex<SessionState>,
    pub(crate) cache_usage: Arc<std::sync::Mutex<crate::cache_usage::CacheUsageState>>,
    pub(crate) cache_usage_write: Mutex<()>,
    /// Serializes session configuration mutations without holding `state`
    /// across persistence or other async side effects.
    pub(super) settings_update_lock: Mutex<()>,
    /// Serializes rebuild/apply cycles for the running proxy; each cycle
    /// rebuilds from the current SessionState while holding this lock.
    pub(super) managed_network_proxy_refresh_lock: Semaphore,
    /// The set of enabled features should be invariant for the lifetime of the
    /// session.
    pub(super) features: ManagedFeatures,
    pub(crate) pending_mcp_server_refresh_config: Mutex<Option<McpServerRefreshConfig>>,
    pub(crate) conversation: Arc<RealtimeConversationManager>,
    pub(crate) active_turn: Mutex<Option<ActiveTurn>>,
    /// Session-owned acknowledgement of the snapshotted interruption's flush barrier.
    /// Full session termination is a separate completion.
    pub(crate) runtime_restart_interruption:
        watch::Sender<Option<(String, Result<RuntimeRestartTurnCompletion, String>)>>,
    pub(crate) runtime_restart_operation_settled: watch::Sender<Option<String>>,
    pub(crate) native_submissions_in_handoff: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) preferred_terminal_size:
        std::sync::Mutex<Option<thread_service_api::PreferredTerminalSize>>,
    pub(super) mailbox: Mailbox,
    pub(super) mailbox_rx: Mutex<MailboxReceiver>,
    pub(crate) idle_pending_input: Mutex<Vec<crate::PendingInputItem>>,
    pub(crate) last_parent_child_notification_status: Mutex<Option<ThreadLifecycleStatus>>,
    pub(crate) last_system_error_message: Mutex<Option<String>>,
    pub(crate) model_observed_display_events: Mutex<HashMap<String, Vec<EventMsg>>>,
    pub(crate) code_mode_output_budget: Arc<Semaphore>,
    pub(crate) code_mode_output_error: Mutex<Option<String>>,
    pub(crate) code_mode_output_wake: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub(crate) code_mode_output_wake_cancellation: tokio_util::sync::CancellationToken,
    /// Periodic idle-release scan for this session's MCP children.
    pub(crate) mcp_idle_scan_handle: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Live idle-release policy and scan interval, re-read every tick so a
    /// config refresh takes effect without respawning the scan task.
    pub(crate) mcp_idle_release_policy: Mutex<Option<(super::McpIdleReleasePolicy, std::time::Duration)>>,
    pub(crate) code_mode_output_commit: Mutex<super::code_mode_output::CodeModeCommitState>,
    pub(crate) display_rollout_items: Mutex<super::display_history::DisplayRolloutItems>,
    /// Single-entry cache of the immutable sealed-prefix fold for the last
    /// prepared-dispatch lineage read. The live head segment is never cached
    /// here; it is re-folded every dispatch. Invalidated whenever the manifest
    /// segment list, rollout path, or initialization id changes.
    pub(crate) prepared_prefix_fold_cache:
        Mutex<Option<super::events_history::PreparedPrefixFoldCache>>,
    /// Per-session count of sealed-prefix folds (cache misses). Test-only so a
    /// regression test can prove repeated dispatches fold the prefix once; a
    /// per-session counter avoids cross-test flakiness that a process-global
    /// atomic would suffer under parallel `cargo test`.
    #[cfg(test)]
    pub(crate) prepared_prefix_fold_count: std::sync::atomic::AtomicUsize,
    pub(crate) display_presentation: Mutex<thread_service_api::LiveThreadPresentationSnapshot>,
    pub(crate) scheduler: Mutex<()>,
    pub(crate) code_mode_continuations: Mutex<crate::code_mode_continuation::CodeModeContinuationQueue>,
    pub(crate) code_mode_shutdown_tasks: Mutex<Vec<crate::state::RunningTask>>,
    #[cfg(test)]
    pub(crate) force_wait_command_for_tests: AtomicBool,
    #[cfg(test)]
    pub(crate) goal_continuation_before_launch_hook:
        Mutex<Option<Arc<GoalContinuationBeforeLaunchHook>>>,
    /// Test-only rendezvous used to hold turn start inside its unlocked build
    /// phase so tests can deterministically interleave a settings mutation.
    #[cfg(test)]
    pub(crate) unlocked_turn_build_hook: Mutex<Option<Arc<UnlockedTurnBuildHook>>>,
    /// Test-only count of shared MCP policy writes, used to prove that a
    /// discarded (superseded) turn attempt does not mutate MCP state.
    #[cfg(test)]
    pub(crate) mcp_policy_sync_count: std::sync::atomic::AtomicUsize,
    /// Test-only count of rollout materialize attempts, used to prove that the
    /// read-only lifecycle/goal state query does not persist when the state-DB
    /// thread row already exists.
    #[cfg(test)]
    pub(crate) rollout_materialize_count: std::sync::atomic::AtomicUsize,
    pub(crate) goal_runtime: GoalRuntimeState,
    pub(crate) guardian_review_session: approval_review_session_impl::GuardianReviewSessionManager,
    pub(crate) services: SessionServices,
    pub(super) next_internal_sub_id: AtomicU64,
    pub(super) thread_wait: ThreadWaitState,
    /// Config version the plugin cache was last populated from.
    ///
    /// Turn admission used to clear the plugin cache unconditionally before
    /// rebuilding hooks, which discarded a still-valid cache every turn. This
    /// records the `plugins_config_input()` version that the cache was last
    /// loaded with, so an unchanged config can keep the cache. Every explicit
    /// invalidation path (install, uninstall, upgrade, config handlers,
    /// `reload_user_config_layer`) clears the cache directly and does not rely
    /// on this value.
    pub(super) plugin_cache_config_version: std::sync::Mutex<Option<String>>,
    /// Config version the skills cache was last admitted from.
    ///
    /// Turn admission used to clear the skills cache unconditionally, which
    /// forced a full skill scan every turn. This records the effective
    /// skill-config version so an unchanged config can keep the cache. The
    /// cache key still varies per turn with the recomputed roots (the allowlist
    /// is applied after the scan, not keyed), so cwd and plugin-root changes do
    /// not rely on this value. Disk edits are covered by `SkillsWatcher` on
    /// local app-server threads (remote environments clear per turn in the turn
    /// build instead), and explicit invalidation paths clear the cache directly.
    pub(super) skill_cache_config_version: std::sync::Mutex<Option<String>>,
}

#[derive(Clone)]
pub(crate) struct SessionConfiguration {
    /// Provider identifier ("openai", "openrouter", ...).
    pub(super) provider: ModelProviderInfo,

    pub(super) collaboration_mode: CollaborationMode,
    pub(super) model_reasoning_summary: Option<ReasoningSummaryConfig>,
    pub(super) service_tier: Option<String>,

    /// Developer instructions that supplement the base instructions.
    pub(super) developer_instructions: Option<String>,

    /// Model instructions that are appended to the base instructions.
    pub(super) user_instructions: UserInstructionsAssembly,

    /// Personality preference for the model.
    pub(super) personality: Option<Personality>,

    /// Base instructions for the session.
    pub(super) base_instructions: String,

    /// Compact prompt override.
    pub(super) compact_prompt: Option<String>,

    /// When to escalate for approval for execution
    pub(super) approval_policy: Constrained<AskForApproval>,
    pub(super) approval_policy_is_session_override: bool,
    pub(super) approvals_reviewer: ApprovalsReviewer,
    /// Permission profile state for the session. Keep the constrained profile,
    /// active profile id, and profile-defined workspace roots in sync by using
    /// the methods below instead of mutating the fields independently.
    pub(super) permission_profile_state: PermissionProfileState,
    pub(super) permission_profile_is_session_override: bool,
    pub(super) windows_sandbox_level: WindowsSandboxLevel,

    /// Absolute working directory that should be treated as the *root* of the
    /// session. All relative paths supplied by the model as well as the
    /// execution sandbox are resolved against this directory **instead** of
    /// the process-wide current working directory.
    pub(super) cwd: AbsolutePathBuf,
    /// Thread-scoped runtime workspace roots for materializing symbolic
    /// workspace permissions at session runtime.
    pub(super) workspace_roots: Vec<AbsolutePathBuf>,
    /// Directory containing all Codex state for this session.
    pub(super) codex_home: AbsolutePathBuf,
    /// Optional user-facing name for the thread, updated during the session.
    pub(super) thread_name: Option<String>,
    /// Sticky environments for turns that do not provide a turn-local override.
    pub(super) environments: Vec<TurnEnvironmentSelection>,

    // TODO(pakrym): Remove config from here
    pub(super) original_config_do_not_use: Arc<Config>,
    /// Optional service name tag for session metrics.
    pub(super) metrics_service_name: Option<String>,
    /// Terminal identifier resolved by the composition root.
    pub(super) terminal_type: String,
    pub(super) app_server_client_name: Option<String>,
    pub(super) app_server_client_version: Option<String>,
    /// Source of the session (cli, vscode, exec, mcp, ...)
    pub(super) session_source: SessionSource,
    /// Optional analytics source classification for this thread.
    pub(super) thread_source: Option<ThreadSource>,
    /// Product-level identity mode for root threads.
    pub(super) root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    /// Metadata for a root-scope agent supplied at thread creation time.
    ///
    /// Root-scope agent threads are not represented as `SessionSource::SubAgent`,
    /// and their registry entry cannot be keyed by thread id until after the
    /// session has spawned. Keep the creation-time metadata here so initial
    /// context materialized during spawn can still use the real canonical path.
    pub(super) root_agent_metadata: Option<AgentMetadata>,
    pub(super) dynamic_tools: Vec<DynamicToolSpec>,
    pub(super) persist_extended_history: bool,
    pub(super) inherited_shell_snapshot: Option<Arc<ShellSnapshot>>,
    pub(super) user_shell_override: Option<shell::Shell>,
}

pub(crate) struct AppServerClientMetadata {
    pub(crate) client_name: Option<String>,
    pub(crate) client_version: Option<String>,
}

mod bootstrap;
mod bootstrap_support;
mod configuration;
