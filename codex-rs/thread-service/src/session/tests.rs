use super::turn_context::TurnEnvironment;
use super::turn_context::TurnContextPurpose;
use super::*;
use crate::session::session::UnlockedTurnBuildHook;

pub(crate) async fn root_mode_for_startup_test(
    session: &Session,
) -> Option<protocol::protocol::RootThreadMode> {
    session.state.lock().await.session_configuration.root_thread_mode
}

pub(crate) async fn clean_base_instructions_for_test(session: &Session) -> String {
    session
        .state
        .lock()
        .await
        .session_configuration
        .base_instructions_without_agent_role
        .clone()
}

pub(crate) async fn durable_agent_role_for_test(
    session: &Session,
) -> (Option<String>, Option<String>) {
    session
        .state
        .lock()
        .await
        .session_configuration
        .durable_agent_role()
}

pub(crate) async fn role_file_path_for_test(session: &Session) -> Option<PathBuf> {
    session
        .state
        .lock()
        .await
        .session_configuration
        .agent_role_file_path
        .clone()
}
use crate::config::CONFIG_TOML_FILE;
use crate::config::ConfigBuilder;
use crate::config::test_config;
use crate::runtime_shell_model::default_user_shell;
use crate::session::history_test_support::SessionHistoryTestSupport;
use crate::session::history_test_support::SessionStateHistoryTestSupport;
use approval_service::network::NetworkApprovalService;
use approval_service_api::SessionNetworkApprovalApi;
use context_manager::ContextualUserFragment;
use config_service::ConfigLayerStack;
use config_service::ConfigLayerStackOrdering;
use config_service::LoaderOverrides;
use config_service::NetworkConstraints;
use config_service::NetworkDomainPermissionToml;
use config_service::NetworkDomainPermissionsToml;
use config_service::RequirementSource;
use config_service::Sourced;
use config_service::loader::project_trust_key;
use model_service_api::SharedApiRuntimeFactory;
use rollout_api::TurnAborted;
use skill_service::SkillService;
use skill_service_api::SkillMetadata;
use skill_service_api::render::SkillMetadataBudget;
use skill_service_api::render::SkillRenderSideEffects;
use thread_service_api::TurnDiffTracker;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCallSource;
use tool_service_api::ToolPayload;

use crate::tool_output_utils::format_exec_output_str;
use features::Feature;
use login::AuthManager;
use login::AuthMethod;
use otel::SessionTelemetry;
use goal_service::GoalService;
use goal_service_api::GoalServiceApi;
use hooks::Hooks;
use model_service::ModelService;
use model_service::ModelServiceRuntimeDeps;
use model_service::bundled_models_response;
use model_service::model_info;
use model_service::test_support::construct_model_info_offline_for_tests;
use model_service::test_support::get_model_offline_for_tests;
use model_service_api::CreateModelClientRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelSelectionPolicy;
use model_service_api::SharedModelServiceApi;
use protocol::AgentPath;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::config_types::ServiceTier;
use protocol::config_types::TrustLevel;
use protocol::exec_output::ExecToolCallOutput;
use protocol::mcp::RequestId;
use protocol::models::ActivePermissionProfile;
use protocol::models::BUILT_IN_PERMISSION_PROFILE_WORKSPACE;
use protocol::models::FileSystemPermissions;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::PermissionProfile;
use protocol::models::SandboxEnforcement;
use protocol::permissions::FileSystemAccessMode;
use protocol::permissions::FileSystemPath;
use protocol::permissions::FileSystemSandboxEntry;
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::permissions::FileSystemSpecialPath;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::request_permissions::PermissionGrantScope;
use protocol::request_permissions::RequestPermissionProfile;
use state_api::ExternalGoalPreviousStatus;
use state_api::ExternalGoalSet;
use thread_store::LiveThread;
use tracing::Span;

use crate::PendingInputItem;
use crate::state::ActiveTurn;
use crate::state::TaskKind;
use crate::tasks::SessionTask;
use crate::tasks::SessionTaskContext;
use crate::test_support::DisabledToolServiceForTests;
use auth_types::TelemetryAuthMode;
use network_proxy_api::NetworkDecision;
use network_proxy_api::NetworkPolicyDecider;
use network_proxy_api::NetworkProxyConfig;
use otel::MetricsClient;
use otel::MetricsConfig;
use command_service_api::ExecApprovalRequirement;
use config_service::ProjectConfig;
use config_service::config_toml::ConfigToml;
use config_service::types::OAuthCredentialsStoreMode;
use core_test_support::PathBufExt;
use core_test_support::PathExt;
use core_test_support::context_snapshot;
use core_test_support::context_snapshot::ContextSnapshotOptions;
use core_test_support::context_snapshot::ContextSnapshotRenderMode;
use core_test_support::responses::ev_assistant_message;
use core_test_support::responses::ev_completed;
use core_test_support::responses::ev_completed_with_tokens;
use core_test_support::responses::ev_function_call;
use core_test_support::responses::ev_response_created;
use core_test_support::responses::mount_sse_once;
use core_test_support::responses::mount_sse_sequence;
use core_test_support::responses::sse;
use core_test_support::responses::start_mock_server;
use core_test_support::test_codex::test_codex;
use core_test_support::test_path_buf;
use core_test_support::tracing::install_test_tracing;
use core_test_support::wait_for_event;
use mcp_types::ElicitationAction;
use mcp_types::ElicitationResponse;
use mcp_types::McpElicitationSchema;
use mcp_types::McpServerElicitationRequest;
use mcp_types::McpServerElicitationRequestParams;
use metrics_api::THREAD_SKILLS_DESCRIPTION_TRUNCATED_CHARS_METRIC;
use metrics_api::THREAD_SKILLS_ENABLED_TOTAL_METRIC;
use metrics_api::THREAD_SKILLS_KEPT_TOTAL_METRIC;
use metrics_api::THREAD_SKILLS_TRUNCATED_METRIC;
use opentelemetry::trace::TraceContextExt;
use opentelemetry::trace::TraceId;
use opentelemetry_sdk::metrics::InMemoryMetricExporter;
use opentelemetry_sdk::metrics::data::AggregatedMetrics;
use opentelemetry_sdk::metrics::data::Metric;
use opentelemetry_sdk::metrics::data::MetricData;
use opentelemetry_sdk::metrics::data::ResourceMetrics;
use permissions_service_api::Decision;
use permissions_service_api::NetworkRuleProtocol;
use permissions_service_api::Policy;
use protocol::config_types::CollaborationMode;
use protocol::config_types::ModeKind;
use protocol::config_types::Settings;
use protocol::event_command::EventCommandEvent;
use protocol::event_command::EventCommandEventKind;
use protocol::event_driven_tool::EventDrivenToolTrigger;
use protocol::items::HookPromptFragment;
use protocol::items::build_hook_prompt_message;
use protocol::models::BaseInstructions;
use protocol::models::ContentItem;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::protocol::AskForApproval;
use protocol::protocol::CompactedItem;
use protocol::protocol::CreditsSnapshot;
use protocol::protocol::GranularApprovalConfig;
use protocol::protocol::InitialHistory;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use protocol::protocol::RateLimitSnapshot;
use protocol::protocol::RateLimitWindow;
use protocol::protocol::ResumedHistory;
use protocol::protocol::RolloutItem;
use protocol::protocol::SkillScope;
use protocol::protocol::Submission;
use protocol::protocol::ThreadRolledBackEvent;
use protocol::protocol::TokenCountEvent;
use protocol::protocol::TokenUsage;
use protocol::protocol::TokenUsageInfo;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::protocol::UserMessageEvent;
use protocol::protocol::W3cTraceContext;
use rollout::RolloutRecorder;
use std::path::Path;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::sleep;
use tokio::time::timeout;
use tracing_opentelemetry::OpenTelemetrySpanExt;

use pretty_assertions::assert_eq;
use protocol::mcp::CallToolResult as McpCallToolResult;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration as StdDuration;

/// Registers `turn` as a live active task on `session` without spawning a real
/// task body or emitting lifecycle events.
///
/// Approval and permission flows gate on `approval_origin_active` (and on the
/// turn being present in `active_turn.tasks`), so fixtures that exercise those
/// paths must admit the turn the same way a real in-progress turn is admitted.
/// Inserting a synthetic `RunningTask` keeps the fixture side-effect free:
/// nothing runs, no events are emitted, and no runtime-restart permit is
/// consumed.
///
/// Unlike `guardian_internal_tests::register_active_turn`, this does not go
/// through `Session::start_task`, so it consumes no runtime-restart permit and
/// emits no turn lifecycle events; use it for gate-only fixtures.
pub(crate) async fn register_active_turn_for_test(
    session: &Arc<Session>,
    turn: &Arc<super::turn_context::TurnContext>,
) {
    struct HoldActiveTurnTask;
    impl SessionTask for HoldActiveTurnTask {
        fn kind(&self) -> TaskKind {
            TaskKind::Regular
        }

        fn span_name(&self) -> &'static str {
            "session_test.hold_active_turn"
        }

        async fn run(
            self: Arc<Self>,
            _session: Arc<SessionTaskContext>,
            _ctx: Arc<super::turn_context::TurnContext>,
            _input: Vec<protocol::user_input::UserInput>,
            cancellation_token: tokio_util::sync::CancellationToken,
        ) -> Option<String> {
            cancellation_token.cancelled().await;
            None
        }
    }

    // `self_arc()` must resolve to this exact `turn`, otherwise the task's
    // `turn_context` would not `ptr_eq` the origin and `approval_origin_active`
    // would silently return false, surfacing only as an opaque 1s timeout.
    // Initializing is idempotent; a conflicting prior value is a fixture bug.
    match turn.self_weak.get() {
        Some(existing) => assert!(
            existing.upgrade().is_some_and(|existing| Arc::ptr_eq(&existing, turn)),
            "active-turn fixture turn self_weak already points at a different TurnContext"
        ),
        None => {
            turn.self_weak
                .set(Arc::downgrade(turn))
                .expect("turn self_weak is empty, so this set must succeed");
        }
    }
    let (_done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio_util::task::AbortOnDropHandle::new(tokio::spawn(async {}));
    let running_task = crate::state::RunningTask {
        code_mode_admission: Arc::new(Default::default()),
        code_mode_tracker: None,
        done: done_rx,
        kind: TaskKind::Regular,
        records_turn_token_usage_on_span: false,
        task: Arc::new(HoldActiveTurnTask),
        cancellation_token: tokio_util::sync::CancellationToken::new(),
        handle,
        shutdown_settlement: crate::tasks::ShutdownTaskSettlement::Execution,
        turn_context: Arc::clone(turn),
        turn_extension_data: Arc::new(extension_api::ExtensionData::new("test")),
        _timer: None,
    };
    let mut active = session.active_turn.lock().await;
    active
        .get_or_insert_with(crate::state::ActiveTurn::default)
        .add_task(running_task);
}

mod guardian_tests;

fn permission_profile_for_sandbox_policy(sandbox_policy: &SandboxPolicy) -> PermissionProfile {
    PermissionProfile::from_legacy_sandbox_policy(sandbox_policy)
}

struct InstructionsTestCase {
    slug: &'static str,
    expects_apply_patch_description: bool,
}

pub(crate) fn user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn assistant_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn test_session_telemetry_without_metadata() -> SessionTelemetry {
    let exporter = InMemoryMetricExporter::default();
    let metrics = MetricsClient::new(
        MetricsConfig::in_memory("test", "codex-core", env!("CARGO_PKG_VERSION"), exporter)
            .with_runtime_reader(),
    )
    .expect("in-memory metrics client");
    SessionTelemetry::new(
        ThreadId::new(),
        "gpt-5.4",
        "gpt-5.4",
        /*account_id*/ None,
        /*account_email*/ None,
        /*auth_mode*/ None,
        "test_originator".to_string(),
        /*log_user_prompts*/ false,
        "tty".to_string(),
        SessionSource::Cli,
    )
    .with_metrics_without_metadata_tags(metrics)
}

fn find_metric<'a>(resource_metrics: &'a ResourceMetrics, name: &str) -> &'a Metric {
    for scope_metrics in resource_metrics.scope_metrics() {
        for metric in scope_metrics.metrics() {
            if metric.name() == name {
                return metric;
            }
        }
    }
    panic!("metric {name} missing");
}

fn histogram_sum(resource_metrics: &ResourceMetrics, name: &str) -> u64 {
    let metric = find_metric(resource_metrics, name);
    match metric.data() {
        AggregatedMetrics::F64(data) => match data {
            MetricData::Histogram(histogram) => {
                let points: Vec<_> = histogram.data_points().collect();
                assert_eq!(points.len(), 1);
                points[0].sum().round() as u64
            }
            _ => panic!("unexpected histogram aggregation"),
        },
        _ => panic!("unexpected metric data type"),
    }
}

include!("tests/turn_flow.rs");
include!("tests/runtime_features.rs");
include!("tests/permissions_and_tools.rs");
include!("tests/context_and_history.rs");
include!("tests/tool_dispatch_regressions.rs");
include!("tests/mcp_post_tool_use_tests.rs");
#[path = "tests/code_mode_cells.rs"]
mod code_mode_cells;

/// Matches `TOKIO_WORKER_STACK_SIZE_BYTES` in `arg0`, which is the stack the
/// installed runtime gives its worker threads.
const TEST_RUNTIME_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_test_thread<F>(f: F)
where
    F: FnOnce() + Send + 'static,
{
    let handle = std::thread::Builder::new()
        .name("thread-service-test-runtime".to_string())
        .stack_size(TEST_RUNTIME_STACK_BYTES)
        .spawn(f)
        .expect("test runtime thread should spawn");
    if let Err(payload) = handle.join() {
        std::panic::resume_unwind(payload);
    }
}

/// Runs a test body on a multi-thread runtime whose worker threads get the
/// same 16 MiB stack the installed runtime uses (see `arg0`).
///
/// `#[tokio::test(flavor = "multi_thread")]` workers are created from tokio's
/// blocking pool, which sizes them from `RUST_MIN_STACK` and otherwise falls
/// back to std's 2 MiB default. Sizing the runtime here keeps the requirement
/// local to the tests that need it instead of depending on a process-wide
/// environment variable.
pub(crate) fn run_with_runtime_stack<F, Fut>(f: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()>,
{
    on_test_thread(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(TEST_RUNTIME_STACK_BYTES)
            .enable_all()
            .build()
            .expect("test runtime should build");
        runtime.block_on(Box::pin(f()));
    });
}

/// Runs a test body on a current-thread runtime sized like the installed one.
///
/// For tests written as plain `#[tokio::test]`: the flavor stays current-thread
/// (same as `tokio::test`'s default), only the stack the body runs on is raised.
/// A handful of tests drive the full sampling and durable-append path, whose
/// debug-build state machines exceed std's 2 MiB default stack, which aborted
/// the whole test process (no `test result` line, easy to misread as a hang).
pub(crate) fn run_with_current_thread_runtime_stack<F, Fut>(f: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()>,
{
    on_test_thread(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime should build");
        runtime.block_on(Box::pin(f()));
    });
}
