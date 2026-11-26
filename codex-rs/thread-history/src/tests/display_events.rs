use super::*;

#[test]
fn tool_lifecycle_clocks_survive_replay_without_completion_order_sorting() {
    use protocol::protocol::{BuiltinToolCallDisplayEvent, BuiltinToolCallStatus};
    let first = 1_794_883_727_619;
    let end = 1_794_885_527_858;
    let later = 1_794_885_531_498;
    let thread_id = ThreadId::new();
    let event = |id: &str, stamp, status| BuiltinToolCallDisplayEvent {
        thread_id, turn_id: "overnight".into(), id: id.into(),
        tool: "poll_event".into(), arguments: serde_json::json!({}),
        status, output: None, lifecycle_at_ms: stamp,
    };
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "overnight".into(), started_at: Some(1_794_834_840),
            model_context_window: None, collaboration_mode_kind: Default::default(),
        }),
        EventMsg::BuiltinToolCallStarted(event("first", first, BuiltinToolCallStatus::InProgress)),
        EventMsg::BuiltinToolCallStarted(event("second", later, BuiltinToolCallStatus::InProgress)),
        EventMsg::BuiltinToolCallCompleted(event("second", later + 500, BuiltinToolCallStatus::Completed)),
        EventMsg::BuiltinToolCallCompleted(event("first", end, BuiltinToolCallStatus::Completed)),
    ];
    let mut live = ThreadHistoryBuilder::new();
    for event in &events { live.handle_event(event); }
    let snapshot = live.active_turn_snapshot().unwrap();
    let rollout = events.into_iter().map(RolloutItem::EventMsg).collect::<Vec<_>>();
    let restored = build_turns_from_rollout_items(&rollout);
    assert_eq!(snapshot.items, restored[0].items);
    assert_eq!(snapshot.items.iter().map(ThreadItem::id).collect::<Vec<_>>(), vec!["first", "second"]);
    let json = serde_json::to_value(&restored[0]).unwrap();
    assert_eq!(json["items"][0]["startedAtMs"], first);
    assert_eq!(json["items"][0]["completedAtMs"], end);
    assert_eq!(json["items"][1]["startedAtMs"], later);
    assert_eq!(json["items"][1]["completedAtMs"], later + 500);
    assert!(build_turns_from_rollout_items(&[]).is_empty());
}

#[test]
fn builtin_abort_replay_preserves_terminals_and_accepts_real_late_results() {
    use protocol::protocol::{BuiltinToolCallDisplayEvent, BuiltinToolCallStatus, TurnAbortedEvent, TurnAbortReason};
    let event = BuiltinToolCallDisplayEvent {
        thread_id: ThreadId::new(), turn_id: "turn-1".into(), id: "goal-call".into(),
        tool: "create_goal".into(), arguments: serde_json::json!({"objective":"test"}),
        status: BuiltinToolCallStatus::InProgress, output: None, lifecycle_at_ms: 1,
    };
    let start = EventMsg::BuiltinToolCallStarted(event.clone());
    let abort = EventMsg::TurnAborted(TurnAbortedEvent {
        turn_id: Some("turn-1".into()), reason: TurnAbortReason::Interrupted,
        completed_at: Some(2), duration_ms: Some(1),
    });
    let mut builder = ThreadHistoryBuilder::new();
    builder.handle_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-1".into(), started_at: Some(1), model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    builder.handle_event(&start);
    builder.handle_event(&abort);
    builder.handle_event(&abort);
    builder.handle_event(&start);
    let snapshot = builder.active_turn_snapshot().unwrap();
    assert_eq!(snapshot.items.len(), 1);
    assert!(matches!(&snapshot.items[0], ThreadItem::BuiltinToolCall { status: DynamicToolCallStatus::Failed, output: Some(output), .. }
        if output["code"] == "tool-call-interrupted"));
    let terminal = EventMsg::BuiltinToolCallCompleted(BuiltinToolCallDisplayEvent {
        status: BuiltinToolCallStatus::Completed, output: Some(serde_json::json!({"actual": true})), ..event
    });
    builder.handle_event(&terminal);
    builder.handle_event(&abort);
    let final_snapshot = builder.active_turn_snapshot().unwrap();
    assert!(matches!(&final_snapshot.items[0], ThreadItem::BuiltinToolCall { status: DynamicToolCallStatus::Completed, output: Some(output), .. }
        if output["actual"] == true));
}

#[test]
fn builtin_abort_requires_matching_turn_and_closes_known_calls_without_active_turn() {
    use protocol::protocol::{BuiltinToolCallDisplayEvent, BuiltinToolCallStatus, TurnAbortedEvent, TurnAbortReason};
    for abort_id in [None, Some("other"), Some("turn-1")] {
        let started = EventMsg::BuiltinToolCallStarted(BuiltinToolCallDisplayEvent {
            thread_id: ThreadId::new(), turn_id: "turn-1".into(), id: "call".into(),
            tool: "test_sync_tool".into(), arguments: serde_json::Value::Null,
            status: BuiltinToolCallStatus::InProgress, output: None, lifecycle_at_ms: 1,
        });
        let completed = EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-1".into(), last_agent_message: None, completed_at: Some(2), duration_ms: Some(1),
            time_to_first_token_ms: None,
        });
        let abort = EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: abort_id.map(str::to_string), reason: TurnAbortReason::Interrupted,
            completed_at: Some(3), duration_ms: Some(2),
        });
        let events = [started, completed, abort];
        let mut builder = ThreadHistoryBuilder::new();
        for event in &events { builder.handle_event(event); }
        assert!(!builder.has_active_turn());
        let live = builder.active_turn_snapshot().unwrap();
        let replay = build_turns_from_rollout_items(&events.into_iter().map(RolloutItem::EventMsg).collect::<Vec<_>>());
        assert_eq!(live.items, replay[0].items);
        let expected = if abort_id == Some("turn-1") { DynamicToolCallStatus::Failed } else { DynamicToolCallStatus::InProgress };
        assert!(matches!(&live.items[0], ThreadItem::BuiltinToolCall { status, .. } if *status == expected));
    }
    let mut empty = ThreadHistoryBuilder::new();
    empty.handle_event(&EventMsg::TurnAborted(TurnAbortedEvent {
        turn_id: Some("unknown".into()), reason: TurnAbortReason::Interrupted, completed_at: None, duration_ms: None,
    }));
    assert!(empty.active_turn_snapshot().is_none());
}

    #[test]
    fn typed_builtin_tool_history_rebuilds_thread_item() {
        let started_output = serde_json::json!({
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let output = serde_json::json!({
            "timedOut": false,
            "sourceHint": "user_input",
            "waitedMs": 5,
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallStarted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-1".into(),
                    tool: "poll_event".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                    output: Some(started_output),
                    lifecycle_at_ms: 100,
                },
            )),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-1".into(),
                    tool: "poll_event".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: Some(100),
                completed_at_ms: Some(123),
                id: "builtin-1".into(),
                tool: "poll_event".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn runtime_state_builtin_tool_history_rebuilds_inspection_items() {
        let commands_output = serde_json::json!({
            "commands": [{
                "command_id": 7,
                "call_id": "exec-1",
                "label": "rtk cargo test",
                "tty": false,
                "notify_on": "exit",
                "cwd": "/repo",
                "command_text": "rtk cargo test --workspace"
            }]
        });
        let subscriptions_output = serde_json::json!({
            "subscriptions": [{
                "type": "schedule",
                "subscription_id": "schedule-1",
                "label": "daily cleanup",
                "status": "active",
                "schedule": {
                    "kind": "every_day_at",
                    "time": "09:00",
                    "timezone": "Asia/Shanghai"
                },
                "message": "cleanup"
            }]
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "list-commands-1".into(),
                    tool: "list_commands".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(commands_output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "list-subscriptions-1".into(),
                    tool: "list_subscriptions".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(subscriptions_output.clone()),
                    lifecycle_at_ms: 124,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![
                ThreadItem::BuiltinToolCall {
                    started_at_ms: None,
                    completed_at_ms: Some(123),
                    id: "list-commands-1".into(),
                    tool: "list_commands".into(),
                    arguments: serde_json::json!({}),
                    status: DynamicToolCallStatus::Completed,
                    output: Some(commands_output),
                },
                ThreadItem::BuiltinToolCall {
                    started_at_ms: None,
                    completed_at_ms: Some(124),
                    id: "list-subscriptions-1".into(),
                    tool: "list_subscriptions".into(),
                    arguments: serde_json::json!({}),
                    status: DynamicToolCallStatus::Completed,
                    output: Some(subscriptions_output),
                },
            ]
        );
    }

    #[test]
    fn typed_read_agent_builtin_tool_history_rebuilds_thread_item() {
        let output = serde_json::json!({
            "target": "/root/worker",
            "agentName": "/root/worker",
            "agentNickname": "Worker",
            "agentRole": "feature-owner",
            "lifecycleStatus": {
                "type": "final",
                "result": {
                    "type": "completed"
                }
            },
            "lastTaskMessage": "do work",
            "lastAgentMessage": "done"
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallStarted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "read-agent-1".into(),
                    tool: "read_agent".into(),
                    arguments: serde_json::json!({
                        "target": "/root/worker",
                    }),
                    status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                    output: None,
                    lifecycle_at_ms: 100,
                },
            )),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "read-agent-1".into(),
                    tool: "read_agent".into(),
                    arguments: serde_json::json!({
                        "target": "/root/worker",
                    }),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: Some(100),
                completed_at_ms: Some(123),
                id: "read-agent-1".into(),
                tool: "read_agent".into(),
                arguments: serde_json::json!({
                    "target": "/root/worker",
                }),
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn typed_builtin_tool_started_history_keeps_poll_event_timeout_metadata() {
        let output = serde_json::json!({
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallStarted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-1".into(),
                    tool: "poll_event".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 100,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: Some(100),
                completed_at_ms: None,
                id: "builtin-1".into(),
                tool: "poll_event".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::InProgress,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn typed_external_tool_history_rebuilds_event_driven_tool_item() {
        let arguments = serde_json::json!({ "pathPrefix": "/root/external" });
        let output = serde_json::json!({ "agents": [] });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::ExternalToolCallStarted(
                protocol::protocol::ExternalToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "external-1".into(),
                    tool: "list_external_agents".into(),
                    arguments: arguments.clone(),
                    status: protocol::protocol::ExternalToolCallStatus::InProgress,
                    output: None,
                    lifecycle_at_ms: 100,
                },
            )),
            RolloutItem::EventMsg(EventMsg::ExternalToolCallCompleted(
                protocol::protocol::ExternalToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "external-1".into(),
                    tool: "list_external_agents".into(),
                    arguments: arguments.clone(),
                    status: protocol::protocol::ExternalToolCallStatus::Completed,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::EventDrivenToolCall {
                started_at_ms: Some(100),
                completed_at_ms: Some(123),
                id: "external-1".into(),
                tool: "list_external_agents".into(),
                arguments,
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn typed_workflow_progress_history_rebuilds_thread_item() {
        let event = protocol::models::WorkflowRunProgressEvent {
            run_id: "wf_1".into(),
            workflow_id: "feature-dev".into(),
            status: serde_json::json!("running"),
            runner_status: "control_plane_started".into(),
            kind: protocol::models::WorkflowRunProgressKind::Started,
            message: "workflow control run started".into(),
            updated_at: 1_700_000_000,
        };
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::WorkflowRunProgressCompleted(
                protocol::protocol::WorkflowRunProgressDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "workflow-progress-1".into(),
                    event,
                    completed_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::WorkflowRunProgress {
                id: "workflow-progress-1".into(),
                event: app_server_protocol::ThreadWorkflowRunProgressEvent {
                    run_id: "wf_1".into(),
                    workflow_id: "feature-dev".into(),
                    status: serde_json::json!("running"),
                    runner_status: "control_plane_started".into(),
                    kind: app_server_protocol::ThreadWorkflowRunProgressKind::Started,
                    message: "workflow control run started".into(),
                    updated_at: 1_700_000_000,
                },
            }]
        );
    }

    #[test]
    fn typed_inter_agent_history_rebuilds_collab_item_without_agent_message_leak() {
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
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::InterAgentCommunicationCompleted(
                protocol::protocol::InterAgentCommunicationDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "typed-collab".into(),
                    communication,
                    completed_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CollabAgentStatusUpdate {
                id: "typed-collab".into(),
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
    fn typed_unknown_inter_agent_history_rebuilds_generic_collab_message() {
        let communication = InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("agent path"),
            AgentPath::root(),
            Vec::new(),
            "raw json should not leak".into(),
            InterAgentOperation::Unknown,
        );
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::InterAgentCommunicationCompleted(
                protocol::protocol::InterAgentCommunicationDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "typed-unknown-collab".into(),
                    communication,
                    completed_at_ms: 123,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CollabAgentMessage {
                id: "typed-unknown-collab".into(),
                sender_thread_id: None,
                sender_path: "/root/worker".into(),
                recipient_thread_id: None,
                recipient_path: "/root".into(),
                other_recipient_paths: Vec::new(),
                operation: CollabAgentOperation::Unknown,
                content: "raw json should not leak".into(),
                content_parts: Vec::new(),
                trigger_turn: true,
            }]
        );
    }

    #[test]
    fn event_driven_tool_replay_does_not_override_specialized_items() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::ResponseItem(ResponseItem::FunctionCall {
                id: None,
                name: "exec_command".into(),
                namespace: None,
                arguments: r#"{"cmd":"ls"}"#.into(),
                call_id: "call-1".into(),
            }),
            RolloutItem::EventMsg(EventMsg::ExecCommandEnd(ExecCommandEndEvent {
                call_id: "call-1".into(),
                process_id: Some("pid-1".into()),
                turn_id: "turn-1".into(),
                completed_at_ms: 0,
                command: vec!["ls".into()],
                cwd: test_path_buf("/tmp").abs(),
                parsed_cmd: vec![ParsedCommand::Unknown { cmd: "ls".into() }],
                source: ExecCommandSource::Agent,
                interaction_input: None,
                initial_wait_ms: None,
                notify_on: None,
                stdout: String::new(),
                stderr: String::new(),
                aggregated_output: String::new(),
                exit_code: 0,
                duration: Duration::ZERO,
                formatted_output: String::new(),
                status: CoreExecCommandStatus::Completed,
            })),
            RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput {
                call_id: "call-1".into(),
                output: FunctionCallOutputPayload::from_text("ok".into()),
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items[0],
            ThreadItem::CommandExecution {
                id: "call-1".into(),
                command: "ls".into(),
                cwd: test_path_buf("/tmp").abs(),
                process_id: Some("pid-1".into()),
                source: CommandExecutionSource::Agent,
                status: CommandExecutionStatus::Completed,
                initial_wait_ms: None,
                notify_on: None,
                command_actions: vec![CommandAction::Unknown {
                    command: "ls".into(),
                }],
                aggregated_output: None,
                exit_code: Some(0),
                duration_ms: Some(0),
            }
        );
    }

    fn exec_command_begin_event(source: ExecCommandSource) -> ExecCommandBeginEvent {
        ExecCommandBeginEvent {
            call_id: "exec-1".into(),
            started_at_ms: 123,
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            command: vec!["echo".into(), "hello world".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo hello world".into(),
            }],
            source,
            interaction_input: None,
            initial_wait_ms: Some(1_000),
            notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
        }
    }

    fn exec_command_end_event(source: ExecCommandSource) -> ExecCommandEndEvent {
        ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 456,
            command: vec!["echo".into(), "hello world".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo hello world".into(),
            }],
            source,
            interaction_input: None,
            initial_wait_ms: Some(1_000),
            notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
            stdout: "hello world\n".into(),
            stderr: String::new(),
            aggregated_output: "hello world\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(12),
            formatted_output: "hello world\n".into(),
            status: CoreExecCommandStatus::Completed,
        }
    }

    #[test]
    fn running_command_before_compact_rebuilds_current_activity_item() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                ExecCommandSource::Agent,
            ))),
            RolloutItem::Compacted(CompactedItem {
                message: String::new(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].id, "active-commands");
        assert!(matches!(
            turns[1].items.as_slice(),
            [ThreadItem::CommandExecution {
                id,
                status: CommandExecutionStatus::InProgress,
                source: CommandExecutionSource::Agent,
                ..
            }] if id == "exec-1"
        ));
    }

    #[test]
    fn command_end_after_compact_rebuilds_terminal_current_activity_item() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                ExecCommandSource::Agent,
            ))),
            RolloutItem::Compacted(CompactedItem {
                message: String::new(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ExecCommandEnd(exec_command_end_event(
                ExecCommandSource::Agent,
            ))),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].id, "active-commands");
        assert!(matches!(
            turns[1].items.as_slice(),
            [ThreadItem::CommandExecution {
                id,
                status: CommandExecutionStatus::Completed,
                aggregated_output: Some(output),
                exit_code: Some(0),
                ..
            }] if id == "exec-1" && output == "hello world\n"
        ));
    }

    #[test]
    fn dedicated_display_event_ignores_legacy_response_item_fallback() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::ResponseItem(ResponseItem::CommandWait {
                id: None,
                command_id: "cmd-1".into(),
                status: protocol::models::CommandWaitStatus::Completed,
                notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
                exit_code: Some(0),
                wall_time_seconds: 1.25,
                wait_timeout_ms: 250,
                created_at_ms: 1234,
            }),
            RolloutItem::EventMsg(EventMsg::CommandWaitCompleted(
                protocol::protocol::CommandWaitDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "wait-1".into(),
                    command_id: "cmd-1".into(),
                    status: protocol::models::CommandWaitStatus::Completed,
                    notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
                    exit_code: Some(0),
                    wall_time_seconds: 1.25,
                    wait_timeout_ms: 250,
                    created_at_ms: 1234,
                    lifecycle_at_ms: 5678,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CommandWait {
                id: "wait-1".into(),
                command_id: "cmd-1".into(),
                status: app_server_protocol::CommandWaitStatus::Completed,
                notification: Some(app_server_protocol::CommandWaitNotificationKind::Exit),
                exit_code: Some(0),
                wall_time_seconds: 1.25,
                wait_timeout_ms: 250,
                created_at_ms: 1234,
            }]
        );
    }

    #[test]
    fn dedicated_display_event_ignores_all_legacy_response_item_fallbacks() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::ResponseItem(ResponseItem::CommandWait {
                id: None,
                command_id: "cmd-1".into(),
                status: protocol::models::CommandWaitStatus::Completed,
                notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
                exit_code: Some(0),
                wall_time_seconds: 1.25,
                wait_timeout_ms: 250,
                created_at_ms: 1234,
            }),
            RolloutItem::ResponseItem(ResponseItem::CommandWriteStdin {
                id: None,
                command_id: "cmd-2".into(),
                bytes_written: 4,
                contains_newline: true,
                created_at_ms: 2234,
            }),
            RolloutItem::EventMsg(EventMsg::CommandWaitCompleted(
                protocol::protocol::CommandWaitDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "wait-1".into(),
                    command_id: "cmd-1".into(),
                    status: protocol::models::CommandWaitStatus::Completed,
                    notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
                    exit_code: Some(0),
                    wall_time_seconds: 1.25,
                    wait_timeout_ms: 250,
                    created_at_ms: 1234,
                    lifecycle_at_ms: 5678,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CommandWait {
                id: "wait-1".into(),
                command_id: "cmd-1".into(),
                status: app_server_protocol::CommandWaitStatus::Completed,
                notification: Some(app_server_protocol::CommandWaitNotificationKind::Exit),
                exit_code: Some(0),
                wall_time_seconds: 1.25,
                wait_timeout_ms: 250,
                created_at_ms: 1234,
            }]
        );
    }

    #[test]
    fn dedicated_display_event_ignores_repeated_legacy_response_item_fallbacks() {
        let trigger = EventDrivenToolTrigger {
            tool: "fs_subscribe".into(),
            title: "File watch triggered".into(),
            text: "build.log changed".into(),
        };
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::ResponseItem(ResponseItem::EventDrivenTool {
                id: None,
                trigger: trigger.clone(),
            }),
            RolloutItem::ResponseItem(ResponseItem::EventDrivenTool {
                id: None,
                trigger: trigger.clone(),
            }),
            RolloutItem::EventMsg(EventMsg::EventDrivenToolCompleted(
                protocol::protocol::EventDrivenToolDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "trigger-dedicated".into(),
                    trigger,
                    completed_at_ms: 5678,
                },
            )),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::EventDrivenTool {
                id: "trigger-dedicated".into(),
                tool: "fs_subscribe".into(),
                title: "File watch triggered".into(),
                text: "build.log changed".into(),
            }]
        );
    }

    #[test]
    fn legacy_event_driven_tool_response_message_is_not_displayed_as_agent_message() {
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: Some("process-exit-1".into()),
                role: "assistant".into(),
                content: vec![ContentItem::OutputText {
                    text: "<event_driven_tool>{\"tool\":\"process_exit_subscribe\",\"title\":\"Process exited\",\"text\":\"Session 42 exited with code 0\"}</event_driven_tool>".into(),
                }],
                phase: None,
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
    }

    #[test]
    fn active_schedule_subscription_metadata_does_not_rebuild_display_item() {
        let items = vec![RolloutItem::SessionMeta(
            session_meta_with_schedule_subscription("sub-schedule"),
        )];

        let turns = build_turns_from_rollout_items(&items);

        assert!(turns.is_empty());
    }

    #[test]
    fn active_schedule_subscription_metadata_message_does_not_rebuild_display_item() {
        let items = vec![RolloutItem::SessionMeta(
            session_meta_with_schedule_subscription_message(
                "sub-schedule",
                "Clean checkout targets and report the result.",
            ),
        )];

        let turns = build_turns_from_rollout_items(&items);

        assert!(turns.is_empty());
    }

    #[test]
    fn active_schedule_subscription_metadata_does_not_duplicate_history_item() {
        let output = serde_json::json!({
            "subscription_id": "sub-schedule",
            "next_fire_at": "2026-07-27T10:00:00Z",
            "schedule_summary": "Every 60 seconds",
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-1".into(),
                    tool: "schedule_subscribe".into(),
                    arguments: serde_json::json!({
                        "schedule": {
                            "kind": "every_interval",
                            "interval_ms": 60000,
                        },
                        "label": "standup",
                    }),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
            RolloutItem::SessionMeta(session_meta_with_schedule_subscription("sub-schedule")),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-1".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({
                    "schedule": {
                        "kind": "every_interval",
                        "interval_ms": 60000,
                    },
                    "label": "standup",
                }),
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn active_schedule_subscription_event_before_compact_rebuilds_current_activity_item() {
        let output = serde_json::json!({
            "subscription_id": "sub-schedule",
            "next_fire_at": "2026-07-27T10:00:00Z",
            "schedule_summary": "Every 60 seconds",
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-subscribe".into(),
                    tool: "schedule_subscribe".into(),
                    arguments: serde_json::json!({
                        "schedule": {
                            "kind": "every_interval",
                            "interval_ms": 60000,
                        },
                        "label": "standup",
                    }),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
            RolloutItem::Compacted(CompactedItem {
                message: String::new(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].id, "active-subscriptions");
        assert_eq!(
            turns[1].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-subscribe".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({
                    "schedule": {
                        "kind": "every_interval",
                        "interval_ms": 60000,
                    },
                    "label": "standup",
                }),
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    #[test]
    fn active_schedule_subscription_metadata_before_compact_is_not_revived() {
        let items = vec![
            RolloutItem::SessionMeta(session_meta_with_schedule_subscription("sub-schedule")),
            RolloutItem::Compacted(CompactedItem {
                message: String::new(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert!(
            turns[0]
                .items
                .iter()
                .all(|item| {
                    !matches!(
                        item,
                        ThreadItem::BuiltinToolCall { tool, .. } if tool == "schedule_subscribe"
                    )
                })
        );
    }

    #[test]
    fn latest_empty_subscription_metadata_does_not_deactivate_historical_schedule_item() {
        let subscribe_output = serde_json::json!({
            "subscription_id": "sub-schedule",
            "next_fire_at": "2026-07-27T10:00:00Z",
            "schedule_summary": "Every 60 seconds",
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-subscribe".into(),
                    tool: "schedule_subscribe".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(subscribe_output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
            RolloutItem::SessionMeta(session_meta_with_subscriptions(Vec::new())),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-subscribe".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::Completed,
                output: Some(subscribe_output),
            }]
        );
    }

    #[test]
    fn subscription_metadata_none_does_not_deactivate_historical_schedule_item() {
        let subscribe_output = serde_json::json!({
            "subscription_id": "sub-schedule",
        });
        let items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".into(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                protocol::protocol::BuiltinToolCallDisplayEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-1".into(),
                    id: "builtin-subscribe".into(),
                    tool: "schedule_subscribe".into(),
                    arguments: serde_json::json!({}),
                    status: protocol::protocol::BuiltinToolCallStatus::Completed,
                    output: Some(subscribe_output.clone()),
                    lifecycle_at_ms: 123,
                },
            )),
            RolloutItem::SessionMeta(protocol::protocol::SessionMetaLine {
                meta: protocol::protocol::SessionMeta {
                    subscriptions: None,
                    ..Default::default()
                },
                git: None,
            }),
        ];

        let turns = build_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-subscribe".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::Completed,
                output: Some(subscribe_output),
            }]
        );
    }

    fn session_meta_with_schedule_subscription(
        subscription_id: &str,
    ) -> protocol::protocol::SessionMetaLine {
        session_meta_with_schedule_subscription_message(subscription_id, "")
    }

    fn session_meta_with_schedule_subscription_message(
        subscription_id: &str,
        message: &str,
    ) -> protocol::protocol::SessionMetaLine {
        session_meta_with_subscriptions(vec![protocol::subscriptions::PersistedSubscription::Schedule {
            subscription_id: subscription_id.to_string(),
            schedule: protocol::subscriptions::ScheduleSpec::EveryInterval {
                interval_ms: 60_000,
            },
            label: Some("standup".to_string()),
            message: (!message.is_empty()).then(|| message.to_string()),
        }])
    }

    fn session_meta_with_subscriptions(
        subscriptions: Vec<protocol::subscriptions::PersistedSubscription>,
    ) -> protocol::protocol::SessionMetaLine {
        protocol::protocol::SessionMetaLine {
            meta: protocol::protocol::SessionMeta {
                subscriptions: Some(subscriptions),
                ..Default::default()
            },
            git: None,
        }
    }
