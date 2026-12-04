mod context;
mod domains;
mod event_support;
mod output;
mod planning;
mod support;
mod tool_display;

use std::sync::Arc;
use std::sync::Weak;

use approval_service_api::ApprovalServiceApi;
use workflow_api::WorkflowApi;
use command_service_api::CommandServiceApi;
use goal_service_api::GoalServiceApi;
use mcp_service_api::McpServiceApi;
use permissions_service_api::PermissionsServiceApi;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCallOutcome;
use tool_service_api::ToolDiffConsumerRequest;
use tool_service_api::ToolDispatchRequest;
use tool_service_api::ToolParallelRequest;
use tool_service_api::ToolServiceApi;
use tool_service_api::ToolServiceFuture;
use tool_service_api::ToolSpecRequest;

use context::TypedToolSpecRequest;
pub use domains::agent::AgentToolRuntime;
pub(crate) use planning::*;

pub struct ToolService {
    approval_api: Arc<dyn ApprovalServiceApi>,
    command_service_api: Arc<dyn CommandServiceApi>,
    goal_api: Arc<dyn GoalServiceApi>,
    mcp_service_api: Arc<dyn McpServiceApi>,
    permissions_api: Arc<dyn PermissionsServiceApi>,
    workflow_api: Arc<dyn WorkflowApi>,
    agent_runtime: Weak<dyn AgentToolRuntime>,
    host_lifecycle_runtime: Option<Arc<dyn HostLifecycleToolRuntime>>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostRelaunchRequest {
    pub request_id: String,
    pub reason: Option<String>,
    pub requested_by_thread_id: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostRelaunchResult {
    pub request_id: String,
    pub status: HostRelaunchStatus,
    pub accepted: bool,
    pub restarting: bool,
    pub message: String,
    pub reason: Option<String>,
    pub resume_strategy: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HostRelaunchStatus {
    Accepted,
    Unsupported,
    Failed,
}

pub trait HostLifecycleToolRuntime: Send + Sync + 'static {
    fn request_client_relaunch<'a>(
        &'a self,
        request: HostRelaunchRequest,
    ) -> tool_service_api::ToolServiceFuture<'a, HostRelaunchResult>;
}

impl ToolService {
    pub fn new(
        approval_api: Arc<dyn ApprovalServiceApi>,
        command_service_api: Arc<dyn CommandServiceApi>,
        goal_api: Arc<dyn GoalServiceApi>,
        mcp_service_api: Arc<dyn McpServiceApi>,
        permissions_api: Arc<dyn PermissionsServiceApi>,
        workflow_api: Arc<dyn WorkflowApi>,
        agent_runtime: Weak<dyn AgentToolRuntime>,
    ) -> Self {
        Self::new_with_host_lifecycle(
            approval_api,
            command_service_api,
            goal_api,
            mcp_service_api,
            permissions_api,
            workflow_api,
            agent_runtime,
            None,
        )
    }

    pub fn new_with_host_lifecycle(
        approval_api: Arc<dyn ApprovalServiceApi>,
        command_service_api: Arc<dyn CommandServiceApi>,
        goal_api: Arc<dyn GoalServiceApi>,
        mcp_service_api: Arc<dyn McpServiceApi>,
        permissions_api: Arc<dyn PermissionsServiceApi>,
        workflow_api: Arc<dyn WorkflowApi>,
        agent_runtime: Weak<dyn AgentToolRuntime>,
        host_lifecycle_runtime: Option<Arc<dyn HostLifecycleToolRuntime>>,
    ) -> Self {
        Self {
            approval_api,
            command_service_api,
            goal_api,
            mcp_service_api,
            permissions_api,
            workflow_api,
            agent_runtime,
            host_lifecycle_runtime,
        }
    }

    fn host_lifecycle_runtime(&self) -> Option<Arc<dyn HostLifecycleToolRuntime>> {
        self.host_lifecycle_runtime.clone()
    }

    fn agent_runtime(&self) -> Result<Arc<dyn AgentToolRuntime>, FunctionCallError> {
        self.agent_runtime.upgrade().ok_or_else(|| {
            FunctionCallError::Fatal("tool service thread service api is unavailable".to_string())
        })
    }

    fn typed_request<'a>(request: ToolSpecRequest<'a>) -> TypedToolSpecRequest<'a> {
        TypedToolSpecRequest::from_request(request)
    }
}

impl ToolServiceApi for ToolService {
    fn model_visible_specs(&self, request: ToolSpecRequest<'_>) -> Vec<tool_service_api::ToolSpec> {
        domains::model_visible_specs(self, Self::typed_request(request))
    }

    fn create_diff_consumer(
        &self,
        request: ToolDiffConsumerRequest<'_>,
    ) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
        let tool_request = Self::typed_request(request.tool);
        domains::create_diff_consumer(self, tool_request, request.tool_name)
    }

    fn tool_supports_parallel(&self, request: ToolParallelRequest<'_>) -> bool {
        let tool_request = Self::typed_request(request.tool);
        domains::supports_parallel(self, tool_request, request.call)
    }

    fn tool_is_terminal_control(&self, request: ToolParallelRequest<'_>) -> bool {
        let tool_request = Self::typed_request(request.tool);
        matches!(
            domains::classify_tool_name(&tool_request, &request.call.tool_name),
            domains::ToolDomain::HostLifecycle
        )
    }

    fn dispatch_tool(
        &self,
        request: ToolDispatchRequest<'_>,
    ) -> ToolServiceFuture<'_, Result<ToolCallOutcome, FunctionCallError>> {
        tool_display::dispatch(self, request)
    }
}

impl ToolService {
    fn dispatch_tool_inner(
        &self,
        request: ToolDispatchRequest<'_>,
    ) -> ToolServiceFuture<'_, Result<ToolCallOutcome, FunctionCallError>> {
        let tool_request = Self::typed_request(request.tool);
        let domain = domains::classify_tool_name(&tool_request, &request.call.tool_name);
        if matches!(domain, domains::ToolDomain::Workflow) {
            let workflow_api = Arc::clone(&self.workflow_api);
            let turn = Arc::clone(&tool_request.turn);
            let call = request.call;
            return Box::pin(async move {
                domains::workflow::dispatch(workflow_api, turn, call)
                    .await
                    .map(ToolCallOutcome::ReturnToModel)
            });
        }
        let code_mode_nested_tool_specs = if matches!(domain, domains::ToolDomain::CodeMode)
            && domains::code_mode::requires_nested_tool_specs(&request.call)
        {
            Some(domains::model_visible_nested_specs(&tool_request))
        } else {
            None
        };
        let extension_executor = if matches!(domain, domains::ToolDomain::Extension) {
            Some(domains::extension::resolve_executor(
                &tool_request,
                &request.call.tool_name,
            ))
        } else {
            None
        };
        let goal_api = Arc::clone(&self.goal_api);
        let approval_api = Arc::clone(&self.approval_api);
        let command_service_api = Arc::clone(&self.command_service_api);
        let mcp_service_api = Arc::clone(&self.mcp_service_api);
        let permissions_api = Arc::clone(&self.permissions_api);
        let host_lifecycle_runtime = self.host_lifecycle_runtime();
        let current_agent_path = if matches!(domain, domains::ToolDomain::HostLifecycle) {
            tool_request.current_agent_path.clone()
        } else {
            None
        };
        let session = Arc::clone(&tool_request.session);
        let approval_session = Arc::clone(&tool_request.approval_session);
        let turn = Arc::clone(&tool_request.turn);
        let request_user_input_available_modes = if matches!(domain, domains::ToolDomain::Function)
            && request.call.tool_name.name == "request_user_input"
        {
            tool_request.config.request_user_input_available_modes.clone()
        } else {
            Vec::new()
        };
        let dynamic_tools = if matches!(
            domain,
            domains::ToolDomain::Discovery | domains::ToolDomain::Function
        ) {
            tool_request.params.dynamic_tools.to_vec()
        } else {
            Vec::new()
        };
        let discoverable_tools = if matches!(domain, domains::ToolDomain::Discovery) {
            tool_request
                .params
                .discoverable_tools
                .map(<[tool_service_api::DiscoverableTool]>::to_vec)
        } else {
            None
        };
        let mcp_tools = if matches!(
            domain,
            domains::ToolDomain::Discovery | domains::ToolDomain::Mcp
        ) {
            tool_request
                .params
                .mcp_tools
                .map(<[mcp_types::ToolInfo]>::to_vec)
        } else {
            None
        };
        let deferred_mcp_tools = if matches!(
            domain,
            domains::ToolDomain::Discovery | domains::ToolDomain::Mcp
        ) {
            tool_request
                .params
                .deferred_mcp_tools
                .map(<[mcp_types::ToolInfo]>::to_vec)
        } else {
            None
        };
        let cancellation_token = request.cancellation_token;
        let attempt_context = request.attempt_context;
        let tracker = request.tracker;
        let display_item_id = request.display_item_id;
        let host_lifecycle_direct =
            matches!(request.source, tool_service_api::ToolCallSource::Direct);
        let call = request.call;
        let code_mode_host = request.code_mode_host;
        Box::pin(async move {
            let tool_name = call.tool_name.clone();
            let result = match domain {
                domains::ToolDomain::Agent => {
                    domains::agent::dispatch(
                        Arc::clone(&session)
                            as Arc<dyn thread_service_api::ThreadContextCapability>,
                        self.agent_runtime()?,
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::ApplyPatch => {
                    domains::apply_patch::dispatch(
                        Arc::clone(&approval_api),
                        Arc::clone(&approval_session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        tracker,
                        display_item_id,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::CodeMode => {
                    domains::code_mode::dispatch(
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        code_mode_host,
                        code_mode_nested_tool_specs.unwrap_or_default(),
                        call,
                        cancellation_token,
                    )
                    .await
                }
                domains::ToolDomain::CommandInteraction => {
                    domains::command_interaction::dispatch(
                        Arc::clone(&tool_request.session_command_interaction),
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::RuntimeState => {
                    domains::runtime_state::dispatch(
                        Arc::clone(&tool_request.session_command_state),
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::HostLifecycle => {
                    if !host_lifecycle_direct {
                        return Err(FunctionCallError::RespondToModel(
                            "request_runtime_restart is a terminal control action and must be called directly".to_string(),
                        ));
                    }
                    let outcome = domains::host_lifecycle::dispatch(
                        current_agent_path,
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        host_lifecycle_runtime,
                        call,
                    )
                    .await?;
                    if let Some(session_capability) = tool_request.session_capability.upgrade() {
                        let _ = session_capability
                            .account_goal_tool_completed(turn.as_ref(), &tool_name.name)
                            .await;
                    }
                    return Ok(outcome);
                }
                domains::ToolDomain::ImageGeneration => {
                    domains::image_generation::dispatch(
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        attempt_context,
                        cancellation_token,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Discovery => {
                    domains::discovery::dispatch(
                        Arc::clone(&session)
                            as Arc<dyn thread_service_api::ThreadContextCapability>,
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        &dynamic_tools,
                        mcp_tools.as_deref(),
                        deferred_mcp_tools.as_deref(),
                        discoverable_tools.as_deref(),
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Extension => {
                    let Some(extension_executor) = extension_executor else {
                        return Err(FunctionCallError::Fatal(
                            "extension route executor missing".to_string(),
                        ));
                    };
                    domains::extension::dispatch(
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        extension_executor?,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Function => {
                    domains::function::dispatch(
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        request_user_input_available_modes,
                        dynamic_tools,
                        cancellation_token,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Goal => {
                    domains::goal::dispatch(
                        Arc::clone(&goal_api),
                        session.as_ref(),
                        turn.as_ref(),
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Mcp => {
                    domains::mcp::dispatch(
                        Arc::clone(&approval_session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        mcp_service_api,
                        mcp_tools.as_deref(),
                        deferred_mcp_tools.as_deref(),
                        call,
                    )
                    .await
                }
                domains::ToolDomain::ExecCommand => {
                    domains::exec_command::dispatch(
                        Arc::clone(&approval_api),
                        Arc::clone(&command_service_api),
                        Arc::clone(&permissions_api),
                        Arc::clone(&approval_session),
                        Arc::clone(&session)
                            as Arc<dyn thread_service_api::ThreadContextCapability>,
                        Arc::clone(&tool_request.session_command_state),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        tracker,
                        display_item_id,
                        call,
                    )
                    .await
                }
                domains::ToolDomain::Workflow => unreachable!("workflow handled above"),
                // An unrecognised tool name is a model mistake, not a runtime
                // fault: returning it to the model lets the turn continue with a
                // corrected call. Making this fatal killed whole turns whenever a
                // prompt or cached tool list still named a removed tool (for
                // example the plan tool deleted in bd1f159a5e).
                domains::ToolDomain::Legacy => Err(FunctionCallError::RespondToModel(format!(
                    "unknown tool `{}`: it is not available in this session",
                    call.tool_name
                ))),
            }?;

            if let Some(session_capability) = tool_request.session_capability.upgrade() {
                let _ = if matches!(domain, domains::ToolDomain::Goal) {
                    session_capability
                        .account_goal_mutation_completed(turn.as_ref())
                        .await
                } else {
                    session_capability
                        .account_goal_tool_completed(turn.as_ref(), &tool_name.name)
                        .await
                };
            }

            let mut result = result;
            if matches!(domain, domains::ToolDomain::Goal) {
                let goal = goal_api
                    .get_thread_goal(session.as_ref())
                    .await
                    .map_err(FunctionCallError::RespondToModel)?;
                result.result = Box::new(domains::goal::tool_output_for_state(&tool_name, goal)?);
            }

            Ok(ToolCallOutcome::ReturnToModel(result))
        })
    }
}

#[cfg(test)]
mod dispatch_inventory_tests {
    use super::*;
    use serde_json::json;
    use tool_service_api::ToolPayload;

    fn mcp_tool_info(name: &str, namespace: &str) -> mcp_types::ToolInfo {
        mcp_types::ToolInfo {
            server_name: "example".into(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: name.into(),
            callable_namespace: namespace.into(),
            namespace_description: None,
            tool: mcp_types::McpTool::new(
                name,
                "example MCP tool",
                json!({"type": "object", "properties": {}}),
            ),
            connector_id: None,
            connector_name: None,
            plugin_display_names: Vec::new(),
        }
    }

    fn mcp_tool_info_for_server(
        server_name: &str,
        name: &str,
        namespace: &str,
    ) -> mcp_types::ToolInfo {
        mcp_types::ToolInfo {
            server_name: server_name.into(),
            ..mcp_tool_info(name, namespace)
        }
    }

    fn top_level_mcp_namespaces(specs: &[tool_service_api::ToolSpec]) -> Vec<String> {
        specs
            .iter()
            .filter_map(|spec| match spec {
                tool_service_api::ToolSpec::Namespace(namespace)
                    if namespace.name.starts_with("mcp__") =>
                {
                    Some(namespace.name.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn exec_description(specs: &[tool_service_api::ToolSpec]) -> String {
        specs
            .iter()
            .find_map(|spec| match spec {
                tool_service_api::ToolSpec::Freeform(tool) if tool.name == "exec" => {
                    Some(tool.description.clone())
                }
                _ => None,
            })
            .expect("exec tool must be present")
    }

    async fn specs_for(
        freeform_exec_tool: bool,
        direct: &[mcp_types::ToolInfo],
        deferred: &[mcp_types::ToolInfo],
    ) -> Vec<tool_service_api::ToolSpec> {
        let (session, turn, runtime) =
            thread_service::test_support::make_session_and_context_with_native_runtime(
                None,
                |_| {},
            )
            .await;
        let agent: Arc<dyn AgentToolRuntime> = runtime.clone();
        let workflow: Arc<dyn workflow::WorkflowThreadRuntime> = runtime;
        let mut config = thread_service::test_support::code_mode_tool_spec_request(&session, &turn)
            .config
            .clone();
        config.environment_mode = tool_config::ToolEnvironmentMode::Single;
        config.freeform_exec_tool = freeform_exec_tool;
        let mut request = thread_service::test_support::code_mode_tool_spec_request(&session, &turn);
        request.config = &config;
        request.params.mcp_tools = Some(direct);
        request.params.deferred_mcp_tools = Some(deferred);
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
            Arc::new(workflow::WorkflowService::new(
                turn.config.codex_home.clone(),
                Arc::downgrade(&workflow),
            )),
            Arc::downgrade(&agent),
        );
        service.model_visible_specs(request)
    }

    #[tokio::test]
    async fn exec_available_moves_direct_mcp_tools_out_of_top_level_and_documents_them() {
        let direct = [mcp_tool_info("alpha", "mcp__example__")];
        let specs = specs_for(/*freeform_exec_tool*/ true, &direct, &[]).await;

        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "direct MCP tools must not stay in the top-level tool list: {specs:?}"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("mcp__example__alpha"),
            "exec must document the removed direct MCP tool: {description}"
        );
    }

    #[tokio::test]
    async fn exec_unavailable_keeps_direct_mcp_tools_at_top_level() {
        let direct = [mcp_tool_info("alpha", "mcp__example__")];
        let specs = specs_for(/*freeform_exec_tool*/ false, &direct, &[]).await;

        assert_eq!(
            top_level_mcp_namespaces(&specs),
            vec!["mcp__example__".to_string()],
            "non-freeform providers must keep MCP tools top-level"
        );
        assert!(
            !specs
                .iter()
                .any(|spec| matches!(spec, tool_service_api::ToolSpec::Freeform(tool) if tool.name == "exec")),
            "exec must not be exposed when the provider lacks free-form tools"
        );
    }

    #[tokio::test]
    async fn deferred_mcp_tools_do_not_appear_in_top_level_or_exec() {
        let deferred = [mcp_tool_info("beta", "mcp__example__")];
        let specs = specs_for(/*freeform_exec_tool*/ true, &[], &deferred).await;

        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "deferred MCP tools must not be rendered as top-level specs"
        );
        let description = exec_description(&specs);
        assert!(
            !description.contains("mcp__example__beta"),
            "deferred MCP tools must not be documented inside exec either: {description}"
        );
    }

    #[tokio::test]
    async fn computer_use_mcp_tools_move_into_exec_like_any_other_server() {
        let computer_use = [mcp_tool_info_for_server(
            mcp_types::COMPUTER_USE_MCP_SERVER_NAME,
            "computer_observe",
            "mcp__computer_use__",
        )];
        let specs = specs_for(/*freeform_exec_tool*/ true, &computer_use, &[]).await;

        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "computer-use tools no longer stay top-level; they move into exec"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("mcp__computer_use__computer_observe"),
            "exec must document computer-use tools: {description}"
        );
    }

    #[tokio::test]
    async fn browser_mcp_tools_move_into_exec_like_any_other_server() {
        let browser = [mcp_tool_info_for_server(
            mcp_types::BROWSER_MCP_SERVER_NAME,
            "n",
            "mcp__morpheus_browser__",
        )];
        let specs = specs_for(/*freeform_exec_tool*/ true, &browser, &[]).await;

        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "browser tools no longer stay top-level; they move into exec"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("mcp__morpheus_browser__n"),
            "exec must document browser tools: {description}"
        );
    }

    #[tokio::test]
    async fn mixed_namespace_documents_direct_only_and_drops_deferred() {
        let direct = [mcp_tool_info("direct_tool", "mcp__example__")];
        let deferred = [mcp_tool_info("deferred_tool", "mcp__example__")];
        let specs = specs_for(/*freeform_exec_tool*/ true, &direct, &deferred).await;

        // Under code mode direct tools move into the exec description; the
        // deferred tool appears nowhere as a concrete spec.
        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "neither direct (moved into exec) nor deferred tools stay top-level"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("mcp__example__direct_tool"),
            "exec documents the direct tool"
        );
        assert!(
            !description.contains("mcp__example__deferred_tool"),
            "exec must not document deferred tools"
        );
    }

    #[tokio::test]
    async fn exec_available_without_mcp_tools_keeps_template_only_description() {
        let specs = specs_for(/*freeform_exec_tool*/ true, &[], &[]).await;

        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "no MCP tools means no MCP namespaces"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("Run JavaScript code to orchestrate/compose tool calls"),
            "exec description keeps its base template"
        );
        assert!(
            !description.contains("### `mcp__"),
            "no MCP tool sections are rendered without MCP tools: {description}"
        );
    }

    #[tokio::test]
    async fn deferred_tools_emit_tool_search_even_without_provider_search_support() {
        // `tool_search` must not depend on the provider's `supports_search_tool`
        // capability. Deferred tools always advertise a searchable server
        // catalog so the model can load them.
        let deferred = [mcp_tool_info("beta", "mcp__example__")];
        let specs = specs_for(/*freeform_exec_tool*/ true, &[], &deferred).await;
        let has_tool_search = specs.iter().any(|spec| {
            matches!(spec, tool_service_api::ToolSpec::ToolSearch { .. })
        });
        assert!(
            has_tool_search,
            "deferred MCP tools must always emit tool_search: {specs:?}"
        );
    }

    #[tokio::test]
    async fn exec_unavailable_keeps_always_exposure_tools_top_level() {
        // Without code mode (exec unavailable), a direct/Always-exposed MCP tool
        // stays top-level with its full schema.
        let direct = [mcp_tool_info_for_server(
            mcp_types::BROWSER_MCP_SERVER_NAME,
            "n",
            "mcp__morpheus_browser__",
        )];
        let specs = specs_for(/*freeform_exec_tool*/ false, &direct, &[]).await;

        assert_eq!(
            top_level_mcp_namespaces(&specs),
            vec!["mcp__morpheus_browser__".to_string()],
            "non-code-mode providers keep direct MCP tools top-level"
        );
        assert!(
            !specs
                .iter()
                .any(|spec| matches!(spec, tool_service_api::ToolSpec::Freeform(tool) if tool.name == "exec")),
            "exec must not be exposed when the provider lacks free-form tools"
        );
    }



    #[tokio::test]
    async fn consumers_keep_complete_owned_inventory_snapshots_and_empty_presence() {
        let (session, turn, runtime) =
            thread_service::test_support::make_session_and_context_with_native_runtime(
                None,
                |_| {},
            )
            .await;
        let agent: Arc<dyn AgentToolRuntime> = runtime.clone();
        let workflow: Arc<dyn workflow::WorkflowThreadRuntime> = runtime;
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
            Arc::new(workflow::WorkflowService::new(
                turn.config.codex_home.clone(),
                Arc::downgrade(&workflow),
            )),
            Arc::downgrade(&agent),
        );
        let mut spec =
            thread_service::test_support::code_mode_tool_spec_request(&session, &turn);
        spec.params.mcp_tools = None;
        spec.params.deferred_mcp_tools = None;
        let absent = domains::mcp::specs(&ToolService::typed_request(spec.clone())).len();
        spec.params.mcp_tools = Some(&[]);
        assert_eq!(
            domains::mcp::specs(&ToolService::typed_request(spec.clone())).len(),
            absent + 3,
        );
        for deferred in [false, true] {
            for index in 0..2 {
                let mut inventory = (0..2)
                    .map(|i| mcp_types::ToolInfo {
                        server_name: "inventory-test".into(),
                        supports_parallel_tool_calls: false,
                        server_origin: None,
                        callable_name: format!("tool_{i}"),
                        callable_namespace: "inventory_test".into(),
                        namespace_description: None,
                        tool: mcp_types::McpTool::new(
                            format!("tool_{i}"),
                            "inventory snapshot test",
                            json!({"type":"object","properties":{}}),
                        ),
                        connector_id: None,
                        connector_name: None,
                        plugin_display_names: Vec::new(),
                    })
                    .collect::<Vec<_>>();
                let mut request = spec.clone();
                request.params.mcp_tools = Some(if deferred { &[] } else { &inventory });
                request.params.deferred_mcp_tools =
                    Some(if deferred { &inventory } else { &[] });
                let future = service.dispatch_tool_inner(dispatch_request(
                    request,
                    inventory[index].canonical_tool_name(),
                    ToolPayload::Custom { input: "{}".into() },
                ));
                inventory.clear();
                assert!(matches!(
                    future.await,
                    Err(FunctionCallError::RespondToModel(message))
                        if message == "mcp handler received unsupported payload"
                ));
            }
        }
        for index in 0..2 {
            let mut dynamic = (0..2)
                .map(|i| protocol::dynamic_tools::DynamicToolSpec {
                    name: format!("dynamic_inventory_{i}"),
                    description: "inventory snapshot test".into(),
                    input_schema: json!({"type":"object","properties":{}}),
                    defer_loading: false,
                    namespace: None,
                })
                .collect::<Vec<_>>();
            let name = tool_service_api::ToolName::new(None, dynamic[index].name.clone());
            let mut request = spec.clone();
            request.params.dynamic_tools = &dynamic;
            let future = service.dispatch_tool_inner(dispatch_request(
                request,
                name,
                ToolPayload::Function { arguments: "{".into() },
            ));
            dynamic.clear();
            assert!(matches!(future.await, Err(FunctionCallError::RespondToModel(_))));
        }
    }

    fn dispatch_request(
        tool: ToolSpecRequest<'_>,
        tool_name: tool_service_api::ToolName,
        payload: ToolPayload,
    ) -> ToolDispatchRequest<'_> {
        ToolDispatchRequest {
            tool,
            attempt_context: model_service_api::unavailable_model_attempt_context(),
            cancellation_token: tokio_util::sync::CancellationToken::new(),
            tracker: Arc::new(tokio::sync::Mutex::new(
                thread_service_api::TurnDiffTracker::new(),
            )),
            call: tool_service_api::ToolCall {
                call_id: "inventory-snapshot".into(),
                tool_name,
                payload,
            },
            display_item_id: "inventory-snapshot".into(),
            source: tool_service_api::ToolCallSource::Direct,
            code_mode_host: None,
        }
    }
}
