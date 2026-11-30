use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use crate::Mailbox;
use crate::MailboxReceiver;
use crate::PendingInputItem;
use crate::agent::AgentControl;
use crate::agent::AgentMode;
use crate::agent::AgentStatus;
use crate::agent::SpawnAgentOptions;
use crate::agent::agent_status_from_event;
use crate::agent::child_completion_content_from_status;
use crate::agent::status::child_lifecycle_status_from_agent_status;
use crate::agent::status::is_final;
use crate::build_skill_service_input_from_config;
use crate::compact;
use crate::environment_selection::ResolvedTurnEnvironments;
use crate::event_mapping::completed_display_event_from_model_item;
#[cfg(test)]
use crate::event_mapping::injected_context_item_from_response_items;
use crate::event_mapping::is_structured_display_response_item;
use crate::event_mapping::started_display_event_from_model_item;
use crate::parse_turn_item;
use crate::path_utils::normalize_for_native_workdir;
use crate::realtime_conversation::RealtimeConversationManager;
use crate::turn_metadata::TurnMetadataState;
use crate::turn_timing::now_unix_timestamp_ms;
use async_channel::Receiver;
use async_channel::Sender;
use chrono::Local;
use chrono::Utc;
use codex_agent_runtime::AgentMetadata;
use codex_agent_runtime::BudgetLimitSteering;
use codex_agent_runtime::ListedAgent;
use codex_agent_runtime::LiveAgent;
use codex_agent_runtime::TerminalMetricEmission;
use codex_agent_runtime::ThreadIdleReason;
use codex_agent_runtime::ThreadPostTurnState;
use codex_analytics_api::AnalyticsEventsClient;
use codex_analytics_api::AppInvocation;
use codex_analytics_api::InvocationType;
use codex_analytics_api::SubAgentThreadStartedInput;
use codex_analytics_api::build_track_events_context;
use codex_auth_types::AuthEnvTelemetryInput;
use codex_auth_types::AuthRuntime;
use codex_auth_types::SharedAuthRuntime;
use codex_auth_types::collect_auth_env_telemetry;
use codex_code_mode_api::CodeModeRuntimeFactory;
use codex_code_mode_api::CodeModeRuntimeService;
use codex_code_mode_api::ExecuteRequest;
use codex_code_mode_api::RuntimeResponse;
use codex_code_mode_api::WaitOutcome;
use codex_code_mode_api::WaitRequest;
use codex_extension_api::PromptSlot;
use codex_features::FEATURES;
use codex_features::Feature;
use codex_features::unstable_features_warning_event;
use codex_file_system::FileSystemSandboxContext;
use codex_file_system::LOCAL_FS;
use codex_network_proxy_api::BlockedRequestObserver;
use codex_network_proxy_api::NetworkPolicyDecider;
use codex_network_proxy_api::NetworkProxyAuditMetadata;
use codex_network_proxy_api::NetworkProxyRuntimeFactory;
use codex_network_proxy_api::SharedNetworkProxyRuntime;
use codex_network_proxy_api::SharedNetworkProxyRuntimeFactory;
use codex_openai_files_api::SharedOpenAiFileUploader;
use codex_sandboxing_api::normalize_request_permissions_response;
use codex_shell_utils::parse_command::parse_command;
use codex_utils_output_truncation::TruncationPolicy;
use command_service_api::CommandSessionError;
use command_service_api::CommandWaitOperation;
use command_service_api::CommandWaitRequest;
use command_service_api::WriteStdinOutput;
use command_service_api::WriteStdinRequest;
use config_service::ManagedFeatures;
use config_service::hook_config_layer_stack_from_config_layer_stack;
use config_service::resolve_tool_suggest_config_from_layer_stack;
use config_service::skill_config_layer_stack_from_config_layer_stack;
use exec_server_api::ExecEnvironmentProvider;
use futures::future::BoxFuture;
use futures::future::Shared;
use futures::prelude::*;
use hooks::PreToolUseHookResult;
use hooks::record_additional_contexts;
use hooks::run_post_tool_use_hooks;
use hooks::run_pre_tool_use_hooks;
use hooks_api::HooksConfig;
use hooks_api::SharedHookRuntime;
use hooks_api::SharedHookRuntimeFactory;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpIdleReleasePolicy;
use mcp_service_api::McpServiceApi;
use mcp_types::McpClientElicitationSupport;
use mcp_types::codex_apps_tools_cache_key;
use model_service::AttestationProvider;
use model_service::ModelService;
use model_service::ModelServiceRuntimeDeps;
use model_service::ModelTransportStateRegistry;
use model_service_api::ListModelsRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelSelectionPolicy;
use model_service_api::ModelServiceApi;
use model_service_api::ResolveDefaultModelRequest;
use model_service_api::SharedApiRuntimeFactory;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelProviderFactory;
use permissions_service::ExecPolicyLoader;
use permissions_service::ExecPolicyManager;
use permissions_service::validate_network_policy_amendment_host;
use protocol::AgentPath;
use protocol::ThreadId;
use protocol::approvals::ExecPolicyAmendment;
use protocol::approvals::NetworkPolicyAmendment;
use protocol::approvals::NetworkPolicyRuleAction;
use protocol::config_types::ApprovalsReviewer;
use protocol::config_types::ModeKind;
use protocol::config_types::Settings;
use protocol::config_types::WebSearchMode;
use protocol::dynamic_tools::DynamicToolResponse;
use protocol::dynamic_tools::DynamicToolSpec;
use protocol::items::TurnItem;
use protocol::items::UserMessageItem;
use protocol::models::ActivePermissionProfile;
use protocol::models::AdditionalPermissionProfile;
use protocol::models::BaseInstructions;
use protocol::models::PermissionProfile;
use protocol::models::format_allow_prefixes;
use protocol::openai_models::ModelInfo;
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::permissions::NetworkSandboxPolicy;
use protocol::protocol::FileChange;
use protocol::protocol::HasLegacyEvent;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::ItemStartedEvent;
use protocol::protocol::ResponseItemCompletedEvent;
use protocol::protocol::ResponseItemStartedEvent;
use protocol::protocol::ReviewRequest;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadContextUsageUpdatedEvent;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadLifecycleWaitReason;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnContextItem;
use protocol::protocol::TurnContextNetworkItem;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::protocol::W3cTraceContext;
use protocol::request_permissions::PermissionGrantScope;
use protocol::request_permissions::RequestPermissionProfile;
use protocol::request_permissions::RequestPermissionsArgs;
use protocol::request_permissions::RequestPermissionsEvent;
use protocol::request_permissions::RequestPermissionsResponse;
use protocol::request_user_input::RequestUserInputArgs;
use protocol::request_user_input::RequestUserInputResponse;
use rollout_trace_api::AgentResultTracePayload;
use rollout_trace_api::ThreadStartedTraceMetadata;
use rollout_trace_api::ThreadTraceContext;
use serde_json::Value;
use skill_service_api::build_available_skills;
use skill_service_api::default_skill_metadata_budget;
use skill_service_api::render::SkillRenderSideEffects;
use thread_store_api::CreateThreadParams;
use thread_store_api::LiveThreadFactory;
use thread_store_api::LiveThreadHandle;
use thread_store_api::ReadThreadParams;
use thread_store_api::ResumeThreadParams;
use thread_store_api::SharedLiveThread;
use thread_store_api::StoredThread;
use thread_store_api::ThreadEventPersistenceMode;
use thread_store_api::ThreadPersistenceMetadata;
use thread_store_api::ThreadStore;
use tokio::sync::Mutex;
use tokio::sync::RwLock;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use toml::Value as TomlValue;
use tracing::Instrument;
use tracing::debug;
use tracing::error;
use tracing::info;
use tracing::info_span;
use tracing::instrument;
use tracing::warn;
use transport_client_identity::originator;
use uuid::Uuid;

use crate::thread::ThreadConfigSnapshot;
use codex_config_types::ConfigLayerSource;
use codex_context_manager::ContextManager;
use codex_context_manager::PreviousTurnSettingsView;
use codex_context_manager::SettingsUpdateInput;
use config_service::CONFIG_TOML_FILE;
use config_service::CloudRequirementsLoader;
use config_service::Config;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigLoadOptions;
use config_service::ConfigOverrides;
use config_service::Constrained;
use config_service::ConstraintResult;
use config_service::LocalConfigLayerLoader;
use config_service::NoopThreadConfigLoader;
use config_service::PermissionProfileState;
use config_service::StartedNetworkProxy;
use config_service::config_toml::ConfigToml;
use config_service::loader::ConfigLayerLoadRequest;
use config_service::loader::ConfigLayerLoader;
use model_service_api::ModelProviderInfo;
use protocol::config_types::ShellEnvironmentPolicy;
use protocol::error::CodexErr;
use protocol::error::Result as CodexResult;
#[cfg(test)]
use protocol::exec_output::StreamOutput;
use rollout_api::initial_history_has_prior_user_turns;
use thread_service_api::PostToolUsePayload;
use tool_service_api::UPDATE_GOAL_TOOL_NAME;

mod codex_runtime;
mod config_lock;
mod cache_usage;
mod events_history;
mod display_history;

/// Process-global monotonic source for display-item revisions.
///
/// The revision keys a process-wide turn-projection cache (`thread/read`), so
/// two live display owners must never hand out the same value for the same
/// thread. A per-instance counter would restart at 1 whenever a thread is
/// unloaded and resumed into a fresh owner, letting the new owner walk back
/// onto a revision an earlier one already published and serve that stale
/// projection.
///
/// Both display owners draw from this one counter:
/// - `DisplayRolloutItems` (the in-Session mirror), and
/// - `ExternalLiveThreadRecord` (externally registered live threads).
///
/// Because every bump consumes a fresh value, a rebuilt owner can never collide
/// with a retired one, while an unchanged owner keeps returning the same value
/// and still hits the cache.
///
/// Ordering assumption: `fetch_add` wraps only after 2^64 increments, which a
/// process cannot reach; the value order therefore always matches time order
/// for the lifetime of the process.
pub(crate) fn next_display_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub(crate) use events_history::response_item_id;
pub(crate) use events_history::tool_facts;
#[cfg(test)]
pub(crate) use events_history::durable_turn_context_item;
mod handlers;
#[cfg(test)]
pub(crate) mod history_test_support;
mod multi_agents;
mod pending_input;
pub(crate) mod payload_capacity_probe;
mod code_mode_output;
mod review;
mod rollout_reconstruction;
#[allow(clippy::module_inception)]
pub(crate) mod session;
pub(crate) mod thread_wait;
pub(crate) mod turn;
pub(crate) mod turn_context;
use self::codex_runtime::CYBER_SAFETY_URL;
use self::codex_runtime::CYBER_VERIFY_URL;
pub(crate) use self::codex_runtime::Codex;
pub(crate) use self::codex_runtime::CodexSpawnArgs;
pub(crate) use self::codex_runtime::CodexSpawnOk;
pub(crate) use self::codex_runtime::INITIAL_SUBMIT_ID;
pub(crate) use self::codex_runtime::NATIVE_ADMISSION_REVISION;
pub(crate) use self::codex_runtime::QueuedSubmission;
use self::codex_runtime::LiveThreadInitGuard;
pub(crate) use self::codex_runtime::SUBMISSION_CHANNEL_CAPACITY;
pub(crate) use self::codex_runtime::SubmissionReceiver;
use self::codex_runtime::SessionLoopTermination;
use self::config_lock::export_config_lock_if_configured;
use self::config_lock::validate_config_lock_if_configured;
#[cfg(test)]
use self::handlers::submission_dispatch_span;
use self::handlers::submission_loop;
use self::review::spawn_review_thread;
use self::session::AppServerClientMetadata;
use self::session::Session;
use self::session::SessionConfiguration;
use self::turn_context::TurnContext;
use self::turn_context::TurnContextPurpose;
use self::turn_context::TurnSkillsContext;
#[cfg(test)]
mod rollout_reconstruction_tests;

use self::session::approval_support_impl::ApprovalStore;
use crate::ActiveSteerTurn;
pub(crate) use crate::SessionSettingsUpdate;
pub use crate::SteerInputError;
use crate::SteerableTaskKind;
use crate::resolve_session_service_tier;
use crate::validate_steer_input;
pub(crate) use rollout_api::PreviousTurnSettings;

fn previous_turn_settings_view(
    previous_turn_settings: Option<&PreviousTurnSettings>,
) -> Option<PreviousTurnSettingsView<'_>> {
    previous_turn_settings.map(|settings| PreviousTurnSettingsView {
        model: settings.model.as_str(),
        realtime_active: settings.realtime_active,
    })
}

use self::session::approval_review_session_impl::GuardianReviewSessionManager;
use crate::agents_md::AgentsMdManager;
use crate::agents_md::UserInstructionsAssembly;
use crate::rollout::map_session_init_error;
use crate::runtime_shell_model as shell;
use crate::runtime_shell_snapshot::ShellSnapshot;
use crate::session_startup_prewarm::SessionStartupPrewarmHandle;
use crate::state::ActiveTurn;
use crate::state::PendingRequestPermissions;
use crate::state::SessionServices;
use crate::state::SessionState;
use crate::state::TaskKind;
use crate::state_db_bridge as state_db;
use crate::state_db_bridge::StateDbHandle;
#[cfg(test)]
use crate::stream_events_utils::HandleOutputCtx;
#[cfg(test)]
use crate::stream_events_utils::handle_output_item_done;
use crate::tasks::ReviewTask;
use crate::turn_timing::TurnTimingState;
use crate::turn_timing::record_turn_ttfm_metric;
use codex_approval_service_api::ApprovalServiceApi;
use codex_approval_service_api::GuardianReviewDispatch;
use codex_approval_service_api::execpolicy_network_rule_amendment;
use codex_approval_service_api::is_guardian_reviewer_source;
use codex_approval_service_api::routes_approval_to_guardian;
use codex_auth_types::TelemetryAuthMode;
use codex_context_manager::ApprovedCommandPrefixSaved;
use codex_context_manager::AppsInstructions;
use codex_context_manager::AvailableAgentsInstructions;
use codex_context_manager::AvailablePluginsInstructions;
use codex_context_manager::AvailableSkillsInstructions;
use codex_context_manager::AvailableWorkflowsInstructions;
use codex_context_manager::CollaborationModeInstructions;
use codex_context_manager::ContextualUserFragment;
use codex_context_manager::MultiagentContext;
use codex_context_manager::NetworkRuleSaved;
use codex_context_manager::PermissionsInstructions;
use codex_context_manager::PersonalitySpecInstructions;
use codex_context_manager::UserInstructions;
use codex_git_info::get_git_repo_root;
use codex_otel::context_from_w3c_trace_context;
use codex_otel::current_span_trace_id;
use codex_otel::current_span_w3c_trace_context;
use codex_otel::set_parent_from_w3c_trace_context;
use codex_sandboxing::WindowsSandboxLevelExt;
use codex_sandboxing_api::SharedSandboxRuntime;
use codex_turn_items::realtime_text_for_event;
use codex_utils_absolute_path::AbsolutePathBuf;
use command_service_api::ExecCommandRunOutput;
use command_service_api::ExecCommandRunRequest;
use memory_service_api::SharedMemoryToolDeveloperInstructionsProvider;
use metrics_api::THREAD_STARTED_METRIC;
use permissions_service::ExecPolicyUpdateError;
use plugin_service_api::PluginRuntime;
use plugin_service_api::SharedPluginRuntime;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::config_types::ReasoningSummary as ReasoningSummaryConfig;
use protocol::config_types::WindowsSandboxLevel;
use protocol::models::ContentItem;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::openai_models::ReasoningEffort as ReasoningEffortConfig;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::AskForApproval;
use protocol::protocol::CodexErrorInfo;
use protocol::protocol::CompactedItem;
use protocol::protocol::DeprecationNoticeEvent;
use protocol::protocol::ErrorEvent;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecApprovalRequestEvent;
use protocol::protocol::InitialHistory;
use protocol::protocol::McpServerRefreshConfig;
use protocol::protocol::ModelRerouteEvent;
use protocol::protocol::ModelRerouteReason;
use protocol::protocol::ModelVerification;
use protocol::protocol::ModelVerificationEvent;
use protocol::protocol::NetworkApprovalContext;
use protocol::protocol::Op;
use protocol::protocol::RateLimitSnapshot;
use protocol::protocol::RequestUserInputEvent;
use protocol::protocol::ReviewDecision;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::SessionNetworkProxyRuntime;
use protocol::protocol::Submission;
use protocol::protocol::ThreadMemoryMode;
use protocol::protocol::ThreadRunConfig;
use protocol::protocol::ThreadRunConfigUpdatedEvent;
use protocol::protocol::TokenCountEvent;
use protocol::protocol::TokenUsage;
use protocol::protocol::TokenUsageInfo;
use protocol::protocol::WarningEvent;
use protocol::user_input::UserInput;
use session_telemetry_api::SharedSessionTelemetry;
use session_telemetry_api::SharedSessionTelemetryFactory;
use skill_service_api::SharedSkillServiceApi;
#[cfg(test)]
use skill_service_api::SkillLoadOutcome;
use tool_config::ToolEnvironmentMode;
use tool_config::ToolsConfig;
use tool_config::ToolsConfigParams;

fn session_permission_profile_state_from_config(
    config: &Config,
) -> CodexResult<PermissionProfileState> {
    Ok(config.permissions.permission_profile_state().clone())
}

/// Phase timings and lock waits measured while resuming a live thread's
/// persisted metadata.
///
/// `resume_apply_metadata_ms` in the turn/start phase log covers the whole
/// manager → thread → session chain, so it cannot tell a slow rebuild from a
/// lock wait. These fields split the same call into named phases. They are
/// always measured with `Instant` pairs only and emitted as their own
/// `app_server.performance` event, which the log DB admits at INFO.
#[derive(Clone, Copy, Debug, Default)]
struct ResumeApplyTimings {
    /// Whole call, from entry to just before the event is emitted.
    total: Duration,
    /// `user_instruction_assembly_with_fs` (AGENTS.md / instruction files).
    instr: Duration,
    /// Time spent waiting for `settings_update_lock` (concurrent turn start).
    settings_lock_wait: Duration,
    /// The whole `state` block: waiting for `state.lock()`, applying the
    /// settings overlay, and building the new effective config.
    state_block: Duration,
    /// Time spent waiting for `state.lock()` while assigning the settings.
    state_lock_wait: Duration,
    /// `emit_config_changed_contributors`.
    emit: Duration,
    /// `maybe_refresh_shell_snapshot_for_cwd` (returns immediately when the cwd
    /// is unchanged).
    shell: Duration,
    /// `skill_service.clear_cache()` (only when the skill config version
    /// changed).
    skill_clear: Duration,
    /// `plugins_manager.clear_cache()`.
    plugin_clear: Duration,
    /// `build_hooks_for_config` (plugin hook sources plus runtime creation).
    build_hooks: Duration,
    /// Inside `build_hooks`: `plugin_hook_sources_for_config`, which loads the
    /// plugin outcome and walks hook sources.
    build_hooks_plugin_sources: Duration,
    /// Inside `build_hooks`: `hook_runtime_factory.create`, which discovers
    /// handlers and constructs the runtime.
    build_hooks_runtime_create: Duration,
    /// Time spent waiting for `state.lock()` again before publishing hooks.
    final_state_lock_wait: Duration,
    /// `sync_mcp_policy_for_committed_settings`, including its lock waits.
    sync_mcp: Duration,
    /// Time spent waiting for `state.lock()` inside the MCP policy sync.
    mcp_state_lock_wait: Duration,
    /// Time spent waiting for the MCP connection manager read lock. MCP
    /// startup/refresh holds the write lock across awaits.
    mcp_read_wait: Duration,
    /// `bump_settings_revision_after_commit`.
    bump: Duration,
}

/// Lock waits inside one MCP policy sync.
#[derive(Clone, Copy, Debug, Default)]
struct McpPolicySyncWaits {
    state_lock_wait: Duration,
    mcp_read_wait: Duration,
}

/// Record the plugin config version and report whether it differs from the last
/// recorded one, so the caller can decide whether to clear the cache.
///
/// The plugin cache is already keyed by this exact version, so an unchanged
/// version means the cache is still valid and clearing it would only force a
/// full reload.
///
/// The first observation records the baseline and reports "unchanged". The
/// recorded version is per session, but `plugins_manager` (and therefore its
/// `(config_version, plugin_hooks_enabled)` cache) is shared across sessions, so
/// a fresh session's first turn may find a cache another session already warmed
/// for this exact version. Treating that first observation as a change would
/// clear the shared cache and force a full plugin reload on the warm path.
/// Recording the baseline is still required, otherwise the next real version
/// change would be misread as a first observation and never clear.
fn plugin_config_changed_since_last_load(
    last_version: &std::sync::Mutex<Option<String>>,
    plugins_input: &plugin_service_api::PluginsConfigInput,
) -> bool {
    let version = config_service::version_for_toml(
        &plugins_input.config_layer_stack.effective_config(),
    );
    let mut last_version = last_version
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match last_version.as_deref() {
        // Same version as last time: nothing to clear.
        Some(previous) if previous == version => false,
        // A real change (previous version existed and differs): clear.
        Some(_) => {
            *last_version = Some(version);
            true
        }
        // First observation: record the baseline but do not clear. The shared
        // cache may already hold a valid outcome for this version.
        None => {
            *last_version = Some(version);
            false
        }
    }
}

/// Record the skill-relevant config version and report whether it changed since
/// the last recorded one, so the caller can decide whether to clear the cache.
///
/// The skills cache key is derived per turn from freshly recomputed roots plus
/// the `[skills]` rules, so an unchanged skill config means the cache is still
/// valid and clearing it would only force a full skill scan on every turn. The
/// allowlist is applied to the cached scan rather than being part of the key, so
/// a role-only allowlist change does not invalidate it; a change from a
/// previously recorded skill config version (which includes role-derived
/// `SessionFlags` layers) still clears the cache.
///
/// The first observation records the baseline and reports "unchanged": the
/// process-wide cache may already hold a valid scan for this exact version
/// (another session warmed it), so a fresh session's first turn must not wipe
/// it. Recording the baseline is still required, otherwise the next version
/// change would be misread as a first observation.
///
/// The version is the effective config of the skill layer stack, so it also
/// moves when unrelated config changes; that only over-clears (a safe, bounded
/// cost paid when config actually changed) and never serves stale skills. Roots
/// are recomputed by `skills_for_config` on every call and feed the cache key,
/// so a cwd or plugin-root change already produces a different key without help
/// from this version.
fn skill_config_changed_since_last_load(
    last_version: &std::sync::Mutex<Option<String>>,
    skill_stack: &skill_service_api::SkillConfigLayerStack,
) -> bool {
    let version = config_service::version_for_toml(&skill_stack.effective_config());
    let mut last_version = last_version
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match last_version.as_deref() {
        // Same version as last time: nothing to clear.
        Some(previous) if previous == version => false,
        // A real change (previous version existed and differs): clear.
        Some(_) => {
            *last_version = Some(version);
            true
        }
        // First observation: record the baseline but do not clear. The shared
        // cache may already hold a valid scan for this version.
        None => {
            *last_version = Some(version);
            false
        }
    }
}

/// Split of `build_hooks_for_config` for diagnostics only.
#[derive(Clone, Copy, Debug, Default)]
struct BuildHooksTimings {
    /// `plugin_hook_sources_for_config` (plugin load + hook source walk).
    plugin_sources: Duration,
    /// `hook_runtime_factory.create` (discovery + runtime construction).
    runtime_create: Duration,
}

/// Named phase durations in emit order. `total` is emitted separately and
/// `other` is derived, so both are excluded here. The two `build_hooks_*`
/// fields are nested inside `build_hooks_ms`, so they are reported but not
/// added to the named total again.
fn resume_apply_phase_fields(timings: ResumeApplyTimings) -> [(&'static str, f64); 14] {
    let ms = |value: Duration| value.as_secs_f64() * 1000.0;
    [
        ("instr_ms", ms(timings.instr)),
        ("settings_lock_ms", ms(timings.settings_lock_wait)),
        ("state_block_ms", ms(timings.state_block)),
        ("state_lock_ms", ms(timings.state_lock_wait)),
        ("emit_ms", ms(timings.emit)),
        ("shell_ms", ms(timings.shell)),
        ("skill_clear_ms", ms(timings.skill_clear)),
        ("plugin_clear_ms", ms(timings.plugin_clear)),
        ("build_hooks_ms", ms(timings.build_hooks)),
        (
            "build_hooks_plugin_sources_ms",
            ms(timings.build_hooks_plugin_sources),
        ),
        (
            "build_hooks_runtime_create_ms",
            ms(timings.build_hooks_runtime_create),
        ),
        ("final_state_lock_ms", ms(timings.final_state_lock_wait)),
        ("sync_mcp_ms", ms(timings.sync_mcp)),
        ("bump_ms", ms(timings.bump)),
    ]
}

/// Sum of the named phases that are sequential siblings of `total`.
///
/// `state_block` contains `state_lock_wait`, and `sync_mcp` contains
/// `mcp_state_lock_wait`/`mcp_read_wait`, so the nested waits are not added
/// again.
fn resume_apply_named_total(timings: ResumeApplyTimings) -> Duration {
    timings.instr
        + timings.settings_lock_wait
        + timings.state_block
        + timings.emit
        + timings.shell
        + timings.skill_clear
        + timings.plugin_clear
        + timings.build_hooks
        + timings.final_state_lock_wait
        + timings.sync_mcp
        + timings.bump
}

fn resume_apply_other(timings: ResumeApplyTimings) -> Duration {
    timings
        .total
        .saturating_sub(resume_apply_named_total(timings))
}

fn emit_resume_apply_waits(thread_id: ThreadId, timings: ResumeApplyTimings) {
    let fields = resume_apply_phase_fields(timings);
    let ms = |value: Duration| value.as_secs_f64() * 1000.0;
    tracing::info!(
        target: "app_server.performance",
        parent: None,
        event = "resume_apply_waits",
        thread_id = %thread_id,
        total_ms = ms(timings.total),
        instr_ms = fields[0].1,
        settings_lock_ms = fields[1].1,
        state_block_ms = fields[2].1,
        state_lock_ms = fields[3].1,
        emit_ms = fields[4].1,
        shell_ms = fields[5].1,
        skill_clear_ms = fields[6].1,
        plugin_clear_ms = fields[7].1,
        build_hooks_ms = fields[8].1,
        build_hooks_plugin_sources_ms = fields[9].1,
        build_hooks_runtime_create_ms = fields[10].1,
        final_state_lock_ms = fields[11].1,
        sync_mcp_ms = fields[12].1,
        bump_ms = fields[13].1,
        mcp_state_lock_ms = ms(timings.mcp_state_lock_wait),
        mcp_read_wait_ms = ms(timings.mcp_read_wait),
        other_ms = ms(resume_apply_other(timings)),
        "resume metadata apply phase timings"
    );
}

fn steerable_task_kind(kind: TaskKind) -> SteerableTaskKind {
    match kind {
        TaskKind::Regular => SteerableTaskKind::Regular,
        TaskKind::Review => SteerableTaskKind::Review,
        TaskKind::Compact => SteerableTaskKind::Compact,
    }
}

#[cfg(test)]
pub(crate) fn completed_session_loop_termination() -> SessionLoopTermination {
    futures::future::ready(()).boxed().shared()
}

pub(crate) fn session_loop_termination_from_handle(
    handle: JoinHandle<()>,
) -> SessionLoopTermination {
    async move {
        let _ = handle.await;
    }
    .boxed()
    .shared()
}

pub(crate) fn thread_title_from_stored_thread(thread: &StoredThread) -> Option<String> {
    let title = thread.name.as_deref()?.trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// Read the head summary once for a session that is about to publish both its
/// thread title and its stored presentation.
///
/// A live thread and the plain thread store return the same `StoredThread` for
/// `include_history = false`, so the two consumers share a single read instead
/// of issuing identical reads back to back. Failures collapse into one `None`
/// so both consumers observe the same degraded result.
///
/// The returned snapshot is taken *before* any read-time self-healing. A
/// store may repair missing or stale SQLite metadata while serving a read
/// (for example after a writer miss), in which case a second read could
/// observe a repaired title/preview/skills that this snapshot does not carry.
/// That is deliberate: both consumers must agree on one consistent snapshot,
/// and the normal path never needs the repaired values.
async fn read_stored_thread_head_for_session_init(
    live_thread: Option<&dyn LiveThreadHandle>,
    thread_store: &Arc<dyn ThreadStore>,
    conversation_id: ThreadId,
) -> Option<StoredThread> {
    match live_thread {
        Some(live_thread) => live_thread
            .read_thread(
                /*include_archived*/ true, /*include_history*/ false,
            )
            .await,
        None => {
            thread_store
                .read_thread(ReadThreadParams {
                    thread_id: conversation_id,
                    include_archived: true,
                    include_history: false,
                })
                .await
        }
    }
    .ok()
}

impl Session {
    pub(crate) fn thread_id(&self) -> ThreadId {
        self.conversation_id
    }

    pub fn thread_id_string(&self) -> String {
        self.conversation_id.to_string()
    }

    pub(crate) fn tool_user_shell_type(&self) -> tool_config::ToolUserShellType {
        self.user_shell().shell_type.tool_user_shell_type()
    }

    pub(crate) fn runtime_shell(&self) -> command_service_api::RuntimeShell {
        self.user_shell().as_ref().to_runtime_shell()
    }

    pub(crate) fn sandbox_runtime(&self) -> codex_sandboxing_api::SharedSandboxRuntime {
        Arc::clone(&self.services.sandbox_runtime)
    }

    pub(crate) async fn collaboration_mode_kind(&self) -> ModeKind {
        self.collaboration_mode().await.mode
    }

    pub(crate) async fn code_mode_stored_values(&self) -> HashMap<String, serde_json::Value> {
        self.services.code_mode_service.stored_values().await
    }

    pub(crate) async fn code_mode_replace_stored_values(
        &self,
        values: HashMap<String, serde_json::Value>,
    ) {
        self.services
            .code_mode_service
            .replace_stored_values(values)
            .await;
    }

    pub(crate) fn code_mode_allocate_cell_id(&self) -> String {
        self.services.code_mode_service.allocate_cell_id()
    }

    pub(crate) async fn code_mode_execute(
        &self,
        request: ExecuteRequest,
        cancellation: codex_code_mode_api::CodeModeBoxFuture<'static, ()>,
        host: Arc<dyn codex_code_mode_api::CodeModeTurnHost>,
    ) -> Result<RuntimeResponse, codex_code_mode_api::CodeModeExecutionError> {
        self.services
            .code_mode_service
            .execute_background(request, cancellation, host)
            .await
    }

    pub(crate) async fn code_mode_cancel(&self, cell_id: &str) -> Result<bool, String> {
        self.services.code_mode_service.cancel(cell_id).await
    }

    pub(crate) async fn code_mode_wait(&self, request: WaitRequest) -> Result<WaitOutcome, String> {
        self.services.code_mode_service.wait(request).await
    }

    pub(crate) fn record_code_mode_cell_started(
        &self,
        turn_id: &str,
        runtime_cell_id: &str,
        model_visible_call_id: &str,
        source_js: &str,
    ) {
        self.services.rollout_thread_trace.start_code_cell_trace(
            turn_id,
            runtime_cell_id,
            model_visible_call_id,
            source_js,
        );
    }

    pub(crate) fn record_code_mode_cell_initial_response(
        &self,
        turn_id: &str,
        runtime_cell_id: &str,
        response: &RuntimeResponse,
    ) {
        self.services
            .rollout_thread_trace
            .code_cell_trace_context(turn_id, runtime_cell_id)
            .record_initial_response(response);
    }

    pub(crate) fn record_code_mode_cell_ended(
        &self,
        turn_id: &str,
        runtime_cell_id: &str,
        response: &RuntimeResponse,
    ) {
        self.services
            .rollout_thread_trace
            .code_cell_trace_context(turn_id, runtime_cell_id)
            .record_ended(response);
    }

    pub(crate) fn current_agent_path_for_turn(&self, turn: &TurnContext) -> AgentPath {
        self.services
            .agent_control
            .current_agent_path(self.conversation_id, &turn.session_source())
    }

    pub(crate) fn register_session_root_for_turn(&self, turn: &TurnContext) {
        self.services
            .agent_control
            .register_session_root(self.conversation_id, &turn.session_source());
    }

    pub(crate) async fn resolve_agent_reference_for_turn(
        &self,
        turn: &TurnContext,
        target: &str,
    ) -> CodexResult<ThreadId> {
        let config = self.get_config().await.as_ref().clone();
        self.services
            .agent_control
            .resolve_agent_reference(
                self.conversation_id,
                &turn.session_source(),
                Some(config),
                target,
            )
            .await
    }

    pub(crate) async fn resolve_agent_reference_for_read(
        &self,
        turn: &TurnContext,
        target: &str,
    ) -> CodexResult<ThreadId> {
        self.services
            .agent_control
            .resolve_agent_reference_for_read(self.conversation_id, &turn.session_source(), target)
            .await
    }

    pub(crate) async fn resolve_agent_thread_id_for_turn(
        &self,
        turn: &TurnContext,
        target_thread_id: ThreadId,
    ) -> CodexResult<ThreadId> {
        let config = self.get_config().await.as_ref().clone();
        self.services
            .agent_control
            .resolve_agent_thread_id(
                self.conversation_id,
                &turn.session_source(),
                Some(config),
                target_thread_id,
            )
            .await
    }

    pub(crate) async fn resolve_open_agent_target_for_close(
        &self,
        turn: &TurnContext,
        target: &str,
    ) -> CodexResult<(ThreadId, AgentMetadata)> {
        self.services
            .agent_control
            .resolve_open_agent_target_for_close(
                self.conversation_id,
                &turn.session_source(),
                target,
            )
            .await
    }

    pub(crate) fn agent_metadata(&self, thread_id: ThreadId) -> AgentMetadata {
        self.services
            .agent_control
            .get_agent_metadata(thread_id)
            .unwrap_or_default()
    }

    pub(crate) async fn agent_status(&self, thread_id: ThreadId) -> AgentStatus {
        self.services.agent_control.get_status(thread_id).await
    }

    pub(crate) async fn spawn_external_agent_with_metadata(
        &self,
        config: config_service::Config,
        provider: codex_agent_runtime::SpawnAgentProvider,
        message: String,
        session_source: SessionSource,
        options: codex_agent_runtime::SpawnAgentOptions,
    ) -> CodexResult<codex_agent_runtime::LiveAgent> {
        self.services
            .agent_control
            .spawn_external_agent_with_metadata(config, provider, message, session_source, options)
            .await
    }

    pub(crate) fn subscribe_own_agent_status(&self) -> watch::Receiver<AgentStatus> {
        self.agent_status.subscribe()
    }

    pub(crate) async fn list_agents_for_turn(
        &self,
        turn: &TurnContext,
        path_prefix: Option<&str>,
    ) -> CodexResult<Vec<ListedAgent>> {
        self.services
            .agent_control
            .list_agents(self.conversation_id, &turn.session_source(), path_prefix)
            .await
    }

    pub(crate) async fn read_agent_for_turn(
        &self,
        turn: &TurnContext,
        thread_id: ThreadId,
    ) -> CodexResult<codex_agent_runtime::AgentDetails> {
        self.services
            .agent_control
            .read_agent(self.conversation_id, &turn.session_source(), thread_id)
            .await
    }

    pub(crate) async fn read_resolved_agent_for_turn(
        &self,
        _turn: &TurnContext,
        thread_id: ThreadId,
    ) -> CodexResult<codex_agent_runtime::AgentDetails> {
        self.services
            .agent_control
            .read_resolved_agent(thread_id)
            .await
    }

    pub(crate) async fn send_inter_agent_communication(
        &self,
        receiver_thread_id: ThreadId,
        communication: InterAgentCommunication,
    ) -> CodexResult<()> {
        self.services
            .agent_control
            .send_inter_agent_communication(receiver_thread_id, communication)
            .await
            .map(|_| ())
    }

    pub(crate) async fn close_agent(&self, thread_id: ThreadId) -> CodexResult<()> {
        self.services
            .agent_control
            .close_agent(thread_id)
            .await
            .map(|_| ())
    }

    pub(crate) async fn agent_config_snapshot(
        &self,
        thread_id: ThreadId,
    ) -> Option<ThreadConfigSnapshot> {
        self.services
            .agent_control
            .get_agent_config_snapshot(thread_id)
            .await
    }

    pub(crate) async fn spawn_agent_with_metadata(
        &self,
        config: Config,
        initial_operation: Op,
        session_source: Option<SessionSource>,
        options: SpawnAgentOptions,
    ) -> CodexResult<LiveAgent> {
        self.services
            .agent_control
            .spawn_agent_with_metadata(config, initial_operation, session_source, options)
            .await
    }

    #[allow(clippy::await_holding_invalid_type)]
    pub async fn list_all_mcp_tools(&self) -> Vec<mcp_types::ToolInfo> {
        let manager = self.services.mcp_connection_manager.read().await;
        manager.list_all_tools().await
    }

    pub async fn mcp_server_origin(&self, server: &str) -> Option<String> {
        let manager = self.services.mcp_connection_manager.read().await;
        mcp_service_api::McpToolRuntime::server_origin(manager.as_ref(), server)
    }

    pub async fn mcp_server_is_host_owned_codex_apps(&self, server: &str) -> bool {
        let manager = self.services.mcp_connection_manager.read().await;
        mcp_service_api::McpToolRuntime::is_host_owned_codex_apps_server(manager.as_ref(), server)
    }

    #[allow(clippy::await_holding_invalid_type)]
    pub async fn mcp_server_supports_sandbox_state_meta(&self, server: &str) -> bool {
        let manager = self.services.mcp_connection_manager.read().await;
        mcp_service_api::McpToolRuntime::server_supports_sandbox_state_meta_capability(
            manager.as_ref(),
            server,
        )
        .await
        .unwrap_or(false)
    }

    pub(crate) async fn mcp_server_pollutes_memory(&self, server: &str) -> bool {
        let manager = self.services.mcp_connection_manager.read().await;
        mcp_service_api::McpToolRuntime::server_pollutes_memory(manager.as_ref(), server)
    }

    #[allow(clippy::await_holding_invalid_type)]
    pub(crate) async fn hard_refresh_codex_apps_tools_cache(
        &self,
    ) -> anyhow::Result<Vec<mcp_types::ToolInfo>> {
        let manager = self.services.mcp_connection_manager.read().await;
        manager.hard_refresh_codex_apps_tools_cache().await
    }

    pub(crate) async fn queue_mcp_server_refresh(&self, refresh_config: McpServerRefreshConfig) {
        let mut guard = self.pending_mcp_server_refresh_config.lock().await;
        *guard = Some(refresh_config);
    }

    pub async fn rewrite_mcp_tool_arguments_for_openai_files(
        &self,
        turn: &TurnContext,
        arguments_value: Option<serde_json::Value>,
        openai_file_input_params: Option<&[String]>,
    ) -> Result<Option<serde_json::Value>, String> {
        let auth = self.services.auth_runtime.auth().await;
        self.services
            .mcp_service
            .rewrite_tool_arguments_for_openai_files(
                self.services.openai_file_uploader.as_ref(),
                auth.as_ref(),
                turn.chatgpt_base_url(),
                turn,
                arguments_value,
                openai_file_input_params,
            )
            .await
    }

    pub fn add_optional_mcp_call_trace_request_meta(
        &self,
        call_id: &str,
        meta: Option<serde_json::Value>,
    ) -> Option<serde_json::Value> {
        self.services
            .rollout_thread_trace
            .start_mcp_call_trace(call_id)
            .add_request_meta(meta)
    }

    pub async fn mark_thread_memory_mode_polluted_for_mcp_tool_call(
        &self,
        turn: &TurnContext,
        server: &str,
    ) {
        if !turn.external_context_pollutes_memory_mode() {
            return;
        }
        if !self.mcp_server_pollutes_memory(server).await {
            return;
        }
        state_db::mark_thread_memory_mode_polluted(
            self.services.state_db.as_deref(),
            self.conversation_id,
            "mcp_tool_call",
        )
        .await;
    }

    pub async fn track_codex_app_used_for_mcp_tool(
        &self,
        turn: &TurnContext,
        server: &str,
        tool_name: &str,
    ) {
        if server != mcp_types::CODEX_APPS_MCP_SERVER_NAME {
            return;
        }
        let metadata = self
            .lookup_mcp_app_usage_metadata(server, tool_name)
            .await
            .map(|metadata| (metadata.connector_id, metadata.app_name))
            .unwrap_or((None, None));
        let (connector_id, app_name) = metadata;
        let invocation_type = if let Some(connector_id) = connector_id.as_deref() {
            let mentioned_connector_ids = self.get_connector_selection().await;
            if mentioned_connector_ids.contains(connector_id) {
                InvocationType::Explicit
            } else {
                InvocationType::Implicit
            }
        } else {
            InvocationType::Implicit
        };

        let tracking = build_track_events_context(
            turn.model_slug().to_string(),
            self.conversation_id.to_string(),
            turn.turn_id(),
        );
        self.services.analytics_events_client.track_app_used(
            tracking,
            AppInvocation {
                connector_id,
                app_name,
                invocation_type: Some(invocation_type),
            },
        );
    }

    pub(crate) async fn lookup_mcp_app_usage_metadata(
        &self,
        server: &str,
        tool_name: &str,
    ) -> Option<mcp_service_api::McpAppUsageMetadata> {
        let tools = self.list_all_mcp_tools().await;
        self.services
            .mcp_service
            .lookup_app_usage_metadata(&tools, server, tool_name)
    }

    pub async fn mcp_tool_approval_is_remembered(
        &self,
        key: &mcp_types::McpToolApprovalKey,
    ) -> bool {
        let store = self.services.tool_approvals.lock().await;
        matches!(store.get(key), Some(ReviewDecision::ApprovedForSession))
    }

    pub async fn remember_mcp_tool_approval(&self, key: mcp_types::McpToolApprovalKey) {
        let mut store = self.services.tool_approvals.lock().await;
        store.put(key, ReviewDecision::ApprovedForSession);
    }

    pub(crate) fn plugins_manager(&self) -> &dyn plugin_service_api::PluginRuntime {
        self.services.plugins_manager.as_ref()
    }

    pub async fn custom_mcp_tool_approval_mode(
        &self,
        turn: &TurnContext,
        server: &str,
        tool_name: &str,
    ) -> codex_config_types::AppToolApproval {
        self.services
            .mcp_service
            .custom_tool_approval_mode(
                self.services.plugins_manager.as_ref(),
                turn.config.as_ref(),
                server,
                tool_name,
            )
            .await
    }

    pub async fn fetch_accessible_connectors_from_mcp_tools(
        &self,
        turn: &TurnContext,
        auth_snapshot: Option<&codex_auth_types::RequestAuthSnapshot>,
    ) -> anyhow::Result<Vec<codex_connectors_api::AppInfo>> {
        self.services
            .mcp_service
            .fetch_accessible_connectors(
                self.services.plugins_manager.as_ref(),
                turn.config.as_ref(),
                auth_snapshot,
                self.services.environment_manager.as_ref(),
                self.services.mcp_auth_runtime.as_ref(),
                self.services.mcp_connection_runtime_factory.as_ref(),
            )
            .await
    }

    pub async fn persist_codex_app_tool_approval_for_turn(
        &self,
        turn: &TurnContext,
        connector_id: &str,
        tool_name: &str,
    ) -> anyhow::Result<()> {
        self.services
            .mcp_service
            .persist_codex_app_tool_approval(turn.config.as_ref(), connector_id, tool_name)
            .await
    }

    pub async fn persist_non_app_mcp_tool_approval_for_turn(
        &self,
        turn: &TurnContext,
        server: &str,
        tool_name: &str,
    ) -> anyhow::Result<()> {
        self.services
            .mcp_service
            .persist_non_app_mcp_tool_approval(
                self.services.plugins_manager.as_ref(),
                turn.config.as_ref(),
                server,
                tool_name,
            )
            .await
    }

    pub(crate) async fn configured_mcp_servers(
        &self,
        config: &Config,
    ) -> HashMap<String, codex_config_types::McpServerConfig> {
        self.services
            .mcp_service
            .configured_servers(self.services.plugins_manager.as_ref(), config)
            .await
    }

    pub(crate) async fn mcp_oauth_login_support(
        &self,
        transport: &codex_config_types::McpServerTransportConfig,
    ) -> mcp_types::McpOAuthLoginSupport {
        self.services
            .mcp_auth_runtime
            .oauth_login_support(transport)
            .await
    }

    pub(crate) async fn perform_mcp_oauth_login(
        &self,
        request: mcp_service_api::McpOAuthLoginRequest,
    ) -> anyhow::Result<()> {
        self.services
            .mcp_auth_runtime
            .perform_oauth_login(request)
            .await
    }

    pub(crate) fn should_retry_mcp_oauth_without_scopes(
        &self,
        scopes: &mcp_types::ResolvedMcpOAuthScopes,
        error: &anyhow::Error,
    ) -> bool {
        self.services
            .mcp_auth_runtime
            .should_retry_without_scopes(scopes, error)
    }

    pub(crate) async fn configured_plugin_installed(&self, tool_id: &str) -> bool {
        let config = self.get_config().await;
        let plugins_input = config.plugins_config_input();
        self.plugins_manager()
            .is_configured_plugin_installed(&plugins_input, tool_id)
    }

    pub(crate) async fn list_spawn_agent_models(
        &self,
    ) -> (String, Vec<protocol::openai_models::ModelPreset>) {
        let model_service = &self.services.model_service;
        let provider_id = model_service.model_catalog_provider_id().to_string();
        let models = model_service
            .list_models(ListModelsRequest {
                include_hidden: true,
                refresh: ModelCatalogRefresh::Offline,
            })
            .await
            .unwrap_or_default();
        (provider_id, models)
    }

    pub(crate) async fn spawn_agent_model_info(
        &self,
        model: &str,
        _config: &Config,
    ) -> CodexResult<ModelInfo> {
        self.services
            .model_service
            .get_model_info(model)
            .await
            .map_err(|err| CodexErr::Fatal(format!("failed to resolve model info: {err}")))
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "tool dispatch must keep active-turn accounting atomic"
    )]
    pub(crate) async fn record_tool_call_started(&self) {
        let mut active = self.active_turn.lock().await;
        if let Some(active_turn) = active.as_mut() {
            let mut turn_state = active_turn.turn_state.lock().await;
            turn_state.tool_calls = turn_state.tool_calls.saturating_add(1);
        }
    }

    pub(crate) async fn run_pre_tool_use_hooks_for_turn(
        &self,
        turn: &TurnContext,
        call_id: String,
        tool_name: &str,
        matcher_aliases: Vec<String>,
        tool_input: &serde_json::Value,
    ) -> PreToolUseHookResult {
        run_pre_tool_use_hooks(self, turn, call_id, tool_name, matcher_aliases, tool_input).await
    }

    pub(crate) async fn run_post_tool_use_hooks_for_turn(
        &self,
        turn: &TurnContext,
        payload: PostToolUsePayload,
    ) -> hooks::PostToolUseOutcome {
        let outcome = run_post_tool_use_hooks(
            self,
            turn,
            payload.tool_use_id,
            payload.tool_name.name().to_string(),
            payload.tool_name.matcher_aliases().to_vec(),
            payload.tool_input,
            payload.tool_response,
        )
        .await;

        record_additional_contexts(self, turn, outcome.additional_contexts.clone()).await;
        outcome
    }

    pub(crate) async fn account_goal_tool_completed(
        &self,
        turn: &TurnContext,
        tool_name: &str,
    ) -> Result<(), String> {
        if tool_name == UPDATE_GOAL_TOOL_NAME {
            return Ok(());
        }

        self.account_thread_goal_progress(
            turn,
            BudgetLimitSteering::Allowed,
            TerminalMetricEmission::Emit,
        )
        .await
        .map_err(|err| err.to_string())
    }

    pub async fn begin_command_wait(
        &self,
        request: CommandWaitRequest,
    ) -> Result<Box<dyn CommandWaitOperation>, CommandSessionError> {
        self.services
            .command_service_state
            .begin_command_wait(request)
            .await
    }

    pub async fn write_command_stdin(
        &self,
        request: WriteStdinRequest<'_>,
    ) -> Result<WriteStdinOutput, CommandSessionError> {
        self.services
            .command_service_state
            .write_command_stdin(request)
            .await
    }

    pub async fn allocate_unified_exec_process_id(&self) -> i32 {
        self.services
            .command_service_state
            .allocate_process_id()
            .await
    }

    pub async fn release_unified_exec_process_id(&self, process_id: i32) {
        self.services
            .command_service_state
            .release_process_id(process_id)
            .await;
    }

    pub fn set_preferred_terminal_size(&self, size: thread_service_api::PreferredTerminalSize) {
        *self.preferred_terminal_size.lock().expect("mutex poisoned") = Some(size);
    }

    pub fn preferred_terminal_size(&self) -> Option<thread_service_api::PreferredTerminalSize> {
        *self.preferred_terminal_size.lock().expect("mutex poisoned")
    }

    pub async fn run_unified_exec_command(
        self: &Arc<Self>,
        turn: Arc<TurnContext>,
        call_id: String,
        display_item_id: String,
        request: ExecCommandRunRequest,
    ) -> Result<ExecCommandRunOutput, command_service_api::UnifiedExecError> {
        self.services
            .command_service_state
            .run_exec_command(
                Arc::clone(self) as Arc<dyn thread_service_api::ThreadContextCapability>,
                Arc::clone(self) as Arc<dyn codex_approval_service_api::ApprovalSessionCapability>,
                turn as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                call_id,
                display_item_id,
                request,
            )
            .await
    }

    pub(crate) async fn thread_config_snapshot(&self) -> ThreadConfigSnapshot {
        let state = self.state.lock().await;
        state.session_configuration.thread_config_snapshot()
    }

    /// Locations needed to resolve on-disk goal prompt overrides.
    pub(crate) async fn goal_prompt_locations(&self) -> crate::goal::GoalPromptLocations {
        let state = self.state.lock().await;
        let config = &state.session_configuration;
        crate::goal::GoalPromptLocations {
            cwd: config.cwd.clone(),
            codex_home: config.codex_home.clone(),
            explicit_dir: config.original_config_do_not_use.goal_prompt_dir.clone(),
        }
    }

    pub(crate) async fn terminal_type(&self) -> String {
        let state = self.state.lock().await;
        state.session_configuration.terminal_type.clone()
    }

    pub(crate) async fn app_server_client_metadata(&self) -> AppServerClientMetadata {
        let state = self.state.lock().await;
        AppServerClientMetadata {
            client_name: state.session_configuration.app_server_client_name.clone(),
            client_version: state
                .session_configuration
                .app_server_client_version
                .clone(),
        }
    }

    fn managed_network_proxy_active_for_permission_profile(
        permission_profile: &PermissionProfile,
    ) -> bool {
        !matches!(permission_profile, PermissionProfile::Disabled)
    }

    /// Builds the `x-codex-beta-features` header value for this session.
    ///
    /// `model-service` 创建的 session-scoped client 不直接依赖完整 `Config`，所以这里预先
    /// 计算启用的实验特性 header，并在线程创建时传入模型 client。
    fn build_model_client_beta_features_header(config: &Config) -> Option<String> {
        let beta_features_header = FEATURES
            .iter()
            .filter_map(|spec| {
                let advertise_in_model_client_header =
                    spec.stage.experimental_menu_description().is_some();
                if advertise_in_model_client_header && config.features.enabled(spec.id) {
                    Some(spec.key)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(",");

        if beta_features_header.is_empty() {
            None
        } else {
            Some(beta_features_header)
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn start_managed_network_proxy(
        spec: &config_service::NetworkProxySpec,
        factory: &dyn NetworkProxyRuntimeFactory,
        exec_policy: &permissions_service_api::Policy,
        permission_profile: &PermissionProfile,
        network_policy_decider: Option<Arc<dyn NetworkPolicyDecider>>,
        blocked_request_observer: Option<Arc<dyn BlockedRequestObserver>>,
        managed_network_requirements_enabled: bool,
        audit_metadata: NetworkProxyAuditMetadata,
    ) -> anyhow::Result<(StartedNetworkProxy, SessionNetworkProxyRuntime)> {
        let spec = spec
            .with_exec_policy_network_rules(exec_policy)
            .map_err(|err| {
                tracing::warn!(
                    "failed to apply execpolicy network rules to managed proxy; continuing with configured network policy: {err}"
                );
                err
            })
            .unwrap_or_else(|_| spec.clone());
        let network_proxy = spec
            .start_proxy(
                factory,
                permission_profile,
                network_policy_decider,
                blocked_request_observer,
                managed_network_requirements_enabled,
                audit_metadata,
            )
            .await
            .map_err(|err| anyhow::anyhow!("failed to start managed network proxy: {err}"))?;
        let session_network_proxy = {
            let proxy = network_proxy.proxy();
            SessionNetworkProxyRuntime {
                http_addr: proxy.http_addr().to_string(),
                socks_addr: proxy.socks_addr().to_string(),
            }
        };
        Ok((network_proxy, session_network_proxy))
    }

    async fn refresh_managed_network_proxy_for_current_permission_profile(&self) {
        let Some(started_proxy) = self.services.network_proxy.as_ref() else {
            return;
        };
        let Ok(_refresh_guard) = self.managed_network_proxy_refresh_lock.acquire().await else {
            error!("managed network proxy refresh semaphore closed");
            return;
        };
        let session_configuration = {
            let state = self.state.lock().await;
            state.session_configuration.clone()
        };
        let Some(spec) = session_configuration
            .original_config_do_not_use
            .permissions
            .network
            .as_ref()
        else {
            return;
        };

        let spec = match spec
            .recompute_for_permission_profile(&session_configuration.permission_profile())
        {
            Ok(spec) => spec,
            Err(err) => {
                warn!("failed to rebuild managed network proxy policy for sandbox change: {err}");
                return;
            }
        };
        let current_exec_policy = self.services.exec_policy.current();
        let spec = match spec.with_exec_policy_network_rules(current_exec_policy.as_ref()) {
            Ok(spec) => spec,
            Err(err) => {
                warn!(
                    "failed to apply execpolicy network rules while refreshing managed network proxy: {err}"
                );
                spec
            }
        };
        if let Err(err) = spec.apply_to_started_proxy(started_proxy).await {
            warn!("failed to refresh managed network proxy for sandbox change: {err}");
        }
    }

    #[cfg(test)]
    pub(crate) async fn codex_home(&self) -> AbsolutePathBuf {
        let state = self.state.lock().await;
        state.session_configuration.codex_home().clone()
    }

    #[cfg(test)]
    pub(crate) async fn set_user_instructions_for_test(&self, user_instructions: Option<String>) {
        let mut state = self.state.lock().await;
        state.session_configuration.user_instructions =
            UserInstructionsAssembly::restored(user_instructions, None);
    }

    pub(crate) fn subscribe_out_of_band_elicitation_pause_state(&self) -> watch::Receiver<bool> {
        self.out_of_band_elicitation_paused.subscribe()
    }

    pub(crate) fn set_out_of_band_elicitation_pause_state(&self, paused: bool) {
        self.out_of_band_elicitation_paused.send_replace(paused);
    }

    pub(crate) fn get_tx_event(&self) -> Sender<Event> {
        self.tx_event.clone()
    }

    pub(crate) fn state_db(&self) -> Option<state_db::StateDbHandle> {
        self.services.state_db.clone()
    }

    pub(crate) fn live_thread_for_persistence(
        &self,
        operation: &str,
    ) -> anyhow::Result<&dyn LiveThreadHandle> {
        self.live_thread()
            .ok_or_else(|| anyhow::anyhow!("Session persistence is disabled; cannot {operation}."))
    }

    pub(crate) fn live_thread(&self) -> Option<&dyn LiveThreadHandle> {
        self.services.live_thread.as_deref()
    }

    /// Flush rollout writes and return the final durability-barrier result.
    pub(crate) async fn flush_rollout(&self) -> std::io::Result<()> {
        if let Some(live_thread) = self.live_thread() {
            live_thread.flush().await.map_err(std::io::Error::other)
        } else {
            Ok(())
        }
    }

    pub(crate) async fn try_ensure_rollout_materialized(&self) -> std::io::Result<()> {
        #[cfg(test)]
        self.rollout_materialize_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(live_thread) = self.live_thread() {
            live_thread.persist().await.map_err(std::io::Error::other)?;
        }
        Ok(())
    }

    pub(crate) async fn ensure_rollout_materialized(&self) {
        if let Err(e) = self.try_ensure_rollout_materialized().await {
            warn!("failed to materialize thread persistence: {e}");
        }
    }

    fn next_internal_sub_id(&self) -> String {
        let id = self
            .next_internal_sub_id
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        format!("auto-compact-{id}")
    }

    pub(crate) async fn route_realtime_text_input(self: &Arc<Self>, text: String) {
        handlers::user_input_or_turn_inner(
            self,
            self.next_internal_sub_id(),
            Op::UserInput {
                environments: None,
                items: vec![UserInput::Text {
                    text,
                    text_elements: Vec::new(),
                }],
                final_output_json_schema: None,
                responsesapi_client_metadata: None,
            },
            /*mirror_user_text_to_realtime*/ None,
        )
        .await;
    }

    pub(crate) async fn get_total_token_usage(&self) -> i64 {
        let state = self.state.lock().await;
        state.compact_token_usage_estimate(matches!(
            state.session_configuration.provider.wire_api,
            model_service_api::WireApi::Responses
        )).total_tokens
    }

    pub(crate) async fn compact_token_usage_estimate(&self, turn_context: &TurnContext) -> codex_context_manager::TokenUsageEstimate {
        let state = self.state.lock().await;
        let retain_reasoning = matches!(
            turn_context.provider.info().wire_api,
            model_service_api::WireApi::Responses
        );
        state.compact_token_usage_estimate(retain_reasoning)
    }

    pub(crate) async fn total_token_usage(&self) -> Option<TokenUsage> {
        let state = self.state.lock().await;
        state.token_info().map(|info| info.total_token_usage)
    }

    /// Copies cached token usage and, when requested, computes context usage
    /// from the same session-state read.
    pub(crate) async fn usage_snapshot(
        &self,
        context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
    ) -> thread_service_api::LiveThreadUsageSnapshot {
        let mut state = self.state.lock().await;
        let capacity_sample = {
            let state = &mut *state;
            payload_capacity_probe::model_sample(
                &mut state.capacity_sample_attempted,
                &state.history,
            )
        };
        let token_usage = state.token_info();
        let include_context_usage = match context_usage_mode {
            thread_service_api::LiveThreadContextUsageMode::Exclude => false,
            thread_service_api::LiveThreadContextUsageMode::Include => true,
            thread_service_api::LiveThreadContextUsageMode::IncludeIfTokenUsagePresent => {
                token_usage.is_some()
            }
        };
        let context_usage = include_context_usage.then(|| {
            // The projection walks the whole history and serializes every item
            // twice, so recomputing it on each read dominates `view_ms` for
            // large threads — and it all happens under the state lock. The
            // inputs are fully covered by the cache key, so an unchanged state
            // reuses the previous result.
            let retain_reasoning = matches!(
                state.session_configuration.provider.wire_api,
                model_service_api::WireApi::Responses
            );
            let key = state.context_usage_cache_key(retain_reasoning);
            if let Some(entry) = state.context_usage_cache.as_mut()
                && entry.key == key
            {
                #[cfg(test)]
                {
                    entry.hits += 1;
                }
                return entry.usage.clone();
            }
            // Warm the shared per-item byte table once, then reuse it for both
            // the category breakdown and the token estimate. This is the same
            // table the turn's context-usage event uses.
            state.history.ensure_item_byte_costs();
            let mut usage =
                crate::context_usage::build_thread_context_usage_from_history_with_byte_costs(
                    &state.history,
                    &state.thread_skills(),
                    state.compact_replacement_history_len(),
                );
            let estimate = state.history.token_usage_estimate_with_byte_costs(
                state.server_reasoning_coverage(),
                retain_reasoning,
                Some(state.history.item_byte_costs()),
                Some(state.history.item_wire_byte_costs()),
            );
            crate::context_usage::set_compact_budget_observation(
                &mut usage, estimate.total_tokens,
                token_usage.as_ref().and_then(|info| info.model_context_window),
            );
            state.context_usage_cache = Some(crate::state::ContextUsageCacheEntry {
                key,
                usage: usage.clone(),
                #[cfg(test)]
                hits: 0,
            });
            usage
        });
        let snapshot = thread_service_api::LiveThreadUsageSnapshot {
            cache_usage: Some(self.cache_usage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .snapshot()),
            token_usage,
            context_usage,
        };
        drop(state);
        if let Some(sample) = capacity_sample {
            sample.emit(self.thread_id());
        }
        snapshot
    }

    pub(crate) async fn get_estimated_token_count(
        &self,
        turn_context: &TurnContext,
    ) -> Option<i64> {
        let state = self.state.lock().await;
        estimate_history_token_count(&state.history, turn_context)
    }

    pub(crate) async fn get_base_instructions(&self) -> BaseInstructions {
        let state = self.state.lock().await;
        BaseInstructions {
            text: state.session_configuration.base_instructions.clone(),
        }
    }

    // Merges connector IDs into the session-level explicit connector selection.
    pub(crate) async fn merge_connector_selection(
        &self,
        connector_ids: HashSet<String>,
    ) -> HashSet<String> {
        let mut state = self.state.lock().await;
        state.merge_connector_selection(connector_ids)
    }

    // Returns the connector IDs currently selected for this session.
    pub(crate) async fn get_connector_selection(&self) -> HashSet<String> {
        let state = self.state.lock().await;
        state.get_connector_selection()
    }

    // Clears connector IDs that were accumulated for explicit selection.
    pub(crate) async fn clear_connector_selection(&self) {
        let mut state = self.state.lock().await;
        state.clear_connector_selection();
    }

    #[cfg(test)]
    async fn record_initial_history(&self, conversation_history: InitialHistory) {
        self.record_initial_history_timed(conversation_history, None)
            .await;
    }

    /// Purpose of the default turn context built by `record_initial_history`.
    ///
    /// `New`/`Cleared` feed that context to `build_initial_context`, which
    /// renders the available-skills, agent-role and spawn-tool sections, so the
    /// full `Interactive` build (skill scan + `load_agent_roles` + `list_models`
    /// + plugin agent-role merge) is required. `Resumed` and `Forked` only feed
    /// it to `apply_rollout_reconstruction`, which reads `truncation_policy` and
    /// (for a warning) the model slug; the skill outcome, agent roles and spawn
    /// tool spec are discarded, so the `Reconstruction` build skips those cold
    /// scans to keep them off the resume critical path. The startup prewarm still
    /// warms the same config-keyed caches for the real turn.
    fn initial_history_turn_context_purpose(history: &InitialHistory) -> TurnContextPurpose {
        match history {
            InitialHistory::New | InitialHistory::Cleared => TurnContextPurpose::Interactive,
            InitialHistory::Resumed(_) | InitialHistory::Forked(_) => {
                TurnContextPurpose::Reconstruction
            }
        }
    }

    /// Same as `record_initial_history`, with optional sub-lap timing for the
    /// NEW-vs-RESUME spawn split. `timings` is `None` everywhere except the
    /// `Session::new` spawn path, so no clock is read otherwise.
    async fn record_initial_history_timed(
        &self,
        conversation_history: InitialHistory,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) {
        let total_started = timings.as_ref().map(|_| std::time::Instant::now());
        let turn_started = timings.as_ref().map(|_| std::time::Instant::now());
        // The default turn context built here is consumed differently by arm:
        // - New/Cleared feed it to `record_initial_context_and_set_reference_...`,
        //   which renders the available-skills, agent-role and spawn-tool
        //   sections, so the full Interactive build is required.
        // - Resumed/Forked only feed it to `apply_rollout_reconstruction`, which
        //   reads `truncation_policy`, plus a model-slug warning. The skill
        //   outcome, agent roles and spawn tool spec are never read, so those
        //   cold scans are pure waste on the resume critical path. The startup
        //   prewarm (scheduled right before this call for the turn path) warms
        //   the same config-keyed caches off the critical path, so skipping them
        //   here does not move work onto the first real turn.
        let purpose = Self::initial_history_turn_context_purpose(&conversation_history);
        let turn_context = Box::pin(
            self.new_default_turn_with_sub_id_timed(
                self.next_internal_sub_id(),
                timings.as_deref_mut(),
                purpose,
            ),
        )
        .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), turn_started) {
            timings.new_default_turn = Some(started.elapsed());
        }
        let is_subagent = {
            let state = self.state.lock().await;
            state
                .session_configuration
                .session_source
                .is_non_root_agent()
        };
        let has_prior_user_turns = initial_history_has_prior_user_turns(&conversation_history);
        {
            let mut state = self.state.lock().await;
            state.set_next_turn_is_first(!has_prior_user_turns);
        }
        match conversation_history {
            InitialHistory::New | InitialHistory::Cleared => {
                self.set_previous_turn_settings(/*previous_turn_settings*/ None)
                    .await;
                self.record_initial_context_and_set_reference_context_item_timed(
                    &turn_context,
                    timings.as_deref_mut(),
                )
                .await;
                let materialize_started = timings.as_ref().map(|_| std::time::Instant::now());
                self.ensure_rollout_materialized().await;
                if let (Some(timings), Some(started)) =
                    (timings.as_deref_mut(), materialize_started)
                {
                    timings.ensure_materialized = Some(started.elapsed());
                }
                let flush_started = timings.as_ref().map(|_| std::time::Instant::now());
                let _ = self.flush_rollout().await;
                if let (Some(timings), Some(started)) = (timings.as_deref_mut(), flush_started) {
                    timings.flush_rollout = Some(started.elapsed());
                }
            }
            InitialHistory::Resumed(resumed_history) => {
                let rollout_items = resumed_history.history;
                // Reconstruct and derive every rollout fact on the blocking pool
                // from the owned item list, so the replay CPU and the (also
                // expensive) destruction of that list stay off the async worker.
                // The items are moved, never cloned: this arm owns them and the
                // reconstruction is the last consumer.
                let (previous_turn_settings, token_info) = self
                    .apply_resumed_rollout_reconstruction_blocking(&turn_context, rollout_items)
                    .await;

                // If resuming, warn when the last recorded model differs from the current one.
                let curr: &str = turn_context.model_info.slug.as_str();
                if let Some(prev) = previous_turn_settings
                    .as_ref()
                    .map(|settings| settings.model.as_str())
                    .filter(|model| *model != curr)
                {
                    warn!("resuming session with different model: previous={prev}, current={curr}");
                    self.send_event(
                        &turn_context,
                        EventMsg::Warning(WarningEvent {
                            message: format!(
                                "This session was recorded with model `{prev}` but is resuming with `{curr}`. \
                         Consider switching back to `{prev}` as it may affect Codex performance."
                            ),
                        }),
                    )
                    .await;
                }

                // Seed usage info from the recorded rollout so UIs can show token counts
                // immediately on resume/fork.
                if let Some(info) = token_info {
                    let mut state = self.state.lock().await;
                    state.set_token_info(Some(info));
                }

                // Defer seeding the session's initial context until the first turn starts so
                // turn/start overrides can be merged before we write to the rollout.
                if !is_subagent {
                    let flush_started = timings.as_ref().map(|_| std::time::Instant::now());
                    let _ = self.flush_rollout().await;
                    if let (Some(timings), Some(started)) =
                        (timings.as_deref_mut(), flush_started)
                    {
                        timings.flush_rollout = Some(started.elapsed());
                    }
                }
            }
            InitialHistory::Forked(rollout_items) => {
                // Forked keeps the inline reconstruction on purpose. Unlike
                // resume, this arm still needs the items after reconstruction:
                // `persist_rollout_items_without_display(&rollout_items)` below
                // copies them into the new thread's rollout. Moving them into a
                // blocking task would either drop them too early or force a
                // clone back, so the offload that pays off for resume is not a
                // win here. If this arm is ever optimized, fold the persist step
                // into the same blocking task so the items are moved once.
                self.apply_rollout_reconstruction(&turn_context, &rollout_items)
                    .await;

                // Seed usage info from the recorded rollout so UIs can show token counts
                // immediately on resume/fork.
                if let Some(info) = Self::last_token_info_from_rollout(&rollout_items) {
                    let mut state = self.state.lock().await;
                    state.set_token_info(Some(info));
                }

                // If persisting, persist all rollout items as-is (the store filters).
                if !rollout_items.is_empty() {
                    self.persist_rollout_items_without_display(&rollout_items)
                        .await;
                }

                // Forked threads should remain file-backed immediately after startup.
                let materialize_started = timings.as_ref().map(|_| std::time::Instant::now());
                self.ensure_rollout_materialized().await;
                if let (Some(timings), Some(started)) =
                    (timings.as_deref_mut(), materialize_started)
                {
                    timings.ensure_materialized = Some(started.elapsed());
                }

                // Flush after seeding history and any persisted rollout copy.
                if !is_subagent {
                    let flush_started = timings.as_ref().map(|_| std::time::Instant::now());
                    let _ = self.flush_rollout().await;
                    if let (Some(timings), Some(started)) =
                        (timings.as_deref_mut(), flush_started)
                    {
                        timings.flush_rollout = Some(started.elapsed());
                    }
                }
            }
        }
        if let (Some(timings), Some(started)) = (timings, total_started) {
            timings.record_initial_history = Some(started.elapsed());
        }
    }

    async fn apply_rollout_reconstruction(
        &self,
        turn_context: &TurnContext,
        rollout_items: &[RolloutItem],
    ) -> Option<PreviousTurnSettings> {
        let reconstructed_rollout = self
            .reconstruct_history_from_rollout(turn_context, rollout_items)
            .await;
        self.commit_rollout_reconstruction(
            reconstructed_rollout,
            Self::last_compact_window_start_from_rollout(rollout_items),
            crate::context_usage::registered_tool_metadata_from_rollout(rollout_items),
        )
        .await
    }

    /// Resume-path reconstruction that runs the CPU work off the async worker.
    ///
    /// The reconstruction and the three read-only scans are pure CPU over the
    /// whole item list, and dropping that list is also expensive; all of it
    /// moves to the blocking pool with the owned items, so the async worker is
    /// free while a large cold resume replays. The items are moved, not cloned:
    /// the resume arm owns them and needs nothing from them afterwards.
    ///
    /// The scanners are pure read-only functions of `items`, so computing them
    /// on the blocking thread (outside the state lock) yields exactly the values
    /// the inline path computed while holding the lock — there is no concurrent
    /// semantic difference, only the thread that runs the loop.
    async fn apply_resumed_rollout_reconstruction_blocking(
        &self,
        turn_context: &TurnContext,
        rollout_items: Vec<RolloutItem>,
    ) -> (Option<PreviousTurnSettings>, Option<TokenUsageInfo>) {
        let truncation_policy = turn_context.truncation_policy;
        let join = tokio::task::spawn_blocking(move || {
            crate::session::rollout_reconstruction::derive_resumed_rollout_blocking(
                rollout_items,
                truncation_policy,
            )
        });
        let derived = match join.await {
            Ok(derived) => derived,
            Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
            Err(err) => {
                // `spawn_blocking` only fails by panic or cancellation; a
                // cancelled reconstruction cannot be reconstructed, so surface
                // it as a panic-like abort instead of dropping the history.
                panic!("resumed rollout reconstruction task was cancelled: {err}");
            }
        };
        let previous_turn_settings = self
            .commit_rollout_reconstruction(
                derived.reconstruction,
                derived.compact_window_start,
                derived.registered_tool_metadata_bytes,
            )
            .await;
        // The caller seeds token usage without the settings lock, so hand the
        // rollout-derived token info back rather than applying it here.
        (previous_turn_settings, derived.token_info)
    }

    /// Commit a reconstructed history plus the read-only rollout facts under the
    /// settings and state locks. Shared by the inline and blocking resume paths
    /// so their observable effects are identical.
    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock serializes the reconstruction against concurrent settings mutations")]
    async fn commit_rollout_reconstruction(
        &self,
        reconstructed_rollout: rollout_api::RolloutReconstruction,
        compact_window_start: Option<usize>,
        registered_tool_metadata_bytes: Option<i64>,
    ) -> Option<PreviousTurnSettings> {
        let previous_turn_settings = reconstructed_rollout.previous_turn_settings.clone();
        // Reconstruction rewrites instructions outside turn start, so it joins
        // the settings commit protocol to avoid publishing a commit revision on
        // behalf of an in-flight settings mutation.
        let _settings_update_guard = self.settings_update_lock.lock().await;
        {
            let mut state = self.state.lock().await;
            state.replace_history_with_compact_window_start(
                reconstructed_rollout.history,
                reconstructed_rollout.reference_context_item.clone(),
                compact_window_start,
            );
            state.history.set_registered_tool_metadata_bytes(
                registered_tool_metadata_bytes,
            );
            if let Some(reference_context_item) = reconstructed_rollout.reference_context_item {
                if reference_context_item.user_instructions.is_some() {
                    state.session_configuration.user_instructions =
                        UserInstructionsAssembly::restored(
                            reference_context_item.user_instructions,
                            reference_context_item
                                .init_context_snapshot
                                .map(|snapshot| snapshot.contextual_user_sections),
                        );
                }
                if reference_context_item.developer_instructions.is_some() {
                    state.session_configuration.developer_instructions =
                        reference_context_item.developer_instructions;
                }
                // Reconstruction writes configuration and performs no further
                // unlocked side effects, so assignment and commit advance together.
                state.bump_settings_revision();
                state.bump_settings_commit_revision();
            }
        }
        drop(_settings_update_guard);
        self.set_previous_turn_settings(previous_turn_settings.clone())
            .await;
        previous_turn_settings
    }

    pub(crate) fn last_compact_window_start_from_rollout(rollout_items: &[RolloutItem]) -> Option<usize> {
        let (compact_index, compacted) =
            rollout_items
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, item)| match item {
                    RolloutItem::Compacted(compacted) => Some((index, compacted)),
                    _ => None,
                })?;

        let compact_summary: Option<ResponseItem> = if compacted.message.trim().is_empty() {
            None
        } else {
            Some(compacted.clone().into())
        };
        let mut compact_window_start = usize::from(compact_summary.is_some());
        let mut skip_compact_summary_echo = compact_summary;
        for item in &rollout_items[compact_index + 1..] {
            match item {
                RolloutItem::ResponseItem(response_item) => {
                    if skip_compact_summary_echo
                        .as_ref()
                        .is_some_and(|summary| summary == response_item)
                    {
                        skip_compact_summary_echo = None;
                        continue;
                    }
                    skip_compact_summary_echo = None;
                    compact_window_start += 1;
                }
                _ => break,
            }
        }
        Some(compact_window_start)
    }

    fn last_token_info_from_rollout(rollout_items: &[RolloutItem]) -> Option<TokenUsageInfo> {
        rollout_items.iter().rev().find_map(|item| match item {
            RolloutItem::EventMsg(EventMsg::TokenCount(ev)) => ev.info.clone(),
            _ => None,
        })
    }

    async fn previous_turn_settings(&self) -> Option<PreviousTurnSettings> {
        let state = self.state.lock().await;
        state.previous_turn_settings()
    }

    pub(crate) async fn set_previous_turn_settings(
        &self,
        previous_turn_settings: Option<PreviousTurnSettings>,
    ) {
        let mut state = self.state.lock().await;
        state.set_previous_turn_settings(previous_turn_settings);
    }

    fn maybe_refresh_shell_snapshot_for_cwd(
        &self,
        previous_cwd: &AbsolutePathBuf,
        next_cwd: &AbsolutePathBuf,
        codex_home: &AbsolutePathBuf,
        session_source: &SessionSource,
    ) {
        if previous_cwd == next_cwd {
            return;
        }

        if !self.features.enabled(Feature::ShellSnapshot) {
            return;
        }

        if matches!(
            session_source,
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn { .. })
        ) {
            return;
        }

        ShellSnapshot::refresh_snapshot(
            codex_home.clone(),
            self.conversation_id,
            next_cwd.clone(),
            self.services.user_shell.as_ref().clone(),
            self.services.shell_snapshot_tx.clone(),
            self.services.session_telemetry.clone(),
            self.services.state_db.clone(),
        );
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock is held across the locked update so settings mutations serialize")]
    pub(crate) async fn update_settings(
        &self,
        updates: SessionSettingsUpdate,
    ) -> ConstraintResult<()> {
        let _settings_update_guard = self.settings_update_lock.lock().await;
        self.update_settings_locked(updates).await
    }

    pub(super) async fn update_settings_locked(
        &self,
        updates: SessionSettingsUpdate,
    ) -> ConstraintResult<()> {
        let notify_config_contributors = !self.services.extensions.config_contributors().is_empty();
        let (
            previous_config,
            new_config,
            previous_cwd,
            permission_profile_changed,
            next_cwd,
            codex_home,
            session_source,
        ) = {
            let mut state = self.state.lock().await;
            let updated = match state.session_configuration.apply(&updates) {
                Ok(updated) => updated,
                Err(err) => {
                    warn!("rejected session settings update: {err}");
                    return Err(err);
                }
            };

            let previous_config = notify_config_contributors
                .then(|| Self::build_effective_session_config(&state.session_configuration));
            let new_config =
                notify_config_contributors.then(|| Self::build_effective_session_config(&updated));
            let previous_cwd = state.session_configuration.cwd.clone();
            let previous_permission_profile = state.session_configuration.permission_profile();
            let updated_permission_profile = updated.permission_profile();
            let permission_profile_changed =
                previous_permission_profile != updated_permission_profile;
            let next_cwd = updated.cwd.clone();
            let codex_home = updated.codex_home.clone();
            let session_source = updated.session_source.clone();
            state.session_configuration = updated;
            state.bump_settings_revision();
            (
                previous_config,
                new_config,
                previous_cwd,
                permission_profile_changed,
                next_cwd,
                codex_home,
                session_source,
            )
        };

        self.emit_config_changed_contributors(previous_config.as_ref(), new_config.as_ref());
        self.maybe_refresh_shell_snapshot_for_cwd(
            &previous_cwd,
            &next_cwd,
            &codex_home,
            &session_source,
        );
        if permission_profile_changed {
            self.refresh_managed_network_proxy_for_current_permission_profile()
                .await;
        }
        let _ = self.sync_mcp_policy_for_committed_settings().await;
        self.bump_settings_revision_after_commit().await;

        Ok(())
    }

    pub(crate) async fn validate_settings(
        &self,
        updates: &SessionSettingsUpdate,
    ) -> ConstraintResult<()> {
        let state = self.state.lock().await;
        state.session_configuration.apply(updates).map(|_| ())
    }

    /// Publishes a settings commit after all of its in-lock side effects
    /// (hooks, proxy, shell snapshot, caches) have completed.
    ///
    /// Turn start reads this revision before publishing a turn built outside
    /// `settings_update_lock`; bumping here (rather than at the field
    /// assignment) guarantees a concurrently built turn never observes a new
    /// configuration paired with stale hooks or proxy state.
    async fn bump_settings_revision_after_commit(&self) {
        let mut state = self.state.lock().await;
        state.bump_settings_commit_revision();
    }

    /// Mirrors the committed session approval policy and permission profile onto
    /// the session-scoped MCP runtime so elicitations follow the new settings
    /// even before the next turn is built.
    ///
    /// Returns how long the state lock and the MCP manager read lock were
    /// actually waited on. Both locks are held by other request paths (MCP
    /// startup/refresh takes the manager write lock), so this wait is the part
    /// of resume that a CPU-only profile cannot see.
    async fn sync_mcp_policy_for_committed_settings(&self) -> McpPolicySyncWaits {
        let state_lock_started = Instant::now();
        let (approval_policy, permission_profile) = {
            let state = self.state.lock().await;
            let configuration = &state.session_configuration;
            (
                configuration.approval_policy.clone(),
                configuration.permission_profile(),
            )
        };
        let state_lock_wait = state_lock_started.elapsed();
        let mcp_read_started = Instant::now();
        let mcp_connection_manager = self.services.mcp_connection_manager.read().await;
        let mcp_read_wait = mcp_read_started.elapsed();
        mcp_connection_manager.set_approval_policy(&approval_policy);
        mcp_connection_manager.set_permission_profile(permission_profile);
        McpPolicySyncWaits {
            state_lock_wait,
            mcp_read_wait,
        }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update and state locks are held in fixed order so resume metadata is applied atomically")]
    pub(crate) async fn apply_persisted_resume_metadata(
        &self,
        resume_config: Config,
        cwd: AbsolutePathBuf,
        root_agent_path: Option<String>,
        root_agent_role: Option<String>,
        hooks_policy: thread_service_api::LiveThreadHooksPolicy,
    ) -> ConstraintResult<()> {
        let call_started = Instant::now();
        let settings_lock_started = Instant::now();
        let _settings_update_guard = self.settings_update_lock.lock().await;
        let settings_lock_wait = settings_lock_started.elapsed();
        let root_agent_path = root_agent_path
            .map(|path| {
                AgentPath::try_from(path.clone()).map_err(|err| {
                    config_service::ConstraintError::InvalidValue {
                        field_name: "agent_path",
                        candidate: path,
                        allowed: format!("valid absolute agent path ({err})"),
                        requirement_source: config_service::RequirementSource::Unknown,
                    }
                })
            })
            .transpose()?;
        let update_root_agent_metadata = root_agent_path.is_some() || root_agent_role.is_some();
        let instr_started = Instant::now();
        let resume_user_instructions = AgentsMdManager::new(&resume_config)
            .user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
            .await;
        let instr = instr_started.elapsed();

        let state_block_started = Instant::now();
        let (
            previous_config,
            new_config,
            config,
            previous_cwd,
            next_cwd,
            codex_home,
            session_source,
            permission_profile_changed,
            state_lock_wait,
        ) = {
            let state_lock_started = Instant::now();
            let mut state = self.state.lock().await;
            let state_lock_wait = state_lock_started.elapsed();
            let mut next_configuration =
                state.session_configuration.apply(&SessionSettingsUpdate {
                    cwd: Some(cwd.to_path_buf()),
                    ..Default::default()
                })?;
            let current_root_agent_metadata =
                next_configuration.root_agent_metadata.clone().or_else(|| {
                    self.services
                        .agent_control
                        .get_agent_metadata(self.conversation_id)
                });
            let previous_config =
                Self::build_effective_session_config(&state.session_configuration);
            let previous_permission_profile = state.session_configuration.permission_profile();
            let previous_cwd = state.session_configuration.cwd.clone();
            next_configuration.provider = resume_config.model_provider.clone();
            let model = resume_config.model.clone().unwrap_or_default();
            next_configuration.collaboration_mode =
                next_configuration.collaboration_mode.with_updates(
                    Some(model),
                    Some(resume_config.model_reasoning_effort),
                    None,
                );
            next_configuration.model_reasoning_summary =
                resume_config.model_reasoning_summary.clone();
            next_configuration.developer_instructions =
                resume_config.developer_instructions.clone();
            next_configuration.user_instructions = resume_user_instructions;
            next_configuration.compact_prompt = resume_config.compact_prompt.clone();
            next_configuration.personality = resume_config.personality;
            next_configuration.approval_policy = resume_config.permissions.approval_policy.clone();
            next_configuration.approval_policy_is_session_override =
                SessionConfiguration::approval_policy_is_session_override(&resume_config);
            next_configuration.approvals_reviewer = resume_config.approvals_reviewer;
            next_configuration.permission_profile_state =
                session_permission_profile_state_from_config(&resume_config).map_err(|err| {
                    config_service::ConstraintError::InvalidValue {
                        field_name: "permission_profile",
                        candidate: err.to_string(),
                        allowed: "valid permission profile".to_string(),
                        requirement_source: config_service::RequirementSource::Unknown,
                    }
                })?;
            next_configuration.permission_profile_is_session_override =
                SessionConfiguration::permission_profile_is_session_override(&resume_config);
            next_configuration.windows_sandbox_level =
                WindowsSandboxLevel::from_config(&resume_config);
            next_configuration.workspace_roots = resume_config.workspace_roots.clone();
            let config = Arc::new(resume_config);
            next_configuration.original_config_do_not_use = Arc::clone(&config);

            let root_agent_metadata = update_root_agent_metadata.then(|| {
                let mut metadata =
                    current_root_agent_metadata
                        .clone()
                        .unwrap_or_else(|| AgentMetadata {
                            agent_id: Some(self.conversation_id),
                            ..Default::default()
                        });
                metadata.agent_id = Some(self.conversation_id);
                if let Some(agent_path) = root_agent_path {
                    metadata.agent_path = Some(agent_path);
                }
                if let Some(agent_role) = root_agent_role {
                    metadata.agent_role = Some(agent_role);
                }
                metadata
            });
            if let Some(root_agent_metadata) = root_agent_metadata {
                self.services
                    .agent_control
                    .register_root_scope_agent_metadata(root_agent_metadata.clone())
                    .map_err(|err| config_service::ConstraintError::InvalidValue {
                        field_name: "agent_path",
                        candidate: root_agent_metadata
                            .agent_path
                            .as_ref()
                            .map(ToString::to_string)
                            .unwrap_or_default(),
                        allowed: err.to_string(),
                        requirement_source: config_service::RequirementSource::Unknown,
                    })?;
                next_configuration.root_agent_metadata = Some(root_agent_metadata);
            }
            let permission_profile_changed =
                previous_permission_profile != next_configuration.permission_profile();
            let next_cwd = next_configuration.cwd.clone();
            let codex_home = next_configuration.codex_home.clone();
            let session_source = next_configuration.session_source.clone();
            let new_config = Self::build_effective_session_config(&next_configuration);
            state.session_configuration = next_configuration;
            state.bump_settings_revision();
            (
                previous_config,
                new_config,
                config,
                previous_cwd,
                next_cwd,
                codex_home,
                session_source,
                permission_profile_changed,
                state_lock_wait,
            )
        };
        let state_block = state_block_started.elapsed();
        let emit_started = Instant::now();
        self.emit_config_changed_contributors(Some(&previous_config), Some(&new_config));
        let emit = emit_started.elapsed();
        let shell_started = Instant::now();
        self.maybe_refresh_shell_snapshot_for_cwd(
            &previous_cwd,
            &next_cwd,
            &codex_home,
            &session_source,
        );
        let shell = shell_started.elapsed();
        // A read-only refresh publishes the same session settings, but only turn
        // admission consumes the hook runtime. Skipping the hook rebuild here
        // keeps plugin, skill, and hook freshness unchanged: the next turn
        // admission still rebuilds them from the authoritative config.
        let mut skill_clear = Duration::ZERO;
        let mut plugin_clear = Duration::ZERO;
        let mut build_hooks = Duration::ZERO;
        let mut build_hooks_plugin_sources = Duration::ZERO;
        let mut build_hooks_runtime_create = Duration::ZERO;
        let rebuilt_hooks = match hooks_policy {
            thread_service_api::LiveThreadHooksPolicy::Rebuild => {
                let started = Instant::now();
                // The skill cache is keyed per turn by freshly recomputed roots
                // plus the `[skills]` rules (the allowlist is applied after the
                // scan, not keyed). Clearing it when the skill config version is
                // unchanged only throws away a valid cache and forces a full
                // skill scan on every turn. Local
                // app-server threads observe disk edits through `SkillsWatcher`
                // (remote environments keep the per-turn clear in the turn
                // build, since they register no watch paths), and plugin
                // install/uninstall and config handlers clear the cache
                // explicitly.
                let skill_stack =
                    skill_config_layer_stack_from_config_layer_stack(&config.config_layer_stack);
                if skill_config_changed_since_last_load(
                    &self.skill_cache_config_version,
                    &skill_stack,
                ) {
                    self.services.skill_service.clear_cache();
                }
                skill_clear = started.elapsed();
                let started = Instant::now();
                // The plugin cache is keyed by the effective plugin config
                // version, so clearing it when that version is unchanged only
                // throws away a valid cache and forces a full plugin reload on
                // every turn. Explicit invalidation paths (install, uninstall,
                // upgrade, config handlers, `reload_user_config_layer`) still
                // clear the cache directly.
                //
                // Plugin directories are managed state: editing files under the
                // plugin cache directory by hand is not observed here. Use an
                // explicit plugin refresh (or reload the user config) to pick
                // such an edit up.
                let plugin_config_changed = plugin_config_changed_since_last_load(
                    &self.plugin_cache_config_version,
                    &config.plugins_config_input(),
                );
                if plugin_config_changed {
                    self.services.plugins_manager.clear_cache();
                }
                plugin_clear = started.elapsed();
                if permission_profile_changed {
                    self.refresh_managed_network_proxy_for_current_permission_profile()
                        .await;
                }
                let started = Instant::now();
                let (hooks, hooks_timings) = build_hooks_for_config_timed(
                    config.as_ref(),
                    self.services.plugins_manager.as_ref(),
                    self.services.user_shell.as_ref(),
                    self.services.hook_runtime_factory.as_ref(),
                )
                .await;
                build_hooks = started.elapsed();
                build_hooks_plugin_sources = hooks_timings.plugin_sources;
                build_hooks_runtime_create = hooks_timings.runtime_create;
                Some(hooks)
            }
            thread_service_api::LiveThreadHooksPolicy::Skip => {
                if permission_profile_changed {
                    self.refresh_managed_network_proxy_for_current_permission_profile()
                        .await;
                }
                None
            }
        };

        let final_state_lock_started = Instant::now();
        let state = self.state.lock().await;
        let final_state_lock_wait = final_state_lock_started.elapsed();
        if Arc::ptr_eq(
            &state.session_configuration.original_config_do_not_use,
            &config,
        ) {
            if let Some(hooks) = rebuilt_hooks {
                *self
                    .services
                    .hooks
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = hooks;
            }
            drop(state);
            let sync_mcp_started = Instant::now();
            let mcp_waits = self.sync_mcp_policy_for_committed_settings().await;
            let sync_mcp = sync_mcp_started.elapsed();
            let bump_started = Instant::now();
            self.bump_settings_revision_after_commit().await;
            let bump = bump_started.elapsed();
            emit_resume_apply_waits(self.conversation_id, ResumeApplyTimings {
                total: call_started.elapsed(),
                instr,
                settings_lock_wait,
                state_block,
                state_lock_wait,
                emit,
                shell,
                skill_clear,
                plugin_clear,
                build_hooks,
                build_hooks_plugin_sources,
                build_hooks_runtime_create,
                final_state_lock_wait,
                sync_mcp,
                mcp_state_lock_wait: mcp_waits.state_lock_wait,
                mcp_read_wait: mcp_waits.mcp_read_wait,
                bump,
            });
        } else {
            // A newer mutation superseded this one while hooks were building;
            // it owns the published hooks. Still publish this mutation's commit
            // so the session never stays permanently "assigned but uncommitted".
            drop(state);
            let bump_started = Instant::now();
            self.bump_settings_revision_after_commit().await;
            let bump = bump_started.elapsed();
            emit_resume_apply_waits(self.conversation_id, ResumeApplyTimings {
                total: call_started.elapsed(),
                instr,
                settings_lock_wait,
                state_block,
                state_lock_wait,
                emit,
                shell,
                skill_clear,
                plugin_clear,
                build_hooks,
                build_hooks_plugin_sources,
                build_hooks_runtime_create,
                final_state_lock_wait,
                sync_mcp: Duration::ZERO,
                mcp_state_lock_wait: Duration::ZERO,
                mcp_read_wait: Duration::ZERO,
                bump,
            });
        }
        Ok(())
    }

    pub(crate) async fn set_session_startup_prewarm(
        &self,
        startup_prewarm: SessionStartupPrewarmHandle,
    ) {
        let mut state = self.state.lock().await;
        state.set_session_startup_prewarm(startup_prewarm);
    }

    pub(crate) async fn take_session_startup_prewarm(&self) -> Option<SessionStartupPrewarmHandle> {
        let mut state = self.state.lock().await;
        state.take_session_startup_prewarm()
    }

    #[cfg(test)]
    pub(crate) async fn has_session_startup_prewarm(&self) -> bool {
        let state = self.state.lock().await;
        state.has_session_startup_prewarm()
    }

    pub(crate) async fn claim_startup_prewarm_scheduled(&self) -> bool {
        let mut state = self.state.lock().await;
        state.claim_startup_prewarm_scheduled()
    }

    pub(crate) async fn has_startup_prewarm_claim(&self) -> bool {
        let state = self.state.lock().await;
        state.has_startup_prewarm_claim()
    }

    pub(crate) async fn get_config(&self) -> std::sync::Arc<Config> {
        let state = self.state.lock().await;
        state
            .session_configuration
            .original_config_do_not_use
            .clone()
    }

    pub(crate) async fn provider(&self) -> ModelProviderInfo {
        let state = self.state.lock().await;
        state.session_configuration.provider.clone()
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock is held across the state refresh so config refreshes serialize")]
    pub(crate) async fn refresh_runtime_config(&self, next_config: Config) {
        let _settings_update_guard = self.settings_update_lock.lock().await;
        // Refresh only the user layer from the incoming snapshot. Preserve thread-local
        // layers such as request/session overrides that were present when this session
        // was created.
        let notify_config_contributors = !self.services.extensions.config_contributors().is_empty();
        let current_config = {
            let state = self.state.lock().await;
            Arc::clone(&state.session_configuration.original_config_do_not_use)
        };
        let refreshed_config = match Self::rebuild_runtime_config_with_user_layers(
            current_config.as_ref(),
            &next_config,
        )
        .await
        {
            Ok(config) => config,
            Err(err) => {
                warn!("failed to rebuild runtime config while refreshing user layer: {err}");
                return;
            }
        };
        let (previous_config, new_config, config) = {
            let mut state = self.state.lock().await;
            if !Arc::ptr_eq(
                &state.session_configuration.original_config_do_not_use,
                &current_config,
            ) {
                return;
            }
            let previous_config = notify_config_contributors
                .then(|| Self::build_effective_session_config(&state.session_configuration));
            let mut config = refreshed_config;
            config.model = current_config.model.clone();
            config.model_provider_id = current_config.model_provider_id.clone();
            config.model_provider = current_config.model_provider.clone();
            config.model_options = current_config.model_options.clone();
            config.model_providers = current_config.model_providers.clone();
            config.model_context_window = current_config.model_context_window;
            config.model_auto_compact_token_limit = current_config.model_auto_compact_token_limit;
            config.model_auto_compact_ratio = current_config.model_auto_compact_ratio;
            config.model_reasoning_effort = current_config.model_reasoning_effort.clone();
            config.model_reasoning_summary = current_config.model_reasoning_summary.clone();
            config.model_supports_reasoning_summaries =
                current_config.model_supports_reasoning_summaries;
            config.model_catalog = current_config.model_catalog.clone();
            config.model_verbosity = current_config.model_verbosity.clone();
            if state
                .session_configuration
                .approval_policy_is_session_override
            {
                config.permissions.approval_policy =
                    state.session_configuration.approval_policy.clone();
            } else {
                state.session_configuration.approval_policy =
                    config.permissions.approval_policy.clone();
            }
            if state
                .session_configuration
                .permission_profile_is_session_override
            {
                config.permissions.set_permission_profile_state(
                    state.session_configuration.permission_profile_state.clone(),
                );
            } else {
                state.session_configuration.permission_profile_state =
                    config.permissions.permission_profile_state().clone();
            }
            let config = Arc::new(config);
            state.session_configuration.original_config_do_not_use = Arc::clone(&config);
            state.bump_settings_revision();
            let new_config = notify_config_contributors
                .then(|| Self::build_effective_session_config(&state.session_configuration));
            (previous_config, new_config, config)
        };
        self.emit_config_changed_contributors(previous_config.as_ref(), new_config.as_ref());
        self.services.skill_service.clear_cache();
        self.services.plugins_manager.clear_cache();
        let hooks = build_hooks_for_config(
            config.as_ref(),
            self.services.plugins_manager.as_ref(),
            self.services.user_shell.as_ref(),
            self.services.hook_runtime_factory.as_ref(),
        )
        .await;

        let state = self.state.lock().await;
        // A newer refresh may have updated the config while this hook build was in flight.
        // Only publish hooks derived from the current config snapshot.
        if Arc::ptr_eq(
            &state.session_configuration.original_config_do_not_use,
            &config,
        ) {
            *self
                .services
                .hooks
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = hooks;
            drop(state);
            let _ = self.sync_mcp_policy_for_committed_settings().await;
            self.bump_settings_revision_after_commit().await;
        } else {
            // A newer mutation superseded this one while hooks were building;
            // it owns the published hooks. Still publish this mutation's commit
            // so the session never stays permanently "assigned but uncommitted".
            drop(state);
            self.bump_settings_revision_after_commit().await;
        }
    }

    /// Atomically advances the durable and live current run configuration.
    ///
    /// Validation happens before persistence. The settings mutation lock keeps
    /// turn-start and other settings updates from racing between validation and
    /// commit, while the narrower state lock is never held across rollout I/O.
    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock serializes run-config updates against concurrent settings mutations and the rollout append")]
    pub(crate) async fn update_run_config(&self, run_config: ThreadRunConfig) -> CodexResult<()> {
        let _settings_update_guard = self.settings_update_lock.lock().await;
        let next_configuration = {
            let state = self.state.lock().await;
            let collaboration_mode = state.session_configuration.collaboration_mode.with_updates(
                Some(run_config.model.clone()),
                Some(run_config.reasoning_effort),
                /*developer_instructions*/ None,
            );
            let updates = SessionSettingsUpdate {
                model_provider: Some(run_config.model_provider.clone()),
                collaboration_mode: Some(collaboration_mode),
                service_tier: Some(run_config.service_tier.clone()),
                ..Default::default()
            };
            let next_configuration = state
                .session_configuration
                .apply(&updates)
                .map_err(|err| CodexErr::InvalidRequest(err.to_string()))?;
            next_configuration
        };

        let live_thread = self
            .live_thread_for_persistence("update thread run config")
            .map_err(|err| CodexErr::Fatal(err.to_string()))?;
        live_thread
            .append_items(&[RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
                ThreadRunConfigUpdatedEvent {
                    run_config: run_config.clone(),
                },
            ))])
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!("failed to persist thread run config: {err}"))
            })?;

        let notify_config_contributors = !self.services.extensions.config_contributors().is_empty();
        let (previous_config, new_config) = {
            let mut state = self.state.lock().await;
            let previous_config = notify_config_contributors
                .then(|| Self::build_effective_session_config(&state.session_configuration));
            state.session_configuration.provider = next_configuration.provider;
            state.session_configuration.collaboration_mode = next_configuration.collaboration_mode;
            state.session_configuration.service_tier = next_configuration.service_tier;
            let mut original_config =
                (*state.session_configuration.original_config_do_not_use).clone();
            original_config.model_provider_id = next_configuration
                .original_config_do_not_use
                .model_provider_id
                .clone();
            original_config.model_provider = next_configuration
                .original_config_do_not_use
                .model_provider
                .clone();
            state.session_configuration.original_config_do_not_use = Arc::new(original_config);
            state.bump_settings_revision();
            let new_config = notify_config_contributors
                .then(|| Self::build_effective_session_config(&state.session_configuration));
            (previous_config, new_config)
        };
        self.emit_config_changed_contributors(previous_config.as_ref(), new_config.as_ref());
        let _ = self.sync_mcp_policy_for_committed_settings().await;
        self.bump_settings_revision_after_commit().await;
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update and state locks are held in fixed order so the agent-role snapshot is consistent for the next turn")]
    pub(crate) async fn load_agent_role_for_next_turn(
        &self,
        turn: &TurnContext,
        agent_role: String,
    ) -> Result<thread_service_api::ThreadAgentRoleLoadResult, String> {
        let _settings_update_guard = self.settings_update_lock.lock().await;
        let agent_role = agent_role.trim().to_string();
        if agent_role.is_empty() {
            return Err("agent_type is required".to_string());
        }

        let next_config = self
            .build_agent_role_load_config_for_next_turn(agent_role.as_str())
            .await?;

        let live_thread = self
            .live_thread_for_persistence("load agent role")
            .map_err(|err| err.to_string())?;
        live_thread.persist().await.map_err(|err| err.to_string())?;
        live_thread.flush().await.map_err(|err| err.to_string())?;
        live_thread
            .update_metadata(
                thread_store_api::ThreadMetadataPatch {
                    agent_role: Some(Some(agent_role.clone())),
                    ..Default::default()
                },
                /*include_archived*/ false,
            )
            .await
            .map_err(|err| err.to_string())?;
        live_thread.flush().await.map_err(|err| err.to_string())?;

        let model = next_config.model.clone().unwrap_or_default();
        let reasoning_effort = next_config.model_reasoning_effort;
        let (previous_config, new_config, config) = {
            let mut state = self.state.lock().await;
            let previous_config =
                Self::build_effective_session_config(&state.session_configuration);
            // Register agent metadata before any configuration field is written,
            // so a registration failure cannot leave the session with changed
            // settings but an un-bumped revision.
            let mut root_agent_metadata = state
                .session_configuration
                .root_agent_metadata
                .clone()
                .or_else(|| {
                    self.services
                        .agent_control
                        .get_agent_metadata(self.conversation_id)
                })
                .unwrap_or_else(|| AgentMetadata {
                    agent_id: Some(self.conversation_id),
                    agent_path: Some(self.current_agent_path_for_turn(turn)),
                    ..Default::default()
                });
            root_agent_metadata.agent_id = Some(self.conversation_id);
            if root_agent_metadata.agent_path.is_none() {
                root_agent_metadata.agent_path = Some(self.current_agent_path_for_turn(turn));
            }
            root_agent_metadata.agent_role = Some(agent_role.clone());
            self.services
                .agent_control
                .register_root_scope_agent_metadata(root_agent_metadata.clone())
                .map_err(|err| err.to_string())?;

            state.session_configuration.provider = next_config.model_provider.clone();
            state.session_configuration.collaboration_mode = state
                .session_configuration
                .collaboration_mode
                .with_updates(Some(model.clone()), Some(reasoning_effort), None);
            state.session_configuration.model_reasoning_summary =
                next_config.model_reasoning_summary;
            state.session_configuration.developer_instructions =
                next_config.developer_instructions.clone();
            state.session_configuration.compact_prompt = next_config.compact_prompt.clone();
            state.session_configuration.personality = next_config.personality;
            state.session_configuration.approval_policy =
                next_config.permissions.approval_policy.clone();
            state
                .session_configuration
                .approval_policy_is_session_override =
                SessionConfiguration::approval_policy_is_session_override(&next_config);
            state.session_configuration.approvals_reviewer = next_config.approvals_reviewer;
            state.session_configuration.permission_profile_state =
                session_permission_profile_state_from_config(&next_config)
                    .map_err(|err| err.to_string())?;
            state
                .session_configuration
                .permission_profile_is_session_override =
                SessionConfiguration::permission_profile_is_session_override(&next_config);
            state.session_configuration.windows_sandbox_level =
                WindowsSandboxLevel::from_config(&next_config);
            state.session_configuration.workspace_roots = next_config.workspace_roots.clone();
            let config = Arc::new(next_config);
            state.session_configuration.original_config_do_not_use = Arc::clone(&config);

            state.session_configuration.root_agent_metadata = Some(root_agent_metadata);
            state.bump_settings_revision();

            let new_config = Self::build_effective_session_config(&state.session_configuration);
            (previous_config, new_config, config)
        };
        self.emit_config_changed_contributors(Some(&previous_config), Some(&new_config));
        self.services.skill_service.clear_cache();
        self.services.plugins_manager.clear_cache();
        let hooks = build_hooks_for_config(
            config.as_ref(),
            self.services.plugins_manager.as_ref(),
            self.services.user_shell.as_ref(),
            self.services.hook_runtime_factory.as_ref(),
        )
        .await;

        let state = self.state.lock().await;
        if Arc::ptr_eq(
            &state.session_configuration.original_config_do_not_use,
            &config,
        ) {
            *self
                .services
                .hooks
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = hooks;
            drop(state);
            let _ = self.sync_mcp_policy_for_committed_settings().await;
            self.bump_settings_revision_after_commit().await;
        } else {
            // A newer mutation superseded this one while hooks were building;
            // it owns the published hooks. Still publish this mutation's commit
            // so the session never stays permanently "assigned but uncommitted".
            drop(state);
            self.bump_settings_revision_after_commit().await;
        }

        Ok(thread_service_api::ThreadAgentRoleLoadResult {
            agent_role,
            effective: "next_turn".to_string(),
            model,
            reasoning_effort,
        })
    }

    pub(crate) async fn build_agent_role_load_config_for_next_turn(
        &self,
        agent_role: &str,
    ) -> Result<Config, String> {
        let mut next_config = {
            let state = self.state.lock().await;
            Self::build_effective_session_config(&state.session_configuration)
        };
        crate::agent::role::apply_role_to_config(&mut next_config, Some(agent_role)).await?;
        Ok(next_config)
    }

    async fn rebuild_runtime_config_with_user_layers(
        current_config: &Config,
        next_config: &Config,
    ) -> std::io::Result<Config> {
        let config_layer_stack = current_config
            .config_layer_stack
            .with_user_layer_from(&next_config.config_layer_stack);
        let cfg: ConfigToml = config_layer_stack
            .effective_config()
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        Config::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            cfg,
            ConfigOverrides {
                cwd: Some(current_config.cwd.to_path_buf()),
                codex_self_exe: current_config.codex_self_exe.clone(),
                codex_linux_sandbox_exe: current_config.codex_linux_sandbox_exe.clone(),
                main_execve_wrapper_exe: current_config.main_execve_wrapper_exe.clone(),
                zsh_path: current_config.zsh_path.clone(),
                ..Default::default()
            },
            current_config.codex_home.clone(),
            config_layer_stack,
        )
        .await
    }

    async fn reload_project_config_for_cwd(current_config: &Config) -> std::io::Result<Config> {
        let loader = LocalConfigLayerLoader::default();
        let reloaded_layer_stack = loader
            .load(ConfigLayerLoadRequest {
                codex_home: current_config.codex_home.clone(),
                cwd: Some(current_config.cwd.clone()),
                cli_overrides: Vec::new(),
                options: ConfigLoadOptions::default(),
                cloud_requirements: CloudRequirementsLoader::default(),
                thread_config_loader: Arc::new(NoopThreadConfigLoader),
            })
            .await?;
        let config_layer_stack = current_config
            .config_layer_stack
            .with_project_layers_from(&reloaded_layer_stack);
        let cfg: ConfigToml = config_layer_stack
            .effective_config()
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let refreshed_config = Config::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            cfg,
            ConfigOverrides {
                cwd: Some(current_config.cwd.to_path_buf()),
                codex_self_exe: current_config.codex_self_exe.clone(),
                codex_linux_sandbox_exe: current_config.codex_linux_sandbox_exe.clone(),
                main_execve_wrapper_exe: current_config.main_execve_wrapper_exe.clone(),
                zsh_path: current_config.zsh_path.clone(),
                ..Default::default()
            },
            current_config.codex_home.clone(),
            config_layer_stack,
        )
        .await?;

        let current_layer_config: ConfigToml = current_config
            .config_layer_stack
            .effective_config()
            
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let current_layer_instruction_files = current_layer_config
            .instruction_files
            .unwrap_or_default()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let runtime_instruction_files = current_config
            .instruction_files
            .iter()
            .cloned()
            .filter(|path| !current_layer_instruction_files.contains(path))
            .collect::<Vec<_>>();

        let mut merged_config = current_config.clone();
        merged_config.instruction_files = refreshed_config.instruction_files;
        let mut seen = merged_config
            .instruction_files
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for instruction_file in runtime_instruction_files {
            if seen.insert(instruction_file.clone()) {
                merged_config.instruction_files.push(instruction_file);
            }
        }
        merged_config.project_doc_max_bytes = refreshed_config.project_doc_max_bytes;
        merged_config.project_doc_fallback_filenames =
            refreshed_config.project_doc_fallback_filenames;
        merged_config.startup_warnings = refreshed_config.startup_warnings;
        merged_config.config_layer_stack = refreshed_config.config_layer_stack;
        Ok(merged_config)
    }

    fn emit_config_changed_contributors(
        &self,
        previous_config: Option<&Config>,
        new_config: Option<&Config>,
    ) {
        let (Some(previous_config), Some(new_config)) = (previous_config, new_config) else {
            return;
        };
        if previous_config == new_config {
            return;
        }
        for contributor in self.services.extensions.config_contributors() {
            contributor.on_config_changed(
                &self.services.session_extension_data,
                &self.services.thread_extension_data,
                previous_config,
                new_config,
            );
        }
    }

    pub async fn reload_user_config_layer(&self) {
        // Refresh layer-backed runtime state for an existing session, including enabled plugin,
        // skill, and hook state. Derived config fields such as feature gates and legacy notify
        // settings remain session-static.
        //
        // Prefer `refresh_runtime_config()` when the host can already provide a materialized
        // config snapshot. This file-based path exists for legacy local reload flows.
        let config_toml_paths = {
            let state = self.state.lock().await;
            let config = &state.session_configuration.original_config_do_not_use;
            let user_config_paths = config
                .config_layer_stack
                .get_user_layers(
                    ConfigLayerStackOrdering::LowestPrecedenceFirst,
                    /*include_disabled*/ true,
                )
                .into_iter()
                .filter_map(|layer| match &layer.name {
                    ConfigLayerSource::User { file, .. } => Some(file.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if user_config_paths.is_empty() {
                vec![
                    state
                        .session_configuration
                        .codex_home
                        .join(CONFIG_TOML_FILE),
                ]
            } else {
                user_config_paths
            }
        };

        let mut reloaded_user_configs = Vec::with_capacity(config_toml_paths.len());
        for config_toml_path in config_toml_paths {
            let user_config = match std::fs::read_to_string(&config_toml_path) {
                Ok(contents) => match toml::from_str::<toml::Value>(&contents) {
                    Ok(config) => config,
                    Err(err) => {
                        warn!("failed to parse user config while reloading layer: {err}");
                        return;
                    }
                },
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    toml::Value::Table(Default::default())
                }
                Err(err) => {
                    warn!("failed to read user config while reloading layer: {err}");
                    return;
                }
            };
            reloaded_user_configs.push((config_toml_path, user_config));
        }

        let next_config = {
            let state = self.state.lock().await;
            let mut config = (*state.session_configuration.original_config_do_not_use).clone();
            for (config_toml_path, user_config) in reloaded_user_configs {
                config.config_layer_stack = config
                    .config_layer_stack
                    .with_user_config(&config_toml_path, user_config);
            }
            config.tool_suggest =
                resolve_tool_suggest_config_from_layer_stack(&config.config_layer_stack);
            config
        };
        self.refresh_runtime_config(next_config).await;
    }

    async fn build_settings_update_items(
        &self,
        reference_context_item: Option<&TurnContextItem>,
        current_init_context_snapshot: Option<&protocol::protocol::InitContextSnapshot>,
        current_context: &TurnContext,
    ) -> Vec<ResponseItem> {
        // TODO: Make context updates a pure diff of persisted previous/current TurnContextItem
        // state so replay/backtracking is deterministic. Runtime inputs that affect model-visible
        // context (shell, exec policy, feature gates, previous-turn bridge) should be persisted
        // state or explicit non-state replay events.
        let previous_turn_settings = {
            let state = self.state.lock().await;
            state.previous_turn_settings()
        };
        let shell = self.user_shell();
        let exec_policy = self.services.exec_policy.current();
        let environment_context =
            crate::context::environment_context_from_turn_context(current_context, shell.as_ref());
        codex_context_manager::build_settings_update_items(SettingsUpdateInput {
            previous: reference_context_item,
            current_init_context_snapshot,
            previous_turn_settings: previous_turn_settings_view(previous_turn_settings.as_ref()),
            include_environment_context: current_context.config.include_environment_context,
            environment_context: Some(&environment_context),
            shell_name: shell.name(),
            include_permissions_instructions: current_context
                .config
                .include_permissions_instructions,
            permission_profile: &current_context.permission_profile,
            approval_policy: current_context.approval_policy.value(),
            approvals_reviewer: current_context.config.approvals_reviewer,
            exec_policy: exec_policy.as_ref(),
            #[allow(deprecated)]
            cwd: &current_context.cwd,
            exec_permission_approvals_enabled: current_context
                .features
                .enabled(Feature::ExecPermissionApprovals),
            request_permissions_tool_enabled: current_context
                .features
                .enabled(Feature::RequestPermissionsTool),
            include_collaboration_mode_instructions: current_context
                .config
                .include_collaboration_mode_instructions,
            collaboration_mode: &current_context.collaboration_mode,
            realtime_active: current_context.realtime_active,
            experimental_realtime_start_instructions: current_context
                .config
                .experimental_realtime_start_instructions
                .as_deref(),
            personality_feature_enabled: self.features.enabled(Feature::Personality),
            model_info: &current_context.model_info,
            personality: current_context.personality,
        })
    }

    /// Persist the event to rollout and send it to clients.
    pub(crate) fn hooks(&self) -> SharedHookRuntime {
        let hooks = self
            .services
            .hooks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&*hooks)
    }

    pub(crate) fn user_shell(&self) -> Arc<shell::Shell> {
        Arc::clone(&self.services.user_shell)
    }

    pub(crate) async fn current_rollout_path(&self) -> anyhow::Result<Option<PathBuf>> {
        let Some(live_thread) = self.live_thread() else {
            return Ok(None);
        };
        live_thread.local_rollout_path().await.map_err(Into::into)
    }

    pub(crate) async fn hook_transcript_path(&self) -> Option<PathBuf> {
        self.ensure_rollout_materialized().await;
        match self.current_rollout_path().await {
            Ok(path) => path,
            Err(err) => {
                warn!("{err}");
                None
            }
        }
    }

    pub(crate) async fn take_pending_session_start_source(
        &self,
    ) -> Option<hooks_api::SessionStartSource> {
        let mut state = self.state.lock().await;
        state.take_pending_session_start_source()
    }

    fn show_raw_agent_reasoning(&self) -> bool {
        self.services.show_raw_agent_reasoning
    }
}

fn estimate_history_token_count(
    history: &ContextManager,
    turn_context: &TurnContext,
) -> Option<i64> {
    let personality = turn_context.personality.or(turn_context.config.personality);
    let base_instructions = BaseInstructions {
        text: turn_context.model_info.get_model_instructions(personality),
    };
    history.estimate_token_count_with_base_instructions(&base_instructions)
}

pub(crate) fn emit_subagent_session_started(
    analytics_events_client: &AnalyticsEventsClient,
    client_metadata: AppServerClientMetadata,
    thread_id: ThreadId,
    parent_thread_id: Option<ThreadId>,
    thread_config: ThreadConfigSnapshot,
    subagent_source: SubAgentSource,
) {
    let AppServerClientMetadata {
        client_name,
        client_version,
    } = client_metadata;
    let (Some(client_name), Some(client_version)) = (client_name, client_version) else {
        tracing::warn!("skipping subagent thread analytics: missing inherited client metadata");
        return;
    };
    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    analytics_events_client.track_subagent_thread_started(SubAgentThreadStartedInput {
        thread_id: thread_id.to_string(),
        parent_thread_id: parent_thread_id.map(|thread_id| thread_id.to_string()),
        product_client_id: client_name.clone(),
        client_name,
        client_version,
        model: thread_config.model,
        ephemeral: thread_config.ephemeral,
        subagent_source,
        created_at,
    });
}

/// Builds the hook engine for one config snapshot, including any enabled plugin hooks.
async fn build_hooks_for_config(
    config: &Config,
    plugins_manager: &dyn PluginRuntime,
    user_shell: &crate::runtime_shell_model::Shell,
    hook_runtime_factory: &dyn hooks_api::HookRuntimeFactory,
) -> SharedHookRuntime {
    build_hooks_for_config_timed(config, plugins_manager, user_shell, hook_runtime_factory)
        .await
        .0
}

/// Same as [`build_hooks_for_config`], but also reports how the time split
/// between loading plugin hook sources and constructing the runtime.
///
/// Diagnostic-only: both timers are plain `Instant` pairs around the existing
/// calls, so behavior is identical.
async fn build_hooks_for_config_timed(
    config: &Config,
    plugins_manager: &dyn PluginRuntime,
    user_shell: &crate::runtime_shell_model::Shell,
    hook_runtime_factory: &dyn hooks_api::HookRuntimeFactory,
) -> (SharedHookRuntime, BuildHooksTimings) {
    let mut hook_shell_argv = user_shell.derive_exec_args("", /*use_login_shell*/ false);
    let hook_shell_program = hook_shell_argv.remove(0);
    let _ = hook_shell_argv.pop();
    let plugins_input = config.plugins_config_input();
    let sources_started = Instant::now();
    let (plugin_hook_sources, plugin_hook_load_warnings) = plugins_manager
        .plugin_hook_sources_for_config(
            &plugins_input,
            config.features.enabled(Feature::PluginHooks),
        )
        .await;
    let plugin_sources = sources_started.elapsed();

    let create_started = Instant::now();
    let hooks = hook_runtime_factory.create(HooksConfig {
        legacy_notify_argv: config.notify.clone(),
        feature_enabled: config.features.enabled(Feature::CodexHooks),
        bypass_hook_trust: config.bypass_hook_trust,
        config_layer_stack: Some(hook_config_layer_stack_from_config_layer_stack(
            &config.config_layer_stack,
        )),
        plugin_hook_sources,
        plugin_hook_load_warnings,
        shell_program: Some(hook_shell_program),
        shell_args: hook_shell_argv,
    });
    let runtime_create = create_started.elapsed();
    (
        hooks,
        BuildHooksTimings {
            plugin_sources,
            runtime_create,
        },
    )
}

async fn merge_plugin_agent_roles_for_config(
    plugins_manager: &dyn PluginRuntime,
    plugins_input: &plugin_service_api::PluginsConfigInput,
    agent_roles: &mut std::collections::BTreeMap<String, crate::config::AgentRoleConfig>,
    startup_warnings: &mut Vec<String>,
) {
    let plugin_agent_dirs = plugins_manager
        .plugin_agent_dirs_for_config(plugins_input)
        .await;
    if plugin_agent_dirs.is_empty() {
        return;
    }

    let plugin_agent_dirs = plugin_agent_dirs
        .into_iter()
        .map(|agent_dir| (agent_dir.plugin_id, agent_dir.path))
        .collect::<Vec<_>>();
    let mut warnings = Vec::new();
    if let Err(err) = config_service::agent_roles::merge_missing_agent_roles_from_plugin_dirs(
        codex_file_system::LOCAL_FS.as_ref(),
        agent_roles,
        &plugin_agent_dirs,
        &mut warnings,
    )
    .await
    {
        warn!("failed to load plugin agent definitions: {err}");
    }
    startup_warnings.extend(warnings);
}

#[cfg(test)]
pub(crate) mod tests;
