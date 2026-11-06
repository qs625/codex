use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use crate::planning::ToolSpec;
use crate::planning::code_mode_exec_plan_for_specs;
use crate::planning::collect_code_mode_tool_definitions;
use crate::planning::create_code_mode_tool;
use crate::planning::create_code_mode_wait_tool;
use codex_code_mode_api::DEFAULT_WAIT_YIELD_TIME_MS;
use codex_code_mode_api::ExecuteRequest;
use codex_code_mode_api::FunctionCallOutputContentItem as CodeModeContentItem;
use codex_code_mode_api::ImageDetail as CodeModeImageDetail;
use codex_code_mode_api::RuntimeResponse;
use codex_code_mode_api::WaitOutcome;
use codex_code_mode_api::WaitRequest;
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
        create_code_mode_wait_tool(),
    ]
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            codex_code_mode_api::PUBLIC_TOOL_NAME | codex_code_mode_api::WAIT_TOOL_NAME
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
                )
                .await?
            }
            ToolPayload::Function { arguments }
                if call.tool_name.namespace.is_none()
                    && call.tool_name.name.as_str() == codex_code_mode_api::WAIT_TOOL_NAME =>
            {
                dispatch_wait(
                    session.as_ref(),
                    turn.as_ref(),
                    arguments,
                    &cancellation_token,
                )
                .await?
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
struct ExecWaitArgs {
    cell_id: String,
    #[serde(default = "default_wait_yield_time_ms")]
    yield_time_ms: u64,
    #[serde(default)]
    max_tokens: Option<usize>,
    #[serde(default)]
    terminate: bool,
}

fn default_wait_yield_time_ms() -> u64 {
    DEFAULT_WAIT_YIELD_TIME_MS
}

async fn dispatch_execute(
    session: &dyn ThreadContextCapability,
    turn: &dyn ThreadRuntimeCapability,
    call_id: String,
    code: &str,
    nested_tool_specs: &[ToolSpec],
    cancellation_token: &tokio_util::sync::CancellationToken,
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
        )
        .await
        .map_err(FunctionCallError::RespondToModel)?;
    session.record_code_mode_cell_initial_response(turn, runtime_cell_id.as_str(), &response);
    if !matches!(response, RuntimeResponse::Yielded { .. }) {
        session.record_code_mode_cell_ended(turn, runtime_cell_id.as_str(), &response);
    }
    handle_runtime_response(session, turn, response, args.max_output_tokens, started_at)
        .await
        .map_err(FunctionCallError::RespondToModel)
}

async fn dispatch_wait(
    session: &dyn ThreadContextCapability,
    turn: &dyn ThreadRuntimeCapability,
    arguments: &str,
    cancellation_token: &tokio_util::sync::CancellationToken,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args: ExecWaitArgs = serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })?;
    let started_at = Instant::now();
    let cell_id = args.cell_id.clone();
    let wait = session.code_mode_wait(WaitRequest {
        cell_id: args.cell_id,
        yield_time_ms: args.yield_time_ms,
        terminate: args.terminate,
    });
    let wait_response = tokio::select! {
        response = wait => response.map_err(FunctionCallError::RespondToModel)?,
        _ = cancellation_token.cancelled() => {
            terminate_cell(session, turn, cell_id).await;
            return Err(FunctionCallError::RespondToModel("Tool execution cancelled".to_string()));
        }
    };
    if let WaitOutcome::LiveCell(response) = &wait_response
        && !matches!(response, RuntimeResponse::Yielded { .. })
    {
        session.record_code_mode_cell_ended(turn, runtime_cell_id(response), response);
    }
    handle_runtime_response(
        session,
        turn,
        wait_response.into(),
        args.max_tokens,
        started_at,
    )
    .await
    .map_err(FunctionCallError::RespondToModel)
}

async fn terminate_cell(
    session: &dyn ThreadContextCapability,
    turn: &dyn ThreadRuntimeCapability,
    cell_id: String,
) {
    if let Ok(WaitOutcome::LiveCell(response)) = session
        .code_mode_wait(WaitRequest {
            cell_id,
            yield_time_ms: DEFAULT_WAIT_YIELD_TIME_MS,
            terminate: true,
        })
        .await
    {
        session.record_code_mode_cell_ended(turn, runtime_cell_id(&response), &response);
    }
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

fn runtime_cell_id(response: &RuntimeResponse) -> &str {
    match response {
        RuntimeResponse::Yielded { cell_id, .. }
        | RuntimeResponse::Terminated { cell_id, .. }
        | RuntimeResponse::Result { cell_id, .. } => cell_id,
    }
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
    fn wait_call_does_not_require_nested_tool_specs() {
        let call = tool_call(
            codex_code_mode_api::WAIT_TOOL_NAME,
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
        let invalid_wait = tool_call(
            codex_code_mode_api::WAIT_TOOL_NAME,
            ToolPayload::Custom {
                input: "text(true)".to_string(),
            },
        );

        assert!(!requires_nested_tool_specs(&invalid_execute));
        assert!(!requires_nested_tool_specs(&invalid_wait));
    }
}
