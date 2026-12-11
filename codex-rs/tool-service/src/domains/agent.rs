use std::sync::Arc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use crate::planning::ToolSpec;
use crate::planning::create_agent_role_load_tool;
use crate::planning::create_poll_event_tool;
use protocol::protocol::BuiltinToolCallDisplayEvent;
use protocol::protocol::BuiltinToolCallStatus;
use protocol::protocol::EventMsg;
use serde::Deserialize;
use serde_json::json;
use thread_service_api::NativeAgentRuntime;
use thread_service_api::NativeTurnEventRuntime;
use thread_service_api::ThreadAgentRoleLoadResult;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadPollEventRequest;
use thread_service_api::ThreadPollEventResult;
use thread_service_api::ThreadPollEventTimeoutMetadata;
use thread_service_api::ThreadRuntimeCapability;
use thread_service_api::ThreadServiceFuture;
use thread_service_api::ThreadTurnCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolPayload;

use crate::context::TypedToolSpecRequest;
use crate::output::FunctionToolOutput;
use crate::support::function_tool_json_output;

// The inter-agent collaboration tools (spawn_agent / followup_task / list_agents
// / read_agent / close_agent) were removed from the model-visible surface: thread
// hierarchy and inter-agent routing are now owned by the client. Only
// `poll_event` and `agent_role_load` remain registered here.
const POLL_EVENT_TOOL_NAME: &str = "poll_event";
const AGENT_ROLE_LOAD_TOOL_NAME: &str = "agent_role_load";

struct BuiltinToolDisplayLifecycle<'a> {
    session: &'a dyn ThreadContextCapability,
    turn: &'a dyn ThreadRuntimeCapability,
    item_id: String,
    tool: &'static str,
    arguments: serde_json::Value,
}

impl<'a> BuiltinToolDisplayLifecycle<'a> {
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
        let event = BuiltinToolCallDisplayEvent {
            thread_id: self.session.conversation_id(),
            turn_id: self.turn.runtime_turn_id_str().to_string(),
            id: self.item_id.clone(),
            tool: self.tool.to_string(),
            arguments: self.arguments.clone(),
            status,
            output,
            lifecycle_at_ms: now_unix_timestamp_ms(),
        };
        match status {
            BuiltinToolCallStatus::InProgress => EventMsg::BuiltinToolCallStarted(event),
            BuiltinToolCallStatus::Completed | BuiltinToolCallStatus::Failed => {
                EventMsg::BuiltinToolCallCompleted(event)
            }
        }
    }
}

pub trait AgentToolRuntime: Send + Sync + 'static {
    fn load_agent_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        agent_type: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>>;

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
}

impl<T> AgentToolRuntime for T
where
    T: NativeAgentRuntime + NativeTurnEventRuntime,
{
    fn load_agent_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        agent_type: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>> {
        NativeAgentRuntime::load_agent_role(self, turn, call_id, agent_type)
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
}

pub(crate) fn specs(_request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    vec![create_poll_event_tool(), create_agent_role_load_tool()]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            POLL_EVENT_TOOL_NAME | AGENT_ROLE_LOAD_TOOL_NAME
        )
}

pub(crate) fn create_diff_consumer(
    _request: &TypedToolSpecRequest<'_>,
    _tool_name: &ToolName,
) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
    None
}

pub(crate) fn supports_parallel(_request: &TypedToolSpecRequest<'_>, _call: &ToolCall) -> bool {
    false
}

pub(crate) async fn dispatch(
    session_capability: Arc<dyn ThreadContextCapability>,
    agent_runtime: Arc<dyn AgentToolRuntime>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let result = match call.tool_name.name.as_str() {
        POLL_EVENT_TOOL_NAME => {
            let arguments = json!({});
            let lifecycle = BuiltinToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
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
        AGENT_ROLE_LOAD_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: AgentRoleLoadArgs = parse_arguments(&arguments)?;
            let display_arguments = json!({
                "agent_type": args.agent_type.clone(),
            });
            let lifecycle = BuiltinToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
                AGENT_ROLE_LOAD_TOOL_NAME,
                display_arguments,
            );
            lifecycle.started(None).await;
            let result = agent_runtime
                .load_agent_role(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.agent_type.clone(),
                )
                .await;
            match result {
                Ok(result) => {
                    let display_output = serde_json::to_value(&result).map_err(|err| {
                        FunctionCallError::Fatal(format!(
                            "failed to serialize {AGENT_ROLE_LOAD_TOOL_NAME} display output: {err}"
                        ))
                    })?;
                    lifecycle.completed(Some(display_output)).await;
                    function_tool_json_output(&result, AGENT_ROLE_LOAD_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(json!({
                            "agentType": args.agent_type,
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

fn now_unix_timestamp_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentRoleLoadArgs {
    agent_type: String,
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

fn parse_arguments<T>(arguments: &str) -> Result<T, FunctionCallError>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use thread_service::test_support;

    struct StubAgentToolRuntime;

    impl AgentToolRuntime for StubAgentToolRuntime {
        fn load_agent_role<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _agent_type: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>> {
            Box::pin(async { unreachable!("load_agent_role should not be called in this test") })
        }

        fn poll_event<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _request: ThreadPollEventRequest,
        ) -> ThreadServiceFuture<'a, Result<ThreadPollEventResult, FunctionCallError>> {
            Box::pin(async { unreachable!("poll_event should not be called in this test") })
        }

        fn poll_event_timeout_metadata<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _request: ThreadPollEventRequest,
        ) -> ThreadServiceFuture<'a, Result<ThreadPollEventTimeoutMetadata, FunctionCallError>>
        {
            Box::pin(async {
                unreachable!("poll_event_timeout_metadata should not be called in this test")
            })
        }
    }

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
        for name in ["poll_event", "agent_role_load"] {
            assert!(agent_specs.iter().any(|spec| spec.name() == name), "{name}");
            assert!(owns_tool_name(&request, &ToolName::plain(name)), "{name}");
        }
        for name in [
            "spawn_agent",
            "followup_task",
            "list_agents",
            "read_agent",
            "close_agent",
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
    async fn builtin_tool_display_lifecycle_preserves_role_load_arguments_and_error() {
        let (session, turn) = test_support::make_session_and_context().await;
        let lifecycle = BuiltinToolDisplayLifecycle::new(
            session.as_ref(),
            turn.as_ref(),
            "role-call".to_string(),
            AGENT_ROLE_LOAD_TOOL_NAME,
            json!({"agent_type": "feature-owner"}),
        );
        let failed = lifecycle.event(
            BuiltinToolCallStatus::Failed,
            Some(json!({
                "agentType": "feature-owner",
                "error": "role unavailable",
            })),
        );
        let failed = display_event(&failed).0;

        assert_eq!(failed.id, "role-call");
        assert_eq!(failed.tool, AGENT_ROLE_LOAD_TOOL_NAME);
        assert_eq!(failed.arguments, json!({"agent_type": "feature-owner"}));
        assert_eq!(failed.status, BuiltinToolCallStatus::Failed);
        assert_eq!(
            failed.output,
            Some(json!({
                "agentType": "feature-owner",
                "error": "role unavailable",
            }))
        );
    }

}
