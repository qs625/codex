use std::sync::Arc;

use crate::planning::ToolSpec;
use crate::planning::create_update_role_tool;
use crate::planning::create_poll_event_tool;
use serde::Deserialize;
use serde_json::json;
use thread_service_api::NativeAgentRuntime;
use thread_service_api::NativeTurnEventRuntime;
use thread_service_api::ThreadModelCatalogEntry;
use thread_service_api::ThreadModelSelection;
use thread_service_api::ThreadUpdateRoleResult;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadPollEventRequest;
use thread_service_api::ThreadPollEventResult;
use thread_service_api::ThreadPollEventTimeoutMetadata;
use thread_service_api::ThreadRuntimeCapability;
use thread_service_api::ThreadServiceFuture;
use thread_service_api::ThreadTurnCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;

use crate::context::TypedToolSpecRequest;
use crate::support::ToolDisplayLifecycle;
use crate::support::function_arguments;
use crate::support::function_tool_json_output;
use crate::support::parse_function_arguments as parse_arguments;

// The inter-agent collaboration tools (spawn_agent / followup_task / list_agents
// / read_agent / close_agent) were removed from the model-visible surface: thread
// hierarchy and inter-agent routing are now owned by the client. Only
// `poll_event` and `update_role` remain registered here.
const POLL_EVENT_TOOL_NAME: &str = "poll_event";
const UPDATE_ROLE_TOOL_NAME: &str = "update_role";

pub trait AgentToolRuntime: Send + Sync + 'static {
    fn update_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        description: String,
        instructions: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadUpdateRoleResult, FunctionCallError>>;

    fn poll_event<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventResult, FunctionCallError>>;

    fn poll_event_timeout_metadata<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventTimeoutMetadata, FunctionCallError>>;

    fn list_models<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        include_hidden: bool,
    ) -> ThreadServiceFuture<'a, Result<Vec<ThreadModelCatalogEntry>, FunctionCallError>>;

    fn set_model<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        selection: ThreadModelSelection,
    ) -> ThreadServiceFuture<'a, Result<protocol::protocol::ThreadRunConfig, FunctionCallError>>;
}

impl<T> AgentToolRuntime for T
where
    T: NativeAgentRuntime + NativeTurnEventRuntime,
{
    fn update_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        description: String,
        instructions: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadUpdateRoleResult, FunctionCallError>> {
        NativeAgentRuntime::update_role(self, turn, call_id, description, instructions)
    }

    fn poll_event<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventResult, FunctionCallError>> {
        NativeTurnEventRuntime::poll_event(self, turn, request)
    }

    fn poll_event_timeout_metadata<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventTimeoutMetadata, FunctionCallError>> {
        NativeTurnEventRuntime::poll_event_timeout_metadata(self, turn, request)
    }

    fn list_models<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        include_hidden: bool,
    ) -> ThreadServiceFuture<'a, Result<Vec<ThreadModelCatalogEntry>, FunctionCallError>> {
        NativeAgentRuntime::list_models(self, turn, include_hidden)
    }

    fn set_model<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        selection: ThreadModelSelection,
    ) -> ThreadServiceFuture<'a, Result<protocol::protocol::ThreadRunConfig, FunctionCallError>> {
        NativeAgentRuntime::set_model(self, turn, selection)
    }
}

pub(crate) fn specs(_request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    vec![create_poll_event_tool(), create_update_role_tool()]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            POLL_EVENT_TOOL_NAME | UPDATE_ROLE_TOOL_NAME
        )
}

pub(crate) async fn dispatch(
    session_capability: Arc<dyn ThreadContextCapability>,
    agent_runtime: Arc<dyn AgentToolRuntime>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    display_item_id: String,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let result = match call.tool_name.name.as_str() {
        POLL_EVENT_TOOL_NAME => {
            let arguments = json!({});
            let lifecycle = ToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                display_item_id,
                POLL_EVENT_TOOL_NAME,
                arguments.clone(),
            );
            let timeout_metadata = agent_runtime
                .poll_event_timeout_metadata(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    thread_service_api::ThreadPollEventRequest {
                        initial_timeout_ms: None,
                        hard_cap_timeout_ms: None,
                    },
                )
                .await;
            let started_output = match timeout_metadata {
                Ok(timeout_metadata) => Some(
                    serde_json::to_value(&timeout_metadata)
                        .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?,
                ),
                Err(_) => None,
            };
            lifecycle.started(started_output).await;
            let result = agent_runtime
                .poll_event(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    thread_service_api::ThreadPollEventRequest {
                        initial_timeout_ms: None,
                        hard_cap_timeout_ms: None,
                    },
                )
                .await;
            match result {
                Ok(result) => {
                    let output = serde_json::to_value(&result)
                        .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                    lifecycle.completed(Some(output)).await;
                    function_tool_json_output(&result, POLL_EVENT_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(json!({
                            "error": err.to_string(),
                        }))
                        .await;
                    return Err(err);
                }
            }
        }
        UPDATE_ROLE_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: UpdateRoleArgs = parse_arguments(&arguments)?;
            let display_arguments = json!({
                "description": args.description.clone(),
                "instructions": args.instructions.clone(),
            });
            let lifecycle = ToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                display_item_id,
                UPDATE_ROLE_TOOL_NAME,
                display_arguments,
            );
            lifecycle.started(None).await;
            let result = agent_runtime
                .update_role(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.description.clone(),
                    args.instructions.clone(),
                )
                .await;
            match result {
                Ok(result) => {
                    let display_output = serde_json::to_value(&result).map_err(|err| {
                        FunctionCallError::Fatal(format!(
                            "failed to serialize {UPDATE_ROLE_TOOL_NAME} display output: {err}"
                        ))
                    })?;
                    lifecycle.completed(Some(display_output)).await;
                    function_tool_json_output(&result, UPDATE_ROLE_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(json!({
                            "description": args.description,
                            "error": err.to_string(),
                        }))
                        .await;
                    return Err(err);
                }
            }
        }
        _ => {
            return Err(FunctionCallError::Fatal(format!(
                "unsupported agent tool {}",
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
struct UpdateRoleArgs {
    description: String,
    instructions: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::BuiltinToolCallDisplayEvent;
    use protocol::protocol::BuiltinToolCallStatus;
    use protocol::protocol::EventMsg;

    use thread_service::test_support;

    fn display_event(event: &EventMsg) -> (&BuiltinToolCallDisplayEvent, bool) {
        match event {
            EventMsg::BuiltinToolCallStarted(event) => (event, true),
            EventMsg::BuiltinToolCallCompleted(event) => (event, false),
            other => panic!("unexpected display event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn inter_agent_tools_are_absent_and_rejected() {
        let (session, turn) = test_support::make_session_and_context().await;
        let request = TypedToolSpecRequest::from_request(
            test_support::code_mode_tool_spec_request(&session, &turn),
        );
        let agent_specs = specs(&request);
        for name in ["poll_event", "update_role"] {
            assert!(agent_specs.iter().any(|spec| spec.name() == name), "{name}");
            assert!(owns_tool_name(&request, &ToolName::plain(name)), "{name}");
        }
        for name in [
            "spawn_agent",
            "followup_task",
            "list_agents",
            "read_agent",
            "close_agent",
            "agent_role_load",
        ] {
            assert!(
                !agent_specs.iter().any(|spec| spec.name() == name),
                "removed tool still registered: {name}"
            );
            assert!(
                !owns_tool_name(&request, &ToolName::plain(name)),
                "removed tool still owned: {name}"
            );
        }
    }

    #[tokio::test]
    async fn builtin_tool_display_lifecycle_preserves_update_role_arguments_and_error() {
        let (session, turn) = test_support::make_session_and_context().await;
        let lifecycle = ToolDisplayLifecycle::new(
            session.as_ref(),
            turn.as_ref(),
            "role-call".to_string(),
            UPDATE_ROLE_TOOL_NAME,
            json!({"description": "Owns the feature", "instructions": "Own it."}),
        );
        let failed = lifecycle.event(
            BuiltinToolCallStatus::Failed,
            Some(json!({
                "description": "Owns the feature",
                "error": "role unavailable",
            })),
        );
        let failed = display_event(&failed).0;

        assert_eq!(failed.id, "role-call");
        assert_eq!(failed.tool, UPDATE_ROLE_TOOL_NAME);
        assert_eq!(
            failed.arguments,
            json!({"description": "Owns the feature", "instructions": "Own it."})
        );
        assert_eq!(failed.status, BuiltinToolCallStatus::Failed);
        assert_eq!(
            failed.output,
            Some(json!({
                "description": "Owns the feature",
                "error": "role unavailable",
            }))
        );
    }
}
