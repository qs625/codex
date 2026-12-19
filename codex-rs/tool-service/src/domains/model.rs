use std::sync::Arc;

use crate::planning::ToolSpec;
use crate::planning::create_list_models_tool;
use crate::planning::create_set_model_tool;
use protocol::protocol::BuiltinToolCallStatus;
use protocol::protocol::EventMsg;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadModelCatalogEntry;
use thread_service_api::ThreadModelSelection;
use thread_service_api::ThreadRuntimeCapability;
use thread_service_api::ThreadTurnCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolPayload;

use crate::context::TypedToolSpecRequest;
use crate::support::builtin_tool_call_display_event;
use crate::support::function_tool_json_output;
use crate::support::parse_function_arguments as parse_arguments;

// Model tools act only on the calling thread/session. They deliberately accept
// no thread id: a model can inspect and change its own run configuration, never
// another thread's.
const LIST_MODELS_TOOL_NAME: &str = "list_models";
const SET_MODEL_TOOL_NAME: &str = "set_model";

struct ModelToolDisplayLifecycle<'a> {
    session: &'a dyn ThreadContextCapability,
    turn: &'a dyn ThreadRuntimeCapability,
    item_id: String,
    tool: &'static str,
    arguments: serde_json::Value,
}

impl<'a> ModelToolDisplayLifecycle<'a> {
    fn new(
        session: &'a dyn ThreadContextCapability,
        turn: &'a dyn ThreadRuntimeCapability,
        item_id: String,
        tool: &'static str,
        arguments: serde_json::Value,
    ) -> Self {
        Self {
            session,
            turn,
            item_id,
            tool,
            arguments,
        }
    }

    async fn started(&self, output: Option<serde_json::Value>) {
        self.emit(BuiltinToolCallStatus::InProgress, output).await;
    }

    async fn completed(&self, output: Option<serde_json::Value>) {
        self.emit(BuiltinToolCallStatus::Completed, output).await;
    }

    async fn failed(&self, output: serde_json::Value) {
        self.emit(BuiltinToolCallStatus::Failed, Some(output)).await;
    }

    async fn emit(&self, status: BuiltinToolCallStatus, output: Option<serde_json::Value>) {
        self.session
            .emit_event(self.turn, self.event(status, output))
            .await;
    }

    fn event(&self, status: BuiltinToolCallStatus, output: Option<serde_json::Value>) -> EventMsg {
        builtin_tool_call_display_event(
            self.session,
            self.turn,
            &self.item_id,
            self.tool,
            self.arguments.clone(),
            status,
            output,
        )
    }
}

pub(crate) fn specs(_request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    vec![create_list_models_tool(), create_set_model_tool()]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            LIST_MODELS_TOOL_NAME | SET_MODEL_TOOL_NAME
        )
}

pub(crate) async fn dispatch(
    session_capability: Arc<dyn ThreadContextCapability>,
    model_runtime: Arc<dyn crate::domains::agent::AgentToolRuntime>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let result = match call.tool_name.name.as_str() {
        LIST_MODELS_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: ListModelsArgs = parse_arguments(&arguments)?;
            let display_arguments = json!({
                "includeHidden": args.include_hidden,
            });
            let lifecycle = ModelToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
                LIST_MODELS_TOOL_NAME,
                display_arguments,
            );
            lifecycle.started(None).await;
            let result = model_runtime
                .list_models(
                    Arc::clone(&turn) as Arc<dyn ThreadTurnCapability>,
                    args.include_hidden,
                )
                .await;
            match result {
                Ok(models) => {
                    let response = ListModelsResponse { models };
                    let display_output = serde_json::to_value(&response).map_err(|err| {
                        FunctionCallError::Fatal(format!(
                            "failed to serialize {LIST_MODELS_TOOL_NAME} display output: {err}"
                        ))
                    })?;
                    lifecycle.completed(Some(display_output)).await;
                    function_tool_json_output(&response, LIST_MODELS_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(json!({ "error": err.to_string() }))
                        .await;
                    return Err(err);
                }
            }
        }
        SET_MODEL_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: SetModelArgs = parse_arguments(&arguments)?;
            let display_arguments = json!({
                "model": args.model.clone(),
                "modelProvider": args.model_provider.clone(),
                "reasoningEffort": args.reasoning_effort.clone(),
                "serviceTier": args.service_tier.clone(),
            });
            let lifecycle = ModelToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
                SET_MODEL_TOOL_NAME,
                display_arguments,
            );
            lifecycle.started(None).await;
            let selection = ThreadModelSelection {
                model: args.model.clone(),
                model_provider: args.model_provider.clone(),
                reasoning_effort: args.reasoning_effort.clone(),
                service_tier: args.service_tier.clone(),
            };
            let result = model_runtime
                .set_model(Arc::clone(&turn) as Arc<dyn ThreadTurnCapability>, selection)
                .await;
            match result {
                Ok(run_config) => {
                    let response = SetModelResponse { run_config };
                    let display_output = serde_json::to_value(&response).map_err(|err| {
                        FunctionCallError::Fatal(format!(
                            "failed to serialize {SET_MODEL_TOOL_NAME} display output: {err}"
                        ))
                    })?;
                    lifecycle.completed(Some(display_output)).await;
                    function_tool_json_output(&response, SET_MODEL_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(json!({
                            "model": args.model,
                            "error": err.to_string(),
                        }))
                        .await;
                    return Err(err);
                }
            }
        }
        _ => {
            return Err(FunctionCallError::Fatal(format!(
                "unsupported model tool {}",
                call.tool_name
            )));
        }
    };

    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result: Box::new(result),
        post_tool_use_payload: None,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListModelsArgs {
    #[serde(default, rename = "includeHidden")]
    include_hidden: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetModelArgs {
    model: String,
    #[serde(default, rename = "modelProvider")]
    model_provider: Option<String>,
    #[serde(default, rename = "reasoningEffort")]
    reasoning_effort: Option<String>,
    #[serde(default, rename = "serviceTier")]
    service_tier: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListModelsResponse {
    models: Vec<ThreadModelCatalogEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SetModelResponse {
    run_config: protocol::protocol::ThreadRunConfig,
}

fn function_arguments(call: &ToolCall) -> Result<String, FunctionCallError> {
    match &call.payload {
        ToolPayload::Function { arguments } => Ok(arguments.clone()),
        _ => Err(FunctionCallError::RespondToModel(format!(
            "{} received unsupported payload",
            call.tool_name
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::BuiltinToolCallDisplayEvent;
    use thread_service::test_support;
    use tool_service_api::ToolServiceApi;

    fn display_event(event: &EventMsg) -> (&BuiltinToolCallDisplayEvent, bool) {
        match event {
            EventMsg::BuiltinToolCallStarted(event) => (event, true),
            EventMsg::BuiltinToolCallCompleted(event) => (event, false),
            other => panic!("unexpected display event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn model_tools_are_registered_and_owned_without_thread_id() {
        let (session, turn) = test_support::make_session_and_context().await;
        let request = TypedToolSpecRequest::from_request(
            test_support::code_mode_tool_spec_request(&session, &turn),
        );
        let model_specs = specs(&request);
        for name in [LIST_MODELS_TOOL_NAME, SET_MODEL_TOOL_NAME] {
            assert!(
                model_specs.iter().any(|spec| spec.name() == name),
                "{name}"
            );
            assert!(owns_tool_name(&request, &ToolName::plain(name)), "{name}");
        }
        for spec in &model_specs {
            let tool_service_api::ToolSpec::Function(tool) = spec else {
                panic!("model tools must be function tools");
            };
            let parameters = serde_json::to_value(&tool.parameters).unwrap();
            let properties = parameters["properties"].as_object().unwrap();
            assert!(
                !properties.contains_key("threadId"),
                "{} must not accept a thread id",
                tool.name
            );
        }
        assert!(!owns_tool_name(
            &request,
            &ToolName::new(Some("mcp__x".to_string()), LIST_MODELS_TOOL_NAME)
        ));
    }

    #[tokio::test]
    async fn set_model_updates_only_the_calling_thread_and_emits_run_config_event() {
        let (session, turn, runtime) =
            test_support::make_session_and_context_with_native_runtime(None, |_config| {}).await;
        let agent: Arc<dyn crate::AgentToolRuntime> = runtime.clone();
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = crate::ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
            Arc::downgrade(&agent),
        );
        let result = service
            .dispatch_tool(tool_service_api::ToolDispatchRequest {
                tool: test_support::code_mode_tool_spec_request(&session, &turn),
                attempt_context: model_service_api::unavailable_model_attempt_context(),
                cancellation_token: tokio_util::sync::CancellationToken::new(),
                tracker: Arc::new(tokio::sync::Mutex::new(
                    thread_service_api::TurnDiffTracker::new(),
                )),
                call: tool_service_api::ToolCall {
                    call_id: "set-model-call".into(),
                    tool_name: ToolName::plain(SET_MODEL_TOOL_NAME),
                    payload: ToolPayload::Function {
                        arguments: json!({
                            "model": "gpt-5",
                            "modelProvider": "openai",
                            "reasoningEffort": "high",
                        })
                        .to_string(),
                    },
                },
                display_item_id: "set-model-call".into(),
                source: tool_service_api::ToolCallSource::Direct,
                code_mode_host: None,
            })
            .await;
        if let Err(err) = result {
            panic!("set_model should succeed: {err}");
        }
        let snapshot = test_support::thread_config_snapshot_for_test(&session).await;
        assert_eq!(snapshot.model, "gpt-5");
        assert_eq!(snapshot.model_provider_id, "openai");
        assert_eq!(
            snapshot.reasoning_effort.map(|effort| effort.to_string()),
            Some("high".to_string())
        );
        let events = test_support::display_events_for_test(&session).await;
        assert!(events.iter().any(|item| matches!(
            item,
            protocol::protocol::RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event))
                if event.run_config.model == "gpt-5"
                    && event.run_config.model_provider == "openai"
        )));
        assert!(events.iter().any(|item| matches!(
            item,
            protocol::protocol::RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(event))
                if event.id == "set-model-call"
                    && event.tool == SET_MODEL_TOOL_NAME
                    && event.status == BuiltinToolCallStatus::Completed
        )));
    }

    #[tokio::test]
    async fn set_model_rejects_unknown_provider_without_mutating_config() {
        let (session, turn, runtime) =
            test_support::make_session_and_context_with_native_runtime(None, |_config| {}).await;
        let agent: Arc<dyn crate::AgentToolRuntime> = runtime.clone();
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = crate::ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
            Arc::downgrade(&agent),
        );
        let before = test_support::thread_config_snapshot_for_test(&session).await;
        let result = service
            .dispatch_tool(tool_service_api::ToolDispatchRequest {
                tool: test_support::code_mode_tool_spec_request(&session, &turn),
                attempt_context: model_service_api::unavailable_model_attempt_context(),
                cancellation_token: tokio_util::sync::CancellationToken::new(),
                tracker: Arc::new(tokio::sync::Mutex::new(
                    thread_service_api::TurnDiffTracker::new(),
                )),
                call: tool_service_api::ToolCall {
                    call_id: "bad-provider".into(),
                    tool_name: ToolName::plain(SET_MODEL_TOOL_NAME),
                    payload: ToolPayload::Function {
                        arguments: json!({
                            "model": "gpt-5",
                            "modelProvider": "missing-provider",
                        })
                        .to_string(),
                    },
                },
                display_item_id: "bad-provider".into(),
                source: tool_service_api::ToolCallSource::Direct,
                code_mode_host: None,
            })
            .await;
        assert!(matches!(result, Err(FunctionCallError::RespondToModel(_))));
        let after = test_support::thread_config_snapshot_for_test(&session).await;
        assert_eq!(before.model, after.model);
        assert_eq!(before.model_provider_id, after.model_provider_id);
    }

    #[tokio::test]
    async fn model_tool_display_lifecycle_preserves_arguments_and_error() {
        let (session, turn) = test_support::make_session_and_context().await;
        let lifecycle = ModelToolDisplayLifecycle::new(
            session.as_ref(),
            turn.as_ref(),
            "model-call".to_string(),
            SET_MODEL_TOOL_NAME,
            json!({"model": "gpt-5", "modelProvider": "openai"}),
        );
        let failed = lifecycle.event(
            BuiltinToolCallStatus::Failed,
            Some(json!({"model": "gpt-5", "error": "unknown provider"})),
        );
        let failed = display_event(&failed).0;
        assert_eq!(failed.id, "model-call");
        assert_eq!(failed.tool, SET_MODEL_TOOL_NAME);
        assert_eq!(
            failed.arguments,
            json!({"model": "gpt-5", "modelProvider": "openai"})
        );
        assert_eq!(failed.status, BuiltinToolCallStatus::Failed);
        assert_eq!(
            failed.output,
            Some(json!({"model": "gpt-5", "error": "unknown provider"}))
        );
    }
}
