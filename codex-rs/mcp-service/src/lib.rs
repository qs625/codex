use std::path::PathBuf;
use std::sync::Arc;

use codex_auth_types::RequestAuthSnapshot;
use codex_auth_types::SharedAuthRuntime;
use exec_server_api::ExecEnvironment;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_service_api::McpRuntimeEnvironmentParams;
use mcp_service_api::SharedMcpAuthHeaderProvider;
use mcp_service_api::StaticMcpAuthHeaderProvider;
use mcp_types::CodexAppsAuthContext;
use mcp_types::McpAuthStatusEntry;
use model_service_api::auth_provider_from_auth_snapshot;

mod app_tools;
mod codex_apps;
mod connection_manager;
mod mcp_server_tools_cache;
mod mcp_tools_cache;
mod connectors;
mod elicitation;
mod elicitation_review;
#[cfg(test)]
mod elicitation_review_tests;
#[cfg(test)]
mod live_auth_tests;
mod mcp;
mod openai_file;
mod rmcp_client;
mod runtime;
mod server;
mod service;
mod skill_dependencies;
mod tool_call_approval;
mod tool_call_display;
mod tool_call_execution;
mod tool_call_flow;
mod tool_call_metadata;
mod tool_exposure;
mod tools;

pub use app_tools::AppToolPolicy;
pub use app_tools::app_tool_policy;
pub use app_tools::codex_app_tool_is_enabled;
pub use app_tools::with_app_enabled_state;
pub use connection_manager::DefaultMcpConnectionRuntimeFactory;
pub use connection_manager::McpConnectionManager;
pub use connectors::AccessibleConnectorsStatus;
pub use connectors::accessible_connectors_from_mcp_tools;
pub use connectors::list_accessible_and_enabled_connectors_from_manager;
pub use connectors::list_accessible_connectors_from_mcp_tools;
pub use connectors::list_accessible_connectors_from_mcp_tools_with_environment_provider;
pub use connectors::list_cached_accessible_connectors_from_mcp_tools;
pub use connectors::list_tool_suggest_discoverable_tools_with_auth;
pub use connectors::refresh_accessible_connectors_cache_from_mcp_tools;
pub use connectors::with_app_plugin_sources;
pub use elicitation_review::GuardianElicitationReview;
pub use elicitation_review::guardian_elicitation_review_request;
pub use elicitation_review::mcp_elicitation_request_id;
pub use elicitation_review::mcp_elicitation_response_from_guardian_decision_parts;
pub use mcp::CODEX_APPS_MCP_SERVER_NAME;
pub use mcp::DefaultMcpAuthRuntime;
pub use mcp::MCP_SANDBOX_STATE_META_CAPABILITY;
pub use mcp::McpOAuthScopesSource;
pub use mcp_service_api::McpChildShutdownReason;
pub use mcp::McpServerStatusSnapshot;
pub use mcp::McpSnapshotDetail;
pub use mcp::ResolvedMcpOAuthScopes;
pub use mcp::collect_mcp_server_status_snapshot_with_detail;
pub use mcp::compute_auth_statuses;
pub use mcp::declared_openai_file_input_param_names;
pub use mcp::discover_supported_scopes;
pub use mcp::oauth_login_support;
pub use mcp::qualified_mcp_tool_name_prefix;
pub use mcp::read_mcp_resource;
pub use mcp::resolve_oauth_scopes;
pub use mcp::should_retry_without_scopes;
pub use mcp_service_api::McpAppUsageMetadata;
pub use mcp_service_api::McpToolCallOutcome;
pub use mcp_service_api::McpToolExposure;
pub use openai_file::OpenAiFilePathResolver;
pub use openai_file::rewrite_mcp_tool_arguments_for_openai_files;
pub use runtime::SandboxState;
pub use service::McpService;
pub use skill_dependencies::McpSkillDependencyHost;
pub use skill_dependencies::McpSkillDependencyTurnContext;
pub use skill_dependencies::maybe_install_mcp_dependencies;
pub use skill_dependencies::maybe_prompt_and_install_mcp_dependencies;
pub use tool_call_approval::McpToolApprovalHookDecision;
pub use tool_call_approval::McpToolApprovalMonitorOutcome;
pub use tool_call_approval::McpToolApprovalPersistenceHost;
pub use tool_call_approval::McpToolApprovalRequirement;
pub use tool_call_approval::McpToolApprovalRequirementContext;
pub use tool_call_approval::McpToolApprovalReviewContext;
pub use tool_call_approval::McpToolApprovalReviewHost;
pub use tool_call_approval::apply_mcp_tool_approval_decision;
pub use tool_call_approval::arc_monitor_interrupt_message;
pub use tool_call_approval::build_guardian_mcp_tool_review_request;
pub use tool_call_approval::build_mcp_tool_call_request_meta;
pub use tool_call_approval::custom_mcp_tool_approval_mode;
pub use tool_call_approval::maybe_persist_mcp_tool_approval;
pub use tool_call_approval::maybe_request_mcp_tool_approval;
pub use tool_call_approval::mcp_tool_approval_arc_monitor_action;
pub use tool_call_approval::mcp_tool_approval_callsite_mode;
pub use tool_call_approval::mcp_tool_approval_decision_from_guardian;
pub use tool_call_approval::mcp_tool_approval_requirement;
pub use tool_call_approval::persist_codex_app_tool_approval;
pub use tool_call_approval::persist_non_app_mcp_tool_approval;
pub use tool_call_display::MCP_CALL_COUNT_METRIC;
pub use tool_call_display::MCP_CALL_DURATION_METRIC;
pub use tool_call_display::McpToolCallSpanFields;
pub use tool_call_display::build_mcp_tool_call_completed_item;
pub use tool_call_display::build_mcp_tool_call_started_item;
pub use tool_call_display::mcp_call_metric_tags;
pub use tool_call_display::mcp_tool_call_span;
pub use tool_call_display::record_mcp_result_span_telemetry;
pub use tool_call_execution::ApprovedMcpToolCallOutcome;
pub use tool_call_execution::CodexAppsAuthElicitationContext;
pub use tool_call_execution::CodexAppsAuthElicitationHost;
pub use tool_call_execution::CodexAppsAuthElicitationRequest;
pub use tool_call_execution::McpApprovedToolCallLifecycleContext;
pub use tool_call_execution::McpApprovedToolCallLifecycleHost;
pub use tool_call_execution::McpToolExecutionContext;
pub use tool_call_execution::McpToolExecutionHost;
pub use tool_call_execution::build_codex_apps_auth_elicitation_request;
pub use tool_call_execution::execute_mcp_tool_call;
pub use tool_call_execution::handle_approved_mcp_tool_call;
pub use tool_call_execution::insert_sandbox_state_request_meta;
pub use tool_call_execution::maybe_request_codex_apps_auth_elicitation;
pub use tool_call_flow::McpToolCallContext;
pub use tool_call_flow::McpToolCallHost;
pub use tool_call_flow::handle_mcp_tool_call;
pub use tool_call_metadata::McpToolMetadataLookupHost;
pub use tool_call_metadata::build_mcp_tool_approval_metadata;
pub use tool_call_metadata::connector_description_for_tool;
pub use tool_call_metadata::find_mcp_tool_info;
pub use tool_call_metadata::lookup_mcp_app_usage_metadata;
pub use tool_call_metadata::lookup_mcp_tool_metadata;
pub use tool_exposure::DIRECT_MCP_TOOL_EXPOSURE_THRESHOLD;
pub use tool_exposure::build_mcp_tool_exposure;

pub fn codex_apps_auth_provider(
    auth: Option<&RequestAuthSnapshot>,
) -> Option<SharedMcpAuthHeaderProvider> {
    auth.filter(|auth| auth.uses_codex_backend())
        .map(auth_provider_from_auth_snapshot)
        .map(|auth_provider| StaticMcpAuthHeaderProvider::shared(auth_provider.to_auth_headers()))
}

/// Live header provider for the host-owned codex_apps MCP child.
///
/// Unlike [`codex_apps_auth_provider`], which copies the token into a
/// `StaticMcpAuthHeaderProvider` at manager-build time, this reads the current
/// credential from the [`AuthRuntime`] on every request. The rmcp HTTP adapter
/// calls `to_auth_headers()` once per request, so a token refreshed by any path
/// (explicit login, explicit refresh, or the implicit `AuthRuntime::auth()`
/// refresh during turn assembly) is picked up on the very next request without
/// rebuilding the connection manager or restarting the child.
///
/// `to_auth_headers()` stays synchronous, lock-cheap, and network-free: it only
/// reads the runtime's already-cached snapshot (`auth_cached`), never triggering
/// a refresh. Refresh itself remains the responsibility of `auth()` callers.
#[derive(Debug)]
pub struct LiveMcpAuthHeaderProvider {
    auth_runtime: SharedAuthRuntime,
}

impl LiveMcpAuthHeaderProvider {
    pub fn shared(auth_runtime: SharedAuthRuntime) -> SharedMcpAuthHeaderProvider {
        Arc::new(Self { auth_runtime })
    }
}

impl mcp_service_api::McpAuthHeaderProvider for LiveMcpAuthHeaderProvider {
    fn to_auth_headers(&self) -> http::HeaderMap {
        match self.auth_runtime.auth_cached() {
            Some(snapshot) if snapshot.uses_codex_backend() => {
                auth_provider_from_auth_snapshot(&snapshot).to_auth_headers()
            }
            _ => http::HeaderMap::new(),
        }
    }
}

pub fn codex_apps_auth_context(auth: Option<&RequestAuthSnapshot>) -> Option<CodexAppsAuthContext> {
    auth.map(|auth| CodexAppsAuthContext {
        uses_codex_backend: auth.uses_codex_backend(),
        account_id: auth.account_id().map(ToOwned::to_owned),
        chatgpt_user_id: auth.chatgpt_user_id().map(ToOwned::to_owned),
        is_workspace_account: auth.is_workspace_account(),
    })
}

pub fn mcp_runtime_environment(
    environment: Arc<dyn ExecEnvironment>,
    local_environment: Arc<dyn ExecEnvironment>,
    fallback_cwd: PathBuf,
) -> McpRuntimeEnvironment {
    let local_http_client = local_environment.get_http_client();
    McpRuntimeEnvironment::new(McpRuntimeEnvironmentParams {
        remote_available: environment.is_remote(),
        remote_exec_backend: environment.get_exec_backend(),
        local_http_client,
        remote_http_client: environment.get_http_client(),
        fallback_cwd,
    })
}
