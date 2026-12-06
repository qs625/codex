use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use approval_service_api::ApprovalSessionCapability;
use config_service::Config;
use connectors_api::AppInfo;
use exec_server_api::ExecEnvironment;
use mcp_service_api::McpAppUsageMetadata;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_service_api::McpConnectionRuntimeStart;
use mcp_service_api::McpConnectionRuntimeStartRequest;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_service_api::McpRuntimeFuture;
use mcp_service_api::McpToolCallOutcome;
use mcp_service_api::McpToolExposure;
use mcp_types::EffectiveMcpServer;
use mcp_types::ElicitationResponse;
use mcp_types::ElicitationReviewRequest;
use mcp_types::ElicitationReviewerHandle;
use mcp_types::McpServerElicitationRequestParams;
use mcp_types::McpToolApprovalMetadata;
use mcp_types::ToolPluginProvenance;
use openai_files_api::OpenAiFileUploader;
use plugin_service_api::PluginRuntime;
use protocol::mcp::ListResourceTemplatesResult;
use protocol::mcp::ListResourcesResult;
use protocol::mcp::PaginatedRequestParams;
use protocol::mcp::ReadResourceRequestParams;
use protocol::mcp::ReadResourceResult;
use protocol::mcp::RequestId;
use protocol::mcp::Resource;
use protocol::mcp::ResourceTemplate;
use protocol::protocol::McpServerRefreshConfig;
use skill_service_api::SkillMetadata;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadRuntimeCapability;
use thread_service_api::ThreadTurnCapability;
use tokio_util::sync::CancellationToken;
use tool_config::ToolsConfig;
use tool_service_api::DiscoverableTool;

/// Global MCP service API consumed by tool-service.
pub trait McpServiceApi: Send + Sync + 'static {
    fn list_accessible_connectors(
        &self,
        all_mcp_tools: &[mcp_types::ToolInfo],
        config: &Config,
    ) -> Vec<AppInfo>;

    fn list_available_connectors<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        all_mcp_tools: &'a [mcp_types::ToolInfo],
        config: &'a Config,
    ) -> McpRuntimeFuture<'a, Vec<AppInfo>>;

    fn list_discoverable_tools<'a>(
        &self,
        turn: &'a dyn ThreadTurnCapability,
        plugin_runtime: &'a dyn PluginRuntime,
        accessible_connectors: &'a [AppInfo],
        config: &'a Config,
        tool_suggest_enabled: bool,
    ) -> McpRuntimeFuture<'a, Result<Vec<DiscoverableTool>, String>>;

    fn build_tool_exposure(
        &self,
        all_mcp_tools: &[mcp_types::ToolInfo],
        connectors: Option<&[AppInfo]>,
        explicitly_enabled_connectors: &[AppInfo],
        config: &Config,
        tools_config: &ToolsConfig,
    ) -> McpToolExposure;

    fn maybe_prompt_and_install_mcp_dependencies<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
        turn: &'a dyn ThreadTurnCapability,
        config: &'a Config,
        cancellation_token: &'a CancellationToken,
        mentioned_skills: &'a [SkillMetadata],
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
    ) -> McpRuntimeFuture<'a, ()>;

    fn lookup_app_usage_metadata(
        &self,
        all_mcp_tools: &[mcp_types::ToolInfo],
        server: &str,
        tool_name: &str,
    ) -> Option<McpAppUsageMetadata>;

    fn configured_servers<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
    ) -> McpRuntimeFuture<'a, HashMap<String, config_service::McpServerConfig>>;

    fn effective_servers<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
        auth_context: Option<&'a mcp_types::AppsAuthContext>,
    ) -> McpRuntimeFuture<'a, HashMap<String, EffectiveMcpServer>>;

    fn tool_plugin_provenance<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
    ) -> McpRuntimeFuture<'a, ToolPluginProvenance>;

    fn list_accessible_and_enabled_connectors(
        &self,
        all_mcp_tools: &[mcp_types::ToolInfo],
        config: &Config,
    ) -> Vec<AppInfo>;

    fn fetch_accessible_connectors<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
        auth_snapshot: Option<&'a auth_types::RequestAuthSnapshot>,
        environment_provider: &'a dyn exec_server_api::ExecEnvironmentProvider,
        mcp_auth_runtime: &'a dyn McpAuthRuntime,
        mcp_connection_runtime_factory: &'a dyn McpConnectionRuntimeFactory,
    ) -> McpRuntimeFuture<'a, anyhow::Result<Vec<AppInfo>>>;

    fn app_tool_policy(
        &self,
        config: &Config,
        metadata: Option<&mcp_types::McpToolApprovalMetadata>,
        tool_name: &str,
    ) -> thread_service_api::ThreadAppToolPolicy;

    fn list_cached_accessible_connectors<'a>(
        &self,
        config: &'a Config,
        auth_snapshot: Option<&'a auth_types::RequestAuthSnapshot>,
    ) -> McpRuntimeFuture<'a, Option<Vec<AppInfo>>>;

    fn refresh_accessible_connectors_cache(
        &self,
        config: &Config,
        connector_auth_context: Option<&mcp_types::AppsAuthContext>,
        mcp_tools: &[mcp_types::ToolInfo],
    );

    fn codex_apps_auth_context(
        &self,
        auth: Option<&auth_types::RequestAuthSnapshot>,
    ) -> Option<mcp_types::AppsAuthContext>;

    fn build_runtime_environment(
        &self,
        environment: Arc<dyn ExecEnvironment>,
        local_environment: Arc<dyn ExecEnvironment>,
        fallback_cwd: PathBuf,
    ) -> McpRuntimeEnvironment;

    fn start_connection_runtime<'a>(
        &self,
        factory: &'a dyn McpConnectionRuntimeFactory,
        request: McpConnectionRuntimeStartRequest,
    ) -> McpRuntimeFuture<'a, McpConnectionRuntimeStart>;

    fn review_guardian_elicitation<'a>(
        &self,
        session: Arc<dyn ApprovalSessionCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        request: ElicitationReviewRequest,
    ) -> McpRuntimeFuture<'a, anyhow::Result<Option<ElicitationResponse>>>;

    fn rewrite_tool_arguments_for_openai_files<'a>(
        &self,
        uploader: &'a dyn OpenAiFileUploader,
        auth: Option<&'a auth_types::RequestAuthSnapshot>,
        chatgpt_base_url: &'a str,
        turn: &'a dyn ThreadRuntimeCapability,
        arguments_value: Option<serde_json::Value>,
        openai_file_input_params: Option<&'a [String]>,
    ) -> McpRuntimeFuture<'a, Result<Option<serde_json::Value>, String>>;

    fn custom_tool_approval_mode<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
        server: &'a str,
        tool_name: &'a str,
    ) -> McpRuntimeFuture<'a, config_types::AppToolApproval>;

    fn persist_codex_app_tool_approval<'a>(
        &self,
        config: &'a Config,
        connector_id: &'a str,
        tool_name: &'a str,
    ) -> McpRuntimeFuture<'a, anyhow::Result<()>>;

    fn persist_non_app_mcp_tool_approval<'a>(
        &self,
        plugin_runtime: &'a dyn PluginRuntime,
        config: &'a Config,
        server: &'a str,
        tool_name: &'a str,
    ) -> McpRuntimeFuture<'a, anyhow::Result<()>>;

    fn request_server_elicitation<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
        turn: &'a dyn ThreadTurnCapability,
        request_id: RequestId,
        params: McpServerElicitationRequestParams,
    ) -> McpRuntimeFuture<'a, Option<ElicitationResponse>>;

    fn resolve_elicitation<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
        server_name: String,
        request_id: RequestId,
        response: ElicitationResponse,
    ) -> McpRuntimeFuture<'a, Result<(), String>>;

    fn refresh_servers_if_requested<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
        turn: &'a dyn ThreadTurnCapability,
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
    ) -> McpRuntimeFuture<'a, ()>;

    fn queue_server_refresh<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
        refresh_config: McpServerRefreshConfig,
    ) -> McpRuntimeFuture<'a, ()>;

    fn cancel_startup<'a>(
        &self,
        session: &'a dyn ThreadContextCapability,
    ) -> McpRuntimeFuture<'a, ()>;

    fn lookup_tool_metadata<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        server: &'a str,
        tool_name: &'a str,
    ) -> McpRuntimeFuture<'a, Option<McpToolApprovalMetadata>>;

    #[allow(clippy::too_many_arguments)]
    fn call_tool<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        approval_session: Arc<dyn ApprovalSessionCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
        server: String,
        tool_name: String,
        hook_tool_name: String,
        arguments: String,
    ) -> McpRuntimeFuture<'a, McpToolCallOutcome>;

    fn list_resources<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
        server: &'a str,
        params: Option<PaginatedRequestParams>,
    ) -> McpRuntimeFuture<'a, Result<ListResourcesResult, String>>;

    fn list_all_resources<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
    ) -> McpRuntimeFuture<'a, HashMap<String, Vec<Resource>>>;

    fn list_resource_templates<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
        server: &'a str,
        params: Option<PaginatedRequestParams>,
    ) -> McpRuntimeFuture<'a, Result<ListResourceTemplatesResult, String>>;

    fn list_all_resource_templates<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
    ) -> McpRuntimeFuture<'a, HashMap<String, Vec<ResourceTemplate>>>;

    fn read_resource<'a>(
        &self,
        session: Arc<dyn ThreadContextCapability>,
        turn: Arc<dyn ThreadRuntimeCapability>,
        call_id: String,
        server: &'a str,
        params: ReadResourceRequestParams,
    ) -> McpRuntimeFuture<'a, Result<ReadResourceResult, String>>;
}
