use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use crate::planning::ToolSpec;
use crate::planning::code_mode_exec_plan_for_specs;
use crate::planning::collect_code_mode_tool_definitions;
use crate::planning::create_code_mode_tool;
use crate::planning::create_code_mode_cancel_tool;
use codex_code_mode_api::CodeModeTurnHost;
use codex_code_mode_api::ExecuteRequest;
use codex_code_mode_api::FunctionCallOutputContentItem as CodeModeContentItem;
use codex_code_mode_api::ImageDetail as CodeModeImageDetail;
use codex_code_mode_api::RuntimeResponse;
use codex_code_mode_api::parse_exec_source;
use codex_utils_output_truncation::TruncationPolicy;
use codex_utils_output_truncation::formatted_truncate_text_content_items_with_policy;
use codex_utils_output_truncation::truncate_function_output_items_with_policy;
use command_service_api::resolve_max_tokens;
use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::protocol::{BuiltinToolCallDisplayEvent, BuiltinToolCallStatus, EventMsg};
use serde::Deserialize;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadRuntimeCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolPayload;

use crate::context::TypedToolSpecRequest;
use crate::output::FunctionToolOutput;

pub(crate) fn specs(
    request: &TypedToolSpecRequest<'_>,
    nested_specs: &[ToolSpec],
) -> Vec<ToolSpec> {
    if !request.config.environment_mode.has_environment() {
        return Vec::new();
    }

    let exec_plan = code_mode_exec_plan_for_specs(nested_specs);
    vec![
        create_code_mode_tool(
            &exec_plan.enabled_tools,
            &exec_plan.namespace_descriptions,
            request.config.code_mode_only_enabled,
            true,
        ),
        create_code_mode_cancel_tool(),
    ]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            codex_code_mode_api::PUBLIC_TOOL_NAME | codex_code_mode_api::CANCEL_TOOL_NAME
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

pub(crate) fn requires_nested_tool_specs(call: &ToolCall) -> bool {
    call.tool_name.namespace.is_none()
        && call.tool_name.name.as_str() == codex_code_mode_api::PUBLIC_TOOL_NAME
        && matches!(call.payload, ToolPayload::Custom { .. })
}

pub(crate) async fn dispatch(
    session: Arc<dyn ThreadContextCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    host: Option<Arc<dyn CodeModeTurnHost>>,
    nested_tool_specs: Vec<ToolSpec>,
    call: ToolCall,
    cancellation_token: tokio_util::sync::CancellationToken,
) -> Result<AnyToolResult, FunctionCallError> {
    let arguments = match &call.payload {
        ToolPayload::Custom { input } => serde_json::json!({ "code": input }),
        ToolPayload::Function { arguments } => serde_json::from_str(arguments)
            .unwrap_or_else(|_| serde_json::json!({ "arguments": arguments })),
        _ => serde_json::Value::Null,
    };
    let display_event = |status, output| BuiltinToolCallDisplayEvent {
        thread_id: session.conversation_id(),
        turn_id: turn.runtime_turn_id_str().to_string(),
        id: call.call_id.clone(),
        tool: call.tool_name.name.clone(),
        arguments: arguments.clone(),
        status,
        output,
        lifecycle_at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64,
    };
    session
        .emit_event(
            turn.as_ref(),
            EventMsg::BuiltinToolCallStarted(display_event(
                BuiltinToolCallStatus::InProgress,
                None,
            )),
        )
        .await;
    let operation = async {
        Ok::<_, FunctionCallError>(match &call.payload {
            ToolPayload::Custom { input }
                if call.tool_name.namespace.is_none()
                    && call.tool_name.name.as_str() == codex_code_mode_api::PUBLIC_TOOL_NAME =>
            {
                dispatch_execute(
                    session.as_ref(),
                    turn.as_ref(),
                    call.call_id.clone(),
                    input,
                    &nested_tool_specs,
                    &cancellation_token,
                    host.ok_or_else(|| {
                        FunctionCallError::RespondToModel(
                            "exec requires a bound code-mode execution host".to_string(),
                        )
                    })?,
                )
                .await?
            }
            ToolPayload::Function { arguments }
                if call.tool_name.namespace.is_none()
                    && call.tool_name.name.as_str() == codex_code_mode_api::CANCEL_TOOL_NAME =>
            {
                dispatch_cancel(session.as_ref(), arguments).await?
            }
            _ => {
                return Err(FunctionCallError::RespondToModel(format!(
                    "{} received unsupported payload",
                    call.tool_name
                )));
            }
        })
    };
    let result = operation.await;
    let (status, output) = match &result {
        Ok(result) => (
            if result.success == Some(false) {
                BuiltinToolCallStatus::Failed
            } else {
                BuiltinToolCallStatus::Completed
            },
            serde_json::json!({ "content": result.body }),
        ),
        Err(error) => (
            BuiltinToolCallStatus::Failed,
            serde_json::json!({ "error": error.to_string() }),
        ),
    };
    session
        .emit_event(
            turn.as_ref(),
            EventMsg::BuiltinToolCallCompleted(display_event(status, Some(output))),
        )
        .await;
    let result = result?;

    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result: Box::new(result),
        post_tool_use_payload: None,
    })
}

#[derive(Debug, Deserialize)]
struct CancelExecArgs {
    cell_id: String,
}

async fn dispatch_execute(
    session: &dyn ThreadContextCapability,
    turn: &dyn ThreadRuntimeCapability,
    call_id: String,
    code: &str,
    nested_tool_specs: &[ToolSpec],
    cancellation_token: &tokio_util::sync::CancellationToken,
    host: Arc<dyn CodeModeTurnHost>,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args = parse_exec_source(code).map_err(FunctionCallError::RespondToModel)?;
    let enabled_tools = collect_code_mode_tool_definitions(nested_tool_specs);
    let stored_values = session.code_mode_stored_values().await;
    let runtime_cell_id = session.code_mode_allocate_cell_id();
    session.record_code_mode_cell_started(
        turn,
        runtime_cell_id.as_str(),
        call_id.as_str(),
        args.code.as_str(),
    );
    let started_at = Instant::now();
    let response = session
        .code_mode_execute(
            ExecuteRequest {
                cell_id: runtime_cell_id.clone(),
                tool_call_id: call_id,
                enabled_tools,
                source: args.code,
                stored_values,
                yield_time_ms: args.yield_time_ms,
                max_output_tokens: args.max_output_tokens,
            },
            Box::pin(cancellation_token.clone().cancelled_owned()),
            host,
        )
        .await
        .map_err(|error| match error {
            codex_code_mode_api::CodeModeExecutionError::Admission(message) => {
                FunctionCallError::RespondToModel(message)
            }
            codex_code_mode_api::CodeModeExecutionError::StartedAmbiguous(message) => {
                FunctionCallError::AmbiguousToolExecution(message)
            }
        })?;
    session.record_code_mode_cell_initial_response(turn, runtime_cell_id.as_str(), &response);
    if !matches!(response, RuntimeResponse::Yielded { .. }) {
        session.record_code_mode_cell_ended(turn, runtime_cell_id.as_str(), &response);
    }
    handle_runtime_response(session, turn, response, args.max_output_tokens, started_at)
        .await
        .map_err(FunctionCallError::RespondToModel)
}

async fn dispatch_cancel(
    session: &dyn ThreadContextCapability,
    arguments: &str,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args: CancelExecArgs = serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })?;
    let accepted = session
        .code_mode_cancel(args.cell_id)
        .await
        .map_err(FunctionCallError::RespondToModel)?;
    Ok(FunctionToolOutput::from_text(
        serde_json::json!({ "accepted": accepted }).to_string(),
        Some(true),
    ))
}

async fn handle_runtime_response(
    session: &dyn ThreadContextCapability,
    turn: &dyn ThreadRuntimeCapability,
    response: RuntimeResponse,
    max_output_tokens: Option<usize>,
    started_at: Instant,
) -> Result<FunctionToolOutput, String> {
    let script_status = format_script_status(&response);
    let terminated = matches!(response, RuntimeResponse::Terminated { .. });
    match response {
        RuntimeResponse::Yielded { content_items, .. }
        | RuntimeResponse::Terminated { content_items, .. } => {
            let mut content_items = into_function_call_output_content_items(content_items);
            sanitize_runtime_image_detail(turn, &mut content_items);
            content_items = truncate_code_mode_result(content_items, max_output_tokens);
            prepend_script_status(&mut content_items, &script_status, started_at.elapsed());
            Ok(FunctionToolOutput::from_content(
                content_items,
                Some(!terminated),
            ))
        }
        RuntimeResponse::Result {
            content_items,
            stored_values,
            error_text,
            ..
        } => {
            let mut content_items = into_function_call_output_content_items(content_items);
            sanitize_runtime_image_detail(turn, &mut content_items);
            session.code_mode_replace_stored_values(stored_values).await;
            let success = error_text.is_none();
            if let Some(error_text) = error_text {
                content_items.push(protocol::models::FunctionCallOutputContentItem::InputText {
                    text: format!("Script error:\n{error_text}"),
                });
            }
            content_items = truncate_code_mode_result(content_items, max_output_tokens);
            prepend_script_status(&mut content_items, &script_status, started_at.elapsed());
            Ok(FunctionToolOutput::from_content(
                content_items,
                Some(success),
            ))
        }
    }
}

fn sanitize_runtime_image_detail(
    turn: &dyn ThreadRuntimeCapability,
    items: &mut [protocol::models::FunctionCallOutputContentItem],
) {
    tool_config::sanitize_original_image_detail(turn.can_request_original_image_detail(), items);
}

fn format_script_status(response: &RuntimeResponse) -> String {
    match response {
        RuntimeResponse::Yielded { cell_id, .. } => {
            format!("Script running with cell ID {cell_id}")
        }
        RuntimeResponse::Terminated { .. } => "Script terminated".to_string(),
        RuntimeResponse::Result { error_text, .. } => {
            if error_text.is_none() {
                "Script completed".to_string()
            } else {
                "Script failed".to_string()
            }
        }
    }
}

fn prepend_script_status(
    content_items: &mut Vec<protocol::models::FunctionCallOutputContentItem>,
    status: &str,
    wall_time: Duration,
) {
    let wall_time_seconds = ((wall_time.as_secs_f32()) * 10.0).round() / 10.0;
    let header = format!("{status}\nWall time {wall_time_seconds:.1} seconds\nOutput:\n");
    content_items.insert(
        0,
        protocol::models::FunctionCallOutputContentItem::InputText { text: header },
    );
}

fn truncate_code_mode_result(
    items: Vec<protocol::models::FunctionCallOutputContentItem>,
    max_output_tokens: Option<usize>,
) -> Vec<protocol::models::FunctionCallOutputContentItem> {
    let max_output_tokens = resolve_max_tokens(max_output_tokens);
    let policy = TruncationPolicy::Tokens(max_output_tokens);
    if items.iter().all(|item| {
        matches!(
            item,
            protocol::models::FunctionCallOutputContentItem::InputText { .. }
        )
    }) {
        let (truncated_items, _) =
            formatted_truncate_text_content_items_with_policy(&items, policy);
        return truncated_items;
    }
    truncate_function_output_items_with_policy(&items, policy)
}

fn into_function_call_output_content_items(
    content_items: Vec<CodeModeContentItem>,
) -> Vec<protocol::models::FunctionCallOutputContentItem> {
    content_items
        .into_iter()
        .map(|item| match item {
            CodeModeContentItem::InputText { text } => {
                protocol::models::FunctionCallOutputContentItem::InputText { text }
            }
            CodeModeContentItem::InputImage { image_url, detail } => {
                protocol::models::FunctionCallOutputContentItem::InputImage {
                    image_url,
                    detail: detail
                        .map(code_mode_image_detail_into_protocol)
                        .or(Some(DEFAULT_IMAGE_DETAIL)),
                }
            }
        })
        .collect()
}

fn code_mode_image_detail_into_protocol(
    value: CodeModeImageDetail,
) -> protocol::models::ImageDetail {
    match value {
        CodeModeImageDetail::Auto => protocol::models::ImageDetail::Auto,
        CodeModeImageDetail::Low => protocol::models::ImageDetail::Low,
        CodeModeImageDetail::High => protocol::models::ImageDetail::High,
        CodeModeImageDetail::Original => protocol::models::ImageDetail::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_code_mode_api::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct RecordingRuntime {
        calls: Mutex<Vec<String>>,
        error: CodeModeExecutionError,
    }

    struct RecordingFactory(Arc<RecordingRuntime>);
    impl CodeModeRuntimeFactory for RecordingFactory {
        fn create_service(&self) -> Arc<dyn CodeModeRuntimeService> { self.0.clone() }
    }

    impl CodeModeRuntimeService for RecordingRuntime {
        fn stored_values(&self) -> CodeModeBoxFuture<'_, HashMap<String, serde_json::Value>> {
            self.calls.lock().unwrap().push("stored".into());
            Box::pin(async { HashMap::new() })
        }
        fn replace_stored_values(&self, _: HashMap<String, serde_json::Value>) -> CodeModeBoxFuture<'_, ()> {
            panic!("errors/cancellation must not replace values")
        }
        fn allocate_cell_id(&self) -> String {
            self.calls.lock().unwrap().push("allocate".into());
            "recorded-cell".into()
        }
        fn execute_background(&self, request: ExecuteRequest, _: CodeModeBoxFuture<'static, ()>, _: Arc<dyn CodeModeTurnHost>) -> CodeModeExecutionFuture<'_> {
            self.calls.lock().unwrap().push(format!("execute:{}:{}", request.cell_id, request.source));
            let error = self.error.clone();
            Box::pin(async { Err(error) })
        }
        fn execute(&self, _: ExecuteRequest, _: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, RuntimeResponse> {
            panic!("domain must use background execution")
        }
        fn wait(&self, _: WaitRequest) -> CodeModeBoxResultFuture<'_, WaitOutcome> {
            panic!("cancel/retired wait must never pull output")
        }
        fn cancel<'a>(&'a self, cell_id: &'a str) -> CodeModeBoxResultFuture<'a, bool> {
            self.calls.lock().unwrap().push(format!("cancel:{cell_id}"));
            Box::pin(async { Ok(true) })
        }
        fn shutdown(&self) -> CodeModeBoxResultFuture<'_, ()> { Box::pin(async { Ok(()) }) }
        fn start_turn_worker(&self, _: Arc<dyn CodeModeTurnHost>) -> Box<dyn CodeModeTurnWorker> {
            panic!("domain must not attach a legacy worker")
        }
    }

    struct UnusedHost;
    impl CodeModeTurnHost for UnusedHost {
        fn invoke_tool(&self, _: CodeModeNestedToolCall, _: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, serde_json::Value> { panic!("no nested dispatch") }
        fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> { panic!("no notify") }
    }

    async fn fixture(error: CodeModeExecutionError) -> (Arc<thread_service::ThreadSession>, Arc<thread_service::ThreadTurnContext>, Arc<RecordingRuntime>) {
        let runtime = Arc::new(RecordingRuntime { calls: Mutex::new(Vec::new()), error });
        let (session, turn) = thread_service::test_support::make_session_and_context_with_code_mode_runtime(
            Arc::new(RecordingFactory(runtime.clone())),
        ).await;
        (session, turn, runtime)
    }

    #[tokio::test]
    async fn missing_host_rejects_before_runtime_admission() {
        let (session, turn, runtime) = fixture(CodeModeExecutionError::Admission("unused".into())).await;
        let result = dispatch(session, turn, None, vec![], tool_call(
            PUBLIC_TOOL_NAME, ToolPayload::Custom { input: "text(1)".into() },
        ), tokio_util::sync::CancellationToken::new()).await;
        assert!(matches!(result, Err(FunctionCallError::RespondToModel(message)) if message.contains("requires a bound")));
        assert!(runtime.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn runtime_admission_and_started_failure_keep_distinct_classification() {
        for error in [
            CodeModeExecutionError::Admission("admission rejected".into()),
            CodeModeExecutionError::StartedAmbiguous("already started".into()),
        ] {
            let (session, turn, runtime) = fixture(error.clone()).await;
            let result = dispatch(session, turn, Some(Arc::new(UnusedHost)), vec![], tool_call(
                PUBLIC_TOOL_NAME, ToolPayload::Custom { input: "text(1)".into() },
            ), tokio_util::sync::CancellationToken::new()).await;
            match (error, result) {
                (CodeModeExecutionError::Admission(expected), Err(FunctionCallError::RespondToModel(actual)))
                | (CodeModeExecutionError::StartedAmbiguous(expected), Err(FunctionCallError::AmbiguousToolExecution(actual))) => assert_eq!(actual, expected),
                _ => panic!("execution failure classification changed"),
            }
            assert_eq!(*runtime.calls.lock().unwrap(), ["stored", "allocate", "execute:recorded-cell:text(1)"]);
        }
    }

    #[tokio::test]
    async fn cancel_without_host_signals_only_and_retired_wait_is_rejected() {
        let (session, turn, runtime) = fixture(CodeModeExecutionError::Admission("unused".into())).await;
        let result = dispatch(session.clone(), turn.clone(), None, vec![], tool_call(
            CANCEL_TOOL_NAME, ToolPayload::Function { arguments: r#"{"cell_id":"live-cell"}"#.into() },
        ), tokio_util::sync::CancellationToken::new()).await.unwrap();
        let protocol::models::ResponseInputItem::FunctionCallOutput { output, .. } = result.into_response() else { panic!("cancel result") };
        let body: serde_json::Value = serde_json::from_str(&output.body.to_text().unwrap()).unwrap();
        assert_eq!(body, serde_json::json!({ "accepted": true }));
        assert_eq!(*runtime.calls.lock().unwrap(), ["cancel:live-cell"]);
        let request = TypedToolSpecRequest::from_request(
            thread_service::test_support::code_mode_tool_spec_request(&session, &turn),
        );
        assert!(!owns_tool_name(&request, &ToolName::plain("wait")));
        for spec in specs(&request, &[]) {
            assert!(!matches!(spec, ToolSpec::Function(tool) if tool.name == "wait"));
        }
        let result = dispatch(session, turn, None, vec![], tool_call(
            "wait", ToolPayload::Function { arguments: r#"{"cell_id":"live-cell","terminate":true}"#.into() },
        ), tokio_util::sync::CancellationToken::new()).await;
        assert!(matches!(result, Err(FunctionCallError::RespondToModel(_))));
        assert_eq!(*runtime.calls.lock().unwrap(), ["cancel:live-cell"]);
    }

    fn tool_call(tool_name: &str, payload: ToolPayload) -> ToolCall {
        ToolCall {
            call_id: "call-1".to_string(),
            tool_name: ToolName::plain(tool_name),
            payload,
        }
    }

    #[test]
    fn execute_call_requires_nested_tool_specs() {
        let call = tool_call(
            codex_code_mode_api::PUBLIC_TOOL_NAME,
            ToolPayload::Custom {
                input: "text(true)".to_string(),
            },
        );

        assert!(requires_nested_tool_specs(&call));
    }

    #[test]
    fn cancel_call_does_not_require_nested_tool_specs() {
        let call = tool_call(
            codex_code_mode_api::CANCEL_TOOL_NAME,
            ToolPayload::Function {
                arguments: r#"{"cell_id":"cell-1"}"#.to_string(),
            },
        );

        assert!(!requires_nested_tool_specs(&call));
    }

    #[test]
    fn unsupported_code_mode_payloads_do_not_require_nested_tool_specs() {
        let invalid_execute = tool_call(
            codex_code_mode_api::PUBLIC_TOOL_NAME,
            ToolPayload::Function {
                arguments: "{}".to_string(),
            },
        );
        let invalid_cancel = tool_call(
            codex_code_mode_api::CANCEL_TOOL_NAME,
            ToolPayload::Custom {
                input: "text(true)".to_string(),
            },
        );

        assert!(!requires_nested_tool_specs(&invalid_execute));
        assert!(!requires_nested_tool_specs(&invalid_cancel));
    }
}
