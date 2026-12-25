use super::*;

#[test]
fn raw_assistant_response_item_does_not_update_current_turn_display() {
    let events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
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
    assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
}

#[test]
fn rollout_response_items_do_not_rebuild_display_items() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: Some("msg-1".into()),
            role: "assistant".into(),
            content: vec![ContentItem::OutputText {
                text: "hello from replay".into(),
            }],
            phase: Some(CoreMessagePhase::FinalAnswer),
        }),
        RolloutItem::ResponseItem(ResponseItem::EventDrivenTool {
            id: Some("trigger-1".into()),
            trigger: EventDrivenToolTrigger {
                tool: "event_command_subscribe".into(),
                title: "Event triggered".into(),
                text: "tick".into(),
            },
        }),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
}

#[test]
fn rollout_turn_context_restores_following_implicit_user_turn_id() {
    let items = vec![
        RolloutItem::TurnContext(turn_context_item_with_id("turn-from-context")),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "hello".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-from-context");
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::UserMessage {
            id: "item-1".into(),
            content: vec![UserInput::Text {
                text: "hello".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn rollout_turn_context_ignores_initial_response_item_context() {
    let items = vec![
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: Some("developer-context".into()),
                role: "developer".into(),
                content: vec![ContentItem::InputText {
                    text: "<permissions instructions>\nSandbox: workspace-write\n</permissions instructions>"
                        .into(),
                }],
                phase: None,
            }),
            RolloutItem::TurnContext(turn_context_item_with_id("turn-from-context")),
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "hello".into(),
                images: None,
                text_elements: Vec::new(),
                local_images: Vec::new(),
                skills: Vec::new(),
            })),
        ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-from-context");
    assert_eq!(turns[0].items.len(), 1);
    assert!(matches!(turns[0].items[0], ThreadItem::UserMessage { .. }));
}

#[test]
fn preserves_legitimate_repeated_legacy_agent_messages() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-a".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "repeat me".into(),
            phase: Some(CoreMessagePhase::Commentary),
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "repeat me".into(),
            phase: Some(CoreMessagePhase::Commentary),
            memory_citation: None,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![
            ThreadItem::AgentMessage {
                id: "item-1".into(),
                text: "repeat me".into(),
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
                created_at_ms: None,
            },
            ThreadItem::AgentMessage {
                id: "item-2".into(),
                text: "repeat me".into(),
                phase: Some(CoreMessagePhase::Commentary),
                memory_citation: None,
                created_at_ms: None,
            },
        ]
    );
}

#[test]
fn reconstructs_declined_exec_and_patch_items() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "run tools".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-declined".into(),
            process_id: Some("pid-2".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            command: vec!["ls".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown { cmd: "ls".into() }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: String::new(),
            stderr: "exec command rejected by user".into(),
            aggregated_output: "exec command rejected by user".into(),
            exit_code: -1,
            duration: Duration::ZERO,
            formatted_output: String::new(),
            status: CoreExecCommandStatus::Declined,
        }),
        EventMsg::PatchApplyEnd(PatchApplyEndEvent {
            call_id: "patch-declined".into(),
            turn_id: "turn-1".into(),
            stdout: String::new(),
            stderr: "patch rejected by user".into(),
            success: false,
            changes: [(
                PathBuf::from("README.md"),
                protocol::protocol::FileChange::Add {
                    content: "hello\n".into(),
                },
            )]
            .into_iter()
            .collect(),
            status: CorePatchApplyStatus::Declined,
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 3);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::CommandExecution {
            id: "exec-declined".into(),
            command: "ls".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: Some("pid-2".into()),
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Declined,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "ls".into(),
            }],
            aggregated_output: Some("exec command rejected by user".into()),
            exit_code: Some(-1),
            duration_ms: Some(0),
            created_at_ms: None,
        }
    );
    assert_eq!(
        turns[0].items[2],
        ThreadItem::FileChange {
            id: "patch-declined".into(),
            changes: vec![FileUpdateChange {
                path: "README.md".into(),
                kind: PatchChangeKind::Add,
                diff: "hello\n".into(),
            }],
            status: PatchApplyStatus::Declined,
            created_at_ms: None,
        }
    );
}

#[test]
fn reconstructs_declined_guardian_command_item() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "review this command".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::GuardianAssessment(GuardianAssessmentEvent {
            id: "review-guardian-exec".into(),
            target_item_id: Some("guardian-exec".into()),
            turn_id: "turn-1".into(),
            started_at_ms: 1_000,
            completed_at_ms: None,
            status: GuardianAssessmentStatus::InProgress,
            risk_level: None,
            user_authorization: None,
            rationale: None,
            decision_source: None,
            action: serde_json::from_value(serde_json::json!({
                "type": "command",
                "source": "shell",
                "command": "rm -rf /tmp/guardian",
                "cwd": test_path_buf("/tmp"),
            }))
            .expect("guardian action"),
        }),
        EventMsg::GuardianAssessment(GuardianAssessmentEvent {
            id: "review-guardian-exec".into(),
            target_item_id: Some("guardian-exec".into()),
            turn_id: "turn-1".into(),
            started_at_ms: 1_000,
            completed_at_ms: Some(1_042),
            status: GuardianAssessmentStatus::Denied,
            risk_level: Some(protocol::protocol::GuardianRiskLevel::High),
            user_authorization: Some(protocol::protocol::GuardianUserAuthorization::Low),
            rationale: Some("Would delete user data.".into()),
            decision_source: Some(protocol::protocol::GuardianAssessmentDecisionSource::Agent),
            action: serde_json::from_value(serde_json::json!({
                "type": "command",
                "source": "shell",
                "command": "rm -rf /tmp/guardian",
                "cwd": test_path_buf("/tmp"),
            }))
            .expect("guardian action"),
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 2);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::CommandExecution {
            id: "guardian-exec".into(),
            command: "rm -rf /tmp/guardian".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: None,
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Declined,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "rm -rf /tmp/guardian".into(),
            }],
            aggregated_output: None,
            exit_code: None,
            duration_ms: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn reconstructs_in_progress_guardian_execve_item() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "run a subcommand".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::GuardianAssessment(GuardianAssessmentEvent {
            id: "review-guardian-execve".into(),
            target_item_id: Some("guardian-execve".into()),
            turn_id: "turn-1".into(),
            started_at_ms: 2_000,
            completed_at_ms: None,
            status: GuardianAssessmentStatus::InProgress,
            risk_level: None,
            user_authorization: None,
            rationale: None,
            decision_source: None,
            action: serde_json::from_value(serde_json::json!({
                "type": "execve",
                "source": "shell",
                "program": "/bin/rm",
                "argv": ["/usr/bin/rm", "-f", "/tmp/file.sqlite"],
                "cwd": test_path_buf("/tmp"),
            }))
            .expect("guardian action"),
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 2);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::CommandExecution {
            id: "guardian-execve".into(),
            command: "/bin/rm -f /tmp/file.sqlite".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: None,
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::InProgress,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "/bin/rm -f /tmp/file.sqlite".into(),
            }],
            aggregated_output: None,
            exit_code: None,
            duration_ms: None,
            created_at_ms: None,
        }
    );
}

#[test]
fn assigns_late_exec_completion_to_original_turn() {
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
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-late".into(),
            process_id: Some("pid-42".into()),
            turn_id: "turn-a".into(),
            completed_at_ms: 0,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: "done\n".into(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: "done\n".into(),
            status: CoreExecCommandStatus::Completed,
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
    assert_eq!(turns[0].items.len(), 2);
    assert_eq!(turns[1].items.len(), 1);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::CommandExecution {
            id: "exec-late".into(),
            command: "echo done".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: Some("pid-42".into()),
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Completed,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "echo done".into(),
            }],
            aggregated_output: Some("done\n".into()),
            exit_code: Some(0),
            duration_ms: Some(5),
            created_at_ms: None,
        }
    );
}

#[test]
fn keeps_late_turn_scoped_item_on_its_own_turn_without_polluting_active_turn() {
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
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-unknown-turn".into(),
            process_id: Some("pid-42".into()),
            turn_id: "turn-missing".into(),
            completed_at_ms: 0,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: "done\n".into(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: "done\n".into(),
            status: CoreExecCommandStatus::Completed,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-b".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
    ];

    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();
    // The late exec belongs to a turn the builder no longer tracks (it was
    // forgotten). It must be kept on its own turn entry, not folded into
    // the active turn-b and not dropped.
    assert_eq!(turns.len(), 3);
    // turn-a finished; the late turn-missing item is attached to its own
    // turn entry (pushed while turn-b is still current); turn-b finishes
    // last.
    assert_eq!(turns[0].id, "turn-a");
    assert_eq!(turns[1].id, "turn-missing");
    assert_eq!(turns[2].id, "turn-b");
    assert_eq!(turns[0].items.len(), 1);
    assert_eq!(turns[1].items.len(), 1);
    assert!(matches!(
        &turns[1].items[0],
        ThreadItem::CommandExecution { id, .. } if id == "exec-unknown-turn"
    ));
    // The active turn-b is not polluted by turn-missing's item.
    assert_eq!(
        turns[2].items,
        vec![ThreadItem::UserMessage {
            id: "item-2".into(),
            content: vec![UserInput::Text {
                text: "second".into(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }]
    );
}

#[test]
fn late_item_for_rolled_back_turn_is_not_resurrected() {
    // turn-a is finished then rolled back. A late exec for turn-a that
    // arrives after turn-b starts must NOT revive turn-a.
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
        EventMsg::ThreadRolledBack(ThreadRolledBackEvent { num_turns: 1 }),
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
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-rolled-back".into(),
            process_id: Some("pid-42".into()),
            turn_id: "turn-a".into(),
            completed_at_ms: 0,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: "done\n".into(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: "done\n".into(),
            status: CoreExecCommandStatus::Completed,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-b".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
    ];
    let mut builder = ThreadHistoryBuilder::new();
    for event in &events {
        builder.handle_event(event);
    }
    let turns = builder.finish();
    assert!(
        turns.iter().all(|turn| turn.id != "turn-a"),
        "rolled-back turn-a must not be resurrected by a late item: {turns:?}"
    );
    assert!(
        !turns
            .iter()
            .flat_map(|turn| &turn.items)
            .any(|item| item.id() == "exec-rolled-back"),
        "the late item of a rolled-back turn must not appear"
    );
    // turn-b is untouched by the late turn-a item.
    let turn_b = turns
        .iter()
        .find(|turn| turn.id == "turn-b")
        .expect("turn-b");
    assert_eq!(turn_b.items.len(), 1);
}

#[test]
fn late_compaction_completion_for_forgotten_turn_attaches_to_its_own_turn() {
    // The strict upsert path is shared with `handle_context_compaction_completed`.
    // A late ContextCompaction completion for a turn the builder forgot (while
    // another turn is active) must attach to that turn, not the active one and
    // not be silently dropped.
    //
    // The live builder forgets finished turns via `reset()` (a rejoin/terminal
    // reset). Reproduce that here so the item genuinely reaches the shared
    // strict branch rather than the `self.turns` lookup that still holds turn-y.
    let thread_id = ThreadId::new();
    let compaction = CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
        id: "compact-forgotten".into(),
        summary: None,
        replacement_history: Vec::new(),
    });
    let mut builder = ThreadHistoryBuilder::new();
    // turn-y runs and completes.
    let turn_y_events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-y".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-y".into(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }),
    ];
    for event in &turn_y_events {
        builder.handle_event(event);
    }
    // The builder forgets the finished turn (rejoin/terminal reset).
    builder.reset();
    // A new turn starts, then turn-y's late compaction completion arrives.
    let late_events = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-x".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-y".into(),
            item: compaction,
            completed_at_ms: 0,
        }),
    ];
    for event in &late_events {
        builder.handle_event(event);
    }
    let turns = builder.finish();
    let turn_y = turns
        .iter()
        .find(|turn| turn.id == "turn-y")
        .expect("turn-y kept");
    assert!(
        turn_y
            .items
            .iter()
            .any(|item| item.id() == "compact-forgotten"),
        "late compaction completion must attach to its own turn: {turn_y:?}"
    );
    let turn_x = turns
        .iter()
        .find(|turn| turn.id == "turn-x")
        .expect("turn-x");
    assert!(
        !turn_x
            .items
            .iter()
            .any(|item| item.id() == "compact-forgotten"),
        "active turn must not absorb another turn's compaction: {turn_x:?}"
    );
}

#[test]
fn late_projected_item_for_forgotten_turn_attaches_to_its_own_turn() {
    // The projected-event path (BuiltinToolCallCompleted / workflow / collab
    // status updates) shares the strict turn-scoped upsert. A late projected
    // item for a turn the builder forgot must attach to its own turn instead
    // of being folded into the active turn.
    let thread_id = ThreadId::new();
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-y".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-y".into(),
        last_agent_message: None,
        completed_at: None,
        duration_ms: None,
        time_to_first_token_ms: None,
    }));
    // Rejoin/terminal reset forgets the finished turn.
    builder.reset();
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-x".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::BuiltinToolCallCompleted(
        protocol::protocol::BuiltinToolCallDisplayEvent {
            thread_id,
            turn_id: "turn-y".into(),
            id: "builtin-late".into(),
            tool: "poll_event".into(),
            arguments: serde_json::json!({}),
            status: protocol::protocol::BuiltinToolCallStatus::Completed,
            output: None,
            lifecycle_at_ms: 123,
        },
    ));

    let turns = builder.finish();
    let turn_y = turns
        .iter()
        .find(|turn| turn.id == "turn-y")
        .expect("turn-y kept");
    assert!(
        turn_y.items.iter().any(|item| item.id() == "builtin-late"),
        "late projected item must attach to its own turn: {turn_y:?}"
    );
    let turn_x = turns
        .iter()
        .find(|turn| turn.id == "turn-x")
        .expect("turn-x");
    assert!(
        !turn_x.items.iter().any(|item| item.id() == "builtin-late"),
        "active turn must not absorb another turn's projected item: {turn_x:?}"
    );
}

#[test]
fn late_projected_item_for_rolled_back_turn_is_not_resurrected() {
    let thread_id = ThreadId::new();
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
    builder.handle_event(&EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
        num_turns: 1,
    }));
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-b".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::BuiltinToolCallCompleted(
        protocol::protocol::BuiltinToolCallDisplayEvent {
            thread_id,
            turn_id: "turn-a".into(),
            id: "builtin-rolled-back".into(),
            tool: "poll_event".into(),
            arguments: serde_json::json!({}),
            status: protocol::protocol::BuiltinToolCallStatus::Completed,
            output: None,
            lifecycle_at_ms: 123,
        },
    ));

    let turns = builder.finish();
    assert!(
        turns.iter().all(|turn| turn.id != "turn-a"),
        "rolled-back turn-a must not be resurrected by a late projected item: {turns:?}"
    );
    assert!(
        !turns
            .iter()
            .flat_map(|turn| &turn.items)
            .any(|item| item.id() == "builtin-rolled-back"),
        "the late projected item of a rolled-back turn must not appear"
    );
    let turn_b = turns
        .iter()
        .find(|turn| turn.id == "turn-b")
        .expect("turn-b");
    assert!(
        turn_b
            .items
            .iter()
            .all(|item| item.id() != "builtin-rolled-back"),
        "active turn must not absorb another turn's projected item: {turn_b:?}"
    );
}

#[test]
fn late_collab_completion_for_rolled_back_turn_is_not_folded_into_active_turn() {
    // Collab child completions with an unknown turn id fold into the active
    // parent turn, but a rolled-back turn is authoritative: its late
    // completion must neither revive the rolled-back turn nor leak into the
    // active turn.
    let thread_id = ThreadId::new();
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
    builder.handle_event(&EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
        num_turns: 1,
    }));
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-b".into(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id,
        turn_id: "turn-a".into(),
        item: CoreTurnItem::CollabAgentMessage(CoreCollabAgentMessageItem {
            id: "collab-rolled-back".into(),
            communication,
        }),
        completed_at_ms: 123,
    }));

    let turns = builder.finish();
    assert!(
        turns.iter().all(|turn| turn.id != "turn-a"),
        "rolled-back turn-a must not be resurrected by a late collab completion: {turns:?}"
    );
    let turn_b = turns
        .iter()
        .find(|turn| turn.id == "turn-b")
        .expect("turn-b");
    assert!(
        turn_b
            .items
            .iter()
            .all(|item| item.id() != "collab-rolled-back"),
        "active turn must not absorb a rolled-back turn's collab completion: {turn_b:?}"
    );
}
