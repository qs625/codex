use super::*;

#[test]
fn keeps_unmarked_event_driven_tool_json_as_agent_message() {
    let message = serde_json::json!({
        "tool": "process_exit_subscribe",
        "title": "Process exited",
        "text": "[Process exit subscription] Session 42 exited with code 0",
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: message.clone(),
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: message,
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn filters_malformed_event_driven_tool_marker_as_agent_message() {
    let message = concat!(
        "<event_driven_tool>",
        r#"{"tool":"process_exit_subscribe","title":"Process exited""#,
        "</event_driven_tool>"
    )
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message,
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert!(turns.is_empty());
}

#[test]
fn keeps_unknown_inter_agent_shaped_json_as_agent_message() {
    let message = serde_json::json!({
        "author": "/root/worker",
        "recipient": "/root",
        "content": "plain assistant json",
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: message.clone(),
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: message,
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn keeps_ordinary_json_with_operation_as_agent_message() {
    let message = serde_json::json!({
        "author": "/root/worker",
        "recipient": "/root",
        "content": "plain assistant json",
        "operation": "sendMessage",
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: message.clone(),
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: message,
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn filters_raw_inter_agent_envelope_with_unknown_or_null_operation() {
    for operation in [
        serde_json::Value::Null,
        serde_json::Value::String("mysteryOperation".to_string()),
        serde_json::Value::Number(1.into()),
    ] {
        let message = serde_json::json!({
            "author": "/root/worker",
            "recipient": "/root",
            "content": "legacy message",
            "operation": operation,
            "content_parts": [],
            "trigger_turn": false,
        })
        .to_string();
        let events = [EventMsg::AgentMessage(AgentMessageEvent {
            message,
            phase: None,
            memory_citation: None,
        })];

        let mut builder = ThreadHistoryBuilder::new();
        for event in &events {
            builder.handle_event(event);
        }
        let turns = builder.finish();

        assert!(turns.is_empty());
    }
}

#[test]
fn filters_nullable_raw_inter_agent_envelope_without_displaying_json() {
    let message = serde_json::json!({
        "author": "/cp_http_api/frontend_taskstatus_fix_2",
        "recipient": "/cp_http_api",
        "other_recipients": [],
        "content": "typecheck is available ...",
        "content_parts": [],
        "operation": null,
        "trigger_turn": false,
        "sender_thread_id": null,
        "recipient_thread_id": null,
        "status": null,
        "lifecycle_status": null,
        "agent_nickname": null,
        "agent_role": null,
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message,
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert!(turns.is_empty());
}

#[test]
fn filters_status_message_raw_inter_agent_envelope_without_displaying_json() {
    let message = serde_json::json!({
        "author": "/cp_http_api/owner_infra",
        "recipient": "/cp_http_api",
        "other_recipients": [],
        "content": "status update",
        "content_parts": [],
        "operation": "message",
        "trigger_turn": false,
        "sender_thread_id": null,
        "recipient_thread_id": null,
        "status": {
            "in_progress": true
        },
        "lifecycle_status": null,
        "agent_nickname": null,
        "agent_role": null,
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message,
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert!(turns.is_empty());
}

#[test]
fn filters_nullable_raw_inter_agent_envelope_user_message() {
    let message = serde_json::json!({
        "author": "/cp_http_api/frontend_taskstatus_fix_2",
        "recipient": "/cp_http_api",
        "other_recipients": [],
        "content": "typecheck is available ...",
        "content_parts": [],
        "operation": null,
        "trigger_turn": false,
        "sender_thread_id": null,
        "recipient_thread_id": null,
        "status": null,
        "lifecycle_status": null,
        "agent_nickname": null,
        "agent_role": null,
    })
    .to_string();
    let events = [EventMsg::UserMessage(UserMessageEvent {
        message,
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert!(turns.is_empty());
}

#[test]
fn keeps_ordinary_user_json_with_operation_in_history() {
    let message = serde_json::json!({
        "author": "/root/worker",
        "recipient": "/root",
        "content": "plain user json",
        "operation": "sendMessage",
    })
    .to_string();
    let events = [EventMsg::UserMessage(UserMessageEvent {
        message: message.clone(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![UserInput::Text {
                text: message,
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn filters_raw_command_execution_notification_envelope_without_displaying_json() {
    let message = serde_json::json!({
        "type": "command_execution_notification",
        "command_item_id": "call_OGVf4iCZPdZ19BGEqkwvD7UM",
        "kind": "exit",
        "message": "Command call_OGVf4iCZPdZ19BGEqkwvD7UM has exited with code 0.",
        "output": "cargo test: 3 passed, 206 filtered out (2 suites, 0.00s)\n",
        "exit_code": 0,
        "created_at_ms": 1787215776940_i64,
    })
    .to_string();

    for event in [
        EventMsg::AgentMessage(AgentMessageEvent {
            message: message.clone(),
            phase: None,
            memory_citation: None,
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: message,
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }),
    ] {
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_event(&event);
        let turns = builder.finish();

        assert!(turns.is_empty());
    }
}

#[test]
fn preserves_command_execution_notification_like_json_as_agent_message() {
    let message = serde_json::json!({
        "type": "command_execution_notification",
        "note": "this is documentation",
    })
    .to_string();
    let events = [EventMsg::AgentMessage(AgentMessageEvent {
        message: message.clone(),
        phase: None,
        memory_citation: None,
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: message,
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn filters_raw_send_message_envelope_as_agent_message() {
    for operation in ["sendMessage", "send_message"] {
        let message = serde_json::json!({
            "author": "/root/worker",
            "recipient": "/root",
            "content": "legacy message",
            "operation": operation,
            "content_parts": [],
            "trigger_turn": false,
        })
        .to_string();
        let events = [EventMsg::AgentMessage(AgentMessageEvent {
            message,
            phase: None,
            memory_citation: None,
        })];

        let mut builder = ThreadHistoryBuilder::new();
        for event in &events {
            builder.handle_event(event);
        }
        let turns = builder.finish();

        assert!(turns.is_empty());
    }
}

#[test]
fn preserves_loaded_skills_in_user_message_history() {
    let skill_path = test_path_buf("/tmp/skills/demo/SKILL.md");
    let events = vec![EventMsg::UserMessage(UserMessageEvent {
        message: "Use the selected skill.".into(),
        images: None,
        local_images: Vec::new(),
        skills: vec![UserMessageSkill {
            name: "demo".into(),
            path: skill_path.clone(),
        }],
        text_elements: Vec::new(),
    })];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }

    let turns = builder.finish();

    assert_eq!(
        turns[0].items[0],
        ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![
                UserInput::Skill {
                    name: "demo".into(),
                    path: skill_path,
                },
                UserInput::Text {
                    text: "Use the selected skill.".into(),
                    text_elements: Vec::new(),
                },
            ],
            model_input_provenance: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn typed_user_completion_suppresses_later_native_legacy_alias() {
    let turn_id = "turn-1";
    let thread_id = ThreadId::new();
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.to_string(),
            item: CoreTurnItem::UserMessage(CoreUserMessageItem {
                id: "user-item-id".to_string(),
                content: vec![protocol::user_input::UserInput::Text {
                    text: "hello".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: Some(protocol::items::ModelInputProvenance {
                    segments: Vec::new(),
                }),
            }),
            completed_at_ms: 1,
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "hello".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: turn_id.to_string(),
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
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::UserMessage {
            id: "user-item-id".into(),
            content: vec![UserInput::Text {
                text: "hello".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: Some(protocol::items::ModelInputProvenance {
                segments: Vec::new(),
            }),
            created_at_ms: Some(1),
        }
    );
}

#[test]
fn typed_user_completion_builds_external_user_message_without_legacy_event() {
    let turn_id = "turn-external";
    let thread_id = ThreadId::new();
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.to_string(),
            item: CoreTurnItem::UserMessage(CoreUserMessageItem {
                id: "external-user-item".to_string(),
                content: vec![protocol::user_input::UserInput::Text {
                    text: "resume external work".into(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: turn_id.to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: "external-user-item".into(),
            content: vec![UserInput::Text {
                text: "resume external work".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: Some(1),
        }]
    );
}

#[test]
fn preserves_agent_message_phase_in_history() {
    let events = vec![EventMsg::AgentMessage(AgentMessageEvent {
        message: "Final reply".into(),
        phase: Some(CoreMessagePhase::FinalAnswer),
        memory_citation: None,
    })];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: "Final reply".into(),
            phase: Some(MessagePhase::FinalAnswer),
            memory_citation: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn filters_raw_subagent_notification_user_message() {
    let events = vec![EventMsg::UserMessage(UserMessageEvent {
        message: raw_subagent_notification_message(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    })];

    let turns = build_turns_from_rollout_items(&rollout_items_from_events(events));

    assert!(turns.is_empty());
}

#[test]
fn preserves_user_message_that_mentions_subagent_notification_marker() {
    let message = "Please inspect <subagent_notification> output".to_string();
    let events = vec![EventMsg::UserMessage(UserMessageEvent {
        message: message.clone(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    })];

    let turns = build_turns_from_rollout_items(&rollout_items_from_events(events));

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![UserInput::Text {
                text: message,
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn preserves_raw_marker_text_with_skills() {
    let skill_path = test_path_buf("/tmp/skills/demo/SKILL.md");
    let events = vec![EventMsg::UserMessage(UserMessageEvent {
        message: raw_subagent_notification_message(),
        images: None,
        local_images: Vec::new(),
        skills: vec![UserMessageSkill {
            name: "demo".into(),
            path: skill_path.clone(),
        }],
        text_elements: Vec::new(),
    })];

    let turns = build_turns_from_rollout_items(&rollout_items_from_events(events));

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![
                UserInput::Skill {
                    name: "demo".into(),
                    path: skill_path,
                },
                UserInput::Text {
                    text: raw_subagent_notification_message(),
                    text_elements: Vec::new(),
                },
            ],
            model_input_provenance: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn ignores_non_plan_item_lifecycle_events() {
    let turn_id = "turn-1";
    let thread_id = ThreadId::new();
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "hello".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::ItemStarted(ItemStartedEvent {
            thread_id,
            turn_id: turn_id.to_string(),
            item: CoreTurnItem::UserMessage(CoreUserMessageItem {
                id: "user-item-id".to_string(),
                content: Vec::new(),
                model_input_provenance: None,
            }),
            started_at_ms: 0,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: turn_id.to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
    ];

    let turns = build_turns_from_rollout_items(&rollout_items_from_events(events));

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![UserInput::Text {
                text: "hello".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }
    );
}

/// A typed app-dom conversation annotation, used to pin legacy-alias suppression.
fn app_annotation() -> protocol::user_input::UserInput {
    protocol::user_input::UserInput::ConversationAnnotation {
        id: "annotation-1".into(),
        destination_thread_id: "thread-1".into(),
        source: ConversationAnnotationSource::AppDom {
            surface: "morpheus_app".into(),
        },
        comment: "Tighten this response.".into(),
        selections: vec![ConversationAnnotationSelection::AppDom {
            id: "selection-1".into(),
            ordinal: 1,
            summary: "Assistant response".into(),
            comment: "Tighten this response.".into(),
            descriptor: AppDomAnnotationDescriptor {
                surface: "morpheus_app".into(),
                region: "conversation".into(),
                tag: "article".into(),
                role: Some("article".into()),
                label: Some("Assistant response".into()),
                text_excerpt: None,
                ancestry_hints: Vec::new(),
            },
        }],
    }
}

fn typed_user_completion(
    turn_id: &str,
    input: &protocol::user_input::UserInput,
) -> ItemCompletedEvent {
    ItemCompletedEvent {
        thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
            .expect("thread id"),
        turn_id: turn_id.into(),
        item: CoreTurnItem::UserMessage(CoreUserMessageItem::new(std::slice::from_ref(input))),
        completed_at_ms: 1,
    }
}

fn legacy_user(message: &str) -> UserMessageEvent {
    UserMessageEvent {
        message: message.into(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    }
}

#[test]
fn replay_suppresses_empty_legacy_agent_message_without_consuming_item_id() {
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_agent_message(String::new(), None, None);

    assert_eq!(builder.next_item_id(), "item-1");
    assert!(builder.finish().is_empty());
}

#[test]
fn typed_app_annotation_is_authoritative_over_lossy_legacy_user_alias() {
    let annotation = app_annotation();
    let completed = typed_user_completion("turn-1", &annotation);
    let typed_id = completed.item.id();
    let mut builder = ThreadHistoryBuilder::new();

    builder.handle_item_completed(&completed);
    builder.handle_user_message(&legacy_user(
        "Conversation annotation\nAnnotation: internal metadata",
    ));

    let turns = builder.finish();
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: typed_id,
            content: vec![annotation.into()],
            model_input_provenance: None,
            created_at_ms: Some(1),
        }]
    );
}

#[test]
fn typed_annotation_model_input_provenance_survives_rollout_replay() {
    let annotation = app_annotation();
    let expected = "exact provider annotation input".to_string();
    let mut completed = typed_user_completion("turn-1", &annotation);
    let CoreTurnItem::UserMessage(user_message) = &mut completed.item else {
        panic!("expected typed user message");
    };
    user_message.model_input_provenance = Some(protocol::items::ModelInputProvenance {
        segments: vec![protocol::items::ModelInputProvenanceSegment {
            source_input_index: 0,
            content: vec![protocol::models::ContentItem::InputText {
                text: expected.clone(),
            }],
        }],
    });
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_item_completed(&completed);

    let turns = builder.finish();
    let [
        ThreadItem::UserMessage {
            model_input_provenance: Some(provenance),
            ..
        },
    ] = turns[0].items.as_slice()
    else {
        panic!("expected replayed provenance");
    };
    assert_eq!(provenance.segments[0].source_input_index, 0);
    assert_eq!(
        provenance.segments[0].content,
        vec![protocol::models::ContentItem::InputText { text: expected }]
    );
}

#[test]
fn consecutive_legacy_only_user_messages_remain_distinct_turns() {
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_user_message(&legacy_user("first"));
    builder.handle_user_message(&legacy_user("second"));

    let turns = builder.finish();
    assert_eq!(turns.len(), 2);
    assert!(matches!(
        &turns[0].items[..],
        [ThreadItem::UserMessage { content, .. }]
            if content == &vec![UserInput::Text {
                text: "first".into(),
                text_elements: Vec::new(),
            }]
    ));
    assert!(matches!(
        &turns[1].items[..],
        [ThreadItem::UserMessage { content, .. }]
            if content == &vec![UserInput::Text {
                text: "second".into(),
                text_elements: Vec::new(),
            }]
    ));
}

#[test]
fn legacy_first_user_alias_is_replaced_by_typed_completion() {
    let annotation = app_annotation();
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_user_message(&legacy_user("lossy alias"));
    let turn_id = builder
        .current_turn
        .as_ref()
        .expect("legacy turn")
        .id
        .clone();
    let completed = typed_user_completion(&turn_id, &annotation);
    let typed_id = completed.item.id();

    builder.handle_item_completed(&completed);

    let turns = builder.finish();
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: typed_id,
            content: vec![annotation.into()],
            model_input_provenance: None,
            created_at_ms: Some(1),
        }]
    );
}

#[test]
fn typed_alias_pending_does_not_suppress_a_later_turn_legacy_message() {
    let annotation = app_annotation();
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_item_completed(&typed_user_completion("turn-1", &annotation));
    builder.finish_current_turn();
    builder.handle_user_message(&legacy_user("next turn"));

    let turns = builder.finish();
    assert_eq!(turns.len(), 2);
    assert!(matches!(
        &turns[1].items[..],
        [ThreadItem::UserMessage { content, .. }]
            if content == &vec![UserInput::Text {
                text: "next turn".into(),
                text_elements: Vec::new(),
            }]
    ));
}
