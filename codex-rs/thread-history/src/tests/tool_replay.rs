use super::*;

/// Begin and end events must stamp the real call clock: begin writes the
/// started time, end keeps the first known time (begin ≤ end) instead of
/// leaving the item time-less and falling back to the turn clock.
#[test]
fn mcp_tool_call_begin_and_end_carry_real_timestamps() {
    let started_at_ms = 1_700_000_000_123;
    let completed_at_ms = 1_700_000_005_456;
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::McpToolCallBegin(protocol::protocol::McpToolCallBeginEvent {
            call_id: "mcp-1".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: Some(serde_json::json!({"id": "123"})),
            },
            mcp_app_resource_uri: None,
            started_at_ms,
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-1".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: Some(serde_json::json!({"id": "123"})),
            },
            mcp_app_resource_uri: None,
            duration: Duration::from_millis(8),
            completed_at_ms,
            result: Ok(CallToolResult {
                content: vec![serde_json::json!({"type": "text", "text": "ok"})],
                structured_content: None,
                is_error: Some(false),
                meta: None,
            }),
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    let [ThreadItem::McpToolCall { created_at_ms, status, .. }] = turns[0].items.as_slice()
    else {
        panic!("expected one MCP tool call item, got {:?}", turns[0].items);
    };
    assert_eq!(*status, McpToolCallStatus::Completed);
    assert_eq!(*created_at_ms, Some(started_at_ms));
    assert!(started_at_ms <= completed_at_ms);
}

/// An end-only rollout (no begin event persisted) still gets the completion
/// clock rather than a missing one.
#[test]
fn mcp_tool_call_end_only_rollout_stamps_completed_time() {
    let completed_at_ms = 1_700_000_009_999;
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-end-only".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: None,
            },
            mcp_app_resource_uri: None,
            duration: Duration::from_millis(8),
            completed_at_ms,
            result: Err("boom".into()),
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    let [ThreadItem::McpToolCall { created_at_ms, .. }] = turns[0].items.as_slice() else {
        panic!("expected one MCP tool call item, got {:?}", turns[0].items);
    };
    assert_eq!(*created_at_ms, Some(completed_at_ms));
}

/// The realistic persisted shape: the begin event lands in a turn that then
/// completes, and the end event arrives afterwards. The row must keep the
/// started clock instead of switching to the completion clock.
#[test]
fn mcp_tool_call_end_after_turn_completed_keeps_started_time() {
    let started_at_ms = 1_700_000_000_111;
    let completed_at_ms = 1_700_000_007_777;
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::McpToolCallBegin(protocol::protocol::McpToolCallBeginEvent {
            call_id: "mcp-late".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: None,
            },
            mcp_app_resource_uri: None,
            started_at_ms,
        }),
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-1".into(),
            last_agent_message: None,
            completed_at: Some(1_700_000_001),
            duration_ms: Some(1_000),
            time_to_first_token_ms: None,
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-late".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: None,
            },
            mcp_app_resource_uri: None,
            duration: Duration::from_millis(8),
            completed_at_ms,
            result: Ok(CallToolResult {
                content: vec![serde_json::json!({"type": "text", "text": "ok"})],
                structured_content: None,
                is_error: Some(false),
                meta: None,
            }),
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    let item = turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .find(|item| item.id() == "mcp-late")
        .expect("the MCP call must be projected");
    assert_eq!(
        item.created_at_ms(),
        Some(started_at_ms),
        "a late end must not overwrite the begin clock"
    );
}

#[test]
fn reconstructs_tool_items_from_persisted_completion_events() {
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
        EventMsg::WebSearchEnd(WebSearchEndEvent {
            call_id: "search-1".into(),
            query: "codex".into(),
            action: CoreWebSearchAction::Search {
                query: Some("codex".into()),
                queries: None,
            },
        }),
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            command: vec!["echo".into(), "hello world".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo hello world".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: String::new(),
            stderr: String::new(),
            aggregated_output: "hello world\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(12),
            formatted_output: String::new(),
            status: CoreExecCommandStatus::Completed,
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-1".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: Some(serde_json::json!({"id":"123"})),
            },
            mcp_app_resource_uri: None,
            duration: Duration::from_millis(8),
            completed_at_ms: 0,
            result: Err("boom".into()),
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 4);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::WebSearch {
            id: "search-1".into(),
            query: "codex".into(),
            action: Some(WebSearchAction::Search {
                query: Some("codex".into()),
                queries: None,
            }),
        }
    );
    assert_eq!(
        turns[0].items[2],
        ThreadItem::CommandExecution {
            id: "exec-1".into(),
            command: "echo 'hello world'".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: Some("pid-1".into()),
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Completed,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "echo hello world".into(),
            }],
            aggregated_output: Some("hello world\n".into()),
            exit_code: Some(0),
            duration_ms: Some(12),
            created_at_ms: None,
        }
    );
    assert_eq!(
        turns[0].items[3],
        ThreadItem::McpToolCall {
            id: "mcp-1".into(),
            server: "docs".into(),
            tool: "lookup".into(),
            status: McpToolCallStatus::Failed,
            arguments: serde_json::json!({"id":"123"}),
            mcp_app_resource_uri: None,
            result: None,
            error: Some(McpToolCallError {
                message: "boom".into(),
            }),
            duration_ms: Some(8),
            created_at_ms: None,
        }
    );
}

#[test]
fn inline_completed_exec_replay_does_not_create_exit_notification_item() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(completed_exec_event("exec-inline", None)),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CommandExecution {
            id: "exec-inline".into(),
            command: "echo done".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: None,
            source: CommandExecutionSource::UnifiedExecStartup,
            status: CommandExecutionStatus::Completed,
            notify_on: Some(CommandExecutionNotifyOn::Exit),
            command_actions: vec![CommandAction::Unknown {
                command: "echo done".into(),
            }],
            aggregated_output: Some("done\n".into()),
            exit_code: Some(0),
            duration_ms: Some(5),
            created_at_ms: Some(123),
        }]
    );
}

#[test]
fn command_events_create_missing_explicit_turn_during_replay() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "pre-command progress".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::ExecCommandBegin(ExecCommandBeginEvent {
            call_id: "exec-late".into(),
            started_at_ms: 100,
            process_id: Some("pid-1".into()),
            turn_id: "turn-command".into(),
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
        })),
        RolloutItem::EventMsg(EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-late".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-command".into(),
            completed_at_ms: 123,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
            stdout: "done\n".into(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: "done\n".into(),
            status: CoreExecCommandStatus::Completed,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 2);
    assert_eq!(turns[1].id, "turn-command");
    assert_eq!(
        turns[1].items,
        vec![ThreadItem::CommandExecution {
            id: "exec-late".into(),
            command: "echo done".into(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: Some("pid-1".into()),
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Completed,
            notify_on: Some(CommandExecutionNotifyOn::Exit),
            command_actions: vec![CommandAction::Unknown {
                command: "echo done".into(),
            }],
            aggregated_output: Some("done\n".into()),
            exit_code: Some(0),
            duration_ms: Some(5),
            created_at_ms: Some(123),
        }]
    );
}

#[test]
fn command_events_do_not_pollute_different_active_turn() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-active".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "active turn output".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-missing".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-missing".into(),
            completed_at_ms: 123,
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
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    // The late item for a different turn must never be folded into the
    // active turn, but it is a real result and is kept on its own turn
    // entry rather than dropped.
    let active = turns
        .iter()
        .find(|turn| turn.id == "turn-active")
        .expect("active turn");
    assert_eq!(
        active.items,
        vec![ThreadItem::AgentMessage {
            id: "item-1".into(),
            text: "active turn output".into(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }],
        "the active turn must not absorb another turn's item"
    );
    let missing = turns
        .iter()
        .find(|turn| turn.id == "turn-missing")
        .expect("late item is kept on its own turn");
    assert_eq!(missing.items.len(), 1);
    assert!(matches!(
        &missing.items[0],
        ThreadItem::CommandExecution { id, .. } if id == "exec-missing"
    ));
}

#[test]
fn same_turn_compact_replay_keeps_later_assistant_and_command_items() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-compact".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "trigger compact".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
        RolloutItem::Compacted(CompactedItem {
            message: "summary before later output".into(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "visible after compact".into(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::ExecCommandBegin(ExecCommandBeginEvent {
            call_id: "exec-after-compact".into(),
            started_at_ms: 100,
            process_id: Some("pid-1".into()),
            turn_id: "turn-compact".into(),
            command: vec!["git".into(), "status".into(), "--short".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "git status --short".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
        })),
        RolloutItem::EventMsg(EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-after-compact".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-compact".into(),
            completed_at_ms: 123,
            command: vec!["git".into(), "status".into(), "--short".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "git status --short".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: " M file.ts\n".into(),
            stderr: String::new(),
            aggregated_output: " M file.ts\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(12),
            formatted_output: " M file.ts\n".into(),
            status: CoreExecCommandStatus::Completed,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].id, "turn-compact");
    assert_eq!(
        turns[0]
            .items
            .iter()
            .map(ThreadItem::id)
            .collect::<Vec<_>>(),
        vec!["item-2", "item-2:summary", "item-3", "exec-after-compact",]
    );
    assert!(matches!(
        &turns[0].items[1],
        ThreadItem::AgentMessage { text, .. } if text == "summary before later output"
    ));
    assert!(matches!(
        &turns[0].items[2],
        ThreadItem::AgentMessage { text, .. } if text == "visible after compact"
    ));
    assert!(matches!(
        &turns[0].items[3],
        ThreadItem::CommandExecution {
            id,
            status: CommandExecutionStatus::Completed,
            ..
        } if id == "exec-after-compact"
    ));
}

#[test]
fn replays_code_mode_cell_notification_with_ordered_content() {
    let content = vec![
        protocol::models::ContentItem::InputText {
            text: "before".into(),
        },
        protocol::models::ContentItem::InputImage {
            image_url: "data:image/png;base64,AA==".into(),
            detail: None,
        },
        protocol::models::ContentItem::InputText {
            text: "after".into(),
        },
    ];
    let event = EventMsg::CodeModeCellNotificationCompleted(
        protocol::protocol::CodeModeCellNotificationDisplayEvent {
            thread_id: ThreadId::new(),
            turn_id: "delivery-turn".into(),
            id: "origin:call:cell:1".into(),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: content.clone(),
            completed_at_ms: 123,
        },
    );
    let encoded = serde_json::to_string(&RolloutItem::EventMsg(event)).unwrap();
    let decoded: RolloutItem = serde_json::from_str(&encoded).unwrap();
    let turns = build_turns_from_rollout_items(&[
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "delivery-turn".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        decoded,
    ]);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::CodeModeCellNotification {
            id: "origin:call:cell:1".into(),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content,
        }]
    );
}

#[test]
fn replays_command_execution_notification_completed_item() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::CommandExecutionNotificationCompleted(
            CommandExecutionNotificationDisplayEvent {
                thread_id: ThreadId::new(),
                turn_id: "turn-1".into(),
                id: "exec-background:notification:exit".into(),
                command_item_id: "exec-background".into(),
                kind: protocol::models::CommandExecutionNotificationKind::Exit,
                message: "Command exit notification received.".into(),
                output: Some("done".into()),
                exit_code: Some(0),
                created_at_ms: 123,
                completed_at_ms: 124,
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::CommandExecutionNotification {
            id: "exec-background:notification:exit".into(),
            command_item_id: "exec-background".into(),
            kind: CommandExecutionNotificationKind::Exit,
            message: "Command exit notification received.".into(),
            output: Some("done".into()),
            exit_code: Some(0),
            created_at_ms: 123,
        }
    );
}

#[test]
fn reconstructs_mcp_tool_result_meta_from_persisted_completion_events() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-1".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: Some(serde_json::json!({"id":"123"})),
            },
            mcp_app_resource_uri: Some("ui://widget/lookup.html".into()),
            duration: Duration::from_millis(8),
            completed_at_ms: 0,
            result: Ok(CallToolResult {
                content: vec![serde_json::json!({
                    "type": "text",
                    "text": "result"
                })],
                structured_content: Some(serde_json::json!({"id":"123"})),
                is_error: Some(false),
                meta: Some(serde_json::json!({
                    "ui/resourceUri": "ui://widget/lookup.html"
                })),
            }),
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items[0],
        ThreadItem::McpToolCall {
            id: "mcp-1".into(),
            server: "docs".into(),
            tool: "lookup".into(),
            status: McpToolCallStatus::Completed,
            arguments: serde_json::json!({"id":"123"}),
            mcp_app_resource_uri: Some("ui://widget/lookup.html".into()),
            result: Some(Box::new(McpToolCallResult {
                content: vec![serde_json::json!({
                    "type": "text",
                    "text": "result"
                })],
                structured_content: Some(serde_json::json!({"id":"123"})),
                meta: Some(serde_json::json!({
                    "ui/resourceUri": "ui://widget/lookup.html"
                })),
            })),
            error: None,
            duration_ms: Some(8),
            created_at_ms: None,
        }
    );
}

#[test]
fn reconstructs_dynamic_tool_items_from_request_and_response_events() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "run dynamic tool".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::DynamicToolCallRequest(protocol::dynamic_tools::DynamicToolCallRequest {
            call_id: "dyn-1".into(),
            turn_id: "turn-1".into(),
            started_at_ms: 0,
            namespace: Some("codex_app".into()),
            tool: "lookup_ticket".into(),
            arguments: serde_json::json!({"id":"ABC-123"}),
        }),
        EventMsg::DynamicToolCallResponse(DynamicToolCallResponseEvent {
            call_id: "dyn-1".into(),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            namespace: Some("codex_app".into()),
            tool: "lookup_ticket".into(),
            arguments: serde_json::json!({"id":"ABC-123"}),
            content_items: vec![CoreDynamicToolCallOutputContentItem::InputText {
                text: "Ticket is open".into(),
            }],
            success: true,
            error: None,
            duration: Duration::from_millis(42),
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
        ThreadItem::DynamicToolCall {
            id: "dyn-1".into(),
            namespace: Some("codex_app".into()),
            tool: "lookup_ticket".into(),
            arguments: serde_json::json!({"id":"ABC-123"}),
            status: DynamicToolCallStatus::Completed,
            content_items: Some(vec![DynamicToolCallOutputContentItem::InputText {
                text: "Ticket is open".into(),
            }]),
            success: Some(true),
            duration_ms: Some(42),
            created_at_ms: None,
        }
    );
}

#[test]
fn rebuilds_dynamic_tool_item_from_response_event_alone() {
    // Limited history mode persists only the response event, so the item
    // must be reconstructible without the request.
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::UserMessage(UserMessageEvent {
            message: "publish an artifact".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        }),
        EventMsg::DynamicToolCallResponse(DynamicToolCallResponseEvent {
            call_id: "dyn-1".into(),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            namespace: None,
            tool: "publish_artifact".into(),
            arguments: serde_json::json!({
                "title": "Chart",
                "source": {"type": "inline", "content": "<h1>hi</h1>", "mimeType": "text/html"},
            }),
            content_items: vec![CoreDynamicToolCallOutputContentItem::InputText {
                text: "Artifact displayed to the user.".into(),
            }],
            success: true,
            error: None,
            duration: Duration::from_millis(3),
        }),
    ];

    let items = events
        .into_iter()
        .map(RolloutItem::EventMsg)
        .collect::<Vec<_>>();
    let turns = build_turns_from_rollout_items(&items);
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items[1],
        ThreadItem::DynamicToolCall {
            id: "dyn-1".into(),
            namespace: None,
            tool: "publish_artifact".into(),
            arguments: serde_json::json!({
                "title": "Chart",
                "source": {"type": "inline", "content": "<h1>hi</h1>", "mimeType": "text/html"},
            }),
            status: DynamicToolCallStatus::Completed,
            content_items: Some(vec![DynamicToolCallOutputContentItem::InputText {
                text: "Artifact displayed to the user.".into(),
            }]),
            success: Some(true),
            duration_ms: Some(3),
            created_at_ms: None,
        }
    );
}

#[test]
fn typed_event_command_event_history_uses_typed_item_id() {
    let event = EventCommandEvent {
        subscription_id: "sub-1".into(),
        kind: protocol::event_command::EventCommandEventKind::Exited,
        label: Some("tests".into()),
        command: "cargo test".into(),
        cwd: None,
        line: None,
        sequence: None,
        exit_code: Some(0),
        signal: None,
        message: Some("done".into()),
        truncated: false,
        created_at: 1_700_000_000,
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::EventCommandEventCompleted(
            protocol::protocol::EventCommandDisplayEvent {
                thread_id: ThreadId::new(),
                turn_id: "turn-1".into(),
                id: "typed-event-command".into(),
                event,
                completed_at_ms: 123,
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::EventCommandEvent {
            id: "typed-event-command".into(),
            subscription_id: "sub-1".into(),
            kind: app_server_protocol::EventCommandEventKind::Exited,
            label: Some("tests".into()),
            command: "cargo test".into(),
            cwd: None,
            line: None,
            sequence: None,
            exit_code: Some(0),
            signal: None,
            message: Some("done".into()),
            truncated: false,
            created_at: 1_700_000_000,
        }]
    );
}

#[test]
fn legacy_event_command_completed_history_rebuilds_thread_item() {
    let event = EventCommandEvent {
        subscription_id: "sub-1".into(),
        kind: protocol::event_command::EventCommandEventKind::Exited,
        label: Some("tests".into()),
        command: "cargo test".into(),
        cwd: None,
        line: None,
        sequence: Some(3),
        exit_code: Some(0),
        signal: None,
        message: Some("done".into()),
        truncated: false,
        created_at: 1_700_000_000,
    };
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::EventCommandEvent(CoreEventCommandEventItem {
                id: "event-command-1".into(),
                event,
            }),
            completed_at_ms: 123,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::EventCommandEvent {
            id: "event-command-1".into(),
            subscription_id: "sub-1".into(),
            kind: app_server_protocol::EventCommandEventKind::Exited,
            label: Some("tests".into()),
            command: "cargo test".into(),
            cwd: None,
            line: None,
            sequence: Some(3),
            exit_code: Some(0),
            signal: None,
            message: Some("done".into()),
            truncated: false,
            created_at: 1_700_000_000,
        }]
    );
}

#[test]
fn legacy_event_command_started_history_does_not_create_completed_item() {
    let items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemStarted(ItemStartedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: CoreTurnItem::EventCommandEvent(CoreEventCommandEventItem {
                id: "event-command-1".into(),
                event: EventCommandEvent {
                    subscription_id: "sub-1".into(),
                    kind: protocol::event_command::EventCommandEventKind::Output,
                    label: Some("tests".into()),
                    command: "cargo test".into(),
                    cwd: None,
                    line: Some("running".into()),
                    sequence: Some(3),
                    exit_code: None,
                    signal: None,
                    message: None,
                    truncated: false,
                    created_at: 1_700_000_000,
                },
            }),
            started_at_ms: 123,
        })),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
}

#[test]
fn typed_event_driven_tool_history_rebuilds_trigger_item() {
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
        RolloutItem::EventMsg(EventMsg::EventDrivenToolCompleted(
            protocol::protocol::EventDrivenToolDisplayEvent {
                thread_id: ThreadId::new(),
                turn_id: "turn-1".into(),
                id: "typed-trigger".into(),
                trigger,
                completed_at_ms: 123,
            },
        )),
    ];

    let turns = build_turns_from_rollout_items(&items);

    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].items,
        vec![ThreadItem::EventDrivenTool {
            id: "typed-trigger".into(),
            tool: "fs_subscribe".into(),
            title: "File watch triggered".into(),
            text: "build.log changed".into(),
        }]
    );
}

/// Tool items whose completion event carries an absolute time must surface it
/// as their own `created_at_ms` (not the turn clock), and it must stay stable
/// once the turn completes.
#[test]
fn tool_items_take_their_own_completion_time_and_stay_stable() {
    let exec_end = |completed_at_ms: i64| {
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: String::new(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: String::new(),
            status: CoreExecCommandStatus::Completed,
        })
    };

    let base = [
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: Some(1_000),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        exec_end(1_500),
        EventMsg::DynamicToolCallResponse(DynamicToolCallResponseEvent {
            call_id: "dyn-1".into(),
            turn_id: "turn-1".into(),
            completed_at_ms: 1_700,
            namespace: None,
            tool: "publish".into(),
            arguments: serde_json::json!({}),
            content_items: vec![],
            success: true,
            error: None,
            duration: Duration::from_millis(3),
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &base
            .iter()
            .cloned()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    let exec = turns[0]
        .items
        .iter()
        .find(|item| item.id() == "exec-1")
        .expect("exec item");
    assert_eq!(exec.created_at_ms(), Some(1_500));
    let dynamic = turns[0]
        .items
        .iter()
        .find(|item| item.id() == "dyn-1")
        .expect("dynamic item");
    assert_eq!(dynamic.created_at_ms(), Some(1_700));

    let mut completed = base.to_vec();
    completed.push(EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-1".into(),
        last_agent_message: None,
        completed_at: Some(9_600),
        duration_ms: Some(8_600),
        time_to_first_token_ms: None,
    }));
    let turns = build_turns_from_rollout_items(
        &completed
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    assert_eq!(turns[0].completed_at, Some(9_600));
    let exec = turns[0]
        .items
        .iter()
        .find(|item| item.id() == "exec-1")
        .expect("exec item");
    assert_eq!(exec.created_at_ms(), Some(1_500));
}

/// Events without a persisted absolute timestamp (patch apply, mcp call, web
/// search, image generation) must keep `created_at_ms = None` so replay falls
/// back to the turn clock instead of fabricating a time.
#[test]
fn events_without_persisted_timestamp_keep_created_at_none() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: Some(1_000),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::PatchApplyEnd(PatchApplyEndEvent {
            call_id: "patch-1".into(),
            turn_id: "turn-1".into(),
            stdout: String::new(),
            stderr: String::new(),
            success: true,
            changes: HashMap::new(),
            status: CorePatchApplyStatus::Completed,
        }),
        EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: "mcp-1".into(),
            invocation: McpInvocation {
                server: "docs".into(),
                tool: "lookup".into(),
                arguments: Some(serde_json::json!({"id":"1"})),
            },
            mcp_app_resource_uri: None,
            duration: Duration::from_millis(8),
            completed_at_ms: 0,
            result: Err("boom".into()),
        }),
        EventMsg::WebSearchEnd(WebSearchEndEvent {
            call_id: "search-1".into(),
            query: "codex".into(),
            action: CoreWebSearchAction::Search {
                query: Some("codex".into()),
                queries: None,
            },
        }),
        EventMsg::ImageGenerationEnd(ImageGenerationEndEvent {
            call_id: "img-1".into(),
            status: "completed".into(),
            arguments: serde_json::json!({}),
            revised_prompt: None,
            result: "ok".into(),
            saved_path: None,
            image_url: None,
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    for id in ["patch-1", "mcp-1", "search-1", "img-1"] {
        let item = turns[0]
            .items
            .iter()
            .find(|item| item.id() == id)
            .unwrap_or_else(|| panic!("missing item {id}"));
        assert_eq!(
            item.created_at_ms(),
            None,
            "item {id} must fall back to turn"
        );
    }
}

/// A same-id ExecCommand begin (started_at_ms) then end (completed_at_ms) must
/// settle on the completion time, not the start time, once finished.
#[test]
fn exec_begin_then_end_settles_created_at_on_completion_time() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: Some(1_000),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ExecCommandBegin(ExecCommandBeginEvent {
            call_id: "exec-1".into(),
            started_at_ms: 1_200,
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
        }),
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 1_800,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: String::new(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: String::new(),
            status: CoreExecCommandStatus::Completed,
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    let exec = turns[0]
        .items
        .iter()
        .find(|item| item.id() == "exec-1")
        .expect("exec item");
    assert_eq!(
        exec.created_at_ms(),
        Some(1_800),
        "finished command must show completion time, not start time"
    );
}

/// Legacy rollouts predate the timestamp fields, so they deserialize as 0.
/// A 0 must be treated as unknown: keep created_at_ms = None so the client
/// falls back to the turn clock instead of rendering a 1970 time.
#[test]
fn zero_timestamps_from_legacy_rollout_are_treated_as_unknown() {
    let events = vec![
        EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-1".into(),
            started_at: Some(1_000),
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }),
        EventMsg::ExecCommandEnd(ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            command: vec!["echo".into(), "done".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo done".into(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: None,
            stdout: String::new(),
            stderr: String::new(),
            aggregated_output: "done\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(5),
            formatted_output: String::new(),
            status: CoreExecCommandStatus::Completed,
        }),
        EventMsg::DynamicToolCallResponse(DynamicToolCallResponseEvent {
            call_id: "dyn-1".into(),
            turn_id: "turn-1".into(),
            completed_at_ms: 0,
            namespace: None,
            tool: "publish".into(),
            arguments: serde_json::json!({}),
            content_items: vec![],
            success: true,
            error: None,
            duration: Duration::from_millis(3),
        }),
    ];

    let turns = build_turns_from_rollout_items(
        &events
            .into_iter()
            .map(RolloutItem::EventMsg)
            .collect::<Vec<_>>(),
    );
    for id in ["exec-1", "dyn-1"] {
        let item = turns[0]
            .items
            .iter()
            .find(|item| item.id() == id)
            .unwrap_or_else(|| panic!("missing item {id}"));
        assert_eq!(
            item.created_at_ms(),
            None,
            "item {id} zero ts must be unknown"
        );
    }
}
