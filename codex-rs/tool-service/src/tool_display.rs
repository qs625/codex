use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use protocol::protocol::BuiltinToolCallDisplayEvent;
use protocol::protocol::BuiltinToolCallStatus;
use protocol::protocol::EventMsg;
use serde_json::Value;
use serde_json::json;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCallOutcome;
use tool_service_api::ToolDispatchRequest;
use tool_service_api::ToolPayload;
use tool_service_api::ToolServiceFuture;

use crate::ToolService;
use crate::domains;
use crate::domains::ToolDomain;

fn needs_display(domain: ToolDomain, name: &str) -> bool {
    match domain {
        ToolDomain::Discovery | ToolDomain::Goal => true,
        ToolDomain::Function => matches!(
            name,
            "request_permissions" | "view_image"
        ),
        _ => false,
    }
}

fn bounded_text(text: &str) -> String {
    text.chars().take(4096).collect()
}

fn arguments(payload: &ToolPayload) -> Value {
    match payload {
        ToolPayload::Function { arguments } => serde_json::from_str(arguments)
            .unwrap_or_else(|_| json!({"unparsed": bounded_text(arguments)})),
        ToolPayload::Custom { input } => json!({"input": bounded_text(input)}),
        ToolPayload::ToolSearch { arguments } => json!(arguments),
    }
}

pub(super) fn dispatch<'a>(
    service: &'a ToolService,
    request: ToolDispatchRequest<'_>,
) -> ToolServiceFuture<'a, Result<ToolCallOutcome, FunctionCallError>> {
    let typed = ToolService::typed_request(request.tool.clone());
    let domain = domains::classify_tool_name(&typed, &request.call.tool_name);
    let wrap = needs_display(domain, &request.call.tool_name.name);
    let session = typed.session.clone();
    let turn = typed.turn.clone();
    let call_id = request.call.call_id.clone();
    let display_id = request.display_item_id.clone();
    let mut event = BuiltinToolCallDisplayEvent {
        thread_id: session.conversation_id(),
        turn_id: turn.runtime_turn_id_str().to_string(),
        id: display_id.clone(),
        tool: match &request.call.tool_name.namespace {
            Some(namespace) => format!("{namespace}.{}", request.call.tool_name.name),
            None => request.call.tool_name.name.clone(),
        },
        arguments: arguments(&request.call.payload),
        status: BuiltinToolCallStatus::InProgress,
        output: None,
        lifecycle_at_ms: 0,
    };
    let operation = service.dispatch_tool_inner(request);
    Box::pin(async move {
        if wrap {
            emit(session.as_ref(), turn.as_ref(), &mut event).await;
        }
        let (result, seen) = tool_service_api::tool_display_observation::observe(
            event.thread_id.to_string(),
            event.turn_id.clone(),
            call_id,
            display_id,
            operation,
        )
        .await;
        let terminal = match &result {
            Ok(ToolCallOutcome::ReturnToModel(output)) if wrap => {
                let status = if output.result.success_for_logging() {
                    BuiltinToolCallStatus::Completed
                } else {
                    BuiltinToolCallStatus::Failed
                };
                // Preserve the original typed body, including image content and
                // attachment tags. This is a display copy, not a model output.
                event.output = Some(output_for_display(
                    output.result.as_ref(),
                    &output.call_id,
                    &output.payload,
                ));
                Some((status, false))
            }
            Err(error) if wrap || !seen => {
                event.output = Some(json!({"error": bounded_text(&error.to_string())}));
                Some((BuiltinToolCallStatus::Failed, !wrap))
            }
            _ => None,
        };
        if let Some((status, needs_start)) = terminal {
            if needs_start {
                let output = event.output.take();
                emit(session.as_ref(), turn.as_ref(), &mut event).await;
                event.output = output;
            }
            event.status = status;
            emit(session.as_ref(), turn.as_ref(), &mut event).await;
        }
        result
    })
}

pub(crate) fn output_for_display(
    output: &dyn tool_service_api::ToolOutput,
    call_id: &str,
    payload: &ToolPayload,
) -> Value {
    json!(output.to_response_item(call_id, payload))
}

async fn emit(
    session: &dyn thread_service_api::ThreadContextCapability,
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
    event: &mut BuiltinToolCallDisplayEvent,
) {
    event.lifecycle_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    let msg = if event.status == BuiltinToolCallStatus::InProgress {
        EventMsg::BuiltinToolCallStarted(event.clone())
    } else {
        EventMsg::BuiltinToolCallCompleted(event.clone())
    };
    session.emit_event(turn, msg).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tool_service_api::ToolServiceApi;

    #[tokio::test]
    async fn effective_native_schema_inventory_has_explicit_display_policy() {
        use std::collections::BTreeSet;
        use tool_service_api::{ResponsesApiNamespaceTool, ToolName, ToolSpec};
        let (session, turn) = thread_service::test_support::make_session_and_context().await;
        let mut config = thread_service::test_support::code_mode_tool_spec_request(&session, &turn)
            .config
            .clone();
        config.environment_mode = tool_config::ToolEnvironmentMode::Single;
        config.shell_type = protocol::openai_models::ConfigShellToolType::UnifiedExec;
        config.image_gen_tool = true;
        let mut request =
            thread_service::test_support::code_mode_tool_spec_request(&session, &turn);
        let dynamic = [protocol::dynamic_tools::DynamicToolSpec {
            namespace: None,
            name: "fixture_dynamic".into(),
            description: "Fixture".into(),
            input_schema: json!({"type":"object","properties":{}}),
            defer_loading: false,
        }];
        request.config = &config;
        request.params.mcp_tools = Some(&[]);
        request.params.dynamic_tools = &dynamic;
        let typed = ToolService::typed_request(request);
        let mut specs = domains::model_visible_nested_specs(&typed);
        let code_mode = domains::code_mode::specs(&typed, &specs);
        specs.extend(code_mode);
        let mut names = BTreeSet::new();
        for spec in specs {
            match spec {
                ToolSpec::Namespace(namespace) => {
                    for tool in namespace.tools {
                        let ResponsesApiNamespaceTool::Function(tool) = tool;
                        let name = ToolName::new(Some(namespace.name.clone()), tool.name);
                        assert_ne!(
                            domains::classify_tool_name(&typed, &name),
                            ToolDomain::Legacy
                        );
                        names.insert(name.name);
                    }
                }
                ToolSpec::WebSearch { .. } | ToolSpec::ImageGeneration { .. } => {}
                spec => {
                    names.insert(spec.name().to_string());
                }
            }
        }
        assert!(names.remove("fixture_dynamic"));
        // The removed update_plan tool must not reappear in any spec surface,
        // including the code-mode exec definition list.
        assert!(!names.contains("update_plan"));
        let expected = "poll_event update_role list_models set_model apply_patch command_write_stdin tool_search exec_command list_commands request_permissions view_image get_goal create_goal update_goal imagegen list_mcp_resources list_mcp_resource_templates read_mcp_resource exec cancel_exec"
            .split_whitespace().map(str::to_string).collect::<BTreeSet<_>>();
        assert_eq!(names, expected);
        assert_eq!(names.len(), 20);
        let wrapped = names
            .iter()
            .filter(|name| {
                let namespace = (name.as_str() == "imagegen").then(|| "image_gen".to_string());
                let name = ToolName::new(namespace, (*name).clone());
                needs_display(domains::classify_tool_name(&typed, &name), &name.name)
            })
            .count();
        // `needs_display` wraps Discovery (tool_search), Goal
        // (get/create/update_goal) and Function (request_permissions,
        // view_image). The Workflow domain was removed in 6240f283d3; both
        // request_user_input and request_plugin_install are gone, so the
        // count is 6.
        assert_eq!(wrapped, 6);
    }

    #[tokio::test]
    async fn real_dispatch_preserves_goal_and_early_errors() {
        let (session, turn, runtime) =
            thread_service::test_support::make_session_and_context_with_native_runtime(
                None,
                |config| {
                    let _ = config.features.enable(features::Feature::Goals);
                },
            )
            .await;
        let agent: Arc<dyn crate::AgentToolRuntime> = runtime.clone();
        let approvals = Arc::new(approval_service::ApprovalService);
        let service = ToolService::new(
            approvals.clone(),
            Arc::new(command_service::CommandService::new()),
            Arc::new(goal_service::GoalService),
            Arc::new(mcp_service::McpService::new(approvals)),
            Arc::new(permissions_service::PermissionsService),
            Arc::downgrade(&agent),
        );
        for (index, (name, args)) in [
            ("get_goal", "{}"),
            (
                "create_goal",
                r#"{"objective":"isolated tool display test"}"#,
            ),
            ("get_goal", "{}"),
            ("update_goal", r#"{"status":"complete"}"#),
            ("list_models", "{}"),
            ("get_goal", "{"),
            ("list_commands", "{"),
            ("read_agent", "{"),
            ("list_mcp_resources", "{}"),
            ("list_mcp_resource_templates", "{}"),
            (
                "read_mcp_resource",
                r#"{"server":"missing-test-server","uri":"test://missing"}"#,
            ),
            ("list_mcp_resources", "{"),
            ("apply_patch", "not a patch"),
            ("exec", "return 1"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("display-test-{index}");
            let before = thread_service::test_support::display_events_for_test(&session)
                .await
                .len();
            let result = service
                .dispatch_tool(ToolDispatchRequest {
                    tool: thread_service::test_support::code_mode_tool_spec_request(
                        &session, &turn,
                    ),
                    attempt_context: model_service_api::unavailable_model_attempt_context(),
                    cancellation_token: tokio_util::sync::CancellationToken::new(),
                    tracker: Arc::new(tokio::sync::Mutex::new(
                        thread_service_api::TurnDiffTracker::new(),
                    )),
                    call: tool_service_api::ToolCall {
                        call_id: id.clone(),
                        tool_name: tool_service_api::ToolName::new(None, name),
                        payload: if matches!(name, "apply_patch" | "exec") {
                            ToolPayload::Custom { input: args.into() }
                        } else {
                            ToolPayload::Function {
                                arguments: args.into(),
                            }
                        },
                    },
                    display_item_id: id.clone(),
                    source: tool_service_api::ToolCallSource::Direct,
                    code_mode_host: None,
                })
                .await;
            let expected_ok = index <= 5;
            if expected_ok {
                assert!(
                    result.is_ok(),
                    "{name}: {}",
                    result
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default()
                );
            }
            let events = thread_service::test_support::display_events_for_test(&session).await;
            let lifecycle = events[before..]
                .iter()
                .filter_map(|item| match item {
                    protocol::protocol::RolloutItem::EventMsg(
                        EventMsg::BuiltinToolCallStarted(e) | EventMsg::BuiltinToolCallCompleted(e),
                    ) if e.id == id => Some(e),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let resource_producer =
                name.starts_with("list_mcp_") && args == "{}" || name == "read_mcp_resource";
            if resource_producer {
                assert_eq!(lifecycle.len(), 0, "{name} must keep its existing producer");
                let typed_events = events[before..].iter().filter(|item| matches!(item,
                    protocol::protocol::RolloutItem::EventMsg(EventMsg::ItemStarted(e))
                        if matches!(&e.item, protocol::items::TurnItem::McpToolCall(item) if item.id == id)
                ) || matches!(item,
                    protocol::protocol::RolloutItem::EventMsg(EventMsg::ItemCompleted(e))
                        if matches!(&e.item, protocol::items::TurnItem::McpToolCall(item) if item.id == id)
                )).count();
                assert_eq!(typed_events, 2, "{name}");
                continue;
            }
            assert_eq!(lifecycle.len(), 2, "{name}");
            assert_eq!(lifecycle[0].status, BuiltinToolCallStatus::InProgress);
            if let Ok(ToolCallOutcome::ReturnToModel(output)) = result {
                let response_item =
                    output
                        .result
                        .to_response_item(&output.call_id, &output.payload);
                // Model-domain tools (list_models / set_model) emit their own
                // typed display payload; the generic wrapped path emits the
                // function_call_output response item.
                let expected_display_output = if name == "list_models" {
                    let protocol::models::ResponseInputItem::FunctionCallOutput { output, .. } =
                        response_item
                    else {
                        panic!("list_models must return a function call output");
                    };
                    let text = output
                        .body
                        .to_text()
                        .expect("list_models display output must be text");
                    serde_json::from_str::<Value>(&text)
                        .expect("list_models display output must be JSON")
                } else {
                    json!(response_item)
                };
                assert_eq!(lifecycle[1].output, Some(expected_display_output), "{name}");
            } else {
                assert_eq!(lifecycle[1].status, BuiltinToolCallStatus::Failed, "{name}");
            }
        }
        let failing_goal = Arc::new(domains::goal::tests::MockGoalApi::failing_refresh());
        let mut refresh_service = service;
        refresh_service.goal_api = failing_goal.clone();
        let result = refresh_service
            .dispatch_tool(ToolDispatchRequest {
                tool: thread_service::test_support::code_mode_tool_spec_request(&session, &turn),
                attempt_context: model_service_api::unavailable_model_attempt_context(),
                cancellation_token: tokio_util::sync::CancellationToken::new(),
                tracker: Arc::new(tokio::sync::Mutex::new(
                    thread_service_api::TurnDiffTracker::new(),
                )),
                call: tool_service_api::ToolCall {
                    call_id: "refresh-error".into(),
                    tool_name: tool_service_api::ToolName::plain("create_goal"),
                    payload: ToolPayload::Function {
                        arguments: r#"{"objective":"refresh failure"}"#.into(),
                    },
                },
                display_item_id: "refresh-error".into(),
                source: tool_service_api::ToolCallSource::Direct,
                code_mode_host: None,
            })
            .await;
        assert!(
            matches!(result, Err(FunctionCallError::RespondToModel(ref error)) if error == "injected final refresh failure")
        );
        assert_eq!(
            failing_goal.reads.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            failing_goal
                .creates
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        let events = thread_service::test_support::display_events_for_test(&session).await;
        assert!(events.iter().any(|item| matches!(item,
            protocol::protocol::RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(e))
                if e.id == "refresh-error" && e.status == BuiltinToolCallStatus::Failed
                && e.output == Some(json!({"error": "injected final refresh failure"}))
        )));
    }
}
