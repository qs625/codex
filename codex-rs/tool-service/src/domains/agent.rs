use std::sync::Arc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use crate::planning::SpawnAgentToolOptions;
use crate::planning::ToolSpec;
use crate::planning::create_agent_role_load_tool;
use crate::planning::create_close_agent_tool_v2;
use crate::planning::create_close_external_agent_tool;
use crate::planning::create_followup_external_task_tool;
use crate::planning::create_followup_task_tool;
use crate::planning::create_list_agents_tool;
use crate::planning::create_list_external_agents_tool;
use crate::planning::create_poll_event_tool;
use crate::planning::create_poll_external_event_tool;
use crate::planning::create_read_agent_tool;
use crate::planning::create_read_external_agent_tool;
use crate::planning::create_spawn_agent_tool_v2;
use crate::planning::create_spawn_external_agent_tool;
use codex_agent_runtime::SpawnAgentProvider;
use codex_agent_runtime::SpawnAgentToolRequest;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_absolute_path::AbsolutePathBufGuard;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::BuiltinToolCallDisplayEvent;
use protocol::protocol::BuiltinToolCallStatus;
use protocol::protocol::EventMsg;
use protocol::protocol::InterAgentContentPart;
use protocol::protocol::ThreadLifecycleFinalStatus;
use protocol::protocol::ThreadLifecycleStatus;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use thread_service_api::NativeAgentRuntime;
use thread_service_api::NativeTurnEventRuntime;
use thread_service_api::ThreadAgentRoleLoadResult;
use thread_service_api::ThreadCloseAgentResult;
use thread_service_api::ThreadCollaborationRuntime;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadFollowupTaskInput;
use thread_service_api::ThreadListAgentsResult;
use thread_service_api::ThreadPollEventRequest;
use thread_service_api::ThreadPollEventResult;
use thread_service_api::ThreadPollEventTimeoutMetadata;
use thread_service_api::ThreadReadAgentResult;
use thread_service_api::ThreadRuntimeCapability;
use thread_service_api::ThreadServiceFuture;
use thread_service_api::ThreadSpawnAgentRequest;
use thread_service_api::ThreadSpawnAgentResult;
use thread_service_api::ThreadSpawnExternalAgentRequest;
use thread_service_api::ThreadTurnCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolPayload;

use crate::context::TypedToolSpecRequest;
use crate::output::FunctionToolOutput;

const SPAWN_AGENT_TOOL_NAME: &str = "spawn_agent";
const FOLLOWUP_TASK_TOOL_NAME: &str = "followup_task";
const POLL_EVENT_TOOL_NAME: &str = "poll_event";
const LIST_AGENTS_TOOL_NAME: &str = "list_agents";
const READ_AGENT_TOOL_NAME: &str = "read_agent";
const CLOSE_AGENT_TOOL_NAME: &str = "close_agent";
const SPAWN_EXTERNAL_AGENT_TOOL_NAME: &str = "spawn_external_agent";
const FOLLOWUP_EXTERNAL_TASK_TOOL_NAME: &str = "followup_external_task";
const POLL_EXTERNAL_EVENT_TOOL_NAME: &str = "poll_external_event";
const LIST_EXTERNAL_AGENTS_TOOL_NAME: &str = "list_external_agents";
const READ_EXTERNAL_AGENT_TOOL_NAME: &str = "read_external_agent";
const CLOSE_EXTERNAL_AGENT_TOOL_NAME: &str = "close_external_agent";
const AGENT_ROLE_LOAD_TOOL_NAME: &str = "agent_role_load";
const READ_AGENT_DISPLAY_TEXT_LIMIT: usize = 500;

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

    #[cfg(test)]
    fn generated(
        session: &'a dyn ThreadContextCapability,
        turn: &'a dyn ThreadRuntimeCapability,
        tool: &'static str,
        arguments: serde_json::Value,
    ) -> Self {
        Self::new(
            session,
            turn,
            format!("builtin-tool-{}", uuid::Uuid::new_v4()),
            tool,
            arguments,
        )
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
    fn spawn_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        request: ThreadSpawnAgentRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>>;

    fn followup_task<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
        input: ThreadFollowupTaskInput,
    ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>>;

    fn close_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>>;

    fn list_agents<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        path_prefix: Option<String>,
    ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>>;

    fn read_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>>;

    fn load_agent_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        agent_type: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>>;

    fn spawn_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        request: ThreadSpawnExternalAgentRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>>;

    fn followup_external_task<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
        input: ThreadFollowupTaskInput,
    ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>>;

    fn close_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>>;

    fn list_external_agents<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        path_prefix: Option<String>,
    ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>>;

    fn read_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>>;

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
    T: NativeAgentRuntime + ThreadCollaborationRuntime + NativeTurnEventRuntime,
{
    fn spawn_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        request: ThreadSpawnAgentRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>> {
        NativeAgentRuntime::spawn_agent(self, turn, call_id, request)
    }

    fn followup_task<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
        input: ThreadFollowupTaskInput,
    ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>> {
        NativeAgentRuntime::followup_task(self, turn, call_id, target, input)
    }

    fn close_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>> {
        NativeAgentRuntime::close_agent(self, turn, call_id, target)
    }

    fn list_agents<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        path_prefix: Option<String>,
    ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>> {
        NativeAgentRuntime::list_agents(self, turn, call_id, path_prefix)
    }

    fn read_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>> {
        NativeAgentRuntime::read_agent(self, turn, call_id, target)
    }

    fn load_agent_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        agent_type: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>> {
        NativeAgentRuntime::load_agent_role(self, turn, call_id, agent_type)
    }

    fn spawn_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        request: ThreadSpawnExternalAgentRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>> {
        ThreadCollaborationRuntime::spawn_external_agent(self, turn, call_id, request)
    }

    fn followup_external_task<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
        input: ThreadFollowupTaskInput,
    ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>> {
        ThreadCollaborationRuntime::followup_external_task(self, turn, call_id, target, input)
    }

    fn close_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>> {
        ThreadCollaborationRuntime::close_external_agent(self, turn, call_id, target)
    }

    fn list_external_agents<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        path_prefix: Option<String>,
    ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>> {
        ThreadCollaborationRuntime::list_external_agents(self, turn, call_id, path_prefix)
    }

    fn read_external_agent<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        call_id: String,
        target: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>> {
        ThreadCollaborationRuntime::read_external_agent(self, turn, call_id, target)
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

pub(crate) fn specs(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    vec![
        create_spawn_agent_tool_v2(SpawnAgentToolOptions {
            available_models: request.config.available_models.clone(),
            agent_type_description: request.params.default_agent_type_description.to_string(),
            hide_agent_type_model_reasoning: false,
            include_usage_hint: false,
            usage_hint_text: None,
            max_concurrent_threads_per_session: None,
        }),
        create_followup_task_tool(),
        create_poll_event_tool(),
        create_list_agents_tool(),
        create_read_agent_tool(),
        create_close_agent_tool_v2(),
        create_agent_role_load_tool(),
        create_spawn_external_agent_tool(),
        create_followup_external_task_tool(),
        create_poll_external_event_tool(),
        create_list_external_agents_tool(),
        create_read_external_agent_tool(),
        create_close_external_agent_tool(),
    ]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            SPAWN_AGENT_TOOL_NAME
                | FOLLOWUP_TASK_TOOL_NAME
                | POLL_EVENT_TOOL_NAME
                | LIST_AGENTS_TOOL_NAME
                | READ_AGENT_TOOL_NAME
                | CLOSE_AGENT_TOOL_NAME
                | AGENT_ROLE_LOAD_TOOL_NAME
                | SPAWN_EXTERNAL_AGENT_TOOL_NAME
                | FOLLOWUP_EXTERNAL_TASK_TOOL_NAME
                | POLL_EXTERNAL_EVENT_TOOL_NAME
                | LIST_EXTERNAL_AGENTS_TOOL_NAME
                | READ_EXTERNAL_AGENT_TOOL_NAME
                | CLOSE_EXTERNAL_AGENT_TOOL_NAME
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
        SPAWN_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let request = spawn_agent_request_from_arguments(&arguments)?;
            let result = agent_runtime
                .spawn_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    from_runtime_spawn_request(request),
                )
                .await?;
            function_tool_json_output(&result, SPAWN_AGENT_TOOL_NAME)?
        }
        FOLLOWUP_TASK_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let (target, input) = followup_task_from_arguments(&arguments)?;
            agent_runtime
                .followup_task(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    target,
                    input,
                )
                .await?;
            FunctionToolOutput::from_text(String::new(), Some(true))
        }
        SPAWN_EXTERNAL_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: SpawnExternalAgentArgs = parse_arguments_with_base_path(&arguments, None)?;
            let result = agent_runtime
                .spawn_external_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    thread_service_api::ThreadSpawnExternalAgentRequest {
                        message: args.message,
                        task_name: args.task_name,
                        provider: to_thread_spawn_provider(args.provider),
                        cwd: args.cwd,
                    },
                )
                .await?;
            function_tool_json_output(&result, SPAWN_EXTERNAL_AGENT_TOOL_NAME)?
        }
        FOLLOWUP_EXTERNAL_TASK_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let (target, input) = followup_task_from_arguments(&arguments)?;
            agent_runtime
                .followup_external_task(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    target,
                    input,
                )
                .await?;
            FunctionToolOutput::from_text(String::new(), Some(true))
        }
        POLL_EXTERNAL_EVENT_TOOL_NAME => {
            let arguments = json!({});
            let lifecycle = BuiltinToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
                POLL_EXTERNAL_EVENT_TOOL_NAME,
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
                    function_tool_json_output(&result, POLL_EXTERNAL_EVENT_TOOL_NAME)?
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
        LIST_EXTERNAL_AGENTS_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: ListAgentsArgs = parse_arguments(&arguments)?;
            let result = agent_runtime
                .list_external_agents(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.path_prefix,
                )
                .await?;
            function_tool_json_output(&result, LIST_EXTERNAL_AGENTS_TOOL_NAME)?
        }
        READ_EXTERNAL_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: ReadAgentArgs = parse_arguments(&arguments)?;
            let result = agent_runtime
                .read_external_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.target,
                )
                .await?;
            function_tool_json_output(&result, READ_EXTERNAL_AGENT_TOOL_NAME)?
        }
        CLOSE_EXTERNAL_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: CloseAgentArgs = parse_arguments(&arguments)?;
            let result = agent_runtime
                .close_external_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.target,
                )
                .await?;
            function_tool_json_output(&result, CLOSE_EXTERNAL_AGENT_TOOL_NAME)?
        }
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
        LIST_AGENTS_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: ListAgentsArgs = parse_arguments(&arguments)?;
            let result = agent_runtime
                .list_agents(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.path_prefix,
                )
                .await?;
            function_tool_json_output(&result, LIST_AGENTS_TOOL_NAME)?
        }
        READ_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: ReadAgentArgs = parse_arguments(&arguments)?;
            let display_arguments = json!({
                "target": args.target.clone(),
            });
            let lifecycle = BuiltinToolDisplayLifecycle::new(
                session_capability.as_ref(),
                turn.as_ref(),
                call.call_id.clone(),
                READ_AGENT_TOOL_NAME,
                display_arguments,
            );
            lifecycle.started(None).await;
            let result = agent_runtime
                .read_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.target.clone(),
                )
                .await;
            match result {
                Ok(result) => {
                    lifecycle
                        .completed(Some(read_agent_display_output(&args.target, &result)))
                        .await;
                    function_tool_json_output(&result, READ_AGENT_TOOL_NAME)?
                }
                Err(err) => {
                    lifecycle
                        .failed(read_agent_failed_display_output(&args.target, &err))
                        .await;
                    return Err(err);
                }
            }
        }
        CLOSE_AGENT_TOOL_NAME => {
            let arguments = function_arguments(&call)?;
            let args: CloseAgentArgs = parse_arguments(&arguments)?;
            let result = agent_runtime
                .close_agent(
                    Arc::clone(&turn) as Arc<dyn thread_service_api::ThreadTurnCapability>,
                    call.call_id.clone(),
                    args.target,
                )
                .await?;
            function_tool_json_output(&result, CLOSE_AGENT_TOOL_NAME)?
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

fn read_agent_display_output(target: &str, result: &ThreadReadAgentResult) -> serde_json::Value {
    let agent = &result.agent;
    json!({
        "target": target,
        "agentName": agent.agent_name.clone(),
        "agentNickname": agent.agent_nickname.clone(),
        "agentRole": agent.agent_role.clone(),
        "lifecycleStatus": lifecycle_status_display_summary(&agent.lifecycle_status),
        "lastTaskMessage": agent
            .last_task_message
            .as_deref()
            .map(bounded_read_agent_display_text),
        "lastAgentMessage": lifecycle_status_message(&agent.lifecycle_status)
            .map(bounded_read_agent_display_text),
    })
}

fn read_agent_failed_display_output(target: &str, err: &FunctionCallError) -> serde_json::Value {
    json!({
        "target": target,
        "error": bounded_read_agent_display_text(&err.to_string()),
    })
}

fn lifecycle_status_message(status: &ThreadLifecycleStatus) -> Option<&str> {
    match status {
        ThreadLifecycleStatus::Final {
            result:
                ThreadLifecycleFinalStatus::Completed {
                    last_agent_message: Some(message),
                },
        }
        | ThreadLifecycleStatus::Final {
            result:
                ThreadLifecycleFinalStatus::Errored {
                    message: Some(message),
                },
        }
        | ThreadLifecycleStatus::SystemError {
            message: Some(message),
        } => Some(message.as_str()),
        _ => None,
    }
}

fn lifecycle_status_display_summary(status: &ThreadLifecycleStatus) -> serde_json::Value {
    match status {
        ThreadLifecycleStatus::NotLoaded => json!({
            "type": "notLoaded",
        }),
        ThreadLifecycleStatus::Initializing => json!({
            "type": "initializing",
        }),
        ThreadLifecycleStatus::Active { active_flags } => json!({
            "type": "active",
            "activeFlags": active_flags,
        }),
        ThreadLifecycleStatus::Waiting { reason } => json!({
            "type": "waiting",
            "reason": reason,
        }),
        ThreadLifecycleStatus::Final { result } => json!({
            "type": "final",
            "result": {
                "type": match result {
                    ThreadLifecycleFinalStatus::Completed { .. } => "completed",
                    ThreadLifecycleFinalStatus::Errored { .. } => "errored",
                    ThreadLifecycleFinalStatus::Interrupted => "interrupted",
                    ThreadLifecycleFinalStatus::RuntimeRestartInterrupted => {
                        "runtimeRestartInterrupted"
                    }
                    ThreadLifecycleFinalStatus::Shutdown => "shutdown",
                },
            },
        }),
        ThreadLifecycleStatus::SystemError { .. } => json!({
            "type": "systemError",
        }),
    }
}

fn bounded_read_agent_display_text(text: &str) -> String {
    let mut truncated = String::new();
    for (index, ch) in text.chars().enumerate() {
        if index >= READ_AGENT_DISPLAY_TEXT_LIMIT {
            truncated.push_str("...");
            return truncated;
        }
        truncated.push(ch);
    }
    truncated
}

fn from_runtime_spawn_request(
    request: SpawnAgentToolRequest,
) -> thread_service_api::ThreadSpawnAgentRequest {
    thread_service_api::ThreadSpawnAgentRequest {
        message: request.message,
        task_name: request.task_name,
        provider: request.provider.map(|provider| match provider {
            codex_agent_runtime::SpawnAgentProvider::Native => {
                thread_service_api::ThreadSpawnAgentProvider::Native
            }
            codex_agent_runtime::SpawnAgentProvider::CodexCli => {
                thread_service_api::ThreadSpawnAgentProvider::CodexCli
            }
            codex_agent_runtime::SpawnAgentProvider::ClaudeCli => {
                thread_service_api::ThreadSpawnAgentProvider::ClaudeCli
            }
            codex_agent_runtime::SpawnAgentProvider::Opencode => {
                thread_service_api::ThreadSpawnAgentProvider::Opencode
            }
        }),
        agent_type: request.agent_type,
        cwd: request.cwd,
        model: request.model,
        reasoning_effort: request.reasoning_effort,
        service_tier: request.service_tier,
    }
}

fn to_thread_spawn_provider(
    provider: SpawnAgentProvider,
) -> thread_service_api::ThreadSpawnAgentProvider {
    match provider {
        codex_agent_runtime::SpawnAgentProvider::Native => {
            thread_service_api::ThreadSpawnAgentProvider::Native
        }
        codex_agent_runtime::SpawnAgentProvider::CodexCli => {
            thread_service_api::ThreadSpawnAgentProvider::CodexCli
        }
        codex_agent_runtime::SpawnAgentProvider::ClaudeCli => {
            thread_service_api::ThreadSpawnAgentProvider::ClaudeCli
        }
        codex_agent_runtime::SpawnAgentProvider::Opencode => {
            thread_service_api::ThreadSpawnAgentProvider::Opencode
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnAgentArgs {
    message: String,
    task_name: String,
    agent_type: Option<String>,
    cwd: Option<AbsolutePathBuf>,
    model: Option<String>,
    reasoning_effort: Option<ReasoningEffort>,
    service_tier: Option<String>,
}

impl SpawnAgentArgs {
    fn into_request(self) -> Result<SpawnAgentToolRequest, FunctionCallError> {
        Ok(SpawnAgentToolRequest {
            message: self.message,
            task_name: self.task_name,
            provider: None,
            agent_type: self.agent_type,
            cwd: self.cwd,
            model: self.model,
            reasoning_effort: self.reasoning_effort,
            service_tier: self.service_tier,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnExternalAgentArgs {
    message: String,
    task_name: String,
    provider: SpawnAgentProvider,
    cwd: AbsolutePathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FollowupTaskArgs {
    target: String,
    content: Vec<InterAgentContentPart>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseAgentArgs {
    target: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListAgentsArgs {
    path_prefix: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadAgentArgs {
    target: String,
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

fn spawn_agent_request_from_arguments(
    arguments: &str,
) -> Result<SpawnAgentToolRequest, FunctionCallError> {
    let args: SpawnAgentArgs = parse_arguments_with_base_path(arguments, None)?;
    args.into_request()
}

fn followup_task_from_arguments(
    arguments: &str,
) -> Result<(String, ThreadFollowupTaskInput), FunctionCallError> {
    let args: FollowupTaskArgs = parse_arguments(arguments)?;
    if args.content.is_empty() {
        return Err(FunctionCallError::RespondToModel(
            "followup_task requires non-empty structured content".to_string(),
        ));
    }
    Ok((
        args.target,
        ThreadFollowupTaskInput {
            message: String::new(),
            content_parts: args.content,
        },
    ))
}

fn parse_arguments<T>(arguments: &str) -> Result<T, FunctionCallError>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })
}

fn parse_arguments_with_base_path<T>(
    arguments: &str,
    base_path: Option<&AbsolutePathBuf>,
) -> Result<T, FunctionCallError>
where
    T: for<'de> Deserialize<'de>,
{
    let _guard = base_path.map(|path| AbsolutePathBufGuard::new(path.as_path()));
    parse_arguments(arguments)
}

fn function_tool_json_output<T>(
    value: &T,
    tool_name: &str,
) -> Result<FunctionToolOutput, FunctionCallError>
where
    T: Serialize,
{
    serde_json::to_string(value)
        .map(|text| FunctionToolOutput::from_text(text, Some(true)))
        .map_err(|err| {
            FunctionCallError::Fatal(format!("failed to serialize {tool_name} result: {err}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    use protocol::AgentPath;
    use protocol::ThreadId;
    use protocol::protocol::SessionSource;
    use protocol::protocol::SubAgentSource;
    use thread_service::test_support;

    struct StubAgentToolRuntime;

    impl AgentToolRuntime for StubAgentToolRuntime {
        fn spawn_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _request: ThreadSpawnAgentRequest,
        ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>> {
            Box::pin(async {
                Err(FunctionCallError::RespondToModel(
                    "agent depth limit reached: cannot spawn depth 2; configured agents.max_depth is 1"
                        .to_string(),
                ))
            })
        }

        fn followup_task<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
            _input: ThreadFollowupTaskInput,
        ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>> {
            Box::pin(async { unreachable!("followup_task should not be called in this test") })
        }

        fn close_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>> {
            Box::pin(async { unreachable!("close_agent should not be called in this test") })
        }

        fn list_agents<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _path_prefix: Option<String>,
        ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>> {
            Box::pin(async { unreachable!("list_agents should not be called in this test") })
        }

        fn read_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>> {
            Box::pin(async { unreachable!("read_agent should not be called in this test") })
        }

        fn load_agent_role<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _agent_type: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadAgentRoleLoadResult, FunctionCallError>> {
            Box::pin(async { unreachable!("load_agent_role should not be called in this test") })
        }

        fn spawn_external_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _request: ThreadSpawnExternalAgentRequest,
        ) -> ThreadServiceFuture<'a, Result<ThreadSpawnAgentResult, FunctionCallError>> {
            Box::pin(async {
                unreachable!("spawn_external_agent should not be called in this test")
            })
        }

        fn followup_external_task<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
            _input: ThreadFollowupTaskInput,
        ) -> ThreadServiceFuture<'a, Result<(), FunctionCallError>> {
            Box::pin(async {
                unreachable!("followup_external_task should not be called in this test")
            })
        }

        fn close_external_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadCloseAgentResult, FunctionCallError>> {
            Box::pin(async {
                unreachable!("close_external_agent should not be called in this test")
            })
        }

        fn list_external_agents<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _path_prefix: Option<String>,
        ) -> ThreadServiceFuture<'a, Result<ThreadListAgentsResult, FunctionCallError>> {
            Box::pin(async {
                unreachable!("list_external_agents should not be called in this test")
            })
        }

        fn read_external_agent<'a>(
            &'a self,
            _turn: Arc<dyn thread_service_api::ThreadTurnCapability>,
            _call_id: String,
            _target: String,
        ) -> ThreadServiceFuture<'a, Result<ThreadReadAgentResult, FunctionCallError>> {
            Box::pin(async {
                unreachable!("read_external_agent should not be called in this test")
            })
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
    async fn retired_csv_job_tools_are_absent_and_rejected() {
        let (session, turn) = test_support::make_session_and_context().await;
        let request = TypedToolSpecRequest::from_request(
            test_support::code_mode_tool_spec_request(&session, &turn),
        );
        let agent_specs = specs(&request);
        for name in [
            "spawn_agent", "followup_task", "poll_event", "list_agents",
            "read_agent", "close_agent", "agent_role_load", "spawn_external_agent",
            "followup_external_task", "poll_external_event", "list_external_agents",
            "read_external_agent", "close_external_agent",
        ] {
            assert!(agent_specs.iter().any(|spec| spec.name() == name), "{name}");
            assert!(owns_tool_name(&request, &ToolName::plain(name)), "{name}");
        }
        let all_specs = serde_json::to_string(
            &crate::domains::model_visible_nested_specs(&request),
        ).expect("model-visible specs");
        for name in ["spawn_agents_on_csv", "report_agent_job_result"] {
            assert!(!all_specs.contains(name), "retired schema leaked: {name}");
            assert!(!owns_tool_name(&request, &ToolName::plain(name)));
            assert_eq!(
                crate::domains::classify_tool_name(&request, &ToolName::plain(name)),
                crate::domains::ToolDomain::Legacy,
            );
            let result = Box::pin(dispatch(
                Arc::clone(&session) as Arc<dyn ThreadContextCapability>,
                Arc::new(StubAgentToolRuntime),
                Arc::clone(&turn) as Arc<dyn ThreadRuntimeCapability>,
                ToolCall {
                    call_id: "retired-job".to_string(),
                    tool_name: ToolName::plain(name),
                    payload: ToolPayload::Function { arguments: "{}".to_string() },
                },
            )).await;
            assert!(matches!(result, Err(FunctionCallError::Fatal(message))
                if message == format!("unsupported agent tool {name}")));
        }
    }

    #[tokio::test]
    async fn builtin_tool_display_lifecycle_preserves_event_shape_and_sequence() {
        let (session, turn) = test_support::make_session_and_context().await;
        let arguments = json!({"target": "/root/worker"});
        let lifecycle = BuiltinToolDisplayLifecycle::new(
            session.as_ref(),
            turn.as_ref(),
            "read-call".to_string(),
            READ_AGENT_TOOL_NAME,
            arguments.clone(),
        );
        let events = [
            lifecycle.event(BuiltinToolCallStatus::InProgress, None),
            lifecycle.event(
                BuiltinToolCallStatus::Completed,
                Some(json!({"agentName": "/root/worker"})),
            ),
            lifecycle.event(
                BuiltinToolCallStatus::Failed,
                Some(json!({"target": "/root/worker", "error": "missing"})),
            ),
        ];

        for (index, event) in events.iter().enumerate() {
            let (event, started_variant) = display_event(event);
            assert_eq!(event.thread_id, session.conversation_id());
            assert_eq!(event.turn_id, turn.runtime_turn_id_str());
            assert_eq!(event.id, "read-call");
            assert_eq!(event.tool, READ_AGENT_TOOL_NAME);
            assert_eq!(event.arguments, arguments);
            assert!(event.lifecycle_at_ms > 0);
            assert_eq!(started_variant, index == 0);
        }
        assert_eq!(
            display_event(&events[0]).0.status,
            BuiltinToolCallStatus::InProgress
        );
        assert_eq!(
            display_event(&events[1]).0.status,
            BuiltinToolCallStatus::Completed
        );
        assert_eq!(
            display_event(&events[1]).0.output,
            Some(json!({"agentName": "/root/worker"}))
        );
        assert_eq!(
            display_event(&events[2]).0.status,
            BuiltinToolCallStatus::Failed
        );
        assert_eq!(
            display_event(&events[2]).0.output,
            Some(json!({"target": "/root/worker", "error": "missing"}))
        );
    }

    #[tokio::test]
    async fn builtin_tool_display_lifecycle_keeps_poll_surfaces_distinct() {
        let (session, turn) = test_support::make_session_and_context().await;

        for tool in [POLL_EVENT_TOOL_NAME, POLL_EXTERNAL_EVENT_TOOL_NAME] {
            let lifecycle = BuiltinToolDisplayLifecycle::generated(
                session.as_ref(),
                turn.as_ref(),
                tool,
                json!({}),
            );
            let started = lifecycle.event(
                BuiltinToolCallStatus::InProgress,
                Some(json!({"currentTimeoutMs": 60_000})),
            );
            let completed = lifecycle.event(
                BuiltinToolCallStatus::Completed,
                Some(json!({"timedOut": true, "sourceHint": "timeout"})),
            );
            let failed = lifecycle.event(
                BuiltinToolCallStatus::Failed,
                Some(json!({"error": "poll failed"})),
            );
            let started = display_event(&started).0;
            let completed = display_event(&completed).0;
            let failed = display_event(&failed).0;

            assert!(started.id.starts_with("builtin-tool-"));
            assert_eq!(started.id, completed.id);
            assert_eq!(started.id, failed.id);
            assert_eq!(started.tool, tool);
            assert_eq!(completed.tool, tool);
            assert_eq!(failed.tool, tool);
            assert_eq!(started.arguments, json!({}));
            assert_eq!(started.output, Some(json!({"currentTimeoutMs": 60_000})));
            assert_eq!(
                completed.output,
                Some(json!({"timedOut": true, "sourceHint": "timeout"}))
            );
            assert_eq!(failed.output, Some(json!({"error": "poll failed"})));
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

    #[test]
    fn read_agent_display_output_is_bounded_and_structured() {
        let long_message = "x".repeat(READ_AGENT_DISPLAY_TEXT_LIMIT + 20);
        let result = ThreadReadAgentResult {
            agent: thread_service_api::ThreadAgentDetails {
                agent_name: "/root/worker".to_string(),
                agent_nickname: Some("Worker".to_string()),
                agent_role: Some("feature-owner".to_string()),
                lifecycle_status: ThreadLifecycleStatus::completed(Some(long_message)),
                last_task_message: Some("finish task".to_string()),
            },
        };

        let output = read_agent_display_output("/root/worker", &result);

        assert_eq!(output["target"], "/root/worker");
        assert_eq!(output["agentName"], "/root/worker");
        assert_eq!(output["agentNickname"], "Worker");
        assert_eq!(output["agentRole"], "feature-owner");
        assert_eq!(output["lifecycleStatus"]["type"], "final");
        assert_eq!(output["lifecycleStatus"]["result"]["type"], "completed");
        assert!(output["lifecycleStatus"]["result"]["lastAgentMessage"].is_null());
        assert_eq!(output["lastTaskMessage"], "finish task");
        let last_agent_message = output["lastAgentMessage"]
            .as_str()
            .expect("last agent message");
        assert_eq!(
            last_agent_message.chars().count(),
            READ_AGENT_DISPLAY_TEXT_LIMIT + 3
        );
        assert!(last_agent_message.ends_with("..."));
    }

    #[test]
    fn read_agent_failed_display_output_is_bounded() {
        let long_error = "missing agent ".repeat(READ_AGENT_DISPLAY_TEXT_LIMIT);
        let output = read_agent_failed_display_output(
            "/root/worker",
            &FunctionCallError::RespondToModel(long_error),
        );

        assert_eq!(output["target"], "/root/worker");
        let error = output["error"].as_str().expect("error");
        assert_eq!(error.chars().count(), READ_AGENT_DISPLAY_TEXT_LIMIT + 3);
        assert!(error.ends_with("..."));
    }

    #[test]
    fn spawn_agent_arguments_reject_removed_fork_fields() {
        for removed_field in ["fork_turns", "forkTurns"] {
            let arguments = json!({
                "message": "implement this",
                "task_name": "owner",
                (removed_field): "none",
            })
            .to_string();

            let error = spawn_agent_request_from_arguments(&arguments)
                .expect_err("removed fork field should be rejected");
            let FunctionCallError::RespondToModel(message) = error else {
                panic!("expected model-visible parse error");
            };
            assert!(message.contains("unknown field"));
            assert!(message.contains(removed_field));
        }
    }

    #[tokio::test]
    async fn spawn_agent_tool_rejects_depth_limit_at_call_time() {
        let (session, turn_context) = test_support::make_session_and_context_with(
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: ThreadId::new(),
                depth: 1,
                agent_path: Some(AgentPath::root().join("worker").expect("agent path")),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
            |config| {
                config.agent_max_depth = 1;
            },
        )
        .await;

        let response = dispatch(
            Arc::clone(&session) as Arc<dyn ThreadContextCapability>,
            Arc::new(StubAgentToolRuntime),
            Arc::clone(&turn_context) as Arc<dyn ThreadRuntimeCapability>,
            ToolCall {
                call_id: "spawn-depth-limit".to_string(),
                tool_name: ToolName::plain("spawn_agent"),
                payload: ToolPayload::Function {
                    arguments: serde_json::json!({
                        "task_name": "blocked_child",
                        "message": "try to spawn",
                    })
                    .to_string(),
                },
            },
        )
        .await;

        let Err(FunctionCallError::RespondToModel(output)) = response else {
            panic!("expected depth limit error");
        };
        assert_eq!(
            output,
            "agent depth limit reached: cannot spawn depth 2; configured agents.max_depth is 1"
        );
    }

    #[test]
    fn followup_task_arguments_use_structured_text_content() {
        let (target, input) = followup_task_from_arguments(
            r#"{"target":"reviewer","content":[{"type":"text","text":"please review"}]}"#,
        )
        .expect("structured text content should parse");

        assert_eq!(target, "reviewer");
        assert_eq!(input.message, "");
        assert_eq!(
            input.content_parts,
            vec![InterAgentContentPart::Text {
                text: "please review".to_string(),
            }]
        );
    }

    #[test]
    fn followup_task_arguments_accept_image_ref_content() {
        let (_target, input) = followup_task_from_arguments(
            r#"{"target":"reviewer","content":[{"type":"image_ref","attachment_id":"image-1"}]}"#,
        )
        .expect("image_ref content should parse");

        assert_eq!(
            input.content_parts,
            vec![InterAgentContentPart::ImageRef {
                attachment_id: "image-1".to_string(),
                image_url: None,
            }]
        );
    }

    #[test]
    fn followup_task_arguments_reject_legacy_message_field() {
        let err = followup_task_from_arguments(
            r#"{"target":"reviewer","message":"please review","content":[{"type":"text","text":"short"}]}"#,
        )
        .expect_err("legacy message field should be rejected");

        let FunctionCallError::RespondToModel(message) = err else {
            panic!("expected model-visible parse error");
        };
        assert!(message.contains("unknown field `message`"));
    }

    #[test]
    fn followup_task_arguments_reject_missing_or_empty_content() {
        let missing = followup_task_from_arguments(r#"{"target":"reviewer"}"#)
            .expect_err("missing content should be rejected");
        let FunctionCallError::RespondToModel(message) = missing else {
            panic!("expected model-visible parse error");
        };
        assert!(message.contains("missing field `content`"));

        let empty = followup_task_from_arguments(r#"{"target":"reviewer","content":[]}"#)
            .expect_err("empty content should be rejected");
        let FunctionCallError::RespondToModel(message) = empty else {
            panic!("expected model-visible content error");
        };
        assert!(message.contains("requires non-empty structured content"));
    }
}
