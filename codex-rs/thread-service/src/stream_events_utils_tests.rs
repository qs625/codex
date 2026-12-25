use super::HandleOutputCtx;
use super::TurnItemContributorPolicy;
use super::finalize_non_tool_response_item;
use super::handle_non_tool_response_item;
use super::handle_output_item_done;
use super::image_generation_artifact_path;
use super::save_image_generation_result;
use super::scoped_model_stream_item_id;
use crate::session::history_test_support::SessionHistoryTestSupport;
use crate::session::tests::make_session_and_context;
use crate::session::tests::test_tool_inputs;
use extension_api::ExtensionData;
use extension_api::TurnItemContributionFuture;
use extension_api::TurnItemContributor;
use utils_absolute_path::test_support::PathExt;
use pretty_assertions::assert_eq;
use protocol::error::ProtocolErr;
use protocol::items::AgentMessageContent;
use protocol::items::TurnItem;
use protocol::memory_citation::MemoryCitation;
use protocol::models::ContentItem;
use protocol::models::MessagePhase;
use protocol::models::ResponseItem;
use std::sync::Arc;
use thread_service_api::TurnDiffTracker;
use tokio_util::sync::CancellationToken;

#[test]
fn model_stream_display_ids_are_scoped_per_sampling_attempt() {
    let first = scoped_model_stream_item_id("first", "provider-item");
    let second = scoped_model_stream_item_id("second", "provider-item");

    assert_ne!(first, second);
    assert_eq!(first, "provider-item-attempt-first");
    assert_eq!(second, "provider-item-attempt-second");
}

fn assistant_output_text(text: &str) -> ResponseItem {
    assistant_output_text_with_phase(text, /*phase*/ None)
}

fn assistant_output_text_with_phase(text: &str, phase: Option<MessagePhase>) -> ResponseItem {
    ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase,
    }
}

#[tokio::test]
async fn finalize_non_tool_response_item_strips_citations_from_assistant_message() {
    let (session, turn_context) = make_session_and_context().await;
    let item = assistant_output_text(
        "hello<oai-mem-citation><citation_entries>\nMEMORY.md:1-2|note=[x]\n</citation_entries>\n<rollout_ids>\n019cc2ea-1dff-7902-8d40-c8f6e5d83cc4\n</rollout_ids></oai-mem-citation> world",
    );

    let finalized = finalize_non_tool_response_item(
        &session,
        &turn_context,
        TurnItemContributorPolicy::Skip,
        &item,
        /*plan_mode*/ false,
    )
    .await
    .expect("assistant message should parse");

    let TurnItem::AgentMessage(agent_message) = finalized.turn_item else {
        panic!("expected agent message");
    };
    let text = agent_message
        .content
        .iter()
        .map(|entry| match entry {
            protocol::items::AgentMessageContent::Text { text } => text.as_str(),
        })
        .collect::<String>();
    assert_eq!(text, "hello world");
    let memory_citation = agent_message
        .memory_citation
        .expect("memory citation should be parsed");
    assert_eq!(memory_citation.entries.len(), 1);
    assert_eq!(memory_citation.entries[0].path, "MEMORY.md");
    assert_eq!(
        memory_citation.rollout_ids,
        vec!["019cc2ea-1dff-7902-8d40-c8f6e5d83cc4".to_string()]
    );
}

struct TestTurnItemContributor;

#[derive(Debug)]
struct TurnItemContributorRan;

impl TurnItemContributor for TestTurnItemContributor {
    fn contribute<'a>(
        &'a self,
        _thread_store: &'a ExtensionData,
        turn_store: &'a ExtensionData,
        item: &'a mut TurnItem,
    ) -> TurnItemContributionFuture<'a> {
        Box::pin(async move {
            turn_store.insert(TurnItemContributorRan);
            if let TurnItem::AgentMessage(agent_message) = item {
                agent_message.memory_citation = Some(MemoryCitation {
                    entries: Vec::new(),
                    rollout_ids: Vec::new(),
                });
            }
            Ok(())
        })
    }
}

struct RewriteAgentMessageContributor;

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
                    text: "contributed assistant text".to_string(),
                }];
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn handle_non_tool_response_item_runs_turn_item_contributors_only_when_requested() {
    let (mut session, turn_context) = make_session_and_context().await;
    let mut builder = extension_api::ExtensionRegistryBuilder::new();
    builder.turn_item_contributor(Arc::new(TestTurnItemContributor));
    session.services.extensions = Arc::new(builder.build());
    let turn_store = ExtensionData::new(turn_context.sub_id.clone());
    let item = assistant_output_text(
        "hello<oai-mem-citation>ignored by memory parser</oai-mem-citation> world",
    );

    let provisional_turn_item = handle_non_tool_response_item(
        &session,
        &turn_context,
        TurnItemContributorPolicy::Skip,
        &item,
    )
    .await
    .expect("assistant message should parse");

    assert!(turn_store.get::<TurnItemContributorRan>().is_none());
    let TurnItem::AgentMessage(provisional_agent_message) = provisional_turn_item else {
        panic!("expected agent message");
    };
    assert_eq!(provisional_agent_message.memory_citation, None);

    let finalized = finalize_non_tool_response_item(
        &session,
        &turn_context,
        TurnItemContributorPolicy::Run(&turn_store),
        &item,
        /*plan_mode*/ false,
    )
    .await
    .expect("assistant message should parse");

    assert!(turn_store.get::<TurnItemContributorRan>().is_some());
    let TurnItem::AgentMessage(agent_message) = finalized.turn_item else {
        panic!("expected agent message");
    };
    assert!(agent_message.memory_citation.is_some());
    let text = agent_message
        .content
        .iter()
        .map(|entry| match entry {
            protocol::items::AgentMessageContent::Text { text } => text.as_str(),
        })
        .collect::<String>();
    assert_eq!(text, "hello world");
}

#[tokio::test]
async fn handle_output_item_done_returns_contributed_last_agent_message() {
    let (mut session, turn_context) = make_session_and_context().await;
    let mut builder = extension_api::ExtensionRegistryBuilder::new();
    builder.turn_item_contributor(Arc::new(RewriteAgentMessageContributor));
    session.services.extensions = Arc::new(builder.build());
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let item = assistant_output_text("original assistant text");
    let mut ctx = HandleOutputCtx {
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::new(ExtensionData::new(turn_context.sub_id.clone())),
        tool_inputs: test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context)),
        turn_diff_tracker: tracker,
        cancellation_token: CancellationToken::new(),
        sampling_attempt_id: "test-attempt".to_string(),
        assistant_message_display_id: None,
        suppress_assistant_message_display: false,
        compact_summary_display_usable: true,
        attempt_context: model_service_api::unavailable_model_attempt_context(),
        tool_parallel_gate: Arc::new(crate::tool_parallel::ToolParallelGate::new()),
    };

    let output = handle_output_item_done(&mut ctx, item, /*previously_active_item*/ None)
        .await
        .expect("assistant message should complete");

    assert_eq!(
        output.last_agent_message.as_deref(),
        Some("contributed assistant text")
    );
}

#[tokio::test]
async fn handle_output_item_done_keeps_marker_looking_assistant_text_as_message() {
    let (session, turn_context) = make_session_and_context().await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let text = concat!(
        "before ",
        "<<<MORPHEUS_ARTIFACT {\"title\":\"Demo\",\"mime_type\":\"text/html\",\"language\":\"html\"}>>>",
        "<p>Hello</p>",
        "<<<END_MORPHEUS_ARTIFACT>>>",
        " after"
    );
    let item = assistant_output_text(text);
    let mut ctx = HandleOutputCtx {
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::new(ExtensionData::new(turn_context.sub_id.clone())),
        tool_inputs: test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context)),
        turn_diff_tracker: tracker,
        cancellation_token: CancellationToken::new(),
        sampling_attempt_id: "test-attempt".to_string(),
        assistant_message_display_id: None,
        suppress_assistant_message_display: false,
        compact_summary_display_usable: true,
        attempt_context: model_service_api::unavailable_model_attempt_context(),
        tool_parallel_gate: Arc::new(crate::tool_parallel::ToolParallelGate::new()),
    };

    let output = handle_output_item_done(&mut ctx, item, /*previously_active_item*/ None)
        .await
        .expect("assistant message should complete");

    assert_eq!(output.last_agent_message.as_deref(), Some(text));
}

async fn assert_malformed_tool_search_is_quarantined(call_id: Option<&str>, item_id: Option<&str>) {
    let (session, turn_context) = make_session_and_context().await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let item = ResponseItem::ToolSearchCall {
        id: item_id.map(str::to_string),
        call_id: call_id.map(str::to_string),
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"query": {"not": "a string"}}),
    };
    let expected_fingerprint =
        protocol::models::model_context_item_fingerprint(&item).expect("fingerprint");
    let mut ctx = HandleOutputCtx {
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::new(ExtensionData::new(turn_context.sub_id.clone())),
        tool_inputs: test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context)),
        turn_diff_tracker: tracker,
        cancellation_token: CancellationToken::new(),
        sampling_attempt_id: "test-attempt".to_string(),
        assistant_message_display_id: None,
        suppress_assistant_message_display: false,
        compact_summary_display_usable: true,
        attempt_context: model_service_api::unavailable_model_attempt_context(),
        tool_parallel_gate: Arc::new(crate::tool_parallel::ToolParallelGate::new()),
    };

    let output = handle_output_item_done(&mut ctx, item, None)
        .await
        .expect("malformed tool call should be recoverable");

    assert!(output.needs_follow_up);
    assert!(output.model_context_rewritten);
    assert!(output.tool_future.is_none());
    let history = session.clone_history().await;
    assert!(history.raw_items().iter().any(|item| matches!(
        item,
        ResponseItem::ModelContextQuarantine {
            target:
                protocol::error::ModelContextQuarantineReference::ModelItem {
                    kind: protocol::error::ModelInputItemKind::ToolSearchCall,
                    call_id: quarantined_call_id,
                    item_id: quarantined_item_id,
                    fingerprint,
                },
            ..
        } if quarantined_call_id.as_deref() == call_id.filter(|call_id| !call_id.is_empty())
            && quarantined_item_id.as_deref() == item_id
            && fingerprint == &expected_fingerprint
    )));
    assert!(!history.raw_items().iter().any(|item| matches!(
        item,
        ResponseItem::FunctionCallOutput { call_id, .. } if call_id.is_empty()
    ) || matches!(
        item,
        ResponseItem::ToolSearchOutput { call_id, .. }
            if call_id.as_deref().is_none_or(str::is_empty)
    )));
    let prompt = history.for_prompt(&turn_context.model_info.input_modalities);
    assert!(matches!(
        prompt.as_slice(),
        [ResponseItem::ModelContextQuarantine { .. }]
    ));
    assert!(!prompt.iter().any(|item| matches!(
        item,
        ResponseItem::ToolSearchCall { .. } | ResponseItem::ToolSearchOutput { .. }
    )));
}

#[tokio::test]
async fn malformed_tool_search_is_quarantined_without_empty_call_output() {
    assert_malformed_tool_search_is_quarantined(Some("search-invalid"), None).await;
}

#[tokio::test]
async fn malformed_tool_search_with_empty_call_id_is_excluded_from_prompt() {
    assert_malformed_tool_search_is_quarantined(Some(""), Some("tool-search-item")).await;
}

#[tokio::test]
async fn malformed_tool_search_without_call_id_is_excluded_from_prompt() {
    assert_malformed_tool_search_is_quarantined(None, None).await;
}

#[tokio::test]
async fn malformed_tool_search_with_duplicate_call_id_only_excludes_current_item() {
    let (session, turn_context) = make_session_and_context().await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    session
        .replace_history_for_test(
            vec![
                ResponseItem::ToolSearchCall {
                    id: None,
                    call_id: Some("search-duplicate".to_string()),
                    status: Some("completed".to_string()),
                    execution: "client".to_string(),
                    arguments: serde_json::json!({"query": "valid historical search"}),
                },
                ResponseItem::ToolSearchOutput {
                    call_id: Some("search-duplicate".to_string()),
                    status: "completed".to_string(),
                    execution: "client".to_string(),
                    tools: Vec::new(),
                },
            ],
            None,
        )
        .await;
    let malformed = ResponseItem::ToolSearchCall {
        id: Some("malformed-current".to_string()),
        call_id: Some("search-duplicate".to_string()),
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"query": {"not": "a string"}}),
    };
    let malformed_fingerprint =
        protocol::models::model_context_item_fingerprint(&malformed).expect("fingerprint");
    let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let mut ctx = HandleOutputCtx {
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::new(ExtensionData::new(turn_context.sub_id.clone())),
        tool_inputs: test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context)),
        turn_diff_tracker: tracker,
        cancellation_token: CancellationToken::new(),
        sampling_attempt_id: "test-attempt".to_string(),
        assistant_message_display_id: None,
        suppress_assistant_message_display: false,
        compact_summary_display_usable: true,
        attempt_context: model_service_api::unavailable_model_attempt_context(),
        tool_parallel_gate: Arc::new(crate::tool_parallel::ToolParallelGate::new()),
    };

    handle_output_item_done(&mut ctx, malformed, None)
        .await
        .expect("the current malformed item should be isolated precisely");

    let prompt = session
        .clone_history()
        .await
        .for_prompt(&turn_context.model_info.input_modalities);
    assert_eq!(
        prompt
            .iter()
            .filter(|item| matches!(item, ResponseItem::ToolSearchCall { .. }))
            .count(),
        1
    );
    assert_eq!(
        prompt
            .iter()
            .filter(|item| matches!(item, ResponseItem::ToolSearchOutput { .. }))
            .count(),
        1
    );
    assert!(prompt.iter().any(|item| matches!(
        item,
        ResponseItem::ModelContextQuarantine {
            target:
                protocol::error::ModelContextQuarantineReference::ModelItem {
                    call_id: Some(call_id),
                    fingerprint,
                    ..
                },
            ..
        } if call_id == "search-duplicate" && fingerprint == &malformed_fingerprint
    )));
}

#[tokio::test]
async fn finalized_turn_item_defers_mailbox_for_contributed_visible_text() {
    let (mut session, turn_context) = make_session_and_context().await;
    let mut builder = extension_api::ExtensionRegistryBuilder::new();
    builder.turn_item_contributor(Arc::new(RewriteAgentMessageContributor));
    session.services.extensions = Arc::new(builder.build());
    let turn_store = ExtensionData::new(turn_context.sub_id.clone());
    let item = assistant_output_text("<oai-mem-citation>hidden only</oai-mem-citation>");

    let finalized = finalize_non_tool_response_item(
        &session,
        &turn_context,
        TurnItemContributorPolicy::Run(&turn_store),
        &item,
        /*plan_mode*/ false,
    )
    .await
    .expect("assistant message should parse");

    assert_eq!(
        finalized.facts.last_agent_message.as_deref(),
        Some("contributed assistant text")
    );
    assert!(finalized.facts.defers_mailbox_delivery_to_next_turn);
}

#[tokio::test]
async fn finalized_turn_item_keeps_mailbox_open_for_commentary_text() {
    let (mut session, turn_context) = make_session_and_context().await;
    let mut builder = extension_api::ExtensionRegistryBuilder::new();
    builder.turn_item_contributor(Arc::new(RewriteAgentMessageContributor));
    session.services.extensions = Arc::new(builder.build());
    let turn_store = ExtensionData::new(turn_context.sub_id.clone());
    let item = assistant_output_text_with_phase("still working", Some(MessagePhase::Commentary));

    let finalized = finalize_non_tool_response_item(
        &session,
        &turn_context,
        TurnItemContributorPolicy::Run(&turn_store),
        &item,
        /*plan_mode*/ false,
    )
    .await
    .expect("assistant message should parse");

    assert_eq!(
        finalized.facts.last_agent_message.as_deref(),
        Some("contributed assistant text")
    );
    assert!(!finalized.facts.defers_mailbox_delivery_to_next_turn);
}

#[tokio::test]
async fn save_image_generation_result_saves_base64_to_png_in_codex_home() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();
    let expected_path = image_generation_artifact_path(&codex_home, "session-1", "ig_save_base64");
    let _ = std::fs::remove_file(&expected_path);

    let saved_path =
        save_image_generation_result(&codex_home, "session-1", "ig_save_base64", "Zm9v")
            .await
            .expect("image should be saved");

    assert_eq!(saved_path, expected_path);
    assert_eq!(std::fs::read(&saved_path).expect("saved file"), b"foo");
    let _ = std::fs::remove_file(&saved_path);
}

#[tokio::test]
async fn save_image_generation_result_rejects_data_url_payload() {
    let result = "data:image/jpeg;base64,Zm9v";
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();

    let err = save_image_generation_result(&codex_home, "session-1", "ig_456", result)
        .await
        .expect_err("data url payload should error");
    assert!(matches!(err, ProtocolErr::InvalidRequest(_)));
}

#[tokio::test]
async fn save_image_generation_result_overwrites_existing_file() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();
    let existing_path = image_generation_artifact_path(&codex_home, "session-1", "ig_overwrite");
    std::fs::create_dir_all(
        existing_path
            .parent()
            .expect("generated image path should have a parent"),
    )
    .expect("create image output dir");
    std::fs::write(&existing_path, b"existing").expect("seed existing image");

    let saved_path = save_image_generation_result(&codex_home, "session-1", "ig_overwrite", "Zm9v")
        .await
        .expect("image should be saved");

    assert_eq!(saved_path, existing_path);
    assert_eq!(std::fs::read(&saved_path).expect("saved file"), b"foo");
    let _ = std::fs::remove_file(&saved_path);
}

#[tokio::test]
async fn save_image_generation_result_sanitizes_call_id_for_codex_home_output_path() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();
    let expected_path = image_generation_artifact_path(&codex_home, "session-1", "../ig/..");
    let _ = std::fs::remove_file(&expected_path);

    let saved_path = save_image_generation_result(&codex_home, "session-1", "../ig/..", "Zm9v")
        .await
        .expect("image should be saved");

    assert_eq!(saved_path, expected_path);
    assert_eq!(std::fs::read(&saved_path).expect("saved file"), b"foo");
    let _ = std::fs::remove_file(&saved_path);
}

#[tokio::test]
async fn save_image_generation_result_rejects_non_standard_base64() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();
    let err = save_image_generation_result(&codex_home, "session-1", "ig_urlsafe", "_-8")
        .await
        .expect_err("non-standard base64 should error");
    assert!(matches!(err, ProtocolErr::InvalidRequest(_)));
}

#[tokio::test]
async fn save_image_generation_result_rejects_non_base64_data_urls() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let codex_home = codex_home.path().abs();
    let err = save_image_generation_result(
        &codex_home,
        "session-1",
        "ig_svg",
        "data:image/svg+xml,<svg/>",
    )
    .await
    .expect_err("non-base64 data url should error");
    assert!(matches!(err, ProtocolErr::InvalidRequest(_)));
}
