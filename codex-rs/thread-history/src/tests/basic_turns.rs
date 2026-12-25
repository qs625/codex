use super::*;

#[test]
fn active_turn_identity_tracks_empty_pending_and_finished_turns() {
    let mut builder = ThreadHistoryBuilder::new();
    assert_eq!(builder.active_turn_identity(), None);

    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-1".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    assert_eq!(builder.active_turn_identity(), Some(("turn-1", 0)));

    builder.handle_event(&EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-1".into(),
        last_agent_message: None,
        completed_at: None,
        duration_ms: None,
        time_to_first_token_ms: None,
    }));
    assert_eq!(builder.active_turn_identity(), Some(("turn-1", 0)));

    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-2".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    assert_eq!(builder.active_turn_identity(), Some(("turn-2", 1)));
}

#[test]
fn replays_client_recovery_from_limited_rollout() {
    let items = vec![RolloutItem::EventMsg(EventMsg::ClientRecovery(
        protocol::protocol::ClientRecoveryEvent {
            recovery_id: "recovery-1".into(),
            activation_id: "activation-1".into(),
            release_id: "release-2".into(),
            reason: "health check failed".into(),
            occurred_at: "2026-09-09T08:30:00.000Z".into(),
            fallback_release_id: Some("release-1".into()),
        },
    ))];

    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "activation-1");
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::ClientRecovery {
            id: "recovery-1".into(),
            activation_id: "activation-1".into(),
            release_id: "release-2".into(),
            reason: "health check failed".into(),
            occurred_at: "2026-09-09T08:30:00.000Z".into(),
            fallback_release_id: Some("release-1".into()),
        }]
    );
}

#[test]
fn builds_multiple_turns_with_reasoning_items() {
    let events = vec![
        EventMsg::UserMessage(UserMessageEvent {
            message: "First turn".into(),
            images: Some(vec!["https://example.com/one.png".into()]),
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }),
        EventMsg::AgentMessage(AgentMessageEvent {
            message: "Hi there".into(),
            phase: None,
            memory_citation: None,
        }),
        EventMsg::AgentReasoning(AgentReasoningEvent {
            text: "thinking".into(),
        }),
        EventMsg::AgentReasoningRawContent(AgentReasoningRawContentEvent {
            text: "full reasoning".into(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "Second turn".into(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }),
        EventMsg::AgentMessage(AgentMessageEvent {
            message: "Reply two".into(),
            phase: None,
            memory_citation: None,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();
    assert_eq!(turns.len(), 2);

    let first = &turns[0];
    assert!(Uuid::parse_str(&first.id).is_ok());
    assert_eq!(first.status, TurnStatus::Completed);
    assert_eq!(first.items.len(), 3);
    assert_eq!(
        first.items[0],
        ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![
                UserInput::Text {
                    text: "First turn".into(),
                    text_elements: Vec::new(),
                },
                UserInput::Image {
                    url: "https://example.com/one.png".into(),
                }
            ],
            model_input_provenance: None,
            created_at_ms: None,
        }
    );
    assert_eq!(
        first.items[1],
        ThreadItem::AgentMessage {
            id: "item-2".into(),
            text: "Hi there".into(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }
    );
    assert_eq!(
        first.items[2],
        ThreadItem::Reasoning {
            id: "item-3".into(),
            summary: vec!["thinking".into()],
            content: vec!["full reasoning".into()],
            created_at_ms: None,
        }
    );

    let second = &turns[1];
    assert!(Uuid::parse_str(&second.id).is_ok());
    assert_ne!(first.id, second.id);
    assert_eq!(second.items.len(), 2);
    assert_eq!(
        second.items[0],
        ThreadItem::UserMessage {
            id: "item-4".into(),
            content: vec![UserInput::Text {
                text: "Second turn".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }
    );
    assert_eq!(
        second.items[1],
        ThreadItem::AgentMessage {
            id: "item-5".into(),
            text: "Reply two".into(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn live_inter_agent_json_message_is_not_displayed_as_agent_message() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "done".into(),
        InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false);
    let text = serde_json::to_string(&communication).expect("serialize communication");
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: text,
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns, Vec::new());
}

#[test]
fn live_child_completion_json_message_is_not_displayed_as_agent_message() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let text = serde_json::to_string(&communication).expect("serialize communication");
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: text,
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns, Vec::new());
}

#[test]
fn live_event_driven_tool_marker_is_not_displayed_as_agent_message() {
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
            message: "<event_driven_tool>{\"tool\":\"process_exit_subscribe\",\"title\":\"Process exited\",\"text\":\"[Process exit subscription] Session 42 exited with code 0\"}</event_driven_tool>".into(),
            phase: None,
            memory_citation: None,
        })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns, Vec::new());
}

#[test]
fn maps_typed_event_driven_tool_completed_to_event_item() {
    let thread_id = ThreadId::new();
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-1".into(),
            item: CoreTurnItem::EventDrivenTool(CoreEventDrivenToolItem {
                id: "event-1".into(),
                tool: "process_exit_subscribe".into(),
                title: "Process exited".into(),
                text: "[Process exit subscription] Session 42 exited with code 0".into(),
            }),
            completed_at_ms: 123,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::EventDrivenTool {
            id: "event-1".into(),
            tool: "process_exit_subscribe".into(),
            title: "Process exited".into(),
            text: "[Process exit subscription] Session 42 exited with code 0".into(),
        }]
    );
}

#[test]
fn maps_typed_agent_message_completed_to_agent_message() {
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "agent-1".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "final answer".into(),
                }],
                phase: Some(CoreMessagePhase::FinalAnswer),
                memory_citation: None,
            }),
            completed_at_ms: 123,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "agent-1".into(),
            text: "final answer".into(),
            phase: Some(CoreMessagePhase::FinalAnswer),
            memory_citation: None,
            created_at_ms: Some(123),
        }]
    );
}

/// Each message keeps its own completion time instead of inheriting the turn's
/// (much later) lifecycle time, so a long-running turn cannot make an early
/// message jump to the turn's end clock on replay.
#[test]
fn message_items_keep_their_own_timestamp_not_the_turn_clock() {
    let thread_id = ThreadId::new();
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: Some(1_000),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-1".into(),
            item: CoreTurnItem::UserMessage(CoreUserMessageItem {
                id: "user-1".into(),
                content: vec![protocol::user_input::UserInput::Text {
                    text: "start the task".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
            }),
            completed_at_ms: 1_010,
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-1".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "agent-1".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "working".into(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 1_020,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-1".into(),
            last_agent_message: None,
            completed_at: Some(9_600),
            duration_ms: Some(8_600),
            time_to_first_token_ms: None,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].completed_at, Some(9_600));
    let timestamps = turns[0]
        .items
        .iter()
        .map(ThreadItem::created_at_ms)
        .collect::<Vec<_>>();
    assert_eq!(timestamps, vec![Some(1_010), Some(1_020)]);
}

/// A later re-upsert of the same item without its own clock must not erase the
/// timestamp recorded on first occurrence.
#[test]
fn reupsert_without_timestamp_preserves_existing_created_at() {
    let mut items = vec![ThreadItem::AgentMessage {
        id: "agent-1".into(),
        text: "final".into(),
        phase: None,
        memory_citation: None,
        created_at_ms: Some(1_234),
    }];
    crate::pending_turn::upsert_turn_item(
        &mut items,
        ThreadItem::AgentMessage {
            id: "agent-1".into(),
            text: "final".into(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        },
    );
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].created_at_ms(), Some(1_234));
}

/// A retired/unmodeled item completion must not add anything to the built
/// turn.
#[test]
fn skipped_item_completed_adds_nothing() {
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::Skipped,
            completed_at_ms: 123,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert!(turns[0].items.is_empty());
}

#[test]
fn dedupes_typed_agent_message_completed_before_raw_response_item() {
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "msg-1".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: "final answer".into(),
                }],
                phase: Some(CoreMessagePhase::FinalAnswer),
                memory_citation: None,
            }),
            completed_at_ms: 123,
        }),
        EventMsg::RawResponseItem(protocol::protocol::RawResponseItemEvent {
            item: ResponseItem::Message {
                id: Some("msg-1".into()),
                role: "assistant".into(),
                content: vec![ContentItem::OutputText {
                    text: "final answer".into(),
                }],
                phase: Some(CoreMessagePhase::FinalAnswer),
            },
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "msg-1".into(),
            text: "final answer".into(),
            phase: Some(CoreMessagePhase::FinalAnswer),
            memory_citation: None,
            created_at_ms: Some(123),
        }]
    );
}

#[test]
fn maps_typed_child_completion_completed_to_collab_status_update() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-1".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}

#[test]
fn replay_skips_raw_subagent_notification_agent_item_when_typed_completion_exists() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "done".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".into(),
    )));
    let raw_message = serde_json::json!({
        "author": "/root/worker",
        "recipient": "/root",
        "other_recipients": [],
        "content": concat!(
            "<subagent_notification>\n",
            r#"{"agent_path":"/root/worker","status":{"completed":"done"}}"#,
            "\n</subagent_notification>"
        ),
        "operation": "childCompletion",
    })
    .to_string();
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ResponseItemCompleted(ResponseItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: ResponseItem::InterAgentCommunication {
                id: Some("collab-response-1".into()),
                communication,
            },
            completed_at_ms: 123,
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "raw-agent-message".into(),
                content: vec![CoreAgentMessageContent::Text { text: raw_message }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 124,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 1);
    assert!(matches!(
        turns[0].items[0],
        ThreadItem::CollabAgentStatusUpdate { .. }
    ));
}

#[test]
fn replay_keeps_raw_subagent_notification_without_typed_completion() {
    let raw_message = serde_json::json!({
        "author": "/root/worker",
        "recipient": "/root",
        "other_recipients": [],
        "content": concat!(
            "<subagent_notification>\n",
            r#"{"agent_path":"/root/worker","status":{"completed":"done"}}"#,
            "\n</subagent_notification>"
        ),
        "operation": "childCompletion",
    })
    .to_string();
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: "raw-agent-message".into(),
                content: vec![CoreAgentMessageContent::Text {
                    text: raw_message.clone(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 124,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "raw-agent-message".into(),
            text: raw_message,
            phase: None,
            memory_citation: None,
            created_at_ms: Some(124),
        }]
    );
}

#[test]
fn maps_legacy_response_item_completed_inter_agent_to_collab_message() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "progress".into(),
        InterAgentOperation::FollowupTask,
    )
    .with_trigger_turn(false);
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ResponseItemCompleted(ResponseItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: ResponseItem::InterAgentCommunication {
                id: Some("collab-response-1".into()),
                communication,
            },
            completed_at_ms: 123,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CollabAgentMessage {
            id: "collab-response-1".into(),
            operation: CollabAgentOperation::FollowupTask,
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            other_recipient_paths: Vec::new(),
            content: "progress".into(),
            content_parts: Vec::new(),
            trigger_turn: false,
            created_at_ms: Some(123),
        }]
    );
}

#[test]
fn maps_legacy_response_item_completed_child_completion_to_status_update() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ResponseItemCompleted(ResponseItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: ResponseItem::InterAgentCommunication {
                id: Some("collab-response-2".into()),
                communication,
            },
            completed_at_ms: 124,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-response-2".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}

#[test]
fn restores_typed_child_completion_without_turn_lifecycle() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false)
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let items = vec![RolloutItem::EventMsg(EventMsg::ItemCompleted(
        ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        },
    ))];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-1");
    assert_eq!(turns[0].status, TurnStatus::Completed);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-1".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}

#[test]
fn restores_typed_child_completion_before_turn_started_without_duplicate_turn() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let items = vec![
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-1".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-1");
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-1".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}

#[test]
fn restores_child_completion_inside_active_parent_turn_without_stealing_followup_items() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "parent-turn".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "child-completion-turn".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "parent continues".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "parent-turn".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "parent-turn");
    assert_eq!(
        turns[0].items,
        vec![
            ThreadItem::CollabAgentStatusUpdate {
                id: "collab-1".into(),
                sender_thread_id: None,
                sender_path: "/root/worker".into(),
                recipient_thread_id: None,
                recipient_path: "/root".into(),
                lifecycle_status: CollabAgentState {
                    path: Some("/root/worker".into()),
                    agent_nickname: None,
                    agent_role: None,
                    lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into(),)),
                    message: Some("completed".into()),
                },
            },
            ThreadItem::AgentMessage {
                id: "item-1".into(),
                text: "parent continues".into(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn restores_child_completion_after_aborted_parent_turn_as_separate_turn() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "parent-turn".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some("parent-turn".into()),
            reason: TurnAbortReason::Interrupted,
            completed_at: None,
            duration_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "child-completion-turn".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, "parent-turn");
    assert_eq!(turns[0].status, TurnStatus::Interrupted);
    assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
    assert_eq!(turns[1].id, "child-completion-turn");
    assert_eq!(turns[1].status, TurnStatus::Completed);
    assert_eq!(
        turns[1].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-1".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}

#[test]
fn restores_child_completion_after_failed_parent_turn_as_separate_turn() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".into(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "completed".into(),
    )));
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "parent-turn".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::Error(ErrorEvent {
            message: "stream failure".into(),
            codex_error_info: Some(ErrorInfo::ResponseStreamDisconnected {
                http_status_code: Some(502),
            }),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "child-completion-turn".into(),
            item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
                id: "collab-1".into(),
                communication,
            }),
            completed_at_ms: 123,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, "parent-turn");
    assert_eq!(turns[0].status, TurnStatus::Failed);
    assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
    assert_eq!(turns[1].id, "child-completion-turn");
    assert_eq!(turns[1].status, TurnStatus::Completed);
    assert_eq!(
        turns[1].items,
        vec![ThreadItem::CollabAgentStatusUpdate {
            id: "collab-1".into(),
            sender_thread_id: None,
            sender_path: "/root/worker".into(),
            recipient_thread_id: None,
            recipient_path: "/root".into(),
            lifecycle_status: CollabAgentState {
                path: Some("/root/worker".into()),
                agent_nickname: None,
                agent_role: None,
                lifecycle_status: ThreadLifecycleStatus::completed(Some("completed".into())),
                message: Some("completed".into()),
            },
        }]
    );
}
#[test]
fn replays_payload_free_model_stream_recovery_fact() {
    let items = vec![RolloutItem::EventMsg(EventMsg::ModelStreamRecovery(
        protocol::protocol::ModelStreamRecoveryEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            recovery_id: "model-stream-recovery-turn-1-1".into(),
            committed_item_count: 2,
            reason: protocol::protocol::ModelStreamRecoveryReason::StreamDisconnected,
            occurred_at_ms: 42,
        },
    ))];

    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-1");
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::ModelStreamRecovery {
            id: "model-stream-recovery-turn-1-1".into(),
            committed_item_count: 2,
            reason: protocol::protocol::ModelStreamRecoveryReason::StreamDisconnected,
            occurred_at_ms: 42,
        }]
    );
}

#[test]
fn retracts_only_from_the_target_turn_when_item_ids_repeat() {
    let thread_id = ThreadId::new();
    let recovery = |turn_id: &str| {
        RolloutItem::EventMsg(EventMsg::ModelStreamRecovery(
            protocol::protocol::ModelStreamRecoveryEvent {
                thread_id,
                turn_id: turn_id.into(),
                recovery_id: "repeated-id".into(),
                committed_item_count: 1,
                reason: protocol::protocol::ModelStreamRecoveryReason::StreamDisconnected,
                occurred_at_ms: 42,
            },
        ))
    };
    let items = vec![
        recovery("turn-1"),
        recovery("turn-2"),
        RolloutItem::EventMsg(EventMsg::ItemRetracted(
            protocol::protocol::ItemRetractedEvent {
                thread_id,
                turn_id: "turn-2".into(),
                item_ids: vec!["repeated-id".into()],
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-1");
    assert_eq!(turns[0].items.len(), 1);
}

#[test]
fn cold_replay_retraction_preserves_completed_item_from_earlier_attempt() {
    let thread_id = ThreadId::new();
    let mut items = vec![
        RolloutItem::EventMsg(EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                thread_id,
                turn_id: "turn-1".into(),
                item: protocol::items::TurnItem::Plan(protocol::items::PlanItem {
                    id: "plan-attempt-first".into(),
                    text: "keep plan".into(),
                }),
                completed_at_ms: 1,
            },
        )),
        RolloutItem::EventMsg(EventMsg::PatchApplyBegin(
            protocol::protocol::PatchApplyBeginEvent {
                call_id: "patch-attempt-first".into(),
                turn_id: "turn-1".into(),
                auto_approved: true,
                changes: std::collections::HashMap::new(),
            },
        )),
        RolloutItem::EventMsg(EventMsg::PatchApplyEnd(
            protocol::protocol::PatchApplyEndEvent {
                call_id: "patch-attempt-first".into(),
                turn_id: "turn-1".into(),
                stdout: "keep patch".into(),
                stderr: String::new(),
                success: true,
                changes: std::collections::HashMap::new(),
                status: protocol::protocol::PatchApplyStatus::Completed,
            },
        )),
        RolloutItem::EventMsg(EventMsg::WebSearchBegin(
            protocol::protocol::WebSearchBeginEvent {
                call_id: "web-attempt-first".into(),
                turn_id: "turn-1".into(),
            },
        )),
        RolloutItem::EventMsg(EventMsg::WebSearchEnd(
            protocol::protocol::WebSearchEndEvent {
                call_id: "web-attempt-first".into(),
                query: "keep web".into(),
                action: protocol::models::WebSearchAction::Other,
            },
        )),
        RolloutItem::EventMsg(EventMsg::ImageGenerationBegin(
            protocol::protocol::ImageGenerationBeginEvent {
                call_id: "image-attempt-first".into(),
                turn_id: "turn-1".into(),
                arguments: serde_json::json!({"prompt": "keep image"}),
            },
        )),
        RolloutItem::EventMsg(EventMsg::ImageGenerationEnd(
            protocol::protocol::ImageGenerationEndEvent {
                call_id: "image-attempt-first".into(),
                status: "completed".into(),
                arguments: serde_json::json!({"prompt": "keep image"}),
                revised_prompt: None,
                result: "keep image".into(),
                saved_path: None,
                image_url: None,
            },
        )),
    ];
    items.push(RolloutItem::EventMsg(EventMsg::ItemRetracted(
        protocol::protocol::ItemRetractedEvent {
            thread_id,
            turn_id: "turn-1".into(),
            item_ids: vec![
                "plan-attempt-second".into(),
                "reasoning-attempt-second".into(),
                "patch-attempt-second".into(),
                "web-attempt-second".into(),
                "image-attempt-second".into(),
            ],
        },
    )));
    items.extend([
        RolloutItem::EventMsg(EventMsg::PatchApplyBegin(
            protocol::protocol::PatchApplyBeginEvent {
                call_id: "patch-attempt-second".into(),
                turn_id: "turn-1".into(),
                auto_approved: true,
                changes: std::collections::HashMap::new(),
            },
        )),
        RolloutItem::EventMsg(EventMsg::PatchApplyEnd(
            protocol::protocol::PatchApplyEndEvent {
                call_id: "patch-attempt-second".into(),
                turn_id: "turn-1".into(),
                stdout: "keep second patch".into(),
                stderr: String::new(),
                success: true,
                changes: std::collections::HashMap::new(),
                status: protocol::protocol::PatchApplyStatus::Completed,
            },
        )),
    ]);

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 5);
    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(app_server_protocol::ThreadItem::id)
            .collect::<Vec<_>>(),
        vec![
            "plan-attempt-first",
            "patch-attempt-first",
            "web-attempt-first",
            "image-attempt-first",
            "patch-attempt-second",
        ]
    );
}

#[test]
fn provisional_item_start_retracted_keeps_completed_item_from_earlier_attempt() {
    let thread_id = protocol::ThreadId::new();
    let items = vec![
        protocol::protocol::RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                thread_id,
                turn_id: "turn-1".into(),
                item: protocol::items::TurnItem::Plan(protocol::items::PlanItem {
                    id: "provider-plan-attempt-first".into(),
                    text: "keep committed".into(),
                }),
                completed_at_ms: 1,
            },
        )),
        protocol::protocol::RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemStarted(
            protocol::protocol::ItemStartedEvent {
                thread_id,
                turn_id: "turn-1".into(),
                item: protocol::items::TurnItem::Plan(protocol::items::PlanItem {
                    id: "provider-plan-attempt-second".into(),
                    text: "discard provisional".into(),
                }),
                started_at_ms: 2,
            },
        )),
        protocol::protocol::RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemRetracted(
            protocol::protocol::ItemRetractedEvent {
                thread_id,
                turn_id: "turn-1".into(),
                item_ids: vec!["provider-plan-attempt-second".into()],
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::Plan {
            id: "provider-plan-attempt-first".into(),
            text: "keep committed".into(),
        }]
    );
}

/// A durable `ResponseItem::McpInput` must survive the rollout serde round-trip
/// and project into a `ThreadItem::McpInput` conversation row with its
/// provenance facts intact.
#[test]
fn mcp_input_response_item_round_trips_and_projects_with_source() {
    let item = RolloutItem::ResponseItem(ResponseItem::McpInput {
        id: Some("input-item-1".to_string()),
        input: protocol::mcp_input::McpInput {
            kind: protocol::mcp_input::McpInputKind::McpServer,
            server_name: "lark".to_string(),
            text: Some("hello from lark".to_string()),
            attachments: Vec::new(),
            content: serde_json::json!({"hello": "world"}),
            source: Some(protocol::mcp_input::McpInputSource {
                kind: protocol::mcp_input::McpInputSourceKind::ExternalApp,
                label: Some("飞书".to_string()),
            }),
            created_at_ms: Some(1_700_000_000_000),
        },
    });

    // Serialize exactly as the rollout recorder would, then deserialize back.
    let line = serde_json::to_string(&item).expect("mcp input should serialize");
    let restored: RolloutItem = serde_json::from_str(&line).expect("mcp input should deserialize");
    let RolloutItem::ResponseItem(ResponseItem::McpInput { input, .. }) = &restored else {
        panic!("round-trip must preserve the McpInput variant");
    };
    assert_eq!(input.server_name, "lark");
    assert_eq!(input.content, serde_json::json!({"hello": "world"}));

    // The display projection must surface the input as a dedicated row, not a
    // user message, and preserve all structured facts.
    let turns = build_turns_from_rollout_items(std::slice::from_ref(&restored));
    let items = turns.iter().flat_map(|turn| turn.items.iter()).collect::<Vec<_>>();
    // `ResponseItem::McpInput.id` is display-only and skipped on the wire, so
    // the round-tripped row derives a fresh display id.
    let [ThreadItem::McpInput { id, server_name, source, text, created_at_ms, .. }] = items.as_slice() else {
        panic!("expected exactly one projected McpInput item, got {items:?}");
    };
    assert!(id.starts_with("mcp-input-"));
    assert_eq!(server_name, "lark");
    assert_eq!(text.as_deref(), Some("hello from lark"));
    let source = source.as_ref().expect("source must be preserved");
    assert_eq!(source.kind, protocol::mcp_input::McpInputSourceKind::ExternalApp);
    assert_eq!(source.label.as_deref(), Some("飞书"));
    assert_eq!(*created_at_ms, Some(1_700_000_000_000));
}

/// Old rollouts have no `source` and no item id; the projection must still
/// produce a row with a fresh display id.
#[test]
fn mcp_input_without_source_projects_with_derived_id() {
    let item = RolloutItem::ResponseItem(ResponseItem::McpInput {
        id: None,
        input: protocol::mcp_input::McpInput {
            kind: protocol::mcp_input::McpInputKind::McpServer,
            server_name: "github".to_string(),
            text: None,
            attachments: Vec::new(),
            content: serde_json::json!({"hello": "world"}),
            source: None,
            created_at_ms: None,
        },
    });
    let turns = build_turns_from_rollout_items(std::slice::from_ref(&item));
    let items = turns.iter().flat_map(|turn| turn.items.iter()).collect::<Vec<_>>();
    let [ThreadItem::McpInput { id, source, server_name, .. }] = items.as_slice() else {
        panic!("expected exactly one projected McpInput item, got {items:?}");
    };
    assert!(id.starts_with("mcp-input-"));
    assert_eq!(*source, None);
    assert_eq!(server_name, "github");

    // Replaying the same rollout must derive the same id.
    let replay = build_turns_from_rollout_items(std::slice::from_ref(&item));
    let replay_items = replay.iter().flat_map(|turn| turn.items.iter()).collect::<Vec<_>>();
    let [ThreadItem::McpInput { id: replay_id, .. }] = replay_items.as_slice() else {
        panic!("expected one projected McpInput item on replay, got {replay_items:?}");
    };
    assert_eq!(id, replay_id);
}
