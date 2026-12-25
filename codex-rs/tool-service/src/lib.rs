mod context;
mod domains;
mod event_support;
mod output;
mod planning;
mod support;
mod tool_display;

use std::sync::Arc;
use std::sync::Weak;
use std::time::Instant;

use approval_service_api::ApprovalServiceApi;
use command_service_api::CommandServiceApi;
use goal_service_api::GoalServiceApi;
use mcp_service::McpServiceApi;
use permissions_service_api::PermissionsServiceApi;
use session_telemetry_api::SessionTelemetry;
use thread_service_api::PreToolUseHookOutcome;
use thread_service_api::ThreadContextCapability;
use tool_service_api::ToolOutput;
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

use crate::output::FunctionToolOutput;

fn updated_hook_command(
    updated_input: &serde_json::Value,
) -> Result<&str, FunctionCallError> {
    updated_input
        .get("command")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            FunctionCallError::RespondToModel(
                "hook returned updatedInput without string field `command`".to_string(),
            )
        })
}

fn pre_tool_use_payload(
    domain: domains::ToolDomain,
    call: &tool_service_api::ToolCall,
) -> Option<thread_service_api::PreToolUsePayload> {
    match domain {
        domains::ToolDomain::ApplyPatch => domains::apply_patch::pre_tool_use_payload(call),
        domains::ToolDomain::ExecCommand => domains::exec_command::pre_tool_use_payload(call),
        domains::ToolDomain::Mcp => domains::mcp::pre_tool_use_payload(call),
        _ => None,
    }
}

fn with_updated_hook_input(
    domain: domains::ToolDomain,
    call: tool_service_api::ToolCall,
    updated_input: serde_json::Value,
) -> Result<tool_service_api::ToolCall, FunctionCallError> {
    match domain {
        domains::ToolDomain::ApplyPatch => {
            domains::apply_patch::with_updated_hook_input(call, updated_input)
        }
        domains::ToolDomain::ExecCommand => {
            domains::exec_command::with_updated_hook_input(call, updated_input)
        }
        domains::ToolDomain::Mcp => domains::mcp::with_updated_hook_input(call, updated_input),
        _ => Err(FunctionCallError::RespondToModel(
            "tool does not support hook input rewriting".to_string(),
        )),
    }
}

pub struct ToolService {
    approval_api: Arc<dyn ApprovalServiceApi>,
    command_service_api: Arc<dyn CommandServiceApi>,
    goal_api: Arc<dyn GoalServiceApi>,
    mcp_service_api: Arc<dyn McpServiceApi>,
    permissions_api: Arc<dyn PermissionsServiceApi>,
    agent_runtime: Weak<dyn AgentToolRuntime>,
}

impl ToolService {
    pub fn new(
        approval_api: Arc<dyn ApprovalServiceApi>,
        command_service_api: Arc<dyn CommandServiceApi>,
        goal_api: Arc<dyn GoalServiceApi>,
        mcp_service_api: Arc<dyn McpServiceApi>,
        permissions_api: Arc<dyn PermissionsServiceApi>,
        agent_runtime: Weak<dyn AgentToolRuntime>,
    ) -> Self {
        Self {
            approval_api,
            command_service_api,
            goal_api,
            mcp_service_api,
            permissions_api,
            agent_runtime,
        }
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
        domains::model_visible_specs(Self::typed_request(request))
    }

    fn create_diff_consumer(
        &self,
        request: ToolDiffConsumerRequest<'_>,
    ) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
        let tool_request = Self::typed_request(request.tool);
        domains::create_diff_consumer(tool_request, request.tool_name)
    }

    fn tool_supports_parallel(&self, request: ToolParallelRequest<'_>) -> bool {
        let tool_request = Self::typed_request(request.tool);
        domains::supports_parallel(tool_request, request.call)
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
        let code_mode_nested_tool_specs = if matches!(domain, domains::ToolDomain::CodeMode)
            && domains::code_mode::requires_nested_tool_specs(&request.call)
        {
            Some(domains::model_visible_nested_specs(&tool_request))
        } else {
            None
        };
        let goal_api = Arc::clone(&self.goal_api);
        let approval_api = Arc::clone(&self.approval_api);
        let command_service_api = Arc::clone(&self.command_service_api);
        let mcp_service_api = Arc::clone(&self.mcp_service_api);
        let permissions_api = Arc::clone(&self.permissions_api);
        let session = Arc::clone(&tool_request.session);
        let approval_session = Arc::clone(&tool_request.approval_session);
        let turn = Arc::clone(&tool_request.turn);
        let dynamic_tools = if matches!(
            domain,
            domains::ToolDomain::Discovery | domains::ToolDomain::Function
        ) {
            tool_request.params.dynamic_tools.to_vec()
        } else {
            Vec::new()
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
        let call = request.call;
        let code_mode_host = request.code_mode_host;
        Box::pin(async move {
            let mut call = call;
            let tool_name = call.tool_name.clone();
            let started = Instant::now();
            let turn_turn = turn.as_ref()
                as &dyn thread_service_api::ThreadTurnCapability;
            session.record_tool_call_started(turn_turn).await;
            if let Some(pre_payload) = pre_tool_use_payload(domain, &call) {
                match session
                    .run_pre_tool_use_hooks_for_tool(
                        turn_turn,
                        call.call_id.clone(),
                        pre_payload,
                    )
                    .await
                {
                    PreToolUseHookOutcome::Blocked(message) => {
                        return Err(FunctionCallError::RespondToModel(message));
                    }
                    PreToolUseHookOutcome::Continue {
                        updated_input: Some(updated_input),
                    } => {
                        call = with_updated_hook_input(domain, call, updated_input)?;
                    }
                    PreToolUseHookOutcome::Continue {
                        updated_input: None,
                    } => {}
                }
            }
            let telemetry_tags = if matches!(domain, domains::ToolDomain::Mcp) {
                domains::mcp::telemetry_tags(
                    &call.tool_name,
                    mcp_tools.as_deref(),
                    deferred_mcp_tools.as_deref(),
                )
            } else {
                Vec::new()
            };
            let dispatch_call = call.clone();
            let result = match domain {
                domains::ToolDomain::Agent => {
                    domains::agent::dispatch(
                        Arc::clone(&session)
                            as Arc<dyn thread_service_api::ThreadContextCapability>,
                        self.agent_runtime()?,
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        display_item_id.clone(),
                        dispatch_call,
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
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::CodeMode => {
                    domains::code_mode::dispatch(
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        code_mode_host,
                        code_mode_nested_tool_specs.unwrap_or_default(),
                        display_item_id.clone(),
                        dispatch_call,
                        cancellation_token,
                    )
                    .await
                }
                domains::ToolDomain::CommandInteraction => {
                    domains::command_interaction::dispatch(
                        Arc::clone(&tool_request.session_command_interaction),
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::RuntimeState => {
                    domains::runtime_state::dispatch(
                        Arc::clone(&tool_request.session_command_state),
                        Arc::clone(&session),
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        display_item_id.clone(),
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::ImageGeneration => {
                    domains::image_generation::dispatch(
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        attempt_context,
                        cancellation_token,
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::Discovery => {
                    domains::discovery::dispatch(
                        &dynamic_tools,
                        mcp_tools.as_deref(),
                        deferred_mcp_tools.as_deref(),
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::Function => {
                    domains::function::dispatch(
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        dynamic_tools,
                        cancellation_token,
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::Goal => {
                    domains::goal::dispatch(
                        Arc::clone(&goal_api),
                        session.as_ref(),
                        turn.as_ref(),
                        dispatch_call,
                    )
                    .await
                }
                domains::ToolDomain::Model => {
                    domains::model::dispatch(
                        Arc::clone(&session) as Arc<dyn thread_service_api::ThreadContextCapability>,
                        self.agent_runtime()?,
                        Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                        display_item_id.clone(),
                        dispatch_call,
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
                        dispatch_call,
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
                        display_item_id.clone(),
                        dispatch_call,
                    )
                    .await
                }
                // An unrecognised tool name is a model mistake, not a runtime
                // fault: returning it to the model lets the turn continue with a
                // corrected call. Making this fatal killed whole turns whenever a
                // prompt or cached tool list still named a removed tool (for
                // example the plan tool deleted in bd1f159a5e).
                domains::ToolDomain::Legacy => Err(FunctionCallError::RespondToModel(format!(
                    "unknown tool `{}`: it is not available in this session",
                    dispatch_call.tool_name
                ))),
            }
            .await;

            let mut result = match result {
                Ok(result) => result,
                Err(error) => {
                    let telemetry = session.tool_dispatch_telemetry(turn_turn);
                    let base_tags = session.base_tool_result_tags(turn_turn);
                    let base_refs: Vec<(&str, &str)> = base_tags
                        .iter()
                        .map(|(key, value)| (*key, value.as_str()))
                        .collect::<Vec<_>>();
                    let extra_refs: Vec<(&str, &str)> = telemetry_tags
                        .iter()
                        .map(|(key, value)| (*key, value.as_str()))
                        .collect::<Vec<_>>();
                    let mut tags = base_refs;
                    tags.extend(extra_refs.iter().copied());
                    let payload = call.payload.log_payload();
                    telemetry.tool_result_with_tags(
                        call.tool_name.to_flat_name().as_ref(),
                        &call.call_id,
                        payload.as_ref(),
                        started.elapsed(),
                        /*success*/ false,
                        &error.to_string(),
                        &tags,
                        &extra_refs,
                    );
                    session
                        .emit_tool_read_metric(
                            turn_turn,
                            &tool_name,
                            &call.payload,
                            /*success*/ false,
                        )
                        .await;
                    return Err(error);
                }
            };

            if matches!(domain, domains::ToolDomain::Goal) {
                if let Some(session_capability) = tool_request.session_capability.upgrade() {
                    let _ = session_capability
                        .account_goal_mutation_completed(turn_turn)
                        .await;
                }
                let goal = goal_api
                    .get_thread_goal(session.as_ref())
                    .await
                    .map_err(FunctionCallError::RespondToModel)?;
                result.result = Box::new(domains::goal::tool_output_for_state(&tool_name, goal)?);
            }

            let success = result.result.success_for_logging();
            {
                let telemetry = session.tool_dispatch_telemetry(turn_turn);
                let base_tags = session.base_tool_result_tags(turn_turn);
                let base_refs: Vec<(&str, &str)> = base_tags
                    .iter()
                    .map(|(key, value)| (*key, value.as_str()))
                    .collect::<Vec<_>>();
                let extra_refs: Vec<(&str, &str)> = telemetry_tags
                    .iter()
                    .map(|(key, value)| (*key, value.as_str()))
                    .collect::<Vec<_>>();
                let mut tags = base_refs;
                tags.extend(extra_refs.iter().copied());
                let payload = call.payload.log_payload();
                telemetry.tool_result_with_tags(
                    call.tool_name.to_flat_name().as_ref(),
                    &call.call_id,
                    payload.as_ref(),
                    started.elapsed(),
                    success,
                    &result.result.log_preview(&result.payload),
                    &tags,
                    &extra_refs,
                );
            }
            session
                .emit_tool_read_metric(turn_turn, &tool_name, &call.payload, success)
                .await;

            if success {
                if let Some(post_payload) = result.post_tool_use_payload.take() {
                    let outcome = session
                        .run_post_tool_use_hooks_for_tool(turn_turn, post_payload)
                        .await;
                    if let Some(replacement_text) = outcome.replacement_text {
                        result.result = Box::new(FunctionToolOutput::from_text(
                            replacement_text,
                            /*success*/ None,
                        ));
                    }
                }
            }

            if !matches!(domain, domains::ToolDomain::Goal) {
                if let Some(session_capability) = tool_request.session_capability.upgrade() {
                    let _ = session_capability
                        .account_goal_tool_completed(turn_turn, &tool_name.name)
                        .await;
                }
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
    async fn host_injected_servers_reach_exec_without_config_entries() {
        // Regression guard for the host-injected exposure bug: browser and
        // computer_use are never in `config.mcp_servers`, so the exposure
        // decision must still mark them direct. This drives the real
        // `build_mcp_tool_exposure` (empty config) and feeds its direct bucket
        // into the tool-spec assembly to prove the tools land in `exec`.
        let codex_home = tempfile::tempdir().expect("temp dir");
        let config = config_service::ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .build()
            .await
            .expect("load default test config");
        assert!(
            config.mcp_servers.is_empty(),
            "test config must not declare any mcp server"
        );

        let mcp_tools = vec![
            mcp_tool_info_for_server(
                mcp_types::COMPUTER_USE_MCP_SERVER_NAME,
                "computer_observe",
                "mcp__computer_use__",
            ),
            mcp_tool_info_for_server(
                mcp_types::BROWSER_MCP_SERVER_NAME,
                "navigate",
                "mcp__morpheus_browser__",
            ),
        ];
        let exposure = mcp_service::build_mcp_tool_exposure(&mcp_tools, &config);
        assert_eq!(
            exposure.direct_tools.len(),
            mcp_tools.len(),
            "host-injected servers must be direct without config entries"
        );

        let specs = specs_for(/*freeform_exec_tool*/ true, &exposure.direct_tools, &[]).await;
        assert!(
            top_level_mcp_namespaces(&specs).is_empty(),
            "direct host-injected tools must move out of the top level"
        );
        let description = exec_description(&specs);
        assert!(
            description.contains("mcp__computer_use__computer_observe"),
            "exec must document computer_use tools: {description}"
        );
        assert!(
            description.contains("mcp__morpheus_browser__navigate"),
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
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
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
