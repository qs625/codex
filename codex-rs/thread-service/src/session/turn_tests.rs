use super::*;
use extension_api::ExtensionData;
use extension_api::TurnItemContributionFuture;
use extension_api::TurnItemContributor;
use pretty_assertions::assert_eq;
use protocol::items::AgentMessageContent;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputPayload;
use std::cell::Cell;
use std::sync::Arc;

use crate::stream_events_utils::InFlightToolResult;

struct RewriteAgentMessageContributor;

#[test]
fn source_usage_survives_model_and_telemetry_terminal_mapping() {
    let expected = protocol::protocol::SourceTokenUsage {
        input_tokens: protocol::protocol::SourceTokenCount::Integer { value: 19 },
        cached_input_tokens: protocol::protocol::SourceTokenCount::Invalid,
        ..Default::default()
    };
    let event = map_model_response_event(model_service_api::ModelResponseEvent::Completed {
        response_id: "source-sentinel".to_string(),
        token_usage: None,
        source_usage: expected.clone(),
        end_turn: Some(false),
    });
    match session_telemetry_response_event(&event) {
        SessionTelemetryResponseEvent::Completed {
            response_id, token_usage, source_usage, end_turn,
        } => {
            assert_eq!(response_id, "source-sentinel");
            assert_eq!(source_usage, expected);
            assert_eq!(token_usage, None);
            assert_eq!(end_turn, Some(false));
        }
        event => panic!("unexpected {event:?}"),
    }
}

#[test]
fn provider_tool_filter_removes_only_freeform_exec_and_is_request_scoped() {
    let specs = vec![
        tool_service_api::ToolSpec::Freeform(tool_service_api::FreeformTool {
            name: code_mode_api::PUBLIC_TOOL_NAME.to_string(),
            description: "execute code".to_string(),
            format: tool_service_api::FreeformToolFormat {
                r#type: "grammar".to_string(),
                syntax: "lark".to_string(),
                definition: "start: SOURCE".to_string(),
            },
        }),
        tool_service_api::ToolSpec::Freeform(tool_service_api::FreeformTool {
            name: "apply_patch".to_string(),
            description: "apply a patch".to_string(),
            format: tool_service_api::FreeformToolFormat {
                r#type: "grammar".to_string(),
                syntax: "lark".to_string(),
                definition: "start: PATCH".to_string(),
            },
        }),
        tool_service_api::ToolSpec::Function(tool_service_api::ResponsesApiTool {
            name: "lookup".to_string(),
            description: "look up a value".to_string(),
            strict: false,
            defer_loading: None,
            parameters: tool_service_api::JsonSchema::object(
                std::collections::BTreeMap::new(),
                None,
                None,
            ),
            output_schema: None,
        }),
    ];
    let deepseek_capabilities = model_service_api::ProviderCapabilities {
        freeform_exec_tool: false,
        ..model_service_api::ProviderCapabilities::default()
    };

    let deepseek_specs = filter_provider_tool_specs(specs.clone(), deepseek_capabilities);
    assert_eq!(
        deepseek_specs
            .iter()
            .map(tool_service_api::ToolSpec::name)
            .collect::<Vec<_>>(),
        vec!["apply_patch", "lookup"]
    );
    let deepseek_wire_tools =
        tool_service_api::create_tools_json_for_responses_api(&deepseek_specs)
            .expect("filtered tools should serialize");
    assert!(
        deepseek_wire_tools
            .iter()
            .all(|tool| tool["name"] != "exec")
    );
    assert!(
        deepseek_wire_tools
            .iter()
            .any(|tool| tool["type"] == "custom" && tool["name"] == "apply_patch")
    );
    assert!(
        deepseek_wire_tools
            .iter()
            .any(|tool| tool["type"] == "function" && tool["name"] == "lookup")
    );

    let openai_specs = filter_provider_tool_specs(
        specs.clone(),
        model_service_api::ProviderCapabilities::default(),
    );
    assert_eq!(openai_specs, specs);
}

#[test]
fn prompt_handoff_moves_model_input_without_cloning() {
    let retained_text = "x".repeat(1024 * 1024);
    let retained_ptr = retained_text.as_ptr();
    let input = vec![
        ResponseItem::Message {
            id: Some("message-1".to_string()),
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: retained_text,
            }],
            phase: None,
        },
        ResponseItem::FunctionCall {
            id: Some("call-item-1".to_string()),
            name: "lookup".to_string(),
            namespace: Some("tools".to_string()),
            arguments: "{\"query\":\"value\"}".to_string(),
            call_id: "call-1".to_string(),
        },
    ];
    let tools = vec![tool_service_api::ToolSpec::ImageGeneration {
        output_format: "png".to_string(),
    }];
    let base_instructions = protocol::models::BaseInstructions {
        text: "base instructions".to_string(),
    };
    let output_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "answer": {"type": "string"}
        }
    });
    let request = responses_model_request_from_prompt(
        Prompt {
            input,
            tools: tools.clone(),
            parallel_tool_calls: true,
            base_instructions: base_instructions.clone(),
            personality: Some(protocol::config_types::Personality::Pragmatic),
            output_schema: Some(output_schema.clone()),
            output_schema_strict: false,
        },
        None,
        "test-model".to_string(),
        Some(protocol::openai_models::ReasoningEffort::High),
        protocol::config_types::ReasoningSummary::Detailed,
        Some(protocol::config_types::ServiceTier::Fast),
        Some("turn-metadata".to_string()),
    );

    assert_eq!(request.input.len(), 2);
    let ResponseItem::Message { content, .. } = &request.input[0] else {
        panic!("expected first input item to remain a message");
    };
    let ContentItem::InputText { text } = &content[0] else {
        panic!("expected retained input text");
    };
    assert_eq!(text.len(), 1024 * 1024);
    assert!(text.bytes().all(|byte| byte == b'x'));
    assert_eq!(text.as_ptr(), retained_ptr);
    assert!(matches!(
        &request.input[1],
        ResponseItem::FunctionCall {
            call_id,
            arguments,
            ..
        } if call_id == "call-1" && arguments == "{\"query\":\"value\"}"
    ));
    assert_eq!(request.tools, tools);
    assert!(request.parallel_tool_calls);
    assert_eq!(request.base_instructions, base_instructions);
    assert_eq!(
        request.personality,
        Some(protocol::config_types::Personality::Pragmatic)
    );
    assert_eq!(request.output_schema, Some(output_schema));
    assert!(!request.output_schema_strict);
    assert_eq!(request.model.as_deref(), Some("test-model"));
    assert_eq!(
        request.reasoning_effort,
        Some(protocol::openai_models::ReasoningEffort::High)
    );
    assert_eq!(
        request.reasoning_summary,
        protocol::config_types::ReasoningSummary::Detailed
    );
    assert_eq!(
        request.service_tier,
        Some(protocol::config_types::ServiceTier::Fast)
    );
    assert_eq!(request.verbosity, None);
    assert_eq!(
        request.turn_metadata_header.as_deref(),
        Some("turn-metadata")
    );
}

#[test]
fn skill_name_counts_lower_borrows_precomputed_without_building() {
    let precomputed = HashMap::from([("skill".to_string(), 2)]);
    let build_count = Cell::new(0);

    let counts = borrow_or_build_skill_name_counts_lower(Some(&precomputed), || {
        build_count.set(build_count.get() + 1);
        HashMap::new()
    });

    assert_eq!(build_count.get(), 0);
    assert!(matches!(&counts, Cow::Borrowed(_)));
    assert_eq!(counts.as_ref(), &precomputed);
}

#[test]
fn skill_name_counts_lower_builds_fallback_once() {
    let expected = HashMap::from([("skill".to_string(), 2)]);
    let build_count = Cell::new(0);

    let counts = borrow_or_build_skill_name_counts_lower(None, || {
        build_count.set(build_count.get() + 1);
        expected.clone()
    });

    assert_eq!(build_count.get(), 1);
    assert!(matches!(&counts, Cow::Owned(_)));
    assert_eq!(counts.as_ref(), &expected);
}

impl TurnItemContributor for RewriteAgentMessageContributor {
    fn contribute<'a>(
        &'a self,
        _thread_store: &'a ExtensionData,
        _turn_store: &'a ExtensionData,
        item: &'a mut TurnItem,
    ) -> TurnItemContributionFuture<'a> {
        Box::pin(async move {
            if let TurnItem::AgentMessage(agent_message) = item {
                agent_message.content = vec![AgentMessageContent::Text {
                    text: "plan contributed assistant text".to_string(),
                }];
            }
            Ok(())
        })
    }
}

fn assistant_output_text(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn history_with_function_transaction(call_id: &str) -> context_manager::ContextManager {
    let items = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: call_id.to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: call_id.to_string(),
            output: FunctionCallOutputPayload::from_text("done".to_string()),
        },
    ];
    let mut history = context_manager::ContextManager::new();
    history.record_items(
        items.iter(),
        utils_output_truncation::TruncationPolicy::Tokens(10_000),
    );
    history
}

#[test]
fn invalid_model_input_recovery_requires_exact_complete_transaction() {
    let target = ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "call-1".to_string(),
    };
    let error = InvalidModelInputError {
        message: "invalid".to_string(),
        error_type: Some("invalid_request_error".to_string()),
        code: Some("invalid_value".to_string()),
        param: Some("input[3].arguments.outer".to_string()),
        input_index: Some(3),
        source: Some(target.clone()),
    };

    assert_eq!(
        recoverable_model_context_target(
            &error,
            &history_with_function_transaction("call-1"),
            &HashSet::new(),
        ),
        Some(target)
    );
}

#[test]
fn invalid_model_input_recovery_does_not_guess_for_malformed_param() {
    let target = ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "call-1".to_string(),
    };
    let error = InvalidModelInputError {
        message: "invalid".to_string(),
        error_type: Some("invalid_request_error".to_string()),
        code: Some("invalid_value".to_string()),
        param: Some("input[-1].arguments".to_string()),
        input_index: None,
        source: Some(target),
    };

    assert!(
        recoverable_model_context_target(
            &error,
            &history_with_function_transaction("call-1"),
            &HashSet::new(),
        )
        .is_none()
    );
}

#[tokio::test]
async fn terminal_tool_outcome_fails_closed_without_persistence_backend() {
    let (session, turn_context) = crate::session::tests::make_session_and_context().await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let mut in_flight = FuturesOrdered::new();
    let terminal: InFlightFuture<'static> = Box::pin(async {
        Ok(InFlightToolResult::FinishTurn(
            ResponseItem::FunctionCallOutput {
                call_id: "terminal-call".to_string(),
                output: FunctionCallOutputPayload::from_text("done".to_string()),
            },
        ))
    });
    in_flight.push_back(terminal);

    assert!(matches!(
        drain_in_flight(&mut in_flight, session, turn_context).await,
        Err(ProtocolErr::AmbiguousToolExecution { call_id, .. })
            if call_id == "terminal-call"
    ));
}

#[tokio::test]
async fn tool_search_output_without_call_id_fails_closed_before_history_write() {
    let (session, turn_context) = crate::session::tests::make_session_and_context().await;
    let output = ResponseItem::ToolSearchOutput {
        call_id: None,
        status: "completed".to_string(),
        execution: "client".to_string(),
        tools: Vec::new(),
    };

    assert!(matches!(
        record_durable_tool_output(output, &session, &turn_context).await,
        Err(ProtocolErr::AmbiguousToolExecution { call_id, .. })
            if call_id == "<missing-tool-search-call-id>"
    ));
    assert!(
        session.clone_history().await.raw_items().is_empty(),
        "an uncorrelated tool-search output must not enter model history"
    );
}

#[tokio::test]
async fn tool_checkpoint_fails_before_dispatch_without_persistence_backend() {
    let (session, turn_context) = crate::session::tests::make_session_and_context().await;
    let checkpoint = ResponseItem::FunctionCall {
        id: Some("item-1".to_string()),
        name: "side_effect".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-1".to_string(),
    };

    assert!(matches!(
        session
            .record_conversation_items_durable(
                &turn_context,
                std::slice::from_ref(&checkpoint),
                /*require_persistence*/ true,
            )
            .await,
        Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains("no persistence backend")
    ));
    assert!(
        !format!("{:?}", session.clone_history().await.raw_items()).contains("call-1"),
        "an unproven tool call must not enter executable model history"
    );
}

#[tokio::test]
async fn item_retraction_fails_closed_without_persistence_backend() {
    let (session, turn_context, rx) =
        crate::session::tests::make_session_and_context_with_rx().await;

    assert!(matches!(
        session
            .retract_items_durable(
                &turn_context,
                vec!["preview-item".to_string()],
                /*require_persistence*/ true,
            )
            .await,
        Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains("no persistence backend for item retraction")
    ));
    assert!(
        rx.try_recv().is_err(),
        "an undurable retraction must not be delivered to live clients"
    );
}

#[tokio::test]
async fn plan_mode_uses_contributed_turn_item_for_last_agent_message() {
    let (mut session, turn_context) = crate::session::tests::make_session_and_context().await;
    let mut builder = extension_api::ExtensionRegistryBuilder::new();
    builder.turn_item_contributor(Arc::new(RewriteAgentMessageContributor));
    session.services.extensions = Arc::new(builder.build());
    let turn_store = ExtensionData::new(turn_context.sub_id.clone());
    let mut state = PlanModeStreamState::new(&turn_context.sub_id);
    let mut last_agent_message = None;
    let item = assistant_output_text("original assistant text");

    let handled = handle_assistant_item_done_in_plan_mode(
        &session,
        &turn_context,
        &turn_store,
        &item,
        &mut state,
        /*previously_active_item*/ None,
        &mut last_agent_message,
        /*sampling_attempt_id*/ "test-attempt",
        /*assistant_message_display_id*/ None,
        /*suppress_assistant_message_display*/ false,
        /*compact_summary_display_usable*/ true,
        &mut HashSet::new(),
        &mut true,
    )
    .await
    .expect("plan-mode completion should persist");

    assert!(handled);
    assert_eq!(
        last_agent_message.as_deref(),
        Some("plan contributed assistant text")
    );
}

#[tokio::test]
async fn ambiguous_tool_execution_fails_closed_after_recording_later_determined_outputs() {
    let (session, turn_context) = crate::session::tests::make_session_and_context().await;
    let mut completed = vec![
        Err(ProtocolErr::AmbiguousToolExecution {
            call_id: "call-ambiguous".to_string(),
            reason: "executor channel closed".to_string(),
        }),
        Ok(InFlightToolResult::ReturnToModel(
            ResponseItem::FunctionCallOutput {
                call_id: "call-determined".to_string(),
                output: FunctionCallOutputPayload::from_text("determined output".to_string()),
            },
        )),
    ];
    let result = process_collected_tool_results(&mut completed, &session, &turn_context).await;

    assert!(matches!(
        result,
        Err(ProtocolErr::AmbiguousToolExecution { call_id, .. })
            if call_id == "call-ambiguous"
    ));
    assert!(completed.is_empty());
    assert!(
        !format!("{:?}", session.clone_history().await.raw_items()).contains("determined output"),
        "a tool output without durable storage must not be admitted to model history"
    );
}

#[test]
fn permanent_4xx_after_business_output_is_not_wrapped_as_retryable_partial_output() {
    let error = ProtocolErr::UnexpectedStatus(protocol::error::UnexpectedResponseError {
        status: http::StatusCode::PAYLOAD_TOO_LARGE,
        body: "Failed to buffer the request body: length limit exceeded".to_string(),
        url: None,
        cf_ray: None,
        request_id: None,
        identity_authorization_error: None,
        identity_error_code: None,
    });
    assert!(!error.is_retryable());

    // A permanent client error must surface as itself, even after partial
    // output: wrapping it in `StreamAfterPartialOutput` would advertise a
    // retry that can never succeed.
    let surfaced = non_replayable_after_business_output(error, /*received_business_output*/ true);
    assert!(matches!(
        surfaced,
        ProtocolErr::UnexpectedStatus(ref status)
            if status.status == http::StatusCode::PAYLOAD_TOO_LARGE
    ));
    assert!(!surfaced.is_retryable());
}

#[test]
fn retryable_error_after_business_output_still_becomes_non_replayable() {
    let surfaced = non_replayable_after_business_output(
        ProtocolErr::Stream("dropped mid-stream".to_string(), None),
        /*received_business_output*/ true,
    );
    assert!(matches!(surfaced, ProtocolErr::StreamAfterPartialOutput(_)));
    assert!(!surfaced.is_retryable());
}

#[test]
fn retry_budget_is_monotonic_and_never_resets() {
    // Mirrors the loop shape: `retries` may be reset by a transport switch, but
    // the budget only ever decrements, so the loop must terminate.
    let mut budget = RetryBudget::new(Some(3));
    let mut short_term_retries = 0u64;
    let mut total_retries = 0u64;
    let mut attempts = 0usize;
    loop {
        attempts += 1;
        if !budget.try_consume() {
            break;
        }
        total_retries += 1;
        short_term_retries += 1;
        // Simulate a successful transport switch on every attempt.
        if short_term_retries >= 1 {
            short_term_retries = 0;
        }
        assert!(attempts < 100, "budget must bound the loop");
    }
    assert_eq!(attempts, 4, "1 initial attempt + 3 retries");
    assert_eq!(total_retries, 3);
}

#[test]
fn retry_budget_with_zero_limit_allows_no_retry() {
    let mut budget = RetryBudget::new(Some(0));
    assert!(!budget.try_consume());
    assert!(!budget.try_consume());
}

#[test]
fn retry_budget_unlimited_never_exhausts() {
    let mut budget = RetryBudget::new(None);
    for _ in 0..1_000 {
        assert!(budget.try_consume());
    }
}

fn custom_call(call_id: &str) -> ResponseItem {
    ResponseItem::CustomToolCall {
        id: None,
        status: None,
        call_id: call_id.to_string(),
        name: "custom".to_string(),
        input: "{}".to_string(),
    }
}

fn custom_output(call_id: &str, text: &str) -> ResponseItem {
    ResponseItem::CustomToolCallOutput {
        call_id: call_id.to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_text(text.to_string()),
    }
}

fn test_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

/// Asserts that boundary `b` does not fall strictly inside a call/output pair.
fn assert_pair_not_split(items: &[ResponseItem], b: usize, boundary: &str, trim: usize) {
    if b == 0 || b >= items.len() {
        return;
    }
    let split = matches!(
        (&items[b - 1], &items[b]),
        (
            ResponseItem::CustomToolCall { call_id: a, .. },
            ResponseItem::CustomToolCallOutput { call_id: c, .. }
        ) if a == c
    ) || matches!(
        (&items[b - 1], &items[b]),
        (
            ResponseItem::CustomToolCallOutput { call_id: a, .. },
            ResponseItem::CustomToolCall { call_id: c, .. }
        ) if a == c
    );
    assert!(
        !split,
        "trim={trim} {boundary}={b} splits custom tool call/output"
    );
}

/// Builds a history where the naive plan splits a custom tool call (idx 2) from
/// its output (idx 3): `prefix_len = protected_start - min(protected_start + 1,
/// 64)`, so a protected current input at index 67 yields `prefix_len == 3`.
fn split_fixture() -> Vec<ResponseItem> {
    let mut items = vec![
        test_message("u0"),
        test_message("u1"),
        custom_call("c1"),
        custom_output("c1", "real output"),
    ];
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current")); // index 67
    items
}

/// Reproduction for the chronic `Custom tool call output is missing` ERROR.
///
/// `suffix_trim_plan` slices by raw index, so `prefix_len` can land *between* a
/// `CustomToolCall` and its `CustomToolCallOutput`. The compact request samples
/// only the prefix (`items[..prefix_len]`), so `for_prompt` sees the call with
/// no output and, in debug builds, `error_or_panic`s (release: inserts a
/// synthetic "aborted" output, silently dropping the real result). Snapping must
/// keep the pair whole on all three slice boundaries.
#[test]
fn prefix_boundary_never_splits_a_custom_tool_call_from_its_output() {
    let items = split_fixture();
    let protected = Some((67, 68));
    let raw = suffix_trim_plan(items.len(), protected, /*trim_suffix_items*/ 0).expect("raw plan");
    assert_eq!(raw.prefix_len, 3, "fixture must reproduce the split");

    for trim in 0..=4 {
        let Some(plan) = suffix_trim_plan(items.len(), protected, trim) else {
            continue;
        };
        let plan = snap_suffix_trim_plan_to_pairs(&items, plan);
        assert_pair_not_split(&items, plan.prefix_start, "prefix_start", trim);
        assert_pair_not_split(&items, plan.prefix_len, "prefix_len", trim);
        assert_pair_not_split(&items, plan.suffix_end, "suffix_end", trim);
    }
}

/// A pair that straddles `suffix_end` (call retained, output in the dropped
/// gap) must be retained whole rather than producing an orphan call.
#[test]
fn suffix_end_expands_to_retain_a_trailing_output() {
    let mut items = vec![
        test_message("u0"),
        custom_call("c1"),
        custom_output("c1", "o"),
    ];
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current"));
    let protected = Some((67, 68));
    for trim in 0..=8 {
        let Some(plan) = suffix_trim_plan(items.len(), protected, trim) else {
            continue;
        };
        let plan = snap_suffix_trim_plan_to_pairs(&items, plan);
        assert_pair_not_split(&items, plan.suffix_end, "suffix_end", trim);
    }
}

/// A pair that straddles `prefix_start` (call dropped, output retained) must be
/// kept whole instead of producing an orphan output.
#[test]
fn prefix_start_keeps_a_pair_whole() {
    let mut items = vec![
        test_message("u0"),
        custom_call("c1"),
        custom_output("c1", "o"),
    ];
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current"));
    let protected = Some((67, 68));
    for trim in 0..=8 {
        let Some(plan) = suffix_trim_plan(items.len(), protected, trim) else {
            continue;
        };
        let plan = snap_suffix_trim_plan_to_pairs(&items, plan);
        assert_pair_not_split(&items, plan.prefix_start, "prefix_start", trim);
    }
}

/// Interleaved parallel calls (`call_a, call_b, out_a, out_b`) form one merged
/// split range; every boundary must clear the whole cluster.
#[test]
fn interleaved_parallel_calls_are_not_split() {
    let mut items = vec![
        test_message("u0"),
        custom_call("a"),
        custom_call("b"),
        custom_output("a", "oa"),
        custom_output("b", "ob"),
    ];
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current"));
    let protected = Some((67, 68));
    for trim in 0..=8 {
        let Some(plan) = suffix_trim_plan(items.len(), protected, trim) else {
            continue;
        };
        let plan = snap_suffix_trim_plan_to_pairs(&items, plan);
        for b in [plan.prefix_start, plan.prefix_len, plan.suffix_end] {
            for (call_idx, out_idx) in [(1usize, 3usize), (2, 4)] {
                let splits = b > call_idx && b <= out_idx;
                assert!(
                    !splits,
                    "trim={trim} boundary={b} splits call@{call_idx} from output@{out_idx}: {plan:?}"
                );
            }
        }
    }
}

/// Reverse validation: the *unfixed* raw plan splits the pair, and projecting
/// its prefix for the prompt (what the compact request does) reproduces the
/// chronic `Custom tool call output is missing` panic. The snapped plan must
/// not.
#[test]
fn raw_split_prefix_reproduces_the_missing_output_panic() {
    let items = split_fixture();
    let protected = Some((67, 68));
    let raw = suffix_trim_plan(items.len(), protected, /*trim_suffix_items*/ 0).expect("raw plan");
    assert_eq!(raw.prefix_len, 3, "raw plan must split the pair");

    let prefix = items[raw.prefix_start..raw.prefix_len].to_vec();
    let projected = std::panic::catch_unwind(|| {
        context_manager::ContextManager::project_prompt_items(prefix, &[])
    });
    let panicked_with_missing = match projected {
        Ok(_) => false,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("");
            msg.contains("Custom tool call output is missing")
        }
    };
    assert!(
        panicked_with_missing,
        "the raw split prefix must reproduce the chronic missing-output error"
    );

    let snapped = snap_suffix_trim_plan_to_pairs(&items, raw);
    let snapped_prefix = items[snapped.prefix_start..snapped.prefix_len].to_vec();
    let ok = std::panic::catch_unwind(|| {
        context_manager::ContextManager::project_prompt_items(snapped_prefix, &[])
    });
    assert!(ok.is_ok(), "snapped prefix must not split the pair");
}

/// `suffix_end` expanding to retain a trailing output must never leave the call
/// retained without its output, and must never cross into the protected current
/// input. Because the protected input is a single `Message`, a pair never
/// straddles it, so expansion always lands at or before `protected_start`.
#[test]
fn suffix_end_retains_the_pair_without_crossing_protected_input() {
    // call at idx 65, output at idx 66, protected current input at idx 67.
    let mut items: Vec<ResponseItem> = (0..65).map(|_| test_message("history")).collect();
    items.push(custom_call("c1")); // 65
    items.push(custom_output("c1", "o")); // 66
    items.push(test_message("current")); // 67
    let protected = Some((67, 68));
    // trim=1 => raw suffix_end=66: the call (65) is retained but its output (66)
    // is dropped, which would be an orphan call. The fix must retain the output.
    let raw = suffix_trim_plan(items.len(), protected, /*trim_suffix_items*/ 1).expect("raw plan");
    assert_eq!(
        raw.suffix_end, 66,
        "fixture must reproduce the orphan-call split"
    );
    let plan = snap_suffix_trim_plan_to_pairs(&items, raw);
    assert_pair_not_split(&items, plan.suffix_end, "suffix_end", 1);
    assert!(
        plan.suffix_end >= 67,
        "trailing output must be retained (suffix_end covers idx 66): {plan:?}"
    );
    assert!(
        plan.suffix_end <= plan.protected_start,
        "suffix_end must not cross the protected input: {plan:?}"
    );
}

/// `pair_split_boundaries` pairs a `LocalShellCall` with a `FunctionCallOutput`
/// that shares its `call_id`, matching the normalizer's union. Uses only the
/// `LocalShellCall` path so dropping that branch makes the test fail.
#[test]
fn local_shell_call_pairs_with_a_function_call_output() {
    let mut items = vec![
        test_message("u0"),
        ResponseItem::LocalShellCall {
            id: None,
            call_id: Some("shared".to_string()),
            status: protocol::models::LocalShellStatus::Completed,
            action: protocol::models::LocalShellAction::Exec(
                protocol::models::LocalShellExecAction {
                    command: vec!["true".to_string()],
                    timeout_ms: None,
                    working_directory: None,
                    env: None,
                    user: None,
                },
            ),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "shared".to_string(),
            output: FunctionCallOutputPayload::from_text("o".to_string()),
        },
    ];
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current"));
    let protected = Some((67, 68));
    // Only a `LocalShellCall` (idx 1) pairs with the `FunctionCallOutput` (idx
    // 2): the union must produce the split range `[2, 2]`. If the LocalShellCall
    // branch were dropped, no range would exist and this assertion fails.
    assert_eq!(
        pair_split_boundaries(&items),
        vec![(2, 2)],
        "a LocalShellCall must pair with a FunctionCallOutput by call_id"
    );
    for trim in 0..=8 {
        let Some(plan) = suffix_trim_plan(items.len(), protected, trim) else {
            continue;
        };
        let plan = snap_suffix_trim_plan_to_pairs(&items, plan);
        if trim == 2 {
            // `trim=2` is the only plan whose raw `prefix_start` (2) lands on
            // the pair; the snap must move it down to keep the pair whole.
            assert_eq!(
                plan.prefix_start, 1,
                "trim=2 must snap prefix_start off the pair: {plan:?}"
            );
        }
        for b in [plan.prefix_start, plan.prefix_len, plan.suffix_end] {
            assert!(
                b != 2,
                "trim={trim} boundary={b} splits shared call/output pair: {plan:?}"
            );
        }
    }
}

/// A (corrupt) history that repeats one `call_id` with an output *before* a
/// later duplicate call must still yield a range spanning every occurrence, so
/// no boundary can split the pair apart.
#[test]
fn duplicate_call_id_spans_all_occurrences_regardless_of_order() {
    // out@1, out@9, call@5, all id "dup"; plus padding and a protected current
    // input at 67.
    let mut items: Vec<ResponseItem> = vec![
        test_message("u0"),
        custom_output("dup", "early output"), // 1
    ];
    while items.len() < 5 {
        items.push(test_message("history"));
    }
    items.push(custom_call("dup")); // 5
    while items.len() < 9 {
        items.push(test_message("history"));
    }
    items.push(custom_output("dup", "late output")); // 9
    while items.len() < 67 {
        items.push(test_message("history"));
    }
    items.push(test_message("current")); // 67

    assert_eq!(
        pair_split_boundaries(&items),
        vec![(2, 9)],
        "duplicate call_id must span min..=max over all occurrences"
    );
}

#[test]
fn retry_after_delay_is_not_clamped_to_local_cap() {
    // Server Retry-After must win over the 10min cap.
    let err = ProtocolErr::Stream(
        "rate limited".to_string(),
        Some(std::time::Duration::from_secs(3600)),
    );
    assert_eq!(retry_delay(&err, 1), std::time::Duration::from_secs(3600));
    let (source, retry_after) = retry_source(&err);
    assert_eq!(source, RetryAttemptSource::RetryAfter);
    assert_eq!(retry_after, Some(std::time::Duration::from_secs(3600)));
}

#[test]
fn transport_retry_source_prefers_retry_after_for_429() {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::RETRY_AFTER,
        http::HeaderValue::from_static("42"),
    );
    let err = transport_client_types::TransportError::Http {
        status: http::StatusCode::TOO_MANY_REQUESTS,
        url: None,
        headers: Some(headers),
        body: None,
    };
    let (source, retry_after) = transport_retry_source(&err);
    assert_eq!(source, RetryAttemptSource::RetryAfter);
    assert_eq!(retry_after, Some(std::time::Duration::from_secs(42)));
}

#[test]
fn transport_retry_source_is_backoff_without_retry_after() {
    let err = transport_client_types::TransportError::Timeout;
    let (source, retry_after) = transport_retry_source(&err);
    assert_eq!(source, RetryAttemptSource::Backoff);
    assert_eq!(retry_after, None);

    let err = transport_client_types::TransportError::Http {
        status: http::StatusCode::BAD_GATEWAY,
        url: None,
        headers: None,
        body: None,
    };
    let (source, retry_after) = transport_retry_source(&err);
    assert_eq!(source, RetryAttemptSource::Backoff);
    assert_eq!(retry_after, None);
}

#[test]
fn request_start_error_is_request_scope_only_when_retryable() {
    // Failures before any stream event (connect/headers/first-byte timeout) are
    // request-scope retries when retryable.
    assert!(matches!(
        request_start_error(ProtocolErr::Timeout),
        SamplingAttemptError::RequestLevelError(ProtocolErr::Timeout)
    ));
    assert!(matches!(
        request_start_error(ProtocolErr::ConnectionFailed(
            protocol::error::ConnectionFailedError {
                message: "reset".to_string(),
                status: None,
            }
        )),
        SamplingAttemptError::RequestLevelError(ProtocolErr::ConnectionFailed(_))
    ));
    // Non-retryable errors keep their normal handling (no request-scope card).
    assert!(matches!(
        request_start_error(ProtocolErr::Fatal("boom".to_string())),
        SamplingAttemptError::Error(ProtocolErr::Fatal(_))
    ));
    assert!(matches!(
        request_start_error(ProtocolErr::ContextWindowExceeded),
        SamplingAttemptError::Error(ProtocolErr::ContextWindowExceeded)
    ));
}

#[test]
fn backoff_delay_is_capped_and_jittered() {
    let err = ProtocolErr::Fatal("boom".to_string());
    let (source, retry_after) = retry_source(&err);
    assert_eq!(source, RetryAttemptSource::Backoff);
    assert_eq!(retry_after, None);

    let max = utils_backoff::DEFAULT_RETRY_MAX_DELAY;
    let base = utils_backoff::DEFAULT_RETRY_BASE_DELAY;
    // Every attempt stays within its jitter window and never exceeds the cap.
    for attempt in 1..=12u64 {
        let delay = retry_delay(&err, attempt);
        assert!(delay <= max, "attempt {attempt}: {delay:?} exceeds cap");
        let expected =
            (base.as_millis() as f64) * 2f64.powi(attempt.min(8) as i32 - 1);
        assert!(
            (delay.as_millis() as f64) <= expected * 1.1 + 1.0,
            "attempt {attempt}: {delay:?} above jitter upper bound for {expected}"
        );
    }
}

#[test]
fn retry_limit_three_state_semantics() {
    // None or explicit 0 = no retry limit; positive N = cap N (<=100).
    let provider = |configured: Option<u64>| model_service_api::ModelProviderInfo {
        stream_max_retries: configured,
        ..Default::default()
    };
    assert_eq!(provider(None).stream_max_retries(), None);
    assert_eq!(provider(Some(0)).stream_max_retries(), None);
    assert_eq!(provider(Some(5)).stream_max_retries(), Some(5));
    assert_eq!(provider(Some(1000)).stream_max_retries(), Some(100));
}

#[test]
fn loaded_deferred_servers_requires_strict_call_output_pairing() {
    use protocol::models::ResponseItem;

    let call = |call_id: &str, server: Option<&str>| ResponseItem::ToolSearchCall {
        id: None,
        call_id: Some(call_id.to_string()),
        status: None,
        execution: "client".to_string(),
        arguments: match server {
            Some(server) => serde_json::json!({ "server": server }),
            None => serde_json::json!({ "query": "calendar" }),
        },
    };
    let output = |call_id: &str| ResponseItem::ToolSearchOutput {
        call_id: Some(call_id.to_string()),
        status: "completed".to_string(),
        execution: "client".to_string(),
        tools: Vec::new(),
    };

    // Paired server load counts.
    assert_eq!(
        loaded_deferred_servers(&[call("c1", Some("rea")), output("c1")]),
        ["rea".to_string()].into_iter().collect()
    );

    // Call without output does not count (in-flight or pruned).
    assert!(loaded_deferred_servers(&[call("c1", Some("rea"))]).is_empty());

    // Output without call does not count (orphan).
    assert!(loaded_deferred_servers(&[output("c1")]).is_empty());

    // Query-mode calls never mark a server loaded, even when paired.
    assert!(loaded_deferred_servers(&[call("c1", None), output("c1")]).is_empty());

    // Mismatched call/output ids do not count.
    assert!(loaded_deferred_servers(&[call("c1", Some("rea")), output("c2")]).is_empty());
}
