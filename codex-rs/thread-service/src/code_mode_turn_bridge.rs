use std::sync::Arc;

use code_mode_api::CodeModeNestedToolCall;
use code_mode_api::CodeModeToolKind;
use serde_json::Value as JsonValue;
use tokio_util::sync::CancellationToken;

use crate::SharedTurnDiffTracker;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolCallSource;
use tool_service_api::ToolName;
use tool_service_api::ToolPayload;

const PUBLIC_TOOL_NAME: &str = code_mode_api::PUBLIC_TOOL_NAME;
const POLL_EVENT_TOOL_NAME: &str = "poll_event";

/// Returns true for the un-namespaced code-mode `exec` tool.
fn is_exec_tool_name(tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none() && tool_name.name == PUBLIC_TOOL_NAME
}

/// Returns true for the un-namespaced built-in `poll_event` tool.
fn is_poll_event_tool_name(tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none() && tool_name.name == POLL_EVENT_TOOL_NAME
}

#[derive(Clone)]
pub(crate) struct ExecContext {
    pub(super) session: Arc<Session>,
    pub(super) turn: Arc<TurnContext>,
}

pub(crate) async fn call_nested_tool(
    exec: ExecContext,
    tool_inputs: Arc<crate::session::turn::TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    invocation: CodeModeNestedToolCall,
    cancellation_token: CancellationToken,
) -> Result<JsonValue, FunctionCallError> {
    let CodeModeNestedToolCall {
        cell_id,
        runtime_tool_call_id,
        tool_name,
        tool_kind,
        input,
    } = invocation;
    if is_exec_tool_name(&tool_name) {
        return Err(FunctionCallError::RespondToModel(format!(
            "{PUBLIC_TOOL_NAME} cannot invoke itself"
        )));
    }
    if is_poll_event_tool_name(&tool_name) {
        return Err(FunctionCallError::RespondToModel(format!(
            "{PUBLIC_TOOL_NAME} cannot invoke `{POLL_EVENT_TOOL_NAME}`"
        )));
    }

    let payload = match build_nested_tool_payload(tool_kind, &tool_name, input) {
        Ok(payload) => payload,
        Err(error) => return Err(FunctionCallError::RespondToModel(error)),
    };

    let call = ToolCall {
        tool_name,
        call_id: format!("{PUBLIC_TOOL_NAME}-{}", uuid::Uuid::new_v4()),
        payload,
    };
    let display_item_id = call.call_id.clone();
    let outcome = exec.session.dispatch_code_mode_nested(
        Arc::clone(&exec.turn),
        tool_inputs,
        tracker,
        call,
        display_item_id,
        ToolCallSource::CodeMode {
            cell_id,
            runtime_tool_call_id,
        },
        attempt_context,
        cancellation_token,
    )
    .await?;
    match outcome {
        tool_service_api::ToolCallOutcome::ReturnToModel(result) => Ok(result.code_mode_result()),
    }
}

fn build_nested_tool_payload(
    tool_kind: CodeModeToolKind,
    tool_name: &ToolName,
    input: Option<JsonValue>,
) -> Result<ToolPayload, String> {
    match tool_kind {
        CodeModeToolKind::Function => build_function_tool_payload(tool_name, input),
        CodeModeToolKind::Freeform => build_freeform_tool_payload(tool_name, input),
    }
}

fn build_function_tool_payload(
    tool_name: &ToolName,
    input: Option<JsonValue>,
) -> Result<ToolPayload, String> {
    let arguments = serialize_function_tool_arguments(tool_name, input)?;
    Ok(ToolPayload::Function { arguments })
}

fn serialize_function_tool_arguments(
    tool_name: &ToolName,
    input: Option<JsonValue>,
) -> Result<String, String> {
    match input {
        None => Ok("{}".to_string()),
        Some(JsonValue::Object(map)) => serde_json::to_string(&JsonValue::Object(map))
            .map_err(|err| format!("failed to serialize tool `{tool_name}` arguments: {err}")),
        Some(_) => Err(format!(
            "tool `{tool_name}` expects a JSON object for arguments"
        )),
    }
}

fn build_freeform_tool_payload(
    tool_name: &ToolName,
    input: Option<JsonValue>,
) -> Result<ToolPayload, String> {
    match input {
        Some(JsonValue::String(input)) => Ok(ToolPayload::Custom { input }),
        _ => Err(format!("tool `{tool_name}` expects a string input")),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::build_nested_tool_payload;
    use code_mode_api::CodeModeToolKind;
    use features::Feature;
    use serde_json::json;
    use tool_service_api::ToolName;
    use tool_service_api::ToolPayload;

    async fn assert_worker_dispatches_nested_calls(code_mode_enabled: bool) {
        let (mut session, mut turn) = crate::session::tests::make_session_and_context().await;
        let mut config = (*turn.config).clone();
        if code_mode_enabled {
            config.features.enable(Feature::CodeMode).unwrap();
        } else {
            config.features.disable(Feature::CodeMode).unwrap();
        }
        turn.config = Arc::new(config);
        let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
            login::AuthMethod::from_api_key("dummy"),
            turn.config.model_provider.clone(),
            crate::test_support::model_provider_factory_for_tests(),
            turn.config.codex_home.to_path_buf(),
            Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        );
        session.services.agent_control = manager.agent_control();
        let session = Arc::new(session);
        let _ = session.self_weak.set(Arc::downgrade(&session));
        turn.session = Arc::downgrade(&session);
        let turn = Arc::new(turn);
        let _ = turn.self_weak.set(Arc::downgrade(&turn));
        assert_eq!(
            turn.config.features.enabled(Feature::CodeMode),
            code_mode_enabled
        );
        let host = crate::code_mode_cell_host::CellHost::new(
            &session,
            Arc::clone(&turn),
            "exec-call".to_string(),
            crate::session::tests::test_tool_inputs(Arc::clone(&session), Arc::clone(&turn)),
            Arc::new(tokio::sync::Mutex::new(
                thread_service_api::TurnDiffTracker::new(),
            )),
            model_service_api::unavailable_model_attempt_context(),
            None,
        ).expect("cell host");
        let nested_call = |name: &str| code_mode_api::CodeModeNestedToolCall {
            cell_id: "recorded-cell".to_string(),
            runtime_tool_call_id: "nested-call".to_string(),
            tool_name: ToolName::plain(name),
            tool_kind: CodeModeToolKind::Function,
            input: Some(json!({})),
        };
        let dispatch_error = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            host.invoke_tool(
                nested_call("host_dispatch_probe"),
                Box::pin(std::future::pending()),
            ),
        )
        .await
        .expect("nested call must complete through the continuation owner")
        .expect_err("the session fixture deliberately disables tool execution");
        assert!(
            dispatch_error
                .contains("DisabledToolServiceForTests does not dispatch host_dispatch_probe"),
            "host must reach the session tool dispatcher: {dispatch_error}"
        );
        let recursion_error = host
            .invoke_tool(nested_call("exec"), Box::pin(std::future::pending()))
            .await
            .expect_err("recursive exec");
        assert!(recursion_error.contains("exec cannot invoke itself"));
        let poll_event_error = host
            .invoke_tool(nested_call("poll_event"), Box::pin(std::future::pending()))
            .await
            .expect_err("nested poll_event must be rejected");
        assert!(poll_event_error.contains("exec cannot invoke `poll_event`"));
        session.close_code_mode_continuations().await;
        session.join_code_mode_continuations().await.unwrap();
        session.abort_all_tasks(protocol::protocol::TurnAbortReason::Interrupted).await;
    }

    #[tokio::test]
    async fn exec_worker_dispatches_nested_calls_with_code_mode_disabled() {
        assert_worker_dispatches_nested_calls(false).await;
    }

    #[tokio::test]
    async fn exec_worker_dispatches_nested_calls_with_code_mode_enabled() {
        assert_worker_dispatches_nested_calls(true).await;
    }

    #[test]
    fn build_nested_tool_payload_uses_function_kind() {
        let payload = build_nested_tool_payload(
            CodeModeToolKind::Function,
            &ToolName::plain("example"),
            Some(json!({ "value": 1 })),
        )
        .expect("function payload should serialize");

        match payload {
            ToolPayload::Function { arguments } => {
                assert_eq!(arguments, r#"{"value":1}"#.to_string());
            }
            other => panic!("expected function payload, got {other:?}"),
        }
    }

    #[test]
    fn build_nested_tool_payload_uses_freeform_kind() {
        let payload = build_nested_tool_payload(
            CodeModeToolKind::Freeform,
            &ToolName::plain("example"),
            Some(json!("hello")),
        )
        .expect("freeform payload should preserve string input");

        match payload {
            ToolPayload::Custom { input } => {
                assert_eq!(input, "hello".to_string());
            }
            other => panic!("expected freeform payload, got {other:?}"),
        }
    }
}
