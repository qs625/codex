use analytics_api::CompactionPhase;
use analytics_api::CompactionReason;
use protocol::config_types::WebSearchMode;
use protocol::error::ProtocolErr;
use protocol::items::TurnItem;
use protocol::openai_models::ModelInfo;
use protocol::protocol::ErrorInfo;
use protocol::protocol::ErrorEvent;
use protocol::protocol::Event;
use protocol::user_input::ConversationAnnotationSource;
use protocol::user_input::UserInput;
use serial_test::serial;
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering as AtomicOrdering;

fn take_remaining(counter: &std::sync::atomic::AtomicUsize) -> bool {
    let mut current = counter.load(AtomicOrdering::SeqCst);
    while current > 0 {
        match counter.compare_exchange(
            current,
            current - 1,
            AtomicOrdering::SeqCst,
            AtomicOrdering::SeqCst,
        ) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
    false
}

const OLD_CONTEXT_WINDOW_FATAL_PREFIX: &str = "Codex ran out of room in the model's context window";
const OLD_CONTEXT_WINDOW_FATAL_ACTION: &str =
    "Start a new thread or clear earlier history before retrying";

/// Run alone in a fresh test process; /usr/bin/time -l supplies peak RSS.
/// Synthetic archives only: no user rollout is read by this fixture.
#[tokio::test]
#[ignore = "bounded prepared recovery allocation measurement"]
#[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
async fn prepared_dispatch_lineage_read_measurement() {
    use tokio::io::AsyncWriteExt;
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush fixture");
    let line = serde_json::json!({
        "timestamp": "2026-11-17T00:00:00Z",
        "type": "response_item",
        "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": "x".repeat(64 * 1024)}]}
    }).to_string() + "\n";
    let mut names = Vec::new();
    for index in 0..3 {
        let name = format!("prepared-measure-{index}.jsonl");
        let path = rollout_path.parent().unwrap().join(&name);
        let mut file = tokio::fs::File::create(&path).await.expect("create archive");
        for _ in 0..128 {
            file.write_all(line.as_bytes()).await.expect("write archive");
        }
        file.flush().await.expect("flush archive");
        names.push(name);
    }
    drop(line);
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    names.push(head.clone());
    tokio::fs::write(
        rollout::segment_manifest_path_for_rollout(&rollout_path),
        serde_json::json!({"version":1,"thread_id":session.conversation_id,
            "head":head,"segments":names,"updated_at":"2026-11-17T00:00:00Z"}).to_string(),
    ).await.expect("write fixture manifest");
    let tools = vec![serde_json::json!({"type":"function","name":"measure",
        "parameters":{"type":"object"}})];
    for operation in 0..3 {
        let started = std::time::Instant::now();
        session.persist_initial_tools_before_dispatch(
            &turn_context, &tools, &tokio_util::sync::CancellationToken::new(),
        ).await.expect("persist measured dispatch");
        println!("prepared_measure operation={operation} elapsed_us={}",
            started.elapsed().as_micros());
    }
}

#[tokio::test]
async fn prepared_dispatch_combined_recovery_preserves_selection_and_complete_reads() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session.reference_context_item().await.unwrap()
        .init_context_snapshot.unwrap().prepared_display_item.unwrap();
    let mut names = Vec::new();
    let mut expected_boundary = None;
    for index in 0..2 {
        let mut boundary = legacy_boundary_from_initialization(&initialization);
        // Legacy same-ID boundary upgrades are higher-ranked prepared facts and
        // also siblings of the preceding initialization in this segment.
        boundary.id = initialization.id.clone();
        for (order, section) in boundary.sections.iter_mut().enumerate() {
            section.id = Some(format!("{}:{order}", boundary.id));
        }
        boundary.title = format!("durable boundary {index}");
        let items = [
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: TurnItem::InjectedContext(initialization.clone()),
                completed_at_ms: 1,
            })),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: TurnItem::InjectedContext(boundary),
                completed_at_ms: 2,
            })),
        ];
        expected_boundary = Some(serde_json::to_value(&items[1]).unwrap());
        let mut text = String::new();
        for item in &items {
            let mut line = serde_json::to_value(item).unwrap();
            line.as_object_mut().unwrap().insert("timestamp".into(),
                serde_json::json!("2026-11-17T00:00:00Z"));
            text.push_str(&serde_json::to_string(&line).unwrap());
            text.push('\n');
        }
        let name = format!("selection-{index}.jsonl");
        tokio::fs::write(rollout_path.parent().unwrap().join(&name), text).await.unwrap();
        names.push(name);
    }
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    names.push(head.clone());
    let manifest = rollout::segment_manifest_path_for_rollout(&rollout_path);
    let write_manifest = |segments: Vec<String>| {
        serde_json::json!({"version":1,"thread_id":session.conversation_id,
            "head":head,"segments":segments,"updated_at":"2026-11-17T00:00:00Z"}).to_string()
    };
    tokio::fs::write(&manifest, write_manifest(names.clone())).await.unwrap();
    let (prepared, sibling) = session
        .prepared_dispatch_display_facts(&initialization.id).await.unwrap();
    assert_eq!(serde_json::to_value(prepared.unwrap().item).unwrap(),
        expected_boundary.clone().unwrap());
    assert_eq!(serde_json::to_value(sibling.unwrap().item).unwrap(),
        expected_boundary.unwrap());
    // Even after both facts were found, an unreadable later segment must fail.
    names.insert(names.len() - 1, "missing-later.jsonl".into());
    tokio::fs::write(&manifest, write_manifest(names)).await.unwrap();
    assert!(matches!(session.prepared_dispatch_display_facts(&initialization.id).await,
        Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains("complete rollout lineage segment")
                && message.contains("missing-later.jsonl")));
}

/// The prepared-context lineage read is parallelized, but it must still read
/// every segment (not stop at the first match) so a corrupt later segment keeps
/// failing the dispatch. Put the matching fact in the first segment and make a
/// later segment unreadable: a correct full read fails, an early-stop read would
/// wrongly succeed.
#[tokio::test]
async fn prepared_dispatch_lineage_read_does_not_stop_at_first_match() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session.reference_context_item().await.unwrap()
        .init_context_snapshot.unwrap().prepared_display_item.unwrap();
    // First segment carries the matching prepared fact.
    let fact = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id: session.conversation_id,
        turn_id: turn_context.sub_id.clone(),
        item: TurnItem::InjectedContext(initialization.clone()),
        completed_at_ms: 1,
    }));
    let mut line = serde_json::to_value(&fact).unwrap();
    line.as_object_mut().unwrap().insert(
        "timestamp".into(),
        serde_json::json!("2026-11-17T00:00:00Z"),
    );
    let first = "lineage-first.jsonl";
    tokio::fs::write(
        rollout_path.parent().unwrap().join(first),
        serde_json::to_string(&line).unwrap() + "\n",
    ).await.unwrap();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let names = vec![
        first.to_string(),
        "lineage-missing-later.jsonl".to_string(),
        head,
    ];
    tokio::fs::write(
        rollout::segment_manifest_path_for_rollout(&rollout_path),
        serde_json::json!({"version":1,"thread_id":session.conversation_id,
            "head":names[2].clone(),"segments":names,"updated_at":"2026-11-17T00:00:00Z"})
            .to_string(),
    ).await.unwrap();

    assert!(
        matches!(session.prepared_dispatch_display_facts(&initialization.id).await,
            Err(ProtocolErr::DurableCheckpointFailed(message))
                if message.contains("complete rollout lineage segment")
                    && message.contains("lineage-missing-later.jsonl")),
        "a matching fact in an earlier segment must not short-circuit reading later segments"
    );
}

/// Single-segment fast path: when the rollout is a single segment, the live
/// display scan must return exactly what the durable lineage fold would, so the
/// fast path (skip fold) cannot change selection. This pins the equivalence the
/// fast path relies on for both the prepared and sibling facts.
#[tokio::test]
async fn prepared_dispatch_single_segment_live_scan_matches_durable_fold() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session.reference_context_item().await.unwrap()
        .init_context_snapshot.unwrap().prepared_display_item.unwrap();

    // No segment manifest: `segment_paths_for_rollout` returns the single head
    // file, which is exactly what the display mirror was seeded from.
    assert_eq!(
        rollout::segment_paths_for_rollout(&rollout_path).unwrap().len(),
        1,
        "fixture must be a single-segment rollout"
    );

    let (fast_prepared, fast_sibling) = session
        .prepared_dispatch_display_facts(&initialization.id).await.unwrap();
    // The initialization fact is present, so the fast path is non-empty here.
    assert!(fast_prepared.is_some(), "initialization fact must be recovered");
    // Durable fold reference result (the slow path the fast path replaces).
    let (durable_prepared, durable_sibling) =
        crate::session::events_history::prepared_dispatch_lineage_facts_for_test(
        rollout::segment_paths_for_rollout(&rollout_path).unwrap(),
        &initialization.id,
    ).await.unwrap();

    let j = |o: &Option<RolloutItem>| o.as_ref().map(|i| serde_json::to_value(i).unwrap());
    assert_eq!(
        j(&fast_prepared.map(|f| f.item)),
        j(&durable_prepared),
        "single-segment prepared fact must equal the durable fold result"
    );
    assert_eq!(
        j(&fast_sibling.map(|f| f.item)),
        j(&durable_sibling),
        "single-segment sibling fact must equal the durable fold result"
    );
}

/// Disk-fail self-heal: an initialization fact can be present in the in-memory
/// display mirror while absent from disk (a pre-existing
/// `persist_rollout_items_checked` quirk: it updates the mirror even when the
/// append fails). On the next dispatch, `persist_initial_tools_before_dispatch`
/// must still WRITE the tools-bearing audit to disk rather than treat the
/// mirror-only fact as already durable. Both the old (`durable.or(live)`) and
/// the new single-segment fast path (`live`) select this init fact, and because
/// it carries no tools the audit `requires_tools_upgrade` path falls through to
/// a durable append. This pins that contract so a future change to the fast
/// path cannot silently turn "mirror has it" into "skip the disk write".
#[tokio::test]
async fn prepared_dispatch_mirror_only_init_fact_is_healed_to_disk() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session.reference_context_item().await.unwrap()
        .init_context_snapshot.unwrap().prepared_display_item.unwrap();

    // Simulate "init fact in mirror, absent on disk": write the init fact to the
    // display mirror only (append_display_rollout_items never touches disk),
    // and point the reference at it. Disk still lacks any tools-bearing audit.
    let init_fact = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id: session.conversation_id,
        turn_id: turn_context.sub_id.clone(),
        item: TurnItem::InjectedContext(initialization.clone()),
        completed_at_ms: 1,
    }));
    session
        .append_display_rollout_items(std::slice::from_ref(&init_fact))
        .await;

    // Precondition: the mirror scan sees the init fact (so the fast path, like
    // the old `durable.or(live)`, returns Some here).
    let (before_prepared, _) = session
        .prepared_dispatch_display_facts(&initialization.id).await.unwrap();
    assert!(before_prepared.is_some(), "mirror must already hold the init fact");

    // Dispatch must heal: write the tools-bearing audit to disk.
    session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &[serde_json::json!({
                "type": "function",
                "name": "heal",
                "parameters": {"type": "object"}
            })],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("dispatch must succeed and heal the audit to disk");
    session.flush_rollout().await.expect("flush healed audit");

    // Disk now carries a tools-bearing audit for this prepared id.
    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await.expect("read durable history") else { panic!("resumed history") };
    let disk_has_tools_audit = resumed.history.iter().any(|item| match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) => {
                context.id == initialization.id
                    && context.sections.iter().any(|section| section.kind == "tools")
            }
            _ => false,
        },
        _ => false,
    });
    assert!(
        disk_has_tools_audit,
        "a mirror-only init fact must be healed into a durable tools audit on the next dispatch"
    );
}

/// Sibling equivalence, non-empty: a single-segment rollout whose
/// initialization is followed (same turn) by a compaction boundary makes the
/// `sibling` fact non-empty, so this pins the sibling selector's equivalence
/// instead of the trivial `None == None` the basic test exercises.
#[tokio::test]
async fn prepared_dispatch_single_segment_sibling_matches_durable_fold() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session.record_initial_context_and_set_reference_context_item(&turn_context).await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session.reference_context_item().await.unwrap()
        .init_context_snapshot.unwrap().prepared_display_item.unwrap();

    // The initialization fact is already on disk (and in the mirror) from
    // `record_initial_context`. Append a same-turn compaction boundary into the
    // single (head) segment so the sibling selector has a real candidate. Do
    // NOT append a second initialization: a second Initialization terminates
    // the sibling scan before the boundary.
    let boundary = legacy_boundary_from_initialization(&initialization);
    let completed = |item: protocol::items::InjectedContextItem| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    session
        .persist_rollout_items(&[completed(boundary.clone())])
        .await;
    session.flush_rollout().await.expect("flush sibling facts");

    assert_eq!(
        rollout::segment_paths_for_rollout(&rollout_path).unwrap().len(),
        1,
        "fixture must remain a single-segment rollout"
    );

    let (fast_prepared, fast_sibling) = session
        .prepared_dispatch_display_facts(&initialization.id).await.unwrap();
    let (durable_prepared, durable_sibling) =
        crate::session::events_history::prepared_dispatch_lineage_facts_for_test(
            rollout::segment_paths_for_rollout(&rollout_path).unwrap(),
            &initialization.id,
        ).await.unwrap();

    // The sibling must be non-empty here, otherwise the test is not load-bearing.
    assert!(fast_sibling.is_some(), "sibling fact must be recovered");
    let fast_sibling_id = fast_sibling.as_ref().and_then(|f| match &f.item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) => Some(context.id.clone()),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(
        fast_sibling_id,
        Some(boundary.id.clone()),
        "fast-path sibling must be the compaction boundary"
    );

    let j = |o: &Option<RolloutItem>| o.as_ref().map(|i| serde_json::to_value(i).unwrap());
    assert_eq!(
        j(&fast_prepared.map(|f| f.item)),
        j(&durable_prepared),
        "single-segment prepared fact must equal the durable fold result"
    );
    assert_eq!(
        j(&fast_sibling.map(|f| f.item)),
        j(&durable_sibling),
        "single-segment sibling fact must equal the durable fold result"
    );
}

#[tokio::test]
async fn new_tool_images_are_admitted_before_durable_write_and_reload() {
    use protocol::models::FunctionCallOutputContentItem as Part;
    use protocol::models::FunctionCallOutputPayload;
    let (mut session, context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let valid = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jN1kAAAAASUVORK5CYII=";
    let raw = serde_json::json!({
        "type": "image", "mimeType": "image/png", "data": "%%%raw-audit"
    });
    let mcp: ResponseItem = ResponseInputItem::McpToolCallOutput {
        call_id: "new-mcp".into(),
        output: protocol::mcp::CallToolResult {
            content: vec![raw.clone(), serde_json::json!({"type":"text","text":"mcp text"})],
            structured_content: None, is_error: None, meta: None,
        },
    }.into();
    let custom = ResponseItem::CustomToolCallOutput {
        call_id: "new-exec".into(), name: Some("exec".into()),
        output: FunctionCallOutputPayload::from_content_items(vec![
            Part::InputText { text: "exec text".into() },
            Part::InputImage { image_url: "data:application/octet-stream;base64,AAAA".into(), detail: None },
            Part::InputImage { image_url: valid.into(), detail: None },
        ]),
    };
    for item in [mcp, custom] {
        crate::session::turn::record_durable_tool_output(item, &session, &context)
            .await.expect("admit and persist new result");
    }
    let history = session.clone_history().await;
    let admitted = history.raw_items().iter().filter(|item| matches!(item,
        ResponseItem::FunctionCallOutput { .. } | ResponseItem::CustomToolCallOutput { .. }
    )).cloned().collect::<Vec<_>>();
    assert_eq!(admitted.len(), 2);
    let json = serde_json::to_string(&admitted).unwrap();
    assert!(json.contains("Image unavailable"));
    assert!(json.contains("mcp text") && json.contains("exec text"));
    assert!(json.contains(valid));
    assert!(!json.contains("%%%raw-audit") && !json.contains("application/octet-stream"));
    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await.expect("read newly written durable history") else { panic!("resumed history") };
    let written = resumed.history.iter().filter_map(|item| match item {
        RolloutItem::ResponseItem(item) if matches!(item,
            ResponseItem::FunctionCallOutput { .. } | ResponseItem::CustomToolCallOutput { .. }
        ) => Some(item.clone()),
        _ => None,
    }).collect::<Vec<_>>();
    // `success` is intentionally live-only payload metadata, omitted by the
    // existing serializer. Compare the durable model-facing representation.
    assert_eq!(serde_json::to_string(&written).unwrap(), json);
    // Ordinary reload consumes the already safe result; no historic scan runs.
    let replayed = serde_json::from_str::<Vec<ResponseItem>>(&json).unwrap();
    assert_eq!(serde_json::to_string(&replayed).unwrap(), json);
    assert_eq!(raw["data"], "%%%raw-audit");
}

#[tokio::test]
async fn new_async_tool_image_notification_keeps_raw_audit_and_reloads_safe_context() {
    let (mut session, context) = make_session_and_context().await;
    let path = attach_thread_persistence(&mut session).await;
    let original = ResponseItem::CodeModeCellNotification {
        id: Some("new-notification".into()),
        origin_turn_id: context.sub_id.clone(),
        origin_call_id: "exec-origin".into(),
        cell_id: "cell".into(),
        status: protocol::models::CodeModeCellStatus::Completed,
        content: vec![
            ContentItem::InputText { text: "before".into() },
            ContentItem::InputImage { image_url: "data:image/png;base64,%%%raw-audit".into(), detail: None },
            ContentItem::InputImage { image_url: "https://example.test/image.png".into(), detail: None },
            ContentItem::InputText { text: "after".into() },
        ],
    };
    session.emit_code_mode_notification_durable(&context, &original).await.unwrap();
    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&path)
        .await.unwrap() else { panic!("resumed history") };
    assert!(resumed.history.iter().any(|item| matches!(item,
        RolloutItem::EventMsg(EventMsg::CodeModeCellNotificationCompleted(event))
        if matches!(&event.content[1], ContentItem::InputImage { image_url, .. } if image_url.contains("%%%raw-audit"))
    )), "raw display audit remains unchanged");
    let replay = rollout_api::reconstruct_history_from_rollout(
        &resumed.history,
        rollout_api::RolloutReconstructionOptions {
            truncation_policy: TruncationPolicy::Tokens(10_000), summary_prefix: None,
        },
    );
    let mut history = context_manager::ContextManager::new();
    history.replace(replay.history);
    let projected = history.for_prompt(&[protocol::openai_models::InputModality::Text, protocol::openai_models::InputModality::Image]);
    let notifications = projected.iter().filter(|item| matches!(item,
        ResponseItem::CodeModeCellNotification { .. }
    )).collect::<Vec<_>>();
    assert_eq!(notifications.len(), 1, "display audit must not duplicate model context");
    let ResponseItem::CodeModeCellNotification { content, origin_call_id, status, .. } = notifications[0] else { unreachable!() };
    assert_eq!(origin_call_id, "exec-origin");
    assert_eq!(*status, protocol::models::CodeModeCellStatus::Completed);
    assert_eq!(content.len(), 4);
    assert!(matches!(&content[0], ContentItem::InputText { text } if text == "before"));
    assert!(matches!(&content[1], ContentItem::InputText { text } if text.contains("content[1]") && text.contains("Image unavailable")));
    assert!(matches!(&content[2], ContentItem::InputImage { image_url, .. } if image_url == "https://example.test/image.png"));
    assert!(matches!(&content[3], ContentItem::InputText { text } if text == "after"));
    assert!(!serde_json::to_string(&projected).unwrap().contains("%%%raw-audit"));
}

fn browser_annotation_input() -> UserInput {
    UserInput::ConversationAnnotation {
        id: "annotation".to_string(),
        destination_thread_id: "thread".to_string(),
        source: ConversationAnnotationSource::BrowserDom {
            annotation_session_id: "annotation-session".to_string(),
            browser_tab_id: "tab".to_string(),
            page_url: "https://example.com".to_string(),
            page_title: "Example".to_string(),
        },
        comment: "comment".to_string(),
        selections: Vec::new(),
    }
}

fn legacy_boundary_from_initialization(
    initialization: &protocol::items::InjectedContextItem,
) -> protocol::items::InjectedContextItem {
    let mut boundary = initialization.clone();
    boundary.id = uuid::Uuid::new_v4().to_string();
    boundary.kind = Some(protocol::items::InjectedContextKind::CompactionBoundary);
    boundary.injection_reason = Some("compaction".to_string());
    boundary.title = "Compaction Boundary".to_string();
    for (order, section) in boundary.sections.iter_mut().enumerate() {
        section.id = Some(format!("{}:{order}", boundary.id));
        section.placement = Some("compactionBoundary".to_string());
    }
    boundary
}

fn counted_user_input_projection(input: Vec<UserInput>, count: &Cell<usize>) -> ResponseItem {
    count.set(count.get() + 1);
    let item: ResponseInputItem = model_input::response_input_item_from_user_input(input);
    item.into()
}

fn input_text_ptr(item: &ResponseItem) -> *const u8 {
    let ResponseItem::Message { content, .. } = item else {
        panic!("expected user message response item");
    };
    let Some(ContentItem::InputText { text }) = content.first() else {
        panic!("expected first content item to be input text");
    };
    text.as_ptr()
}

#[test]
fn deterministic_user_input_projection_is_reused_once() {
    let text = "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS);
    let deterministic_inputs = vec![
        vec![UserInput::Text {
            text,
            text_elements: Vec::new(),
        }],
        vec![UserInput::Image {
            image_url: "data:image/png;base64,AA==".to_string(),
            attachment_id: Some("remote-image".to_string()),
        }],
        vec![UserInput::Skill {
            name: "skill".to_string(),
            path: "/tmp/SKILL.md".into(),
        }],
        vec![UserInput::Mention {
            name: "app".to_string(),
            path: "app://connector".to_string(),
        }],
        vec![browser_annotation_input()],
        vec![
            UserInput::Text {
                text: "mixed".to_string(),
                text_elements: Vec::new(),
            },
            UserInput::Image {
                image_url: "data:image/png;base64,AA==".to_string(),
                attachment_id: Some("mixed-remote-image".to_string()),
            },
            UserInput::Skill {
                name: "skill".to_string(),
                path: "/tmp/SKILL.md".into(),
            },
            UserInput::Mention {
                name: "app".to_string(),
                path: "app://connector".to_string(),
            },
            browser_annotation_input(),
        ],
    ];

    for input in deterministic_inputs {
        let count = Cell::new(0);
        let initial = counted_user_input_projection(input.clone(), &count);
        let expected = initial.clone();
        let selected = crate::session::turn::select_user_input_response_item(
            &input,
            Some((
                initial,
                model_input::project_user_input(input.clone()).model_input_provenance,
            )),
            |input| {
                (
                    counted_user_input_projection(input, &count),
                    protocol::items::ModelInputProvenance {
                        segments: Vec::new(),
                    },
                )
            },
        );

        assert_eq!(count.get(), 1);
        assert_eq!(selected.0, expected);
    }
}

#[test]
fn one_megabyte_text_projection_is_moved_without_deep_clone() {
    let input = vec![UserInput::Text {
        text: "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS),
        text_elements: Vec::new(),
    }];
    let initial =
        crate::session::turn::reusable_initial_user_input_projection(&input, Some(i64::MAX))
            .expect("positive context window should cache deterministic input");
    let initial_text_ptr = input_text_ptr(&initial.0);
    let cached_tokens = crate::session::turn::estimate_response_item_tokens(&initial.0);
    let legacy_tokens = crate::session::turn::estimate_user_input_tokens(&input);
    assert_eq!(cached_tokens, legacy_tokens);
    assert_eq!(input_text_ptr(&initial.0), initial_text_ptr);

    let selected =
        crate::session::turn::select_user_input_response_item(&input, Some(initial), |input| {
            let projected = model_input::project_user_input(input);
            (
                projected.response_input_item.into(),
                projected.model_input_provenance,
            )
        });

    assert_eq!(input_text_ptr(&selected.0), initial_text_ptr);
}

#[test]
fn reusable_projection_requires_positive_context_window() {
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];

    assert!(crate::session::turn::reusable_initial_user_input_projection(&input, None).is_none());
    assert!(
        crate::session::turn::reusable_initial_user_input_projection(&input, Some(0)).is_none()
    );
    assert!(
        crate::session::turn::reusable_initial_user_input_projection(&input, Some(-1)).is_none()
    );
    assert!(
        crate::session::turn::reusable_initial_user_input_projection(&input, Some(1)).is_some()
    );
}

#[test]
fn cached_deterministic_projection_preserves_json_and_token_estimate() {
    let deterministic_inputs = [
        vec![UserInput::Text {
            text: "text".to_string(),
            text_elements: Vec::new(),
        }],
        vec![UserInput::Image {
            image_url: "data:image/png;base64,AA==".to_string(),
            attachment_id: Some("image".to_string()),
        }],
        vec![UserInput::Skill {
            name: "skill".to_string(),
            path: "/tmp/SKILL.md".into(),
        }],
        vec![UserInput::Mention {
            name: "mention".to_string(),
            path: "app://connector".to_string(),
        }],
        vec![browser_annotation_input()],
        vec![
            UserInput::Text {
                text: "mixed".to_string(),
                text_elements: Vec::new(),
            },
            UserInput::Image {
                image_url: "data:image/png;base64,AA==".to_string(),
                attachment_id: Some("mixed-image".to_string()),
            },
            UserInput::Skill {
                name: "skill".to_string(),
                path: "/tmp/SKILL.md".into(),
            },
            UserInput::Mention {
                name: "mention".to_string(),
                path: "app://connector".to_string(),
            },
            browser_annotation_input(),
        ],
    ];

    for input in deterministic_inputs {
        let (cached, provenance) =
            crate::session::turn::reusable_initial_user_input_projection(&input, Some(i64::MAX))
                .expect("deterministic input should be cached");
        let legacy: ResponseItem =
            model_input::response_input_item_from_user_input(input.clone()).into();

        assert_eq!(
            serde_json::to_string(&cached).expect("serialize cached projection"),
            serde_json::to_string(&legacy).expect("serialize legacy projection")
        );
        assert_eq!(
            crate::session::turn::estimate_response_item_tokens(&cached),
            crate::session::turn::estimate_user_input_tokens(&input)
        );
        assert_eq!(
            provenance.segments.len(),
            input
                .iter()
                .filter(|item| matches!(item, UserInput::ConversationAnnotation { .. }))
                .count()
        );
    }
}

#[test]
fn local_image_projection_is_repeated_at_the_later_selection_point() {
    let temp_dir = tempfile::tempdir().expect("create temp dir");
    let image_path = temp_dir.path().join("image.png");
    let local_image = UserInput::LocalImage {
        path: image_path.clone(),
        attachment_id: Some("local-image".to_string()),
    };

    for input in [
        vec![local_image.clone()],
        vec![
            UserInput::Text {
                text: "mixed".to_string(),
                text_elements: Vec::new(),
            },
            local_image,
        ],
    ] {
        assert!(
            crate::session::turn::reusable_initial_user_input_projection(&input, Some(i64::MAX))
                .is_none(),
            "local images must never use the reusable projection"
        );
        let count = Cell::new(0);
        let initial = counted_user_input_projection(input.clone(), &count);
        image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]))
            .save(&image_path)
            .expect("write valid image after the first projection");

        let selected =
            crate::session::turn::select_user_input_response_item(&input, None, |input| {
                (
                    counted_user_input_projection(input, &count),
                    protocol::items::ModelInputProvenance {
                        segments: Vec::new(),
                    },
                )
            });

        assert_eq!(count.get(), 2);
        assert_ne!(selected.0, initial);
        let selected = selected.0;
        let ResponseItem::Message { content, .. } = selected else {
            panic!("expected user message response item");
        };
        assert!(
            content
                .iter()
                .any(|item| matches!(item, ContentItem::InputImage { .. }))
        );

        std::fs::remove_file(&image_path).expect("remove image before next first projection");
    }
}

#[test]
fn empty_and_local_image_inputs_are_not_reuse_eligible() {
    assert!(!crate::session::turn::can_reuse_initial_user_input_projection(&[]));
    assert!(
        !crate::session::turn::can_reuse_initial_user_input_projection(&[UserInput::LocalImage {
            path: "/tmp/image.png".into(),
            attachment_id: Some("local-image".to_string()),
        },])
    );
}

#[derive(Clone, Copy)]
pub(crate) enum RetractionPersistenceFailure {
    Append,
    Flush,
    /// Fail appends that carry a `Tools` injected-context section (the
    /// prepared-tools audit) so a test can prove that failure still surfaces.
    ToolsAuditAppend,
    RestartShutdown,
}

pub(crate) async fn hold_settings_update_for_test(
    session: &Session,
) -> tokio::sync::MutexGuard<'_, ()> {
    session.settings_update_lock.lock().await
}

pub(crate) struct RetractionFailingThreadStore {
    inner: thread_store::InMemoryThreadStore,
    failure: RetractionPersistenceFailure,
    retraction_appended: AtomicBool,
    restart_failed: AtomicBool,
}

impl RetractionFailingThreadStore {
    pub(crate) fn new(failure: RetractionPersistenceFailure) -> Self {
        Self {
            inner: thread_store::InMemoryThreadStore::default(),
            failure,
            retraction_appended: AtomicBool::new(false),
            restart_failed: AtomicBool::new(false),
        }
    }
}

#[tokio::test]
async fn normal_shutdown_retries_real_writer_shutdown_failure_after_durable_ack() {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let (session, context, rx) = make_session_and_context_with_rx().await;
        let store: Arc<dyn thread_store_api::ThreadStore> = Arc::new(
            RetractionFailingThreadStore::new(RetractionPersistenceFailure::RestartShutdown));
        let (session, context) = with_thread_store(session, context, store).await;
        let turn_id = "shutdown-retry".to_string();
        session.send_event_raw(Event {
            id: turn_id.clone(),
            msg: EventMsg::TurnAborted(protocol::protocol::TurnAbortedEvent {
                turn_id: Some(turn_id.clone()),
                reason: protocol::protocol::TurnAbortReason::Interrupted,
                completed_at: None,
                duration_ms: None,
            }),
        }).await;
        let (tx, input) = async_channel::bounded(4);
        let loop_session = session.clone();
        let handle = tokio::spawn(async move {
            submission_loop(loop_session, context.config.clone(), SubmissionReceiver(input)).await;
        });
        struct AbortLoop(tokio::task::AbortHandle);
        impl Drop for AbortLoop {
            fn drop(&mut self) { self.0.abort(); }
        }
        let _cleanup = AbortLoop(handle.abort_handle());
        tx.send(QueuedSubmission::new(protocol::protocol::Submission {
            id: "first-shutdown".into(),
            op: Op::Shutdown,
            trace: None,
        }, &session)).await.unwrap();
        loop {
            let event = rx.recv().await.unwrap();
            if matches!(event.msg, EventMsg::Error(ref error)
                if error.message == "Failed to shutdown thread persistence") {
                break;
            }
        }
        assert!(!handle.is_finished());
        tx.send(QueuedSubmission::new(protocol::protocol::Submission {
            id: "second-shutdown".into(),
            op: Op::Shutdown,
            trace: None,
        }, &session)).await.unwrap();
        handle.await.unwrap();
    }).await.expect("bounded writer shutdown retry");
}

impl thread_store_api::ThreadStore for RetractionFailingThreadStore {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn create_thread(
        &self,
        params: thread_store_api::CreateThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.create_thread(params)
    }

    fn resume_thread(
        &self,
        params: thread_store_api::ResumeThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.resume_thread(params)
    }

    fn append_items(
        &self,
        params: thread_store_api::AppendThreadItemsParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        Box::pin(async move {
            let contains_retraction = params.items.iter().any(|item| {
                matches!(
                    item,
                    protocol::protocol::RolloutItem::EventMsg(EventMsg::ItemRetracted(_))
                )
            });
            if contains_retraction && matches!(self.failure, RetractionPersistenceFailure::Append) {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected item retraction append failure".to_string(),
                });
            }
            // Fail any append that carries a `Tools` injected-context section, so
            // a test can prove the prepared-tools audit still surfaces a durable
            // write failure when a live backend *is* present (it must never be
            // silently skipped in that case).
            let carries_tools_audit = params.items.iter().any(|item| {
                matches!(
                    item,
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                        if matches!(
                            &event.item,
                            TurnItem::InjectedContext(context)
                                if context.sections.iter().any(|section| section.kind == "tools")
                        )
                )
            });
            if carries_tools_audit
                && matches!(self.failure, RetractionPersistenceFailure::ToolsAuditAppend)
            {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected tools audit append failure".to_string(),
                });
            }
            self.inner.append_items(params).await?;
            if contains_retraction {
                self.retraction_appended.store(true, AtomicOrdering::SeqCst);
            }
            Ok(())
        })
    }

    fn persist_thread(
        &self,
        thread_id: ThreadId,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.persist_thread(thread_id)
    }

    fn flush_thread(
        &self,
        thread_id: ThreadId,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        Box::pin(async move {
            if matches!(self.failure, RetractionPersistenceFailure::Flush)
                && self.retraction_appended.swap(false, AtomicOrdering::SeqCst)
            {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected item retraction flush failure".to_string(),
                });
            }
            self.inner.flush_thread(thread_id).await
        })
    }

    fn shutdown_thread(
        &self,
        thread_id: ThreadId,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        Box::pin(async move {
            if matches!(self.failure, RetractionPersistenceFailure::RestartShutdown)
                && !self.restart_failed.swap(true, AtomicOrdering::SeqCst)
            {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected restart shutdown failure".into(),
                });
            }
            self.inner.shutdown_thread(thread_id).await
        })
    }

    fn discard_thread(
        &self,
        thread_id: ThreadId,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.discard_thread(thread_id)
    }

    fn load_history(
        &self,
        params: thread_store_api::LoadThreadHistoryParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::StoredThreadHistory>,
    > {
        self.inner.load_history(params)
    }

    fn read_thread(
        &self,
        params: thread_store_api::ReadThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>,
    > {
        self.inner.read_thread(params)
    }

    fn read_thread_by_rollout_path(
        &self,
        params: thread_store_api::ReadThreadByRolloutPathParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>,
    > {
        self.inner.read_thread_by_rollout_path(params)
    }

    fn list_threads(
        &self,
        params: thread_store_api::ListThreadsParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::ThreadPage>,
    > {
        self.inner.list_threads(params)
    }

    fn update_thread_metadata(
        &self,
        params: thread_store_api::UpdateThreadMetadataParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>,
    > {
        self.inner.update_thread_metadata(params)
    }

    fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: String,
        include_archived: bool,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::ThreadTitleUpdate>,
    > {
        self.inner
            .set_thread_title_if_absent(thread_id, title, include_archived)
    }

    fn archive_thread(
        &self,
        params: thread_store_api::ArchiveThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.archive_thread(params)
    }

    fn unarchive_thread(
        &self,
        params: thread_store_api::ArchiveThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<
        '_,
        thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>,
    > {
        self.inner.unarchive_thread(params)
    }
}

fn auto_compact_hook_session_key(session: &std::sync::Arc<Session>) -> usize {
    std::sync::Arc::as_ptr(session) as usize
}

fn is_auto_compact_hook_target(
    session: &Session,
    turn_context: &TurnContext,
    target_session_key: usize,
    target_turn_id: &str,
) -> bool {
    (session as *const Session as usize) == target_session_key
        && turn_context.sub_id == target_turn_id
}

/// Force the ratio-derived auto-compact trigger to fire on any non-empty
/// history by shrinking the configured ratio so `ceil(window * ratio) == 1`.
///
/// There is no absolute per-model token limit any more, so tests that need an
/// always-reached threshold tune the single `model_auto_compact_ratio` knob
/// instead of setting a token count.
fn force_auto_compact_trigger(turn_context: &mut TurnContext) {
    let mut config = (*turn_context.config).clone();
    config.model_auto_compact_ratio = 1e-9;
    turn_context.config = Arc::new(config);
}

async fn with_test_persistence(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
) -> (Arc<Session>, Arc<TurnContext>) {
    with_thread_store(
        session,
        turn_context,
        Arc::new(thread_store::InMemoryThreadStore::default()),
    )
    .await
}

async fn with_thread_store(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    thread_store: Arc<dyn thread_store_api::ThreadStore>,
) -> (Arc<Session>, Arc<TurnContext>) {
    let mut session = Arc::into_inner(session).expect("test session should have one strong owner");
    let mut turn_context =
        Arc::into_inner(turn_context).expect("test turn context should have one strong owner");
    let config = session.get_config().await;
    let live_thread = LiveThread::create(
        Arc::clone(&thread_store),
        thread_store_api::CreateThreadParams {
            thread_id: session.conversation_id,
            forked_from_id: None,
            source: SessionSource::Exec,
            thread_source: None,
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: thread_store_api::ThreadPersistenceMetadata {
                cwd: Some(config.cwd.to_path_buf()),
                model_provider: config.model_provider_id.clone(),
                memory_mode: ThreadMemoryMode::Disabled,
                root_agent_role: None,
                root_agent_role_description: None,
                root_agent_role_instructions: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: thread_store_api::ThreadEventPersistenceMode::Limited,
        },
    )
    .await
    .expect("create test thread persistence");
    session.services.thread_store = thread_store;
    session.services.live_thread = Some(Arc::new(live_thread));
    let session = Arc::new(session);
    turn_context.session = Arc::downgrade(&session);
    (session, Arc::new(turn_context))
}

async fn recv_error_event(rx: &async_channel::Receiver<Event>) -> ErrorEvent {
    loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("expected error event")
            .expect("event channel should remain open");
        if let EventMsg::Error(error) = event.msg {
            return error;
        }
    }
}

fn drain_error_events(rx: &async_channel::Receiver<Event>) -> Vec<ErrorEvent> {
    let mut errors = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let EventMsg::Error(error) = event.msg {
            errors.push(error);
        }
    }
    errors
}

#[derive(Default)]
struct UserVisibleFailureEvents {
    errors: Vec<String>,
    warnings: Vec<String>,
    stream_errors: Vec<String>,
}

fn drain_user_visible_failure_events(
    rx: &async_channel::Receiver<Event>,
) -> UserVisibleFailureEvents {
    let mut events = UserVisibleFailureEvents::default();
    while let Ok(event) = rx.try_recv() {
        match event.msg {
            EventMsg::Error(error) => events.errors.push(error.message),
            EventMsg::Warning(warning) => events.warnings.push(warning.message),
            EventMsg::StreamError(error) => events.stream_errors.push(error.message),
            _ => {}
        }
    }
    events
}

fn assert_not_old_context_window_fatal(message: &str) {
    assert!(!message.contains(OLD_CONTEXT_WINDOW_FATAL_PREFIX));
    assert!(!message.contains(OLD_CONTEXT_WINDOW_FATAL_ACTION));
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn pre_turn_compact_quarantines_invalid_model_input_before_retrying() {
    let (session, mut turn_context) = Box::pin(make_session_and_context()).await;
    force_auto_compact_trigger(&mut turn_context);
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
    let call_id = "pre-turn-poison";
    let target = protocol::error::ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: call_id.to_string(),
    };
    session
        .replace_history_for_test(
            vec![
                ResponseItem::FunctionCall {
                    id: None,
                    name: "lookup".to_string(),
                    namespace: None,
                    arguments: "{}".to_string(),
                    call_id: call_id.to_string(),
                },
                ResponseItem::FunctionCallOutput {
                    call_id: call_id.to_string(),
                    output: protocol::models::FunctionCallOutputPayload::from_text(
                        "done".to_string(),
                    ),
                },
            ],
            None,
        )
        .await;
    session
        .state
        .lock()
        .await
        .set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            model_context_window: turn_context.model_context_window(),
        }));

    let compact_attempts = Arc::new(AtomicUsize::new(0));
    let compact_attempts_for_hook = Arc::clone(&compact_attempts);
    let target_for_hook = target.clone();
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::PreTurn)
            {
                return Some(Ok(false));
            }
            let attempt = compact_attempts_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
            if attempt == 0 {
                return Some(Err(ProtocolErr::InvalidModelInput(
                    protocol::error::InvalidModelInputError {
                        message: "invalid structured history".to_string(),
                        error_type: Some("invalid_request_error".to_string()),
                        code: Some("invalid_value".to_string()),
                        param: Some("input[0].arguments.outer".to_string()),
                        input_index: Some(0),
                        source: Some(target_for_hook.clone()),
                    },
                )));
            }

            let history = session
                .state
                .try_lock()
                .expect("session state should be available")
                .clone_history();
            let prompt = history
                .clone()
                .for_prompt(&turn_context.model_info.input_modalities);
            assert!(
                history.contains_model_context_quarantine(&target_for_hook),
                "the retried compact snapshot should retain the durable marker"
            );
            let recomputed_last_tokens = history
                .token_info()
                .expect("quarantine recovery should recompute token usage")
                .last_token_usage
                .total_tokens;
            assert_eq!(
                history.get_total_token_usage(/*server_reasoning_included*/ true),
                recomputed_last_tokens,
                "the quarantine notice must already be covered by the recomputed baseline"
            );
            assert_eq!(history.get_total_token_usage(false), recomputed_last_tokens);
            assert!(!prompt.iter().any(|item| matches!(
                item,
                ResponseItem::FunctionCall { call_id, .. }
                    | ResponseItem::FunctionCallOutput { call_id, .. }
                    if call_id == &target_for_hook.call_id
            )));
            session
                .state
                .try_lock()
                .expect("session state should be available")
                .replace_history_for_test(vec![test_user_message("compacted clean history")], None);
            Some(Ok(true))
        },
    ));

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    Box::pin(crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    ))
    .await;

    assert_eq!(compact_attempts.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 1);
    let history = session.clone_history().await;
    assert!(!history.raw_items().iter().any(|item| matches!(
        item,
        ResponseItem::FunctionCall { call_id, .. }
            | ResponseItem::FunctionCallOutput { call_id, .. }
            if call_id == &target.call_id
    )));
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn pre_turn_compact_triggers_on_byte_limit_without_token_limit() {
    let (session, mut turn_context) = Box::pin(make_session_and_context()).await;
    // Keep the token trigger far out of reach so only bytes can fire.
    turn_context.model_info.auto_compact_byte_limit = Some(1_000);
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
    session
        .replace_history_for_test(vec![test_user_message(&"x".repeat(8_000))], None)
        .await;

    let compact_attempts = Arc::new(AtomicUsize::new(0));
    let compact_attempts_for_hook = Arc::clone(&compact_attempts);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::PreTurn)
            {
                return Some(Ok(false));
            }
            compact_attempts_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
            Some(Ok(true))
        },
    ));

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    Box::pin(crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    ))
    .await;

    assert_eq!(
        compact_attempts.load(AtomicOrdering::SeqCst),
        1,
        "a byte-only overrun must trigger pre-turn compaction"
    );
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn pre_turn_compact_triggers_on_wire_bytes_when_images_inflate_body() {
    use protocol::models::FunctionCallOutputContentItem as Part;
    use protocol::models::FunctionCallOutputPayload;

    let (session, mut turn_context) = Box::pin(make_session_and_context()).await;
    // Keep the token trigger far out of reach so only bytes can fire.
    // 1MB limit. The screenshot below serializes to >1MB on the wire, but its
    // model-visible (token-discounted) cost is a few KB. A gate that uses the
    // discounted number would never fire; the wire-byte gate must.
    turn_context.model_info.auto_compact_byte_limit = Some(1_000_000);
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
    let call = ResponseItem::FunctionCall {
        id: None,
        namespace: None,
        name: "screenshot".to_string(),
        arguments: "{}".to_string(),
        call_id: "call-image".to_string(),
    };
    let image = ResponseItem::FunctionCallOutput {
        call_id: "call-image".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            Part::InputText {
                text: "<image attachment>".to_string(),
            },
            Part::InputImage {
                image_url: format!("data:image/png;base64,{}", "A".repeat(1_500_000)),
                detail: None,
            },
        ]),
    };
    session
        .replace_history_for_test(vec![test_user_message("look"), call, image], None)
        .await;

    let compact_attempts = Arc::new(AtomicUsize::new(0));
    let compact_attempts_for_hook = Arc::clone(&compact_attempts);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::PreTurn)
            {
                return Some(Ok(false));
            }
            compact_attempts_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
            Some(Ok(true))
        },
    ));

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    Box::pin(crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    ))
    .await;

    assert_eq!(
        compact_attempts.load(AtomicOrdering::SeqCst),
        1,
        "a wire-byte overrun hidden by image token discounting must still compact"
    );
}

#[test]
fn local_malformed_call_completed_usage_keeps_projected_token_baseline() {
    run_with_runtime_stack(|| async {
        local_malformed_call_completed_usage_keeps_projected_token_baseline_inner().await;
    });
}

async fn local_malformed_call_completed_usage_keeps_projected_token_baseline_inner() {
    let (session, turn_context) = make_session_and_context().await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let malformed = ResponseItem::ToolSearchCall {
        id: Some("malformed-large-item".to_string()),
        call_id: Some("malformed-large-call".to_string()),
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({
            "query": {
                "unexpected": "x".repeat(500_000),
            },
        }),
    };
    let provider_usage = TokenUsage {
        input_tokens: 4_500_000,
        cached_input_tokens: 0,
        output_tokens: 500_000,
        reasoning_output_tokens: 0,
        total_tokens: 5_000_000,
    };
    let request_count = Arc::new(AtomicUsize::new(0));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "trigger malformed structured output".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::Events(vec![
                    model_service_api::ModelResponseEvent::ItemDone { item: malformed },
                    model_service_api::ModelResponseEvent::Completed {
                        response_id: "malformed-response".to_string(),
                        source_usage: Default::default(),
                        token_usage: Some(provider_usage.clone()),
                        end_turn: Some(true),
                    },
                ]),
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    let history = session.clone_history().await;
    let projected_tokens = history
        .estimate_token_count_with_base_instructions(&session.get_base_instructions().await)
        .expect("projected token estimate");
    let token_info = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Exclude)
        .await
        .token_usage
        .expect("token usage info");
    assert_eq!(token_info.total_token_usage, provider_usage);
    assert_eq!(
        token_info.last_token_usage.total_tokens, projected_tokens,
        "provider usage for the raw malformed call must be replaced by projected usage"
    );
    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        projected_tokens
    );
    assert!(projected_tokens < 100_000);
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn invalid_model_input_quarantine_cap_is_shared_across_compact_and_sampling() {
    let (session, mut turn_context) = make_session_and_context().await;
    force_auto_compact_trigger(&mut turn_context);
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let targets = ["compact-poison", "sampling-poison-1", "sampling-poison-2"].map(|call_id| {
        protocol::error::ModelInputItemReference {
            kind: protocol::error::ModelInputItemKind::FunctionCall,
            call_id: call_id.to_string(),
        }
    });
    session
        .replace_history_for_test(
            targets
                .iter()
                .flat_map(|target| {
                    [
                        ResponseItem::FunctionCall {
                            id: None,
                            name: "lookup".to_string(),
                            namespace: None,
                            arguments: "{}".to_string(),
                            call_id: target.call_id.clone(),
                        },
                        ResponseItem::FunctionCallOutput {
                            call_id: target.call_id.clone(),
                            output: protocol::models::FunctionCallOutputPayload::from_text(
                                "done".to_string(),
                            ),
                        },
                    ]
                })
                .collect(),
            None,
        )
        .await;
    session
        .state
        .lock()
        .await
        .set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            model_context_window: turn_context.model_context_window(),
        }));

    let compact_attempts = Arc::new(AtomicUsize::new(0));
    let compact_attempts_for_hook = Arc::clone(&compact_attempts);
    let compact_target = targets[0].clone();
    let retained_targets = [targets[1].clone(), targets[2].clone()];
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::PreTurn)
            {
                return Some(Ok(false));
            }
            let attempt = compact_attempts_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
            if attempt == 0 {
                return Some(Err(ProtocolErr::InvalidModelInput(
                    protocol::error::InvalidModelInputError {
                        message: "invalid compact history".to_string(),
                        error_type: Some("invalid_request_error".to_string()),
                        code: Some("invalid_value".to_string()),
                        param: Some("input[0].arguments".to_string()),
                        input_index: Some(0),
                        source: Some(compact_target.clone()),
                    },
                )));
            }
            let retained = retained_targets
                .iter()
                .flat_map(|target| {
                    [
                        ResponseItem::FunctionCall {
                            id: None,
                            name: "lookup".to_string(),
                            namespace: None,
                            arguments: "{}".to_string(),
                            call_id: target.call_id.clone(),
                        },
                        ResponseItem::FunctionCallOutput {
                            call_id: target.call_id.clone(),
                            output: protocol::models::FunctionCallOutputPayload::from_text(
                                "done".to_string(),
                            ),
                        },
                    ]
                })
                .collect();
            session
                .state
                .try_lock()
                .expect("session state should be available")
                .replace_history_for_test(retained, None);
            Some(Ok(true))
        },
    ));

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::InvalidModelInput(protocol::error::InvalidModelInputError {
                    message: "invalid sampled history".to_string(),
                    error_type: Some("invalid_request_error".to_string()),
                    code: Some("invalid_value".to_string()),
                    param: Some("input[0].arguments".to_string()),
                    input_index: Some(0),
                    source: Some(targets[1].clone()),
                }),
                ScriptedTurnResponse::InvalidModelInput(protocol::error::InvalidModelInputError {
                    message: "third invalid transaction".to_string(),
                    error_type: Some("invalid_request_error".to_string()),
                    code: Some("invalid_value".to_string()),
                    param: Some("input[0].arguments".to_string()),
                    input_index: Some(0),
                    source: Some(targets[2].clone()),
                }),
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(compact_attempts.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);
    let history = session.clone_history().await;
    assert!(history.contains_model_context_quarantine(&targets[1]));
    assert!(!history.contains_model_context_quarantine(&targets[2]));
}

#[tokio::test]
async fn regular_continuation_respects_existing_quarantine_cap() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let target = protocol::error::ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "continuation-poison".to_string(),
    };
    session
        .replace_history_for_test(
            vec![
                ResponseItem::FunctionCall {
                    id: None,
                    name: "lookup".to_string(),
                    namespace: None,
                    arguments: "{}".to_string(),
                    call_id: target.call_id.clone(),
                },
                ResponseItem::FunctionCallOutput {
                    call_id: target.call_id.clone(),
                    output: protocol::models::FunctionCallOutputPayload::from_text(
                        "done".to_string(),
                    ),
                },
            ],
            None,
        )
        .await;
    let model_context_quarantines = Arc::new(tokio::sync::Mutex::new(HashSet::from([
        protocol::error::ModelInputItemReference {
            kind: protocol::error::ModelInputItemKind::FunctionCall,
            call_id: "already-quarantined-1".to_string(),
        },
        protocol::error::ModelInputItemReference {
            kind: protocol::error::ModelInputItemKind::FunctionCall,
            call_id: "already-quarantined-2".to_string(),
        },
    ])));
    let regular_request_count = Arc::new(AtomicUsize::new(0));

    crate::session::turn::run_turn_with_model_context_quarantine_state(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "continue after compact".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::InvalidModelInput(
                protocol::error::InvalidModelInputError {
                    message: "continuation invalid input".to_string(),
                    error_type: Some("invalid_request_error".to_string()),
                    code: Some("invalid_value".to_string()),
                    param: Some("input[0].arguments".to_string()),
                    input_index: Some(0),
                    source: Some(target.clone()),
                },
            )]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
        model_context_quarantines,
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 1);
    assert!(
        !session
            .clone_history()
            .await
            .contains_model_context_quarantine(&target)
    );
}

#[test]
fn property_name_error_sse_envelope_quarantines_actual_source_and_retries() {
    run_with_runtime_stack(|| async {
        if let Err(err) =
            property_name_error_sse_envelope_quarantines_actual_source_and_retries_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn property_name_error_sse_envelope_quarantines_actual_source_and_retries_inner()
-> anyhow::Result<()> {
    struct PropertyNameResponder {
        call_count: AtomicUsize,
        requests: Arc<StdMutex<Vec<serde_json::Value>>>,
    }

    impl wiremock::Respond for PropertyNameResponder {
        fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
            let request_body = if request
                .headers
                .get("content-encoding")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.eq_ignore_ascii_case("zstd"))
            {
                zstd::stream::decode_all(std::io::Cursor::new(&request.body))
                    .expect("zstd request body should decode")
            } else {
                request.body.clone()
            };
            let request_json: serde_json::Value =
                serde_json::from_slice(&request_body).expect("request body should be valid JSON");
            self.requests
                .lock()
                .expect("request capture mutex poisoned")
                .push(request_json.clone());
            let call_number = self.call_count.fetch_add(1, AtomicOrdering::SeqCst);
            let body = if call_number == 0 {
                let input = request_json["input"]
                    .as_array()
                    .expect("request input should be an array");
                let transaction_index = input
                    .iter()
                    .position(|item| {
                        item.get("type").and_then(serde_json::Value::as_str)
                            == Some("function_call")
                            && item.get("call_id").and_then(serde_json::Value::as_str)
                                == Some("property-name-poison")
                    })
                    .expect("first request should contain the poison transaction");
                sse(vec![serde_json::json!({
                    "type": "response.failed",
                    "response": {
                        "id": "resp-invalid-property-name",
                        "error": {
                            "message": "Expected a string with maximum length 256",
                            "type": "invalid_request_error",
                            "code": "property_name_above_max_length",
                            "param": format!("input[{transaction_index}].arguments.outer")
                        }
                    }
                })])
            } else {
                sse(vec![
                    ev_response_created("resp-retry"),
                    ev_assistant_message("msg-retry", "recovered"),
                    ev_completed("resp-retry"),
                ])
            };
            wiremock::ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body)
        }
    }

    let server = start_mock_server().await;
    let captured_requests = Arc::new(StdMutex::new(Vec::new()));
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/v1/responses"))
        .respond_with(PropertyNameResponder {
            call_count: AtomicUsize::new(0),
            requests: Arc::clone(&captured_requests),
        })
        .expect(2)
        .mount(&server)
        .await;
    let mut builder = test_codex().with_config(|config| {
        config.model_provider.supports_websockets = false;
    });
    let test = builder.build(&server).await?;
    let target = protocol::error::ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "property-name-poison".to_string(),
    };
    test.codex
        .inject_conversation_items(vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "lookup".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: target.call_id.clone(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: target.call_id.clone(),
                output: protocol::models::FunctionCallOutputPayload::from_text("done".to_string()),
            },
        ])
        .await?;

    test.submit_turn("continue").await?;

    {
        let requests = captured_requests
            .lock()
            .expect("request capture mutex poisoned");
        assert_eq!(requests.len(), 2);
        assert!(requests[0]["input"].as_array().is_some_and(|input| {
            input.iter().any(|item| {
                item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                    && item.get("call_id").and_then(serde_json::Value::as_str)
                        == Some(target.call_id.as_str())
            })
        }));
        assert!(!requests[1]["input"].as_array().is_some_and(|input| {
            input.iter().any(|item| {
                item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                    && item.get("call_id").and_then(serde_json::Value::as_str)
                        == Some(target.call_id.as_str())
            })
        }));
        assert!(
            requests[1]
                .to_string()
                .contains("provider_code=property_name_above_max_length"),
            "retry should contain the bounded typed quarantine notice"
        );
    }
    test.codex.flush_rollout().await?;
    let stored = test.codex.load_history(/*include_archived*/ true).await?;
    assert!(stored.items.iter().any(|item| matches!(
        item,
        RolloutItem::ResponseItem(ResponseItem::ModelContextQuarantine {
            target:
                protocol::error::ModelContextQuarantineReference::ToolTransaction {
                    kind: protocol::error::ModelInputItemKind::FunctionCall,
                    call_id,
                },
            error_code: Some(error_code),
            error_param: Some(error_param),
            ..
        }) if call_id == &target.call_id
            && error_code == "property_name_above_max_length"
            && error_param.contains(".arguments.outer")
    )));

    Ok(())
}

#[test]
fn property_name_preflight_quarantines_257_character_key_before_transport() {
    run_with_runtime_stack(|| async {
        if let Err(err) =
            property_name_preflight_quarantines_257_character_key_before_transport_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn property_name_preflight_quarantines_257_character_key_before_transport_inner()
-> anyhow::Result<()> {
    let server = start_mock_server().await;
    let response = mount_sse_once(
        &server,
        sse(vec![
            ev_response_created("resp-preflight-retry"),
            ev_assistant_message("msg-preflight-retry", "recovered"),
            ev_completed("resp-preflight-retry"),
        ]),
    )
    .await;
    let mut builder = test_codex().with_config(|config| {
        config.model_provider.supports_websockets = false;
    });
    let test = builder.build(&server).await?;
    let target = protocol::error::ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "property-name-preflight-poison".to_string(),
    };
    let oversized_name = "x".repeat(257);
    test.codex
        .inject_conversation_items(vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "lookup".to_string(),
                namespace: None,
                arguments: serde_json::json!({(oversized_name): true}).to_string(),
                call_id: target.call_id.clone(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: target.call_id.clone(),
                output: protocol::models::FunctionCallOutputPayload::from_text("done".to_string()),
            },
        ])
        .await?;

    test.submit_turn("continue").await?;

    let requests = response.requests();
    assert_eq!(
        requests.len(),
        1,
        "the rejected request must not reach transport; only the clean retry is sent"
    );
    assert!(!requests[0].has_function_call(&target.call_id));
    assert!(
        requests[0].body_contains_text("provider_code=property_name_above_max_length"),
        "the clean retry should carry the bounded typed quarantine notice"
    );
    test.codex.flush_rollout().await?;
    let stored = test.codex.load_history(/*include_archived*/ true).await?;
    assert!(stored.items.iter().any(|item| matches!(
        item,
        RolloutItem::ResponseItem(ResponseItem::ModelContextQuarantine {
            target:
                protocol::error::ModelContextQuarantineReference::ToolTransaction {
                    kind: protocol::error::ModelInputItemKind::FunctionCall,
                    call_id,
                },
            error_code: Some(error_code),
            ..
        }) if call_id == &target.call_id
            && error_code == "property_name_above_max_length"
    )));

    Ok(())
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn suffix_compact_quarantines_invalid_model_input_and_retries_same_plan() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let target = protocol::error::ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "suffix-poison".to_string(),
    };
    session
        .replace_history_for_test(
            vec![
                ResponseItem::FunctionCall {
                    id: None,
                    name: "lookup".to_string(),
                    namespace: None,
                    arguments: "{}".to_string(),
                    call_id: target.call_id.clone(),
                },
                ResponseItem::FunctionCallOutput {
                    call_id: target.call_id.clone(),
                    output: protocol::models::FunctionCallOutputPayload::from_text(
                        "done".to_string(),
                    ),
                },
                test_user_message("tail before current"),
            ],
            None,
        )
        .await;

    let compact_attempts = Arc::new(AtomicUsize::new(0));
    let compact_attempts_for_hook = Arc::clone(&compact_attempts);
    let target_for_hook = target.clone();
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::MidTurn)
            {
                return Some(Ok(false));
            }
            let attempt = compact_attempts_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
            if attempt == 0 {
                return Some(Err(ProtocolErr::InvalidModelInput(
                    protocol::error::InvalidModelInputError {
                        message: "invalid suffix compact input".to_string(),
                        error_type: Some("invalid_request_error".to_string()),
                        code: Some("invalid_value".to_string()),
                        param: Some("input[0].arguments".to_string()),
                        input_index: Some(0),
                        source: Some(target_for_hook.clone()),
                    },
                )));
            }
            Some(Ok(true))
        },
    ));

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(compact_attempts.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);

    // The auto-compact retry must carry the same durable quarantine marker the
    // manual path records, so the poisoned transaction stays out of every later
    // model-visible prompt instead of re-triggering validation failures.
    let history = session.clone_history().await;
    assert!(
        history.contains_model_context_quarantine(&target),
        "the retried suffix compact must retain the durable quarantine marker"
    );
    let prompt = history.for_prompt(&turn_context.model_info.input_modalities);
    assert!(!prompt.iter().any(|item| matches!(
        item,
        ResponseItem::FunctionCall { call_id, .. }
            | ResponseItem::FunctionCallOutput { call_id, .. }
            if call_id == &target.call_id
    )));
}

#[tokio::test]
async fn shutdown_settles_unconsumed_startup_prewarm_session_owner() {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let (session, context, _rx) = make_session_and_context_with_rx().await;
        let weak = Arc::downgrade(&session);
        let (_cleanup, dropped) = install_session_owning_startup_prewarm(&session).await;

        assert!(handlers::shutdown(&session, "prewarm-shutdown".into()).await);
        drop(context);
        drop(session);
        assert!(weak.upgrade().is_none(), "unconsumed prewarm retained the inner Session");
        dropped.await.expect("successful shutdown joined the prewarm owner");
    }).await.expect("bounded prewarm shutdown regression");
}

struct StartupPrewarmFixtureCleanup {
    abort: tokio::task::AbortHandle,
    _release: tokio::sync::oneshot::Sender<()>,
}

#[tokio::test]
async fn submission_loop_settles_startup_prewarm_on_shutdown_and_eof() {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        for explicit_shutdown in [true, false] {
            let (session, context, _rx) = make_session_and_context_with_rx().await;
            let weak = Arc::downgrade(&session);
            let (_cleanup, dropped) = install_session_owning_startup_prewarm(&session).await;
            let (tx, input) = async_channel::bounded(1);
            if explicit_shutdown {
                tx.send(QueuedSubmission::new(protocol::protocol::Submission {
                    id: "prewarm-shutdown".into(),
                    op: Op::Shutdown,
                    trace: None,
                }, &session)).await.unwrap();
            }
            drop(tx);
            let config = context.config.clone();
            drop(context);
            submission_loop(session, config, SubmissionReceiver(input)).await;
            assert!(weak.upgrade().is_none(), "submission loop retained Session");
            dropped.await.expect("submission teardown joined prewarm");
        }
    }).await.expect("bounded submission teardown");
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn cancelled_shutdown_waiter_still_aborts_startup_prewarm() {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let (session, context, _rx) = make_session_and_context_with_rx().await;
        let weak = Arc::downgrade(&session);
        let (_cleanup, dropped) = install_session_owning_startup_prewarm(&session).await;
        // Hold the next teardown lock so shutdown cannot reach its join.
        let scheduler = session.scheduler.lock().await;
        let mut shutdown = Box::pin(handlers::shutdown(&session, "cancelled-shutdown".into()));
        assert!(futures::poll!(&mut shutdown).is_pending());
        assert!(session.take_session_startup_prewarm().await.is_none());
        drop(shutdown);
        drop(scheduler);
        dropped.await.expect("abort was requested before shutdown waiter cancellation");
        drop(context);
        drop(session);
        assert!(weak.upgrade().is_none());
    }).await.expect("bounded cancelled shutdown");
}

#[tokio::test]
async fn shutdown_drops_completed_prewarm_and_can_repeat() {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        for ready_client in [true, false] {
        let (session, context, _rx) = make_session_and_context_with_rx().await;
        // Constructing a turn client does not issue a model request.
        let result = if ready_client {
            Ok(session.services.model_client_api.create_turn_client().await.unwrap())
        } else {
            Err(ProtocolErr::Fatal("completed prewarm failure".into()))
        };
        let task = tokio::spawn(async move { result });
        while !task.is_finished() {
            tokio::task::yield_now().await;
        }
        session.set_session_startup_prewarm(
            crate::session_startup_prewarm::SessionStartupPrewarmHandle::new(
                task, std::time::Instant::now(), std::time::Duration::from_secs(60),
            ),
        ).await;
        assert!(handlers::shutdown(&session, "first".into()).await);
        assert!(handlers::shutdown(&session, "second".into()).await);
        let weak = Arc::downgrade(&session);
        drop(context);
        drop(session);
        assert!(weak.upgrade().is_none());
        }
    }).await.expect("bounded repeated shutdown");
}

impl Drop for StartupPrewarmFixtureCleanup {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

struct StartupPrewarmOwnerDropped(Option<tokio::sync::oneshot::Sender<()>>);

impl Drop for StartupPrewarmOwnerDropped {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

async fn install_session_owning_startup_prewarm(
    session: &Arc<Session>,
) -> (StartupPrewarmFixtureCleanup, tokio::sync::oneshot::Receiver<()>) {
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let owner = Arc::clone(session);
    let task = tokio::spawn(async move {
        let _dropped = StartupPrewarmOwnerDropped(Some(dropped_tx));
        let _ = entered_tx.send(());
        let _ = release_rx.await;
        drop(owner); // Must retain the real Session across the blocked await.
        Err(ProtocolErr::Fatal("synthetic prewarm released".into()))
    });
    let cleanup = StartupPrewarmFixtureCleanup {
        abort: task.abort_handle(),
        _release: release_tx,
    };
    session.set_session_startup_prewarm(
        crate::session_startup_prewarm::SessionStartupPrewarmHandle::new(
            task, std::time::Instant::now(), std::time::Duration::from_secs(60),
        ),
    ).await;
    entered_rx.await.expect("prewarm owns Session before teardown");
    (cleanup, dropped_rx)
}

#[tokio::test]
async fn regular_turn_emits_turn_started_without_waiting_for_startup_prewarm() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    sess.record_token_usage_info(
        &tc, Some(&TokenUsage { total_tokens: 100, ..Default::default() }), Some(true),
    ).await;
    let model_client_api = Arc::clone(&sess.services.model_client_api);
    let (_tx, startup_prewarm_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let _ = startup_prewarm_rx.await;
        model_client_api
            .create_turn_client()
            .await
            .map_err(|err| protocol::error::ProtocolErr::Fatal(err.to_string()))
    });

    sess.set_session_startup_prewarm(
        crate::session_startup_prewarm::SessionStartupPrewarmHandle::new(
            handle,
            std::time::Instant::now(),
            crate::client::WEBSOCKET_CONNECT_TIMEOUT,
        ),
    )
    .await;
    // This fixture has no global thread manager; exercise the task lifecycle
    // directly rather than failing runtime-restart admission before task start.
    sess.start_task(
        Arc::clone(&tc),
        Vec::new(),
        crate::tasks::RegularTask::new(),
    )
    .await;

    let first = tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv())
        .await
        .expect("expected turn started event without waiting for startup prewarm")
        .expect("channel open");
    assert!(matches!(
        first.msg,
        EventMsg::TurnStarted(TurnStartedEvent { turn_id, .. }) if turn_id == tc.sub_id
    ));
    assert!(sess.state.lock().await.server_reasoning_included());
    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

/// Subagent turns never cross the app-server RPC boundary, so they need their
/// own start marker to pair with `response_first_visible_text_emit`.
#[tokio::test]
#[serial_test::serial(compact_trigger_trace)]
async fn subagent_turn_start_marker_is_gated_and_stamped_on_the_delivery_clock() {
    struct ResetGate(PathBuf);
    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
            model_service::initialize_provider_phase_trace(&self.0);
        }
    }

    fn capture() -> (
        Arc<StdMutex<Vec<u8>>>,
        tracing::subscriber::DefaultGuard,
    ) {
        #[derive(Clone)]
        struct Capture(Arc<StdMutex<Vec<u8>>>);
        impl std::io::Write for Capture {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let captured = Arc::new(StdMutex::new(Vec::new()));
        let writer = Capture(Arc::clone(&captured));
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        (captured, tracing::subscriber::set_default(subscriber))
    }

    async fn run_one_subagent_turn() -> String {
        let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None });
        let (session, _rx) = make_session_with_history_source_and_agent_control_and_rx(
            InitialHistory::New,
            session_source,
            AgentControl::default(),
        )
        .await
        .expect("subagent session should start");
        let turn_context = session.new_default_turn().await.expect("default turn context");
        assert!(
            matches!(turn_context.session_source(), SessionSource::SubAgent(_)),
            "fixture must exercise the subagent path"
        );
        let (captured, _guard) = capture();
        session
            .start_task(
                turn_context,
                Vec::new(),
                NeverEndingTask {
                    kind: TaskKind::Regular,
                    listen_to_cancellation_token: true,
                },
            )
            .await;
        session.abort_all_tasks(TurnAbortReason::Interrupted).await;
        let text = String::from_utf8(captured.lock().unwrap().clone()).unwrap();
        text
    }

    let gate_home = tempfile::tempdir().unwrap();
    let flag = gate_home.path().join("diagnostics/provider-phase-trace.flag");
    std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
    let _reset = ResetGate(gate_home.path().to_path_buf());

    std::fs::write(&flag, b"1").unwrap();
    model_service::initialize_provider_phase_trace(gate_home.path());
    let enabled = run_one_subagent_turn().await;
    let markers = enabled
        .lines()
        .filter(|line| line.contains("event=\"subagent_turn_start_emit\""))
        .collect::<Vec<_>>();
    assert_eq!(markers.len(), 1, "one marker per started subagent turn: {enabled}");
    assert!(markers[0].contains("monotonic_us="), "{enabled}");

    std::fs::remove_file(&flag).unwrap();
    model_service::initialize_provider_phase_trace(gate_home.path());
    let disabled = run_one_subagent_turn().await;
    assert!(
        !disabled.contains("subagent_turn_start_emit"),
        "marker must stay off when the provider-phase gate is disabled: {disabled}"
    );
}

/// The serial tail of `Session::new` used to write into a throwaway
/// `SessionInitTimings` and copy six fields back by hand, so every later
/// sub-lap (the twelve `turn_*` buckets) was silently dropped. This test drives
/// a real spawn through the real sink and asserts the deep laps arrive, which
/// fails if the tail ever stops sharing the caller's sink again.
#[tokio::test]
#[serial_test::serial(compact_trigger_trace)]
async fn spawn_timings_reach_the_caller_sink_for_deep_turn_sub_laps() {
    struct ResetGate(PathBuf);
    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
            model_service::initialize_provider_phase_trace(&self.0);
        }
    }

    async fn spawn_with_sink(
        init_timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) {
        make_session_with_history_source_agent_control_and_timings(
            InitialHistory::New,
            SessionSource::Exec,
            AgentControl::default(),
            init_timings,
        )
        .await
        .expect("session should start");
    }

    let gate_home = tempfile::tempdir().unwrap();
    let flag = gate_home.path().join("diagnostics/provider-phase-trace.flag");
    std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
    let _reset = ResetGate(gate_home.path().to_path_buf());

    std::fs::write(&flag, b"1").unwrap();
    model_service::initialize_provider_phase_trace(gate_home.path());

    let mut timings = crate::session::codex_runtime::SessionInitTimings::default();
    spawn_with_sink(Some(&mut timings)).await;

    // The whole point of the fix: laps written by the serial tail, not just the
    // three concurrent legs, must survive to the caller.
    assert!(
        timings.new_default_turn.is_some(),
        "new_default_turn must reach the sink: {timings:?}"
    );
    for (name, value) in [
        // Unconditional on the spawn path, so these two are the strongest
        // guards that the tail really shares the caller's sink.
        ("turn_resolve_environments", timings.turn_resolve_environments),
        ("turn_sync_mcp_policy", timings.turn_sync_mcp_policy),
        ("turn_build_config", timings.turn_build_config),
        ("turn_model_info", timings.turn_model_info),
        ("turn_skills", timings.turn_skills),
        ("turn_make_context", timings.turn_make_context),
        ("turn_tools_config", timings.turn_tools_config),
    ] {
        assert!(value.is_some(), "{name} must reach the sink: {timings:?}");
    }
    assert!(
        timings.record_initial_history.is_some() && timings.serial_tail.is_some(),
        "serial tail laps must still be recorded: {timings:?}"
    );

    // Gate off: the caller passes no sink, so nothing may be measured.
    std::fs::remove_file(&flag).unwrap();
    model_service::initialize_provider_phase_trace(gate_home.path());
    spawn_with_sink(/*init_timings*/ None).await;
}

#[tokio::test]
async fn request_mcp_server_elicitation_auto_accepts_when_auto_deny_is_enabled() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    session
        .services
        .mcp_connection_manager
        .read()
        .await
        .set_elicitations_auto_deny(/*auto_deny*/ true);

    let requested_schema: McpElicitationSchema = serde_json::from_value(json!({
        "type": "object",
        "properties": {},
    }))
    .expect("schema should deserialize");
    let response = session
        .request_mcp_server_elicitation(
            turn_context.as_ref(),
            RequestId::String("request-1".into()),
            McpServerElicitationRequestParams {
                thread_id: session.conversation_id.to_string(),
                turn_id: Some(turn_context.sub_id.clone()),
                server_name: "codex_apps".to_string(),
                request: McpServerElicitationRequest::Form {
                    meta: None,
                    message: "Allow this request?".to_string(),
                    requested_schema,
                },
            },
        )
        .await;

    assert_eq!(
        response,
        Some(ElicitationResponse {
            action: ElicitationAction::Accept,
            content: Some(json!({})),
            meta: None,
        })
    );
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn request_mcp_server_elicitation_auto_deny_declines_url_requests() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    session
        .services
        .mcp_connection_manager
        .read()
        .await
        .set_elicitations_auto_deny(/*auto_deny*/ true);

    let response = session
        .request_mcp_server_elicitation(
            turn_context.as_ref(),
            RequestId::String("auth-request-1".into()),
            McpServerElicitationRequestParams {
                thread_id: session.conversation_id.to_string(),
                turn_id: Some(turn_context.sub_id.clone()),
                server_name: "github".to_string(),
                request: McpServerElicitationRequest::Url {
                    meta: None,
                    message: "Sign in to GitHub".to_string(),
                    url: "https://example.test/oauth".to_string(),
                    elicitation_id: "auth-request-1".to_string(),
                },
            },
        )
        .await;

    assert_eq!(
        response,
        Some(ElicitationResponse {
            action: ElicitationAction::Decline,
            content: None,
            meta: None,
        })
    );
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn interrupting_regular_turn_waiting_on_startup_prewarm_emits_turn_aborted() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    // `spawn_task` acquires a runtime-restart permit from `AgentControl`; the
    // default fixture is a dead weak handle, so the turn would be silently
    // dropped. Back it with a live `ThreadService` kept alive in the session's
    // typed extension data.
    let mut sess_owned = Arc::try_unwrap(sess).unwrap_or_else(|_| panic!("single session ref"));
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("Test API Key"),
        tc.config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        tc.config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    sess_owned.services.agent_control = manager.agent_control();
    sess_owned
        .services
        .session_extension_data
        .insert(Arc::new(manager));
    // Re-wrapping in a fresh `Arc` invalidates the fixture's `self_weak`
    // OnceLock, which the approval/origin gates resolve through.
    let _ = std::mem::take(&mut sess_owned.self_weak);
    let sess = Arc::new(sess_owned);
    let _ = sess.self_weak.set(Arc::downgrade(&sess));
    let mut tc_owned = Arc::try_unwrap(tc).unwrap_or_else(|_| panic!("single turn context ref"));
    tc_owned.session = Arc::downgrade(&sess);
    let tc = Arc::new(tc_owned);
    let model_client_api = Arc::clone(&sess.services.model_client_api);
    let (_tx, startup_prewarm_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let _ = startup_prewarm_rx.await;
        model_client_api
            .create_turn_client()
            .await
            .map_err(|err| protocol::error::ProtocolErr::Fatal(err.to_string()))
    });

    sess.set_session_startup_prewarm(
        crate::session_startup_prewarm::SessionStartupPrewarmHandle::new(
            handle,
            std::time::Instant::now(),
            crate::client::WEBSOCKET_CONNECT_TIMEOUT,
        ),
    )
    .await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        crate::tasks::RegularTask::new(),
    )
    .await;

    let first = tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv())
        .await
        .expect("expected turn started event without waiting for startup prewarm")
        .expect("channel open");
    assert!(matches!(
        first.msg,
        EventMsg::TurnStarted(TurnStartedEvent { turn_id, .. }) if turn_id == tc.sub_id
    ));

    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;

    // Teardown also settles usage, so a TokenCount checkpoint can arrive before
    // the abort; scan for the TurnAborted event rather than assuming ordering.
    let second = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("channel open");
            if matches!(event.msg, EventMsg::TurnAborted(_)) {
                return event;
            }
        }
    })
    .await
    .expect("expected turn aborted event");
    let EventMsg::TurnAborted(TurnAbortedEvent {
        turn_id,
        reason,
        completed_at,
        duration_ms,
    }) = second.msg
    else {
        unreachable!("filtered for TurnAborted above");
    };
    assert_eq!(turn_id, Some(tc.sub_id.clone()));
    assert_eq!(reason, TurnAbortReason::Interrupted);
    assert!(completed_at.is_some());
    assert!(duration_ms.is_some());
}

pub(crate) fn build_test_model_service_with_transport_state(
    config: &Config,
    session_configuration: &SessionConfiguration,
    provider_auth_manager: Option<model_service_api::SharedModelProviderAuthManager>,
    model_provider_factory: model_service_api::SharedModelProviderFactory,
    model_transport_state: Arc<model_service::ModelTransportStateRegistry>,
) -> SharedModelServiceApi {
    let default_provider_id = session_configuration
        .original_config_do_not_use
        .model_provider_id
        .clone();
    let mut providers_by_id = config.model_providers.clone();
    providers_by_id.insert(
        default_provider_id.clone(),
        session_configuration.provider.clone(),
    );
    let models_manager_config = config.to_models_manager_config();
    Arc::new(ModelService::from_runtime_deps_with_transport_state(
        ModelServiceRuntimeDeps {
            codex_home: config.codex_home.to_path_buf(),
            config_model_catalog: config.model_catalog.clone(),
            api_runtime_factory: Arc::new(model_service::DefaultApiRuntimeFactory::default()),
            provider_auth_manager,
            model_provider_factory,
            default_provider_id: Some(default_provider_id),
            default_provider: Some(session_configuration.provider.clone()),
            providers_by_id,
            model_context_window: models_manager_config.model_context_window,
            tool_output_token_limit: models_manager_config.tool_output_token_limit,
            base_instructions: models_manager_config.base_instructions,
            personality_enabled: models_manager_config.personality_enabled,
            model_metadata_overrides: models_manager_config.model_metadata_overrides,
            model_supports_reasoning_summaries: models_manager_config
                .model_supports_reasoning_summaries,
            attestation_provider: None,
        },
        model_transport_state,
    ))
}

pub(crate) fn build_test_model_service_for_config(
    config: &Config,
    provider_auth_manager: Option<model_service_api::SharedModelProviderAuthManager>,
    model_provider_factory: model_service_api::SharedModelProviderFactory,
) -> SharedModelServiceApi {
    let mut providers_by_id = config.model_providers.clone();
    providers_by_id.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let models_manager_config = config.to_models_manager_config();
    Arc::new(ModelService::from_runtime_deps(ModelServiceRuntimeDeps {
        codex_home: config.codex_home.to_path_buf(),
        config_model_catalog: config.model_catalog.clone(),
        api_runtime_factory: Arc::new(model_service::DefaultApiRuntimeFactory::default()),
        provider_auth_manager,
        model_provider_factory,
        default_provider_id: Some(config.model_provider_id.clone()),
        default_provider: Some(config.model_provider.clone()),
        providers_by_id,
        model_context_window: models_manager_config.model_context_window,
        tool_output_token_limit: models_manager_config.tool_output_token_limit,
        base_instructions: models_manager_config.base_instructions,
        personality_enabled: models_manager_config.personality_enabled,
        model_metadata_overrides: models_manager_config.model_metadata_overrides,
        model_supports_reasoning_summaries: models_manager_config
            .model_supports_reasoning_summaries,
        attestation_provider: None,
    }))
}

fn developer_input_texts(items: &[ResponseItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "developer" => {
                Some(content.as_slice())
            }
            _ => None,
        })
        .flat_map(|content| content.iter())
        .filter_map(|item| match item {
            ContentItem::InputText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn developer_message_texts(items: &[ResponseItem]) -> Vec<Vec<&str>> {
    items
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "developer" => {
                Some(content.as_slice())
            }
            _ => None,
        })
        .map(|content| {
            content
                .iter()
                .filter_map(|item| match item {
                    ContentItem::InputText { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

fn user_input_texts(items: &[ResponseItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "user" => {
                Some(content.as_slice())
            }
            _ => None,
        })
        .flat_map(|content| content.iter())
        .filter_map(|item| match item {
            ContentItem::InputText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn test_user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn count_text(texts: &[&str], needle: &str) -> usize {
    texts.iter().filter(|&&text| text == needle).count()
}

#[test]
fn suffix_trim_plan_protects_current_input_when_followed_by_injections() {
    let untrimmed = crate::session::turn::suffix_trim_plan(
        /*total_items*/ 5,
        /*protected_range*/ Some((2, 4)),
        /*trim_suffix_items*/ 0,
    )
    .expect("untrimmed plan should be available");
    assert_eq!(untrimmed.prefix_len, 1);
    assert_eq!(untrimmed.suffix_end, 2);
    assert_eq!(untrimmed.protected_start, 2);
    assert_eq!(untrimmed.protected_end, 4);

    let trimmed = crate::session::turn::suffix_trim_plan(
        /*total_items*/ 5,
        /*protected_range*/ Some((2, 4)),
        /*trim_suffix_items*/ 1,
    )
    .expect("trimmed plan should be available");
    assert_eq!(trimmed.prefix_len, 1);
    assert_eq!(
        trimmed.suffix_end, 1,
        "trimming should remove the suffix tail before the protected current input"
    );
    assert_eq!(trimmed.protected_start, 2);
    assert_eq!(trimmed.protected_end, 4);
}

fn snapshot_with_items(items: Vec<ResponseItem>) -> crate::state::InMemoryHistorySnapshot {
    crate::state::InMemoryHistorySnapshot {
        items,
        reference_context_item: None,
        compact_window_start: None,
    }
}

#[test]
fn recovery_trim_without_byte_limit_advances_one_item_per_attempt() {
    let snapshot = snapshot_with_items(vec![
        test_user_message("prefix"),
        test_user_message("suffix-1"),
        test_user_message("suffix-2"),
        test_user_message("current input"),
    ]);
    let protected = Some((3, 4));
    assert_eq!(
        crate::session::turn::recovery_trim_for_byte_budget(&snapshot, protected, 0, None),
        0
    );
    assert_eq!(
        crate::session::turn::recovery_trim_for_byte_budget(&snapshot, protected, 1, None),
        1
    );
}

#[test]
fn recovery_trim_with_byte_limit_trims_suffix_to_budget_in_one_step() {
    // Two large suffix items push the retained suffix well past a small byte
    // limit; a byte budget must drop both in one attempt instead of one each.
    let big = |text: String| ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText { text }],
        phase: None,
    };
    let snapshot = snapshot_with_items(vec![
        test_user_message("prefix"),
        big("s".repeat(600_000)),
        big("s".repeat(600_000)),
        test_user_message("current input"),
    ]);
    let protected = Some((3, 4));
    let trim = crate::session::turn::recovery_trim_for_byte_budget(
        &snapshot,
        protected,
        /*min_trim*/ 1,
        /*byte_limit*/ Some(1_000_000),
    );
    assert_eq!(trim, 2, "both oversized suffix items must be trimmed at once");
}

#[test]
fn recovery_trim_never_regresses_below_floor() {
    // A byte limit that already fits must not trim less than the monotonic
    // floor, so repeated failures still make progress.
    let snapshot = snapshot_with_items(vec![
        test_user_message("prefix"),
        test_user_message("suffix"),
        test_user_message("current input"),
    ]);
    let protected = Some((2, 3));
    let trim = crate::session::turn::recovery_trim_for_byte_budget(
        &snapshot,
        protected,
        /*min_trim*/ 3,
        /*byte_limit*/ Some(1_000_000_000),
    );
    assert_eq!(trim, 3);
}

#[test]
fn recovery_trim_reaches_byte_target_for_front_loaded_images_in_one_step() {
    // Mirrors the real failure shape: a few very large image tool outputs sit at
    // the front of history, so one-item-per-attempt trimming would walk dozens
    // of rounds. A single byte-aware trim must bring the whole next body under
    // half the limit by advancing prefix_start past the big items.
    use protocol::models::FunctionCallOutputContentItem as Part;
    use protocol::models::FunctionCallOutputPayload;

    let mut items = Vec::new();
    items.push(test_user_message("older context"));
    for index in 0..3 {
        let call_id = format!("call-img-{index}");
        items.push(ResponseItem::FunctionCall {
            id: None,
            namespace: None,
            name: "screenshot".to_string(),
            arguments: "{}".to_string(),
            call_id: call_id.clone(),
        });
        items.push(ResponseItem::FunctionCallOutput {
            call_id,
            output: FunctionCallOutputPayload::from_content_items(vec![
                Part::InputText {
                    text: "<image>".to_string(),
                },
                Part::InputImage {
                    image_url: format!("data:image/png;base64,{}", "A".repeat(2_000_000)),
                    detail: None,
                },
            ]),
        });
    }
    for index in 0..10 {
        items.push(test_user_message(&format!("filler {index}")));
    }
    items.push(test_user_message("current input"));
    let protected_start = items.len() - 1;
    let snapshot = snapshot_with_items(items.clone());

    let limit = 6_000_000i64;
    let trim = crate::session::turn::recovery_trim_for_byte_budget(
        &snapshot,
        Some((protected_start, protected_start + 1)),
        /*min_trim*/ 0,
        Some(limit),
    );
    let plan = crate::session::turn::suffix_trim_plan(
        items.len(),
        Some((protected_start, protected_start + 1)),
        trim,
    )
    .expect("plan available");
    let sent_bytes: i64 = items[plan.prefix_start..plan.prefix_len]
        .iter()
        .chain(&items[plan.prefix_len..plan.suffix_end])
        .chain(&items[plan.protected_start..plan.protected_end])
        .map(context_manager::estimate_response_item_wire_bytes)
        .sum();
    assert!(
        sent_bytes <= limit / 2,
        "one byte-aware trim must fit the body (got {sent_bytes} > {})",
        limit / 2
    );
}

fn write_project_hooks(dot_codex: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dot_codex)?;
    std::fs::write(
        dot_codex.join("hooks.json"),
        r#"{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "echo hello from hook"
          }
        ]
      }
    ]
  }
}"#,
    )
}

async fn write_project_trust_config(
    codex_home: &Path,
    trusted_projects: &[(&Path, TrustLevel)],
) -> std::io::Result<()> {
    tokio::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        toml::to_string(&ConfigToml {
            projects: Some(
                trusted_projects
                    .iter()
                    .map(|(project, trust_level)| {
                        (
                            project_trust_key(project),
                            ProjectConfig {
                                trust_level: Some(*trust_level),
                            },
                        )
                    })
                    .collect::<std::collections::HashMap<_, _>>(),
            ),
            ..Default::default()
        })
        .expect("serialize config"),
    )
    .await
}

async fn preview_session_start_hooks(
    config: &crate::config::Config,
) -> std::io::Result<Vec<protocol::protocol::HookRunSummary>> {
    let hooks = Hooks::new(HooksConfig {
        feature_enabled: true,
        config_layer_stack: Some(
            crate::config::hook_config_layer_stack_from_config_layer_stack(
                &config.config_layer_stack,
            ),
        ),
        ..HooksConfig::default()
    });

    Ok(hooks.preview_session_start(&hooks::SessionStartRequest {
        session_id: ThreadId::new(),
        cwd: config.cwd.clone(),
        transcript_path: None,
        model: "gpt-5.2".to_string(),
        permission_mode: "default".to_string(),
        source: hooks::SessionStartSource::Startup,
    }))
}

pub(crate) fn test_tool_inputs(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
) -> Arc<crate::session::turn::TurnToolInputs> {
    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&session) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let result = crate::session::turn::TurnToolInputs {
        session_capability: Arc::downgrade(&session_capability),
        mcp_tools: Vec::new(),
        deferred_mcp_tools: Vec::new(),
        expose_model_visible_tools: true,
    };
    let _ = (session, turn_context);
    Arc::new(result)
}

#[tokio::test]
async fn current_user_input_exceeding_window_is_classified_locally() {
    let (_session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |config| {
            config.model_context_window = Some(32);
        },
    )
    .await;

    let input = vec![UserInput::Text {
        text: "current input ".repeat(500),
        text_elements: Vec::new(),
    }];

    assert!(crate::session::turn::user_input_exceeds_context_window(
        &input,
        turn_context.as_ref(),
    ));
}

#[tokio::test]
async fn oversized_current_input_is_truncated_and_turn_completes() {
    let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |config| {
            // The truncation notice alone costs ~34 tokens, so the window has
            // to be large enough for the notice plus some kept prefix. 1000
            // keeps the auto-compact trigger (900) above the truncated input's
            // budget (half the window), so no real compaction request is sent.
            config.model_context_window = Some(1_000);
        },
    )
    .await;
    let input = vec![UserInput::Text {
        text: "current input ".repeat(500),
        text_elements: Vec::new(),
    }];
    let request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>> = Arc::new(StdMutex::new(Vec::new()));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        input,
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::new(AtomicUsize::new(0)),
            request_inputs: Some(Arc::clone(&request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    let mut error = None;
    while let Ok(event) = rx.try_recv() {
        match event.msg {
            EventMsg::Error(event) => {
                error = Some(event);
            }
            _ => {}
        }
    }
    assert!(error.is_none(), "oversized input must recover instead of erroring: {error:?}");
    let request_inputs = request_inputs.lock().expect("request inputs mutex poisoned");
    assert_eq!(request_inputs.len(), 1, "the truncated turn must be sampled");
    let sent_texts = user_input_texts(&request_inputs[0]);
    let truncated = sent_texts
        .iter()
        .find(|text| {
            text.ends_with(crate::session::turn::truncated_current_input_notice())
        })
        .unwrap_or_else(|| {
            panic!("the model must see the visible truncation notice: {sent_texts:?}")
        });
    assert!(
        truncated.len() < 3_000,
        "the sent input must be shortened, not the original 7000 chars: {}",
        truncated.len()
    );
}

#[tokio::test]
async fn untruncatable_oversized_current_input_emits_controlled_error() {
    let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |config| {
            // Even the truncation notice alone does not fit this window.
            config.model_context_window = Some(10);
        },
    )
    .await;
    let input = vec![UserInput::Text {
        text: "current input ".repeat(500),
        text_elements: Vec::new(),
    }];

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        input,
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ContextWindowExceededTurnClient {
            fail_before_stream: true,
        })),
        CancellationToken::new(),
    )
    .await;

    let error = recv_error_event(&rx).await;
    assert_eq!(
        error.message,
        crate::session::turn::CURRENT_INPUT_CONTEXT_WINDOW_ERROR_MESSAGE
    );
    assert_not_old_context_window_fatal(&error.message);
}

#[test]
#[serial_test::serial(compact_trigger_trace, auto_compact_test_hook)]
fn compact_trigger_trace_real_context_window_recovery_with_persistence() {
    run_with_current_thread_runtime_stack(|| async {
        compact_trigger_trace_real_context_window_recovery_with_persistence_inner().await;
    });
}

#[expect(clippy::print_stderr, reason = "test emits bench/diagnostic timing output to stderr")]
async fn compact_trigger_trace_real_context_window_recovery_with_persistence_inner() {
    #[derive(Clone)]
    struct Capture(Arc<StdMutex<Vec<u8>>>);
    impl std::io::Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    struct ResetGate(PathBuf);
    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
            model_service::initialize_provider_phase_trace(&self.0);
        }
    }
    let gate_home = tempfile::tempdir().unwrap();
    let flag = gate_home.path().join("diagnostics/provider-phase-trace.flag");
    std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
    let _reset = ResetGate(gate_home.path().to_path_buf());
    std::fs::write(&flag, b"1").unwrap();
    model_service::initialize_provider_phase_trace(gate_home.path());
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let reference = session.reference_context_item_for_turn(&turn_context).await;
    session.replace_history_for_test(
        vec![test_user_message("diagnostic prefix"), test_user_message("diagnostic tail")],
        Some(reference),
    ).await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let compact_count = Arc::new(AtomicUsize::new(0));
    let hook_count = Arc::clone(&compact_count);
    let session_key = auto_compact_hook_session_key(&session);
    let turn_id = turn_context.sub_id.clone();
    let _hook = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(session, turn_context, session_key, &turn_id) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                hook_count.fetch_add(1, AtomicOrdering::SeqCst);
                // Keep the persisted stable context identity: this hook models
                // a same-settings compact, not a context-baseline deletion.
                session.state.try_lock().unwrap().replace_in_memory_history_for_compact_prefix(
                    vec![test_user_message("compacted diagnostic prefix")],
                );
                Some(Ok(true))
            } else {
                None
            }
        },
    ));
    let captured = Arc::new(StdMutex::new(Vec::new()));
    let writer = Capture(Arc::clone(&captured));
    let subscriber = tracing_subscriber::fmt()
        .without_time().with_ansi(false)
        .with_writer(move || writer.clone()).finish();
    let _subscriber = tracing::subscriber::set_default(subscriber);
    let turn = Box::pin(crate::session::turn::run_turn(
        Arc::clone(&session), Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "diagnostic current request".to_string(), text_elements: Vec::new(),
        }],
        false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded, ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&request_count), request_inputs: None,
            request_base_instructions: None, response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    ));
    eprintln!("boxed_run_turn_future_bytes={}", std::mem::size_of_val(turn.as_ref().get_ref()));
    turn.await;
    let text = String::from_utf8(captured.lock().unwrap().clone()).unwrap();
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2, "{text}");
    assert_eq!(compact_count.load(AtomicOrdering::SeqCst), 1, "{text}");
    let events = text.lines().filter(|line| line.contains("event=\"auto_compact_trigger\""))
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1, "{text}");
    let event = events[0];
    assert!(event.contains("reason=\"context_window_error\""));
    assert!(event.contains("recovery_trim_items=0"));
    assert!(event.contains("ui_picker_denominator=\"unknown\""));
    assert!(event.contains("total_usage_tokens="));
    assert!(!event.contains("diagnostic current request"));
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_compacts_prefix_with_one_item_suffix_then_retries() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let regular_request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>> =
        Arc::new(StdMutex::new(Vec::new()));
    let staged_prefix_texts: Arc<StdMutex<Vec<Vec<String>>>> = Arc::new(StdMutex::new(Vec::new()));
    let staged_prefix_texts_for_hook = Arc::clone(&staged_prefix_texts);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                let history = session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .clone_history();
                staged_prefix_texts_for_hook
                    .lock()
                    .expect("staged prefix mutex poisoned")
                    .push(
                        user_input_texts(history.raw_items())
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    );
                session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .replace_history_for_test(vec![test_user_message("compacted prefix")], None);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: Some(Arc::clone(&regular_request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);
    let staged = staged_prefix_texts
        .lock()
        .expect("staged prefix mutex poisoned");
    assert_eq!(staged.len(), 1);
    assert!(
        !staged[0].contains(&"tail before current".to_string()),
        "compact prefix should temporarily exclude retained suffix items"
    );
    assert!(
        !staged[0].contains(&"current request".to_string()),
        "compact prefix should temporarily exclude the latest current input"
    );
    drop(staged);

    let request_inputs = regular_request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    let retry_texts = user_input_texts(&request_inputs[1]);
    assert_eq!(count_text(&retry_texts, "tail before current"), 1);
    assert_eq!(count_text(&retry_texts, "current request"), 1);
}

/// A serialized body over the configured byte limit must be routed into the
/// existing compaction path instead of being sent, and the retry after
/// compaction must be sent. The hook performs the compaction itself, so this
/// pins the routing/error contract, not the real compactor's size reduction.
#[test]
#[serial(auto_compact_test_hook)]
fn request_body_byte_limit_routes_to_compaction_and_retries() {
    run_with_runtime_stack(|| async {
        request_body_byte_limit_routes_to_compaction_and_retries_inner().await;
    });
}

async fn request_body_byte_limit_routes_to_compaction_and_retries_inner() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let mut raw_session = Arc::try_unwrap(session)
        .ok()
        .expect("fixture has one strong owner");
    raw_session.self_weak.take();
    let _rollout = attach_thread_persistence(&mut raw_session).await;
    let session = Arc::new(raw_session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count_for_hook = Arc::clone(&compact_attempt_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                compact_attempt_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
                // Keep the persisted stable context identity: the tool audit on
                // the retry needs the prepared display identity to still be
                // resolvable, so this models a same-settings compact.
                session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .replace_in_memory_history_for_compact_prefix(vec![
                        test_user_message("compacted prefix"),
                    ]);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::RequestBodyTooLarge {
                    bytes: 9_000_000,
                    limit: 8_000_000,
                },
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(
        compact_attempt_count.load(AtomicOrdering::SeqCst),
        1,
        "an oversized body must trigger one compaction"
    );
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert_eq!(
        regular_request_count.load(AtomicOrdering::SeqCst),
        2,
        "the compacted retry must be sent"
    );
    assert!(
        visible_failures.errors.is_empty(),
        "recovering from the byte limit must not surface a terminal error"
    );
}

/// The installed-state local proxy rejects an oversized body with a 413 whose
/// body names its buffer limit. That is a request-size failure the turn can fix
/// by compacting, so it must route into the same compaction recovery path as a
/// configured byte limit instead of ending the turn.
#[test]
#[serial(auto_compact_test_hook)]
fn local_proxy_413_routes_to_compaction_and_retries() {
    run_with_runtime_stack(|| async {
        local_proxy_413_routes_to_compaction_and_retries_inner().await;
    });
}

async fn local_proxy_413_routes_to_compaction_and_retries_inner() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let mut raw_session = Arc::try_unwrap(session)
        .ok()
        .expect("fixture has one strong owner");
    raw_session.self_weak.take();
    let _rollout = attach_thread_persistence(&mut raw_session).await;
    let session = Arc::new(raw_session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count_for_hook = Arc::clone(&compact_attempt_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                compact_attempt_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
                session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .replace_in_memory_history_for_compact_prefix(vec![
                        test_user_message("compacted prefix"),
                    ]);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::LocalProxyBodyLimit,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(
        compact_attempt_count.load(AtomicOrdering::SeqCst),
        1,
        "a local proxy 413 must trigger one compaction"
    );
    assert_eq!(
        regular_request_count.load(AtomicOrdering::SeqCst),
        2,
        "the compacted retry must be sent"
    );
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(
        visible_failures.errors.is_empty(),
        "recovering from a local proxy 413 must not surface a terminal error: {:?}",
        visible_failures.errors
    );
}

/// A generic 413 with no size signal stays a terminal client error: it must not
/// compact or retry, because the provider will keep rejecting the same body.
#[test]
#[serial(auto_compact_test_hook)]
fn generic_413_stays_terminal_without_compacting() {
    run_with_runtime_stack(|| async {
        generic_413_stays_terminal_without_compacting_inner().await;
    });
}

async fn generic_413_stays_terminal_without_compacting_inner() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count_for_hook = Arc::clone(&compact_attempt_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                compact_attempt_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::UnexpectedStatusPayloadTooLarge]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(
        compact_attempt_count.load(AtomicOrdering::SeqCst),
        0,
        "a generic 413 must not trigger compaction"
    );
    assert_eq!(
        regular_request_count.load(AtomicOrdering::SeqCst),
        1,
        "a generic 413 must not be retried"
    );
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert_eq!(
        visible_failures.errors.len(),
        1,
        "a generic 413 must surface one terminal error"
    );
    assert!(
        visible_failures.errors[0].contains("413"),
        "unexpected error message: {}",
        visible_failures.errors[0]
    );
}

/// When the compact request itself exceeds the byte limit, the user must still
/// see a terminal error. De-duplicating the compact-layer error must not turn
/// this path into a silent no-op.
#[test]
#[serial(auto_compact_test_hook)]
fn request_body_byte_limit_in_compact_request_surfaces_error() {
    run_with_runtime_stack(|| async {
        request_body_byte_limit_in_compact_request_surfaces_error_inner().await;
    });
}

async fn request_body_byte_limit_in_compact_request_surfaces_error_inner() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    // `run_turn` is invoked directly here, so install the active turn that the
    // normal task lifecycle would create before the terminal marker is set.
    *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    let mut turn_context = Arc::try_unwrap(turn_context)
        .ok()
        .expect("fixture has one strong turn context owner");
    force_auto_compact_trigger(&mut turn_context);
    let turn_context = Arc::new(turn_context);
    let mut raw_session = Arc::try_unwrap(session)
        .ok()
        .expect("fixture has one strong owner");
    raw_session.self_weak.take();
    let _rollout = attach_thread_persistence(&mut raw_session).await;
    let session = Arc::new(raw_session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;
    session
        .state
        .lock()
        .await
        .set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            model_context_window: turn_context.model_context_window(),
        }));

    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::PreTurn)
            {
                Some(Err(ProtocolErr::RequestBodyTooLarge {
                    bytes: 9_000_000,
                    limit: 8_000_000,
                }))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::new(AtomicUsize::new(0)),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    let visible_failures = drain_user_visible_failure_events(&rx);
    assert_eq!(
        visible_failures.errors.len(),
        1,
        "an oversized compact request must surface exactly one terminal error"
    );
    assert!(
        visible_failures.errors[0].contains("byte limit"),
        "unexpected error message: {}",
        visible_failures.errors[0]
    );
    assert!(
        session.current_turn_has_terminal_handoff().await,
        "a terminal compact size failure must mark the turn terminal so it is not restarted"
    );
    let history = session.clone_history().await;
    let texts = user_input_texts(history.raw_items());
    assert!(
        count_text(&texts, "current request") == 1,
        "the prompt that failed before sampling must be recorded exactly once: {texts:?}"
    );
    assert_eq!(
        history
            .raw_items()
            .iter()
            .filter(|item| crate::compact::is_compact_prompt_control_item(
                item,
                turn_context.compact_prompt()
            ))
            .count(),
        0,
        "a failed pre-sampling compact must not leave its prompt control item in history"
    );
    assert!(
        !session.has_pending_input().await,
        "a terminal failure must not requeue the prompt into pending input"
    );
}

/// A user Stop during pre-sampling compaction is a normal abort, not a terminal
/// failure: the prompt must not be recorded and the turn must not be marked
/// terminal.
#[test]
#[serial(auto_compact_test_hook)]
fn pre_sampling_compact_turn_aborted_does_not_record_prompt_or_mark_terminal() {
    run_with_runtime_stack(|| async {
        pre_sampling_compact_turn_aborted_does_not_record_prompt_or_mark_terminal_inner().await;
    });
}

async fn pre_sampling_compact_turn_aborted_does_not_record_prompt_or_mark_terminal_inner() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    let mut turn_context = Arc::try_unwrap(turn_context)
        .ok()
        .expect("fixture has one strong turn context owner");
    force_auto_compact_trigger(&mut turn_context);
    let turn_context = Arc::new(turn_context);
    let mut raw_session = Arc::try_unwrap(session)
        .ok()
        .expect("fixture has one strong owner");
    raw_session.self_weak.take();
    let _rollout = attach_thread_persistence(&mut raw_session).await;
    let session = Arc::new(raw_session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;
    session
        .state
        .lock()
        .await
        .set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 2,
                ..TokenUsage::default()
            },
            model_context_window: turn_context.model_context_window(),
        }));
    let history_before = session.clone_history().await.raw_items().len();

    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::PreTurn)
            {
                Some(Err(ProtocolErr::TurnAborted))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Completed]),
            request_count: Arc::new(AtomicUsize::new(0)),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    let history = session.clone_history().await;
    let texts = user_input_texts(history.raw_items());
    assert_eq!(
        count_text(&texts, "current request"),
        0,
        "an aborted pre-sampling turn must not record the prompt: {texts:?}"
    );
    assert_eq!(
        history.raw_items().len(),
        history_before,
        "an aborted pre-sampling turn must leave history unchanged"
    );
    assert!(
        !session.has_pending_input().await,
        "an aborted pre-sampling turn must not requeue the prompt"
    );
    assert!(
        !session.current_turn_has_terminal_handoff().await,
        "a user abort must not mark the turn terminal"
    );
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_compact_cancellation_does_not_emit_terminal_error() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                Some(Err(ProtocolErr::TurnAborted))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::ContextWindowExceeded]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 1);
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_trims_suffix_when_compact_attempt_overflows() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let regular_request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>> =
        Arc::new(StdMutex::new(Vec::new()));
    let compact_attempt_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count_for_hook = Arc::clone(&compact_attempt_count);
    let staged_prefix_texts: Arc<StdMutex<Vec<Vec<String>>>> = Arc::new(StdMutex::new(Vec::new()));
    let staged_prefix_texts_for_hook = Arc::clone(&staged_prefix_texts);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                let history = session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .clone_history();
                staged_prefix_texts_for_hook
                    .lock()
                    .expect("staged prefix mutex poisoned")
                    .push(
                        user_input_texts(history.raw_items())
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    );
                let attempt =
                    compact_attempt_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                if attempt == 1 {
                    Some(Err(ProtocolErr::ContextWindowExceeded))
                } else {
                    session
                        .state
                        .try_lock()
                        .expect("session state should be available")
                        .replace_history_for_test(
                            vec![test_user_message("compacted prefix")],
                            None,
                        );
                    Some(Ok(true))
                }
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: Some(Arc::clone(&regular_request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(compact_attempt_count.load(AtomicOrdering::SeqCst), 2);
    let staged = staged_prefix_texts
        .lock()
        .expect("staged prefix mutex poisoned");
    assert_eq!(staged.len(), 2);
    assert!(
        !staged[0].contains(&"tail before current".to_string()),
        "first compact attempt should exclude the full retained suffix"
    );
    assert!(
        !staged[1].contains(&"tail before current".to_string()),
        "second compact attempt should keep the suffix tail trimmed"
    );
    assert!(!staged[1].contains(&"current request".to_string()));
    drop(staged);

    let request_inputs = regular_request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    let retry_texts = user_input_texts(&request_inputs[1]);
    assert_eq!(
        count_text(&retry_texts, "tail before current"),
        0,
        "retry should omit the trimmed suffix tail"
    );
    assert_eq!(count_text(&retry_texts, "current request"), 1);
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_trims_suffix_tail_until_compact_succeeds() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("suffix oldest"),
                test_user_message("suffix middle"),
                test_user_message("suffix newest"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let regular_request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>> =
        Arc::new(StdMutex::new(Vec::new()));
    let compact_attempt_count = Arc::new(AtomicUsize::new(0));
    let compact_attempt_count_for_hook = Arc::clone(&compact_attempt_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                let attempt =
                    compact_attempt_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                if attempt < 3 {
                    Some(Err(ProtocolErr::ContextWindowExceeded))
                } else {
                    session
                        .state
                        .try_lock()
                        .expect("session state should be available")
                        .replace_history_for_test(
                            vec![test_user_message("compacted prefix")],
                            None,
                        );
                    Some(Ok(true))
                }
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: Some(Arc::clone(&regular_request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(compact_attempt_count.load(AtomicOrdering::SeqCst), 3);
    let request_inputs = regular_request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    let retry_texts = user_input_texts(&request_inputs[1]);
    assert_eq!(count_text(&retry_texts, "suffix oldest"), 1);
    assert_eq!(count_text(&retry_texts, "suffix middle"), 0);
    assert_eq!(count_text(&retry_texts, "suffix newest"), 0);
    assert_eq!(count_text(&retry_texts, "current request"), 1);
}

#[test]
fn staged_compact_reuses_owning_client_and_streams_canonical_summary() {
    run_with_runtime_stack(|| async {
        if let Err(err) = staged_compact_reuses_owning_client_and_streams_canonical_summary_inner().await {
            panic!("{err:?}");
        }
    });
}

async fn staged_compact_reuses_owning_client_and_streams_canonical_summary_inner() -> anyhow::Result<()> {
    let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |_| {},
    )
    .await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let owning_client_request_count = Arc::new(AtomicUsize::new(0));
    let owning_client_reset_count = Arc::new(AtomicUsize::new(0));
    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ResetTrackingTurnClient {
            inner: ScriptedTurnClient {
                responses: VecDeque::from([
                    ScriptedTurnResponse::ContextWindowExceeded,
                    ScriptedTurnResponse::Events(vec![
                        model_service_api::ModelResponseEvent::ItemAdded {
                            item: ResponseItem::Message {
                                id: Some("msg-commentary".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: String::new(),
                                }],
                                phase: Some(protocol::models::MessagePhase::Commentary),
                            },
                        },
                        model_service_api::ModelResponseEvent::OutputTextDelta {
                            delta: "ignored commentary".to_string(),
                        },
                        model_service_api::ModelResponseEvent::ItemDone {
                            item: ResponseItem::Message {
                                id: Some("msg-commentary".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: "ignored commentary".to_string(),
                                }],
                                phase: Some(protocol::models::MessagePhase::Commentary),
                            },
                        },
                        model_service_api::ModelResponseEvent::ItemAdded {
                            item: ResponseItem::Message {
                                id: Some("msg-compact".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: String::new(),
                                }],
                                phase: None,
                            },
                        },
                        model_service_api::ModelResponseEvent::OutputTextDelta {
                            delta: "real compact ".to_string(),
                        },
                        model_service_api::ModelResponseEvent::OutputTextDelta {
                            delta: "summary".to_string(),
                        },
                        model_service_api::ModelResponseEvent::ItemDone {
                            item: ResponseItem::Message {
                                id: Some("msg-compact".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: "real compact summary".to_string(),
                                }],
                                phase: None,
                            },
                        },
                        model_service_api::ModelResponseEvent::ItemAdded {
                            item: ResponseItem::Message {
                                id: Some("msg-extra".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: String::new(),
                                }],
                                phase: None,
                            },
                        },
                        model_service_api::ModelResponseEvent::OutputTextDelta {
                            delta: "ignored extra summary".to_string(),
                        },
                        model_service_api::ModelResponseEvent::ItemDone {
                            item: ResponseItem::Message {
                                id: Some("msg-extra".to_string()),
                                role: "assistant".to_string(),
                                content: vec![ContentItem::OutputText {
                                    text: "ignored extra summary".to_string(),
                                }],
                                phase: None,
                            },
                        },
                        model_service_api::ModelResponseEvent::Completed {
                            response_id: "resp-compact".to_string(),
                            source_usage: Default::default(),
                            token_usage: None,
                            end_turn: Some(true),
                        },
                    ]),
                    ScriptedTurnResponse::Completed,
                ]),
                request_count: Arc::clone(&owning_client_request_count),
                request_inputs: None,
                request_base_instructions: None,
                response_processed_ids: None,
                provider: Some(turn_context.config.model_provider_id.clone()),
            },
            reset_count: Arc::clone(&owning_client_reset_count),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(owning_client_request_count.load(AtomicOrdering::SeqCst), 3);
    assert_eq!(
        owning_client_reset_count.load(AtomicOrdering::SeqCst),
        0,
        "sampling, staged compact, and continuation must keep the owning websocket session"
    );
    let mut compaction_id = None;
    let mut summary_id = None;
    let mut summary_delta = String::new();
    let mut lifecycle = Vec::new();
    loop {
        let event = timeout(StdDuration::from_secs(5), rx.recv())
            .await
            .expect("timeout waiting for staged compact summary event")
            .expect("event");
        match event.msg {
            EventMsg::ItemStarted(item) => match item.item {
                TurnItem::ContextCompaction(compaction) => {
                    let id = compaction.id;
                    summary_id = Some(format!("{id}:summary"));
                    compaction_id = Some(id);
                    lifecycle.push("marker_started");
                }
                TurnItem::AgentMessage(message)
                    if summary_id.as_deref() == Some(message.id.as_str()) =>
                {
                    lifecycle.push("summary_started");
                }
                _ => {}
            },
            EventMsg::AgentMessageContentDelta(delta)
                if summary_id.as_deref() == Some(delta.item_id.as_str()) =>
            {
                summary_delta.push_str(&delta.delta);
                lifecycle.push("summary_delta");
            }
            EventMsg::ItemCompleted(item) => match item.item {
                TurnItem::AgentMessage(message)
                    if summary_id.as_deref() == Some(message.id.as_str()) =>
                {
                    let text = message
                        .content
                        .iter()
                        .map(|content| match content {
                            protocol::items::AgentMessageContent::Text { text } => text.as_str(),
                        })
                        .collect::<String>();
                    assert_eq!(text, "real compact summary");
                    lifecycle.push("summary_completed");
                }
                TurnItem::ContextCompaction(compaction)
                    if compaction_id.as_deref() == Some(compaction.id.as_str()) =>
                {
                    assert_eq!(compaction.summary.as_deref(), Some("real compact summary"));
                    lifecycle.push("marker_completed");
                    break;
                }
                _ => {}
            },
            _ => {}
        }
    }
    assert_eq!(summary_delta, "real compact summary");
    assert_eq!(
        lifecycle,
        [
            "marker_started",
            "summary_started",
            "summary_delta",
            "summary_delta",
            "summary_completed",
            "marker_completed",
        ]
    );

    let history = session.clone_history().await;
    let history_texts = user_input_texts(history.raw_items());
    assert_eq!(count_text(&history_texts, "current request"), 1);
    assert_eq!(count_text(&history_texts, "tail before current"), 1);
    let assistant_output_texts = history
        .raw_items()
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "assistant" => {
                Some(content.as_slice())
            }
            _ => None,
        })
        .flat_map(|content| content.iter())
        .filter_map(|item| match item {
            ContentItem::OutputText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        count_text(&assistant_output_texts, "real compact summary"),
        1
    );
    assert_eq!(
        count_text(&assistant_output_texts, "ignored extra summary"),
        0
    );

    Ok(())
}

#[tokio::test]
async fn isolated_staged_compact_acknowledges_processed_response_when_enabled() {
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |config| {
            config
                .features
                .enable(Feature::ResponsesWebsocketResponseProcessed)
                .expect("feature should be enableable in tests");
        },
    )
    .await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let response_processed_ids: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: Some(Arc::clone(&response_processed_ids)),
        provider: Some(turn_context.config.model_provider_id.clone()),
    };

    let summary = crate::compact::run_isolated_compact_sampling(
        session.as_ref(),
        turn_context.as_ref(),
        &mut client,
        None,
        vec![test_user_message("prefix before compact")],
        "compact-test:summary",
        &CancellationToken::new(),
    )
    .await
    .expect("isolated compact should succeed");

    assert_eq!(summary, crate::compact::DEFAULT_COMPACTED_MESSAGE);
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 1);
    assert_eq!(
        response_processed_ids
            .lock()
            .expect("response processed ids mutex poisoned")
            .as_slice(),
        &["response-id".to_string()]
    );
}

#[tokio::test]
async fn isolated_compact_sampling_sends_session_base_instructions() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let request_base_instructions: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: Some(Arc::clone(&request_base_instructions)),
        response_processed_ids: None,
        provider: Some(turn_context.config.model_provider_id.clone()),
    };

    let summary = crate::compact::run_isolated_compact_sampling(
        session.as_ref(),
        turn_context.as_ref(),
        &mut client,
        None,
        vec![test_user_message("prefix before compact")],
        "compact-test:summary",
        &CancellationToken::new(),
    )
    .await
    .expect("isolated compact should succeed");

    assert_eq!(summary, crate::compact::DEFAULT_COMPACTED_MESSAGE);
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 1);
    let base_instructions = request_base_instructions
        .lock()
        .expect("request base instructions mutex poisoned");
    assert_eq!(base_instructions.len(), 1);
    assert!(
        base_instructions[0].contains("You are a coding agent running in the Codex CLI"),
        "compact sampling should rebuild prompts from session base instructions, not rely on a start-time injected message"
    );
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_recovery_trims_retained_suffix_after_second_overflow() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;

    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let regular_request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>> =
        Arc::new(StdMutex::new(Vec::new()));
    let compact_request_count = Arc::new(AtomicUsize::new(0));
    let compact_request_count_for_hook = Arc::clone(&compact_request_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                let attempt =
                    compact_request_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                let current_request_present = user_input_texts(
                    session
                        .state
                        .try_lock()
                        .expect("session state should be available")
                        .history
                        .raw_items(),
                )
                .contains(&"current request");
                let mut replacement =
                    vec![test_user_message(&format!("compacted prefix {attempt}"))];
                if current_request_present {
                    replacement.push(test_user_message("current request"));
                }
                session
                    .state
                    .try_lock()
                    .expect("session state should be available")
                    .replace_history_for_test(replacement, None);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "current request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: Some(Arc::clone(&regular_request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 3);
    assert_eq!(
        compact_request_count.load(AtomicOrdering::SeqCst),
        2,
        "second provider overflow should retry compact with a trimmed retained suffix"
    );

    let request_inputs = regular_request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    let first_retry_texts = user_input_texts(&request_inputs[1]);
    assert_eq!(
        count_text(&first_retry_texts, "current request"),
        1,
        "first recovery keeps the latest item for continuation"
    );
    assert_eq!(
        count_text(&first_retry_texts, "tail before current"),
        1,
        "first recovery keeps the retained suffix before retrying"
    );
    let final_retry_texts = user_input_texts(&request_inputs[2]);
    assert_eq!(count_text(&final_retry_texts, "current request"), 1);
    assert_eq!(
        count_text(&final_retry_texts, "tail before current"),
        0,
        "second recovery trims the suffix tail that preceded the current input"
    );
    assert_eq!(
        count_text(&final_retry_texts, "compacted prefix 2"),
        1,
        "second recovery should send the freshly compacted prefix"
    );
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_full_compact_failure_emits_one_controlled_error() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;
    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let compact_request_count = Arc::new(AtomicUsize::new(0));
    let compact_request_count_for_hook = Arc::clone(&compact_request_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                let attempt =
                    compact_request_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                if attempt == 1 {
                    Some(Ok(true))
                } else {
                    Some(Err(ProtocolErr::ContextWindowExceeded))
                }
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "hello".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::ContextWindowExceeded,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    let errors = drain_error_events(&rx);
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].message.as_str(),
        crate::session::turn::AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE
    );
    assert_eq!(regular_request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(compact_request_count.load(AtomicOrdering::SeqCst), 2);
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn provider_context_window_bounded_recovery_failure_emits_controlled_error() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let reference_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    session
        .replace_history_for_test(
            vec![
                test_user_message("prefix before compact"),
                test_user_message("tail before current"),
            ],
            Some(reference_context_item),
        )
        .await;
    let regular_request_count = Arc::new(AtomicUsize::new(0));
    let compact_request_count = Arc::new(AtomicUsize::new(0));
    let compact_request_count_for_hook = Arc::clone(&compact_request_count);
    let target_session_key = auto_compact_hook_session_key(&session);
    let target_turn_id = turn_context.sub_id.clone();
    let _compact_hook_guard = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, turn_context, reason, phase| {
            if !is_auto_compact_hook_target(
                session,
                turn_context,
                target_session_key,
                &target_turn_id,
            ) {
                return None;
            }
            if matches!(reason, CompactionReason::ContextLimit)
                && matches!(phase, CompactionPhase::MidTurn)
            {
                compact_request_count_for_hook.fetch_add(1, AtomicOrdering::SeqCst);
                Some(Ok(true))
            } else {
                Some(Ok(false))
            }
        },
    ));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "hello".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::ContextWindowExceeded,
                ScriptedTurnResponse::ContextWindowExceeded,
            ]),
            request_count: Arc::clone(&regular_request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )
    .await;

    let error = recv_error_event(&rx).await;
    assert_eq!(
        error.message,
        crate::session::turn::AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE
    );
    assert_not_old_context_window_fatal(&error.message);
    assert_eq!(
        regular_request_count.load(AtomicOrdering::SeqCst),
        3,
        "regular turn should stop after exhausting the progressive suffix-trim budget"
    );
    assert_eq!(
        compact_request_count.load(AtomicOrdering::SeqCst),
        2,
        "only available suffix-trim plans should trigger compact recovery attempts"
    );
}

#[tokio::test]
async fn compact_context_window_failure_emits_controlled_error() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;

    crate::compact::send_compact_context_window_error(session.as_ref(), turn_context.as_ref())
        .await;

    let error = recv_error_event(&rx).await;
    assert_eq!(
        error.message,
        crate::compact::COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE
    );
    assert_not_old_context_window_fatal(&error.message);
}

#[tokio::test]
async fn auto_compact_replays_turn_scoped_injections() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let injection = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "turn scoped skill instructions".to_string(),
        }],
        phase: None,
    };

    session
        .replace_history_for_test(Vec::new(), /*reference_context_item*/ None)
        .await;
    crate::session::turn::replay_turn_scoped_injections_after_auto_compact(
        session.as_ref(),
        turn_context.as_ref(),
        std::slice::from_ref(&injection),
    )
    .await;

    assert!(
        user_input_texts(session.clone_history().await.raw_items())
            .contains(&"turn scoped skill instructions")
    );
}

struct ContextWindowExceededTurnClient {
    fail_before_stream: bool,
}

struct RequestLocalFallbackTurnClient {
    request_count: Arc<AtomicUsize>,
    http_request_count: Arc<AtomicUsize>,
    fallback_activations: Arc<AtomicUsize>,
    provider: Option<String>,
    http_fallback_active: bool,
    http_failures_remaining: Arc<AtomicUsize>,
    implicit_fallback_on_first_request: bool,
}

enum ScriptedTurnResponse {
    CancelAfterReasoningHeader(CancellationToken),
    ContextWindowExceeded,
    RequestBodyTooLarge { bytes: usize, limit: usize },
    LocalProxyBodyLimit,
    UnexpectedStatusPayloadTooLarge,
    InvalidModelInput(protocol::error::InvalidModelInputError),
    Completed,
    Events(Vec<model_service_api::ModelResponseEvent>),
    Stream(
        Vec<Result<model_service_api::ModelResponseEvent, model_service_api::ModelRequestError>>,
    ),
}

struct ScriptedTurnClient {
    responses: VecDeque<ScriptedTurnResponse>,
    request_count: Arc<AtomicUsize>,
    request_inputs: Option<Arc<StdMutex<Vec<Vec<ResponseItem>>>>>,
    request_base_instructions: Option<Arc<StdMutex<Vec<String>>>>,
    response_processed_ids: Option<Arc<StdMutex<Vec<String>>>>,
    provider: Option<String>,
}

struct ResetTrackingTurnClient {
    inner: ScriptedTurnClient,
    reset_count: Arc<AtomicUsize>,
}

impl model_service_api::ModelTurnClientApi for ResetTrackingTurnClient {
    fn provider(&self) -> Option<&str> {
        self.inner.provider.as_deref()
    }

    fn replace_prepared_request(
        &mut self,
        prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        self.inner.replace_prepared_request(prepared_request)
    }

    fn begin_request_transport(&mut self) {
        self.inner.begin_request_transport();
    }

    fn fallback_transport_active(&self) -> bool {
        self.inner.fallback_transport_active()
    }

    fn reset_websocket_session(&mut self) {
        self.reset_count.fetch_add(1, AtomicOrdering::SeqCst);
        self.inner.reset_websocket_session();
    }

    fn send_response_processed<'a>(
        &'a self,
        response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        self.inner.send_response_processed(response_id)
    }

    fn prewarm_websocket(
        &mut self,
        request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        self.inner.prewarm_websocket(request)
    }

    fn stream_responses(
        &mut self,
        request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        self.inner.stream_responses(request)
    }

    fn try_switch_fallback_transport(
        &mut self,
        session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        model_info: ModelInfo,
    ) -> bool {
        self.inner
            .try_switch_fallback_transport(session_telemetry, model_info)
    }
}

impl model_service_api::ModelTurnClientApi for ScriptedTurnClient {
    fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }

    fn begin_request_transport(&mut self) {}

    fn fallback_transport_active(&self) -> bool {
        false
    }

    fn reset_websocket_session(&mut self) {}

    fn send_response_processed<'a>(
        &'a self,
        response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        if let Some(response_processed_ids) = &self.response_processed_ids {
            response_processed_ids
                .lock()
                .expect("response processed ids mutex poisoned")
                .push(response_id.to_string());
        }
        Box::pin(async {})
    }

    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }

    fn stream_responses(
        &mut self,
        request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        self.request_count.fetch_add(1, AtomicOrdering::SeqCst);
        if let Some(request_inputs) = &self.request_inputs {
            request_inputs
                .lock()
                .expect("request inputs mutex poisoned")
                .push(request.request.input.clone());
        }
        if let Some(request_base_instructions) = &self.request_base_instructions {
            request_base_instructions
                .lock()
                .expect("request base instructions mutex poisoned")
                .push(request.request.base_instructions.text);
        }
        let response = self
            .responses
            .pop_front()
            .expect("scripted turn response should be available");
        Box::pin(async move {
            match response {
                ScriptedTurnResponse::CancelAfterReasoningHeader(token) => {
                    let stream = futures::stream::iter(vec![Ok(
                        model_service_api::ModelResponseEvent::ServerReasoningIncluded { included: true },
                    )]).chain(futures::stream::once(async move {
                        token.cancel();
                        Err(model_service_api::ModelRequestError::from_codex_err(ProtocolErr::TurnAborted))
                    }));
                    Ok(Box::pin(stream) as model_service_api::ModelResponseStream)
                }
                ScriptedTurnResponse::ContextWindowExceeded => {
                    Err(model_service_api::ModelRequestError::context_window_exceeded())
                }
                ScriptedTurnResponse::RequestBodyTooLarge { bytes, limit } => {
                    Err(model_service_api::ModelRequestError::from_codex_err(
                        ProtocolErr::RequestBodyTooLarge { bytes, limit },
                    ))
                }
                ScriptedTurnResponse::LocalProxyBodyLimit => {
                    Err(model_service_api::ModelRequestError::from_codex_err(
                        ProtocolErr::LocalProxyBodyLimit(protocol::error::UnexpectedResponseError {
                            status: http::StatusCode::PAYLOAD_TOO_LARGE,
                            body: "Failed to buffer the request body: length limit exceeded"
                                .to_string(),
                            url: Some("http://127.0.0.1:8766/v1/responses".to_string()),
                            cf_ray: None,
                            request_id: None,
                            identity_authorization_error: None,
                            identity_error_code: None,
                        }),
                    ))
                }
                ScriptedTurnResponse::UnexpectedStatusPayloadTooLarge => {
                    Err(model_service_api::ModelRequestError::from_codex_err(
                        ProtocolErr::UnexpectedStatus(protocol::error::UnexpectedResponseError {
                            status: http::StatusCode::PAYLOAD_TOO_LARGE,
                            body: "Payload Too Large".to_string(),
                            url: None,
                            cf_ray: None,
                            request_id: None,
                            identity_authorization_error: None,
                            identity_error_code: None,
                        }),
                    ))
                }
                ScriptedTurnResponse::InvalidModelInput(error) => {
                    Err(model_service_api::ModelRequestError::from_codex_err(
                        ProtocolErr::InvalidModelInput(error),
                    ))
                }
                ScriptedTurnResponse::Completed => Ok(Box::pin(futures::stream::iter(vec![Ok(
                    model_service_api::ModelResponseEvent::Completed {
                        response_id: "response-id".to_string(),
                        source_usage: Default::default(),
                        token_usage: None,
                        end_turn: Some(true),
                    },
                )]))
                    as model_service_api::ModelResponseStream),
                ScriptedTurnResponse::Events(events) => {
                    Ok(Box::pin(futures::stream::iter(events.into_iter().map(Ok)))
                        as model_service_api::ModelResponseStream)
                }
                ScriptedTurnResponse::Stream(events) => Ok(Box::pin(futures::stream::iter(events))
                    as model_service_api::ModelResponseStream),
            }
        })
    }

    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: ModelInfo,
    ) -> bool {
        false
    }
}

impl model_service_api::ModelTurnClientApi for ContextWindowExceededTurnClient {
    fn provider(&self) -> Option<&str> {
        None
    }

    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }

    fn begin_request_transport(&mut self) {}

    fn fallback_transport_active(&self) -> bool {
        false
    }

    fn reset_websocket_session(&mut self) {}

    fn send_response_processed<'a>(
        &'a self,
        _response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        Box::pin(async {})
    }

    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }

    fn stream_responses(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        let fail_before_stream = self.fail_before_stream;
        Box::pin(async move {
            if fail_before_stream {
                return Err(model_service_api::ModelRequestError::context_window_exceeded());
            }
            Ok(Box::pin(futures::stream::iter(vec![Err(
                model_service_api::ModelRequestError::context_window_exceeded(),
            )])) as model_service_api::ModelResponseStream)
        })
    }

    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: ModelInfo,
    ) -> bool {
        false
    }
}

impl model_service_api::ModelTurnClientApi for RequestLocalFallbackTurnClient {
    fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }

    fn begin_request_transport(&mut self) {
        self.http_fallback_active = false;
    }

    fn fallback_transport_active(&self) -> bool {
        self.http_fallback_active
    }

    fn reset_websocket_session(&mut self) {}

    fn send_response_processed<'a>(
        &'a self,
        _response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        Box::pin(async {})
    }

    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }

    fn stream_responses(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        self.request_count.fetch_add(1, AtomicOrdering::SeqCst);
        if self.implicit_fallback_on_first_request && !self.http_fallback_active {
            self.http_fallback_active = true;
        }
        let http_fallback_active = self.http_fallback_active;
        let http_failures_remaining = Arc::clone(&self.http_failures_remaining);
        let http_request_count = Arc::clone(&self.http_request_count);
        Box::pin(async move {
            if !http_fallback_active {
                return Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected",
                ));
            }
            http_request_count.fetch_add(1, AtomicOrdering::SeqCst);
            if take_remaining(&http_failures_remaining) {
                return Err(model_service_api::ModelRequestError::new(
                    "http disconnected",
                ));
            }
            Ok(Box::pin(futures::stream::iter(vec![Ok(
                model_service_api::ModelResponseEvent::Completed {
                    response_id: "response-id".to_string(),
                    source_usage: Default::default(),
                    token_usage: None,
                    end_turn: Some(true),
                },
            )])) as model_service_api::ModelResponseStream)
        })
    }

    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: ModelInfo,
    ) -> bool {
        if self.http_fallback_active {
            return false;
        }
        self.http_fallback_active = true;
        self.fallback_activations
            .fetch_add(1, AtomicOrdering::SeqCst);
        true
    }
}

#[tokio::test]
async fn sampling_request_preserves_context_window_error_from_stream_start() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let turn_diff_tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let mut client = ContextWindowExceededTurnClient {
        fail_before_stream: true,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker,
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(matches!(result, Err(ProtocolErr::ContextWindowExceeded)));
}

#[tokio::test(start_paused = true)]
async fn sampling_request_retries_websocket_once_then_uses_http() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = RequestLocalFallbackTurnClient {
        request_count: Arc::clone(&request_count),
        http_request_count: Arc::clone(&http_request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        provider: None,
        // Simulate a prior request that used HTTP; this request must reset to its own WS phase.
        http_fallback_active: true,
        http_failures_remaining: Arc::new(AtomicUsize::new(0)),
        implicit_fallback_on_first_request: false,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 3);
    assert_eq!(http_request_count.load(AtomicOrdering::SeqCst), 1);
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 1);
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
}

#[tokio::test(start_paused = true)]
async fn sampling_request_keeps_retrying_http_until_success() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = RequestLocalFallbackTurnClient {
        request_count: Arc::clone(&request_count),
        http_request_count: Arc::clone(&http_request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        provider: None,
        http_fallback_active: false,
        http_failures_remaining: Arc::new(AtomicUsize::new(2)),
        implicit_fallback_on_first_request: false,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 5);
    assert_eq!(http_request_count.load(AtomicOrdering::SeqCst), 3);
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 1);
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
}

#[tokio::test(start_paused = true)]
async fn turn_does_not_emit_terminal_error_for_retryable_http_disconnects() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "test transport recovery".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(RequestLocalFallbackTurnClient {
            request_count: Arc::clone(&request_count),
            http_request_count: Arc::clone(&http_request_count),
            fallback_activations: Arc::clone(&fallback_activations),
            provider: Some(turn_context.config.model_provider_id.clone()),
            http_fallback_active: false,
            http_failures_remaining: Arc::new(AtomicUsize::new(2)),
            implicit_fallback_on_first_request: false,
        })),
        CancellationToken::new(),
    )
    .await;

    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 5);
    assert_eq!(http_request_count.load(AtomicOrdering::SeqCst), 3);
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 1);
}

/// Input queued while a turn is waiting to retry must be admitted into the same
/// turn as soon as the retry succeeds, instead of staying parked in the idle
/// next-turn queue until the turn ends.
struct RetryBackoffOverrideGuard;

impl RetryBackoffOverrideGuard {
    fn set_ms(ms: u64) -> Self {
        crate::session::turn::TEST_RETRY_BACKOFF_OVERRIDE_MS
            .store(ms, AtomicOrdering::SeqCst);
        Self
    }
}

impl Drop for RetryBackoffOverrideGuard {
    fn drop(&mut self) {
        crate::session::turn::TEST_RETRY_BACKOFF_OVERRIDE_MS
            .store(0, AtomicOrdering::SeqCst);
    }
}

#[tokio::test]
#[serial(retry_backoff_override)]
async fn queued_input_is_admitted_into_the_turn_after_retry_recovers() {
    // A real retry sleep would otherwise park for the 30s production backoff.
    // Bound both the wait (override) and the whole test (timeout) so a
    // regression fails fast instead of hanging CI.
    let _guard = RetryBackoffOverrideGuard::set_ms(1);
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    // `run_turn` is invoked directly, so install the active turn the normal task
    // lifecycle would create. This also lets `queue_user_input_for_next_turn`
    // park input in the idle queue instead of admitting a brand new turn.
    *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    let request_inputs = Arc::new(StdMutex::new(Vec::new()));
    let request_count = Arc::new(AtomicUsize::new(0));
    let queued_once = Arc::new(AtomicBool::new(false));

    struct QueueDuringRetryClient {
        session: Arc<crate::session::session::Session>,
        responses: VecDeque<ScriptedTurnResponse>,
        request_count: Arc<AtomicUsize>,
        request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>>,
        queued_once: Arc<AtomicBool>,
        provider: String,
    }

    impl model_service_api::ModelTurnClientApi for QueueDuringRetryClient {
        fn provider(&self) -> Option<&str> {
            Some(self.provider.as_str())
        }
        fn replace_prepared_request(
            &mut self,
            _prepared_request: model_service_api::PreparedModelProviderRequest,
        ) -> bool {
            true
        }
        fn begin_request_transport(&mut self) {}
        fn fallback_transport_active(&self) -> bool {
            false
        }
        fn reset_websocket_session(&mut self) {}
        fn send_response_processed<'a>(
            &'a self,
            _response_id: &'a str,
        ) -> model_service_api::ModelFuture<'a, ()> {
            Box::pin(async {})
        }
        fn prewarm_websocket(
            &mut self,
            _request: model_service_api::TurnModelRequest,
        ) -> model_service_api::ModelFuture<
            '_,
            Result<(), model_service_api::ModelRequestError>,
        > {
            Box::pin(async { Ok(()) })
        }
        fn stream_responses(
            &mut self,
            request: model_service_api::TurnModelRequest,
        ) -> model_service_api::ModelFuture<
            '_,
            Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
        > {
            self.request_count.fetch_add(1, AtomicOrdering::SeqCst);
            self.request_inputs
                .lock()
                .expect("request inputs mutex poisoned")
                .push(request.request.input.clone());
            let session = Arc::clone(&self.session);
            let queued_once = Arc::clone(&self.queued_once);
            let response = self
                .responses
                .pop_front()
                .expect("scripted turn response should be available");
            Box::pin(async move {
                if !queued_once.swap(true, AtomicOrdering::SeqCst) {
                    session
                        .queue_user_input_for_next_turn(
                            vec![UserInput::Text {
                                text: "queued during retry".to_string(),
                                text_elements: Vec::new(),
                            }],
                            None,
                        )
                        .await
                        .expect("queue user input during retry");
                }
                match response {
                    ScriptedTurnResponse::Completed => Ok(Box::pin(futures::stream::iter(vec![
                        Ok(model_service_api::ModelResponseEvent::Completed {
                            response_id: "response-id".to_string(),
                            source_usage: Default::default(),
                            token_usage: None,
                            end_turn: Some(true),
                        }),
                    ]))
                        as model_service_api::ModelResponseStream),
                    ScriptedTurnResponse::Stream(events) => Ok(Box::pin(
                        futures::stream::iter(events),
                    )
                        as model_service_api::ModelResponseStream),
                    _ => unreachable!("unsupported scripted response"),
                }
            })
        }
        fn try_switch_fallback_transport(
            &mut self,
            _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
            _model_info: ModelInfo,
        ) -> bool {
            false
        }
    }

    let client = QueueDuringRetryClient {
        session: Arc::clone(&session),
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![Err(
                model_service_api::ModelRequestError::new("stream disconnected"),
            )]),
            ScriptedTurnResponse::Completed,
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: Arc::clone(&request_inputs),
        queued_once: Arc::clone(&queued_once),
        provider: turn_context.config.model_provider_id.clone(),
    };

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        crate::session::turn::run_turn(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            Arc::clone(&turn_context.extension_data),
            vec![UserInput::Text {
                text: "initial request".to_string(),
                text_elements: Vec::new(),
            }],
            /*allow_empty_input_without_pending*/ false,
            Some(Box::new(client)),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("retry-recovery turn must finish under the test timeout");

    let requests = request_inputs.lock().expect("request inputs mutex poisoned");
    assert_eq!(
        requests.len(),
        3,
        "retry recovery must sample again for the queued input in this turn"
    );
    let admitted_texts = user_input_texts(&requests[2]);
    assert_eq!(
        count_text(&admitted_texts, "queued during retry"),
        1,
        "the follow-up sampling request must carry the queued input"
    );
    drop(requests);
    assert!(
        session.queued_user_input_summaries().await.is_empty(),
        "admitted input must leave the idle next-turn queue"
    );
    *session.active_turn.lock().await = None;
}

/// Drives a real turn whose first sampling request fails once and then
/// recovers, queueing next-turn input from inside the client at the point the
/// test wants it enqueued. Used by the retry-admission matrix below.
struct QueueAtRequestClient {
    session: Arc<crate::session::session::Session>,
    responses: VecDeque<ScriptedTurnResponse>,
    request_count: Arc<AtomicUsize>,
    request_inputs: Arc<StdMutex<Vec<Vec<ResponseItem>>>>,
    queue_at_request: usize,
    queued_text: &'static str,
    queued_once: Arc<AtomicBool>,
    provider: String,
}

impl model_service_api::ModelTurnClientApi for QueueAtRequestClient {
    fn provider(&self) -> Option<&str> {
        Some(self.provider.as_str())
    }
    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }
    fn begin_request_transport(&mut self) {}
    fn fallback_transport_active(&self) -> bool {
        false
    }
    fn reset_websocket_session(&mut self) {}
    fn send_response_processed<'a>(
        &'a self,
        _response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        Box::pin(async {})
    }
    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }
    fn stream_responses(
        &mut self,
        request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        let request_index = self.request_count.fetch_add(1, AtomicOrdering::SeqCst) + 1;
        self.request_inputs
            .lock()
            .expect("request inputs mutex poisoned")
            .push(request.request.input.clone());
        let session = Arc::clone(&self.session);
        let queued_once = Arc::clone(&self.queued_once);
        let queue_now = request_index == self.queue_at_request;
        let queued_text = self.queued_text;
        let response = self
            .responses
            .pop_front()
            .expect("scripted turn response should be available");
        Box::pin(async move {
            if queue_now && !queued_once.swap(true, AtomicOrdering::SeqCst) {
                session
                    .queue_user_input_for_next_turn(
                        vec![UserInput::Text {
                            text: queued_text.to_string(),
                            text_elements: Vec::new(),
                        }],
                        None,
                    )
                    .await
                    .expect("queue user input for next turn");
            }
            match response {
                ScriptedTurnResponse::Completed => Ok(Box::pin(futures::stream::iter(vec![Ok(
                    model_service_api::ModelResponseEvent::Completed {
                        response_id: format!("response-{request_index}"),
                        source_usage: Default::default(),
                        token_usage: None,
                        end_turn: Some(true),
                    },
                )]))
                    as model_service_api::ModelResponseStream),
                ScriptedTurnResponse::Events(events) => {
                    Ok(Box::pin(futures::stream::iter(events.into_iter().map(Ok)))
                        as model_service_api::ModelResponseStream)
                }
                ScriptedTurnResponse::Stream(events) => Ok(Box::pin(futures::stream::iter(events))
                    as model_service_api::ModelResponseStream),
                _ => unreachable!("unsupported scripted response"),
            }
        })
    }
    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: ModelInfo,
    ) -> bool {
        false
    }
}

/// Retry recovered, then the turn keeps working: the queued item must be
/// admitted into the *same* turn and consumed by the next sampling request.
#[tokio::test]
#[serial(retry_backoff_override)]
async fn queued_input_after_retry_recovery_is_admitted_into_the_running_turn() {
    let _guard = RetryBackoffOverrideGuard::set_ms(1);
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    let request_inputs = Arc::new(StdMutex::new(Vec::new()));
    let request_count = Arc::new(AtomicUsize::new(0));

    // Request 1 fails once; request 2 recovers and asks for a follow-up (a
    // tool-call continuation is the realistic trigger, here signalled with
    // `end_turn: false`); the item is queued while request 3 streams, i.e.
    // strictly *after* the retry already recovered, and request 3 itself ends
    // its turn. Only admitting the queue at request 3's sampling boundary makes
    // request 4 exist at all, so the request count alone separates the fixed
    // behavior from the old one (which left the item parked until the turn
    // ended).
    let client = QueueAtRequestClient {
        session: Arc::clone(&session),
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![Err(model_service_api::ModelRequestError::new(
                "stream disconnected",
            ))]),
            ScriptedTurnResponse::Events(vec![model_service_api::ModelResponseEvent::Completed {
                response_id: "recovered".to_string(),
                source_usage: Default::default(),
                token_usage: None,
                end_turn: Some(false),
            }]),
            ScriptedTurnResponse::Completed,
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: Arc::clone(&request_inputs),
        queue_at_request: 3,
        queued_text: "queued after retry recovered",
        queued_once: Arc::new(AtomicBool::new(false)),
        provider: turn_context.config.model_provider_id.clone(),
    };

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        crate::session::turn::run_turn(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            Arc::clone(&turn_context.extension_data),
            vec![UserInput::Text {
                text: "initial request".to_string(),
                text_elements: Vec::new(),
            }],
            /*allow_empty_input_without_pending*/ false,
            Some(Box::new(client)),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("retry-recovery turn must finish under the test timeout");

    let requests = request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    assert_eq!(
        requests.len(),
        4,
        "the turn must issue its normal follow-up requests"
    );
    assert_eq!(
        count_text(
            &user_input_texts(&requests[3]),
            "queued after retry recovered"
        ),
        1,
        "the sampling request after admission must carry the input queued after recovery"
    );
    drop(requests);
    assert!(
        session.queued_user_input_summaries().await.is_empty(),
        "admitted input must leave the idle next-turn queue"
    );
    *session.active_turn.lock().await = None;
}

/// Ordinary turns must not pay for this: with no queued input the request
/// count is unchanged and nothing is admitted.
#[tokio::test(start_paused = true)]
async fn ordinary_turn_without_queued_input_keeps_its_request_count() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    let request_count = Arc::new(AtomicUsize::new(0));
    let client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: Some(turn_context.config.model_provider_id.clone()),
    };

    crate::session::turn::run_turn(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text {
            text: "plain request".to_string(),
            text_elements: Vec::new(),
        }],
        /*allow_empty_input_without_pending*/ false,
        Some(Box::new(client)),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(
        request_count.load(AtomicOrdering::SeqCst),
        1,
        "a turn with no queued input must issue exactly one sampling request"
    );
    assert!(
        session.queued_user_input_summaries().await.is_empty(),
        "an empty queue must not be reported as pending"
    );
    *session.active_turn.lock().await = None;
}

/// Retry recovered and the model answered with a final message: the queued item
/// must not be injected into the turn that just ended. It stays parked, and the
/// follow-up turn that completion starts consumes it.
#[tokio::test]
#[serial(retry_backoff_override)]
async fn queued_input_after_retry_final_answer_is_consumed_by_the_follow_up_turn() {
    let _guard = RetryBackoffOverrideGuard::set_ms(1);
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    // Register the turn as a live active task so `defer_async_input_to_next_turn`
    // reaches its `TurnState`; the body below drives it directly.
    register_active_turn_for_test(&session, &turn_context).await;
    let request_inputs = Arc::new(StdMutex::new(Vec::new()));
    let request_count = Arc::new(AtomicUsize::new(0));

    let final_answer = |id: &str, text: &str| ResponseItem::Message {
        id: Some(id.to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    };
    // Request 1 fails once; request 2 recovers, the item is queued while it
    // streams, and the model answers with a final message, which defers async
    // input to the next turn.
    let client = QueueAtRequestClient {
        session: Arc::clone(&session),
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![Err(model_service_api::ModelRequestError::new(
                "stream disconnected",
            ))]),
            ScriptedTurnResponse::Events(vec![
                model_service_api::ModelResponseEvent::ItemAdded {
                    item: final_answer("final", ""),
                },
                model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "final answer".to_string(),
                },
                model_service_api::ModelResponseEvent::ItemDone {
                    item: final_answer("final", "final answer"),
                },
                model_service_api::ModelResponseEvent::Completed {
                    response_id: "recovered".to_string(),
                    source_usage: Default::default(),
                    token_usage: None,
                    end_turn: Some(true),
                },
            ]),
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: Arc::clone(&request_inputs),
        queue_at_request: 2,
        queued_text: "queued before final answer",
        queued_once: Arc::new(AtomicBool::new(false)),
        provider: turn_context.config.model_provider_id.clone(),
    };

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        crate::session::turn::run_turn(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            Arc::clone(&turn_context.extension_data),
            vec![UserInput::Text {
                text: "initial request".to_string(),
                text_elements: Vec::new(),
            }],
            /*allow_empty_input_without_pending*/ false,
            Some(Box::new(client)),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("retry-recovery turn must finish under the test timeout");

    assert_eq!(
        request_count.load(AtomicOrdering::SeqCst),
        2,
        "a turn that produced its final answer must not issue another request for queued input"
    );
    let requests = request_inputs
        .lock()
        .expect("request inputs mutex poisoned");
    assert_eq!(
        count_text(
            &user_input_texts(&requests[1]),
            "queued before final answer"
        ),
        0,
        "the finished turn must not carry input queued for the next turn"
    );
    drop(requests);
    assert_eq!(
        session.queued_user_input_summaries().await.len(),
        1,
        "the queued input must remain parked for the follow-up turn"
    );

    // Completing the turn must hand the parked item to a follow-up turn, which
    // drains it at its own start.
    session
        .on_task_finished(Arc::clone(&turn_context), /*last_agent_message*/ None)
        .await;
    timeout(Duration::from_secs(5), async {
        loop {
            if session.queued_user_input_summaries().await.is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the follow-up turn must consume the queued item");
    session.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test(start_paused = true)]
async fn hidden_http_fallback_failure_retries_http_until_success() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = RequestLocalFallbackTurnClient {
        request_count: Arc::clone(&request_count),
        http_request_count: Arc::clone(&http_request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        provider: None,
        http_fallback_active: false,
        http_failures_remaining: Arc::new(AtomicUsize::new(1)),
        implicit_fallback_on_first_request: true,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(http_request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 0);
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
}

// Shares the retry-backoff override serial key with the retry-recovery test so
// that test's global override can never shrink this test's 30s backoff window.
#[tokio::test]
#[serial(retry_backoff_override)]
async fn sampling_request_cancellation_interrupts_http_retry_backoff() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = RequestLocalFallbackTurnClient {
        request_count: Arc::clone(&request_count),
        http_request_count: Arc::clone(&http_request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        provider: None,
        http_fallback_active: false,
        http_failures_remaining: Arc::new(AtomicUsize::new(usize::MAX)),
        implicit_fallback_on_first_request: false,
    };
    let cancellation_token = CancellationToken::new();
    let cancellation_for_request = cancellation_token.clone();
    let cancellation_for_observer = cancellation_token.clone();
    let turn_diff_tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));

    let request =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker,
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: cancellation_for_request,
            assistant_message_display_id: None,
        });
    // Retry backoff now starts at the unified 30s base delay, so the test must
    // cancel as soon as the first failure parks in backoff rather than waiting
    // for several retries to elapse in real time. The contract under test is
    // that cancellation interrupts that wait.
    let cancel_during_backoff = async {
        loop {
            if request_count.load(AtomicOrdering::SeqCst) > 0 {
                cancellation_for_observer.cancel();
                break;
            }
            tokio::task::yield_now().await;
        }
    };

    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(request, cancel_during_backoff)
    })
    .await
    .expect("cancellation should interrupt retry backoff");

    assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
    // The first websocket failure parks before any HTTP fallback, so cancellation
    // lands while request_count == 1 and no HTTP request has been issued.
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 1);
    assert_eq!(http_request_count.load(AtomicOrdering::SeqCst), 0);
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 0);
    let visible_failures = drain_user_visible_failure_events(&rx);
    assert!(visible_failures.errors.is_empty());
    assert!(visible_failures.warnings.is_empty());
    assert!(visible_failures.stream_errors.is_empty());
}

#[tokio::test]
async fn sampling_request_preserves_context_window_error_from_stream_event() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let turn_diff_tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    let mut client = ContextWindowExceededTurnClient {
        fail_before_stream: false,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker,
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(matches!(result, Err(ProtocolErr::ContextWindowExceeded)));
}

#[tokio::test]
async fn explicit_unsupported_hosted_web_search_fails_before_any_model_request() {
    for mode in [WebSearchMode::Live, WebSearchMode::Cached] {
        let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
            AuthMethod::create_dummy_chatgpt_auth_for_testing(),
            Vec::new(),
            |config| {
                config
                    .web_search_mode
                    .set(mode)
                    .expect("test config should allow the requested web search mode");
                config.web_search_mode_explicitly_configured = true;
            },
        )
        .await;
        let request_count = Arc::new(AtomicUsize::new(0));
        let client = ScriptedTurnClient {
            responses: VecDeque::new(),
            request_count: Arc::clone(&request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: None,
        };

        crate::session::turn::run_turn(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            Arc::clone(&turn_context.extension_data),
            vec![UserInput::Text {
                text: "search the web".to_string(),
                text_elements: Vec::new(),
            }],
            /*allow_empty_input_without_pending*/ false,
            Some(Box::new(client)),
            CancellationToken::new(),
        )
        .await;

        let error = recv_error_event(&rx).await;
        assert!(error.message.contains("hosted web_search"));
        assert!(
            error.message.contains(&mode.to_string()),
            "the local error should identify the rejected mode"
        );
        assert_eq!(error.codex_error_info, Some(ErrorInfo::BadRequest));
        assert_eq!(
            request_count.load(AtomicOrdering::SeqCst),
            0,
            "unsupported hosted tool requests must fail before transport"
        );
    }
}

#[tokio::test]
async fn unsupported_hosted_web_search_records_prompt_and_marks_turn_terminal() {
    for mode in [WebSearchMode::Live, WebSearchMode::Cached] {
        let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
            AuthMethod::create_dummy_chatgpt_auth_for_testing(),
            Vec::new(),
            |config| {
                config
                    .web_search_mode
                    .set(mode)
                    .expect("test config should allow the requested web search mode");
                config.web_search_mode_explicitly_configured = true;
            },
        )
        .await;
        *session.active_turn.lock().await = Some(crate::state::ActiveTurn::default());

        let result = crate::session::turn::run_turn(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            Arc::clone(&turn_context.extension_data),
            vec![UserInput::Text {
                text: "search the web".to_string(),
                text_elements: Vec::new(),
            }],
            /*allow_empty_input_without_pending*/ false,
            None,
            CancellationToken::new(),
        )
        .await;

        assert!(result.is_none());
        let error = recv_error_event(&rx).await;
        assert!(error.message.contains("hosted web_search"));
        assert!(
            session.current_turn_has_terminal_handoff().await,
            "a terminal pre-input failure must stop RegularTask from re-running the same input"
        );
        let history = session.clone_history().await;
        let texts = user_input_texts(history.raw_items());
        assert_eq!(
            count_text(&texts, "search the web"),
            1,
            "the prompt that failed before sampling must be recorded exactly once: {texts:?}"
        );
        assert!(
            !session.has_pending_input().await,
            "a terminal failure must not requeue the prompt into pending input"
        );
    }
}

#[tokio::test]
async fn startup_prewarm_rejects_explicit_unsupported_hosted_web_search_before_transport() {
    for mode in [WebSearchMode::Live, WebSearchMode::Cached] {
        let (session, _turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
            AuthMethod::create_dummy_chatgpt_auth_for_testing(),
            Vec::new(),
            |config| {
                config
                    .web_search_mode
                    .set(mode)
                    .expect("test config should allow the requested web search mode");
                config.web_search_mode_explicitly_configured = true;
            },
        )
        .await;

        let result = crate::session_startup_prewarm::schedule_startup_prewarm_inner(
            session,
            "base instructions".to_string(),
        )
        .await;

        assert!(
            matches!(
                result,
                Err(ProtocolErr::UnsupportedOperation(message))
                    if message.contains("hosted web_search")
                        && message.contains(&mode.to_string())
            ),
            "startup prewarm must stop at the shared local capability gate"
        );
    }
}

#[test]
fn final_wire_tools_follow_hosted_web_search_provider_capability() {
    run_with_runtime_stack(|| async {
        if let Err(err) =
            final_wire_tools_follow_hosted_web_search_provider_capability_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn final_wire_tools_follow_hosted_web_search_provider_capability_inner() -> anyhow::Result<()>
{
    let rustponses_server = start_mock_server().await;
    let rustponses_response = mount_sse_once(
        &rustponses_server,
        sse(vec![
            ev_response_created("resp-rustponses-tools"),
            ev_assistant_message("msg-rustponses-tools", "ok"),
            ev_completed("resp-rustponses-tools"),
        ]),
    )
    .await;
    let rustponses_test = test_codex()
        .with_auth(AuthMethod::create_dummy_chatgpt_auth_for_testing())
        .with_config(|config| {
            config.model_provider.supports_websockets = false;
            config
                .web_search_mode
                .set(WebSearchMode::Live)
                .expect("test config should allow live web search");
        })
        .build(&rustponses_server)
        .await?;

    rustponses_test.submit_turn("continue").await?;

    let rustponses_tools = rustponses_response.single_request().body_json()["tools"]
        .as_array()
        .cloned()
        .expect("request tools should be an array");
    assert!(
        rustponses_tools
            .iter()
            .all(|tool| tool["type"] != "web_search"),
        "rustponsesapi request must not contain hosted web_search"
    );
    assert!(
        rustponses_tools
            .iter()
            .any(|tool| tool["type"] == "function" || tool["type"] == "custom"),
        "ordinary model tools must remain available"
    );

    let api_server = start_mock_server().await;
    let api_response = mount_sse_once(
        &api_server,
        sse(vec![
            ev_response_created("resp-api-tools"),
            ev_assistant_message("msg-api-tools", "ok"),
            ev_completed("resp-api-tools"),
        ]),
    )
    .await;
    let api_test = test_codex()
        .with_auth(AuthMethod::from_api_key("test-api-key"))
        .with_config(|config| {
            config.model_provider.supports_websockets = false;
            config
                .web_search_mode
                .set(WebSearchMode::Live)
                .expect("test config should allow live web search");
        })
        .build(&api_server)
        .await?;

    api_test.submit_turn("continue").await?;

    let api_tools = api_response.single_request().body_json()["tools"]
        .as_array()
        .cloned()
        .expect("request tools should be an array");
    assert!(
        api_tools.iter().any(|tool| tool["type"] == "web_search"),
        "supported API provider request must retain hosted web_search"
    );

    Ok(())
}

#[tokio::test(start_paused = true)]
async fn sampling_request_retracts_and_retries_when_no_item_reached_done() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![
                Ok(model_service_api::ModelResponseEvent::ServerReasoningIncluded { included: true }),
                Ok(model_service_api::ModelResponseEvent::ItemAdded {
                    item: ResponseItem::Message {
                        id: Some("partial-message".to_string()),
                        role: "assistant".to_string(),
                        content: vec![ContentItem::OutputText {
                            text: String::new(),
                        }],
                        phase: None,
                    },
                }),
                Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "discard me".to_string(),
                }),
                Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected: SECRET_PROVIDER_BODY",
                )),
            ]),
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(result.is_ok(), "{result:?}");
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    let mut saw_retract = false;
    assert!(!session.state.lock().await.server_reasoning_included());
    while let Ok(event) = rx.try_recv() {
        saw_retract |= matches!(
            event.msg,
            EventMsg::ItemRetracted(protocol::protocol::ItemRetractedEvent { item_ids, .. })
                if item_ids.len() == 1
                    && item_ids[0].starts_with("partial-message-attempt-")
        );
    }
    assert!(saw_retract);
    assert!(
        !format!("{:?}", session.clone_history().await.raw_items()).contains("discard me"),
        "discarded preview must not enter model history"
    );
    assert!(
        !format!("{:?}", session.live_display_snapshot().await.items).contains("discard me"),
        "discarded preview must be removed from the authoritative live display snapshot"
    );
}

#[tokio::test(start_paused = true)]
async fn ephemeral_sampling_request_retracts_provisional_items_without_persistence() {
    let (session, turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |config| {
            config.ephemeral = true;
        },
    )
    .await;
    assert!(
        session.live_thread().is_none() && turn_context.config.ephemeral,
        "this test must exercise an ephemeral/no-store session"
    );
    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![
                Ok(model_service_api::ModelResponseEvent::ItemAdded {
                    item: ResponseItem::Message {
                        id: Some("ephemeral-partial".to_string()),
                        role: "assistant".to_string(),
                        content: vec![ContentItem::OutputText {
                            text: String::new(),
                        }],
                        phase: None,
                    },
                }),
                Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "discard me".to_string(),
                }),
                Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected",
                )),
            ]),
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(
        result.is_ok(),
        "an ephemeral session must retract provisional items live and recover: {result:?}"
    );
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    let mut saw_retract = false;
    while let Ok(event) = rx.try_recv() {
        saw_retract |= matches!(
            event.msg,
            EventMsg::ItemRetracted(protocol::protocol::ItemRetractedEvent { item_ids, .. })
                if item_ids.len() == 1
                    && item_ids[0].starts_with("ephemeral-partial-attempt-")
        );
    }
    assert!(saw_retract, "ephemeral retraction must still be delivered live");
    assert!(
        !format!("{:?}", session.live_display_snapshot().await.items).contains("discard me"),
        "discarded preview must be removed from the ephemeral live display snapshot"
    );
}

#[tokio::test(start_paused = true)]
async fn sampling_request_rejects_response_completed_with_an_unfinished_item() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    // Seed the initial context so dispatch persists the prepared-context tool
    // audit through the normal path rather than the no-identity skip.
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let reset_count = Arc::new(AtomicUsize::new(0));
    let unfinished = ResponseItem::Message {
        id: Some("unfinished-message".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: String::new(),
        }],
        phase: None,
    };
    let mut client = ResetTrackingTurnClient {
        inner: ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::Events(vec![
                    model_service_api::ModelResponseEvent::ItemAdded { item: unfinished },
                    model_service_api::ModelResponseEvent::OutputTextDelta {
                        delta: "discard me".to_string(),
                    },
                    model_service_api::ModelResponseEvent::Completed {
                        response_id: "invalid-completed-response".to_string(),
                        source_usage: Default::default(),
                        token_usage: None,
                        end_turn: Some(true),
                    },
                ]),
                ScriptedTurnResponse::Completed,
            ]),
            request_count: Arc::clone(&request_count),
            request_inputs: None,
            request_base_instructions: None,
            response_processed_ids: None,
            provider: None,
        },
        reset_count: Arc::clone(&reset_count),
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(reset_count.load(AtomicOrdering::SeqCst), 1);
    let mut saw_retract = false;
    while let Ok(event) = rx.try_recv() {
        saw_retract |= matches!(
            event.msg,
            EventMsg::ItemRetracted(protocol::protocol::ItemRetractedEvent { item_ids, .. })
                if item_ids.len() == 1
                    && item_ids[0].starts_with("unfinished-message-attempt-")
        );
    }
    assert!(saw_retract);
    assert!(!format!("{:?}", session.clone_history().await.raw_items()).contains("discard me"));
}

/// A persisted session resumed from a rollout that predates structured
/// init-context identity has a live thread but no prepared display item. The
/// first-turn tool audit must not abort the turn in that case; it should be
/// skipped without fabricating an identity the model/UI never saw.
#[tokio::test]
async fn sampling_request_without_prepared_display_identity_skips_audit() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    // Deliberately do NOT seed the initial context: this models a legacy
    // resumed thread whose last TurnContext carried no init_context_snapshot.
    assert!(
        session
            .state
            .lock()
            .await
            .reference_context_item()
            .and_then(|item| item.init_context_snapshot)
            .is_none(),
        "fixture must start without a prepared init-context snapshot"
    );

    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(
        result.is_ok(),
        "sampling must not fail when the audit identity is missing: {result:?}"
    );
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 1);
    // No fabricated Tools audit section should be persisted for this thread.
    let history = session
        .live_thread()
        .expect("live thread")
        .load_history(/*include_archived*/ true)
        .await
        .expect("load persisted history");
    let persisted_tools_audit = history.items.iter().any(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            })) if context.sections.iter().any(|section| section.kind == "tools")
        )
    });
    assert!(
        !persisted_tools_audit,
        "audit must be skipped, not recorded with a fabricated identity"
    );
}

#[tokio::test(start_paused = true)]
async fn sampling_request_continues_from_done_checkpoint_without_partial_payload() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    // Seed the initial context so dispatch persists the prepared-context tool
    // audit through the normal path rather than the no-identity skip.
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let reset_count = Arc::new(AtomicUsize::new(0));
    let request_inputs = Arc::new(StdMutex::new(Vec::new()));
    let completed = |id: &str, text: &str| ResponseItem::Message {
        id: Some(id.to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    };
    let mut client = ResetTrackingTurnClient {
        inner: ScriptedTurnClient {
            responses: VecDeque::from([
                ScriptedTurnResponse::Stream(vec![
                    Ok(model_service_api::ModelResponseEvent::ItemAdded {
                        item: completed("committed", ""),
                    }),
                    Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                        delta: "committed text".to_string(),
                    }),
                    Ok(model_service_api::ModelResponseEvent::ItemDone {
                        item: completed("committed", "committed text"),
                    }),
                    Ok(model_service_api::ModelResponseEvent::ItemAdded {
                        item: completed("committed-2", ""),
                    }),
                    Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                        delta: "second committed text".to_string(),
                    }),
                    Ok(model_service_api::ModelResponseEvent::ItemDone {
                        item: completed("committed-2", "second committed text"),
                    }),
                    Ok(model_service_api::ModelResponseEvent::ItemAdded {
                        item: completed("discarded", ""),
                    }),
                    Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                        delta: "discarded text".to_string(),
                    }),
                    Err(model_service_api::ModelRequestError::new(
                        "websocket disconnected: SECRET_PROVIDER_BODY",
                    )),
                ]),
                ScriptedTurnResponse::Events(vec![
                    model_service_api::ModelResponseEvent::ItemAdded {
                        item: completed("continued", ""),
                    },
                    model_service_api::ModelResponseEvent::OutputTextDelta {
                        delta: "continued text".to_string(),
                    },
                    model_service_api::ModelResponseEvent::ItemDone {
                        item: completed("continued", "continued text"),
                    },
                    model_service_api::ModelResponseEvent::Completed {
                        response_id: "continued-response".to_string(),
                        source_usage: Default::default(),
                        token_usage: None,
                        end_turn: Some(true),
                    },
                ]),
            ]),
            request_count: Arc::clone(&request_count),
            request_inputs: Some(Arc::clone(&request_inputs)),
            request_base_instructions: None,
            response_processed_ids: None,
            provider: None,
        },
        reset_count: Arc::clone(&reset_count),
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    let result = result.expect("checkpoint continuation should complete");
    assert_eq!(
        result.canonical_assistant_message.as_deref(),
        Some("continued text"),
        "the final completed assistant item, not the first checkpoint item, is the compact canonical"
    );
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    assert_eq!(
        reset_count.load(AtomicOrdering::SeqCst),
        1,
        "continuation must clear incomplete websocket response identity"
    );
    {
        let inputs = request_inputs
            .lock()
            .expect("request inputs mutex poisoned");
        let continuation = format!("{:?}", inputs.last().expect("continuation request"));
        assert!(continuation.contains("committed text"));
        assert!(continuation.contains("second committed text"));
        assert!(
            continuation
                .find("committed text")
                .expect("first committed item")
                < continuation
                    .find("second committed text")
                    .expect("second committed item")
        );
        assert!(continuation.contains("unfinished preview content was discarded"));
        assert!(!continuation.contains("discarded text"));
    }

    let history = format!("{:?}", session.clone_history().await.raw_items());
    assert!(history.contains("committed text"));
    assert!(history.contains("continued text"));
    assert!(!history.contains("discarded text"));
    assert!(!history.contains("SECRET_PROVIDER_BODY"));
    assert!(!history.contains("unfinished preview content was discarded"));

    let mut saw_retract = false;
    let mut saw_recovery = false;
    while let Ok(event) = rx.try_recv() {
        match event.msg {
            EventMsg::ItemRetracted(event) => {
                saw_retract |= event.item_ids.len() == 1
                    && event.item_ids[0].starts_with("discarded-attempt-");
            }
            EventMsg::ModelStreamRecovery(event) => {
                saw_recovery |= event.committed_item_count == 2
                    && event.reason
                        == protocol::protocol::ModelStreamRecoveryReason::StreamDisconnected;
            }
            _ => {}
        }
    }
    assert!(saw_retract);
    assert!(saw_recovery);
}

async fn assert_retraction_persistence_failure(
    failure: RetractionPersistenceFailure,
    expected_error: &str,
) {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let store: Arc<dyn thread_store_api::ThreadStore> =
        Arc::new(RetractionFailingThreadStore::new(failure));
    let (session, turn_context) = with_thread_store(session, turn_context, store).await;
    // Seed the initial context so dispatch persists the prepared-context tool
    // audit through the normal path (the failing store only fails retraction
    // writes, so the audit itself still lands).
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let completed = |id: &str, text: &str| ResponseItem::Message {
        id: Some(id.to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    };
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![
                Ok(model_service_api::ModelResponseEvent::ItemAdded {
                    item: completed("committed", ""),
                }),
                Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "committed text".to_string(),
                }),
                Ok(model_service_api::ModelResponseEvent::ItemDone {
                    item: completed("committed", "committed text"),
                }),
                Ok(model_service_api::ModelResponseEvent::ItemAdded {
                    item: completed("discarded", ""),
                }),
                Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "discarded text".to_string(),
                }),
                Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected",
                )),
            ]),
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(matches!(
        result,
        Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains(expected_error)
    ));
    assert_eq!(
        request_count.load(AtomicOrdering::SeqCst),
        1,
        "recovery must stop when the retraction durability barrier fails"
    );
    let mut saw_retraction = false;
    while let Ok(event) = rx.try_recv() {
        saw_retraction |= matches!(event.msg, EventMsg::ItemRetracted(_));
    }
    assert!(
        !saw_retraction,
        "an undurable retraction must not be delivered to live clients"
    );
    assert!(
        format!("{:?}", session.live_display_snapshot().await.items).contains("discarded text"),
        "display state must remain unchanged when the durable retraction fails"
    );
}

#[tokio::test]
async fn sampling_request_stops_recovery_when_retraction_append_fails() {
    assert_retraction_persistence_failure(
        RetractionPersistenceFailure::Append,
        "failed to append item retraction",
    )
    .await;
}

#[tokio::test]
async fn sampling_request_stops_recovery_when_retraction_flush_fails() {
    assert_retraction_persistence_failure(
        RetractionPersistenceFailure::Flush,
        "failed to flush item retraction",
    )
    .await;
}

#[tokio::test]
async fn sampling_request_does_not_continue_from_non_durable_done_item() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    assert!(
        session.live_thread().is_none(),
        "the test must exercise an ephemeral/no-store session"
    );
    let request_count = Arc::new(AtomicUsize::new(0));
    let completed = |text: &str| ResponseItem::Message {
        id: Some("non-durable-message".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    };
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![
                Ok(model_service_api::ModelResponseEvent::ItemAdded {
                    item: completed(""),
                }),
                Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                    delta: "completed but not durable".to_string(),
                }),
                Ok(model_service_api::ModelResponseEvent::ItemDone {
                    item: completed("completed but not durable"),
                }),
                Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected",
                )),
            ]),
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(matches!(result, Err(ProtocolErr::StreamAfterPartialOutput(_))));
    assert_eq!(
        request_count.load(AtomicOrdering::SeqCst),
        1,
        "a non-durable completed item must never seed automatic continuation"
    );
}

/// Regression for the ephemeral guardian-review production path: a session with
/// no live persistence backend must still run an ordinary sampling turn instead
/// of failing with `DurableCheckpointFailed("... no persistence backend for
/// prepared-context tool audit")`. Before the fix, the first dispatch aborted
/// every such turn.
#[tokio::test]
async fn ephemeral_turn_does_not_fail_on_missing_tools_audit_backend() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    assert!(
        session.live_thread().is_none(),
        "this test must exercise an ephemeral/no-store session"
    );
    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(
        result.is_ok(),
        "an ephemeral turn must not fail on the prepared-tools audit: {result:?}"
    );
    assert_eq!(
        request_count.load(AtomicOrdering::SeqCst),
        1,
        "the ephemeral turn must actually dispatch one sampling request"
    );
}

/// The inverse of the ephemeral fix: when a live persistence backend *is*
/// present, a durable append failure of the prepared-tools audit must still
/// surface as an error. This guards against the fix silently swallowing real
/// write failures.
#[tokio::test]
async fn live_backend_tools_audit_append_failure_still_errors() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let store: Arc<dyn thread_store_api::ThreadStore> = Arc::new(
        RetractionFailingThreadStore::new(RetractionPersistenceFailure::ToolsAuditAppend),
    );
    let (session, turn_context) = with_thread_store(session, turn_context, store).await;
    assert!(
        session.live_thread().is_some(),
        "this test must exercise a session with a live persistence backend"
    );
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Completed]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result =
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        })
        .await;

    assert!(
        matches!(&result, Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains("failed to append prepared-context tool audit")),
        "a live backend audit append failure must still surface: {result:?}"
    );
}

#[tokio::test]
async fn isolated_compact_does_not_replay_after_partial_business_output() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([ScriptedTurnResponse::Stream(vec![
            Ok(model_service_api::ModelResponseEvent::ServerReasoningIncluded { included: true }),
            Ok(model_service_api::ModelResponseEvent::OutputTextDelta {
                delta: "partial compact".to_string(),
            }),
            Err(model_service_api::ModelRequestError::new(
                "websocket disconnected",
            )),
        ])]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: None,
    };

    let result = crate::compact::run_isolated_compact_sampling(
        session.as_ref(),
        turn_context.as_ref(),
        &mut client,
        None,
        Vec::new(),
        "compact-test:summary",
        &CancellationToken::new(),
    )
    .await;

    assert!(matches!(result, Err(ProtocolErr::StreamAfterPartialOutput(_))));
    assert!(!session.state.lock().await.server_reasoning_included());
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 1);
}

#[tokio::test]
async fn compact_turn_hides_model_visible_tools_without_affecting_regular_turns() {
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        |_config| {},
    )
    .await;

    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&session) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let regular_tool_inputs = crate::session::turn::built_tools(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        Arc::downgrade(&session_capability),
        &[],
        &CancellationToken::new(),
    )
    .await
    .expect("build regular tool inputs");
    assert!(
        regular_tool_inputs.expose_model_visible_tools,
        "regular turns should keep model-visible tools enabled by default"
    );

    let compact_session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&session) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let compact_tool_inputs = crate::session::turn::TurnToolInputs {
        session_capability: Arc::downgrade(&compact_session_capability),
        mcp_tools: Vec::new(),
        deferred_mcp_tools: Vec::new(),
        expose_model_visible_tools: false,
    };
    assert!(
        !compact_tool_inputs.expose_model_visible_tools,
        "compact turns should disable model-visible tools"
    );
    let compact_specs = crate::session::turn::model_visible_tool_specs(
        &session,
        &turn_context,
        &compact_tool_inputs,
    );
    assert!(
        compact_specs.is_empty(),
        "compact turns should not expose model-visible tools"
    );
}

pub(crate) async fn dispatch_exec_command_via_tool_service(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    call_id: &str,
    arguments: serde_json::Value,
) -> Result<String, FunctionCallError> {
    let result = dispatch_tool_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        call_id,
        tool_service_api::ToolName::plain("exec_command"),
        ToolCallSource::Direct,
        ToolPayload::Function {
            arguments: arguments.to_string(),
        },
    )
    .await?;
    let response_item = result.result.to_response_item(call_id, &result.payload);
    match response_item {
        ResponseInputItem::FunctionCallOutput { output, .. }
        | ResponseInputItem::CustomToolCallOutput { output, .. } => {
            Ok(output.body.to_text().unwrap_or_default())
        }
        other => Err(FunctionCallError::Fatal(format!(
            "unexpected exec_command response item: {other:?}"
        ))),
    }
}

pub(crate) async fn dispatch_tool_via_tool_service(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    call_id: &str,
    tool_name: tool_service_api::ToolName,
    source: ToolCallSource,
    payload: ToolPayload,
) -> Result<tool_service_api::AnyToolResult, FunctionCallError> {
    let tool_inputs = test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context));
    let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
    match crate::session::turn::dispatch_tool_call(
        Arc::clone(&session.services.tool_service),
        Arc::clone(&session),
        Arc::clone(&turn_context),
        tool_inputs,
        tracker,
        tool_service_api::ToolCall {
            call_id: call_id.to_string(),
            tool_name,
            payload,
        },
        call_id.to_string(),
        source,
        model_service_api::unavailable_model_attempt_context(),
        CancellationToken::new(),
    )
    .await?
    {
        tool_service_api::ToolCallOutcome::ReturnToModel(result) => Ok(result),
    }
}

#[tokio::test]
async fn start_managed_network_proxy_applies_execpolicy_network_rules() -> anyhow::Result<()> {
    let spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        NetworkProxyConfig::default(),
        /*requirements*/ None,
        &permission_profile_for_sandbox_policy(&SandboxPolicy::new_workspace_write_policy()),
    )?;
    let mut exec_policy = Policy::empty();
    exec_policy.add_network_rule(
        "example.com",
        NetworkRuleProtocol::Https,
        Decision::Allow,
        /*justification*/ None,
    )?;

    let network_proxy_runtime_factory = network_proxy::DefaultNetworkProxyRuntimeFactory;
    let (started_proxy, _) = Session::start_managed_network_proxy(
        &spec,
        &network_proxy_runtime_factory,
        &exec_policy,
        &permission_profile_for_sandbox_policy(&SandboxPolicy::new_workspace_write_policy()),
        /*network_policy_decider*/ None,
        /*blocked_request_observer*/ None,
        /*managed_network_requirements_enabled*/ false,
        crate::config::NetworkProxyAuditMetadata::default(),
    )
    .await?;

    let current_cfg = started_proxy.proxy().current_config().await?;
    assert_eq!(
        current_cfg.network.allowed_domains(),
        Some(vec!["example.com".to_string()])
    );
    Ok(())
}

#[tokio::test]
async fn start_managed_network_proxy_ignores_invalid_execpolicy_network_rules() -> anyhow::Result<()>
{
    let spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        NetworkProxyConfig::default(),
        Some(NetworkConstraints {
            domains: Some(NetworkDomainPermissionsToml {
                entries: std::collections::BTreeMap::from([(
                    "managed.example.com".to_string(),
                    NetworkDomainPermissionToml::Allow,
                )]),
            }),
            managed_allowed_domains_only: Some(true),
            ..Default::default()
        }),
        &permission_profile_for_sandbox_policy(&SandboxPolicy::new_workspace_write_policy()),
    )?;
    let mut exec_policy = Policy::empty();
    exec_policy.add_network_rule(
        "example.com",
        NetworkRuleProtocol::Https,
        Decision::Allow,
        /*justification*/ None,
    )?;

    let network_proxy_runtime_factory = network_proxy::DefaultNetworkProxyRuntimeFactory;
    let (started_proxy, _) = Session::start_managed_network_proxy(
        &spec,
        &network_proxy_runtime_factory,
        &exec_policy,
        &permission_profile_for_sandbox_policy(&SandboxPolicy::new_workspace_write_policy()),
        /*network_policy_decider*/ None,
        /*blocked_request_observer*/ None,
        /*managed_network_requirements_enabled*/ false,
        crate::config::NetworkProxyAuditMetadata::default(),
    )
    .await?;

    let current_cfg = started_proxy.proxy().current_config().await?;
    assert_eq!(
        current_cfg.network.allowed_domains(),
        Some(vec!["managed.example.com".to_string()])
    );
    Ok(())
}

#[tokio::test]
async fn managed_network_proxy_decider_survives_full_access_start() -> anyhow::Result<()> {
    let spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        NetworkProxyConfig::default(),
        Some(NetworkConstraints {
            enabled: Some(true),
            ..Default::default()
        }),
        &permission_profile_for_sandbox_policy(&SandboxPolicy::DangerFullAccess),
    )?;
    let exec_policy = Policy::empty();
    let decider_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let network_policy_decider: Arc<dyn NetworkPolicyDecider> = Arc::new({
        let decider_calls = Arc::clone(&decider_calls);
        move |_request| {
            decider_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { NetworkDecision::ask("not_allowed") }
        }
    });

    let network_proxy_runtime_factory = network_proxy::DefaultNetworkProxyRuntimeFactory;
    let (started_proxy, _) = Session::start_managed_network_proxy(
        &spec,
        &network_proxy_runtime_factory,
        &exec_policy,
        &permission_profile_for_sandbox_policy(&SandboxPolicy::DangerFullAccess),
        Some(network_policy_decider),
        /*blocked_request_observer*/ None,
        /*managed_network_requirements_enabled*/ true,
        crate::config::NetworkProxyAuditMetadata::default(),
    )
    .await?;

    let spec = spec.recompute_for_permission_profile(&permission_profile_for_sandbox_policy(
        &SandboxPolicy::new_workspace_write_policy(),
    ))?;
    spec.apply_to_started_proxy(&started_proxy).await?;
    let current_cfg = started_proxy.proxy().current_config().await?;
    assert_eq!(current_cfg.network.allowed_domains(), None);

    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    let mut stream = tokio::net::TcpStream::connect(started_proxy.proxy().http_addr()).await?;
    stream
        .write_all(
            b"GET http://example.com/ HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
        )
        .await?;
    let mut buffer = [0_u8; 4096];
    let bytes_read = tokio::time::timeout(StdDuration::from_secs(2), stream.read(&mut buffer))
        .await
        .expect("timed out waiting for proxy response")?;
    let response = String::from_utf8_lossy(&buffer[..bytes_read]);

    assert!(
        response.starts_with("HTTP/1.1 403 Forbidden"),
        "unexpected proxy response: {response}"
    );
    assert!(
        response.contains("x-proxy-error: blocked-by-allowlist"),
        "unexpected proxy response: {response}"
    );
    assert_eq!(
        decider_calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "unexpected proxy response: {response}"
    );
    Ok(())
}

#[tokio::test]
async fn new_turn_refreshes_managed_network_proxy_for_sandbox_change() -> anyhow::Result<()> {
    let (mut session, _turn_context) = make_session_and_context().await;
    let initial_policy = SandboxPolicy::new_workspace_write_policy();

    let mut network_config = NetworkProxyConfig::default();
    network_config
        .network
        .set_allowed_domains(vec!["evil.com".to_string()]);
    let requirements = NetworkConstraints {
        domains: Some(NetworkDomainPermissionsToml {
            entries: std::collections::BTreeMap::from([(
                "*.example.com".to_string(),
                NetworkDomainPermissionToml::Allow,
            )]),
        }),
        ..Default::default()
    };
    let spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        network_config,
        Some(requirements),
        &permission_profile_for_sandbox_policy(&initial_policy),
    )?;
    let network_proxy_runtime_factory = network_proxy::DefaultNetworkProxyRuntimeFactory;
    let (started_proxy, _) = Session::start_managed_network_proxy(
        &spec,
        &network_proxy_runtime_factory,
        &Policy::empty(),
        &permission_profile_for_sandbox_policy(&initial_policy),
        /*network_policy_decider*/ None,
        /*blocked_request_observer*/ None,
        /*managed_network_requirements_enabled*/ false,
        crate::config::NetworkProxyAuditMetadata::default(),
    )
    .await?;
    assert_eq!(
        started_proxy
            .proxy()
            .current_config()
            .await?
            .network
            .allowed_domains(),
        Some(vec!["*.example.com".to_string(), "evil.com".to_string()])
    );

    {
        let mut state = session.state.lock().await;
        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config.permissions.network = Some(spec);
        let cwd = config.cwd.clone();
        config
            .permissions
            .set_legacy_sandbox_policy(initial_policy.clone(), cwd.as_path())
            .expect("test setup should allow sandbox policy");
        state.session_configuration.original_config_do_not_use = Arc::new(config);
        state
            .session_configuration
            .set_permission_profile_for_tests(PermissionProfile::from_legacy_sandbox_policy(
                &initial_policy,
            ))
            .expect("test setup should allow permission profile");
    }
    session.services.network_proxy = Some(started_proxy);

    session
        .new_turn_with_sub_id(
            "sandbox-policy-change".to_string(),
            SessionSettingsUpdate {
                sandbox_policy: Some(SandboxPolicy::DangerFullAccess),
                ..Default::default()
            },
        )
        .await?;

    let started_proxy = session
        .services
        .network_proxy
        .as_ref()
        .expect("managed network proxy should be present");
    assert_eq!(
        started_proxy
            .proxy()
            .current_config()
            .await?
            .network
            .allowed_domains(),
        Some(vec!["*.example.com".to_string()])
    );

    Ok(())
}

#[tokio::test]
async fn danger_full_access_turns_do_not_expose_managed_network_proxy() -> anyhow::Result<()> {
    let network_spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        NetworkProxyConfig::default(),
        Some(NetworkConstraints {
            enabled: Some(true),
            ..Default::default()
        }),
        &permission_profile_for_sandbox_policy(&SandboxPolicy::DangerFullAccess),
    )?;

    let session = make_session_with_config(move |config| {
        let cwd = config.cwd.clone();
        config
            .permissions
            .set_legacy_sandbox_policy(SandboxPolicy::DangerFullAccess, cwd.as_path())
            .expect("test setup should allow sandbox policy");
        config.permissions.network = Some(network_spec);
    })
    .await?;

    let turn_context = session.new_default_turn().await.expect("default turn context");
    assert!(turn_context.network.is_none());
    Ok(())
}

#[tokio::test]
async fn workspace_write_turns_continue_to_expose_managed_network_proxy() -> anyhow::Result<()> {
    let sandbox_policy = SandboxPolicy::new_workspace_write_policy();
    let network_spec = crate::config::NetworkProxySpec::from_config_and_constraints(
        NetworkProxyConfig::default(),
        Some(NetworkConstraints {
            enabled: Some(true),
            ..Default::default()
        }),
        &permission_profile_for_sandbox_policy(&sandbox_policy),
    )?;

    let session = make_session_with_config(move |config| {
        let cwd = config.cwd.clone();
        config
            .permissions
            .set_legacy_sandbox_policy(sandbox_policy, cwd.as_path())
            .expect("test setup should allow sandbox policy");
        config.permissions.network = Some(network_spec);
    })
    .await?;

    let turn_context = session.new_default_turn().await.expect("default turn context");
    assert!(turn_context.network.is_some());
    Ok(())
}

#[tokio::test]
async fn get_base_instructions_no_user_content() {
    let prompt_with_apply_patch_instructions =
        include_str!("../../../prompt_with_apply_patch_instructions.md");
    let models_response = bundled_models_response()
        .unwrap_or_else(|err| panic!("bundled models.json should parse: {err}"));
    let model_info_for_slug = |slug: &str, config: &Config| {
        let model = models_response
            .models
            .iter()
            .find(|candidate| candidate.slug == slug)
            .cloned()
            .unwrap_or_else(|| panic!("model slug {slug} is missing from models.json"));
        model_info::with_config_overrides(model, &config.to_models_manager_config())
    };
    let test_cases = vec![
        InstructionsTestCase {
            slug: "gpt-5.4",
            expects_apply_patch_description: false,
        },
        InstructionsTestCase {
            slug: "gpt-5.4-mini",
            expects_apply_patch_description: false,
        },
        InstructionsTestCase {
            slug: "gpt-5.3-codex",
            expects_apply_patch_description: false,
        },
        InstructionsTestCase {
            slug: "gpt-5.2",
            expects_apply_patch_description: false,
        },
    ];

    let (session, _turn_context) = make_session_and_context().await;
    let config = test_config().await;

    for test_case in test_cases {
        let model_info = model_info_for_slug(test_case.slug, &config);
        if test_case.expects_apply_patch_description {
            assert_eq!(
                model_info.base_instructions.as_str(),
                prompt_with_apply_patch_instructions
            );
        }

        {
            let mut state = session.state.lock().await;
            state.session_configuration.base_instructions = model_info.base_instructions.clone();
        }

        let base_instructions = session.get_base_instructions().await;
        assert_eq!(base_instructions.text, model_info.base_instructions);
    }
}

#[tokio::test]
async fn reload_user_config_layer_updates_effective_apps_config() {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    let config_toml_path = codex_home.join(CONFIG_TOML_FILE);
    std::fs::write(
        &config_toml_path,
        "[apps.calendar]\nenabled = false\ndestructive_enabled = false\n",
    )
    .expect("write user config");

    session.reload_user_config_layer().await;

    let config = session.get_config().await;
    let apps_toml = config
        .config_layer_stack
        .effective_config()
        .as_table()
        .and_then(|table| table.get("apps"))
        .cloned()
        .expect("apps table");
    let apps = config_service::types::AppsConfigToml::deserialize(apps_toml)
        .expect("deserialize apps config");
    let app = apps
        .apps
        .get("calendar")
        .expect("calendar app config exists");

    assert!(!app.enabled);
    assert_eq!(app.destructive_enabled, Some(false));
}

#[tokio::test]
async fn reload_user_config_layer_updates_base_and_selected_profile_layers() {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    let base_config_path = codex_home.join(CONFIG_TOML_FILE);
    let profile_config_path = codex_home.join("work.config.toml");
    std::fs::write(
        &base_config_path,
        "model = \"base\"\napproval_policy = \"on-failure\"\n",
    )
    .expect("write base user config");
    std::fs::write(&profile_config_path, "model = \"profile-old\"\n")
        .expect("write profile user config");
    let config = ConfigBuilder::without_managed_config_for_tests()
        .codex_home(codex_home.to_path_buf())
        .loader_overrides(LoaderOverrides {
            user_config_path: Some(profile_config_path.abs()),
            user_config_profile: Some("work".parse().expect("profile-v2 name")),
            ..LoaderOverrides::without_managed_config_for_tests()
        })
        .build()
        .await
        .expect("load profile config");
    {
        let mut state = session.state.lock().await;
        state.session_configuration.original_config_do_not_use = Arc::new(config);
    }
    std::fs::write(
        &base_config_path,
        "model = \"base\"\napproval_policy = \"never\"\n",
    )
    .expect("update base user config");
    std::fs::write(&profile_config_path, "model = \"profile-new\"\n")
        .expect("update profile user config");

    session.reload_user_config_layer().await;

    let config = session.get_config().await;
    assert_eq!(
        config
            .config_layer_stack
            .get_user_config_file()
            .map(utils_absolute_path::AbsolutePathBuf::as_path),
        Some(profile_config_path.as_path())
    );
    let effective_user_config = config
        .config_layer_stack
        .effective_user_config()
        .expect("merged user config");
    assert_eq!(
        effective_user_config
            .get("model")
            .and_then(toml::Value::as_str),
        Some("profile-new")
    );
    assert_eq!(
        effective_user_config
            .get("approval_policy")
            .and_then(toml::Value::as_str),
        Some("never")
    );
}

#[tokio::test]
async fn reload_user_config_layer_refreshes_hooks() -> anyhow::Result<()> {
    let session = make_session_with_config(|config| {
        config
            .features
            .enable(Feature::CodexHooks)
            .expect("enable Codex hooks");
    })
    .await?;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home)?;
    let config_toml_path = codex_home.join(CONFIG_TOML_FILE);
    let user_config: config_service::TomlValue = serde_json::from_value(serde_json::json!({
        "hooks": {
            "SessionStart": [{
                "hooks": [{
                    "type": "command",
                    "command": "python3 /tmp/user.py",
                }],
            }],
        },
    }))?;

    let request = hooks::SessionStartRequest {
        session_id: session.conversation_id,
        cwd: session.get_config().await.cwd.clone(),
        transcript_path: None,
        model: "gpt-5.2".to_string(),
        permission_mode: "default".to_string(),
        source: hooks::SessionStartSource::Startup,
    };
    assert!(session.hooks().preview_session_start(&request).is_empty());

    let config = session.get_config().await;
    let hook_list = hooks::list_hooks(hooks::HooksConfig {
        feature_enabled: true,
        config_layer_stack: Some(
            crate::config::hook_config_layer_stack_from_config_layer_stack(
                &config
                    .config_layer_stack
                    .with_user_config(&config_toml_path, user_config.clone()),
            ),
        ),
        ..hooks::HooksConfig::default()
    });
    assert_eq!(hook_list.hooks.len(), 1);
    assert_eq!(
        hook_list.hooks[0].trust_status,
        protocol::protocol::HookTrustStatus::Untrusted
    );

    let trusted_user_config: config_service::TomlValue =
        serde_json::from_value(serde_json::json!({
            "hooks": {
                "SessionStart": [{
                    "hooks": [{
                        "type": "command",
                        "command": "python3 /tmp/user.py",
                    }],
                }],
                "state": {
                    hook_list.hooks[0].key.clone(): {
                        "trusted_hash": hook_list.hooks[0].current_hash.clone(),
                    },
                },
            },
        }))?;
    std::fs::write(&config_toml_path, toml::to_string(&trusted_user_config)?)?;

    session.reload_user_config_layer().await;

    assert_eq!(session.hooks().preview_session_start(&request).len(), 1);
    Ok(())
}

#[tokio::test]
async fn refresh_runtime_config_refreshes_hooks() -> anyhow::Result<()> {
    let (session, _turn_context) = make_session_and_context().await;
    {
        let mut state = session.state.lock().await;
        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config
            .features
            .enable(Feature::CodexHooks)
            .expect("enable Codex hooks");
        state.session_configuration.original_config_do_not_use = Arc::new(config);
    }
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home)?;
    let config_toml_path = codex_home.join(CONFIG_TOML_FILE);
    #[derive(serde::Serialize)]
    struct NormalizedHookIdentity {
        event_name: &'static str,
        #[serde(flatten)]
        group: config_service::MatcherGroup,
    }
    let trusted_hash = {
        let identity = NormalizedHookIdentity {
            event_name: "session_start",
            group: config_service::MatcherGroup {
                matcher: None,
                hooks: vec![config_service::HookHandlerConfig::Command {
                    command: "python3 /tmp/user.py".to_string(),
                    command_windows: None,
                    timeout_sec: Some(600),
                    r#async: false,
                    status_message: None,
                }],
            },
        };
        let identity = config_service::TomlValue::try_from(identity)?;
        config_service::version_for_toml(&identity)
    };
    let hook_key = format!("{}:session_start:0:0", config_toml_path.display());
    let trusted_user_config: config_service::TomlValue =
        serde_json::from_value(serde_json::json!({
            "hooks": {
                "SessionStart": [{
                    "hooks": [{
                        "type": "command",
                        "command": "python3 /tmp/user.py",
                    }],
                }],
                "state": {
                    hook_key: {
                        "trusted_hash": trusted_hash,
                    },
                },
            },
        }))?;
    std::fs::write(&config_toml_path, toml::to_string(&trusted_user_config)?)?;

    let request = hooks::SessionStartRequest {
        session_id: session.conversation_id,
        cwd: session.get_config().await.cwd.clone(),
        transcript_path: None,
        model: "gpt-5.2".to_string(),
        permission_mode: "default".to_string(),
        source: hooks::SessionStartSource::Startup,
    };
    assert!(session.hooks().preview_session_start(&request).is_empty());

    let next_config = load_latest_config_for_session(&session).await;
    session.refresh_runtime_config(next_config).await;

    assert_eq!(session.hooks().preview_session_start(&request).len(), 1);
    Ok(())
}

#[tokio::test]
async fn refresh_runtime_config_updates_runtime_refreshable_fields_and_keeps_session_static_settings()
 {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    std::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        r#"[apps.calendar]
enabled = false
destructive_enabled = false

"#,
    )
    .expect("write user config");

    let original = session.get_config().await;
    let mut next_config = load_latest_config_for_session(&session).await;
    next_config.model = Some("gpt-5.4".to_string());
    let provider = ModelProviderInfo {
        name: "Corp".to_string(),
        base_url: Some("https://corp.example.test/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    next_config.model_provider_id = "corp".to_string();
    next_config.model_provider = provider.clone();
    next_config
        .model_providers
        .insert("corp".to_string(), provider);
    next_config
        .model_options
        .push(config_service::config_toml::ModelOptionToml {
            model: "corp-model".to_string(),
            provider: "corp".to_string(),
            ..Default::default()
        });
    next_config.notify = Some(vec!["echo".to_string()]);

    session.refresh_runtime_config(next_config).await;

    let config = session.get_config().await;
    let apps_toml = config
        .config_layer_stack
        .effective_config()
        .as_table()
        .and_then(|table| table.get("apps"))
        .cloned()
        .expect("apps table");
    let apps = config_service::types::AppsConfigToml::deserialize(apps_toml)
        .expect("deserialize apps config");
    let app = apps
        .apps
        .get("calendar")
        .expect("calendar app config exists");

    assert!(!app.enabled);
    assert_eq!(app.destructive_enabled, Some(false));
    assert_eq!(config.model, original.model);
    assert_eq!(config.model_provider_id, original.model_provider_id);
    assert_eq!(config.model_provider, original.model_provider);
    assert_eq!(config.model_providers, original.model_providers);
    assert_eq!(config.model_options, original.model_options);
    assert_eq!(config.notify, original.notify);
}

#[tokio::test]
async fn refresh_runtime_config_applies_image_provider_from_user_config() -> anyhow::Result<()> {
    let (session, _turn_context) = make_session_and_context().await;
    let original = session.get_config().await;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home)?;
    let config_path = codex_home.join(CONFIG_TOML_FILE);

    std::fs::write(&config_path, "image_provider = \"openai\"\n")?;
    let next_config = load_latest_config_for_session(&session).await;
    assert_eq!(next_config.image_provider_id.as_deref(), Some("openai"));
    assert!(next_config.image_provider.is_some());
    session.refresh_runtime_config(next_config).await;

    let config = session.get_config().await;
    assert_eq!(config.image_provider_id.as_deref(), Some("openai"));
    assert!(config.image_provider.is_some());
    // Per-session snapshots still pin the LLM model/provider selection.
    assert_eq!(config.model, original.model);
    assert_eq!(config.model_provider_id, original.model_provider_id);
    assert_eq!(config.model_provider, original.model_provider);
    assert_eq!(config.model_providers, original.model_providers);
    assert_eq!(config.model_options, original.model_options);

    // The refreshed image provider reaches the next turn and rebuilds the
    // turn model client that owns the standalone image provider.
    let turn_context = session
        .new_turn_with_sub_id(
            "refresh-image-provider".to_string(),
            SessionSettingsUpdate::default(),
        )
        .await
        .expect("turn rebuild should succeed");
    assert_eq!(
        turn_context.config.image_provider_id.as_deref(),
        Some("openai")
    );
    let model_client_api =
        crate::session::turn::model_client_api_for_turn(&session, &turn_context)
            .await
            .expect("model client should rebuild for the refreshed image provider");
    assert_eq!(
        model_client_api.descriptor().image_provider.as_deref(),
        Some("openai")
    );

    // Clearing the user default also reaches live sessions.
    std::fs::write(&config_path, "model = \"gpt-5.4\"\n")?;
    let next_config = load_latest_config_for_session(&session).await;
    assert_eq!(next_config.image_provider_id, None);
    session.refresh_runtime_config(next_config).await;
    let config = session.get_config().await;
    assert_eq!(config.image_provider_id, None);
    assert!(config.image_provider.is_none());
    assert_eq!(config.model, original.model);

    // A custom image provider added after startup is resolved from the
    // refreshed config, not from the startup provider snapshot.
    std::fs::write(
        &config_path,
        r#"
image_provider = "images"
[model_providers.images]
name = "Images"
base_url = "https://images.example.test/v1"
"#,
    )?;
    let next_config = load_latest_config_for_session(&session).await;
    assert_eq!(next_config.image_provider_id.as_deref(), Some("images"));
    session.refresh_runtime_config(next_config).await;
    let turn_context = session
        .new_turn_with_sub_id(
            "refresh-custom-image-provider".to_string(),
            SessionSettingsUpdate::default(),
        )
        .await
        .expect("turn rebuild should succeed");
    let model_client_api =
        crate::session::turn::model_client_api_for_turn(&session, &turn_context)
            .await
            .expect("model client should resolve the custom image provider");
    assert_eq!(
        model_client_api.descriptor().image_provider.as_deref(),
        Some("images")
    );
    Ok(())
}

#[tokio::test]
async fn refresh_runtime_config_updates_default_approval_and_sandbox() {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    let codex_self_exe = codex_home.join("codex-self").to_path_buf();
    let codex_linux_sandbox_exe = codex_home.join("codex-linux-sandbox").to_path_buf();
    let main_execve_wrapper_exe = codex_home.join("main-execve-wrapper").to_path_buf();
    let zsh_path = codex_home.join("zsh").to_path_buf();
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    {
        let mut state = session.state.lock().await;
        state.session_configuration.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        state
            .session_configuration
            .approval_policy_is_session_override = false;
        state
            .session_configuration
            .permission_profile_is_session_override = false;
        let read_only =
            PermissionProfile::from_legacy_sandbox_policy(&SandboxPolicy::new_read_only_policy());
        state
            .session_configuration
            .set_permission_profile_for_tests(read_only)
            .expect("test setup should allow read-only permission profile");
        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config.codex_self_exe = Some(codex_self_exe.clone());
        config.codex_linux_sandbox_exe = Some(codex_linux_sandbox_exe.clone());
        config.main_execve_wrapper_exe = Some(main_execve_wrapper_exe.clone());
        config.zsh_path = Some(zsh_path.clone());
        config.permissions.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        config.permissions.set_permission_profile_state(
            config_service::PermissionProfileState::from_constrained_legacy(
                config_service::Constrained::allow_any(
                    PermissionProfile::from_legacy_sandbox_policy(
                        &SandboxPolicy::new_read_only_policy(),
                    ),
                ),
            )
            .expect("test setup should allow read-only permission state"),
        );
        state.session_configuration.original_config_do_not_use = Arc::new(config);
    }
    std::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        r#"approval_policy = "never"
sandbox_mode = "workspace-write"
"#,
    )
    .expect("write user config");

    let next_config = load_latest_config_for_session(&session).await;
    session.refresh_runtime_config(next_config).await;

    let state = session.state.lock().await;
    assert_eq!(
        state.session_configuration.approval_policy.value(),
        protocol::protocol::AskForApproval::Never,
    );
    assert!(matches!(
        state.session_configuration.sandbox_policy(),
        SandboxPolicy::WorkspaceWrite {
            network_access: false,
            ..
        }
    ));
    let per_turn_config = Session::build_per_turn_config(
        &state.session_configuration,
        state.session_configuration.cwd.clone(),
    );
    assert_eq!(
        per_turn_config.permissions.approval_policy.value(),
        protocol::protocol::AskForApproval::Never,
    );
    assert!(matches!(
        per_turn_config.legacy_sandbox_policy(),
        SandboxPolicy::WorkspaceWrite {
            network_access: false,
            ..
        }
    ));
    assert_eq!(per_turn_config.codex_self_exe, Some(codex_self_exe));
    assert_eq!(
        per_turn_config.codex_linux_sandbox_exe,
        Some(codex_linux_sandbox_exe)
    );
    assert_eq!(
        per_turn_config.main_execve_wrapper_exe,
        Some(main_execve_wrapper_exe)
    );
    assert_eq!(per_turn_config.zsh_path, Some(zsh_path));
}

#[tokio::test]
async fn refresh_runtime_config_keeps_project_approval_and_sandbox_precedence() {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    let project_dir = tempfile::tempdir().expect("create project dir");
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    {
        let mut state = session.state.lock().await;
        let project_read_only =
            PermissionProfile::from_legacy_sandbox_policy(&SandboxPolicy::new_read_only_policy());
        state.session_configuration.cwd = project_dir.path().abs();
        state.session_configuration.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        state
            .session_configuration
            .approval_policy_is_session_override = false;
        state
            .session_configuration
            .permission_profile_is_session_override = false;
        state
            .session_configuration
            .set_permission_profile_for_tests(project_read_only.clone())
            .expect("test setup should allow read-only permission profile");

        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config.cwd = project_dir.path().abs();
        config.permissions.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        config.permissions.set_permission_profile_state(
            config_service::PermissionProfileState::from_constrained_legacy(
                config_service::Constrained::allow_any(project_read_only),
            )
            .expect("test setup should allow read-only permission state"),
        );
        let project_config: toml::Value = toml::from_str(
            r#"approval_policy = "on-request"
sandbox_mode = "read-only"
"#,
        )
        .expect("project config should parse");
        config.config_layer_stack = config_service::ConfigLayerStack::new(
            vec![config_service::ConfigLayerEntry::new(
                config_types::ConfigLayerSource::Project {
                    dot_codex_folder: project_dir.path().join(".morpheus").abs(),
                },
                project_config,
            )],
            Default::default(),
            Default::default(),
        )
        .expect("config layer stack");
        state.session_configuration.original_config_do_not_use = Arc::new(config);
    }
    std::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        r#"approval_policy = "never"
sandbox_mode = "workspace-write"
"#,
    )
    .expect("write user config");

    let next_config = load_latest_config_for_session(&session).await;
    session.refresh_runtime_config(next_config).await;

    let state = session.state.lock().await;
    assert_eq!(
        state.session_configuration.approval_policy.value(),
        protocol::protocol::AskForApproval::OnRequest,
    );
    assert_eq!(
        state.session_configuration.sandbox_policy(),
        SandboxPolicy::new_read_only_policy(),
    );
    let per_turn_config = Session::build_per_turn_config(
        &state.session_configuration,
        state.session_configuration.cwd.clone(),
    );
    assert_eq!(
        per_turn_config.permissions.approval_policy.value(),
        protocol::protocol::AskForApproval::OnRequest,
    );
    assert_eq!(
        per_turn_config.legacy_sandbox_policy(),
        SandboxPolicy::new_read_only_policy(),
    );
}

#[tokio::test]
async fn refresh_runtime_config_preserves_explicit_approval_and_sandbox_overrides() {
    let (session, _turn_context) = make_session_and_context().await;
    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    {
        let mut state = session.state.lock().await;
        state.session_configuration.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        state
            .session_configuration
            .approval_policy_is_session_override = true;
        state
            .session_configuration
            .permission_profile_is_session_override = true;
        state
            .session_configuration
            .set_permission_profile_for_tests(PermissionProfile::from_legacy_sandbox_policy(
                &SandboxPolicy::new_read_only_policy(),
            ))
            .expect("test setup should allow read-only permission profile");
        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config.permissions.approval_policy =
            config_service::Constrained::allow_any(protocol::protocol::AskForApproval::OnRequest);
        config.permissions.set_permission_profile_state(
            config_service::PermissionProfileState::from_constrained_legacy(
                config_service::Constrained::allow_any(
                    PermissionProfile::from_legacy_sandbox_policy(
                        &SandboxPolicy::new_read_only_policy(),
                    ),
                ),
            )
            .expect("test setup should allow read-only permission state"),
        );
        state.session_configuration.original_config_do_not_use = Arc::new(config);
    }
    std::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        r#"approval_policy = "never"
sandbox_mode = "workspace-write"
"#,
    )
    .expect("write user config");

    let next_config = load_latest_config_for_session(&session).await;
    session.refresh_runtime_config(next_config).await;

    let state = session.state.lock().await;
    assert_eq!(
        state.session_configuration.approval_policy.value(),
        protocol::protocol::AskForApproval::OnRequest,
    );
    assert_eq!(
        state.session_configuration.sandbox_policy(),
        SandboxPolicy::new_read_only_policy(),
    );
    let per_turn_config = Session::build_per_turn_config(
        &state.session_configuration,
        state.session_configuration.cwd.clone(),
    );
    assert_eq!(
        per_turn_config.permissions.approval_policy.value(),
        protocol::protocol::AskForApproval::OnRequest,
    );
    assert_eq!(
        per_turn_config.legacy_sandbox_policy(),
        SandboxPolicy::new_read_only_policy(),
    );
}

#[tokio::test]
async fn reconstruct_history_matches_live_compactions() {
    let (session, turn_context) = make_session_and_context().await;
    let (rollout_items, expected) = sample_rollout(&session, &turn_context).await;

    let reconstruction_turn = session.new_default_turn().await.expect("default turn context");
    let reconstructed = session
        .reconstruct_history_from_rollout(reconstruction_turn.as_ref(), &rollout_items)
        .await;

    assert_eq!(expected, reconstructed.history);
}

#[tokio::test]
async fn reconstruct_history_ignores_legacy_replacement_history_details() {
    let (session, turn_context) = make_session_and_context().await;
    let summary_item = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "summary".to_string(),
        }],
        phase: None,
    };
    let replacement_history = vec![
        summary_item.clone(),
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "stale developer instructions".to_string(),
            }],
            phase: None,
        },
    ];
    let rollout_items = vec![RolloutItem::Compacted(CompactedItem {
        message: "summary".to_string(),
        replacement_history: Some(replacement_history.clone()),
        visible_replacement_history_len: None,
    })];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;

    assert_eq!(reconstructed.history, vec![summary_item]);
}

#[tokio::test]
async fn record_initial_history_reconstructs_resumed_transcript() {
    let (session, turn_context) = make_session_and_context().await;
    let (rollout_items, expected) = sample_rollout(&session, &turn_context).await;

    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: ThreadId::default(),
            history: rollout_items,
            rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
        }))
        .await;

    let history = session.state.lock().await.clone_history();
    assert_eq!(expected, history.raw_items());
}

#[tokio::test]
async fn record_initial_history_new_materializes_initial_context_immediately() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .self_weak
        .set(Arc::downgrade(&session))
        .expect("set session self reference");
    let initial_turn_context = Box::pin(session.new_default_turn()).await.expect("default turn context");
    let expected_specs = session
        .initial_tool_specs(&initial_turn_context)
        .await
        .expect("initial tool assembly should succeed");
    let expected_tools_json =
        serde_json::to_string_pretty(&expected_specs).expect("serialize expected tool specs");

    session.record_initial_history(InitialHistory::New).await;

    let history = session.clone_history().await;
    assert!(
        !history.raw_items().is_empty(),
        "new threads should record initial context into history immediately"
    );
    let current_context = session.reference_context_item().await;
    assert!(
        current_context.is_some(),
        "new threads should seed a context baseline"
    );
    let model_history_text = history
        .raw_items()
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { content, .. } => Some(
                content
                    .iter()
                    .filter_map(|part| match part {
                        ContentItem::InputText { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !model_history_text.contains(&expected_tools_json),
        "display-only initialization Tools must not enter model-visible history"
    );
    assert_eq!(session.previous_turn_settings().await, None);

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    assert!(
        resumed.history.iter().any(|item| matches!(
            item,
            RolloutItem::ResponseItem(ResponseItem::Message { .. })
        )),
        "materialized rollout should include the initial context messages"
    );
    assert_eq!(
        resumed
            .history
            .iter()
            .filter(|item| matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                    if matches!(
                        &event.item,
                        TurnItem::InjectedContext(context)
                            if context.kind
                                == Some(protocol::items::InjectedContextKind::Initialization)
                                && context.sections.iter().all(|section| section.kind != "tools")
                    )
            ))
            .count(),
        1,
        "initial history must immediately expose one stable initialization fact before tool preparation"
    );
    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    let InitialHistory::Resumed(after_ordinary_update) =
        RolloutRecorder::get_rollout_history(&rollout_path)
            .await
            .expect("reload rollout after ordinary context update")
    else {
        panic!("expected resumed rollout history");
    };
    assert_eq!(
        after_ordinary_update
            .history
            .iter()
            .filter(|item| matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                    if matches!(
                        &event.item,
                        TurnItem::InjectedContext(context)
                            if context.title == "Initialization Tools"
                    )
            ))
            .count(),
        0,
        "ordinary updates must not emit the deferred init-time Tools snapshot"
    );
    let persisted_turn_context = resumed.history.iter().find_map(|item| match item {
        RolloutItem::TurnContext(ctx) => Some(ctx.clone()),
        _ => None,
    });
    assert_eq!(
        serde_json::to_value(persisted_turn_context).expect("serialize persisted turn context"),
        serde_json::to_value(current_context).expect("serialize current turn context")
    );
}

#[tokio::test]
async fn recovered_matching_initialization_fact_installs_tools_updated_reference_state() {
    let (mut session, mut turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let initial_display_items = session.live_display_snapshot().await.items;
    assert_eq!(
        initial_display_items
            .iter()
            .filter(|item| matches!(
                item.as_ref(),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                    if matches!(
                        &event.item,
                        TurnItem::InjectedContext(context)
                            if context.kind
                                == Some(protocol::items::InjectedContextKind::Initialization)
                    )
            ))
            .count(),
        1,
        "new sessions must expose one initialization item before the first dispatch"
    );
    let initialization_turn_id = initial_display_items
        .iter()
        .find_map(|item| match item.as_ref() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(
                    &event.item,
                    TurnItem::InjectedContext(context)
                        if context.kind
                            == Some(protocol::items::InjectedContextKind::Initialization)
                ) =>
            {
                Some(event.turn_id.clone())
            }
            _ => None,
        })
        .expect("initialization turn id");
    turn_context.sub_id = "first-user-turn".to_string();
    let stale_reference = session
        .reference_context_item()
        .await
        .expect("prepared reference context");
    let prepared_tools = vec![serde_json::json!({
        "type": "function",
        "name": "example",
        "description": "example",
        "strict": false,
        "parameters": {"type": "object"}
    })];
    session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &prepared_tools,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("persist initial fact");
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(stale_reference));
    }

    session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &prepared_tools,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("recover matching fact");

    let recovered = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .expect("recovered tools-updated snapshot");
    let prepared = recovered
        .prepared_display_item
        .expect("recovered prepared display");
    let tools = prepared
        .sections
        .iter()
        .find(|section| section.kind == "tools")
        .expect("tools section");
    assert!(matches!(
        tools.structured,
        Some(protocol::protocol::InitContextStructured::Tools { .. })
    ));
    // The prepared display item owns the sections; the envelope keeps identity
    // only so the same payload is not persisted twice.
    let recovered_assembly = recovered.assembly.expect("recovered envelope");
    assert_eq!(recovered_assembly.id, prepared.id);
    assert_eq!(
        recovered_assembly.injection_reason,
        prepared.injection_reason
    );
    assert!(recovered_assembly.sections.is_empty());
    let upgraded_display_items = session.live_display_snapshot().await.items;
    let upgraded_events = upgraded_display_items
        .iter()
        .filter_map(|item| match item.as_ref() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if event.item.id() == prepared.id =>
            {
                Some(event)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(upgraded_events.len(), 1);
    assert_eq!(upgraded_events[0].turn_id, initialization_turn_id);
}

#[tokio::test]
async fn initial_tools_fail_closed_on_conflicting_same_id_pre_tools_fact() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let mut conflicting = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .and_then(|snapshot| snapshot.prepared_display_item)
        .expect("prepared initialization");
    conflicting.injection_reason = Some("malformed".to_string());
    session
        .persist_rollout_items(&[RolloutItem::EventMsg(EventMsg::ItemCompleted(
            ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: "conflicting-turn".to_string(),
                item: TurnItem::InjectedContext(conflicting),
                completed_at_ms: 2,
            },
        ))])
        .await;

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &[serde_json::json!({
                "type": "function",
                "name": "example",
                "parameters": {"type": "object"}
            })],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("conflicting pre-Tools initialization must fail closed");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("conflicts with its canonical pre-Tools baseline")
    ));
}

#[tokio::test]
async fn post_compact_tools_preserve_boundary_identity_and_repair_live_variants() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    let mut incorrect_initialization = boundary.clone();
    incorrect_initialization.kind = Some(protocol::items::InjectedContextKind::Initialization);
    incorrect_initialization.injection_reason = Some("initialization".to_string());
    let mut untyped_duplicate = boundary.clone();
    untyped_duplicate.kind = None;
    untyped_duplicate.injection_reason = None;
    let completed = |item| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            completed(fresh.initialization_display_item.clone()),
            completed(boundary.clone()),
            completed(incorrect_initialization),
            completed(untyped_duplicate),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }
    let prepared_tools = vec![serde_json::json!({
        "type": "function",
        "name": "exec",
        "description": "execute",
        "strict": false,
        "parameters": {"type": "object"}
    })];
    let cancellation_token = tokio_util::sync::CancellationToken::new();

    session
        .persist_initial_tools_before_dispatch(&turn_context, &prepared_tools, &cancellation_token)
        .await
        .expect("persist compact tools without relabeling boundary");
    session
        .persist_initial_tools_before_dispatch(&turn_context, &prepared_tools, &cancellation_token)
        .await
        .expect("reuse canonical compact tools when the tool set is unchanged");
    let later_tools = vec![serde_json::json!({
        "type": "function",
        "name": "later_dynamic_tool",
        "description": "loaded after compaction",
        "strict": false,
        "parameters": {"type": "object", "properties": {"value": {"type": "string"}}}
    })];
    session
        .persist_initial_tools_before_dispatch(&turn_context, &later_tools, &cancellation_token)
        .await
        .expect("reuse canonical compact tools after the dynamic tool set changes");

    let display_items = session.live_display_snapshot().await.items;
    let boundary_facts = display_items
        .iter()
        .filter_map(|item| match item.as_ref() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if event.item.id() == boundary.id =>
            {
                Some(&event.item)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(boundary_facts.len(), 1);
    assert!(matches!(
        boundary_facts[0],
        TurnItem::InjectedContext(context)
            if context.kind
                == Some(protocol::items::InjectedContextKind::CompactionBoundary)
                && context.injection_reason.as_deref() == Some("compaction")
                && context.title == "Compaction Boundary"
    ));
    let tools_id = format!("{}:tools", boundary.id);
    let tools_facts = display_items
        .iter()
        .filter_map(|item| match item.as_ref() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if event.item.id() == tools_id =>
            {
                Some(&event.item)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tools_facts.len(), 1);
    assert!(matches!(
        tools_facts[0],
        TurnItem::InjectedContext(context)
            if context.kind == Some(protocol::items::InjectedContextKind::CompactionTools)
                && context.sections.len() == 1
                && context.sections[0].id.as_deref()
                    == Some(format!("{tools_id}:0").as_str())
                && context.sections[0].kind == "tools"
    ));
    assert!(matches!(
        tools_facts[0],
        TurnItem::InjectedContext(context)
            if context.sections[0].text.contains("\"name\": \"exec\"")
                && !context.sections[0].text.contains("later_dynamic_tool")
    ));
}

#[tokio::test]
async fn embedded_compaction_tools_remain_canonical_when_later_turn_tools_change() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let compact_tools = vec![serde_json::json!({
        "type": "function",
        "name": "compact_tool",
        "description": "present at compaction",
        "strict": false,
        "parameters": {"type": "object"}
    })];
    let mut boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    let order = boundary.sections.len();
    boundary
        .sections
        .push(protocol::items::InjectedContextSection {
            id: Some(format!("{}:{order}", boundary.id)),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(order as u32),
            label: "Tools".to_string(),
            text: serde_json::to_string_pretty(&compact_tools).expect("serialize compact tools"),
            structured: Some(protocol::protocol::InitContextStructured::Tools {
                tools: crate::session::tool_facts(&compact_tools),
            }),
        });
    let completed = |item| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            completed(fresh.initialization_display_item.clone()),
            completed(boundary.clone()),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }
    let later_tools = vec![serde_json::json!({
        "type": "function",
        "name": "later_tool",
        "description": "present after compaction",
        "strict": false,
        "parameters": {"type": "object"}
    })];

    session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &later_tools,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("persisted compaction tools should remain canonical");

    let displayed_boundary = session
        .live_display_snapshot()
        .await
        .items
        .into_iter()
        .find_map(|item| match item.as_ref() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if event.item.id() == boundary.id =>
            {
                Some(event.item.clone())
            }
            _ => None,
        })
        .expect("canonical boundary");
    assert!(matches!(
        displayed_boundary,
        TurnItem::InjectedContext(context)
            if context.sections.iter().any(|section|
                section.kind == "tools"
                    && section.text.contains("compact_tool")
                    && !section.text.contains("later_tool"))
    ));
}

#[tokio::test]
async fn embedded_compaction_tools_fail_closed_when_sections_are_duplicated() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let compact_tools = vec![serde_json::json!({
        "type": "function",
        "name": "compact_tool",
        "description": "present at compaction",
        "strict": false,
        "parameters": {"type": "object"}
    })];
    let mut boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    let order = boundary.sections.len();
    let tool_section = protocol::items::InjectedContextSection {
        id: Some(format!("{}:{order}", boundary.id)),
        kind: "tools".to_string(),
        channel: Some("developer".to_string()),
        placement: Some("compactionBoundary".to_string()),
        order: Some(order as u32),
        label: "Tools".to_string(),
        text: serde_json::to_string_pretty(&compact_tools).expect("serialize compact tools"),
        structured: Some(protocol::protocol::InitContextStructured::Tools {
            tools: crate::session::tool_facts(&compact_tools),
        }),
    };
    boundary.sections.push(tool_section.clone());
    let mut duplicate = tool_section;
    let duplicate_order = boundary.sections.len();
    duplicate.id = Some(format!("{}:{duplicate_order}", boundary.id));
    duplicate.order = Some(duplicate_order as u32);
    boundary.sections.push(duplicate);
    let completed = |item| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            completed(fresh.initialization_display_item.clone()),
            completed(boundary),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &[serde_json::json!({
                "type": "function",
                "name": "later_tool",
                "parameters": {"type": "object"}
            })],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("duplicate persisted Tools sections must fail closed");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("duplicate Tools sections")
    ));
}

#[tokio::test]
async fn embedded_compaction_tools_fail_closed_when_boundary_reason_is_invalid() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let compact_tools = vec![serde_json::json!({
        "type": "function",
        "name": "compact_tool",
        "parameters": {"type": "object"}
    })];
    let mut boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    boundary.injection_reason = Some("initialization".to_string());
    let order = boundary.sections.len();
    boundary
        .sections
        .push(protocol::items::InjectedContextSection {
            id: Some(format!("{}:{order}", boundary.id)),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(order as u32),
            label: "Tools".to_string(),
            text: serde_json::to_string_pretty(&compact_tools).expect("serialize compact tools"),
            structured: Some(protocol::protocol::InitContextStructured::Tools {
                tools: crate::session::tool_facts(&compact_tools),
            }),
        });
    let completed = |item| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            completed(fresh.initialization_display_item.clone()),
            completed(boundary),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &[serde_json::json!({
                "type": "function",
                "name": "later_tool",
                "parameters": {"type": "object"}
            })],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("invalid persisted compaction reason must fail closed");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("invalid canonical audit metadata")
    ));
}

#[tokio::test]
async fn prepared_compaction_boundary_tools_fail_closed_when_reason_is_invalid() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let mut fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let compact_tools = vec![serde_json::json!({
        "type": "function",
        "name": "compact_tool",
        "parameters": {"type": "object"}
    })];
    let mut boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    boundary.injection_reason = None;
    let order = boundary.sections.len();
    boundary
        .sections
        .push(protocol::items::InjectedContextSection {
            id: Some(format!("{}:{order}", boundary.id)),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(order as u32),
            label: "Tools".to_string(),
            text: serde_json::to_string_pretty(&compact_tools).expect("serialize compact tools"),
            structured: Some(protocol::protocol::InitContextStructured::Tools {
                tools: crate::session::tool_facts(&compact_tools),
            }),
        });
    let snapshot = fresh
        .reference_context_item
        .init_context_snapshot
        .as_mut()
        .expect("compact reference snapshot");
    snapshot.prepared_display_item = Some(boundary.clone());
    if let Some(assembly) = snapshot.assembly.as_mut() {
        assembly.injection_reason = boundary.injection_reason.clone();
        assembly.sections = boundary.sections.clone();
    }
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &[serde_json::json!({
                "type": "function",
                "name": "later_tool",
                "parameters": {"type": "object"}
            })],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("invalid prepared compaction reason must fail closed");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("invalid canonical audit metadata")
    ));
}

#[tokio::test]
async fn prepared_compaction_boundary_tools_fail_closed_when_matching_fact_is_malformed() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let mut fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let compact_tools = vec![serde_json::json!({
        "type": "function",
        "name": "compact_tool",
        "parameters": {"type": "object"}
    })];
    let mut boundary = legacy_boundary_from_initialization(&fresh.initialization_display_item);
    let order = boundary.sections.len();
    boundary
        .sections
        .push(protocol::items::InjectedContextSection {
            id: Some(format!("{}:{order}", boundary.id)),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(order as u32),
            label: "Tools".to_string(),
            text: "[".to_string(),
            structured: Some(protocol::protocol::InitContextStructured::Tools {
                tools: crate::session::tool_facts(&compact_tools),
            }),
        });
    let snapshot = fresh
        .reference_context_item
        .init_context_snapshot
        .as_mut()
        .expect("compact reference snapshot");
    snapshot.prepared_display_item = Some(boundary.clone());
    if let Some(assembly) = snapshot.assembly.as_mut() {
        assembly.injection_reason = boundary.injection_reason.clone();
        assembly.sections = boundary.sections.clone();
    }
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: TurnItem::InjectedContext(boundary),
                completed_at_ms: 1,
            })),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &compact_tools,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("matching malformed compaction Tools facts must fail closed");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("invalid canonical Tools audit data")
    ));
}

#[tokio::test]
async fn post_compact_tools_fail_closed_when_rollout_lineage_is_incomplete() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    session
        .persist_rollout_items(&[
            RolloutItem::TurnContext(fresh.reference_context_item.clone()),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: TurnItem::InjectedContext(legacy_boundary_from_initialization(
                    &fresh.initialization_display_item,
                )),
                completed_at_ms: 1,
            })),
        ])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(fresh.reference_context_item));
    }
    let base_name = rollout_path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("rollout file name");
    let manifest_path = rollout::segment_manifest_path_for_rollout(&rollout_path);
    tokio::fs::write(
        manifest_path,
        serde_json::json!({
            "version": 1,
            "thread_id": session.conversation_id,
            "head": "missing-segment.jsonl",
            "segments": [base_name, "missing-segment.jsonl"],
            "updated_at": "2026-10-26T00:00:00Z"
        })
        .to_string(),
    )
    .await
    .expect("write incomplete segment manifest");
    let prepared_tools = vec![serde_json::json!({
        "type": "function",
        "name": "exec",
        "description": "execute",
        "strict": false,
        "parameters": {"type": "object"}
    })];

    let error = session
        .persist_initial_tools_before_dispatch(
            &turn_context,
            &prepared_tools,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect_err("incomplete durable lineage must block canonical repair");

    assert!(matches!(
        error,
        ProtocolErr::DurableCheckpointFailed(message)
            if message.contains("complete rollout lineage segment")
                && message.contains("missing-segment.jsonl")
    ));
    assert!(
        session
            .live_display_snapshot()
            .await
            .items
            .iter()
            .any(|item| matches!(
                item.as_ref(),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                    if matches!(
                        &event.item,
                        TurnItem::InjectedContext(context)
                            if context.kind
                                == Some(protocol::items::InjectedContextKind::CompactionBoundary)
                    )
            ))
    );
}

#[tokio::test]
async fn legacy_init_snapshot_establishes_stable_tool_audit_identity() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    {
        let mut state = session.state.lock().await;
        let mut legacy_reference = state
            .reference_context_item()
            .expect("prepared reference context");
        let snapshot = legacy_reference
            .init_context_snapshot
            .as_mut()
            .expect("init context snapshot");
        snapshot.developer_sections = vec![
            "# Skills\n- exact legacy skill text".to_string(),
            "# Agent Role\nexact legacy role text".to_string(),
        ];
        snapshot.contextual_user_sections =
            vec!["# Instructions for /legacy\nexact legacy user text".to_string()];
        snapshot.prepared_display_item = None;
        snapshot.assembly = None;
        state.set_reference_context_item(Some(legacy_reference));
    }
    let prepared_tools = vec![serde_json::json!({
        "type": "function",
        "name": "legacy_example",
        "description": "legacy example",
        "strict": false,
        "parameters": {"type": "object"}
    })];
    let cancellation_token = tokio_util::sync::CancellationToken::new();

    session
        .persist_initial_tools_before_dispatch(&turn_context, &prepared_tools, &cancellation_token)
        .await
        .expect("legacy snapshot should establish a stable tool audit identity");
    let first = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .and_then(|snapshot| snapshot.prepared_display_item)
        .expect("prepared display identity");
    assert_eq!(
        first.kind,
        Some(protocol::items::InjectedContextKind::Initialization)
    );
    assert_eq!(first.title, "Initialization Context");
    assert_eq!(
        first.preview,
        "3 context sections and 1 tool specifications captured at initialization"
    );
    assert_eq!(first.sections.len(), 4);
    assert_eq!(first.sections[0].channel.as_deref(), Some("developer"));
    assert_eq!(
        first.sections[0].text,
        "# Skills\n- exact legacy skill text"
    );
    assert!(first.sections[0].structured.is_none());
    assert_eq!(first.sections[1].channel.as_deref(), Some("developer"));
    assert_eq!(
        first.sections[1].text,
        "# Agent Role\nexact legacy role text"
    );
    assert!(first.sections[1].structured.is_none());
    assert_eq!(first.sections[2].channel.as_deref(), Some("user"));
    assert_eq!(
        first.sections[2].text,
        "# Instructions for /legacy\nexact legacy user text"
    );
    assert!(first.sections[2].structured.is_none());
    assert_eq!(first.sections[3].channel.as_deref(), Some("developer"));
    assert_eq!(
        first.sections[3].text,
        serde_json::to_string_pretty(&prepared_tools).expect("serialize prepared tools")
    );
    for (order, section) in first.sections.iter().enumerate() {
        assert_eq!(section.order, Some(order as u32));
        assert_eq!(
            section.id.as_deref(),
            Some(format!("{}:{order}", first.id).as_str())
        );
        assert_eq!(section.placement.as_deref(), Some("initialContext"));
    }
    assert_eq!(first.sections[0].kind, "other");
    assert_eq!(first.sections[1].kind, "other");
    assert_eq!(first.sections[2].kind, "other");
    assert_eq!(first.sections[3].kind, "tools");
    assert!(matches!(
        first.sections[3].structured,
        Some(protocol::protocol::InitContextStructured::Tools { .. })
    ));
    let first_display_items = session.live_display_snapshot().await.items;
    let first_matching_facts = first_display_items
        .iter()
        .filter(|item| {
            matches!(
                item.as_ref(),
                protocol::protocol::RolloutItem::EventMsg(
                    protocol::protocol::EventMsg::ItemCompleted(event)
                ) if event.item.id() == first.id
            )
        })
        .count();
    assert_eq!(first_matching_facts, 1);

    session
        .persist_initial_tools_before_dispatch(&turn_context, &prepared_tools, &cancellation_token)
        .await
        .expect("the persisted legacy migration fact should be reusable");
    let second = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .and_then(|snapshot| snapshot.prepared_display_item)
        .expect("reused prepared display identity");
    assert_eq!(second, first);
    let second_display_items = session.live_display_snapshot().await.items;
    let second_matching_facts = second_display_items
        .iter()
        .filter(|item| {
            matches!(
                item.as_ref(),
                protocol::protocol::RolloutItem::EventMsg(
                    protocol::protocol::EventMsg::ItemCompleted(event)
                ) if event.item.id() == second.id
            )
        })
        .count();
    assert_eq!(second_matching_facts, 1);
    assert_eq!(second_display_items.len(), first_display_items.len());
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn repeated_initial_tool_persistence_reuses_one_canonical_tools_section() {
    let (mut session, mut turn_context) = make_session_and_context().await;
    let mut skills = SkillLoadOutcome::default();
    skills.skills.push(SkillMetadata {
        name: "fresh-skill".to_string(),
        description: "fresh typed skill".to_string(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: test_path_buf("/tmp/fresh-skill/SKILL.md").abs(),
        scope: protocol::protocol::SkillScope::Repo,
    });
    turn_context.turn_skills = TurnSkillsContext::new(Arc::new(skills));
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let initial_snapshot = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .expect("fresh initial context snapshot");
    let initial_display = initial_snapshot
        .prepared_display_item
        .expect("fresh prepared display");
    let initial_skills = initial_display
        .sections
        .iter()
        .filter(|section| section.kind == "skills")
        .cloned()
        .collect::<Vec<_>>();
    let [expected_skill] = initial_skills.as_slice() else {
        panic!("fresh display must contain exactly one Skills section");
    };
    assert!(expected_skill.text.contains("fresh-skill"));
    assert!(matches!(
        expected_skill.structured,
        Some(protocol::protocol::InitContextStructured::Skills(_))
    ));
    let cancellation_token = tokio_util::sync::CancellationToken::new();

    for name in ["first", "later-sampling", "retry"] {
        let prepared_tools = vec![serde_json::json!({
            "type": "function",
            "name": name,
            "description": name,
            "strict": false,
            "parameters": {"type": "object"}
        })];
        session
            .persist_initial_tools_before_dispatch(
                &turn_context,
                &prepared_tools,
                &cancellation_token,
            )
            .await
            .expect("persist or reuse the canonical initialization fact");
    }

    let display_items = session.display_rollout_items.lock().await;
    let completed_contexts = display_items
        .stored_items()
        .filter_map(|item| match item {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
                TurnItem::InjectedContext(context)
                    if context.kind
                        == Some(protocol::items::InjectedContextKind::Initialization) =>
                {
                    Some(context)
                }
                _ => None,
            },
            _ => None,
        })
        .cloned()
        .collect::<Vec<_>>();
    drop(display_items);
    assert_eq!(
        completed_contexts.len(),
        1,
        "repeated sampling and retry must not duplicate ItemCompleted"
    );
    let completed_tools = completed_contexts[0]
        .sections
        .iter()
        .filter(|section| section.kind == "tools")
        .collect::<Vec<_>>();
    let [completed_tool] = completed_tools.as_slice() else {
        panic!("ItemCompleted must contain exactly one Tools section");
    };
    assert!(
        completed_tool.text.contains("\"name\": \"first\""),
        "the first initialization capture remains canonical"
    );

    let snapshot = session
        .reference_context_item()
        .await
        .and_then(|item| item.init_context_snapshot)
        .expect("tools-updated reference snapshot");
    let prepared = snapshot
        .prepared_display_item
        .expect("canonical prepared display");
    assert_eq!(prepared.id, completed_contexts[0].id);
    let prepared_skills = prepared
        .sections
        .iter()
        .filter(|section| section.kind == "skills")
        .collect::<Vec<_>>();
    let [prepared_skill] = prepared_skills.as_slice() else {
        panic!("prepared display must contain exactly one Skills section");
    };
    assert_eq!(*prepared_skill, expected_skill);
    let completed_skills = completed_contexts[0]
        .sections
        .iter()
        .filter(|section| section.kind == "skills")
        .collect::<Vec<_>>();
    let [completed_skill] = completed_skills.as_slice() else {
        panic!("completed display must contain exactly one Skills section");
    };
    assert_eq!(*completed_skill, expected_skill);
    let prepared_tools = prepared
        .sections
        .iter()
        .filter(|section| section.kind == "tools")
        .collect::<Vec<_>>();
    let [prepared_tool] = prepared_tools.as_slice() else {
        panic!("prepared display must contain exactly one Tools section");
    };
    let assembly = snapshot
        .assembly
        .expect("canonical injected context envelope");
    // The envelope only carries identity; the canonical prepared/display
    // contexts above own the single section copy.
    assert_eq!(assembly.id, prepared.id);
    assert_eq!(assembly.injection_reason, prepared.injection_reason);
    assert!(assembly.sections.is_empty());
    assert_eq!(*prepared_tool, *completed_tool);
}

#[tokio::test]
async fn resumed_history_recovers_reference_context_without_full_initial_context() {
    let (session, turn_context) = make_session_and_context().await;
    let (rollout_items, expected) = sample_rollout(&session, &turn_context).await;

    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: ThreadId::default(),
            history: rollout_items,
            rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
        }))
        .await;

    let history_before_seed = session.state.lock().await.clone_history();
    assert_eq!(expected, history_before_seed.raw_items());

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    let history_after_seed = session.clone_history().await;
    assert_eq!(expected, &history_after_seed.raw_items()[..expected.len()]);
    let appended_items = &history_after_seed.raw_items()[expected.len()..];
    let full_initial_context = session.build_initial_context(&turn_context).await;
    assert_ne!(
        appended_items, full_initial_context,
        "ordinary resume baseline recovery must not append full Init Context"
    );
    assert!(
        session.reference_context_item().await.is_some(),
        "ordinary resume baseline recovery should install a fresh reference context"
    );

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    let history_after_second_seed = session.clone_history().await;
    assert_eq!(
        history_after_seed.raw_items(),
        history_after_second_seed.raw_items()
    );
}

#[tokio::test]
async fn record_initial_history_seeds_token_info_from_rollout() {
    let (session, turn_context) = make_session_and_context().await;
    let (mut rollout_items, _expected) = sample_rollout(&session, &turn_context).await;

    let info1 = TokenUsageInfo {
        total_token_usage: TokenUsage {
            input_tokens: 10,
            cached_input_tokens: 0,
            output_tokens: 20,
            reasoning_output_tokens: 0,
            total_tokens: 30,
        },
        last_token_usage: TokenUsage {
            input_tokens: 3,
            cached_input_tokens: 0,
            output_tokens: 4,
            reasoning_output_tokens: 0,
            total_tokens: 7,
        },
        model_context_window: Some(1_000),
    };
    let info2 = TokenUsageInfo {
        total_token_usage: TokenUsage {
            input_tokens: 100,
            cached_input_tokens: 50,
            output_tokens: 200,
            reasoning_output_tokens: 25,
            total_tokens: 375,
        },
        last_token_usage: TokenUsage {
            input_tokens: 10,
            cached_input_tokens: 0,
            output_tokens: 20,
            reasoning_output_tokens: 5,
            total_tokens: 35,
        },
        model_context_window: Some(2_000),
    };

    rollout_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(
        TokenCountEvent {
            cache_usage: None,
            info: Some(info1),
            rate_limits: None,
        },
    )));
    rollout_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(
        TokenCountEvent {
            cache_usage: None,
            info: None,
            rate_limits: None,
        },
    )));
    rollout_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(
        TokenCountEvent {
            cache_usage: None,
            info: Some(info2.clone()),
            rate_limits: None,
        },
    )));
    rollout_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(
        TokenCountEvent {
            cache_usage: None,
            info: None,
            rate_limits: None,
        },
    )));

    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: ThreadId::default(),
            history: rollout_items,
            rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
        }))
        .await;

    let actual = session.state.lock().await.token_info();
    assert_eq!(actual, Some(info2));
}

#[tokio::test]
async fn thread_context_usage_recomputes_after_resume_without_persisted_snapshot() {
    let (session, turn_context) = make_session_and_context().await;
    let (mut rollout_items, _expected) = sample_rollout(&session, &turn_context).await;
    // `sample_rollout` appends the post-compaction response items directly after
    // the compact checkpoint. Real rollouts have a turn boundary there, and the
    // resumed compact-window derivation counts contiguous response items until
    // the next non-response item; without the boundary every later assistant
    // message would be classified as compacted history.
    let last_compact_index = rollout_items
        .iter()
        .rposition(|item| matches!(item, RolloutItem::Compacted(_)))
        .expect("sample rollout should contain a compaction checkpoint");
    rollout_items.insert(
        last_compact_index + 1,
        RolloutItem::EventMsg(EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
            turn_id: "resumed-after-compact-turn".to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
    );
    rollout_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(
        TokenCountEvent {
            cache_usage: None,
            info: Some(TokenUsageInfo {
                total_token_usage: TokenUsage {
                    input_tokens: 100,
                    cached_input_tokens: 50,
                    output_tokens: 200,
                    reasoning_output_tokens: 25,
                    total_tokens: 375,
                },
                last_token_usage: TokenUsage {
                    input_tokens: 10,
                    cached_input_tokens: 0,
                    output_tokens: 20,
                    reasoning_output_tokens: 5,
                    total_tokens: 35,
                },
                model_context_window: Some(1_000),
            }),
            rate_limits: None,
        },
    )));

    assert!(
        rollout_items.iter().all(|item| !matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(_))
        )),
        "test history should reproduce rollouts without persisted context usage"
    );

    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: ThreadId::default(),
            history: rollout_items,
            rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
        }))
        .await;

    let usage = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");

    assert_eq!(session.state.lock().await.server_reasoning_coverage(), None);
    assert_eq!(usage.budget_tokens, Some(35));
    assert_eq!(usage.budget_context_window, Some(1_000));
    assert_eq!(usage.budget_used_percent, Some(3));
    assert!(usage.total_bytes > 0);
    assert!(usage.categories.user_messages > 0);
    assert!(usage.categories.llm_messages > 0);
}

#[tokio::test]
async fn usage_snapshot_copies_token_and_conditionally_builds_context_under_one_read() {
    let (session, turn_context) = make_session_and_context().await;
    let item = user_message("usage snapshot message");
    session
        .record_into_history(std::slice::from_ref(&item), &turn_context)
        .await;
    let without_token = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::IncludeIfTokenUsagePresent)
        .await;
    assert_eq!(without_token.token_usage, None);
    assert_eq!(without_token.context_usage, None);

    let token_info = TokenUsageInfo {
        total_token_usage: TokenUsage {
            input_tokens: 100,
            cached_input_tokens: 25,
            output_tokens: 50,
            reasoning_output_tokens: 10,
            total_tokens: 160,
        },
        last_token_usage: TokenUsage {
            input_tokens: 20,
            cached_input_tokens: 5,
            output_tokens: 10,
            reasoning_output_tokens: 2,
            total_tokens: 32,
        },
        model_context_window: Some(1_000),
    };
    session
        .state
        .lock()
        .await
        .set_token_info(Some(token_info.clone()));

    let token_only = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Exclude)
        .await;
    assert_eq!(token_only.token_usage, Some(token_info.clone()));
    assert_eq!(token_only.context_usage, None);

    let complete = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await;
    assert_eq!(complete.token_usage, Some(token_info));
    assert!(
        complete
            .context_usage
            .expect("requested context usage")
            .categories
            .user_messages
            > 0
    );
}

/// Reads the cache hit counter for the current session state.
async fn context_usage_cache_hits(session: &Session) -> u64 {
    session
        .state
        .lock()
        .await
        .context_usage_cache
        .as_ref()
        .map(|entry| entry.hits)
        .unwrap_or(0)
}

/// Two reads of an unchanged state must be identical, and only the first may
/// build. The hit counter is the test-only proof that the second read reused
/// the entry instead of recomputing it.
#[tokio::test]
async fn context_usage_is_reused_for_an_unchanged_state() {
    let (session, turn_context) = make_session_and_context().await;
    let item = user_message("cache equivalence message");
    session
        .record_into_history(std::slice::from_ref(&item), &turn_context)
        .await;

    let first = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await;
    assert_eq!(
        context_usage_cache_hits(&session).await,
        0,
        "first read builds"
    );

    let second = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await;
    assert_eq!(
        context_usage_cache_hits(&session).await,
        1,
        "second read of an unchanged state must reuse the entry"
    );
    assert_eq!(first.token_usage, second.token_usage);
    assert_eq!(
        first.context_usage, second.context_usage,
        "a cache hit must be field-for-field identical"
    );
}

/// Every mutation that can change a projection input must invalidate the entry.
/// Each case asserts both "did not reuse the stale entry" and "result is right".
#[tokio::test]
async fn context_usage_cache_invalidates_on_every_projection_input() {
    use protocol::protocol::ThreadSkill;
    use protocol::protocol::ThreadSkillKind;

    let (session, turn_context) = make_session_and_context().await;
    let item = user_message("invalidation matrix seed");
    session
        .record_into_history(std::slice::from_ref(&item), &turn_context)
        .await;

    // Warm the cache and record the baseline.
    let baseline = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    assert!(baseline.categories.user_messages > 0);

    // A rebuild always publishes a fresh entry whose hit counter is 0, so
    // "0 hits" after a mutation is exactly the proof that it rebuilt.
    async fn assert_rebuilt(
        session: &Session,
        label: &str,
    ) -> protocol::protocol::ThreadContextUsage {
        let after = session
            .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
            .await
            .context_usage
            .expect("context usage");
        assert_eq!(
            context_usage_cache_hits(session).await,
            0,
            "{label}: a mutation must invalidate the cache entry"
        );
        after
    }

    // 1. Append (`record_prepared` does not bump `history_version`).
    let extra = user_message("appended message that must invalidate");
    session
        .record_into_history(std::slice::from_ref(&extra), &turn_context)
        .await;
    let appended = assert_rebuilt(&session, "append").await;
    assert!(
        appended.categories.user_messages > baseline.categories.user_messages,
        "appended content must be reflected"
    );

    // 2. `replace`
    {
        let mut state = session.state.lock().await;
        let replacement = vec![user_message("replacement history")];
        state.history.replace(replacement);
    }
    let replaced = assert_rebuilt(&session, "replace").await;
    assert!(replaced.categories.user_messages > 0);
    assert!(
        replaced.categories.user_messages < appended.categories.user_messages,
        "replacement dropped the accumulated messages"
    );

    // 3. `remove_last_item`
    {
        let mut state = session.state.lock().await;
        let with_extra = vec![user_message("first"), user_message("second")];
        state.history.replace(with_extra);
        assert!(state.history.remove_last_item());
    }
    let removed = assert_rebuilt(&session, "remove_last_item").await;
    assert!(removed.categories.user_messages > 0);

    // 4. `replace_last_turn_images` (in-place rewrite of the last turn).
    {
        let mut state = session.state.lock().await;
        let image_item = ResponseItem::FunctionCallOutput {
            call_id: "call-image".to_string(),
            output: protocol::models::FunctionCallOutputPayload::from_content_items(vec![
                protocol::models::FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/png;base64,AAAA".to_string(),
                    detail: None,
                },
            ]),
        };
        state
            .history
            .replace(vec![user_message("with image"), image_item]);
        assert!(
            state.history.replace_last_turn_images("[image omitted]"),
            "the fixture must actually contain a replaceable image"
        );
    }
    let _ = assert_rebuilt(&session, "replace_last_turn_images").await;

    // 5. token info (`update_token_info` / `set_token_info`).
    {
        let mut state = session.state.lock().await;
        state.history.set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 4_242,
                ..Default::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 424,
                ..Default::default()
            },
            model_context_window: Some(10_000),
        }));
    }
    let token_updated = assert_rebuilt(&session, "token info").await;
    // The budget observation is the coverage-aware estimate, not the raw
    // `total_token_usage`; it must agree with a direct estimate of this state.
    let expected_estimate = {
        let state = session.state.lock().await;
        state.compact_token_usage_estimate(true)
    };
    assert_eq!(
        token_updated.budget_tokens,
        Some(expected_estimate.total_tokens),
        "the budget observation comes from the new token info"
    );
    assert!(
        token_updated.budget_tokens != baseline.budget_tokens,
        "the new token info must change the observation"
    );
    assert_eq!(token_updated.budget_context_window, Some(10_000));

    // 6. thread skills
    {
        let mut state = session.state.lock().await;
        state.set_thread_skills(vec![ThreadSkill {
            name: "cache-matrix-skill".to_string(),
            path: "/skills/cache-matrix".to_string(),
            kind: ThreadSkillKind::Explicit,
        }]);
    }
    let _ = assert_rebuilt(&session, "thread skills").await;

    // 7. registered tool metadata bytes
    {
        let mut state = session.state.lock().await;
        state
            .history
            .set_registered_tool_metadata_bytes(Some(12_345));
    }
    let tools_updated = assert_rebuilt(&session, "registered tool metadata").await;
    assert_eq!(tools_updated.categories.tools_metadata, 12_345);

    // 8. reasoning replay flip (changes how reasoning bytes are estimated).
    {
        let mut state = session.state.lock().await;
        state.history.set_reasoning_content_replay(true);
    }
    let _ = assert_rebuilt(&session, "reasoning replay").await;

    // 9. `compact_window_start` (part of the cache key, not of the history).
    {
        let mut state = session.state.lock().await;
        state.set_compact_window_start_for_test(Some(0));
    }
    let _ = assert_rebuilt(&session, "compact window start").await;

    // 10. `server_reasoning_included` (part of the cache key, not of the history).
    {
        let mut state = session.state.lock().await;
        state.set_server_reasoning_coverage(Some(true));
    }
    let _ = assert_rebuilt(&session, "server reasoning included").await;

    // A final read with no mutation must hit again.
    let before_hit = context_usage_cache_hits(&session).await;
    let _ = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await;
    assert_eq!(
        context_usage_cache_hits(&session).await,
        before_hit + 1,
        "an unchanged state must still hit after the matrix"
    );
}

#[tokio::test]
async fn thread_context_usage_counts_compaction_summary_as_compact() {
    let (session, turn_context) = make_session_and_context().await;
    let summary = format!(
        "{}\nThe earlier conversation was compacted into this summary.",
        crate::compact::SUMMARY_PREFIX
    );
    let item = user_message(&summary);
    session
        .record_into_history(std::slice::from_ref(&item), &turn_context)
        .await;

    let usage = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");

    assert!(usage.categories.compact > 0);
    assert_eq!(usage.categories.user_messages, 0);
}

#[tokio::test]
async fn thread_context_usage_ignores_legacy_compaction_replacement_seed() {
    let (session, _turn_context) = make_session_and_context().await;
    let user_item = user_message("recent user message");
    let compact_seed = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "compact final output seed".to_string(),
        }],
        phase: None,
    };
    let replacement_history = vec![user_item, compact_seed.clone()];

    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: ThreadId::default(),
            history: vec![RolloutItem::Compacted(CompactedItem {
                message: "compact final output seed".to_string(),
                replacement_history: Some(replacement_history),
                visible_replacement_history_len: None,
            })],
            rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
        }))
        .await;

    let compact_seed_bytes =
        context_manager::estimate_response_item_model_visible_bytes(&compact_seed);
    let usage = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");

    assert_eq!(usage.categories.compact, compact_seed_bytes);
    assert_eq!(usage.categories.llm_messages, 0);
    assert_eq!(usage.categories.user_messages, 0);
}

#[tokio::test]
async fn recompute_token_usage_uses_session_base_instructions() {
    let (session, turn_context) = make_session_and_context().await;

    let override_instructions = "SESSION_OVERRIDE_INSTRUCTIONS_ONLY".repeat(120);
    {
        let mut state = session.state.lock().await;
        state.session_configuration.base_instructions = override_instructions.clone();
    }

    let item = user_message("hello");
    session
        .record_into_history(std::slice::from_ref(&item), &turn_context)
        .await;

    let history = session.clone_history().await;
    let session_base_instructions = BaseInstructions {
        text: override_instructions,
    };
    let expected_tokens = history
        .estimate_token_count_with_base_instructions(&session_base_instructions)
        .expect("estimate with session base instructions");
    let model_estimated_tokens = history
        .estimate_token_count_with_base_instructions(&BaseInstructions {
            text: turn_context.model_info.get_model_instructions(
                turn_context.personality.or(turn_context.config.personality),
            ),
        })
        .expect("estimate with model instructions");
    assert_ne!(expected_tokens, model_estimated_tokens);

    session.recompute_token_usage(&turn_context).await;

    let actual_tokens = session
        .state
        .lock()
        .await
        .token_info()
        .expect("token info")
        .last_token_usage
        .total_tokens;
    assert_eq!(actual_tokens, expected_tokens.max(0));
}

#[tokio::test]
async fn recompute_token_usage_updates_model_context_window() {
    let (session, mut turn_context) = make_session_and_context().await;

    {
        let mut state = session.state.lock().await;
        state.set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage::default(),
            last_token_usage: TokenUsage::default(),
            model_context_window: Some(258_400),
        }));
    }

    turn_context.model_info.context_window = Some(128_000);

    session.recompute_token_usage(&turn_context).await;

    let actual = session.state.lock().await.token_info().expect("token info");
    assert_eq!(actual.model_context_window, Some(128_000));
}

#[tokio::test]
#[serial(auto_compact_test_hook)]
async fn pre_sampling_compact_reads_previous_successful_reasoning_pair() {
    let (session, mut turn_context) = Box::pin(make_session_and_context()).await;
    force_auto_compact_trigger(&mut turn_context);
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
    session.record_token_usage_info(
        &turn_context, Some(&TokenUsage { total_tokens: 100, ..Default::default() }), Some(true),
    ).await;
    let seen = Arc::new(AtomicUsize::new(0));
    let hook_seen = Arc::clone(&seen);
    let key = auto_compact_hook_session_key(&session);
    let turn_id = turn_context.sub_id.clone();
    let _hook = crate::session::turn::set_auto_compact_test_hook(Arc::new(
        move |session, context, _, _| {
            if !is_auto_compact_hook_target(session, context, key, &turn_id) {
                return None;
            }
            assert!(session.state.try_lock().unwrap().server_reasoning_included());
            hook_seen.fetch_add(1, AtomicOrdering::SeqCst);
            Some(Ok(false))
        },
    ));
    Box::pin(crate::session::turn::run_turn(
        Arc::clone(&session), Arc::clone(&turn_context),
        Arc::clone(&turn_context.extension_data),
        vec![UserInput::Text { text: "next turn".into(), text_elements: Vec::new() }],
        false,
        Some(Box::new(ScriptedTurnClient {
            responses: VecDeque::from([ScriptedTurnResponse::Events(vec![
                model_service_api::ModelResponseEvent::Completed {
                    response_id: "absent".into(), source_usage: Default::default(),
                    token_usage: Some(TokenUsage { total_tokens: 10, ..Default::default() }),
                    end_turn: Some(true),
                },
            ])]),
            request_count: Arc::new(AtomicUsize::new(0)),
            request_inputs: None, request_base_instructions: None,
            response_processed_ids: None, provider: Some(turn_context.config.model_provider_id.clone()),
        })),
        CancellationToken::new(),
    )).await;
    assert!(seen.load(AtomicOrdering::SeqCst) > 0);
    assert!(!session.state.lock().await.server_reasoning_included());
}

#[tokio::test(start_paused = true)]
async fn reasoning_header_failed_and_cancelled_attempts_preserve_local_baseline() {
    for compact in [false, true] {
        for cancelled in [false, true] {
            let (session, turn_context) = Box::pin(make_session_and_context()).await;
            let session = Arc::new(session);
            let turn_context = Arc::new(turn_context);
            let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
            session.replace_history_for_test(vec![
                ResponseItem::Reasoning {
                    id: "old".into(), summary: vec![], content: None,
                    encrypted_content: Some("x".repeat(900)),
                },
                test_user_message("old user"),
            ], None).await;
            Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
            session.recompute_token_usage(&turn_context).await;
            let before = session.compact_token_usage_estimate(&turn_context).await;
            let cancellation_token = CancellationToken::new();
            let failed_response = if cancelled {
                ScriptedTurnResponse::CancelAfterReasoningHeader(cancellation_token.clone())
            } else {
                ScriptedTurnResponse::Stream(vec![
                    Ok(model_service_api::ModelResponseEvent::ServerReasoningIncluded { included: true }),
                    Err(model_service_api::ModelRequestError::new("disconnected")),
                ])
            };
            let request_count = Arc::new(AtomicUsize::new(0));
            let mut client = ScriptedTurnClient {
                responses: VecDeque::from([
                    failed_response,
                    ScriptedTurnResponse::Completed,
                ]),
                request_count: Arc::clone(&request_count),
                request_inputs: None, request_base_instructions: None,
                response_processed_ids: None, provider: None,
            };
            if compact {
                assert!(Box::pin(crate::compact::run_isolated_compact_sampling(
                    session.as_ref(), turn_context.as_ref(), &mut client, None,
                    Vec::new(), "failed:summary", &cancellation_token,
                )).await.is_err());
            } else {
                let result = Box::pin(crate::session::turn::run_sampling_request(
                    crate::session::turn::SamplingRequest {
                        tool_inputs_override: Some(test_tool_inputs(
                            Arc::clone(&session), Arc::clone(&turn_context),
                        )),
                        sess: Arc::clone(&session), turn_context: Arc::clone(&turn_context),
                        turn_store: Arc::clone(&turn_context.extension_data),
                        turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
                        client_session: &mut client, turn_metadata_header: None,
                        input: Vec::new(),
                        cancellation_token: cancellation_token.clone(),
                        assistant_message_display_id: None,
                    },
                )).await;
                if cancelled {
                    assert!(matches!(result, Err(ProtocolErr::TurnAborted)), "{result:?}");
                } else {
                    assert!(result.is_ok(), "{result:?}");
                }
            }
            assert_eq!(request_count.load(AtomicOrdering::SeqCst),
                if !compact && !cancelled { 2 } else { 1 });
            assert_eq!(session.compact_token_usage_estimate(&turn_context).await, before);
            assert_eq!(cancellation_token.is_cancelled(), cancelled);
        }
    }
}

#[tokio::test]
async fn reasoning_coverage_is_attempt_local_in_regular_and_compact_streams() {
    for compact in [false, true] {
        let (session, turn_context) = Box::pin(make_session_and_context()).await;
        let session = Arc::new(session);
        let turn_context = Arc::new(turn_context);
        let (session, turn_context) = Box::pin(with_test_persistence(session, turn_context)).await;
        let usage = TokenUsage { total_tokens: 100, ..Default::default() };
        for (header, completed_usage, expected) in [
            (Some(true), Some(usage.clone()), true),
            (Some(false), None, true),
            (None, Some(usage.clone()), false),
            (Some(true), None, false),
        ] {
            let mut events = Vec::new();
            if let Some(included) = header {
                events.push(model_service_api::ModelResponseEvent::ServerReasoningIncluded { included });
            }
            events.push(model_service_api::ModelResponseEvent::Completed {
                response_id: "coverage".into(),
                source_usage: Default::default(),
                token_usage: completed_usage,
                end_turn: Some(true),
            });
            let client = ScriptedTurnClient {
                responses: VecDeque::from([ScriptedTurnResponse::Events(events)]),
                request_count: Arc::new(AtomicUsize::new(0)),
                request_inputs: None,
                request_base_instructions: None,
                response_processed_ids: None,
                provider: Some(turn_context.config.model_provider_id.clone()),
            };
            if compact {
                let mut client = client;
                Box::pin(crate::compact::run_isolated_compact_sampling(
                    session.as_ref(), turn_context.as_ref(), &mut client, None,
                    vec![test_user_message("coverage")], "coverage:summary",
                    &CancellationToken::new(),
                )).await.expect("compact stream");
            } else {
                Box::pin(crate::session::turn::run_turn(
                    Arc::clone(&session), Arc::clone(&turn_context),
                    Arc::clone(&turn_context.extension_data),
                    vec![UserInput::Text { text: "coverage".into(), text_elements: Vec::new() }],
                    false, Some(Box::new(client)), CancellationToken::new(),
                )).await;
            }
            assert_eq!(session.state.lock().await.server_reasoning_included(), expected);
        }
    }
}

#[tokio::test]
async fn record_token_usage_info_pairs_coverage_only_with_successful_usage() {
    let (session, turn_context) = make_session_and_context().await;
    let usage = TokenUsage { total_tokens: 100, ..Default::default() };
    session.record_token_usage_info(&turn_context, Some(&usage), Some(true)).await;
    {
        let state = session.state.lock().await;
        assert!(state.server_reasoning_included());
        assert_eq!(state.token_info().unwrap().last_token_usage.total_tokens, 100);
    }
    session.record_token_usage_info(&turn_context, None, Some(false)).await;
    {
        let state = session.state.lock().await;
        assert!(state.server_reasoning_included());
        assert_eq!(state.token_info().unwrap().last_token_usage.total_tokens, 100);
    }
    // A successful attempt without evidence commits unknown coverage with its
    // baseline; a later no-usage completion cannot overwrite that observation.
    session.record_token_usage_info(&turn_context, Some(&usage), None).await;
    assert!(!session.state.lock().await.server_reasoning_included());
    assert_eq!(session.state.lock().await.server_reasoning_coverage(), None);
    session.record_token_usage_info(&turn_context, None, Some(true)).await;
    assert!(!session.state.lock().await.server_reasoning_included());
    assert_eq!(session.state.lock().await.server_reasoning_coverage(), None);
    session.record_token_usage_info(&turn_context, Some(&usage), Some(false)).await;
    assert_eq!(session.state.lock().await.server_reasoning_coverage(), Some(false));
    let estimate = session.compact_token_usage_estimate(&turn_context).await;
    let snapshot = session.usage_snapshot(
        thread_service_api::LiveThreadContextUsageMode::Include,
    ).await;
    let context = snapshot.context_usage.unwrap();
    let window = turn_context.model_context_window().unwrap();
    assert_eq!(context.budget_tokens, Some(estimate.total_tokens));
    assert_eq!(context.budget_context_window, Some(window));
    assert_eq!(context.budget_used_percent,
        Some(estimate.total_tokens.saturating_mul(100) / window));
}

#[tokio::test]
async fn record_token_usage_info_notifies_extension_contributors() {
    struct SessionTokenUsageMarker;
    struct ThreadTokenUsageMarker;

    #[derive(Debug, PartialEq, Eq)]
    struct RecordedTokenUsage {
        session_level_id: String,
        thread_level_id: String,
        turn_level_id: String,
        token_usage: TokenUsageInfo,
        saw_session_store: bool,
        saw_thread_store: bool,
    }

    struct TokenUsageRecorder {
        records: Arc<std::sync::Mutex<Vec<RecordedTokenUsage>>>,
    }

    impl extension_api::TokenUsageContributor for TokenUsageRecorder {
        fn on_token_usage(
            &self,
            session_store: &extension_api::ExtensionData,
            thread_store: &extension_api::ExtensionData,
            turn_store: &extension_api::ExtensionData,
            token_usage: &TokenUsageInfo,
        ) {
            self.records
                .lock()
                .expect("token usage records lock")
                .push(RecordedTokenUsage {
                    session_level_id: session_store.level_id().to_string(),
                    thread_level_id: thread_store.level_id().to_string(),
                    turn_level_id: turn_store.level_id().to_string(),
                    token_usage: token_usage.clone(),
                    saw_session_store: session_store.get::<SessionTokenUsageMarker>().is_some(),
                    saw_thread_store: thread_store.get::<ThreadTokenUsageMarker>().is_some(),
                });
        }
    }

    let (mut session, turn_context) = make_session_and_context().await;
    let records = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut builder = extension_api::ExtensionRegistryBuilder::<crate::config::Config>::new();
    builder.token_usage_contributor(Arc::new(TokenUsageRecorder {
        records: Arc::clone(&records),
    }));
    session.services.extensions = Arc::new(builder.build());
    session
        .services
        .session_extension_data
        .insert(SessionTokenUsageMarker);
    session
        .services
        .thread_extension_data
        .insert(ThreadTokenUsageMarker);

    let first_usage = TokenUsage {
        input_tokens: 10,
        cached_input_tokens: 2,
        output_tokens: 20,
        reasoning_output_tokens: 3,
        total_tokens: 33,
    };
    let second_usage = TokenUsage {
        input_tokens: 7,
        cached_input_tokens: 1,
        output_tokens: 8,
        reasoning_output_tokens: 5,
        total_tokens: 20,
    };

    session
        .record_token_usage_info(&turn_context, Some(&first_usage), None)
        .await;
    session
        .record_token_usage_info(&turn_context, Some(&second_usage), None)
        .await;

    let mut expected_total_usage = first_usage.clone();
    expected_total_usage.add_assign(&second_usage);
    let expected = vec![
        RecordedTokenUsage {
            session_level_id: session.session_id().to_string(),
            thread_level_id: session.conversation_id.to_string(),
            turn_level_id: turn_context.sub_id.clone(),
            token_usage: TokenUsageInfo {
                total_token_usage: first_usage.clone(),
                last_token_usage: first_usage,
                model_context_window: turn_context.model_context_window(),
            },
            saw_session_store: true,
            saw_thread_store: true,
        },
        RecordedTokenUsage {
            session_level_id: session.session_id().to_string(),
            thread_level_id: session.conversation_id.to_string(),
            turn_level_id: turn_context.sub_id.clone(),
            token_usage: TokenUsageInfo {
                total_token_usage: expected_total_usage,
                last_token_usage: second_usage,
                model_context_window: turn_context.model_context_window(),
            },
            saw_session_store: true,
            saw_thread_store: true,
        },
    ];
    let actual = records
        .lock()
        .expect("token usage records lock")
        .drain(..)
        .collect::<Vec<_>>();
    assert_eq!(expected, actual);
}

#[tokio::test]
async fn config_change_contributor_observes_effective_config_changes() {
    struct SessionConfigMarker;
    struct ThreadConfigMarker;

    #[derive(Debug, PartialEq)]
    struct RecordedConfigChange {
        previous_model: Option<String>,
        new_model: Option<String>,
        saw_session_store: bool,
        saw_thread_store: bool,
    }

    struct ConfigRecorder {
        records: Arc<std::sync::Mutex<Vec<RecordedConfigChange>>>,
    }

    impl extension_api::ConfigContributor<crate::config::Config> for ConfigRecorder {
        fn on_config_changed(
            &self,
            session_store: &extension_api::ExtensionData,
            thread_store: &extension_api::ExtensionData,
            previous_config: &crate::config::Config,
            new_config: &crate::config::Config,
        ) {
            self.records
                .lock()
                .expect("config change records lock")
                .push(RecordedConfigChange {
                    previous_model: previous_config.model.clone(),
                    new_model: new_config.model.clone(),
                    saw_session_store: session_store.get::<SessionConfigMarker>().is_some(),
                    saw_thread_store: thread_store.get::<ThreadConfigMarker>().is_some(),
                });
        }
    }

    let (mut session, _turn_context) = make_session_and_context().await;
    let records = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut builder = extension_api::ExtensionRegistryBuilder::<crate::config::Config>::new();
    builder.config_contributor(Arc::new(ConfigRecorder {
        records: Arc::clone(&records),
    }));
    session.services.extensions = Arc::new(builder.build());
    session
        .services
        .session_extension_data
        .insert(SessionConfigMarker);
    session
        .services
        .thread_extension_data
        .insert(ThreadConfigMarker);

    let original_model = session.collaboration_mode().await.model().to_string();
    let next_model = if original_model == "gpt-5.4" {
        "gpt-5.2"
    } else {
        "gpt-5.4"
    };
    let collaboration_mode = session.collaboration_mode().await.with_updates(
        Some(next_model.to_string()),
        /*effort*/ None,
        /*developer_instructions*/ None,
    );
    session
        .update_settings(SessionSettingsUpdate {
            collaboration_mode: Some(collaboration_mode),
            ..Default::default()
        })
        .await
        .expect("update settings");

    let codex_home = session.codex_home().await;
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    std::fs::write(
        codex_home.join(CONFIG_TOML_FILE),
        r#""#,
    )
    .expect("write user config");
    let next_config = load_latest_config_for_session(&session).await;
    session.refresh_runtime_config(next_config).await;

    // `refresh_runtime_config` only refreshes user-layer-backed settings and
    // keeps the session-static model unchanged, so it emits no additional
    // contributor notification. The single record comes from `update_settings`.
    let expected = vec![RecordedConfigChange {
        previous_model: Some(original_model),
        new_model: Some(next_model.to_string()),
        saw_session_store: true,
        saw_thread_store: true,
    }];
    let actual = records
        .lock()
        .expect("config change records lock")
        .drain(..)
        .collect::<Vec<_>>();
    assert_eq!(expected, actual);
}

#[tokio::test]
async fn record_initial_history_reconstructs_forked_transcript() {
    let (session, turn_context) = make_session_and_context().await;
    let (rollout_items, expected) = sample_rollout(&session, &turn_context).await;

    session
        .record_initial_history(InitialHistory::Forked(rollout_items))
        .await;

    let history = session.state.lock().await.clone_history();
    assert_eq!(expected, history.raw_items());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_configured_reports_permission_profile_for_external_sandbox() -> anyhow::Result<()>
{
    let server = start_mock_server().await;
    let sandbox_policy = SandboxPolicy::ExternalSandbox {
        network_access: protocol::protocol::NetworkAccess::Restricted,
    };
    let expected_sandbox_policy = sandbox_policy.clone();
    let mut builder = test_codex().with_config(move |config| {
        config
            .permissions
            .set_permission_profile(PermissionProfile::from_legacy_sandbox_policy(
                &sandbox_policy,
            ))
            .expect("set permission profile");
        config
            .set_legacy_sandbox_policy(sandbox_policy)
            .expect("set sandbox policy");
    });

    let test = builder.build(&server).await?;

    let expected_permission_profile =
        protocol::models::PermissionProfile::from_legacy_sandbox_policy(&expected_sandbox_policy);
    assert_eq!(
        test.session_configured.permission_profile, expected_permission_profile,
        "ExternalSandbox is represented explicitly instead of as a lossy root-write profile"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_permission_profile_rebinds_runtime_workspace_roots() -> anyhow::Result<()> {
    let codex_home = tempfile::TempDir::new()?;
    let cwd = tempfile::TempDir::new()?;
    let old_root = test_path_buf("/workspace/old").abs();
    let new_root = test_path_buf("/workspace/new").abs();
    let config = ConfigBuilder::default()
        .codex_home(codex_home.path().to_path_buf())
        .harness_overrides(crate::config::ConfigOverrides {
            cwd: Some(cwd.path().to_path_buf()),
            default_permissions: Some(BUILT_IN_PERMISSION_PROFILE_WORKSPACE.to_string()),
            additional_writable_roots: vec![old_root.to_path_buf()],
            ..Default::default()
        })
        .build()
        .await?;

    let session_permission_profile_state = session_permission_profile_state_from_config(&config)?;
    let stored_file_system_policy = session_permission_profile_state
        .permission_profile()
        .file_system_sandbox_policy();
    assert!(
        !stored_file_system_policy
            .can_write_path_with_cwd(old_root.as_path(), config.cwd.as_path()),
        "session permission profile state should keep runtime workspace roots symbolic"
    );

    let mut session_configuration = make_session_configuration_for_tests().await;
    session_configuration.cwd = config.cwd.clone();
    session_configuration.workspace_roots = config.workspace_roots.clone();
    session_configuration.permission_profile_state = session_permission_profile_state;

    let initial_policy = session_configuration.file_system_sandbox_policy();
    assert!(initial_policy.can_write_path_with_cwd(old_root.as_path(), config.cwd.as_path()));

    let updated = session_configuration.apply(&SessionSettingsUpdate {
        workspace_roots: Some(vec![new_root.clone()]),
        ..Default::default()
    })?;
    let updated_policy = updated.file_system_sandbox_policy();
    assert!(updated_policy.can_write_path_with_cwd(new_root.as_path(), updated.cwd.as_path()));
    assert!(!updated_policy.can_write_path_with_cwd(old_root.as_path(), updated.cwd.as_path()));
    Ok(())
}

/// Always fails with the same retryable stream error and counts attempts.
struct AlwaysFailingTurnClient {
    request_count: Arc<AtomicUsize>,
    fallback_activations: Arc<AtomicUsize>,
    switch_on_attempt: Option<usize>,
    switched: bool,
}

impl model_service_api::ModelTurnClientApi for AlwaysFailingTurnClient {
    fn provider(&self) -> Option<&str> {
        None
    }
    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }
    fn begin_request_transport(&mut self) {}
    fn fallback_transport_active(&self) -> bool {
        self.switched
    }
    fn reset_websocket_session(&mut self) {}
    fn send_response_processed<'a>(
        &'a self,
        _response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        Box::pin(async {})
    }
    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }
    fn stream_responses(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        self.request_count.fetch_add(1, AtomicOrdering::SeqCst);
        Box::pin(async {
            Err(model_service_api::ModelRequestError::new(
                "stream disconnected",
            ))
        })
    }
    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: ModelInfo,
    ) -> bool {
        let attempts = self.request_count.load(AtomicOrdering::SeqCst);
        if self.switch_on_attempt == Some(attempts) && !self.switched {
            self.switched = true;
            self.fallback_activations.fetch_add(1, AtomicOrdering::SeqCst);
            return true;
        }
        false
    }
}

async fn run_retry_budget_sampling(
    stream_max_retries: u64,
    switch_on_attempt: Option<usize>,
) -> (
    ProtocolResult<crate::session::turn::SamplingRequestResult>,
    usize,
    usize,
) {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    // The fixture needs a reference context item before dispatch can persist
    // its prepared-context tool audit.
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let mut turn_context = Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(stream_max_retries);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = AlwaysFailingTurnClient {
        request_count: Arc::clone(&request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        switch_on_attempt,
        switched: false,
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        }),
    )
    .await
    .expect("retry budget must terminate the sampling loop");
    (
        result,
        request_count.load(AtomicOrdering::SeqCst),
        fallback_activations.load(AtomicOrdering::SeqCst),
    )
}

#[tokio::test(start_paused = true)]
async fn sampling_request_stops_at_stream_max_retries() {
    let (result, attempts, fallback_activations) =
        run_retry_budget_sampling(/*stream_max_retries*/ 2, None).await;
    assert!(
        matches!(result, Err(ProtocolErr::RetryLimit(_))),
        "expected RetryLimit, got {result:?}"
    );
    // One initial attempt plus exactly two retries.
    assert_eq!(attempts, 3);
    assert_eq!(fallback_activations, 0);
}

#[tokio::test(start_paused = true)]
async fn sampling_request_retry_budget_survives_transport_switch_reset() {
    // A successful transport switch resets the short-term `retries` counter.
    // The hard budget must still cap the loop: 1 initial + 2 retries.
    // The switch gate requires `retries > 1`, and `retries` is incremented
    // before the switch, so the first eligible request is the second one.
    let (result, attempts, fallback_activations) =
        run_retry_budget_sampling(/*stream_max_retries*/ 2, Some(2)).await;
    assert!(
        matches!(result, Err(ProtocolErr::RetryLimit(_))),
        "expected RetryLimit, got {result:?}"
    );
    assert_eq!(attempts, 3);
    assert_eq!(
        fallback_activations, 1,
        "the transport switch must actually happen, otherwise this test is \
         equivalent to the no-switch case"
    );
}

/// A provider with `stream_max_retries = 0` resolves to an unlimited retry
/// budget. The per-turn retry watchdog must still bound the loop and terminate
/// with a typed `RetryLimit` error instead of hanging forever.
#[tokio::test(start_paused = true)]
#[serial(retry_backoff_override)]
async fn sampling_request_with_unlimited_retries_stops_at_the_watchdog_deadline() {
    // Keep the production backoff schedule so the paused clock reaches the
    // watchdog deadline in a handful of retries instead of thousands.
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let mut turn_context = Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(0);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = AlwaysFailingTurnClient {
        request_count: Arc::clone(&request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        switch_on_attempt: None,
        switched: false,
    };
    let result = tokio::time::timeout(
        crate::retry_watchdog::TURN_RETRY_TOTAL_TIMEOUT + std::time::Duration::from_secs(60),
        crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
            tool_inputs_override: Some(test_tool_inputs(
                Arc::clone(&session),
                Arc::clone(&turn_context),
            )),
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_context.extension_data),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            client_session: &mut client,
            turn_metadata_header: None,
            input: Vec::new(),
            cancellation_token: CancellationToken::new(),
            assistant_message_display_id: None,
        }),
    )
    .await
    .expect("the retry watchdog must terminate an unlimited retry loop");

    assert!(
        matches!(result, Err(ProtocolErr::RetryLimit(_))),
        "expected RetryLimit, got {result:?}"
    );
    assert!(
        request_count.load(AtomicOrdering::SeqCst) >= 2,
        "the loop must actually retry before the watchdog stops it"
    );
    assert_eq!(fallback_activations.load(AtomicOrdering::SeqCst), 0);
}

/// A retry that succeeds before the watchdog deadline clears the streak, so a
/// later failure gets a fresh budget instead of inheriting the old deadline.
#[tokio::test(start_paused = true)]
async fn successful_retry_resets_the_watchdog_streak() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let mut turn_context = Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(0);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let request_count = Arc::new(AtomicUsize::new(0));
    let mut client = ScriptedTurnClient {
        responses: VecDeque::from([
            ScriptedTurnResponse::Stream(vec![Err(model_service_api::ModelRequestError::new(
                "stream disconnected",
            ))]),
            ScriptedTurnResponse::Completed,
        ]),
        request_count: Arc::clone(&request_count),
        request_inputs: None,
        request_base_instructions: None,
        response_processed_ids: None,
        provider: Some(turn_context.config.model_provider_id.clone()),
    };
    let result = crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
        tool_inputs_override: Some(test_tool_inputs(
            Arc::clone(&session),
            Arc::clone(&turn_context),
        )),
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::clone(&turn_context.extension_data),
        turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
        client_session: &mut client,
        turn_metadata_header: None,
        input: Vec::new(),
        cancellation_token: CancellationToken::new(),
        assistant_message_display_id: None,
    })
    .await;
    assert!(result.is_ok(), "expected recovery, got {result:?}");
    assert_eq!(request_count.load(AtomicOrdering::SeqCst), 2);
    assert!(
        turn_context.retry_watchdog.deadline().is_none(),
        "a successful retry must clear the watchdog streak"
    );
    assert!(!turn_context.retry_watchdog.tripped());
}

/// Cancellation during an unlimited-retry backoff must still surface as
/// `TurnAborted` immediately, never wait for the watchdog deadline.
#[tokio::test]
#[serial(retry_backoff_override)]
async fn unlimited_retry_backoff_still_honors_cancellation() {
    let _guard = RetryBackoffOverrideGuard::set_ms(30_000);
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let (session, turn_context) = with_test_persistence(session, turn_context).await;
    Box::pin(session.record_initial_context_and_set_reference_context_item(&turn_context)).await;
    let mut turn_context = Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(0);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    let mut client = AlwaysFailingTurnClient {
        request_count: Arc::clone(&request_count),
        fallback_activations: Arc::clone(&fallback_activations),
        switch_on_attempt: None,
        switched: false,
    };
    let cancellation_token = CancellationToken::new();
    let cancel_after_failure = {
        let cancellation = cancellation_token.clone();
        let request_count = Arc::clone(&request_count);
        async move {
            loop {
                if request_count.load(AtomicOrdering::SeqCst) > 0 {
                    cancellation.cancel();
                    break;
                }
                tokio::task::yield_now().await;
            }
        }
    };
    let sampling = crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
        tool_inputs_override: Some(test_tool_inputs(
            Arc::clone(&session),
            Arc::clone(&turn_context),
        )),
        sess: Arc::clone(&session),
        turn_context: Arc::clone(&turn_context),
        turn_store: Arc::clone(&turn_context.extension_data),
        turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
        client_session: &mut client,
        turn_metadata_header: None,
        input: Vec::new(),
        cancellation_token,
        assistant_message_display_id: None,
    });
    let (result, ()) = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        async { tokio::join!(sampling, cancel_after_failure) },
    )
    .await
    .expect("cancellation must interrupt the retry backoff");
    assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
}

/// The shared per-item byte table must not change a single field: projecting
/// with cached costs and projecting from scratch must be byte-identical, for
/// both the category breakdown and the token estimate.
#[tokio::test]
async fn byte_cost_reuse_is_byte_identical_to_recomputation() {
    use protocol::protocol::ThreadSkill;
    use protocol::protocol::ThreadSkillKind;

    let (session, turn_context) = make_session_and_context().await;
    let items = vec![
        user_message("first user message"),
        user_message("second user message with more text"),
    ];
    session.record_into_history(&items, &turn_context).await;
    {
        let mut state = session.state.lock().await;
        state.set_thread_skills(vec![ThreadSkill {
            name: "identity-skill".to_string(),
            path: "/skills/identity".to_string(),
            kind: ThreadSkillKind::Explicit,
        }]);
        state
            .history
            .set_registered_tool_metadata_bytes(Some(4_321));
        state.history.set_reasoning_content_replay(true);
    }

    let (cached_usage, cached_estimate, scratch_usage, scratch_estimate) = {
        let mut state = session.state.lock().await;
        state.history.ensure_item_byte_costs();
        let cached_usage =
            crate::context_usage::build_thread_context_usage_from_history_with_byte_costs(
                &state.history,
                &state.thread_skills(),
                state.compact_replacement_history_len(),
            );
        let cached_estimate = state.history.token_usage_estimate_with_byte_costs(
            state.server_reasoning_coverage(),
            true,
            Some(state.history.item_byte_costs()),
            Some(state.history.item_wire_byte_costs()),
        );
        let scratch_usage = crate::context_usage::build_thread_context_usage_from_history(
            &state.history,
            &state.thread_skills(),
            state.compact_replacement_history_len(),
        );
        let scratch_estimate = state
            .history
            .token_usage_estimate_for_model_input_with_coverage(
                state.server_reasoning_coverage(),
                true,
            );
        (
            cached_usage,
            cached_estimate,
            scratch_usage,
            scratch_estimate,
        )
    };

    assert_eq!(
        serde_json::to_value(&cached_usage).unwrap(),
        serde_json::to_value(&scratch_usage).unwrap(),
        "cached byte costs must not change the usage projection"
    );
    assert_eq!(cached_estimate, scratch_estimate);
}

/// Both context-usage entry points must share the same per-item byte table:
/// a read followed by a turn event (and vice versa) must not re-measure.
#[tokio::test]
async fn read_and_turn_share_the_byte_cost_table() {
    let (session, turn_context) = make_session_and_context().await;
    session
        .record_into_history(
            &[
                user_message("shared table one"),
                user_message("shared table two"),
            ],
            &turn_context,
        )
        .await;

    // 1. Read path warms the table.
    let read_usage = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    let measured_after_read = {
        let state = session.state.lock().await;
        state.history.item_byte_costs().to_vec()
    };
    assert!(
        measured_after_read.iter().all(Option::is_some),
        "the read must measure every item"
    );

    // 2. Turn path must reuse it: costs stay identical (no re-measure changes
    // nothing observable, so assert the table object is unchanged and the
    // resulting usage still agrees with a from-scratch projection).
    session.send_thread_context_usage_event(&turn_context).await;
    let after_turn = {
        let state = session.state.lock().await;
        state.history.item_byte_costs().to_vec()
    };
    assert_eq!(
        measured_after_read, after_turn,
        "the turn path must reuse the same per-item costs"
    );

    // 3. Reverse order: a fresh session warms via the turn path, then a read
    // must hit the same table.
    let (session2, turn_context2) = make_session_and_context().await;
    session2
        .record_into_history(&[user_message("reverse order message")], &turn_context2)
        .await;
    session2
        .send_thread_context_usage_event(&turn_context2)
        .await;
    let after_turn_first = {
        let state = session2.state.lock().await;
        state.history.item_byte_costs().to_vec()
    };
    let reverse_read = session2
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    let after_read_second = {
        let state = session2.state.lock().await;
        state.history.item_byte_costs().to_vec()
    };
    assert_eq!(
        after_turn_first, after_read_second,
        "the read must reuse the table the turn path warmed"
    );
    assert!(reverse_read.total_bytes > 0);
    assert!(read_usage.total_bytes > 0);
}

#[tokio::test]
async fn usage_events_keep_live_display_revision_stable_while_updating_usage() {
    let (session, turn_context) = make_session_and_context().await;
    session
        .record_into_history(&[user_message("usage revision probe")], &turn_context)
        .await;

    let before = session.live_display_snapshot().await;
    let before_items = before.items.len();

    session
        .state
        .lock()
        .await
        .set_token_usage_full(8_192);
    session.send_token_count_event(&turn_context).await;

    let after = session.live_display_snapshot().await;
    assert_eq!(
        after.items_revision, before.items_revision,
        "usage/token notifications must not invalidate the turn projection cache"
    );
    assert_eq!(after.items.len(), before_items + 2);
    assert!(
        after.items.iter().rev().take(2).any(|item| matches!(
            item.as_ref(),
            RolloutItem::EventMsg(EventMsg::TokenCount(_))
        )),
        "the token event must still be visible in the display snapshot"
    );
    assert!(
        after.items.iter().rev().take(2).any(|item| matches!(
            item.as_ref(),
            RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(_))
        )),
        "the context usage event must still be visible in the display snapshot"
    );
    assert!(
        after.token_usage.is_some(),
        "token usage must remain available independently of the turn cache"
    );
    assert!(
        after.context_usage.is_some(),
        "context usage must remain available independently of the turn cache"
    );
}

/// `set_reasoning_content_replay` (which the turn path writes before
/// projecting) must force a rebuild rather than reuse the previous result.
#[tokio::test]
async fn reasoning_replay_change_invalidates_the_usage_cache() {
    let (session, turn_context) = make_session_and_context().await;
    session
        .record_into_history(&[user_message("reasoning replay message")], &turn_context)
        .await;

    let first = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    assert_eq!(context_usage_cache_hits(&session).await, 0);

    {
        let mut state = session.state.lock().await;
        state.history.set_reasoning_content_replay(true);
    }
    let after = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    assert_eq!(
        context_usage_cache_hits(&session).await,
        0,
        "a reasoning-replay write must invalidate the cache"
    );
    assert_eq!(
        first.reasoning_bytes_known,
        Some(false),
        "without a replay flag the reasoning bytes are unknown"
    );
    assert_eq!(
        after.reasoning_bytes_known,
        Some(true),
        "the replay flag makes reasoning bytes known; a stale cache would keep reporting false"
    );
}

/// `compact_trigger_tokens` is derived from `model_auto_compact_ratio`, which a
/// config refresh can change without touching the history revision. The cache
/// key must include the ratio so the threshold is not served stale.
#[tokio::test]
async fn compact_ratio_change_invalidates_the_usage_cache() {
    let (session, turn_context) = make_session_and_context().await;
    session
        .record_into_history(&[user_message("compact ratio cache message")], &turn_context)
        .await;
    {
        let mut state = session.state.lock().await;
        state.history.set_token_info(Some(TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: 100_000,
                ..Default::default()
            },
            last_token_usage: TokenUsage {
                total_tokens: 100_000,
                ..Default::default()
            },
            model_context_window: Some(500_000),
        }));
    }

    let first = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    assert_eq!(context_usage_cache_hits(&session).await, 0);
    assert_eq!(first.budget_context_window, Some(500_000));
    // Default ratio is 0.9 -> ceil(500_000 * 0.9) = 450_000.
    assert_eq!(first.compact_trigger_tokens, Some(450_000));

    // Change only the ratio; the history revision is untouched.
    {
        let mut state = session.state.lock().await;
        let mut config = (*state.session_configuration.original_config_do_not_use).clone();
        config.model_auto_compact_ratio = 0.5;
        state.session_configuration.original_config_do_not_use = std::sync::Arc::new(config);
        state.bump_settings_revision();
    }
    let after = session
        .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
        .await
        .context_usage
        .expect("context usage");
    assert_eq!(
        context_usage_cache_hits(&session).await,
        0,
        "a ratio change must invalidate the cache entry"
    );
    assert_eq!(
        after.compact_trigger_tokens,
        Some(250_000),
        "the threshold must follow the new ratio: ceil(500_000 * 0.5)"
    );
    assert_eq!(after.budget_context_window, Some(500_000));
}

/// Build a prepared `ItemCompleted` fact for `initialization` in `turn_id`.
fn prepared_fact_item(
    thread_id: protocol::ThreadId,
    turn_id: &str,
    initialization: &protocol::items::InjectedContextItem,
) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id,
        turn_id: turn_id.to_string(),
        item: TurnItem::InjectedContext(initialization.clone()),
        completed_at_ms: 1,
    }))
}

async fn write_segment(dir: &std::path::Path, name: &str, items: &[RolloutItem]) {
    let mut text = String::new();
    for item in items {
        let mut line = serde_json::to_value(item).unwrap();
        line.as_object_mut().unwrap().insert(
            "timestamp".into(),
            serde_json::json!("2026-11-17T00:00:00Z"),
        );
        text.push_str(&serde_json::to_string(&line).unwrap());
        text.push('\n');
    }
    // A segment file must be non-empty to fold; emit a benign `response_item`
    // line (ignored by the prepared-recovery selector) when there are no facts.
    if items.is_empty() {
        text.push_str(
            &serde_json::json!({
                "timestamp": "2026-11-17T00:00:00Z",
                "type": "response_item",
                "payload": {"type": "message", "role": "user",
                    "content": [{"type": "input_text", "text": "filler"}]}
            })
            .to_string(),
        );
        text.push('\n');
    }
    tokio::fs::write(dir.join(name), text).await.unwrap();
}

fn write_manifest(
    rollout_path: &std::path::Path,
    thread_id: protocol::ThreadId,
    head: &str,
    segments: &[String],
) {
    let body = serde_json::json!({
        "version": 1,
        "thread_id": thread_id,
        "head": head,
        "segments": segments,
        "updated_at": "2026-11-17T00:00:00Z",
    })
    .to_string();
    std::fs::write(rollout::segment_manifest_path_for_rollout(rollout_path), body).unwrap();
}

fn fact_json(
    item: &Option<crate::session::events_history::DisplayFact>,
) -> Option<serde_json::Value> {
    item.as_ref().map(|f| serde_json::to_value(&f.item).unwrap())
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_matches_serial_selection() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();

    let prefix_fact = prepared_fact_item(session.conversation_id, "prefix-turn", &initialization);
    let mut head_boundary = legacy_boundary_from_initialization(&initialization);
    head_boundary.id = id.clone();
    for (order, section) in head_boundary.sections.iter_mut().enumerate() {
        section.id = Some(format!("{}:{order}", head_boundary.id));
    }
    head_boundary.title = "head boundary".to_string();
    let head_fact = prepared_fact_item(session.conversation_id, "head-turn", &head_boundary);

    write_segment(&dir, "pc-prefix-only.jsonl", &[prefix_fact.clone()]).await;
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-prefix-only.jsonl".to_string(), head.clone()],
    );
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&prefix_fact).unwrap()),
        "prefix-only fact must be selected"
    );

    write_segment(&dir, "pc-prefix-empty.jsonl", &[]).await;
    write_segment(&dir, &head, &[head_fact.clone()]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-prefix-empty.jsonl".to_string(), head.clone()],
    );
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&head_fact).unwrap()),
        "head-only fact must be selected"
    );

    write_segment(&dir, "pc-prefix-both.jsonl", &[prefix_fact.clone()]).await;
    write_segment(&dir, &head, &[head_fact.clone()]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-prefix-both.jsonl".to_string(), head.clone()],
    );
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&head_fact).unwrap()),
        "head (later, higher-rank) fact must win over the prefix fact"
    );
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_sibling_boundary_head_wins() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();

    let init_fact = prepared_fact_item(session.conversation_id, "turn-x", &initialization);
    let prefix_boundary = legacy_boundary_from_initialization(&initialization);
    let prefix_boundary_fact =
        prepared_fact_item(session.conversation_id, "turn-x", &prefix_boundary);
    let head_boundary = legacy_boundary_from_initialization(&initialization);
    let head_boundary_fact = prepared_fact_item(session.conversation_id, "turn-x", &head_boundary);

    write_segment(
        &dir,
        "pc-sib-prefix.jsonl",
        &[init_fact.clone(), prefix_boundary_fact.clone()],
    )
    .await;
    // Each segment folds independently, so the head needs its own copy of the
    // initialization to reach its sibling boundary in the per-segment state
    // machine. The later (head) sibling must then win the cross-segment merge.
    write_segment(
        &dir,
        &head,
        &[init_fact.clone(), head_boundary_fact.clone()],
    )
    .await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-sib-prefix.jsonl".to_string(), head.clone()],
    );
    let (_, sibling) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&sibling),
        Some(serde_json::to_value(&head_boundary_fact).unwrap()),
        "the later (head) sibling boundary must win"
    );
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_still_fails_on_unreadable_prefix_segment() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-missing-prefix.jsonl".to_string(), head.clone()],
    );
    assert!(
        matches!(
            session.prepared_dispatch_display_facts(&initialization.id).await,
            Err(ProtocolErr::DurableCheckpointFailed(message))
                if message.contains("complete rollout lineage segment")
                    && message.contains("pc-missing-prefix.jsonl")
        ),
        "an unreadable sealed-prefix segment must fail and name its path"
    );
}

/// A sealed-prefix segment that becomes unreadable *after* a successful warm
/// read must still fail the next dispatch instead of silently reusing the cache.
/// This pins the fail-closed contract on the warm path: the cheap stat check
/// sees the changed segment, forces a full re-fold, and that fold reports the
/// segment's path.
#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_warm_path_fails_when_prefix_becomes_unreadable() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();
    let prefix_fact = prepared_fact_item(session.conversation_id, "wc-turn", &initialization);
    write_segment(&dir, "pc-wc-a.jsonl", &[prefix_fact.clone()]).await;
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-wc-a.jsonl".to_string(), head.clone()],
    );

    // First read succeeds and caches the sealed prefix.
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&prefix_fact).unwrap())
    );

    // Corrupt the sealed prefix segment (truncate to empty). A warm read must
    // not trust the cache; it must re-fold and fail closed naming the path.
    tokio::fs::write(dir.join("pc-wc-a.jsonl"), b"")
        .await
        .expect("truncate prefix segment");
    assert!(
        matches!(
            session.prepared_dispatch_display_facts(&id).await,
            Err(ProtocolErr::DurableCheckpointFailed(message))
                if message.contains("pc-wc-a.jsonl")
        ),
        "a prefix segment corrupted after caching must fail the warm read and name its path"
    );
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_invalidates_on_manifest_advance() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();

    write_segment(&dir, "pc-adv-a.jsonl", &[]).await;
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-adv-a.jsonl".to_string(), head.clone()],
    );
    // Before the advance the only fact is the initialization still held by the
    // live display mirror (the on-disk head was rewritten with filler only), so
    // the dispatch resolves to the initialization, not a compaction boundary.
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared)
            .as_ref()
            .and_then(|v| v["payload"]["item"]["kind"].as_str().map(str::to_string)),
        Some("initialization".to_string()),
        "before the manifest advance only the initialization fact is available"
    );

    let mut boundary = legacy_boundary_from_initialization(&initialization);
    boundary.id = id.clone();
    for (order, section) in boundary.sections.iter_mut().enumerate() {
        section.id = Some(format!("{}:{order}", boundary.id));
    }
    let sealed_fact = prepared_fact_item(session.conversation_id, "adv-turn", &boundary);
    write_segment(&dir, "pc-adv-b.jsonl", &[sealed_fact.clone()]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &[
            "pc-adv-a.jsonl".to_string(),
            "pc-adv-b.jsonl".to_string(),
            head.clone(),
        ],
    );
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&sealed_fact).unwrap()),
        "a manifest advance must invalidate the cache and fold the new prefix"
    );
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_cache_invalidates_on_rollback() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();
    let prefix_fact = prepared_fact_item(session.conversation_id, "rb-turn", &initialization);
    write_segment(&dir, "pc-rb-a.jsonl", &[prefix_fact.clone()]).await;
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &["pc-rb-a.jsonl".to_string(), head.clone()],
    );

    // First read folds and caches the sealed prefix.
    let before = session.prepared_prefix_fold_count.load(std::sync::atomic::Ordering::SeqCst);
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&prefix_fact).unwrap())
    );
    let after_first = session.prepared_prefix_fold_count.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(after_first - before, 1, "the first read folds the prefix once");

    // A rollback must drop the cached prefix so the next read recomputes it.
    session.replace_display_rollout_items(Vec::new()).await;
    let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
    assert_eq!(
        fact_json(&prepared),
        Some(serde_json::to_value(&prefix_fact).unwrap())
    );
    let after_rollback =
        session.prepared_prefix_fold_count.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        after_rollback - after_first,
        1,
        "a rollback must invalidate the cached prefix so it is folded again"
    );
}

#[tokio::test]
#[serial]
async fn prepared_dispatch_prefix_folds_once_across_repeated_dispatches() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush initialization");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();
    let id = initialization.id.clone();
    let prefix_fact = prepared_fact_item(session.conversation_id, "pf-turn", &initialization);
    write_segment(&dir, "pc-once-a.jsonl", &[prefix_fact.clone()]).await;
    write_segment(&dir, "pc-once-b.jsonl", &[]).await;
    write_segment(&dir, &head, &[]).await;
    write_manifest(
        &rollout_path,
        session.conversation_id,
        &head,
        &[
            "pc-once-a.jsonl".to_string(),
            "pc-once-b.jsonl".to_string(),
            head.clone(),
        ],
    );
    let before = session.prepared_prefix_fold_count.load(std::sync::atomic::Ordering::SeqCst);
    for _ in 0..5 {
        let (prepared, _) = session.prepared_dispatch_display_facts(&id).await.unwrap();
        assert_eq!(
            fact_json(&prepared),
            Some(serde_json::to_value(&prefix_fact).unwrap())
        );
    }
    let after = session.prepared_prefix_fold_count.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        after - before,
        1,
        "the sealed prefix must be folded exactly once across repeated dispatches"
    );
}

/// Before/after benchmark for the sealed-prefix fold cache. Builds a synthetic
/// rollout (default 20 segments x ~10MB), then times the durable lineage read
/// (`prepared_dispatch_display_facts`, the function that folds every segment)
/// with the cache bypassed (before) and enabled (after). This isolates the fold
/// cost from the unrelated `flush()` retry loop in the full dispatch path.
/// Ignored by default; run explicitly:
///   cargo test -p thread-service --lib prepared_dispatch_prefix_cache_benchmark -- --ignored --nocapture --test-threads=1
/// Scale can be overridden for a quick sanity run with the `BENCH_SEGMENTS`
/// (sealed prefix count) and `BENCH_MB` (approx MB per segment) env vars.
#[tokio::test]
#[serial]
#[ignore = "synthetic prepared-dispatch cache benchmark (20x10MB rollout)"]
#[expect(clippy::print_stdout, reason = "benchmark emits before/after timing to stdout")]
async fn prepared_dispatch_prefix_cache_benchmark() {
    use std::sync::atomic::Ordering;
    use tokio::io::AsyncWriteExt;

    let env_usize = |key: &str, default: usize| {
        std::env::var(key)
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(default)
    };
    let prefix_segments = env_usize("BENCH_SEGMENTS", 19);
    let segment_mb = env_usize("BENCH_MB", 10);

    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("flush fixture");
    let initialization = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .unwrap()
        .prepared_display_item
        .unwrap();
    let dir = rollout_path.parent().unwrap().to_path_buf();
    let head = rollout_path.file_name().unwrap().to_str().unwrap().to_string();

    // ~segment_mb MB per segment, prefix_segments sealed segments + the live head.
    let line = serde_json::json!({
        "timestamp": "2026-11-17T00:00:00Z",
        "type": "response_item",
        "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": "x".repeat(64 * 1024)}]}
    })
    .to_string()
        + "\n";
    let lines_per_segment = (segment_mb * 1024 * 1024) / line.len();
    let mut names = Vec::new();
    for index in 0..prefix_segments {
        let name = format!("bench-prefix-{index}.jsonl");
        let path = dir.join(&name);
        let mut file = tokio::fs::File::create(&path).await.expect("create segment");
        for _ in 0..lines_per_segment {
            file.write_all(line.as_bytes()).await.expect("write segment");
        }
        file.flush().await.expect("flush segment");
        names.push(name);
    }
    // Head must be non-empty; a small benign line is enough.
    let head_line = serde_json::json!({
        "timestamp": "2026-11-17T00:00:00Z",
        "type": "response_item",
        "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": "head"}]}
    })
    .to_string()
        + "\n";
    tokio::fs::write(dir.join(&head), head_line).await.expect("write head");
    names.push(head.clone());
    write_manifest(&rollout_path, session.conversation_id, &head, &names);

    let id = initialization.id.clone();

    // AFTER runs first, on a genuinely cold cache: the first read folds the
    // sealed prefix once, the rest are warm (only the head segment is re-read).
    // Running it before BEFORE matters because a cache-bypassed read still
    // writes the cache, so an "after" that followed it would not be cold.
    let mut after = Vec::new();
    for _ in 0..3 {
        let started = std::time::Instant::now();
        session
            .prepared_dispatch_display_facts(&id)
            .await
            .expect("after lineage read");
        after.push(started.elapsed());
    }

    // BEFORE: cache bypassed, so every lineage read re-folds all segments.
    crate::session::events_history::PREPARED_PREFIX_CACHE_DISABLED.store(true, Ordering::SeqCst);
    let mut before = Vec::new();
    for _ in 0..3 {
        let started = std::time::Instant::now();
        session
            .prepared_dispatch_display_facts(&id)
            .await
            .expect("before lineage read");
        before.push(started.elapsed());
    }
    crate::session::events_history::PREPARED_PREFIX_CACHE_DISABLED.store(false, Ordering::SeqCst);

    let ms = |d: &std::time::Duration| d.as_secs_f64() * 1000.0;
    println!(
        "prefix_cache_benchmark segments={} lines_per_segment={} size_per_segment≈{}MB",
        names.len(),
        lines_per_segment,
        segment_mb,
    );
    println!(
        "before(all re-fold): cold={:.1}ms warm1={:.1}ms warm2={:.1}ms",
        ms(&before[0]),
        ms(&before[1]),
        ms(&before[2]),
    );
    println!(
        "after(cached prefix): cold={:.1}ms warm1={:.1}ms warm2={:.1}ms",
        ms(&after[0]),
        ms(&after[1]),
        ms(&after[2]),
    );
}

#[test]
fn user_input_token_estimate_uses_the_compressed_image_projection() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;

    let mut png = image::RgbaImage::from_pixel(2048, 1286, image::Rgba([250, 250, 250, 255]));
    for (x, y, pixel) in png.enumerate_pixels_mut() {
        *pixel = if (x / 3 + y / 3) % 2 == 0 {
            image::Rgba([16, 16, 16, 255])
        } else {
            image::Rgba([
                (x % 251) as u8,
                (y % 241) as u8,
                ((x ^ y) % 233) as u8,
                255,
            ])
        };
    }
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(png)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("encode png");
    let raw = encoded.into_inner();
    let input = vec![UserInput::Image {
        image_url: format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&raw)),
        attachment_id: Some("img-large".to_string()),
    }];

    let compressed_url = utils_image::compress_inline_image_data_url(
        match &input[0] {
            UserInput::Image { image_url, .. } => image_url,
            _ => unreachable!(),
        },
        utils_image::INLINE_IMAGE_TARGET_BYTES,
    );
    let compressed_tokens = crate::session::turn::estimate_user_input_tokens(&[UserInput::Image {
        image_url: compressed_url,
        attachment_id: Some("img-large".to_string()),
    }])
    .expect("estimate");
    let raw_tokens = crate::session::turn::estimate_user_input_tokens(&input).expect("estimate");

    assert_eq!(
        raw_tokens, compressed_tokens,
        "estimating the raw input must count the same compressed projection the prompt sends"
    );
}

#[test]
fn local_image_token_estimate_uses_the_compressed_image_projection() {
    let mut png = image::RgbaImage::from_pixel(2048, 1286, image::Rgba([250, 250, 250, 255]));
    for (x, y, pixel) in png.enumerate_pixels_mut() {
        *pixel = if (x / 3 + y / 3) % 2 == 0 {
            image::Rgba([16, 16, 16, 255])
        } else {
            image::Rgba([
                (x % 251) as u8,
                (y % 241) as u8,
                ((x ^ y) % 233) as u8,
                255,
            ])
        };
    }
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(png)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("encode png");
    let raw = encoded.into_inner();

    let temp_dir = tempfile::tempdir().expect("create temp dir");
    let path = temp_dir.path().join("large.png");
    std::fs::write(&path, &raw).expect("write png");

    let input = vec![UserInput::LocalImage {
        path: path.clone(),
        attachment_id: Some("img-local".to_string()),
    }];

    // The uncompressed wire form: the prompt-mode local image bytes, verbatim.
    let encoded = utils_image::load_for_prompt_bytes(
        &path,
        raw.clone(),
        utils_image::PromptImageMode::ResizeToFit,
    )
    .expect("load local image");
    let uncompressed_items = vec![
        protocol::models::ContentItem::InputText {
            text: protocol::models::local_image_open_tag_text_with_attachment_id(1, "img-local"),
        },
        protocol::models::ContentItem::InputImage {
            image_url: encoded.into_data_url(),
            detail: Some(protocol::models::DEFAULT_IMAGE_DETAIL),
        },
        protocol::models::ContentItem::InputText {
            text: protocol::models::image_close_tag_text(),
        },
    ];
    let uncompressed_tokens = crate::session::turn::estimate_response_item_tokens(
        &protocol::models::ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: uncompressed_items,
            phase: None,
        },
    )
    .expect("estimate uncompressed");
    let estimated = crate::session::turn::estimate_user_input_tokens(&input).expect("estimate");

    assert!(
        estimated < uncompressed_tokens,
        "a large LocalImage must be estimated on its compressed projection: {estimated} vs {uncompressed_tokens}"
    );
}
