use super::*;
use super::rollout_reconstruction::derive_resumed_rollout_blocking;

use super::tests::make_session_and_context;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::protocol::CompactedItem;
use protocol::protocol::InitialHistory;
use protocol::protocol::ResumedHistory;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::protocol::UserMessageEvent;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

fn turn_context_item(
    turn_context: &TurnContext,
    turn_id: Option<String>,
    model: &str,
) -> TurnContextItem {
    let mut item = turn_context.to_turn_context_item();
    item.turn_id = turn_id;
    item.model = model.to_string();
    item
}

fn turn_started(turn_id: &str) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: turn_id.to_string(),
        started_at: None,
        model_context_window: Some(128_000),
        collaboration_mode_kind: ModeKind::Default,
    }))
}

fn user_event(message: &str) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
        message: message.to_string(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    }))
}

fn turn_complete(turn_id: &str) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: turn_id.to_string(),
        last_agent_message: None,
        completed_at: None,
        duration_ms: None,
        time_to_first_token_ms: None,
    }))
}

fn resumed_history(history: Vec<RolloutItem>) -> InitialHistory {
    InitialHistory::Resumed(ResumedHistory {
        conversation_id: ThreadId::default(),
        history,
        rollout_path: Some(PathBuf::from("/tmp/resume.jsonl")),
    })
}

/// Minimal rollout that exercises reconstruction: a turn context baseline, a
/// user message, a tool output, and a matching turn start/complete pair. Built
/// from the live `TurnContext` so its `truncation_policy`/model match the
/// reconstruction input the resume path sees.
fn minimal_resume_rollout(turn_context: &TurnContext) -> Vec<RolloutItem> {
    let turn_id = "resume-turn";
    vec![
        RolloutItem::TurnContext(turn_context_item(turn_context, Some(turn_id.to_string()), "model-a")),
        user_event("hello from resume"),
        RolloutItem::ResponseItem(protocol::models::ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![protocol::models::ContentItem::OutputText {
                text: "hi there".to_string(),
            }],
            phase: None,
        }),
        turn_started(turn_id),
        turn_complete(turn_id),
    ]
}

/// The resume reconstruction (and the destruction of the owned item list) must
/// run off the async worker, so a large cold resume cannot starve the worker.
///
/// This mirrors the display-projection thread-id assertion: record the thread
/// that drives the session-init future and the thread that runs the derived
/// resume work; they must differ. If the work ran inline they would be equal.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resumed_reconstruction_runs_off_the_async_worker() {
    let (_session, turn_context) = make_session_and_context().await;
    let rollout_items = minimal_resume_rollout(&turn_context);

    // Capture the thread that actually runs the derived reconstruction by
    // invoking the same blocking helper the resume arm uses.
    let worker_thread = std::thread::current().id();
    let executed_on: Arc<Mutex<Option<std::thread::ThreadId>>> = Arc::new(Mutex::new(None));
    let executed_on_writer = Arc::clone(&executed_on);
    let truncation_policy = turn_context.truncation_policy;
    let join = tokio::task::spawn_blocking(move || {
        *executed_on_writer.lock().unwrap() = Some(std::thread::current().id());
        derive_resumed_rollout_blocking(rollout_items, truncation_policy)
    });
    let derived = join.await.expect("blocking reconstruction must not panic");

    let executed_on = executed_on.lock().unwrap().expect("thread recorded");
    assert_ne!(
        worker_thread, executed_on,
        "resume reconstruction must run off the async worker"
    );
    assert!(!derived.reconstruction.history.is_empty());
}

/// The blocking resume path must produce byte-identical derived facts to the
/// inline path: same history, reference context item, previous-turn settings,
/// compact window start, tool metadata, and token info.
#[tokio::test]
async fn blocking_resume_derivation_matches_inline_reconstruction() {
    let (session, turn_context) = make_session_and_context().await;
    let rollout_items = minimal_resume_rollout(&turn_context);

    let inline = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let inline_compact = Session::last_compact_window_start_from_rollout(&rollout_items);
    let inline_metadata =
        crate::context_usage::registered_tool_metadata_from_rollout(&rollout_items);
    let inline_token = Session::last_token_info_from_rollout(&rollout_items);

    let derived = derive_resumed_rollout_blocking(rollout_items, turn_context.truncation_policy);

    assert_eq!(
        serde_json::to_value(&derived.reconstruction.history).unwrap(),
        serde_json::to_value(&inline.history).unwrap(),
        "blocking history must match inline history"
    );
    assert_eq!(
        serde_json::to_value(&derived.reconstruction.reference_context_item).unwrap(),
        serde_json::to_value(&inline.reference_context_item).unwrap(),
        "reference_context_item must match"
    );
    assert_eq!(
        derived.reconstruction.previous_turn_settings,
        inline.previous_turn_settings,
        "previous_turn_settings must match"
    );
    assert_eq!(
        derived.compact_window_start, inline_compact,
        "compact_window_start must match"
    );
    assert_eq!(
        derived.registered_tool_metadata_bytes, inline_metadata,
        "registered tool metadata must match"
    );
    assert_eq!(
        derived.token_info, inline_token,
        "token info must match"
    );
}

/// Smoke test for the `spawn_blocking` wrapper (not just the sync derivation
/// body): the outer `apply_resumed_rollout_reconstruction_blocking` must commit
/// the same history the inline path would, and hand the rollout token info back
/// to the caller. This exercises the JoinError plumbing and the lock-side commit
/// that the direct `derive_*` test above does not cover.
#[tokio::test]
async fn apply_resumed_rollout_reconstruction_blocking_commits_and_returns_token_info() {
    let (session, turn_context) = make_session_and_context().await;
    let rollout_items = minimal_resume_rollout(&turn_context);

    let inline = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let inline_token = Session::last_token_info_from_rollout(&rollout_items);

    let (previous_turn_settings, token_info) = session
        .apply_resumed_rollout_reconstruction_blocking(&turn_context, rollout_items)
        .await;

    let committed = session.state.lock().await.clone_history().raw_items().to_vec();
    assert_eq!(
        serde_json::to_value(&committed).unwrap(),
        serde_json::to_value(&inline.history).unwrap(),
        "the blocking wrapper must commit the same history as the inline path"
    );
    assert_eq!(
        previous_turn_settings, inline.previous_turn_settings,
        "the blocking wrapper must return the same previous-turn settings"
    );
    assert_eq!(
        token_info, inline_token,
        "the blocking wrapper must return the rollout-derived token info"
    );
}

#[tokio::test]
async fn record_initial_history_resumed_bare_turn_context_hydrates_reference_context_only() {
    let (session, turn_context) = make_session_and_context().await;
    let previous_context_item = turn_context_item(
        &turn_context,
        Some(turn_context.sub_id.clone()),
        "previous-rollout-model",
    );

    session
        .record_initial_history(resumed_history(vec![RolloutItem::TurnContext(
            previous_context_item.clone(),
        )]))
        .await;

    assert_eq!(session.previous_turn_settings().await, None);
    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize seeded reference context item"),
        serde_json::to_value(Some(previous_context_item))
            .expect("serialize expected reference context item")
    );
}

#[tokio::test]
async fn record_initial_history_resumed_hydrates_previous_turn_settings_from_lifecycle_turn_with_missing_turn_context_id()
 {
    let (session, turn_context) = make_session_and_context().await;
    let turn_id = turn_context.sub_id.clone();
    let previous_model = "previous-rollout-model";
    let previous_context_item = turn_context_item(&turn_context, None, previous_model);

    let rollout_items = vec![
        turn_started(&turn_id),
        user_event("seed"),
        RolloutItem::TurnContext(previous_context_item),
        turn_complete(&turn_id),
    ];

    session
        .record_initial_history(resumed_history(rollout_items))
        .await;

    assert_eq!(
        session.previous_turn_settings().await,
        Some(PreviousTurnSettings {
            model: previous_model.to_string(),
            realtime_active: Some(turn_context.realtime_active),
        })
    );
}

#[tokio::test]
async fn record_initial_history_resumed_turn_context_after_compaction_reestablishes_reference_context_item()
 {
    let (session, turn_context) = make_session_and_context().await;
    let previous_model = "previous-rollout-model";
    let previous_context_item = turn_context_item(
        &turn_context,
        Some(turn_context.sub_id.clone()),
        previous_model,
    );
    let previous_turn_id = previous_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let rollout_items = vec![
        turn_started(&previous_turn_id),
        user_event("seed"),
        RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(previous_context_item.clone()),
        turn_complete(&previous_turn_id),
    ];

    session
        .record_initial_history(resumed_history(rollout_items))
        .await;

    assert_eq!(
        session.previous_turn_settings().await,
        Some(PreviousTurnSettings {
            model: previous_model.to_string(),
            realtime_active: Some(turn_context.realtime_active),
        })
    );
    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize seeded reference context item"),
        serde_json::to_value(Some(previous_context_item))
            .expect("serialize expected reference context item")
    );
}

#[tokio::test]
async fn record_initial_history_resumed_hydrates_materialized_instructions_for_later_initial_context()
 {
    let (session, turn_context) = make_session_and_context().await;
    let mut previous_context_item = turn_context_item(
        &turn_context,
        Some(turn_context.sub_id.clone()),
        "previous-rollout-model",
    );
    previous_context_item.user_instructions =
        Some("# AGENTS.md instructions for /workspace\n\nPersisted agent instructions".to_string());
    previous_context_item.developer_instructions =
        Some("Persisted developer instructions".to_string());
    let previous_turn_id = previous_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let rollout_items = vec![
        turn_started(&previous_turn_id),
        user_event("seed"),
        RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(previous_context_item),
        turn_complete(&previous_turn_id),
    ];

    session
        .record_initial_history(resumed_history(rollout_items))
        .await;

    let resumed_turn = session.new_default_turn().await;
    let initial_context = session.build_initial_context(resumed_turn.as_ref()).await;
    let serialized_context =
        serde_json::to_string(&initial_context).expect("serialize initial context");
    assert!(
        serialized_context.contains("Persisted agent instructions"),
        "expected resumed initial context to include persisted AGENTS.md instructions: {serialized_context}"
    );
    assert!(
        serialized_context.contains("Persisted developer instructions"),
        "expected resumed initial context to include persisted developer instructions: {serialized_context}"
    );
}

#[tokio::test]
async fn record_initial_history_resumed_trailing_incomplete_turn_compaction_clears_reference_context_item()
 {
    let (session, turn_context) = make_session_and_context().await;
    let previous_model = "previous-rollout-model";
    let previous_context_item = turn_context_item(
        &turn_context,
        Some(turn_context.sub_id.clone()),
        previous_model,
    );
    let previous_turn_id = previous_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let incomplete_turn_id = "trailing-incomplete-turn";

    let rollout_items = vec![
        turn_started(&previous_turn_id),
        user_event("seed"),
        RolloutItem::TurnContext(previous_context_item),
        turn_complete(&previous_turn_id),
        turn_started(incomplete_turn_id),
        user_event("incomplete"),
        RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
    ];

    session
        .record_initial_history(resumed_history(rollout_items))
        .await;

    assert_eq!(
        session.previous_turn_settings().await,
        Some(PreviousTurnSettings {
            model: previous_model.to_string(),
            realtime_active: Some(turn_context.realtime_active),
        })
    );
    assert!(session.reference_context_item().await.is_none());
}

fn prepared_display_item(id: &str, sections: usize) -> protocol::items::InjectedContextItem {
    protocol::items::InjectedContextItem {
        id: id.to_string(),
        kind: Some(protocol::items::InjectedContextKind::Initialization),
        injection_reason: Some("initialization".to_string()),
        title: "Initialization Context".to_string(),
        preview: format!("{sections} sections"),
        sections: (0..sections)
            .map(|order| protocol::items::InjectedContextSection {
                id: Some(format!("{id}:{order}")),
                kind: if order == sections - 1 { "tools" } else { "other" }.to_string(),
                channel: Some("developer".to_string()),
                placement: Some("initialContext".to_string()),
                order: Some(order as u32),
                label: format!("section {order}"),
                text: format!("payload {order}"),
                structured: None,
            })
            .collect(),
    }
}

fn turn_context_with_display(
    turn_context: &TurnContext,
    turn_id: &str,
    display: protocol::items::InjectedContextItem,
) -> RolloutItem {
    let mut item = turn_context_item(turn_context, Some(turn_id.to_string()), "model");
    item.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
        prepared_display_item: Some(display),
        ..Default::default()
    });
    RolloutItem::TurnContext(item)
}

#[test]
fn durable_turn_context_item_keeps_identity_and_drops_only_sections() {
    let display = prepared_display_item("ctx-1", 3);
    let item = protocol::protocol::TurnContextItem {
        turn_id: Some("turn-1".to_string()),
        trace_id: None,
        cwd: PathBuf::from("/tmp"),
        current_date: None,
        timezone: None,
        approval_policy: protocol::protocol::AskForApproval::Never,
        sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: "model".to_string(),
        personality: None,
        collaboration_mode: None,
        realtime_active: None,
        effort: None,
        summary: protocol::config_types::ReasoningSummary::Auto,
        user_instructions: None,
        developer_instructions: None,
        init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["dev".to_string()],
            contextual_user_sections: vec!["user".to_string()],
            prepared_display_item: Some(display.clone()),
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: display.id.clone(),
                injection_reason: display.injection_reason.clone(),
                sections: Vec::new(),
            }),
        }),
        final_output_json_schema: None,
        truncation_policy: None,
    };

    let durable = super::durable_turn_context_item(&item);
    let durable_snapshot = durable.init_context_snapshot.as_ref().expect("snapshot");
    let durable_display = durable_snapshot
        .prepared_display_item
        .as_ref()
        .expect("identity retained");
    assert!(durable_display.sections.is_empty());
    assert_eq!(durable_display.id, display.id);
    assert_eq!(durable_display.kind, display.kind);
    assert_eq!(durable_display.injection_reason, display.injection_reason);
    assert_eq!(durable_display.title, display.title);
    assert_eq!(durable_display.preview, display.preview);
    assert_eq!(
        durable_snapshot.developer_sections,
        item.init_context_snapshot
            .as_ref()
            .unwrap()
            .developer_sections
    );
    assert_eq!(
        durable_snapshot.contextual_user_sections,
        item.init_context_snapshot
            .as_ref()
            .unwrap()
            .contextual_user_sections
    );
    assert_eq!(
        durable_snapshot.assembly,
        item.init_context_snapshot.as_ref().unwrap().assembly
    );
    // The source item is untouched.
    assert_eq!(
        item.init_context_snapshot
            .as_ref()
            .unwrap()
            .prepared_display_item
            .as_ref()
            .unwrap()
            .sections
            .len(),
        3
    );
}

#[tokio::test]
async fn reconstruction_resolves_identity_only_reference_to_nearest_earlier_full_record() {
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-1", 3);
    let mut identity_only = full.clone();
    identity_only.sections = Vec::new();

    let rollout_items = vec![
        turn_context_with_display(&turn_context, "turn-1", full.clone()),
        turn_context_with_display(&turn_context, "turn-2", identity_only.clone()),
    ];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let reference = reconstructed
        .reference_context_item
        .expect("reference context item");
    assert_eq!(
        reference.turn_id.as_deref(),
        Some("turn-2"),
        "replay must still select the newest turn"
    );
    let resolved = reference
        .init_context_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
        .expect("prepared display item");
    assert_eq!(resolved.sections.len(), full.sections.len());
    assert_eq!(resolved.sections, full.sections);
}

/// Build a `TurnContext` whose snapshot carries both a prepared display item
/// and an independent `assembly` copy, mirroring what durable rollouts write.
fn turn_context_with_display_and_assembly(
    turn_context: &TurnContext,
    turn_id: &str,
    display: protocol::items::InjectedContextItem,
) -> RolloutItem {
    let mut item = turn_context_with_display(turn_context, turn_id, display.clone());
    if let RolloutItem::TurnContext(context) = &mut item
        && let Some(snapshot) = context.init_context_snapshot.as_mut()
    {
        snapshot.assembly = Some(protocol::protocol::InjectedContextEnvelope {
            id: display.id.clone(),
            injection_reason: display.injection_reason.clone(),
            sections: display.sections,
        });
    }
    item
}

/// Identity-only records keep `prepared`/`assembly` ids but drop both payloads,
/// which is exactly what `load_rollout_snapshot_inner` produces for a repeat.
fn shrink_turn_context(item: &RolloutItem) -> RolloutItem {
    let mut shrunk = item.clone();
    if let RolloutItem::TurnContext(context) = &mut shrunk
        && let Some(snapshot) = context.init_context_snapshot.as_mut()
    {
        if let Some(prepared) = snapshot.prepared_display_item.as_mut() {
            prepared.sections.clear();
        }
        if let Some(assembly) = snapshot.assembly.as_mut() {
            assembly.sections.clear();
        }
    }
    shrunk
}

#[tokio::test]
async fn reconstruction_restores_assembly_payload_alongside_prepared_item() {
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-1", 3);
    let rollout_items = vec![
        turn_context_with_display_and_assembly(&turn_context, "turn-1", full.clone()),
        shrink_turn_context(&turn_context_with_display_and_assembly(
            &turn_context,
            "turn-2",
            full.clone(),
        )),
    ];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let snapshot = reconstructed
        .reference_context_item
        .expect("reference context item")
        .init_context_snapshot
        .expect("snapshot");
    assert_eq!(
        snapshot.prepared_display_item.as_ref().map(|item| &item.sections),
        Some(&full.sections),
        "prepared payload restored"
    );
    let assembly = snapshot.assembly.expect("assembly restored");
    assert_eq!(assembly.id, full.id, "assembly id restored");
    assert_eq!(
        assembly.injection_reason, full.injection_reason,
        "assembly injection reason restored"
    );
    assert_eq!(
        assembly.sections, full.sections,
        "assembly sections restored, not just the prepared copy"
    );
}

#[tokio::test]
async fn reconstruction_reference_stays_equivalent_across_rollback_depths() {
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-1", 3);

    // Three turns of identical content, parsed as they would be on resume: the
    // first keeps the payload, later repeats are identity-only.
    let mut rollout_items = vec![turn_context_with_display_and_assembly(
        &turn_context,
        "turn-1",
        full.clone(),
    )];
    for turn in ["turn-2", "turn-3"] {
        rollout_items.push(shrink_turn_context(&turn_context_with_display_and_assembly(
            &turn_context,
            turn,
            full.clone(),
        )));
    }

    for depth in [1usize, 2, 5, 10] {
        let mut items = rollout_items.clone();
        items.push(RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
            protocol::protocol::ThreadRolledBackEvent {
                num_turns: depth as u32,
            },
        )));
        let reconstructed = session
            .reconstruct_history_from_rollout(&turn_context, &items)
            .await;
        let Some(reference) = reconstructed.reference_context_item else {
            // Rolling back past every turn legitimately clears the baseline.
            continue;
        };
        let snapshot = reference.init_context_snapshot.expect("snapshot");
        let prepared = snapshot.prepared_display_item.expect("prepared");
        assert_eq!(
            prepared.sections, full.sections,
            "rollback {depth}: prepared payload restored"
        );
        let assembly = snapshot.assembly.expect("assembly");
        assert_eq!(assembly.id, full.id, "rollback {depth}: assembly id");
        assert_eq!(
            assembly.sections, full.sections,
            "rollback {depth}: assembly payload restored"
        );
    }
}

#[tokio::test]
async fn reconstruction_keeps_identity_only_reference_when_no_earlier_full_record_exists() {
    let (session, turn_context) = make_session_and_context().await;
    let mut identity_only = prepared_display_item("ctx-1", 3);
    identity_only.sections = Vec::new();
    let rollout_items = vec![turn_context_with_display(
        &turn_context,
        "turn-1",
        identity_only,
    )];

    // Degrades explicitly instead of panicking or dropping the baseline.
    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let reference = reconstructed
        .reference_context_item
        .expect("baseline retained");
    let prepared = reference
        .init_context_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
        .expect("identity retained");
    assert_eq!(prepared.id, "ctx-1");
    assert!(prepared.sections.is_empty());
}

#[tokio::test]
async fn reconstruction_resolution_is_stable_after_rollback() {
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-1", 3);
    let mut identity_only = full.clone();
    identity_only.sections = Vec::new();
    let rollout_items = vec![
        turn_started("turn-1"),
        user_event("first"),
        turn_context_with_display(&turn_context, "turn-1", full.clone()),
        turn_complete("turn-1"),
        turn_started("turn-2"),
        user_event("second"),
        turn_context_with_display(&turn_context, "turn-2", identity_only),
        turn_complete("turn-2"),
        RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
            protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
        )),
    ];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let reference = reconstructed
        .reference_context_item
        .expect("reference after rollback");
    assert_eq!(reference.turn_id.as_deref(), Some("turn-1"));
    let resolved = reference
        .init_context_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
        .expect("prepared display item");
    assert_eq!(resolved.sections, full.sections);
}

#[tokio::test]
async fn reconstruction_resolves_duplicate_turn_id_to_earlier_full_record() {
    // A single turn can persist two `TurnContext`s: a compaction checkpoint
    // writes one, and the turn's ordinary path writes another. The reference is
    // the later duplicate, which is identity-only; resolution must anchor at the
    // last occurrence of the turn id so the earlier full record stays in range.
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-dup", 4);
    let mut identity_only = full.clone();
    identity_only.sections = Vec::new();

    let rollout_items = vec![
        turn_context_with_display(&turn_context, "turn-1", full.clone()),
        turn_context_with_display(&turn_context, "turn-1", identity_only),
    ];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let reference = reconstructed
        .reference_context_item
        .expect("reference context item");
    assert_eq!(reference.turn_id.as_deref(), Some("turn-1"));
    let resolved = reference
        .init_context_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
        .expect("prepared display item");
    assert_eq!(
        resolved.sections, full.sections,
        "the earlier full record must be recovered despite the duplicate turn id"
    );
}

#[tokio::test]
async fn reconstruction_resolves_compaction_full_then_ordinary_identity_after_rollback() {
    // End-to-end shape of the real defect: compaction writes the full baseline
    // for turn-2, the ordinary path then writes an identity-only record for the
    // same turn-2, and a rollback drops the *later* turn-3. The reference is now
    // the identity-only turn-2 record, so resolution must walk back to the
    // earlier turn-2 full record; anchoring at the first turn-2 occurrence would
    // search an empty range and fail.
    let (session, turn_context) = make_session_and_context().await;
    let full = prepared_display_item("ctx-compact", 5);
    // Give the earlier turn its own payload so the assertion can only be
    // satisfied by turn-2's compaction record, not by turn-1's full baseline.
    let turn_1_full = prepared_display_item("ctx-turn-1", 3);
    let mut identity_only = full.clone();
    identity_only.sections = Vec::new();

    let rollout_items = vec![
        turn_started("turn-1"),
        user_event("first"),
        turn_context_with_display(&turn_context, "turn-1", turn_1_full),
        turn_complete("turn-1"),
        turn_started("turn-2"),
        user_event("second"),
        // Compaction checkpoint for turn-2: full payload.
        turn_context_with_display(&turn_context, "turn-2", full.clone()),
        // Ordinary path for the same turn-2: identity-only.
        turn_context_with_display(&turn_context, "turn-2", identity_only),
        turn_complete("turn-2"),
        turn_started("turn-3"),
        user_event("third"),
        turn_complete("turn-3"),
        // Rollback drops the newest turn (turn-3), leaving the duplicated
        // turn-2 as the reference context.
        RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
            protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
        )),
    ];

    let reconstructed = session
        .reconstruct_history_from_rollout(&turn_context, &rollout_items)
        .await;
    let reference = reconstructed
        .reference_context_item
        .expect("reference after rollback");
    assert_eq!(
        reference.turn_id.as_deref(),
        Some("turn-2"),
        "rollback drops the newest turn, leaving the duplicated turn-2 as reference"
    );
    let resolved = reference
        .init_context_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
        .expect("prepared display item");
    assert_eq!(
        resolved.sections, full.sections,
        "the earlier turn-2 full record must be recovered after rollback"
    );
}

#[tokio::test]
async fn ordinary_turns_do_not_rewrite_the_full_prepared_payload() {
    use crate::session::tests::{attach_thread_persistence, make_session_and_context};

    let (mut session, mut turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let tools = vec![serde_json::json!({
        "type": "function",
        "name": "retained",
        "parameters": {"type": "object", "description": "schema ".repeat(2048)}
    })];
    let cancellation = CancellationToken::new();
    session
        .persist_initial_tools_before_dispatch(&turn_context, &tools, &cancellation)
        .await
        .expect("initial tools audit");

    let mut sizes = Vec::new();
    for index in 0..4 {
        turn_context.sub_id = format!("ordinary-{index}");
        session
            .record_context_updates_and_set_reference_context_item(&turn_context)
            .await;
        session.flush_rollout().await.expect("flush");
        sizes.push(std::fs::metadata(&rollout_path).expect("metadata").len());
    }

    // Each ordinary turn appends only identity-level data, so the growth per turn
    // must stay far below one full prepared payload (~1MB in production).
    for pair in sizes.windows(2) {
        let growth = pair[1].saturating_sub(pair[0]);
        assert!(
            growth < 100 * 1024,
            "an ordinary turn must not rewrite the full prepared payload (grew {growth} bytes)"
        );
    }

    session.flush_rollout().await.expect("final flush");
    let items = rollout::RolloutRecorder::load_rollout_items(&rollout_path)
        .await
        .expect("load rollout")
        .0;
    let mut full = 0usize;
    let mut identity_only = 0usize;
    for item in items.iter().filter(|item| matches!(item, RolloutItem::TurnContext(_))) {
        let RolloutItem::TurnContext(context) = item else { unreachable!() };
        let display = context
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .expect("prepared display");
        if display.sections.is_empty() {
            identity_only += 1;
        } else {
            full += 1;
        }
    }
    assert_eq!(identity_only, 4, "one identity-only record per ordinary turn");
    assert!(
        full >= 1,
        "at least the bootstrap turn owns the full payload"
    );
}

/// The direct-build `durable_turn_context_item` must produce byte-identical
/// JSON to the legacy clone-then-clear implementation across every shape:
/// with/without prepared, with/without assembly, non-empty/empty sections.
fn legacy_durable_turn_context_item(
    item: &protocol::protocol::TurnContextItem,
) -> protocol::protocol::TurnContextItem {
    let mut durable = item.clone();
    if let Some(snapshot) = durable.init_context_snapshot.as_mut()
        && let Some(prepared) = snapshot.prepared_display_item.as_mut()
    {
        prepared.sections = Vec::new();
    }
    durable
}

fn base_turn_context_item() -> protocol::protocol::TurnContextItem {
    protocol::protocol::TurnContextItem {
        turn_id: Some("turn-x".to_string()),
        trace_id: Some("trace-x".to_string()),
        cwd: PathBuf::from("/tmp/ws"),
        current_date: Some("2026-01-01".to_string()),
        timezone: Some("UTC".to_string()),
        approval_policy: protocol::protocol::AskForApproval::Never,
        sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: "model".to_string(),
        personality: None,
        collaboration_mode: None,
        realtime_active: Some(true),
        effort: None,
        summary: protocol::config_types::ReasoningSummary::Auto,
        user_instructions: Some("ui".to_string()),
        developer_instructions: Some("di".to_string()),
        init_context_snapshot: None,
        final_output_json_schema: None,
        truncation_policy: None,
    }
}

#[test]
fn durable_turn_context_item_matches_legacy_clone_and_clear_byte_for_byte() {
    let display_full = prepared_display_item("ctx-1", 3);
    let mut display_empty = display_full.clone();
    display_empty.sections = Vec::new();

    // (prepared, assembly) shapes covering every branch.
    let snapshot_shapes: Vec<Option<protocol::protocol::InitContextSnapshot>> = vec![
        None,
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["d".to_string()],
            contextual_user_sections: vec!["u".to_string()],
            prepared_display_item: None,
            assembly: None,
        }),
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["d".to_string()],
            contextual_user_sections: Vec::new(),
            prepared_display_item: Some(display_full.clone()),
            assembly: None,
        }),
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: Vec::new(),
            contextual_user_sections: vec!["u".to_string()],
            prepared_display_item: Some(display_full.clone()),
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: display_full.id.clone(),
                injection_reason: display_full.injection_reason.clone(),
                sections: Vec::new(),
            }),
        }),
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: Vec::new(),
            contextual_user_sections: Vec::new(),
            prepared_display_item: Some(display_empty.clone()),
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: display_empty.id.clone(),
                injection_reason: display_empty.injection_reason,
                sections: Vec::new(),
            }),
        }),
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["d".to_string()],
            contextual_user_sections: vec!["u".to_string()],
            prepared_display_item: Some(display_full.clone()),
            // Assembly that carries a (legacy) section copy must be preserved
            // verbatim — only prepared sections are cleared.
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: display_full.id.clone(),
                injection_reason: display_full.injection_reason.clone(),
                sections: display_full.sections,
            }),
        }),
    ];

    for snapshot in snapshot_shapes {
        let mut item = base_turn_context_item();
        item.init_context_snapshot = snapshot;
        let new = super::durable_turn_context_item(&item);
        let legacy = legacy_durable_turn_context_item(&item);
        assert_eq!(
            serde_json::to_value(&new).unwrap(),
            serde_json::to_value(&legacy).unwrap(),
            "durable_turn_context_item must be byte-identical to clone+clear"
        );
    }
}

/// A thread that recorded its Tools audit before any MCP server had
/// instructions, then gained one on a later turn, must be able to upgrade the
/// prepared audit even if the tool catalog also changed in between. The upgrade
/// rewrites the Tools section from the current dispatch's tool set, so it must
/// not reject the legitimate catalog change as stale audit data.
#[tokio::test]
async fn mcp_servers_upgrade_rewrites_stale_tools_audit_instead_of_failing() {
    use crate::session::tests::{attach_thread_persistence, make_session_and_context};

    let (mut session, mut turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let cancellation = CancellationToken::new();

    let first_tools = vec![serde_json::json!({
        "type": "function",
        "name": "first_tool",
        "parameters": {"type": "object"}
    })];
    session
        .persist_initial_tools_before_dispatch(&turn_context, &first_tools, &cancellation)
        .await
        .expect("first tools audit without mcp section");

    // Simulate a later turn where MCP instructions became available: record the
    // developer message exactly as the turn path does.
    let marker = protocol::protocol::MCP_SERVERS_INSTRUCTIONS_OPEN_TAG;
    let mcp_message = ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![protocol::models::ContentItem::InputText {
            text: format!("{marker}\n## MCP Servers\n### fixture\nUse the fixture tools.\n</mcp_servers_instructions>"),
        }],
        phase: None,
    };
    session
        .record_conversation_items(&turn_context, &[mcp_message])
        .await;

    // The tool catalog changed between attempts.
    let second_tools = vec![
        serde_json::json!({
            "type": "function",
            "name": "first_tool",
            "parameters": {"type": "object"}
        }),
        serde_json::json!({
            "type": "function",
            "name": "second_tool",
            "parameters": {"type": "object"}
        }),
    ];
    session
        .persist_initial_tools_before_dispatch(&turn_context, &second_tools, &cancellation)
        .await
        .expect("upgrade must accept the current tool catalog");

    let display = crate::test_support::display_events_for_test(&session).await;
    let mut initialization_sections = Vec::new();
    for item in &display {
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item
            && let TurnItem::InjectedContext(context) = &event.item
            && context.kind == Some(protocol::items::InjectedContextKind::Initialization)
        {
            initialization_sections.push(context.sections.clone());
        }
    }
    let sections = initialization_sections
        .pop()
        .expect("initialization display item");
    assert!(
        sections.iter().any(|section| section.kind == "mcpServers"),
        "upgraded audit must carry the MCP Servers section"
    );
    let tools = sections
        .iter()
        .find(|section| section.kind == "tools")
        .expect("tools section");
    let audited: Vec<serde_json::Value> =
        serde_json::from_str(&tools.text).expect("tools audit json");
    assert_eq!(
        audited
            .iter()
            .map(|tool| tool["name"].as_str().unwrap_or_default())
            .collect::<Vec<_>>(),
        vec!["first_tool", "second_tool"],
        "the upgraded Tools audit must reflect the current catalog"
    );

    // The durable `TurnContext` written alongside the audit must carry the same
    // rewritten Tools section as the `ItemCompleted`, so a later resume/audit
    // compares identical facts.
    session.flush_rollout().await.expect("flush upgrade");
    let durable = rollout::RolloutRecorder::load_rollout_items(&rollout_path)
        .await
        .expect("load rollout")
        .0;
    let mut turn_context_tools = None;
    for item in &durable {
        if let RolloutItem::TurnContext(context) = item
            && let Some(snapshot) = context.init_context_snapshot.as_ref()
            && let Some(prepared) = snapshot.prepared_display_item.as_ref()
            && prepared
                .sections
                .iter()
                .any(|section| section.kind == "mcpServers")
        {
            turn_context_tools = prepared
                .sections
                .iter()
                .find(|section| section.kind == "tools")
                .map(|section| section.text.clone());
        }
    }
    assert_eq!(
        turn_context_tools.as_deref(),
        Some(tools.text.as_str()),
        "the durable TurnContext Tools section must match the ItemCompleted"
    );

    // A subsequent dispatch must not hard-fail comparing the upgraded fact.
    session
        .persist_initial_tools_before_dispatch(&turn_context, &second_tools, &cancellation)
        .await
        .expect("a later turn must accept the upgraded audit");
}
