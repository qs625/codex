//! Thread service implementation.

// Prevent accidental direct writes to stdout/stderr in library code. All
// user-visible output must go through the appropriate abstraction.
#![deny(clippy::print_stdout, clippy::print_stderr)]

use std::path::PathBuf;

use utils_absolute_path::AbsolutePathBuf;
use protocol::config_types::ApprovalsReviewer;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::config_types::ReasoningSummary as ReasoningSummaryConfig;
use protocol::config_types::WindowsSandboxLevel;
use protocol::models::ActivePermissionProfile;
use protocol::models::PermissionProfile;
use protocol::protocol::AskForApproval;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::TurnEnvironmentSelection;
use serde_json::Value;

mod apply_patch_environment;
mod arc_monitor;
mod client;
mod client_common;
mod config_lock;
pub mod session;
#[cfg(any(test, feature = "test-support"))]
pub use session::session::Session as ThreadSession;
pub(crate) use session::turn_context::TurnContext;
#[cfg(any(test, feature = "test-support"))]
pub use session::turn_context::TurnContext as ThreadTurnContext;
mod agent;
pub(crate) use ::thread_service_api::ActiveEventSubscriptionTracker;
mod attestation;
mod code_mode_cell_host;
mod code_mode_turn_bridge;
mod bound_tool_execution;
mod code_mode_continuation;
mod codex_delegate;
pub mod config;
mod context;
mod context_usage;
pub use context_usage::context_usage_from_rollout;
mod cache_usage;
mod tool_image_input;
pub use cache_usage::cache_usage_from_rollout;
mod environment_selection;
mod goal;
mod turn_runtime_capability;
#[cfg(test)]
mod guardian;
mod hook_runtime;
mod installation_id;
pub mod legacy_init_context;
mod live_thread_presentation;
mod mailbox;
mod original_image_detail;
mod utils;
pub use utils::path_utils;
pub mod personality_migration;
#[doc(hidden)]
#[cfg(test)]
mod prompt_debug;
mod mentions {
    pub(crate) use skill_service_api::build_skill_name_counts;
}
mod runtime_shell_detect;
mod session_rollout_init_error;
mod session_settings;
mod session_startup_prewarm;
pub use session_startup_prewarm::StartupPrewarmPolicy;
pub mod skills;
pub(crate) use skills::build_skill_service_input_from_config;
pub(crate) use skills::emit_thread_skills_update;
mod event_mapping;
mod stream_events_utils;
mod tool_parallel;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod thread;
mod thread_service_api;
mod thread_skills;
pub use rollout_api::ForkSnapshot;
pub use thread::SessionThread;
pub use thread::NativeMemoryStartupConfigRuntime;
pub use thread::NativeThreadCreationRuntime;
pub use thread::NativeThreadEnvironmentRuntime;
pub use thread::NativeThreadSteerRuntime;
pub use thread::NewThread;
pub use thread::StartThreadOptions;
pub use thread::ThreadAuthRuntimes;
pub use thread::ThreadService;
mod agents_md;
pub use agents_md::AgentsMdManager;
pub use agents_md::DEFAULT_AGENTS_MD_FILENAME;
pub use agents_md::LOCAL_AGENTS_MD_FILENAME;
pub mod runtime_shell_model;
mod runtime_shell_snapshot;
pub mod spawn;
mod state_db_bridge;
pub(crate) use state_db_bridge::StateDbHandle;
mod session_capability;
mod state;
mod tasks;
mod tool_dispatch_trace;
#[cfg(test)]
mod tool_output_utils;
mod turn_context_item;
mod turn_metadata;
mod turn_resolved_config;
mod turn_state;
mod turn_timing;
mod retry_watchdog;
mod role_file;
mod user_turn_input;
pub mod util;

pub(crate) use ::thread_service_api::PendingInputItem;
pub use attestation::AttestationContext;
pub use attestation::AttestationProvider;
pub use attestation::GenerateAttestationFuture;
pub(crate) use permissions_service::EmptyExecPolicyLoader;
pub(crate) use config_lock::ConfigLockBuildInput;
pub(crate) use config_lock::ConfigLockMultiAgentV2ResolvedConfig;
pub(crate) use config_lock::ConfigLockResolvedConfigFields;
pub(crate) use config_lock::ConfigLockSessionResolvedFields;
pub(crate) use config_lock::build_config_lockfile_toml;
pub(crate) use config_lock::config_lock_to_pretty_toml;
pub use event_mapping::parse_turn_item;
pub use installation_id::resolve_installation_id;
pub(crate) use mailbox::Mailbox;
pub(crate) use mailbox::MailboxReceiver;
#[doc(hidden)]
pub(crate) type SharedTurnDiffTracker =
    std::sync::Arc<tokio::sync::Mutex<::thread_service_api::TurnDiffTracker>>;
pub(crate) type ToolServiceApi = dyn tool_service_api::ToolServiceApi;
pub(crate) use session_settings::SessionPermissionProfileUpdate;
pub(crate) use session_settings::SessionSettingsApplyCurrent;
pub use session_settings::SessionSettingsApplyPlan;
pub(crate) use session_settings::build_session_settings_apply_plan;
pub(crate) use session_settings::resolve_session_service_tier;
pub(crate) use steer_input::ActiveSteerTurn;
pub use steer_input::SteerInputError;
pub(crate) use steer_input::SteerableTaskKind;
pub(crate) use steer_input::ValidatedSteerInput;
pub(crate) use steer_input::validate_steer_input;
pub(crate) use task_kind::TaskKind;
pub(crate) use thread_skills::initial_thread_skills;
pub(crate) use thread_skills::merge_thread_skills;
pub(crate) use turn_context_item::TurnContextItemBuildInput;
pub(crate) use turn_context_item::build_turn_context_item;
pub(crate) use turn_resolved_config::TurnResolvedConfigFactInput;
pub(crate) use turn_resolved_config::build_turn_resolved_config_fact;
pub(crate) use turn_state::PendingRequestPermissions;
pub(crate) use turn_state::TurnState;
pub(crate) use user_turn_input::user_turn_submission_from_op;
pub mod compact;
mod memory_usage;
mod steer_input;
mod task_kind;

/// Session configuration overrides supplied by thread resume, turn override,
/// or app-server settings update paths.
#[derive(Default, Clone)]
pub struct SessionSettingsUpdate {
    pub cwd: Option<PathBuf>,
    pub workspace_roots: Option<Vec<AbsolutePathBuf>>,
    pub profile_workspace_roots: Option<Vec<AbsolutePathBuf>>,
    pub approval_policy: Option<AskForApproval>,
    pub approvals_reviewer: Option<ApprovalsReviewer>,
    pub sandbox_policy: Option<SandboxPolicy>,
    pub permission_profile: Option<PermissionProfile>,
    pub active_permission_profile: Option<ActivePermissionProfile>,
    pub windows_sandbox_level: Option<WindowsSandboxLevel>,
    pub model_provider: Option<String>,
    pub collaboration_mode: Option<CollaborationMode>,
    pub reasoning_summary: Option<ReasoningSummaryConfig>,
    pub service_tier: Option<Option<String>>,
    pub final_output_json_schema: Option<Option<Value>>,
    /// Turn-local environment override. `None` inherits the sticky thread
    /// environments stored on the session configuration; `Some([])` explicitly
    /// disables environments for this turn.
    pub environments: Option<Vec<TurnEnvironmentSelection>>,
    pub personality: Option<Personality>,
    pub app_server_client_name: Option<String>,
    pub app_server_client_version: Option<String>,
}
