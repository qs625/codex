use super::*;
use codex_extension_api::ExtensionData;
use codex_extension_api::TurnItemContributionFuture;
use codex_extension_api::TurnItemContributor;
use pretty_assertions::assert_eq;
use protocol::items::AgentMessageContent;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputPayload;
use std::cell::Cell;
use std::sync::Arc;

use crate::stream_events_utils::InFlightToolResult;

struct RewriteAgentMessageContributor;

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

fn history_with_function_transaction(call_id: &str) -> codex_context_manager::ContextManager {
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
    let mut history = codex_context_manager::ContextManager::new();
    history.record_items(
        items.iter(),
        codex_utils_output_truncation::TruncationPolicy::Tokens(10_000),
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
        Err(CodexErr::AmbiguousToolExecution { call_id, .. })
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
        Err(CodexErr::AmbiguousToolExecution { call_id, .. })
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
        Err(CodexErr::DurableCheckpointFailed(message))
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
        Err(CodexErr::DurableCheckpointFailed(message))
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
    let mut builder = codex_extension_api::ExtensionRegistryBuilder::new();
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
        &mut HashSet::new(),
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
        Err(CodexErr::AmbiguousToolExecution {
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
        Err(CodexErr::AmbiguousToolExecution { call_id, .. })
            if call_id == "call-ambiguous"
    ));
    assert!(completed.is_empty());
    assert!(
        !format!("{:?}", session.clone_history().await.raw_items()).contains("determined output"),
        "a tool output without durable storage must not be admitted to model history"
    );
}
