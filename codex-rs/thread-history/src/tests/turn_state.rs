use super::*;

fn compaction_pair(id: &str, summary: &str) -> Vec<ThreadItem> {
    compaction_pair_at(id, summary, None)
}

fn compaction_pair_at(id: &str, summary: &str, created_at_ms: Option<i64>) -> Vec<ThreadItem> {
    vec![
        ThreadItem::ContextCompaction {
            id: id.into(),
            summary: None,

            created_at_ms,
        },
        ThreadItem::AgentMessage {
            id: format!("{id}:summary"),
            text: summary.into(),
            phase: None,
            memory_citation: None,

            created_at_ms,
        },
    ]
}

#[test]
fn patch_apply_begin_updates_active_turn_snapshot_with_file_change() {
    let turn_id = "turn-1";
    let mut builder = ThreadHistoryBuilder::new();
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "apply patch".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::PatchApplyBegin(PatchApplyBeginEvent {
            call_id: "patch-call".into(),
            turn_id: turn_id.to_string(),
            auto_approved: false,
            changes: [(
                PathBuf::from("README.md"),
                protocol::protocol::FileChange::Add {
                    content: "hello\n".into(),
                },
            )]
            .into_iter()
            .collect(),
        }),
    ];

    for event in &events {
        builder.handle_event(event);
    }

    let snapshot = builder
        .active_turn_snapshot()
        .expect("active turn snapshot");
    assert_eq!(snapshot.id, turn_id);
    assert_eq!(snapshot.status, TurnStatus::InProgress);
    assert_eq!(
        snapshot.items,
        vec![
            ThreadItem::UserMessage {
                id: "item-1".into(),
                content: vec![UserInput::Text {
                    text: "apply patch".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
                created_at_ms: None,
            },
            ThreadItem::FileChange {
                id: "patch-call".into(),
                changes: vec![FileUpdateChange {
                    path: "README.md".into(),
                    kind: PatchChangeKind::Add,
                    diff: "hello\n".into(),
                }],
                status: PatchApplyStatus::InProgress,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn apply_patch_approval_request_updates_active_turn_snapshot_with_file_change() {
    let turn_id = "turn-1";
    let mut builder = ThreadHistoryBuilder::new();
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "apply patch".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::ApplyPatchApprovalRequest(ApplyPatchApprovalRequestEvent {
            call_id: "patch-call".into(),
            display_item_id: "patch-call-attempt-1".into(),
            turn_id: turn_id.to_string(),
            started_at_ms: 0,
            changes: [(
                PathBuf::from("README.md"),
                protocol::protocol::FileChange::Add {
                    content: "hello\n".into(),
                },
            )]
            .into_iter()
            .collect(),
            reason: None,
            grant_root: None,
        }),
    ];

    for event in &events {
        builder.handle_event(event);
    }

    let snapshot = builder
        .active_turn_snapshot()
        .expect("active turn snapshot");
    assert_eq!(snapshot.id, turn_id);
    assert_eq!(snapshot.status, TurnStatus::InProgress);
    assert_eq!(
        snapshot.items,
        vec![
            ThreadItem::UserMessage {
                id: "item-1".into(),
                content: vec![UserInput::Text {
                    text: "apply patch".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
                created_at_ms: None,
            },
            ThreadItem::FileChange {
                id: "patch-call-attempt-1".into(),
                changes: vec![FileUpdateChange {
                    path: "README.md".into(),
                    kind: PatchChangeKind::Add,
                    diff: "hello\n".into(),
                }],
                status: PatchApplyStatus::InProgress,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn late_turn_complete_does_not_close_active_turn() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-a".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "first".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-a".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-b".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "second".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-a".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
        EventMsg::AgentMessage(AgentMessageEvent {
            message: "still in b".into(),
            phase: None,
            memory_citation: None,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-b".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, "turn-a");
    assert_eq!(turns[1].id, "turn-b");
    assert_eq!(turns[1].items.len(), 2);
}

#[test]
fn late_turn_aborted_does_not_interrupt_active_turn() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-a".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "first".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-a".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-b".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "second".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some("turn-a".into()),
            reason: TurnAbortReason::Replaced,
            completed_at: None,
            duration_ms: None,
        }),
        EventMsg::AgentMessage(AgentMessageEvent {
            message: "still in b".into(),
            phase: None,
            memory_citation: None,
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, "turn-a");
    assert_eq!(turns[1].id, "turn-b");
    assert_eq!(turns[1].status, TurnStatus::InProgress);
    assert_eq!(turns[1].items.len(), 2);
}

#[test]
fn late_turn_events_for_forgotten_turn_do_not_touch_active_turn() {
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-a".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::UserMessage(UserMessageEvent {
        message: "first".into(),
        images: None,
        text_elements: Vec::new(),
        local_images: Vec::new(),
        skills: Vec::new(),
    }));
    builder.handle_event(&EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-a".into(),
        last_agent_message: None,
        completed_at: None,
        duration_ms: None,
        time_to_first_token_ms: None,
    }));
    // Simulate the live builder forgetting the finished turn.
    builder.reset();
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-b".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::UserMessage(UserMessageEvent {
        message: "second".into(),
        images: None,
        text_elements: Vec::new(),
        local_images: Vec::new(),
        skills: Vec::new(),
    }));

    builder.handle_event(&EventMsg::TurnAborted(TurnAbortedEvent {
        turn_id: Some("turn-a".into()),
        reason: TurnAbortReason::Replaced,
        completed_at: Some(10),
        duration_ms: Some(5),
    }));
    let snapshot = builder.active_turn_snapshot().expect("turn-b stays active");
    assert_eq!(snapshot.id, "turn-b");
    assert_eq!(snapshot.status, TurnStatus::InProgress);

    builder.handle_event(&EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-a".into(),
        last_agent_message: None,
        completed_at: Some(11),
        duration_ms: Some(6),
        time_to_first_token_ms: None,
    }));
    let snapshot = builder.active_turn_snapshot().expect("turn-b stays active");
    assert_eq!(snapshot.id, "turn-b");
    assert_eq!(snapshot.status, TurnStatus::InProgress);
}

#[test]
fn preserves_compaction_only_turn() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(
        turns,
        vec![Turn {
            id: "turn-compact".into(),
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            items_view: TurnItemsView::Full,
            items: vec![ThreadItem::ContextCompaction {
                id: "item-1".into(),
                summary: None,
                created_at_ms: None,
            }].into(),
        }]
    );
}

#[test]
fn compact_head_projects_typed_summary_and_init_context() {
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-after-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "ctx-1".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions, Environment".into(),
                sections: vec![
                    CoreInjectedContextSection {
                        id: None,
                        kind: "other".into(),
                        channel: None,
                        placement: None,
                        order: None,
                        label: "Permissions".into(),
                        text: "danger-full-access".into(),
                        structured: None,
                    },
                    CoreInjectedContextSection {
                        id: None,
                        kind: "other".into(),
                        channel: None,
                        placement: None,
                        order: None,
                        label: "Environment".into(),
                        text: "cwd=/tmp/project".into(),
                        structured: None,
                    },
                ],
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-after-compact")),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 3);
    assert_eq!(
        turns[0].items.iter().take(2).cloned().collect::<Vec<_>>(),
        compaction_pair("item-1", "summary")
    );
    assert!(matches!(
        &turns[0].items[2],
        ThreadItem::InjectedContext {
            title, sections, ..
        } if title == "Init Context"
            && sections.iter().map(|section| section.label.as_str()).collect::<Vec<_>>()
                == vec!["Permissions", "Environment"]
    ));
}

#[test]
fn compact_head_turn_context_before_context_compacted_keeps_summary_in_context_turn() {
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context_item_with_id(
            "01a0d249-650b-73f3-89ab-7074cb750ed9",
        )),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "01a0d249-650b-73f3-89ab-7074cb750ed9".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "28a0f05b-3b5b-4f72-9da1-5f3dff71a395".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions • Apps • Skills".into(),
                sections: vec![CoreInjectedContextSection {
                    id: None,
                    kind: "other".into(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".into(),
                    text: "danger-full-access".into(),
                    structured: None,
                }],
            }),
            completed_at_ms: 1,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "01a0d249-650b-73f3-89ab-7074cb750ed9");
    assert_eq!(
        turns[0].items,
        [
            compaction_pair("item-1", "summary"),
            vec![ThreadItem::InjectedContext {
                id: "28a0f05b-3b5b-4f72-9da1-5f3dff71a395".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions • Apps • Skills".into(),
                sections: vec![InjectedContextSection {
                    id: None,
                    kind: "other".into(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".into(),
                    text: "danger-full-access".into(),
                    structured: None,
                }],
            },],
        ]
        .concat()
    );
}

#[test]
fn compact_head_deduplicates_repeated_flat_init_context_completion() {
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-after-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "ctx-1".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions".into(),
                sections: vec![CoreInjectedContextSection {
                    id: None,
                    kind: "other".into(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".into(),
                    text: "danger-full-access".into(),
                    structured: None,
                }],
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-after-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "ctx-1".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions".into(),
                sections: vec![CoreInjectedContextSection {
                    id: None,
                    kind: "other".into(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".into(),
                    text: "danger-full-access".into(),
                    structured: None,
                }],
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-after-compact")),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 3);
    assert_eq!(
        turns[0]
            .items
            .iter()
            .filter(|item| matches!(item, ThreadItem::InjectedContext { .. }))
            .count(),
        1
    );
}

#[test]
fn init_context_after_compact_turn_context_stays_top_level() {
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-after-compact")),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-after-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "ctx-1".into(),
                injection_reason: None,
                kind: None,
                title: "Init Context".into(),
                preview: "Permissions".into(),
                sections: vec![CoreInjectedContextSection {
                    id: None,
                    kind: "other".into(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".into(),
                    text: "danger-full-access".into(),
                    structured: None,
                }],
            }),
            completed_at_ms: 1,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(
        turns[0].items.iter().take(2).cloned().collect::<Vec<_>>(),
        compaction_pair("item-1", "summary")
    );
    assert!(matches!(
        &turns[1].items[0],
        ThreadItem::InjectedContext { title, .. } if title == "Init Context"
    ));
}

#[test]
fn checkpoint_compaction_prompt_marks_boundary_without_hiding_summary() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-before".into(),
            started_at: Some(1),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "previous visible answer".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-before".into(),
            last_agent_message: Some("previous visible answer".into()),
            completed_at: Some(2),
            duration_ms: Some(1000),
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: Some(3),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "developer".into(),
            content: vec![ContentItem::InputText {
                text: "你正在为 my-codex 项目执行 CONTEXT CHECKPOINT COMPACTION。".into(),
            }],
            phase: None,
        }),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "## Current Goal\n\n- compact summary".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: Some("## Current Goal\n\n- compact summary".into()),
            completed_at: Some(4),
            duration_ms: Some(1000),
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(
        turns[1].items,
        vec![
            ThreadItem::ContextCompaction {
                id: "item-2".into(),
                summary: None,
                created_at_ms: None,
            },
            ThreadItem::AgentMessage {
                id: "item-3".into(),
                text: "## Current Goal\n\n- compact summary".into(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn checkpoint_compaction_prompt_before_turn_start_uses_summary_turn_boundary() {
    let items = vec![
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "developer".into(),
            content: vec![ContentItem::InputText {
                text: "CONTEXT CHECKPOINT COMPACTION".into(),
            }],
            phase: None,
        }),
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: Some(3),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "compact summary".into(),
            phase: None,
            memory_citation: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-compact");
    assert_eq!(
        turns[0].items,
        vec![
            ThreadItem::ContextCompaction {
                id: "item-1".into(),
                summary: None,
                created_at_ms: None,
            },
            ThreadItem::AgentMessage {
                id: "item-2".into(),
                text: "compact summary".into(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn checkpoint_compaction_prompt_without_summary_does_not_mark_boundary() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: Some(3),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "developer".into(),
            content: vec![ContentItem::InputText {
                text: "CONTEXT CHECKPOINT COMPACTION".into(),
            }],
            phase: None,
        }),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: None,
            completed_at: Some(4),
            duration_ms: Some(1000),
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-compact");
    assert!(
        turns[0]
            .items
            .iter()
            .all(|item| !matches!(item, ThreadItem::ContextCompaction { .. }))
    );
}

#[test]
fn checkpoint_compaction_commit_drops_items_after_the_provisional_marker() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: Some(3),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "developer".into(),
            content: vec![ContentItem::InputText {
                text: "CONTEXT CHECKPOINT COMPACTION".into(),
            }],
            phase: None,
        }),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "compact summary".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "item-2".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "late compact summary".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 5,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items, compaction_pair("item-1", "summary"));
}

#[test]
fn compact_tombstones_follow_generated_turn_id_rebind() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let items = vec![
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "old output".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context_item_with_id("canonical-turn")),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "canonical-turn".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "item-1".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "late old output".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 5,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "canonical-turn");
    assert_eq!(turns[0].items, compaction_pair("item-2", "summary"));
}

#[test]
fn compact_tombstone_blocks_late_typed_user_legacy_alias_reconciliation() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "old request".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::UserMessage(CoreUserMessageItem {
                id: "item-1".into(),
                content: vec![protocol::user_input::UserInput::Text {
                    text: "late old request".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: Some(protocol::items::ModelInputProvenance {
                    segments: Vec::new(),
                }),
            }),
            completed_at_ms: 3,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0].items,
        compaction_pair_at("compact-id", "summary", Some(2))
    );
}

#[test]
fn compact_marker_remains_single_marker_when_context_compacted_repeats() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns,
        vec![Turn {
            id: "turn-compact".into(),
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            items_view: TurnItemsView::Full,
            items: compaction_pair("item-1", "summary").into(),
        }]
    );
}

#[test]
fn persisted_completed_compaction_rebinds_generated_marker_to_live_identity() {
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "live-compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0].items,
        compaction_pair_at("live-compact-id", "summary", Some(1))
    );
}

/// A legacy compaction completion with `completed_at_ms = 0` must not stamp a
/// 1970 clock. No `TurnStarted` precedes it, so it lands in the direct-insert
/// fallback branch of `handle_context_compaction_completed`, which is the path
/// that stamps via the guarded setter.
#[test]
fn zero_completed_at_compaction_keeps_created_at_unknown() {
    let items = vec![RolloutItem::EventMsg(EventMsg::ItemCompleted(
        ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("valid thread id"),
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "legacy-compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 0,
        },
    ))];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0].items,
        compaction_pair_at("legacy-compact-id", "summary", None)
    );
}

#[test]
fn committed_compaction_drops_prior_items_and_rejects_their_late_completions() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let agent_completed = |id: &str, text: &str, completed_at_ms: i64| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: id.into(),
                content: vec![CoreAgentMessageContent::Text { text: text.into() }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms,
        }))
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        agent_completed("old-agent", "old output", 1),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 2,
        })),
        agent_completed("old-agent", "late old output", 3),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "post-compact-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 4,
        })),
        agent_completed("new-agent", "new output", 5),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "compact-id",
            "compact-id:summary",
            "post-compact-context",
            "new-agent",
        ]
    );
    assert!(turns[0].items.iter().all(|item| item.id() != "old-agent"));
}

#[test]
fn repeated_compaction_commit_keeps_continuation_and_prior_tombstones() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let agent_completed = |id: &str, text: &str, completed_at_ms: i64| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: id.into(),
                content: vec![CoreAgentMessageContent::Text { text: text.into() }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms,
        }))
    };
    let compact_completed = |completed_at_ms| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms,
        }))
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        agent_completed("old-agent", "old output", 1),
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        compact_completed(2),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "post-compact-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 3,
        })),
        agent_completed("new-agent", "new output", 4),
        compact_completed(5),
        agent_completed("old-agent", "late old output", 6),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "compact-id",
            "compact-id:summary",
            "post-compact-context",
            "new-agent",
        ]
    );
}

#[test]
fn unknown_turn_compaction_commit_keeps_continuation_on_duplicate_completion() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let compact_completed = || {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 1,
        }))
    };
    let items = vec![
        compact_completed(),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "post-compact-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "new-agent".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "new output".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 3,
        })),
        compact_completed(),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "compact-id",
            "compact-id:summary",
            "post-compact-context",
            "new-agent",
        ]
    );
}

#[test]
fn empty_turn_id_compaction_boundary_rebinds_to_canonical_turn() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let compaction_item = || {
        CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: "compact-id".into(),
            summary: Some("summary".into()),
            replacement_history: Vec::new(),
        })
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: String::new(),
            item: compaction_item(),
            completed_at_ms: 1,
        })),
        RolloutItem::TurnContext(turn_context_item_with_id("canonical-turn")),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "canonical-turn".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "post-compact-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "canonical-turn".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "new-agent".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "new output".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 3,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "canonical-turn".into(),
            item: compaction_item(),
            completed_at_ms: 4,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns[0].id, "canonical-turn");
    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "compact-id",
            "compact-id:summary",
            "post-compact-context",
            "new-agent",
        ]
    );
}

#[test]
fn later_same_turn_compaction_replaces_prior_continuation_and_tombstones_it() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let compaction_item = |id: &str, summary: Option<&str>| {
        CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: id.into(),
            summary: summary.map(str::to_string),
            replacement_history: Vec::new(),
        })
    };
    let compact_started = |id: &str, started_at_ms| {
        RolloutItem::EventMsg(EventMsg::ItemStarted(ItemStartedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: compaction_item(id, None),
            started_at_ms,
        }))
    };
    let compact_completed = |id: &str, summary: &str, completed_at_ms| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: compaction_item(id, Some(summary)),
            completed_at_ms,
        }))
    };
    let injected_context = |id: &str, completed_at_ms| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: id.into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms,
        }))
    };
    let agent_completed = |id: &str, text: &str, completed_at_ms| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: id.into(),
                content: vec![CoreAgentMessageContent::Text { text: text.into() }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms,
        }))
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        agent_completed("old-agent", "old output", 0),
        compact_started("compact-a", 1),
        RolloutItem::Compacted(CompactedItem {
            message: "summary a".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        compact_completed("compact-a", "summary a", 2),
        injected_context("context-a", 3),
        agent_completed("agent-a", "output a", 4),
        compact_started("compact-b", 5),
        RolloutItem::Compacted(CompactedItem {
            message: "summary b".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        compact_completed("compact-b", "summary b", 6),
        injected_context("context-b", 7),
        agent_completed("agent-a", "late output a", 8),
        compact_completed("compact-a", "late summary a", 9),
        agent_completed("old-agent", "late old output", 10),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec!["compact-b", "compact-b:summary", "context-b"]
    );
}

#[test]
fn retracted_later_compaction_keeps_prior_committed_continuation() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let mut builder = ThreadHistoryBuilder::new();
    let compaction_item = |id: &str, summary: Option<&str>| {
        CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: id.into(),
            summary: summary.map(str::to_string),
            replacement_history: Vec::new(),
        })
    };
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemStarted(ItemStartedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: compaction_item("compact-a", None),
            started_at_ms: 1,
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: compaction_item("compact-a", Some("summary a")),
            completed_at_ms: 2,
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "context-a".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 3,
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "agent-a".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "output a".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 4,
        }),
        EventMsg::ItemStarted(ItemStartedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: compaction_item("compact-b", None),
            started_at_ms: 5,
        }),
    ];
    for event in &events {
        builder.handle_event(event);
    }

    assert_eq!(
        builder
            .active_turn_snapshot()
            .expect("active turn")
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec!["compact-a", "compact-a:summary", "context-a", "agent-a",]
    );

    builder.handle_event(&EventMsg::ItemRetracted(
        protocol::protocol::ItemRetractedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item_ids: vec!["compact-b".into()],
        },
    ));

    assert_eq!(
        builder
            .active_turn_snapshot()
            .expect("active turn")
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec!["compact-a", "compact-a:summary", "context-a", "agent-a",]
    );
}

#[test]
fn late_canonical_compaction_identity_keeps_finished_turn_continuation() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-compact")),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "post-compact-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "new-agent".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "new output".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: "canonical-compact-id".into(),
                summary: Some("summary".into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 3,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "canonical-compact-id",
            "canonical-compact-id:summary",
            "post-compact-context",
            "new-agent",
        ]
    );
}

#[test]
fn completed_compaction_summary_uses_authority_and_prefix_rules() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    for (existing, incoming, expected) in [
        (
            "long but wrong wording",
            "corrected summary",
            "corrected summary",
        ),
        ("complete summary", "complete", "complete summary"),
        (
            "partial summary",
            "partial summary extended",
            "partial summary extended",
        ),
    ] {
        let items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: existing.into(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id,
                turn_id: "turn-compact".into(),
                item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                    id: "live-compact-id".into(),
                    summary: Some(incoming.into()),
                    replacement_history: Vec::new(),
                }),
                completed_at_ms: 1,
            })),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(
            turns[0].items,
            compaction_pair_at("live-compact-id", expected, Some(1))
        );
    }
}

#[test]
fn persisted_completed_compaction_before_checkpoint_stays_single_typed_item() {
    let completed = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
            .expect("valid thread id"),
        turn_id: "turn-compact".into(),
        item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: "live-compact-id".into(),
            summary: Some("summary".into()),
            replacement_history: Vec::new(),
        }),
        completed_at_ms: 1,
    }));
    let items = vec![
        completed.clone(),
        RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        completed,
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(
        turns[0].items,
        compaction_pair_at("live-compact-id", "summary", Some(1))
    );
}

#[test]
fn late_old_compaction_completion_does_not_rebind_new_compaction_turn() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let old_completed = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id,
        turn_id: "turn-old-compact".into(),
        item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: "old-live-compact-id".into(),
            summary: Some("old summary".into()),
            replacement_history: Vec::new(),
        }),
        completed_at_ms: 1,
    }));
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "old summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        old_completed.clone(),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-old-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "pre new compact".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::Compacted(CompactedItem {
            message: "new summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-new-compact")),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-new-compact".into(),
            item: CoreTurnItem::InjectedContext(CoreInjectedContextItem {
                id: "new-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }),
            completed_at_ms: 2,
        })),
        old_completed,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-new-compact".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "item-2".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "late pre-compact item".into(),
                }],
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
            }),
            completed_at_ms: 3,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, "turn-old-compact");
    assert_eq!(
        turns[0].items,
        compaction_pair_at("old-live-compact-id", "old summary", Some(1))
    );
    assert_eq!(turns[1].id, "turn-new-compact");
    assert_eq!(
        turns[1].items,
        [
            compaction_pair("item-3", "new summary"),
            vec![ThreadItem::InjectedContext {
                id: "new-context".into(),
                injection_reason: None,
                kind: None,
                title: "Context".into(),
                preview: "fresh".into(),
                sections: Vec::new(),
            }],
        ]
        .concat()
    );
}

#[test]
fn late_rolled_back_compaction_completion_does_not_rebind_context_bound_turn() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let old_completed = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id,
        turn_id: "turn-old-compact".into(),
        item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: "old-live-compact-id".into(),
            summary: Some("old summary".into()),
            replacement_history: Vec::new(),
        }),
        completed_at_ms: 1,
    }));
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "old summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        old_completed.clone(),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-old-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
            num_turns: 1,
        })),
        RolloutItem::Compacted(CompactedItem {
            message: "new summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context_item_with_id("turn-new-compact")),
        old_completed,
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-new-compact");
    // `next_item_index` stays monotonic across rollback, so the new compaction
    // does not reuse the rolled-back turn's `item-1`.
    assert_eq!(turns[0].items, compaction_pair("item-2", "new summary"));
}

#[test]
fn late_compaction_completion_immediately_after_rollback_does_not_restore_turn() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let old_completed = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id,
        turn_id: "turn-old-compact".into(),
        item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
            id: "old-live-compact-id".into(),
            summary: Some("old summary".into()),
            replacement_history: Vec::new(),
        }),
        completed_at_ms: 1,
    }));
    let items = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "old summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        old_completed.clone(),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-old-compact".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
            num_turns: 1,
        })),
        old_completed,
    ];

    assert!(build_turns_from_rollout_items(&items).is_empty());
}

#[test]
fn stale_compaction_completion_does_not_replace_typed_only_bound_compact_turn() {
    let thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
    let completed = |turn_id: &str, item_id: &str, summary: &str| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.into(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: item_id.into(),
                summary: Some(summary.into()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 1,
        }))
    };
    let items = vec![
        completed("turn-new-compact", "new-live-compact-id", "new summary"),
        completed("turn-old-compact", "old-live-compact-id", "old summary"),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-new-compact");
    assert_eq!(
        turns[0].items,
        compaction_pair_at("new-live-compact-id", "new summary", Some(1))
    );
}

#[test]
fn rebinds_compact_summary_when_turn_context_precedes_compacted_event() {
    let turn_id = "01a0d249-650b-73f3-89ab-7074cb750ed9";
    let init_context_id = "5c5f34a2-5543-43a0-b7b1-db49bd3cadbb";
    let items = vec![
        protocol::protocol::RolloutItem::Compacted(protocol::protocol::CompactedItem {
            message: "summary".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        protocol::protocol::RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some(turn_id.into()),
            trace_id: None,
            cwd: PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".into(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: None,
            final_output_json_schema: None,
            truncation_policy: None,
        }),
        protocol::protocol::RolloutItem::EventMsg(protocol::protocol::EventMsg::ContextCompacted(
            protocol::protocol::ContextCompactedEvent {},
        )),
        protocol::protocol::RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                thread_id: protocol::ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                    .expect("valid thread id"),
                turn_id: turn_id.into(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: init_context_id.into(),
                        injection_reason: Some("compaction".into()),
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        title: "Init Context".into(),
                        preview: "Permissions • Apps • Skills".into(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: Some(format!("{init_context_id}:0")),
                            kind: "tools".into(),
                            channel: Some("developer".into()),
                            placement: Some("compactionBoundary".into()),
                            order: Some(0),
                            label: "Tools".into(),
                            text: "[]".into(),
                            structured: Some(protocol::protocol::InitContextStructured::Tools {
                                tools: vec![protocol::protocol::InitContextToolFact {
                                    namespace: Some("functions".into()),
                                    name: Some("example".into()),
                                    description: None,
                                    audit_json: serde_json::json!({
                                        "type": "function",
                                        "name": "example",
                                        "parameters": {"type": "object"}
                                    }),
                                    input_schema:
                                        protocol::protocol::InitContextToolInputSchema::Complete {
                                            schema: serde_json::json!({"type": "object"}),
                                            captured_bytes: 17,
                                        },
                                }],
                            }),
                        }],
                    },
                ),
                completed_at_ms: 1,
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, turn_id);
    assert_eq!(
        turns[0].items,
        vec![
            ThreadItem::ContextCompaction {
                id: "item-1".into(),
                summary: None,
                created_at_ms: None,
            },
            ThreadItem::AgentMessage {
                id: "item-1:summary".into(),
                text: "summary".into(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            },
            ThreadItem::InjectedContext {
                id: init_context_id.into(),
                injection_reason: Some("compaction".into()),
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                title: "Init Context".into(),
                preview: "Permissions • Apps • Skills".into(),
                sections: vec![InjectedContextSection {
                    id: Some(format!("{init_context_id}:0")),
                    kind: "tools".into(),
                    channel: Some("developer".into()),
                    placement: Some("compactionBoundary".into()),
                    order: Some(0),
                    label: "Tools".into(),
                    text: "[]".into(),
                    structured: Some(protocol::protocol::InitContextStructured::Tools {
                        tools: vec![protocol::protocol::InitContextToolFact {
                            namespace: Some("functions".into()),
                            name: Some("example".into()),
                            description: None,
                            audit_json: serde_json::json!({
                                "type": "function",
                                "name": "example",
                                "parameters": {"type": "object"}
                            }),
                            input_schema:
                                protocol::protocol::InitContextToolInputSchema::Complete {
                                    schema: serde_json::json!({"type": "object"}),
                                    captured_bytes: 17,
                                },
                        }],
                    }),
                }],
            },
        ]
    );
}
