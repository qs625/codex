use std::sync::Arc;

use codex_code_mode_api::CodeModeBoxResultFuture;
use codex_code_mode_api::CodeModeNestedToolCall;
use codex_code_mode_api::CodeModeRuntimeService;
use codex_code_mode_api::CodeModeToolKind;
use codex_code_mode_api::CodeModeTurnHost;
use codex_code_mode_api::CodeModeTurnWorker;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseInputItem;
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

const PUBLIC_TOOL_NAME: &str = codex_code_mode_api::PUBLIC_TOOL_NAME;

/// Returns true for the un-namespaced code-mode `exec` tool.
fn is_exec_tool_name(tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none() && tool_name.name == PUBLIC_TOOL_NAME
}

#[derive(Clone)]
pub(crate) struct ExecContext {
    pub(super) session: Arc<Session>,
    pub(super) turn: Arc<TurnContext>,
}

pub(crate) fn start_turn_worker(
    service: &Arc<dyn CodeModeRuntimeService>,
    session: &Arc<Session>,
    turn: &Arc<TurnContext>,
    tool_inputs: Arc<crate::session::turn::TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
) -> Option<Box<dyn CodeModeTurnWorker>> {
    // Exec is available alongside direct tools, independently of CodeMode.
    // Every exposed exec needs a consumer for its nested calls.
    let exec = ExecContext {
        session: Arc::clone(session),
        turn: Arc::clone(turn),
    };
    let host = Arc::new(CoreTurnHost {
        exec,
        tool_inputs,
        tracker,
        attempt_context,
        cancellation_token,
    });
    Some(service.start_turn_worker(host))
}

struct CoreTurnHost {
    exec: ExecContext,
    tool_inputs: Arc<crate::session::turn::TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
}

impl CodeModeTurnHost for CoreTurnHost {
    fn invoke_tool(
        &self,
        invocation: CodeModeNestedToolCall,
        cancellation: codex_code_mode_api::CodeModeBoxFuture<'static, ()>,
    ) -> CodeModeBoxResultFuture<'_, JsonValue> {
        let exec = self.exec.clone();
        let tool_inputs = Arc::clone(&self.tool_inputs);
        let tracker = Arc::clone(&self.tracker);
        let attempt_context = Arc::clone(&self.attempt_context);
        let cancellation_token = self.cancellation_token.child_token();
        Box::pin(async move {
            let call = call_nested_tool(
                exec,
                tool_inputs,
                tracker,
                attempt_context,
                invocation,
                cancellation_token.clone(),
            );
            tokio::pin!(call);
            let result = tokio::select! {
                result = &mut call => result,
                _ = cancellation => {
                    cancellation_token.cancel();
                    call.await
                }
            };
            result.map_err(|error| error.to_string())
        })
    }

    fn notify(
        &self,
        call_id: String,
        cell_id: String,
        text: String,
    ) -> CodeModeBoxResultFuture<'_, ()> {
        let exec = self.exec.clone();
        Box::pin(async move {
            if text.trim().is_empty() {
                return Ok(());
            }
            exec.session
                .inject_hook_inspectable_items(vec![ResponseInputItem::CustomToolCallOutput {
                    call_id,
                    name: Some(PUBLIC_TOOL_NAME.to_string()),
                    output: FunctionCallOutputPayload::from_text(text),
                }])
                .await
                .map_err(|_| {
                    format!(
                        "failed to inject exec notify message for cell {cell_id}: no active turn"
                    )
                })
        })
    }
}

async fn call_nested_tool(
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
    let outcome = crate::session::turn::dispatch_tool_call(
        Arc::clone(&exec.session.services.tool_service),
        Arc::clone(&exec.session),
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
        tool_service_api::ToolCallOutcome::FinishTurn => Err(FunctionCallError::Fatal(
            "terminal control tools cannot run as nested code-mode tools".to_string(),
        )),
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
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::Mutex;

    use super::build_nested_tool_payload;
    use codex_code_mode_api::CodeModeBoxFuture;
    use codex_code_mode_api::CodeModeBoxResultFuture;
    use codex_code_mode_api::CodeModeRuntimeService;
    use codex_code_mode_api::CodeModeToolKind;
    use codex_code_mode_api::CodeModeTurnHost;
    use codex_code_mode_api::CodeModeTurnWorker;
    use codex_code_mode_api::ExecuteRequest;
    use codex_code_mode_api::RuntimeResponse;
    use codex_code_mode_api::WaitOutcome;
    use codex_code_mode_api::WaitRequest;
    use codex_features::Feature;
    use serde_json::Value;
    use serde_json::json;
    use tokio_util::sync::CancellationToken;
    use tool_service_api::ToolName;
    use tool_service_api::ToolPayload;

    #[derive(Default)]
    struct RecordingRuntime {
        host: Mutex<Option<Arc<dyn CodeModeTurnHost>>>,
    }

    struct RecordingWorker;

    impl CodeModeTurnWorker for RecordingWorker {}

    impl CodeModeRuntimeService for RecordingRuntime {
        fn stored_values(&self) -> CodeModeBoxFuture<'_, HashMap<String, Value>> {
            Box::pin(async { HashMap::new() })
        }

        fn replace_stored_values(
            &self,
            _values: HashMap<String, Value>,
        ) -> CodeModeBoxFuture<'_, ()> {
            Box::pin(async {})
        }

        fn allocate_cell_id(&self) -> String {
            "recorded-cell".to_string()
        }

        fn execute(
            &self,
            _request: ExecuteRequest,
            _cancellation: CodeModeBoxFuture<'static, ()>,
        ) -> CodeModeBoxResultFuture<'_, RuntimeResponse> {
            Box::pin(async { panic!("host regression must not execute JavaScript") })
        }

        fn wait(&self, _request: WaitRequest) -> CodeModeBoxResultFuture<'_, WaitOutcome> {
            Box::pin(async { panic!("host regression must not wait on JavaScript") })
        }

        fn start_turn_worker(
            &self,
            host: Arc<dyn CodeModeTurnHost>,
        ) -> Box<dyn CodeModeTurnWorker> {
            assert!(self.host.lock().expect("host lock").replace(host).is_none());
            Box::new(RecordingWorker)
        }
    }

    async fn assert_worker_dispatches_nested_calls(code_mode_enabled: bool) {
        let (session, turn) = crate::test_support::make_session_and_context_with(None, |config| {
            if code_mode_enabled {
                config.features.enable(Feature::CodeMode);
            } else {
                config.features.disable(Feature::CodeMode);
            }
        })
        .await;
        assert_eq!(
            turn.config.features.enabled(Feature::CodeMode),
            code_mode_enabled
        );
        let runtime = Arc::new(RecordingRuntime::default());
        let service: Arc<dyn CodeModeRuntimeService> = runtime.clone();
        let _worker = super::start_turn_worker(
            &service,
            &session,
            &turn,
            crate::session::tests::test_tool_inputs(Arc::clone(&session), Arc::clone(&turn)),
            Arc::new(tokio::sync::Mutex::new(
                thread_service_api::TurnDiffTracker::new(),
            )),
            model_service_api::unavailable_model_attempt_context(),
            CancellationToken::new(),
        )
        .expect("exec must have a worker regardless of CodeMode visibility");
        let host = runtime
            .host
            .lock()
            .expect("host lock")
            .clone()
            .expect("registered host");
        let nested_call = |name: &str| codex_code_mode_api::CodeModeNestedToolCall {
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
        .expect("nested call must complete instead of hanging without a worker")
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
