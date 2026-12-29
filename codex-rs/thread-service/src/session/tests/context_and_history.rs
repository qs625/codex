/// Projects the goal-related user messages a client would render.
///
/// This checks the "session → rollout items → display projection" path: it
/// depends on `thread_history`'s user-message projection, so it verifies how the
/// session records goal inputs, not the history builder itself.
fn goal_display_messages(items: &[RolloutItem]) -> Vec<(String, String, String)> {
    thread_history::build_turns_from_rollout_items(items)
        .into_iter()
        .flat_map(|turn| {
            turn.items.into_iter().filter_map(move |item| match item {
                app_server_protocol::ThreadItem::UserMessage { id, content, .. } => {
                    let [app_server_protocol::UserInput::Text { text, .. }] = content.as_slice() else {
                        panic!("expected a single unchanged goal text");
                    };
                    Some((turn.id.clone(), id, text.clone()))
                }
                _ => None,
            })
        })
        .collect()
}

#[tokio::test]
async fn goal_display_three_inputs_keep_raw_bytes_and_replay_stable_occurrences() {
    let (mut session, context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (tx, rx) = async_channel::unbounded();
    session.tx_event = tx;
    let goal = protocol::protocol::ThreadGoal {
        thread_id: session.conversation_id,
        objective: "A & B <draft>\n\nKeep every byte.".into(),
        status: protocol::protocol::ThreadGoalStatus::Active,
        token_budget: Some(1000),
        tokens_used: 1000,
        time_used_seconds: 45,
        created_at: 1,
        updated_at: 2,
    };
    let inputs = vec![
        agent_runtime::goal_continuation_input_item(&goal, None).expect("render"),
        agent_runtime::goal_objective_updated_steering_item(&goal, None).expect("render"),
        agent_runtime::goal_budget_limit_steering_item(&goal, None).expect("render"),
        agent_runtime::goal_continuation_input_item(&goal, None).expect("render"),
    ];
    let mut expected_raw = Vec::new();
    let started = RolloutItem::EventMsg(EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
        turn_id: context.sub_id.clone(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }));
    session.persist_rollout_items(std::slice::from_ref(&started)).await;
    let mut live = vec![started];
    for input in inputs {
        let raw: ResponseItem = input.into();
        assert!(parse_turn_item(&raw).is_none(), "model/hook classification stays contextual");
        assert!(!context_manager::is_real_user_message_boundary(&raw));
        let before = session.history_len().await;
        let inspected = hooks::inspect_pending_input(
            &session, &context, PendingInputItem::GoalContext(raw.clone()),
        ).await;
        let hooks::PendingInputHookDisposition::Accepted(accepted) = inspected else {
            panic!("goal contextual input should retain its original admission");
        };
        assert_eq!(session.history_len().await, before, "pending inspection is not recording");
        hooks::record_pending_input(&session, &context, *accepted).await;
        expected_raw.push(raw);
        while let Ok(event) = rx.try_recv() {
            match event.msg {
                EventMsg::ItemCompleted(event) => {
                    assert_eq!(event.turn_id, context.sub_id);
                    assert!(matches!(event.item, TurnItem::UserMessage(_)));
                    live.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(event)));
                }
                EventMsg::HookStarted(_) | EventMsg::HookCompleted(_) | EventMsg::UserMessage(_) => {
                    panic!("goal must not run user hooks or emit a legacy alias");
                }
                _ => {}
            }
        }
    }
    assert_eq!(live.len(), 5);
    let history = session.clone_history().await;
    assert_eq!(history.raw_items(), expected_raw.as_slice(), "one unchanged model input per occurrence");
    session.flush_rollout().await.unwrap();
    let durable = current_segment_raw_items(&session).await;
    let raw = durable.iter().filter_map(|item| match item {
        RolloutItem::ResponseItem(item) => Some(item.clone()),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(raw, expected_raw);
    let visible = goal_display_messages(&live);
    assert_eq!(visible, goal_display_messages(&durable));
    assert_eq!(visible.len(), 4);
    let ids = visible.iter().map(|(_, id, _)| id).collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 4, "identical text in one turn is still a distinct occurrence");
    assert_eq!(visible[0].2, visible[3].2);
    for ((turn_id, _, text), raw) in visible.iter().zip(&expected_raw) {
        let ResponseItem::Message { content, .. } = raw else { unreachable!() };
        let [ContentItem::InputText { text: original }] = content.as_slice() else { unreachable!() };
        assert_eq!(text, original);
        assert_eq!(turn_id, &context.sub_id);
        assert!(text.contains("A &amp; B &lt;draft&gt;"));
    }
    let mut replayed = durable.clone();
    replayed.extend(live.into_iter().filter(|item| matches!(
        item, RolloutItem::EventMsg(EventMsg::ItemCompleted(_))
    )));
    assert_eq!(goal_display_messages(&replayed), visible, "same IDs upsert on reconnect");
    let raw_only = durable.into_iter().filter(|item| !matches!(
        item, RolloutItem::EventMsg(EventMsg::ItemCompleted(_))
    )).collect::<Vec<_>>();
    assert!(goal_display_messages(&raw_only).is_empty(), "no backfill of legacy raw-only inputs");
}

#[tokio::test]
async fn goal_display_append_failure_preserves_non_strict_input_without_flush_or_retry() {
    let (mut session, context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let inner = session.services.live_thread.clone().unwrap();
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
        inner: inner.clone(),
        failure: CompactCheckpointFailure::GoalAppend(Arc::clone(&attempts)),
        cache_control: None,
    }));
    let (tx, rx) = async_channel::unbounded();
    session.tx_event = tx;
    let raw = ResponseItem::Message {
        id: None, role: "user".into(), phase: None,
        content: vec![ContentItem::InputText { text: "<goal_context>\nunchanged\n</goal_context>".into() }],
    };
    session.record_goal_context(&context, raw.clone()).await;
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(session.clone_history().await.raw_items(), &[raw]);
    let overlay = session.display_rollout_items.lock().await.to_vec();
    let mut live = Vec::new();
    let mut usage_events = 0;
    while let Ok(event) = rx.try_recv() {
        match event.msg {
            EventMsg::ItemCompleted(event) => live.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(event))),
            EventMsg::ThreadContextUsageUpdated(_) => usage_events += 1,
            EventMsg::UserMessage(_) | EventMsg::HookStarted(_) | EventMsg::HookCompleted(_) => panic!("unexpected alias/hook"),
            _ => {}
        }
    }
    assert_eq!(live.len(), 1);
    assert_eq!(goal_display_messages(&overlay), goal_display_messages(&live));
    assert_eq!(usage_events, 1);
    // Flush the inner fixture only to inspect what actually survived. The
    // failing wrapper panics if production tries to introduce a flush.
    inner.flush().await.unwrap();
    assert!(goal_display_messages(&current_segment_raw_items(&session).await).is_empty());
}

#[tokio::test]
async fn goal_display_invalid_carrier_keeps_raw_and_ordinary_wrapper_is_not_a_source() {
    let (mut session, context) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    session.tx_event = tx;
    let raw = ResponseItem::Message {
        id: None, role: "user".into(), phase: None,
        content: vec![
            ContentItem::InputText { text: "one".into() },
            ContentItem::InputText { text: "two".into() },
        ],
    };
    session.record_goal_context(&context, raw.clone()).await;
    assert_eq!(session.clone_history().await.raw_items(), &[raw]);
    while let Ok(event) = rx.try_recv() {
        assert!(!matches!(event.msg, EventMsg::ItemCompleted(_)));
    }
    let contextual: ResponseItem = ResponseInputItem::Message {
        role: "user".into(), phase: None,
        content: vec![ContentItem::InputText { text: "<goal_context>\nuser supplied\n</goal_context>".into() }],
    }.into();
    let inspected = hooks::inspect_pending_input(
        &session, &context, PendingInputItem::HookInspectable(contextual),
    ).await;
    assert!(matches!(inspected, hooks::PendingInputHookDisposition::Accepted(record)
        if matches!(*record, hooks::PendingInputRecord::ConversationItem { .. })));
    let content = vec![UserInput::Text {
        text: "<goal_context>\nordinary user data\n</goal_context>".into(),
        text_elements: Vec::new(),
    }];
    let projected = model_input::project_user_input(content.clone());
    let ordinary = PendingInputItem::user_message(
        content, projected.response_input_item.into(), projected.model_input_provenance,
    );
    let inspected = hooks::inspect_pending_input(&session, &context, ordinary).await;
    let hooks::PendingInputHookDisposition::Accepted(record) = inspected else {
        panic!("ordinary contextual input keeps its existing admission");
    };
    assert!(matches!(*record, hooks::PendingInputRecord::ConversationItem { .. }));
    hooks::record_pending_input(&session, &context, *record).await;
    while let Ok(event) = rx.try_recv() {
        assert!(!matches!(event.msg, EventMsg::ItemCompleted(_)),
            "a user-supplied wrapper must not acquire the goal display path");
    }
}

#[test]
fn observed_response_item_id_preserves_variant_and_borrowed_id_semantics() {
    use protocol::models::CommandExecutionNotificationKind;
    use protocol::models::CommandWaitStatus;
    use protocol::models::ThreadGoalUpdateEventAction;
    use protocol::models::ThreadGoalUpdateEventSource;
    use protocol::models::ThreadGoalUpdateGoal;
    use protocol::models::ThreadGoalUpdateGoalStatus;
    use protocol::models::WorkflowRunProgressEvent;
    use protocol::models::WorkflowRunProgressKind;

    let constructors: [fn(Option<String>) -> ResponseItem; 9] = [
        |id| ResponseItem::CommandWait {
            id,
            command_id: "cmd".into(),
            status: CommandWaitStatus::Completed,
            notification: None,
            exit_code: None,
            wall_time_seconds: 0.0,
            wait_timeout_ms: 0,
            created_at_ms: 0,
        },
        |id| ResponseItem::CommandWriteStdin {
            id,
            command_id: "cmd".into(),
            bytes_written: 0,
            contains_newline: false,
            created_at_ms: 0,
        },
        |id| ResponseItem::CommandExecutionNotification {
            id,
            command_item_id: "cmd".into(),
            kind: CommandExecutionNotificationKind::Exit,
            message: String::new(),
            output: None,
            exit_code: None,
            created_at_ms: 0,
        },
        |id| ResponseItem::WorkflowRunProgress {
            id,
            event: WorkflowRunProgressEvent {
                run_id: "run".into(),
                workflow_id: "workflow".into(),
                status: serde_json::Value::Null,
                runner_status: String::new(),
                kind: WorkflowRunProgressKind::Started,
                message: String::new(),
                updated_at: 0,
            },
        },
        |id| ResponseItem::EventCommandEvent {
            id,
            event: EventCommandEvent {
                subscription_id: "sub".into(),
                kind: EventCommandEventKind::Output,
                label: None,
                command: String::new(),
                cwd: None,
                line: None,
                sequence: None,
                exit_code: None,
                signal: None,
                message: None,
                truncated: false,
                created_at: 0,
            },
        },
        |id| ResponseItem::EventDrivenTool {
            id,
            trigger: EventDrivenToolTrigger {
                tool: "fs_subscribe".into(),
                title: String::new(),
                text: String::new(),
            },
        },
        |id| ResponseItem::ThreadGoalUpdate {
            id,
            goal: ThreadGoalUpdateGoal {
                thread_id: ThreadId::new(),
                objective: String::new(),
                status: ThreadGoalUpdateGoalStatus::Active,
                token_budget: None,
                tokens_used: 0,
                time_used_seconds: 0,
                created_at: 0,
                updated_at: 0,
            },
            action: ThreadGoalUpdateEventAction::Created,
            source: ThreadGoalUpdateEventSource::System,
            previous_status: None,
        },
        |id| ResponseItem::InterAgentCommunication {
            id,
            communication: InterAgentCommunication::new(
                AgentPath::root(),
                AgentPath::root(),
                Vec::new(),
                String::new(),
                InterAgentOperation::SendMessage,
            ),
        },
        // ID selection deliberately includes operations excluded by display classification.
        |id| ResponseItem::InterAgentCommunication {
            id,
            communication: InterAgentCommunication::new(
                AgentPath::root(),
                AgentPath::root(),
                Vec::new(),
                String::new(),
                InterAgentOperation::Unknown,
            ),
        },
    ];
    for (variant, construct) in constructors.into_iter().enumerate() {
        for expected in [Some("item-id"), Some(""), None] {
            let id = expected.map(str::to_owned);
            let pointer = id.as_deref().map(str::as_ptr);
            let item = construct(id);
            let actual = crate::session::response_item_id(&item);
            assert_eq!(actual, expected, "variant {variant}");
            assert_eq!(actual.map(str::as_ptr), pointer, "variant {variant}");
        }
    }
    for id in [Some("message-id"), Some(""), None] {
        let item = ResponseItem::Message {
            id: id.map(str::to_owned),
            role: "assistant".into(),
            content: Vec::new(),
            phase: None,
        };
        assert_eq!(crate::session::response_item_id(&item), None);
    }
}

#[tokio::test]
async fn registered_metadata_uses_effective_tool_projection_including_hidden_override() {
    let (mut session, mut turn) = make_session_and_context().await;
    let runtime = std::sync::Weak::<crate::ThreadService>::new();
    session.services.tool_service = Arc::new(tool_service::ToolService::new(
        Arc::clone(&session.services.approval_service),
        Arc::clone(&session.services.command_service_api),
        Arc::clone(&session.services.goal_service),
        Arc::clone(&session.services.mcp_service),
        Arc::new(permissions_service::PermissionsService),
        runtime,
    ));
    turn.dynamic_tools = vec![DynamicToolSpec {
        namespace: None, name: "r268_registered_probe".into(),
        description: "Dynamic registered definition".into(),
        input_schema: serde_json::json!({"type": "object", "properties": {}}),
        defer_loading: false,
    }];
    let session = Arc::new(session);
    let turn = Arc::new(turn);
    let mut inputs = test_tool_inputs(Arc::clone(&session), Arc::clone(&turn));
    let specs = crate::session::turn::model_visible_tool_specs(&session, &turn, &inputs);
    let prepared = tool_service_api::create_tools_json_for_responses_api(&specs).unwrap();
    assert!(serde_json::to_string(&prepared).unwrap().contains("r268_registered_probe"));
    let registered = crate::context_usage::prepared_tool_metadata_bytes(&prepared).unwrap();
    assert!(registered > 0);
    session.state.lock().await.history.set_registered_tool_metadata_bytes(Some(registered));
    let visible = session.usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include).await.context_usage.unwrap();
    assert_eq!(visible.categories.tools_metadata, registered);
    Arc::get_mut(&mut inputs).unwrap().expose_model_visible_tools = false;
    let hidden = crate::session::turn::model_visible_tool_specs(&session, &turn, &inputs);
    assert!(hidden.is_empty(), "effective override hides all registered definitions");
    let prepared = tool_service_api::create_tools_json_for_responses_api(&hidden).unwrap();
    session.state.lock().await.history.set_registered_tool_metadata_bytes(
        crate::context_usage::prepared_tool_metadata_bytes(&prepared),
    );
    let hidden = session.usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include).await.context_usage.unwrap();
    assert_eq!(hidden.categories.tools_metadata, 0);
    assert_eq!(hidden.tools_metadata_source, Some(protocol::protocol::ToolsMetadataSource::RegisteredTools));
}

fn file_system_policy_with_unreadable_glob(turn_context: &TurnContext) -> FileSystemSandboxPolicy {
    #[allow(deprecated)]
    let mut policy = FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(
        &turn_context.sandbox_policy(),
        &turn_context.cwd,
    );
    #[allow(deprecated)]
    let cwd_display = turn_context.cwd.as_path().display().to_string();
    policy.entries.push(FileSystemSandboxEntry {
        path: FileSystemPath::GlobPattern {
            pattern: format!("{cwd_display}/**/*.env"),
        },
        access: FileSystemAccessMode::None,
    });
    policy
}

#[tokio::test]
async fn cancelled_cell_commit_waiter_preserves_failed_and_successful_outcomes() {
    for outcome in [0, 1, 2] {
        let (mut session, mut origin) = make_session_and_context().await;
        attach_thread_persistence(&mut session).await;
        let entered = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        let failure = if outcome == 2 {
            CompactCheckpointFailure::CellFlushSuccessPause {
                entered: entered.clone(), resume: resume.clone(),
            }
        } else if outcome == 1 {
            CompactCheckpointFailure::CellFlushPause {
                entered: entered.clone(), resume: resume.clone(),
            }
        } else {
            CompactCheckpointFailure::CellAppendPause {
                entered: entered.clone(), resume: resume.clone(),
            }
        };
        session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
            inner: session.services.live_thread.clone().unwrap(),
            failure,
            cache_control: None,
        }));
        let session = Arc::new(session);
        let _ = session.self_weak.set(Arc::downgrade(&session));
        origin.session = Arc::downgrade(&session);
        let origin = Arc::new(origin);
        let item = ResponseItem::CodeModeCellNotification {
            id: Some("origin:call:cell:1".into()),
            origin_turn_id: origin.sub_id.clone(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: vec![ContentItem::InputText { text: "retained terminal".into() }],
        };
        let permit = Arc::new(session.code_mode_output_budget.clone().try_acquire_owned().unwrap());
        let notification = Arc::new(thread_service_api::CodeModePendingNotification::new(
            item, origin, permit,
        ));
        let weak_notification = Arc::downgrade(&notification);
        let worker_session = Arc::clone(&session);
        let waiter = tokio::spawn(async move {
            worker_session.commit_code_mode_notification(notification).await
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
            .await.expect("commit reaches injected append/flush boundary");
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        assert!(weak_notification.upgrade().is_some());
        resume.notify_one();
        let result = session.drain_code_mode_notifications_for_shutdown().await;
        if outcome == 2 {
            result.expect("successful owned commit survives cancelled waiter");
            assert!(session.code_mode_output_error.lock().await.is_none());
            assert!(weak_notification.upgrade().is_none());
            assert_eq!(session.code_mode_output_budget.available_permits(), 8);
            let stored = session.services.live_thread.as_ref().unwrap()
                .load_history(false).await.unwrap();
            assert_eq!(stored.items.iter().filter(|item| matches!(item,
                RolloutItem::ResponseItem(ResponseItem::CodeModeCellNotification { .. })
            )).count(), 1);
            assert_eq!(stored.items.iter().filter(|item| matches!(item,
                RolloutItem::EventMsg(EventMsg::CodeModeCellNotificationCompleted(_))
            )).count(), 1);
        } else {
            assert!(result.is_err());
            assert!(session.code_mode_output_error.lock().await.is_some());
            assert!(weak_notification.upgrade().is_some(), "failed operation is retained");
            assert_eq!(session.code_mode_output_budget.available_permits(), 7);
        }
    }
}

fn response_input_text(items: &[ResponseItem]) -> String {
    items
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
        .join("\n")
}

#[derive(Clone)]
enum CompactCheckpointFailure {
    None,
    GoalAppend(Arc<std::sync::atomic::AtomicUsize>),
    Append,
    Flush,
    CellAppendPause { entered: Arc<tokio::sync::Notify>, resume: Arc<tokio::sync::Notify> },
    CellFlushPause { entered: Arc<tokio::sync::Notify>, resume: Arc<tokio::sync::Notify> },
    CellFlushSuccessPause { entered: Arc<tokio::sync::Notify>, resume: Arc<tokio::sync::Notify> },
    ShutdownAbortPause { entered: Arc<tokio::sync::Notify>, resume: Arc<tokio::sync::Notify>, fail: bool },
    ShutdownAbortHang { entered: Arc<tokio::sync::Notify> },
}

async fn session_with_ordered_cache_store() -> (Arc<Session>, Arc<CacheCheckpointControl>, async_channel::Receiver<Event>) {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (tx, rx) = async_channel::unbounded();
    session.tx_event = tx;
    let control = Arc::new(CacheCheckpointControl::default());
    session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
        inner: session.services.live_thread.clone().unwrap(),
        failure: CompactCheckpointFailure::None,
        cache_control: Some(Arc::clone(&control)),
    }));
    (Arc::new(session), control, rx)
}

#[tokio::test]
async fn cache_pending_write_precedes_active_seal_and_same_turn_reopen() {
    let (session, control, _) = session_with_ordered_cache_store().await;
    session.begin_cache_turn("turn").await;
    let pending_session = Arc::clone(&session);
    let pending = tokio::spawn(async move {
        pending_session.begin_cache_request(
            "turn",
            Box::new(model_service_api::UnknownModelUsageObservation),
            &CancellationToken::new(),
        ).await
    });
    control.started.notified().await;
    let closing_session = Arc::clone(&session);
    let close = tokio::spawn(async move { closing_session.seal_cache_turn("turn").await });
    assert!(control.writes.lock().unwrap().is_empty());
    control.release.add_permits(2);
    let mut guard = pending.await.unwrap().unwrap();
    close.await.unwrap();
    assert!(!guard.finish(), "sealed active scope rejects a late receipt");
    {
        let writes = control.writes.lock().unwrap();
        assert_eq!(writes.len(), 2);
        assert!(!writes[0].settled);
        assert!(writes[1].settled);
        assert_eq!(writes[1].snapshot.ended_requests, None);
    }
    control.release.add_permits(1);
    let reopened = session.begin_cache_request(
        "turn",
        Box::new(model_service_api::UnknownModelUsageObservation),
        &CancellationToken::new(),
    ).await.unwrap();
    assert!(!control.writes.lock().unwrap()[2].settled);
    drop(reopened);
}

#[tokio::test]
async fn failed_cache_usage_and_close_push_live_unknown_without_settled_claim() {
    struct GenerationObservation;
    impl model_service_api::ModelUsageObservation for GenerationObservation {
        fn observer(&self) -> Option<Arc<dyn model_service_api::ModelUsageObserver>> { None }
        fn finish(self: Box<Self>) -> model_service_api::ModelRequestUsage {
            model_service_api::ModelRequestUsage {
                generation: model_service_api::ModelGenerationUsage {
                    completed_attempts: 1, ttft_samples: 1, ttft_total_micros: 20,
                    output_samples: 1, output_tokens: 7, output_total_micros: 30,
                    ..Default::default()
                },
                ..Default::default()
            }
        }
    }
    let (session, control, rx) = session_with_ordered_cache_store().await;
    let initial = crate::cache_usage::CacheUsageState::new("epoch".into()).snapshot();
    let known = protocol::protocol::CacheUsageSnapshot {
        epoch_id: "epoch".into(),
        reported_requests: "1".into(),
        ended_requests: Some("1".into()),
        reported_usage: None,
        generation: None,
        result: protocol::protocol::CacheUsageResult::Known {
            input_tokens: "10".into(),
            cached_input_tokens: "5".into(),
        },
    };
    let prior = [(initial, false), (known.clone(), true)].map(|(snapshot, settled)| {
        RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            info: None,
            rate_limits: None,
            cache_usage: Some(protocol::protocol::CacheUsageCheckpoint {
                snapshot,
                turn_id: Some("previous".into()),
                settled,
            }),
        }))
    });
    *session.cache_usage.lock().unwrap() =
        crate::cache_usage::CacheUsageState::from_rollout("epoch".into(), &prior);
    assert_eq!(session.cache_usage.lock().unwrap().snapshot(), known);
    control.release.add_permits(3);
    let mut guard = session.begin_cache_request(
        "turn",
        Box::new(GenerationObservation),
        &CancellationToken::new(),
    ).await.unwrap();
    while rx.try_recv().is_ok() {}
    guard.finish();
    control.fail_flush.store(true, std::sync::atomic::Ordering::SeqCst);
    session.publish_cache_usage("turn").await;
    session.seal_cache_turn("turn").await;
    for _ in 0..2 {
        let event = rx.recv().await.unwrap();
        let EventMsg::TokenCount(event) = event.msg else { panic!("expected cache-only fact") };
        assert!(event.info.is_none());
        let checkpoint = event.cache_usage.unwrap();
        assert!(!checkpoint.settled, "failed IO cannot publish durable close success");
        assert_eq!(checkpoint.snapshot.ended_requests, None);
        assert!(matches!(checkpoint.snapshot.result, protocol::protocol::CacheUsageResult::Unknown { .. }));
        let generation = checkpoint.snapshot.generation.unwrap();
        assert_eq!(generation.ttft_samples, "1");
        assert_eq!(generation.ttft_total_micros, "20");
        assert_eq!(generation.output_tokens, "7");
        assert_eq!(generation.output_total_micros, "30");
        assert!(generation.unknown_history && generation.incomplete);
    }
    assert!(rx.try_recv().is_err());
    let reload = crate::cache_usage::CacheUsageState::from_rollout("epoch".into(), &prior);
    assert_eq!(reload.snapshot(), known, "only the durable prefix survives reload");
}

#[tokio::test]
async fn cancelled_pending_store_append_never_registers_provider_observation() {
    let (session, control, _) = session_with_ordered_cache_store().await;
    let token = CancellationToken::new();
    let pending_token = token.clone();
    let pending_session = Arc::clone(&session);
    let pending = tokio::spawn(async move {
        pending_session.begin_cache_request(
            "cancelled",
            Box::new(model_service_api::UnknownModelUsageObservation),
            &pending_token,
        ).await
    });
    control.started.notified().await;
    token.cancel();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), pending).await.unwrap().unwrap(),
        Err(ProtocolErr::TurnAborted),
    ));
    assert!(control.writes.lock().unwrap().is_empty(), "cancelled append never reached durable owner");
    control.release.add_permits(1);
    session.seal_cache_turn("cancelled").await;
    let writes = control.writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(writes[0].settled);
    assert_eq!(writes[0].snapshot.result, protocol::protocol::CacheUsageResult::Empty);
}

#[tokio::test]
async fn compact_without_store_publishes_actual_unknown_owner_snapshot() {
    let (mut session, context) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    session.tx_event = tx;
    install_test_compact(&session, &context, "ephemeral compact").await;
    let owner = session.cache_usage.lock().unwrap().snapshot();
    assert!(matches!(owner.result, protocol::protocol::CacheUsageResult::Unknown { .. }));
    let mut delivered = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let EventMsg::TokenCount(event) = event.msg
            && let Some(checkpoint) = event.cache_usage
        {
            delivered.push(checkpoint.snapshot);
        }
    }
    assert_eq!(delivered, vec![owner]);
}

struct FailingCompactCheckpointLiveThread {
    inner: SharedLiveThread,
    failure: CompactCheckpointFailure,
    cache_control: Option<Arc<CacheCheckpointControl>>,
}

struct CacheCheckpointControl {
    started: tokio::sync::Notify,
    release: tokio::sync::Semaphore,
    fail_flush: std::sync::atomic::AtomicBool,
    writes: std::sync::Mutex<Vec<protocol::protocol::CacheUsageCheckpoint>>,
}

impl Default for CacheCheckpointControl {
    fn default() -> Self {
        Self {
            started: tokio::sync::Notify::new(),
            release: tokio::sync::Semaphore::new(0),
            fail_flush: std::sync::atomic::AtomicBool::new(false),
            writes: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl LiveThreadHandle for FailingCompactCheckpointLiveThread {
    fn append_items<'a>(
        &'a self,
        items: &'a [RolloutItem],
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<()>> {
        Box::pin(async move {
            if let CompactCheckpointFailure::GoalAppend(attempts) = &self.failure
                && items.iter().any(|item| matches!(
                    item,
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                        item: TurnItem::UserMessage(_), ..
                    }))
                ))
            {
                attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected goal input append failure".into(),
                });
            }
            if let CompactCheckpointFailure::ShutdownAbortPause { entered, resume, fail } = &self.failure
                && items.iter().any(|item| matches!(item, RolloutItem::EventMsg(EventMsg::TurnAborted(_))))
            {
                self.inner.append_items(items).await?;
                self.inner.flush().await?;
                entered.notify_one();
                resume.notified().await;
                return if *fail {
                    Err(thread_store_api::ThreadStoreError::Internal { message: "injected shutdown abort ambiguity".into() })
                } else { Ok(()) };
            }
            if let CompactCheckpointFailure::ShutdownAbortHang { entered } = &self.failure
                && items.iter().any(|item| matches!(item, RolloutItem::EventMsg(EventMsg::TurnAborted(_))))
            {
                entered.notify_one();
                std::future::pending::<()>().await;
                unreachable!("shutdown abort writer must be cancelled by the bounded wait");
            }
            if let CompactCheckpointFailure::CellAppendPause { entered, resume } = &self.failure
                && items.iter().any(|item| matches!(item, RolloutItem::ResponseItem(
                    ResponseItem::CodeModeCellNotification { .. }
                )))
            {
                self.inner.append_items(items).await?;
                entered.notify_one();
                resume.notified().await;
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected cell append ambiguity".into(),
                });
            }
            if let Some(control) = self.cache_control.as_ref()
                && let Some(checkpoint) = items.iter().find_map(|item| match item {
                    RolloutItem::EventMsg(EventMsg::TokenCount(event)) => event.cache_usage.clone(),
                    _ => None,
                })
            {
                control.started.notify_one();
                control.release.acquire().await.expect("cache write released").forget();
                control.writes.lock().unwrap().push(checkpoint);
            }
            if matches!(self.failure, CompactCheckpointFailure::Append)
                && items
                    .iter()
                    .any(|item| matches!(item, RolloutItem::Compacted(_)))
            {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected compact checkpoint append failure".to_string(),
                });
            }
            self.inner.append_items(items).await
        })
    }

    fn persist(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.persist()
    }

    fn flush(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        assert!(!matches!(self.failure, CompactCheckpointFailure::GoalAppend(_)),
            "goal input recording must not add a flush");
        if let CompactCheckpointFailure::CellFlushSuccessPause { entered, resume } = &self.failure {
            return Box::pin(async move {
                self.inner.flush().await?;
                entered.notify_one();
                resume.notified().await;
                Ok(())
            });
        }
        if let CompactCheckpointFailure::CellFlushPause { entered, resume } = &self.failure {
            return Box::pin(async move {
                entered.notify_one();
                resume.notified().await;
                Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected cell flush ambiguity".into(),
                })
            });
        }
        if matches!(self.failure, CompactCheckpointFailure::Flush)
            || self.cache_control.as_ref().is_some_and(|control| {
                control.fail_flush.load(std::sync::atomic::Ordering::SeqCst)
            })
        {
            return Box::pin(async {
                Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected compact checkpoint flush failure".to_string(),
                })
            });
        }
        self.inner.flush()
    }

    fn shutdown(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.shutdown()
    }

    fn discard(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.discard()
    }

    fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThreadHistory>> {
        self.inner.load_history(include_archived)
    }

    fn read_thread(
        &self,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThread>> {
        self.inner.read_thread(include_archived, include_history)
    }

    fn update_memory_mode(
        &self,
        mode: ThreadMemoryMode,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.update_memory_mode(mode, include_archived)
    }

    fn update_metadata(
        &self,
        patch: thread_store_api::ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThread>> {
        self.inner.update_metadata(patch, include_archived)
    }

    fn set_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::ThreadTitleUpdate>> {
        self.inner.set_title_if_absent(title, include_archived)
    }

    fn local_rollout_path(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<PathBuf>>> {
        self.inner.local_rollout_path()
    }
}

#[tokio::test]
async fn turn_context_item_omits_legacy_equivalent_file_system_sandbox_policy() {
    let (_session, turn_context) = make_session_and_context().await;

    let item = turn_context.to_turn_context_item();

    assert_eq!(item.file_system_sandbox_policy, None);
    assert_eq!(
        item.permission_profile,
        Some(turn_context.permission_profile())
    );
}

#[tokio::test]
async fn turn_context_item_stores_split_file_system_sandbox_policy_when_different() {
    let (_session, mut turn_context) = make_session_and_context().await;
    let file_system_sandbox_policy = file_system_policy_with_unreadable_glob(&turn_context);
    turn_context.permission_profile = PermissionProfile::from_runtime_permissions_with_enforcement(
        turn_context.permission_profile.enforcement(),
        &file_system_sandbox_policy,
        turn_context.network_sandbox_policy(),
    );

    let item = turn_context.to_turn_context_item();

    assert_eq!(
        item.file_system_sandbox_policy,
        Some(file_system_sandbox_policy)
    );
    assert_eq!(
        item.permission_profile,
        Some(turn_context.permission_profile())
    );
}

#[tokio::test]
async fn record_context_updates_and_set_reference_context_item_missing_baseline_is_diagnostic_only()
{
    let instruction_dir = tempfile::tempdir().expect("instruction tempdir");
    let instruction_path = instruction_dir.path().join("AGENTS.md");
    std::fs::write(&instruction_path, "diagnostic fallback instructions")
        .expect("write instructions");
    let absolute_instruction_path =
        AbsolutePathBuf::try_from(instruction_path.clone()).expect("absolute instruction path");
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |config| {
            config.instruction_files = vec![absolute_instruction_path];
        },
    )
    .await;

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    let history = session.clone_history().await;
    let text = response_input_text(history.raw_items());
    assert!(
        !text.contains("diagnostic fallback instructions"),
        "ordinary diagnostic recovery must not append current init snapshot sections: {text}"
    );

    let current_context = session.reference_context_item().await;
    let expected_context = session.reference_context_item_for_turn(&turn_context).await;
    assert_eq!(
        serde_json::to_value(current_context).expect("serialize current context item"),
        serde_json::to_value(Some(expected_context)).expect("serialize expected context item")
    );

    std::fs::write(&instruction_path, "diagnostic follow-up instructions")
        .expect("write updated instructions");
    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;

    let history = session.clone_history().await;
    let text = response_input_text(history.raw_items());
    assert!(text.contains("diagnostic follow-up instructions"), "{text}");
    assert!(!text.contains("diagnostic fallback instructions"), "{text}");
}

#[tokio::test]
async fn record_context_updates_emits_injected_context_with_agent_file_instructions() {
    let agent_file_instructions = "Agent type file body: always inspect the active task.";
    let (session, mut turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |_config| {},
    )
    .await;
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: Some("project_pm".to_string()), agent_role: Some("project-pm".to_string()) });
    {
        let mut state = session.state.lock().await;
        state.session_configuration.session_source = session_source.clone();
        // Legacy durable role facts still render when no role file exists.
        state.session_configuration.agent_role_description =
            Some("Project PM role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some(agent_file_instructions.to_string());
        state.session_configuration.developer_instructions =
            Some(agent_file_instructions.to_string());
    }
    Arc::get_mut(&mut turn_context)
        .expect("turn context should not be shared")
        .session_source = session_source;

    session
        .record_initial_context_and_set_reference_context_item(turn_context.as_ref())
        .await;

    let mut injected_context = None;
    for _ in 0..10 {
        let event = tokio::time::timeout(StdDuration::from_secs(1), rx.recv())
            .await
            .expect("timeout waiting for injected context event")
            .expect("event");
        if let EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::InjectedContext(item),
            ..
        }) = event.msg
        {
            injected_context = Some(item);
            break;
        }
    }
    let injected_context = injected_context.expect("expected injected context display item");

    assert_eq!(injected_context.title, "Initialization Context");
    assert!(
        injected_context
            .sections
            .iter()
            .any(|section| section.label == "Instruction"
                && section.text == agent_file_instructions
                && section.kind == "agentRole"
                && matches!(
                    section.structured,
                    Some(protocol::protocol::InitContextStructured::AgentRole(
                        protocol::protocol::InitContextAgentRoleFact {
                            name: Some(ref name),
                            description: Some(ref description),
                            role_file_path: None,
                        }
                    )) if name == "project-pm" && description == "Project PM role."
                )),
        "expected injected context to expose the durable agent role as a visible Instruction section, got {injected_context:?}"
    );
    assert!(
        !injected_context
            .sections
            .iter()
            .any(|section| section.kind == "agents"),
        "init context must not emit an available-agents section, got {injected_context:?}"
    );

    let reference_context_item = session
        .reference_context_item()
        .await
        .expect("expected reference context item");
    assert!(
        reference_context_item
            .developer_instructions
            .as_deref()
            .is_none_or(|text| !text.contains(agent_file_instructions)),
        "agent role is not duplicated into developer instructions, got {:?}",
        reference_context_item.developer_instructions
    );
}

/// A thread with legacy durable role metadata and no `role.md` must still
/// produce an Instruction section and survive compaction.
#[tokio::test]
async fn legacy_durable_role_without_role_file_exposes_agent_role() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.agent_role_description =
            Some("Durable description from legacy metadata.".to_string());
        state.session_configuration.agent_role_instructions = Some("Durable role body.".to_string());
    }

    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let assembled = session
        .build_initial_context_with_overrides(&turn_context, None, None)
        .await;
    let injected_context = assembled.display_item;
    let agent_role = injected_context
        .sections
        .iter()
        .find(|section| section.kind == "agentRole")
        .expect("expected an agentRole section for a durable-only role");
    assert_eq!(agent_role.label, "Instruction");
    assert!(
        agent_role
            .text
            .contains("Durable role body."),
        "expected the durable role body in the display section, got {agent_role:?}"
    );
    assert_eq!(
        agent_role.structured,
        Some(protocol::protocol::InitContextStructured::AgentRole(
            protocol::protocol::InitContextAgentRoleFact {
                name: None,
                description: Some("Durable description from legacy metadata.".to_string()),
                role_file_path: None,
            }
        ))
    );
    assert!(
        !injected_context
            .sections
            .iter()
            .any(|section| section.kind == "agents"),
        "init context must not emit an available-agents section, got {injected_context:?}"
    );
    assert!(
        !session
            .base_instructions_for_turn()
            .await
            .contains("Durable role body."),
        "legacy durable role must not change the current base before compaction"
    );

    // Compact re-reads the same durable fallback facts when role.md is absent.
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("fresh compact initial context");
    let compact_role = fresh
        .initialization_display_item
        .sections
        .iter()
        .find(|section| section.kind == "agentRole")
        .expect("expected an agentRole section after compact");
    assert!(
        compact_role.text.contains("Durable role body."),
        "compact must use durable fallback role facts, got {compact_role:?}"
    );
}

/// Plain developer instructions that do not match any durable agent role stay
/// classified as `other`, not as an Instruction.
#[tokio::test]
async fn init_context_keeps_plain_developer_instructions_as_other() {
    let developer_policy = "Plain developer policy that is not an agent role.";
    let (session, mut turn_context, rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |_config| {},
    )
    .await;
    Arc::get_mut(&mut turn_context)
        .expect("turn context should not be shared")
        .developer_instructions = Some(developer_policy.to_string());

    session
        .record_initial_context_and_set_reference_context_item(turn_context.as_ref())
        .await;

    let mut injected_context = None;
    for _ in 0..10 {
        let event = tokio::time::timeout(StdDuration::from_secs(1), rx.recv())
            .await
            .expect("timeout waiting for injected context event")
            .expect("event");
        if let EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::InjectedContext(item),
            ..
        }) = event.msg
        {
            injected_context = Some(item);
            break;
        }
    }
    let injected_context = injected_context.expect("expected injected context display item");
    assert!(
        injected_context
            .sections
            .iter()
            .any(|section| section.kind == "other" && section.text == developer_policy),
        "expected plain developer instructions as an `other` section, got {injected_context:?}"
    );
    assert!(
        !injected_context
            .sections
            .iter()
            .any(|section| section.kind == "agentRole"),
        "plain developer instructions must not be labeled as an agent role, got {injected_context:?}"
    );
}

#[tokio::test]
async fn compact_initial_context_keeps_agent_file_instructions_display_only() {
    let agent_file_instructions = "Compact agent type body: keep role instructions visible.";
    let (session, mut turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |_config| {},
    )
    .await;
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: Some("compact_role".to_string()), agent_role: Some("compact-role".to_string()) });
    {
        let mut state = session.state.lock().await;
        state.session_configuration.session_source = session_source.clone();
        state.session_configuration.agent_role_description = Some("Compact role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some(agent_file_instructions.to_string());
        state.session_configuration.developer_instructions =
            Some(agent_file_instructions.to_string());
    }
    Arc::get_mut(&mut turn_context)
        .expect("turn context should not be shared")
        .session_source = session_source;

    // Agent-role text travels in the top-level `instructions` field, not as a
    // model-visible developer message. The compact initial context must
    // therefore keep the role body out of model-visible items while still
    // showing it to the user via the durable display item.
    let fresh = session
        .build_fresh_compact_initial_context(turn_context.as_ref())
        .await
        .expect("fresh compact initial context");
    let fresh_items_text = fresh
        .response_items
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
        !fresh_items_text.contains(agent_file_instructions),
        "compact initial context must not expose agent role body to the model, got {fresh_items_text:?}"
    );
    assert!(
        !fresh_items_text.contains("# Agent Role: Compact role."),
        "compact initial context must not expose an agent role heading to the model, got {fresh_items_text:?}"
    );
    assert!(
        fresh.initialization_display_item.sections.iter().any(|section| {
            section.label == "Instruction"
                && section.text.contains(agent_file_instructions)
        }),
        "expected the compact display item to keep the agent role section, got {:?}",
        fresh.initialization_display_item
    );
}

#[tokio::test]
async fn role_file_survives_compact_and_resume_metadata() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let description = "Owns the role file after compaction.";
    let instructions = "Role file body that must survive compaction and resume.";
    let role_path = crate::role_file::write_role_file(
        &rollout_path,
        Some(description),
        instructions,
    )
    .await
    .expect("write role file");
    let role_path_text = role_path.display().to_string();

    let snapshot = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("fresh compact initial context");
    assert!(
        snapshot.initialization_display_item.sections.iter().any(|section| {
            let maintenance = section
                .text
                .split_once("## Maintaining This Role")
                .map(|(_, maintenance)| maintenance);
            section.label == "Instruction"
                && section.text.starts_with(instructions)
                && section.text.contains(&role_path_text)
                && maintenance.is_some_and(|maintenance| {
                    // The maintenance section embeds the random tempdir path in
                    // its `Role file: <path>` line, so only the deterministic
                    // guidance paragraph below that line may be checked for
                    // forbidden words.
                    maintenance
                        .split_once("Role file: ")
                        .and_then(|(_, rest)| rest.split_once("\n\n"))
                        .is_some_and(|(_, guidance)| {
                            guidance
                                .starts_with("Keep this file focused on durable standing guidance.")
                                && !guidance.contains("read")
                                && !guidance.contains("rg")
                                && !guidance.contains("apply_patch")
                                && !guidance.contains("pending")
                                && !guidance.contains("next compact")
                                && !guidance.contains("compact")
                        })
                })
                && matches!(
                    section.structured,
                    Some(protocol::protocol::InitContextStructured::AgentRole(
                        protocol::protocol::InitContextAgentRoleFact {
                            description: Some(ref role_description),
                            role_file_path: Some(ref role_file_path),
                            ..
                        }
                    )) if role_description == description && role_file_path == &role_path_text
                )
        }),
        "compact display item must keep the role file, got {:?}",
        snapshot.initialization_display_item
    );
    let base_instructions = session.base_instructions_for_turn().await;
    assert!(
        !base_instructions.contains(instructions),
        "pending role must not apply before a successful compact, got {base_instructions:?}"
    );
    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact succeeds");
    let compacted_base = session.base_instructions_for_turn().await;
    assert_eq!(compacted_base, instructions);

    // A cold resume reads role.md even when stale durable metadata is supplied.
    session
        .apply_persisted_resume_metadata(
            (*turn_context.config).clone(),
            turn_context.config.cwd.clone(),
            None,
            Some("Stale durable description.".to_string()),
            Some("Stale durable instructions.".to_string()),
            Some(instructions.to_string()),
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");
    let (stored_description, stored_instructions) = {
        let state = session.state.lock().await;
        state.session_configuration.durable_agent_role()
    };
    assert_eq!(stored_description.as_deref(), Some(description));
    assert_eq!(stored_instructions.as_deref(), Some(instructions));
}

#[tokio::test]
async fn compact_falls_back_to_durable_role_when_role_file_is_empty() {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let (mut session, _turn_context, _rx) = make_session_and_context_with_auth_config_home_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        codex_home.path(),
        None,
        |config| {
            config
                .features
                .enable(Feature::Goals)
                .expect("state db should be enableable in tests");
        },
    )
    .await;
    let mut session = Arc::into_inner(session).expect("session should be uniquely owned");
    let rollout_path = attach_thread_persistence(&mut session).await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.agent_role_description = Some("Legacy role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some("Legacy role instructions.".to_string());
    }
    crate::role_file::write_role_file(
        &rollout_path,
        Some("Temporary role."),
        "Temporary role instructions.",
    )
    .await
    .expect("write role file");
    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact role".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact with role succeeds");
    assert_eq!(
        session.base_instructions_for_turn().await,
        "Temporary role instructions."
    );

    crate::role_file::write_role_file(&rollout_path, None, "")
        .await
        .expect("clear role file");
    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact without role".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact without role succeeds");
    assert_eq!(
        session.base_instructions_for_turn().await,
        "Temporary role instructions."
    );
    let stored = session
        .services
        .thread_store
        .read_thread(thread_store_api::ReadThreadParams {
            thread_id: session.conversation_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read compacted thread");
    assert_eq!(
        stored.agent_role_description.as_deref(),
        Some("Temporary role.")
    );
    assert_eq!(
        stored.agent_role_instructions.as_deref(),
        Some("Temporary role instructions.")
    );
    let role_path = crate::role_file::role_file_path_for_rollout(&rollout_path);
    let sibling_role_path = rollout_path
        .parent()
        .expect("rollout container")
        .parent()
        .expect("sessions root")
        .join("rollout-sibling")
        .join("role.md");
    let state = session.state.lock().await;
    assert_eq!(
        state.session_configuration.agent_role_file_path.as_deref(),
        Some(role_path.as_path()),
        "an existing role.md must stay attached to the session across compaction even when its role falls back to durable metadata"
    );
    let file_system = state.session_configuration.permission_profile().file_system_sandbox_policy();
    let cwd = state.session_configuration.cwd.as_path();
    assert!(
        file_system.can_write_path_with_cwd(role_path.as_path(), cwd),
        "a legacy durable role thread must keep role.md writable after compaction"
    );
    assert!(
        !file_system.can_write_path_with_cwd(sibling_role_path.as_path(), cwd),
        "the retained role.md write access must not leak to sibling threads"
    );
}

#[tokio::test]
async fn fresh_compact_initial_context_uses_loaded_root_agent_role_metadata() {
    let agent_file_instructions =
        "Loaded root role body: keep current agent role visible after compact.";
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |_config| {},
    )
    .await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_path: Some("/root".parse().expect("agent path")),
                agent_role: Some("loaded-root-role".to_string()),
                agent_role_description: Some("Loaded root role.".to_string()),
                agent_role_instructions: Some(agent_file_instructions.to_string()),
                ..Default::default()
            });
        state.session_configuration.agent_role_description = Some("Loaded root role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some(agent_file_instructions.to_string());
        state.session_configuration.developer_instructions =
            Some(agent_file_instructions.to_string());
    }

    let snapshot = session
        .build_fresh_compact_initial_context(turn_context.as_ref())
        .await
        .expect("fresh compact initial context");
    let injected_context = snapshot.initialization_display_item.clone();

    assert_eq!(
        injected_context.kind,
        Some(protocol::items::InjectedContextKind::Initialization)
    );
    assert_eq!(
        injected_context.injection_reason.as_deref(),
        Some("compaction")
    );
    assert!(
        injected_context
            .sections
            .iter()
            .all(|section| section.placement.as_deref() == Some("initialContext"))
    );

    assert!(
        injected_context
            .sections
            .iter()
            .any(|section| section.label == "Instruction"
                && section.text.contains(agent_file_instructions)),
        "expected compact initial context to use the durable root agent role, got {injected_context:?}"
    );
    let persisted_snapshot = snapshot
        .reference_context_item
        .init_context_snapshot
        .as_ref()
        .expect("assembled snapshot");
    assert_eq!(
        persisted_snapshot
            .prepared_display_item
            .as_ref()
            .map(|item| item.id.as_str()),
        Some(injected_context.id.as_str()),
        "one assembly must own the stable display identity"
    );
    let assembly = persisted_snapshot
        .assembly
        .as_ref()
        .expect("typed assembly sidecar");
    assert_eq!(assembly.id, injected_context.id);
    assert_eq!(
        assembly.injection_reason,
        injected_context.injection_reason
    );
    // The prepared display item owns the sections; the envelope keeps identity
    // only so the same payload is not persisted twice.
    assert!(
        assembly.sections.is_empty(),
        "typed sidecar must not duplicate the display section payload"
    );
    assert!(
        snapshot
            .reference_context_item
            .developer_instructions
            .as_deref()
            .is_none_or(|text| !text.contains(agent_file_instructions)),
        "agent role should not be duplicated into reference developer instructions, got {:?}",
        snapshot.reference_context_item.developer_instructions
    );
}

#[tokio::test]
async fn fresh_compact_initial_context_uses_one_refreshed_instruction_snapshot() {
    let instruction_dir = tempfile::tempdir().expect("instruction tempdir");
    let instruction_path = instruction_dir.path().join("project-instructions.md");
    std::fs::write(&instruction_path, "startup instruction").expect("write startup instruction");
    let absolute_instruction_path =
        AbsolutePathBuf::try_from(instruction_path.clone()).expect("absolute instruction path");
    let (session, mut turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |config| {
            config.instruction_files = vec![absolute_instruction_path];
        },
    )
    .await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.user_instructions =
            UserInstructionsAssembly::restored(Some("startup instruction".to_string()), None);
    }
    Arc::get_mut(&mut turn_context)
        .expect("turn context should not be shared")
        .user_instructions = Some("startup instruction".to_string());
    std::fs::write(&instruction_path, "fresh compact instruction")
        .expect("write refreshed instruction");

    let snapshot = session
        .build_fresh_compact_initial_context(turn_context.as_ref())
        .await
        .expect("fresh compact initial context");

    assert_eq!(
        snapshot.user_instructions.as_deref(),
        Some("fresh compact instruction")
    );
    assert_eq!(
        snapshot.reference_context_item.user_instructions.as_deref(),
        Some("fresh compact instruction")
    );
    let initial_context_text = snapshot
        .response_items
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
    assert!(initial_context_text.contains("fresh compact instruction"));
    assert!(!initial_context_text.contains("startup instruction"));
}

#[tokio::test]
async fn fresh_compact_initial_context_reloads_project_instruction_files_for_current_cwd() {
    let temp = tempfile::tempdir().expect("tempdir");
    let codex_home = temp.path().join("home");
    let project_root = temp.path().join("project");
    let project_morpheus = project_root.join(".morpheus");
    let project_instructions = project_morpheus.join("instructions");
    let home_instructions = codex_home.join("instructions");
    let runtime_instruction = temp.path().join("runtime-instruction.md");
    std::fs::create_dir_all(&project_instructions).expect("create project instructions");
    std::fs::create_dir_all(&home_instructions).expect("create home instructions");
    std::fs::write(project_root.join(".git"), "gitdir: here").expect("write git marker");
    std::fs::write(
        project_morpheus.join(CONFIG_TOML_FILE),
        r#"
instruction_files = [
  "instructions/user-preferences.md",
  "instructions/project-understanding.md",
]
"#,
    )
    .expect("write project config");
    std::fs::write(
        project_instructions.join("user-preferences.md"),
        "# User Preferences\n\nProject compact preference body.",
    )
    .expect("write user preferences");
    std::fs::write(
        project_instructions.join("project-understanding.md"),
        "# Project Understanding\n\nProject compact understanding body.",
    )
    .expect("write project understanding");
    std::fs::write(
        home_instructions.join("morpheus-source-workspace.md"),
        "# Home Source Workspace\n\nHome compact instruction body.",
    )
    .expect("write home instruction");
    std::fs::write(
        &runtime_instruction,
        "# Runtime Instruction\n\nRuntime compact instruction body.",
    )
    .expect("write runtime instruction");
    write_project_trust_config(&codex_home, &[(&project_root, TrustLevel::Trusted)])
        .await
        .expect("write trust config");

    let project_root = project_root.abs();
    let runtime_instruction = runtime_instruction.abs();
    let (session, turn_context, _rx) = make_session_and_context_with_auth_config_home_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        codex_home.as_path(),
        None,
        |config| {
            config.cwd = project_root.clone();
            config.workspace_roots = vec![project_root.clone()];
            config.instruction_files = vec![runtime_instruction.clone()];
        },
    )
    .await;

    let snapshot = session
        .build_fresh_compact_initial_context(turn_context.as_ref())
        .await
        .expect("fresh compact initial context");

    let initial_context_text = response_input_text(&snapshot.response_items);
    assert!(
        initial_context_text.contains("# Instructions for "),
        "{initial_context_text}"
    );
    assert!(
        initial_context_text.contains("Home compact instruction body."),
        "{initial_context_text}"
    );
    assert!(
        initial_context_text.contains("Runtime compact instruction body."),
        "{initial_context_text}"
    );
    assert!(
        initial_context_text.contains("# User Preferences")
            && initial_context_text.contains("Project compact preference body."),
        "{initial_context_text}"
    );
    assert!(
        initial_context_text.contains("# Project Understanding")
            && initial_context_text.contains("Project compact understanding body."),
        "{initial_context_text}"
    );
    let user_instructions = snapshot
        .user_instructions
        .as_deref()
        .expect("expected compact user instructions");
    assert!(user_instructions.contains("Project compact preference body."));
    assert!(user_instructions.contains("Project compact understanding body."));

    let TurnItem::InjectedContext(injected_context) =
        turn_items::injected_context_item_from_response_items(&snapshot.response_items)
            .expect("expected injected context")
    else {
        panic!("expected injected context display item");
    };
    let injected_context_text = injected_context
        .sections
        .iter()
        .map(|section| section.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(injected_context_text.contains("Project compact preference body."));
    assert!(injected_context_text.contains("Project compact understanding body."));
    let baseline_snapshot = snapshot
        .reference_context_item
        .init_context_snapshot
        .as_ref()
        .expect("expected compact reference baseline snapshot");
    let baseline_user_text = baseline_snapshot.contextual_user_sections.join("\n");
    assert!(baseline_user_text.contains("Project compact preference body."));
    assert!(baseline_user_text.contains("Project compact understanding body."));

    let replacement_history = snapshot.response_items.clone();
    let TurnItem::InjectedContext(replacement_injected_context) =
        turn_items::injected_context_item_from_response_items(&replacement_history)
            .expect("expected replacement history injected context")
    else {
        panic!("expected replacement history injected context");
    };
    assert!(
        replacement_injected_context
            .sections
            .iter()
            .any(|section| section.text.contains("Project compact understanding body."))
    );

    let compacted_summary = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "compacted summary".to_string(),
        }],
        phase: None,
    };
    let mut post_compact_history = vec![compacted_summary.clone()];
    post_compact_history.extend(snapshot.response_items.clone());
    session
        .replace_compacted_history(
            post_compact_history,
            replacement_history.clone(),
            Some(snapshot.reference_context_item),
            CompactedItem {
                message: "compacted summary".to_string(),
                replacement_history: Some(replacement_history),
                visible_replacement_history_len: None,
            },
            snapshot.user_instructions,
        )
        .await
        .expect("install compacted history");

    let installed_history = session.clone_history().await;
    let installed_text = response_input_text(installed_history.raw_items());
    assert!(installed_text.contains("Project compact preference body."));
    assert!(installed_text.contains("Project compact understanding body."));
}

#[tokio::test]
async fn project_config_reload_replaces_removed_or_disabled_files_and_keeps_runtime_files() {
    let temp = tempfile::tempdir().expect("tempdir");
    let codex_home = temp.path().join("home");
    let project_root = temp.path().join("project");
    let project_config_dir = project_root.join(".morpheus");
    let project_instruction_path = temp.path().join("outside-project.md");
    let runtime_instruction_path = temp.path().join("runtime.md");
    let stale_fallback_path = project_root.join("PROJECT.md");
    std::fs::create_dir_all(&project_config_dir).expect("project config dir");
    std::fs::create_dir_all(&codex_home).expect("codex home");
    std::fs::write(project_root.join(".git"), "gitdir: here").expect("git marker");
    std::fs::write(&project_instruction_path, "project").expect("project instruction");
    std::fs::write(&runtime_instruction_path, "runtime").expect("runtime instruction");
    std::fs::write(&stale_fallback_path, "stale fallback").expect("fallback instruction");
    std::fs::write(
        project_config_dir.join(CONFIG_TOML_FILE),
        format!(
            "instruction_files = [\"{}\"]\nproject_doc_max_bytes = 0\nproject_doc_fallback_filenames = [\"PROJECT.md\"]\n",
            project_instruction_path.display()
        ),
    )
    .expect("project config");
    write_project_trust_config(&codex_home, &[(&project_root, TrustLevel::Trusted)])
        .await
        .expect("trusted project");

    let mut config = ConfigBuilder::default()
        .codex_home(codex_home.clone())
        .fallback_cwd(Some(project_root.clone()))
        .build()
        .await
        .expect("config");
    let project_instruction = project_instruction_path.abs();
    let runtime_instruction = runtime_instruction_path.abs();
    assert_eq!(config.instruction_files, vec![project_instruction.clone()]);
    config.instruction_files.push(runtime_instruction.clone());
    config.startup_warnings = vec!["stale project warning".to_string()];
    config.config_layer_stack = config
        .config_layer_stack
        .clone()
        .with_startup_warnings(vec!["stale project warning".to_string()]);

    std::fs::write(project_config_dir.join(CONFIG_TOML_FILE), "").expect("remove project source");
    let reloaded = Session::reload_project_config_for_cwd(&config)
        .await
        .expect("reload after removal");
    assert_eq!(
        reloaded.instruction_files,
        vec![runtime_instruction.clone()]
    );
    assert!(reloaded.project_doc_max_bytes > 0);
    assert!(reloaded.project_doc_fallback_filenames.is_empty());
    assert!(
        !reloaded
            .startup_warnings
            .iter()
            .any(|warning| warning == "stale project warning")
    );
    assert!(
        !reloaded
            .config_layer_stack
            .startup_warnings()
            .unwrap_or_default()
            .iter()
            .any(|warning| warning == "stale project warning")
    );
    let sources = AgentsMdManager::new(&reloaded)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert!(!sources.contains(&stale_fallback_path.abs()));

    std::fs::write(
        project_config_dir.join(CONFIG_TOML_FILE),
        format!(
            "instruction_files = [\"{}\"]\n",
            project_instruction.display()
        ),
    )
    .expect("restore project config");
    write_project_trust_config(&codex_home, &[(&project_root, TrustLevel::Untrusted)])
        .await
        .expect("disable project");
    let reloaded = Session::reload_project_config_for_cwd(&config)
        .await
        .expect("reload disabled project");
    assert_eq!(reloaded.instruction_files, vec![runtime_instruction]);
    let sources = AgentsMdManager::new(&reloaded)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert!(!sources.contains(&project_instruction));
    assert!(reloaded.project_doc_max_bytes > 0);
    assert!(reloaded.project_doc_fallback_filenames.is_empty());
}

#[tokio::test]
async fn project_config_reload_preserves_session_layer_instruction_files() {
    let temp = tempfile::tempdir().expect("tempdir");
    let codex_home = temp.path().join("home");
    let project_root = temp.path().join("project");
    let project_config_dir = project_root.join(".morpheus");
    let role_instruction_path = temp.path().join("role.md");
    std::fs::create_dir_all(&project_config_dir).expect("project config dir");
    std::fs::create_dir_all(&codex_home).expect("codex home");
    std::fs::write(project_root.join(".git"), "gitdir: here").expect("git marker");
    std::fs::write(project_config_dir.join(CONFIG_TOML_FILE), "").expect("project config");
    std::fs::write(&role_instruction_path, "role instruction").expect("role instruction");
    write_project_trust_config(&codex_home, &[(&project_root, TrustLevel::Trusted)])
        .await
        .expect("trusted project");

    let mut config = ConfigBuilder::default()
        .codex_home(codex_home)
        .fallback_cwd(Some(project_root))
        .build()
        .await
        .expect("config");
    let role_instruction = role_instruction_path.abs();
    let mut layers = config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    layers.push(config_service::ConfigLayerEntry::new(
        config_types::ConfigLayerSource::SessionFlags,
        toml::Value::try_from(ConfigToml {
            instruction_files: Some(vec![role_instruction.clone()]),
            ..Default::default()
        })
        .expect("session layer config"),
    ));
    config.config_layer_stack = ConfigLayerStack::new(
        layers,
        config.config_layer_stack.requirements().clone(),
        config.config_layer_stack.requirements_toml().clone(),
    )
    .expect("config layer stack");
    config.instruction_files = vec![role_instruction.clone()];

    let reloaded = Session::reload_project_config_for_cwd(&config)
        .await
        .expect("reload project config");

    assert_eq!(reloaded.instruction_files, vec![role_instruction.clone()]);
    assert_eq!(
        AgentsMdManager::new(&reloaded)
            .instruction_sources(LOCAL_FS.as_ref())
            .await,
        vec![role_instruction]
    );
}

#[tokio::test]
async fn fresh_compact_initial_context_excludes_display_only_tools_snapshot() {
    let (session, turn_context) = make_session_and_context().await;
    let session = Arc::new(session);
    session
        .self_weak
        .set(Arc::downgrade(&session))
        .expect("set session self reference");
    let initial_turn_context = Box::pin(session.new_default_turn()).await.expect("default turn context");
    let expected_tools_json = serde_json::to_string_pretty(
        &session
            .initial_tool_specs(&initial_turn_context)
            .await
            .expect("initial tool assembly should succeed"),
    )
    .expect("serialize expected tool specs");

    let snapshot = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("fresh compact initial context");
    let initial_context_text = snapshot
        .response_items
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
        !initial_context_text.contains(&expected_tools_json),
        "compact replacement context must not contain the display-only Tools JSON"
    );
    assert!(
        serde_json::to_value(&snapshot.reference_context_item)
            .expect("serialize reference context")
            .to_string()
            .find("tools_section")
            .is_none()
    );
}

#[test]
fn empty_initial_tool_surface_is_displayed_as_complete_empty_json() {
    let TurnItem::InjectedContext(item) =
        crate::session::events_history::initial_tools_display_item(&[])
            .expect("serialize empty tool surface")
    else {
        panic!("expected injected context item");
    };
    assert_eq!(
        item.kind,
        Some(protocol::items::InjectedContextKind::InitializationTools)
    );
    assert_eq!(item.title, "Initialization Tools");
    assert_eq!(item.sections.len(), 1);
    assert_eq!(item.sections[0].label, "Tools");
    assert_eq!(item.sections[0].text, "[]");
}

#[test]
fn empty_compaction_tool_surface_is_typed_as_compact_time_capture() {
    let TurnItem::InjectedContext(item) =
        crate::session::events_history::compaction_tools_display_item(&[])
            .expect("serialize empty tool surface")
    else {
        panic!("expected injected context item");
    };
    assert_eq!(
        item.kind,
        Some(protocol::items::InjectedContextKind::CompactionTools)
    );
    assert_eq!(item.title, "Compact-time Tools");
    assert!(item.preview.contains("captured at Compact time"));
    assert_eq!(item.sections.len(), 1);
    assert_eq!(item.sections[0].label, "Tools");
    assert_eq!(item.sections[0].text, "[]");
}

#[tokio::test]
async fn compaction_tool_capture_is_presence_based_and_write_once() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;

    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;
    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;

    let snapshot = session.live_display_snapshot().await;
    let captures = snapshot
        .items
        .iter()
        .filter_map(|item| {
            let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item.as_ref() else {
                return None;
            };
            let TurnItem::InjectedContext(item) = &event.item else {
                return None;
            };
            (item.kind == Some(protocol::items::InjectedContextKind::CompactionTools))
                .then_some(item)
        })
        .collect::<Vec<_>>();
    assert_eq!(captures.len(), 1);
    assert_eq!(captures[0].sections[0].text, "[]");
}

fn typed_tools_items<T: std::borrow::Borrow<RolloutItem>>(
    items: &[T],
) -> Vec<&protocol::items::InjectedContextItem> {
    items
        .iter()
        .filter_map(|item| {
            let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item.borrow() else {
                return None;
            };
            let TurnItem::InjectedContext(item) = &event.item else {
                return None;
            };
            matches!(
                item.kind,
                Some(
                    protocol::items::InjectedContextKind::InitializationTools
                        | protocol::items::InjectedContextKind::CompactionTools
                )
            )
            .then_some(item)
        })
        .collect()
}

async fn install_test_compact(session: &Session, turn_context: &TurnContext, summary: &str) {
    let compacted_history = vec![ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: summary.to_string(),
        }],
        phase: None,
    }];
    session
        .replace_compacted_history(
            compacted_history.clone(),
            Vec::new(),
            Some(turn_context.to_turn_context_item()),
            CompactedItem {
                message: summary.to_string(),
                replacement_history: Some(compacted_history),
                visible_replacement_history_len: None,
            },
            None,
        )
        .await
        .expect("install compact checkpoint");
}

async fn current_segment_items(session: &Session) -> Vec<RolloutItem> {
    let rollout_path = session
        .current_rollout_path()
        .await
        .expect("load rollout path")
        .expect("thread should have rollout path");
    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("load current compact segment")
    else {
        panic!("expected resumed rollout history");
    };
    resumed.history
}

async fn current_segment_raw_items(session: &Session) -> Vec<RolloutItem> {
    let rollout_path = session
        .current_rollout_path()
        .await
        .expect("load rollout path")
        .expect("thread should have rollout path");
    RolloutRecorder::load_rollout_items(&rollout_path)
        .await
        .expect("load raw current compact segment")
        .0
}

#[tokio::test]
async fn compact_checkpoint_preserves_large_payload_and_post_item_order() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let large_summary = "x".repeat(1024 * 1024);
    let replacement_history = vec![
        ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: large_summary.clone(),
            }],
            phase: None,
        },
        user_message("replacement user"),
    ];
    let post_compact_response_items = vec![
        assistant_message("first post compact assistant"),
        assistant_message("second post compact assistant"),
    ];
    let compacted_item = CompactedItem {
        message: large_summary,
        replacement_history: Some(replacement_history.clone()),
        visible_replacement_history_len: Some(1),
    };
    let turn_context_item = turn_context.to_turn_context_item();
    let expected_display_prefix = vec![
        RolloutItem::Compacted(compacted_item.clone()),
        RolloutItem::ResponseItem(post_compact_response_items[0].clone()),
        RolloutItem::ResponseItem(post_compact_response_items[1].clone()),
        RolloutItem::TurnContext(turn_context_item.clone()),
    ];
    let expected_persisted_prefix = vec![
        RolloutItem::Compacted(compacted_item.clone()),
        RolloutItem::ResponseItem(replacement_history[0].clone()),
        RolloutItem::ResponseItem(post_compact_response_items[0].clone()),
        RolloutItem::ResponseItem(post_compact_response_items[1].clone()),
        RolloutItem::TurnContext(turn_context_item.clone()),
    ];

    session
        .replace_compacted_history(
            replacement_history.clone(),
            post_compact_response_items,
            Some(turn_context_item),
            compacted_item,
            None,
        )
        .await
        .expect("install large compact checkpoint");

    let persisted_items = current_segment_raw_items(session.as_ref()).await;
    let checkpoint_start = persisted_items
        .len()
        .checked_sub(expected_persisted_prefix.len() + 2)
        .expect("persisted segment should contain the compact checkpoint");
    let persisted_checkpoint = &persisted_items[checkpoint_start..];
    assert_eq!(
        serde_json::to_value(&persisted_checkpoint[..expected_persisted_prefix.len()])
            .expect("serialize persisted compact checkpoint prefix"),
        serde_json::to_value(&expected_persisted_prefix)
            .expect("serialize expected compact checkpoint prefix")
    );
    let RolloutItem::EventMsg(EventMsg::ItemCompleted(boundary_event)) =
        &persisted_checkpoint[expected_persisted_prefix.len()]
    else {
        panic!("compact checkpoint must retain its context fact before the cache reset");
    };
    let TurnItem::InjectedContext(boundary) = &boundary_event.item else {
        panic!("compact checkpoint context fact must be injected context");
    };
    assert_eq!(boundary_event.thread_id, session.conversation_id);
    assert_eq!(boundary_event.turn_id, "legacy-compaction");
    assert!(boundary_event.completed_at_ms > 0);
    assert!(!boundary.id.is_empty());
    assert_eq!(
        boundary.kind,
        Some(protocol::items::InjectedContextKind::CompactionBoundary)
    );
    assert_eq!(boundary.injection_reason.as_deref(), Some("compaction"));
    assert_eq!(boundary.title, "Compaction Boundary");
    assert!(boundary.preview.is_empty());
    assert!(boundary.sections.is_empty());
    let RolloutItem::EventMsg(EventMsg::TokenCount(reset)) = persisted_checkpoint.last().unwrap() else {
        panic!("compact checkpoint must end with its cache epoch reset");
    };
    let reset = reset.cache_usage.as_ref().expect("typed cache reset");
    assert_eq!(reset.snapshot.epoch_id, boundary.id);
    assert_eq!(reset.turn_id.as_deref(), Some("legacy-compaction"));
    assert!(!reset.settled);
    assert_eq!(reset.snapshot.reported_requests, "0");
    assert_eq!(reset.snapshot.ended_requests.as_deref(), Some("0"));
    assert_eq!(reset.snapshot.result, protocol::protocol::CacheUsageResult::Empty);
    let live_items = session.live_display_snapshot().await.items;
    assert_eq!(live_items.len(), expected_display_prefix.len() + 2);
    assert_eq!(
        serde_json::to_value(&live_items[..expected_display_prefix.len()])
            .expect("serialize live compact checkpoint prefix"),
        serde_json::to_value(&expected_display_prefix)
            .expect("serialize expected live compact checkpoint prefix")
    );
    assert_eq!(
        serde_json::to_value(&live_items[expected_display_prefix.len()..]).expect("serialize live compact boundary and reset"),
        serde_json::to_value(&persisted_checkpoint[expected_persisted_prefix.len()..])
            .expect("serialize persisted compact boundary and reset")
    );
    assert_eq!(
        session.clone_history().await.raw_items(),
        replacement_history
    );
}

#[tokio::test]
async fn compact_checkpoint_persists_one_initialization_fact_without_boundary() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    let ordinary_initialization_id = session
        .reference_context_item()
        .await
        .and_then(|context| context.init_context_snapshot)
        .and_then(|snapshot| snapshot.prepared_display_item)
        .map(|item| item.id)
        .expect("ordinary initialization id");
    let fresh = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("build compact context");
    let initialization = fresh.initialization_display_item;
    assert_ne!(
        ordinary_initialization_id, initialization.id,
        "each compact must create its own initialization identity"
    );
    let completed = |item| {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: session.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(item),
            completed_at_ms: 1,
        }))
    };
    let initialization_fact = completed(initialization.clone());
    let is_context = |item: &RolloutItem, id: &str, kind| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            })) if context.id == id && context.kind == Some(kind)
        )
    };

    session
        .replace_compacted_history_with_context_fact(
            Vec::new(),
            Vec::new(),
            Some(fresh.reference_context_item),
            CompactedItem {
                message: "summary".to_string(),
                replacement_history: Some(Vec::new()),
                visible_replacement_history_len: None,
            },
            initialization_fact.clone(),
            fresh.user_instructions,
        )
        .await
        .expect("persist compact initialization fact");

    let persisted = current_segment_raw_items(session.as_ref()).await;
    let initialization_index = persisted
        .iter()
        .position(|item| {
            is_context(
                item,
                &initialization.id,
                protocol::items::InjectedContextKind::Initialization,
            )
        })
        .expect("persisted initialization fact");
    let compact_index = persisted
        .iter()
        .position(|item| matches!(item, RolloutItem::Compacted(_)))
        .expect("persisted compact marker and summary");
    assert!(
        compact_index < initialization_index,
        "compact initialization must be persisted after its marker and summary"
    );
    assert_eq!(
        initialization.injection_reason.as_deref(),
        Some("compaction")
    );
    assert_eq!(
        persisted
            .iter()
            .filter(|item| matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) if context.kind
                    == Some(protocol::items::InjectedContextKind::CompactionBoundary)
            ))
            .count(),
        0
    );

    let live_items = session.live_display_snapshot().await.items;
    assert_eq!(
        live_items
            .iter()
            .filter(|item| {
                is_context(
                    item,
                    &initialization.id,
                    protocol::items::InjectedContextKind::Initialization,
                )
            })
            .count(),
        1
    );
    assert_eq!(
        live_items
            .iter()
            .filter(|item| matches!(
                item.as_ref(),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) if context.kind
                    == Some(protocol::items::InjectedContextKind::CompactionBoundary)
            ))
            .count(),
        0
    );
}

#[tokio::test]
async fn compact_without_persistence_keeps_existing_canonical_tools_once() {
    let (session, turn_context) = make_session_and_context().await;
    let mut tools =
        crate::session::events_history::compaction_tools_display_item(&[]).expect("tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "in-memory-tools-id".to_string();
    session.emit_turn_item_completed(&turn_context, tools).await;

    install_test_compact(&session, &turn_context, "in-memory compact").await;

    let live_snapshot = session.live_display_snapshot().await;
    let live_tools = typed_tools_items(&live_snapshot.items);
    assert_eq!(live_tools.len(), 1);
    assert_eq!(live_tools[0].id, "in-memory-tools-id");
    let live_turn_contexts = live_snapshot
        .items
        .iter()
        .filter_map(|item| match item.as_ref() {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(live_turn_contexts.len(), 1);
    assert_eq!(
        serde_json::to_value(live_turn_contexts[0]).expect("serialize live turn context"),
        serde_json::to_value(turn_context.to_turn_context_item())
            .expect("serialize expected turn context")
    );
    let turn_context_index = live_snapshot
        .items
        .iter()
        .position(|item| matches!(item.as_ref(), RolloutItem::TurnContext(_)))
        .expect("compact checkpoint turn context");
    let tools_index = live_snapshot
        .items
        .iter()
        .position(|item| {
            typed_tools_items(std::slice::from_ref(item))
                .first()
                .is_some_and(|item| item.id == "in-memory-tools-id")
        })
        .expect("canonical tools fact");
    assert!(
        tools_index > turn_context_index,
        "canonical tools fact must follow the compact checkpoint turn context"
    );
    assert_eq!(
        session.clone_history().await.raw_items(),
        &[assistant_message("in-memory compact")]
    );
}

async fn assert_compact_checkpoint_failure_does_not_advance_state(
    failure: CompactCheckpointFailure,
    expected_message: &str,
) {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let baseline_history = vec![user_message("baseline history")];
    let baseline_reference_context = turn_context.to_turn_context_item();
    session
        .replace_history_for_test(
            baseline_history.clone(),
            Some(baseline_reference_context.clone()),
        )
        .await;
    let baseline_base_instructions = {
        let mut state = session.state.lock().await;
        state.session_configuration.user_instructions =
            UserInstructionsAssembly::restored(Some("baseline instructions".to_string()), None);
        state.session_configuration.base_instructions.clone()
    };
    let rollout_path = session
        .current_rollout_path()
        .await
        .expect("resolve rollout path")
        .expect("attached rollout path");
    crate::role_file::write_role_file(
        &rollout_path,
        Some("Pending role."),
        "pending role instructions must not apply on failed compact",
    )
    .await
    .expect("write role file");
    let mut tools =
        crate::session::events_history::compaction_tools_display_item(&[]).expect("tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "failure-tools-id".to_string();
    session.emit_turn_item_completed(&turn_context, tools).await;
    let baseline_display = session.live_display_snapshot().await.items;
    let inner = session
        .services
        .live_thread
        .clone()
        .expect("attached live thread");
    session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
        inner,
        failure,
        cache_control: None,
    }));

    let result = session
        .replace_compacted_history(
            vec![assistant_message("replacement history")],
            vec![user_message("post compact")],
            Some(turn_context.to_turn_context_item()),
            CompactedItem {
                message: "replacement compact".to_string(),
                replacement_history: Some(vec![assistant_message("replacement history")]),
                visible_replacement_history_len: None,
            },
            Some("replacement instructions".to_string()),
        )
        .await;

    let Err(ProtocolErr::Fatal(message)) = result else {
        panic!("expected fatal compact checkpoint failure");
    };
    assert_eq!(message, expected_message);
    assert_eq!(session.clone_history().await.raw_items(), baseline_history);
    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize reference context after failure"),
        serde_json::to_value(Some(baseline_reference_context))
            .expect("serialize baseline reference context")
    );
    assert_eq!(
        session
            .state
            .lock()
            .await
            .session_configuration
            .user_instructions
            .combined()
            .as_deref(),
        Some("baseline instructions")
    );
    assert_eq!(
        session
            .state
            .lock()
            .await
            .session_configuration
            .base_instructions,
        baseline_base_instructions,
        "failed compact must not apply pending role instructions"
    );
    assert_eq!(
        serde_json::to_value(session.live_display_snapshot().await.items)
            .expect("serialize display after failure"),
        serde_json::to_value(baseline_display).expect("serialize baseline display")
    );
}

#[tokio::test]
async fn compact_checkpoint_append_failure_does_not_advance_state() {
    assert_compact_checkpoint_failure_does_not_advance_state(
        CompactCheckpointFailure::Append,
        "failed to persist compact checkpoint: thread-store internal error: injected compact checkpoint append failure",
    )
    .await;
}

#[tokio::test]
async fn compact_checkpoint_flush_failure_does_not_advance_state() {
    assert_compact_checkpoint_failure_does_not_advance_state(
        CompactCheckpointFailure::Flush,
        "failed to flush compact checkpoint: thread-store internal error: injected compact checkpoint flush failure",
    )
    .await;
}

#[tokio::test]
async fn compact_checkpoints_carry_one_canonical_tools_fact_across_segments() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let payload = r#"[{"type":"function","name":"original_tool"}]"#;
    let mut tools =
        crate::session::events_history::compaction_tools_display_item(&[]).expect("tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "canonical-tools-id".to_string();
    item.sections[0].text = payload.to_string();
    session
        .emit_turn_item_completed(turn_context.as_ref(), tools)
        .await;

    for summary in ["first compact", "second compact", "third compact"] {
        install_test_compact(session.as_ref(), turn_context.as_ref(), summary).await;

        let persisted_items = current_segment_items(session.as_ref()).await;
        let persisted_tools = typed_tools_items(&persisted_items);
        assert_eq!(persisted_tools.len(), 1);
        assert_eq!(persisted_tools[0].id, "canonical-tools-id");
        assert_eq!(persisted_tools[0].sections[0].text, payload);
        let turn_context_index = persisted_items
            .iter()
            .position(|item| matches!(item, RolloutItem::TurnContext(_)))
            .expect("compact checkpoint turn context");
        let tools_index = persisted_items
            .iter()
            .position(|item| {
                typed_tools_items(std::slice::from_ref(item))
                    .first()
                    .is_some()
            })
            .expect("compact checkpoint Tools fact");
        assert!(
            tools_index > turn_context_index,
            "Tools display fact must follow the compact Init Context checkpoint"
        );

        let live_snapshot = session.live_display_snapshot().await;
        let live_tools = typed_tools_items(&live_snapshot.items);
        assert_eq!(live_tools.len(), 1);
        assert_eq!(live_tools[0].id, "canonical-tools-id");
        assert_eq!(live_tools[0].sections[0].text, payload);
        let model_history = session.clone_history().await;
        assert_eq!(model_history.raw_items().len(), 1);
        assert_eq!(
            model_history.raw_items(),
            &[ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: summary.to_string(),
                }],
                phase: None,
            }]
        );
    }
}

#[tokio::test]
async fn compact_recovers_original_tools_fact_from_an_ancestor_segment() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let payload = r#"[{"type":"function","name":"ancestor_tool"}]"#;
    let mut tools =
        crate::session::events_history::compaction_tools_display_item(&[]).expect("tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "ancestor-tools-id".to_string();
    item.sections[0].text = payload.to_string();
    session
        .emit_turn_item_completed(turn_context.as_ref(), tools)
        .await;
    install_test_compact(session.as_ref(), turn_context.as_ref(), "first compact").await;

    let broken_checkpoint = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "broken compact".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context.to_turn_context_item()),
    ];
    session
        .live_thread()
        .expect("live thread")
        .append_items(&broken_checkpoint)
        .await
        .expect("persist broken checkpoint fixture");
    session
        .live_thread()
        .expect("live thread")
        .flush()
        .await
        .expect("flush broken checkpoint fixture");
    session
        .replace_display_rollout_items(broken_checkpoint)
        .await;
    assert!(typed_tools_items(&current_segment_items(session.as_ref()).await).is_empty());
    assert!(typed_tools_items(&session.live_display_snapshot().await.items).is_empty());

    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;
    assert!(
        typed_tools_items(&session.live_display_snapshot().await.items).is_empty(),
        "lineage recovery must not mutate live display before Compact succeeds"
    );

    install_test_compact(session.as_ref(), turn_context.as_ref(), "repaired compact").await;
    let persisted_items = current_segment_items(session.as_ref()).await;
    let persisted_tools = typed_tools_items(&persisted_items);
    assert_eq!(persisted_tools.len(), 1);
    assert_eq!(persisted_tools[0].id, "ancestor-tools-id");
    assert_eq!(persisted_tools[0].sections[0].text, payload);
    let live_snapshot = session.live_display_snapshot().await;
    let live_tools = typed_tools_items(&live_snapshot.items);
    assert_eq!(live_tools.len(), 1);
    assert_eq!(live_tools[0].id, "ancestor-tools-id");
    assert_eq!(live_tools[0].sections[0].text, payload);
}

#[tokio::test]
async fn compact_recovers_latest_tools_fact_across_legacy_ancestor_segments() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let payload = r#"[{"type":"function","name":"legacy_initial_tool"}]"#;
    let mut tools = crate::session::events_history::initial_tools_display_item(&[])
        .expect("legacy initialization tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "legacy-initialization-tools-id".to_string();
    item.sections[0].text = payload.to_string();
    session
        .emit_turn_item_completed(turn_context.as_ref(), tools)
        .await;

    let rotated_checkpoint = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "rotate after legacy tools".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context.to_turn_context_item()),
    ];
    session
        .live_thread()
        .expect("live thread")
        .append_items(&rotated_checkpoint)
        .await
        .expect("persist rotated checkpoint fixture");
    session
        .live_thread()
        .expect("live thread")
        .flush()
        .await
        .expect("flush rotated checkpoint fixture");
    session
        .replace_display_rollout_items(rotated_checkpoint)
        .await;

    let newer_payload = r#"[{"type":"function","name":"newer_compaction_tool"}]"#;
    let mut newer_tools = crate::session::events_history::compaction_tools_display_item(&[])
        .expect("newer compaction tools item");
    let TurnItem::InjectedContext(newer_item) = &mut newer_tools else {
        unreachable!("tools helper returned a different item");
    };
    newer_item.id = "newer-compaction-tools-id".to_string();
    newer_item.sections[0].text = newer_payload.to_string();
    session
        .emit_turn_item_completed(turn_context.as_ref(), newer_tools)
        .await;

    let cold_checkpoint = vec![
        RolloutItem::Compacted(CompactedItem {
            message: "cold compact".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(turn_context.to_turn_context_item()),
    ];
    session
        .live_thread()
        .expect("live thread")
        .append_items(&cold_checkpoint)
        .await
        .expect("persist cold checkpoint fixture");
    session
        .live_thread()
        .expect("live thread")
        .flush()
        .await
        .expect("flush cold checkpoint fixture");
    session.replace_display_rollout_items(cold_checkpoint).await;
    assert!(typed_tools_items(&session.live_display_snapshot().await.items).is_empty());

    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;
    assert!(
        typed_tools_items(&session.live_display_snapshot().await.items).is_empty(),
        "cold lineage recovery must recognize legacy InitializationTools without backfill"
    );

    install_test_compact(
        session.as_ref(),
        turn_context.as_ref(),
        "recovered legacy compact",
    )
    .await;
    let persisted_items = current_segment_items(session.as_ref()).await;
    let persisted_tools = typed_tools_items(&persisted_items);
    assert_eq!(persisted_tools.len(), 1);
    assert_eq!(persisted_tools[0].id, "newer-compaction-tools-id");
    assert_eq!(persisted_tools[0].sections[0].text, newer_payload);
    let live_snapshot = session.live_display_snapshot().await;
    let live_tools = typed_tools_items(&live_snapshot.items);
    assert_eq!(live_tools.len(), 1);
    assert_eq!(live_tools[0].id, "newer-compaction-tools-id");
    assert_eq!(live_tools[0].sections[0].text, newer_payload);
}

#[tokio::test]
async fn compact_checkpoints_preserve_initialization_tools_as_the_canonical_fact() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    let mut tools = crate::session::events_history::initial_tools_display_item(&[])
        .expect("initialization tools item");
    let TurnItem::InjectedContext(item) = &mut tools else {
        unreachable!("tools helper returned a different item");
    };
    item.id = "initialization-tools-id".to_string();
    item.sections[0].text = "initialization payload".to_string();
    session
        .emit_turn_item_completed(turn_context.as_ref(), tools)
        .await;
    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;
    install_test_compact(session.as_ref(), turn_context.as_ref(), "compact").await;

    let persisted_items = current_segment_items(session.as_ref()).await;
    let persisted_tools = typed_tools_items(&persisted_items);
    assert_eq!(persisted_tools.len(), 1);
    assert_eq!(persisted_tools[0].id, "initialization-tools-id");
    assert_eq!(
        persisted_tools[0].kind,
        Some(protocol::items::InjectedContextKind::InitializationTools)
    );
}

#[tokio::test]
async fn initialization_tool_capture_suppresses_compaction_backfill() {
    let (session, turn_context, _rx) = make_session_and_context_with_rx().await;
    let initialization = crate::session::events_history::initial_tools_display_item(&[])
        .expect("serialize initialization tools");
    session
        .emit_turn_item_completed(turn_context.as_ref(), initialization)
        .await;

    session
        .emit_compaction_tools_if_missing(turn_context.as_ref(), &[])
        .await;

    assert!(
        session
            .live_display_snapshot()
            .await
            .items
            .iter()
            .all(|item| {
                !matches!(
                    item.as_ref(),
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                        item: TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                            kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                            ..
                        }),
                        ..
                    }))
                )
            })
    );
}

#[tokio::test]
async fn failed_initial_tool_assembly_does_not_emit_empty_tools_snapshot() {
    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let session = match Arc::try_unwrap(session) {
        Ok(session) => session,
        Err(_) => panic!("test fixture should have one strong Session reference"),
    };
    assert!(
        session
            .initial_tool_specs(turn_context.as_ref())
            .await
            .is_none(),
        "dropping the only Session Arc must exercise initial tool assembly failure"
    );

    session
        .record_initial_context_and_set_reference_context_item(turn_context.as_ref())
        .await;

    while let Ok(Ok(event)) = tokio::time::timeout(StdDuration::from_millis(20), rx.recv()).await {
        assert!(
            !matches!(
                event.msg,
                EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(ref item),
                    ..
                }) if item.title == "Initialization Tools"
            ),
            "missing session Arc must omit the Tools snapshot instead of emitting []"
        );
    }
}

#[tokio::test]
async fn ordinary_file_updates_keep_unchanged_files_and_developer_sections_out_of_history() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project-understanding.md");
    let preferences = root.path().join("user-preferences.md");
    std::fs::write(&project, "project v1").unwrap();
    std::fs::write(&preferences, "unchanged preference").unwrap();
    let (mut session, mut context) = make_session_and_context().await;
    let config = Arc::make_mut(&mut context.config);
    config.instruction_files = vec![
        AbsolutePathBuf::try_from(project.clone()).unwrap(),
        AbsolutePathBuf::try_from(preferences.clone()).unwrap(),
    ];
    let mut outcome = SkillLoadOutcome::default();
    outcome.skills.push(SkillMetadata {
        name: "file-test-skill".into(),
        description: "skill v1".into(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: test_path_buf("/tmp/file-test-skill/SKILL.md").abs(),
        scope: SkillScope::Repo,
    });
    context.turn_skills = TurnSkillsContext::new(Arc::new(outcome.clone()));
    let startup = AgentsMdManager::new(&context.config)
        .try_user_instruction_assembly_with_fs(file_system::LOCAL_FS.as_ref())
        .await
        .unwrap();
    {
        let mut state = session.state.lock().await;
        state.session_configuration.user_instructions = startup;
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_path: Some("/root".parse().unwrap()),
                agent_role: Some("file-role".into()),
                agent_role_description: Some("Role one.".into()),
                agent_role_instructions: Some("role v1".into()),
                ..Default::default()
            });
        // Legacy durable role facts remain the fallback when role.md is absent.
        state.session_configuration.agent_role_description = Some("Role one.".into());
        state.session_configuration.agent_role_instructions = Some("role v1".into());
        state.session_configuration.developer_instructions = Some("role v1".into());
    }
    let rollout_path = attach_thread_persistence(&mut session).await;
    session
        .record_initial_context_and_set_reference_context_item(&context)
        .await;
    let initial_len = session.clone_history().await.raw_items().len();
    let initial_text = response_input_text(session.clone_history().await.raw_items());
    assert!(initial_text.contains("project v1\n\nunchanged preference"));
    assert!(initial_text.contains("file-test-skill"));
    // Agent role text lives in the top-level `instructions` field, so it stays
    // out of the model-visible input history; the durable reference baseline
    // still retains it as a developer section for resume/compact.
    assert!(
        !initial_text.contains("role v1"),
        "agent role must stay out of the model-visible input history: {initial_text}"
    );
    let initial_base = session.base_instructions_for_turn().await;
    assert!(
        !initial_base.contains("role v1") && !initial_base.contains("# Agent Role:"),
        "pending role must not alter base instructions before compaction, got {initial_base:?}"
    );
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    assert_eq!(session.clone_history().await.raw_items().len(), initial_len);

    for version in ["project v2", "project v3"] {
        let before = session.clone_history().await.raw_items().len();
        std::fs::write(&project, version).unwrap();
        session
            .record_context_updates_and_set_reference_context_item(&context)
            .await;
        let history = session.clone_history().await;
        let added = response_input_text(&history.raw_items()[before..]);
        assert!(added.contains(version), "{added}");
        for unchanged in ["unchanged preference", "role v1", "file-test-skill"] {
            assert!(!added.contains(unchanged), "{added}");
        }
        let after = history.raw_items().len();
        session
            .record_context_updates_and_set_reference_context_item(&context)
            .await;
        assert_eq!(session.clone_history().await.raw_items().len(), after);
    }
    // Ordinary context updates must not apply pending role file edits early.
    let before = session.clone_history().await.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    assert_eq!(session.clone_history().await.raw_items().len(), before);
    let base_instructions = session.base_instructions_for_turn().await;
    assert!(
        !base_instructions.contains("role v1"),
        "ordinary context updates must keep the applied base stable, got {base_instructions:?}"
    );
    outcome.skills[0].description = "skill v2".into();
    context.turn_skills = TurnSkillsContext::new(Arc::new(outcome));
    let history = session.clone_history().await;
    let before = history.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    let history = session.clone_history().await;
    let added = response_input_text(&history.raw_items()[before..]);
    assert!(added.contains("skill v2"));
    assert!(!added.contains("role v2"));
    assert!(!added.contains("unchanged preference"));

    #[cfg(unix)]
    {
        let broken = root.path().join("instruction-loop");
        std::os::unix::fs::symlink(&broken, &broken).unwrap();
        let old_files = context.config.instruction_files.clone();
        Arc::make_mut(&mut context.config).instruction_files =
            vec![AbsolutePathBuf::try_from(broken).unwrap()];
        let before = session.clone_history().await.raw_items().len();
        let baseline = session.reference_context_item().await.unwrap();
        session
            .record_context_updates_and_set_reference_context_item(&context)
            .await;
        assert_eq!(session.clone_history().await.raw_items().len(), before);
        assert_eq!(
            session
                .reference_context_item()
                .await
                .unwrap()
                .init_context_snapshot,
            baseline.init_context_snapshot
        );
        Arc::make_mut(&mut context.config).instruction_files = old_files;
    }

    // Partial deletion sends no implicit revocation or unchanged surviving file.
    std::fs::remove_file(&project).unwrap();
    let before = session.clone_history().await.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    assert_eq!(session.clone_history().await.raw_items().len(), before);
    std::fs::write(&project, "project v3").unwrap();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    let history = session.clone_history().await;
    let added = response_input_text(&history.raw_items()[before..]);
    assert!(added.contains("project v3"));
    assert!(!added.contains("unchanged preference"));

    session.flush_rollout().await.unwrap();
    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .unwrap()
    else {
        panic!("expected resumed history");
    };
    let durable = resumed
        .history
        .iter()
        .rev()
        .find_map(|item| match item {
            RolloutItem::TurnContext(item) => Some(item.clone()),
            _ => None,
        })
        .unwrap();
    // Ordinary turns persist the prepared display identity only; the full
    // section payload stays in memory and is recovered by resolving backwards to
    // the earlier full record. The durable baseline must therefore be the same
    // identity with no sections, and must not have drifted in any other field.
    let in_memory = session
        .reference_context_item()
        .await
        .unwrap()
        .init_context_snapshot
        .expect("in-memory reference has a snapshot");
    let durable_snapshot = durable
        .init_context_snapshot
        .clone()
        .expect("durable turn context has a snapshot");
    assert_eq!(
        durable_snapshot.developer_sections,
        in_memory.developer_sections
    );
    assert_eq!(
        durable_snapshot.contextual_user_sections,
        in_memory.contextual_user_sections
    );
    assert_eq!(durable_snapshot.assembly, in_memory.assembly);
    let durable_prepared = durable_snapshot
        .prepared_display_item
        .expect("durable identity is retained");
    let in_memory_prepared = in_memory
        .prepared_display_item
        .expect("in-memory reference keeps the full display item");
    assert_eq!(durable_prepared.id, in_memory_prepared.id);
    assert_eq!(durable_prepared.kind, in_memory_prepared.kind);
    assert_eq!(
        durable_prepared.injection_reason,
        in_memory_prepared.injection_reason
    );
    assert_eq!(durable_prepared.title, in_memory_prepared.title);
    assert_eq!(durable_prepared.preview, in_memory_prepared.preview);
    // Deduplicated on disk, but never lost: the in-memory copy still owns the
    // full sections, and the durable record is the identity-only projection.
    assert!(
        durable_prepared.sections.is_empty(),
        "ordinary turns must persist identity-only sections"
    );
    assert!(
        !in_memory_prepared.sections.is_empty(),
        "the in-memory reference must keep the full sections"
    );
    // Resume the same durable baseline; the next unchanged refresh emits nothing.
    session
        .apply_rollout_reconstruction(&context, &resumed.history)
        .await;
    let before = session.clone_history().await.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    assert_eq!(session.clone_history().await.raw_items().len(), before);

    // Legacy snapshots cannot recover file boundaries. Migrate the user
    // baseline once without restating unrelated developer instructions.
    let mut legacy = session.reference_context_item().await.unwrap();
    legacy
        .init_context_snapshot
        .as_mut()
        .unwrap()
        .contextual_user_sections = vec![
        UserInstructions {
            #[allow(deprecated)]
            directory: context.cwd.to_string_lossy().into_owned(),
            text: legacy.user_instructions.clone().unwrap(),
        }
        .render(),
    ];
    session
        .state
        .lock()
        .await
        .set_reference_context_item(Some(legacy));
    let before = session.clone_history().await.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    let history = session.clone_history().await;
    let added = response_input_text(&history.raw_items()[before..]);
    assert!(added.contains("project v3"));
    assert!(added.contains("unchanged preference"));
    assert!(!added.contains("role v2"));
    assert!(!added.contains("file-test-skill"));
    let after = history.raw_items().len();
    session
        .record_context_updates_and_set_reference_context_item(&context)
        .await;
    assert_eq!(session.clone_history().await.raw_items().len(), after);
}

#[tokio::test]
async fn ordinary_context_update_emits_instruction_file_diff_without_full_init_context() {
    let instruction_dir = tempfile::tempdir().expect("instruction tempdir");
    let instruction_path = instruction_dir.path().join("AGENTS.md");
    std::fs::write(&instruction_path, "ordinary instruction v1")
        .expect("write initial instruction");
    let absolute_instruction_path =
        AbsolutePathBuf::try_from(instruction_path.clone()).expect("absolute instruction path");
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |config| {
            config.instruction_files = vec![absolute_instruction_path];
        },
    )
    .await;
    let previous_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item));
    }
    std::fs::write(&instruction_path, "ordinary instruction v2")
        .expect("write updated instruction");

    session
        .record_context_updates_and_set_reference_context_item(turn_context.as_ref())
        .await;

    let history = session.clone_history().await;
    assert_ne!(
        history.raw_items(),
        session.build_initial_context(turn_context.as_ref()).await,
        "ordinary instruction diff must not append full Init Context"
    );
    let text = response_input_text(history.raw_items());
    assert!(text.contains("ordinary instruction v2"), "{text}");
    assert!(!text.contains("ordinary instruction v1"), "{text}");
}

#[tokio::test]
async fn ordinary_context_update_emits_agent_role_diff_without_full_init_context() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_path: Some("/root".parse().expect("agent path")),
                agent_role: Some("ordinary-role".to_string()),
                agent_role_description: Some("Ordinary role.".to_string()),
                agent_role_instructions: Some("role instructions v1".to_string()),
                ..Default::default()
            });
        state.session_configuration.agent_role_description = Some("Ordinary role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some("role instructions v1".to_string());
        state.session_configuration.developer_instructions =
            Some("role instructions v1".to_string());
    }
    let previous_context_item = session
        .reference_context_item_for_turn(&turn_context)
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item));
    }
    let rollout_path = session
        .current_rollout_path()
        .await
        .expect("resolve rollout path")
        .expect("attached rollout path");
    crate::role_file::write_role_file(
        &rollout_path,
        Some("Ordinary role."),
        "role instructions v2",
    )
    .await
    .expect("write role file");

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;

    let history = session.clone_history().await;
    assert_ne!(
        history.raw_items(),
        session.build_initial_context(&turn_context).await,
        "ordinary role diff must not append full Init Context"
    );
    // Agent role text lives in the top-level `instructions` field, not in the
    // model-visible input history. The ordinary update must not reinject it as
    // an input item; the next turn reads the durable role instead.
    let text = response_input_text(history.raw_items());
    assert!(
        !text.contains("# Agent Role: ordinary-role") && !text.contains("role instructions v"),
        "agent role must stay out of the model-visible input history: {text}"
    );
    let base_instructions = session.base_instructions_for_turn().await;
    assert!(
        !base_instructions.contains("role instructions v1")
            && !base_instructions.contains("role instructions v2")
            && !base_instructions.contains("# Agent Role:"),
        "role.md must stay pending until compact, got {base_instructions:?}"
    );
}

#[tokio::test]
async fn persisted_resume_metadata_agent_role_refresh_preserves_baseline_for_ordinary_diff() {
    let (session, turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |_config| {},
    )
    .await;
    let previous_context_item = session
        .reference_context_item_for_turn(turn_context.as_ref())
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item.clone()));
    }

    session
        .apply_persisted_resume_metadata(
            (*turn_context.config).clone(),
            turn_context.config.cwd.clone(),
            Some("resume-role".to_string()),
            Some("Resume role.".to_string()),
            Some("resume role instructions".to_string()),
            Some("resume role instructions".to_string()),
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");

    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize retained reference context item"),
        serde_json::to_value(Some(previous_context_item))
            .expect("serialize expected reference context item")
    );

    session
        .record_context_updates_and_set_reference_context_item(turn_context.as_ref())
        .await;

    let history = session.clone_history().await;
    let text = response_input_text(history.raw_items());
    // Agent role text lives in the top-level `instructions` field, not the
    // model-visible input history.
    assert!(
        !text.contains("# Agent Role: resume-role") && !text.contains("resume role instructions"),
        "agent role must stay out of the model-visible input history: {text}"
    );
    let base_instructions = session.base_instructions_for_turn().await;
    assert_eq!(base_instructions, "resume role instructions");
}

#[tokio::test]
async fn persisted_resume_metadata_clears_stale_role_when_file_and_metadata_are_empty() {
    let (mut session, turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.agent_role_description = Some("Stale role.".to_string());
        state.session_configuration.agent_role_instructions =
            Some("Stale role instructions.".to_string());
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_role_description: Some("Stale role.".to_string()),
                agent_role_instructions: Some("Stale role instructions.".to_string()),
                ..Default::default()
            });
    }

    session
        .apply_persisted_resume_metadata(
            (*turn_context.config).clone(),
            turn_context.config.cwd.clone(),
            None,
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");

    let state = session.state.lock().await;
    assert_eq!(
        state.session_configuration.durable_agent_role(),
        (None, None)
    );
    let root_metadata = state
        .session_configuration
        .root_agent_metadata
        .as_ref()
        .expect("root metadata remains registered");
    assert_eq!(root_metadata.agent_role_description, None);
    assert_eq!(root_metadata.agent_role_instructions, None);
}

async fn make_role_base_resume_test_session() -> (
    tempfile::TempDir,
    Session,
    Arc<TurnContext>,
) {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let (session, turn_context, _rx) = make_session_and_context_with_auth_config_home_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        codex_home.path(),
        None,
        |config| {
            config.model_catalog =
                Some(bundled_models_response().expect("bundled model catalog"));
            config
                .features
                .enable(Feature::Goals)
                .expect("state db should be enableable in tests");
        },
    )
    .await;
    let session = Arc::into_inner(session).expect("session should be uniquely owned");
    (codex_home, session, turn_context)
}

#[tokio::test]
async fn resume_clears_role_base_after_role_file_removed_then_compact_returns_to_clean_base() {
    let (_codex_home, mut session, turn_context) = make_role_base_resume_test_session().await;
    let model_base = {
        let state = session.state.lock().await;
        state
            .session_configuration
            .base_instructions_without_agent_role
            .clone()
    };
    let rollout_path = attach_thread_persistence(&mut session).await;
    let role_instructions = "Role base instructions that must survive resume until compact.";
    let role_description = "Resume role.";
    {
        let mut state = session.state.lock().await;
        state.session_configuration.agent_role_description = Some(role_description.to_string());
        state.session_configuration.agent_role_instructions =
            Some(role_instructions.to_string());
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_role: Some("resume-role".to_string()),
                agent_role_description: Some(role_description.to_string()),
                agent_role_instructions: Some(role_instructions.to_string()),
                applied_base_instructions: Some(role_instructions.to_string()),
                ..Default::default()
            });
    }
    crate::role_file::write_role_file(
        &rollout_path,
        Some(role_description),
        role_instructions,
    )
    .await
    .expect("write role file");
    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact role".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact applies role base");
    assert_eq!(
        session.base_instructions_for_turn().await,
        role_instructions
    );

    crate::role_file::write_role_file(&rollout_path, None, "")
        .await
        .expect("clear role file");
    let mut resume_config = (*turn_context.config).clone();
    resume_config.base_instructions = None;
    session
        .apply_persisted_resume_metadata(
            resume_config.clone(),
            resume_config.cwd.clone(),
            None,
            None,
            None,
            Some(role_instructions.to_string()),
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");

    assert_eq!(
        session.base_instructions_for_turn().await,
        role_instructions,
        "resume must keep the previously applied role base until compaction"
    );
    {
        let state = session.state.lock().await;
        assert_eq!(
            state
                .session_configuration
                .base_instructions_without_agent_role,
            model_base,
            "resume must recompute the clean base when the live base came from a role"
        );
        assert_eq!(
            state.session_configuration.durable_agent_role(),
            (None, None)
        );
        let root_metadata = state
            .session_configuration
            .root_agent_metadata
            .as_ref()
            .expect("root metadata remains registered");
        assert_eq!(root_metadata.agent_role, None);
        assert_eq!(root_metadata.agent_role_description, None);
        assert_eq!(root_metadata.agent_role_instructions, None);
    }

    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact without role".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact after role removal succeeds");
    assert_eq!(
        session.base_instructions_for_turn().await,
        model_base,
        "compact must fall back to the clean base once the role is gone"
    );
    {
        let state = session.state.lock().await;
        assert_eq!(
            state
                .session_configuration
                .base_instructions_without_agent_role,
            model_base
        );
    }
    let stored = session
        .services
        .thread_store
        .read_thread(thread_store_api::ReadThreadParams {
            thread_id: session.conversation_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read compacted thread");
    assert_eq!(stored.applied_base_instructions.as_deref(), Some(model_base.as_str()));
    assert_eq!(stored.agent_role, None);
    assert_eq!(stored.agent_role_description, None);
    assert_eq!(stored.agent_role_instructions, None);
}

#[tokio::test]
async fn resume_keeps_custom_base_when_only_stale_agent_role_name_remains() {
    let (_codex_home, mut session, turn_context) = make_role_base_resume_test_session().await;
    attach_thread_persistence(&mut session).await;
    let custom_base = "Custom base instructions that are not a role.";
    {
        let mut state = session.state.lock().await;
        state.session_configuration.base_instructions = custom_base.to_string();
        state.session_configuration.base_instructions_without_agent_role =
            custom_base.to_string();
        state.session_configuration.root_agent_metadata =
            Some(agent_runtime::AgentMetadata {
                agent_id: Some(session.conversation_id),
                agent_role: Some("stale-role".to_string()),
                applied_base_instructions: Some(custom_base.to_string()),
                ..Default::default()
            });
    }
    session
        .services
        .live_thread
        .as_ref()
        .expect("live thread handle")
        .update_metadata(
            thread_store_api::ThreadMetadataPatch {
                agent_role: Some(Some("stale-role".to_string())),
                applied_base_instructions: Some(Some(custom_base.to_string())),
                ..Default::default()
            },
            /*include_archived*/ true,
        )
        .await
        .expect("seed stored stale role metadata");

    let mut resume_config = (*turn_context.config).clone();
    resume_config.base_instructions = None;
    session
        .apply_persisted_resume_metadata(
            resume_config.clone(),
            resume_config.cwd.clone(),
            Some("stale-role".to_string()),
            None,
            None,
            Some(custom_base.to_string()),
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");

    assert_eq!(session.base_instructions_for_turn().await, custom_base);
    {
        let state = session.state.lock().await;
        assert_eq!(
            state
                .session_configuration
                .base_instructions_without_agent_role,
            custom_base,
            "a stale role name must not reclassify a custom base as a role base"
        );
        let root_metadata = state
            .session_configuration
            .root_agent_metadata
            .as_ref()
            .expect("root metadata remains registered");
        assert_eq!(root_metadata.agent_role_instructions, None);
    }

    session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact custom base".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await
        .expect("compact with stale role name succeeds");
    assert_eq!(session.base_instructions_for_turn().await, custom_base);
    {
        let state = session.state.lock().await;
        assert_eq!(
            state
                .session_configuration
                .base_instructions_without_agent_role,
            custom_base
        );
    }
    let stored = session
        .services
        .thread_store
        .read_thread(thread_store_api::ReadThreadParams {
            thread_id: session.conversation_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read compacted thread");
    assert_eq!(stored.applied_base_instructions.as_deref(), Some(custom_base));
    assert_eq!(stored.agent_role, None);
    assert_eq!(stored.agent_role_description, None);
    assert_eq!(stored.agent_role_instructions, None);
}

#[tokio::test]
async fn ordinary_context_update_does_not_reload_available_skill_body() {
    let skill_dir = tempfile::tempdir().expect("skill tempdir");
    let skill_path = skill_dir.path().join("SKILL.md");
    std::fs::write(
        &skill_path,
        "---\nname: ordinary-skill\ndescription: Ordinary skill.\n---\nskill body v1\n",
    )
    .expect("write initial skill file");
    let (session, mut turn_context) = make_session_and_context().await;
    let mut outcome = SkillLoadOutcome::default();
    outcome.skills = vec![SkillMetadata {
        name: "ordinary-skill".to_string(),
        description: "Ordinary skill.".to_string(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: AbsolutePathBuf::try_from(skill_path.clone())
            .expect("absolute skill path"),
        scope: protocol::protocol::SkillScope::Repo,
    }];
    turn_context.turn_skills = TurnSkillsContext::new(Arc::new(outcome));
    let previous_context_item = session.reference_context_item_for_turn(&turn_context).await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item));
    }
    std::fs::write(
        &skill_path,
        "---\nname: ordinary-skill\ndescription: Ordinary skill.\n---\nskill body v2\n",
    )
    .expect("write updated skill file");

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;

    let history = session.clone_history().await;
    let text = response_input_text(history.raw_items());
    assert!(!text.contains("<skill>"), "{text}");
    assert!(!text.contains("ordinary-skill"), "{text}");
    assert!(!text.contains("skill body v1"), "{text}");
    assert!(!text.contains("skill body v2"), "{text}");
}

#[tokio::test]
async fn fresh_compact_initial_context_keeps_skills_as_metadata_only() {
    let skill_dir = tempfile::tempdir().expect("skill tempdir");
    let skill_path = skill_dir.path().join("SKILL.md");
    std::fs::write(
        &skill_path,
        "---\nname: compact-skill\ndescription: Compact skill.\n---\ncompact skill body v1\n",
    )
    .expect("write initial skill file");
    let (session, mut turn_context) = make_session_and_context().await;
    let mut outcome = SkillLoadOutcome::default();
    outcome.skills = vec![SkillMetadata {
        name: "compact-skill".to_string(),
        description: "Compact skill.".to_string(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: AbsolutePathBuf::try_from(skill_path.clone())
            .expect("absolute skill path"),
        scope: protocol::protocol::SkillScope::Repo,
    }];
    turn_context.turn_skills = TurnSkillsContext::new(Arc::new(outcome));
    let previous_context_item = session.reference_context_item_for_turn(&turn_context).await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item));
    }
    std::fs::write(
        &skill_path,
        "---\nname: compact-skill\ndescription: Compact skill.\n---\ncompact skill body v2\n",
    )
    .expect("write updated skill file");

    let snapshot = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("fresh compact initial context");

    let initial_context_text = response_input_text(&snapshot.response_items);
    assert!(initial_context_text.contains("compact-skill"));
    assert!(!initial_context_text.contains("compact skill body v1"));
    assert!(!initial_context_text.contains("compact skill body v2"));
    let baseline_snapshot = snapshot
        .reference_context_item
        .init_context_snapshot
        .expect("expected compact baseline snapshot");
    let developer_snapshot = baseline_snapshot.developer_sections.join("\n");
    assert!(developer_snapshot.contains("compact-skill"));
    assert!(!developer_snapshot.contains("compact skill body v1"));
    assert!(!developer_snapshot.contains("compact skill body v2"));
}

#[tokio::test]
async fn initial_context_and_reference_baseline_follow_compact_session_instructions() {
    // Instructions are refreshed from the configured instruction files on every
    // turn, so the fixture needs a real source rather than only a session-level
    // baseline. The session baseline is what compact persisted; the file is what
    // the next turn must re-read.
    let instruction_dir = tempfile::tempdir().expect("instruction tempdir");
    let instruction_path = instruction_dir.path().join("project-instructions.md");
    std::fs::write(&instruction_path, "fresh compact instruction")
        .expect("write fresh instruction");
    let absolute_instruction_path =
        AbsolutePathBuf::try_from(instruction_path).expect("absolute instruction path");
    let (session, mut turn_context, _rx) = make_session_and_context_with_auth_and_config_and_rx(
        AuthMethod::from_api_key("test-api-key"),
        Vec::new(),
        |config| {
            config.instruction_files = vec![absolute_instruction_path];
        },
    )
    .await;
    Arc::get_mut(&mut turn_context)
        .expect("turn context should not be shared")
        .user_instructions = Some("stale turn instruction".to_string());
    {
        let mut state = session.state.lock().await;
        state.session_configuration.user_instructions =
            UserInstructionsAssembly::restored(Some("fresh compact instruction".to_string()), None);
    }

    let initial_context = session.build_initial_context(&turn_context).await;
    let reference_context_item = session.reference_context_item_for_turn(&turn_context).await;

    let initial_context_text = initial_context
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
    assert!(initial_context_text.contains("fresh compact instruction"));
    assert!(!initial_context_text.contains("stale turn instruction"));
    assert_eq!(
        reference_context_item.user_instructions.as_deref(),
        Some("fresh compact instruction")
    );
}

#[tokio::test]
async fn compact_without_injected_context_updates_session_baseline_without_persistence() {
    let (session, turn_context) = make_session_and_context().await;
    let compacted_history = vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "compacted summary".to_string(),
        }],
        phase: None,
    }];

    session
        .replace_compacted_history(
            compacted_history.clone(),
            Vec::new(),
            None,
            CompactedItem {
                message: "compacted summary".to_string(),
                replacement_history: Some(compacted_history.clone()),
                visible_replacement_history_len: None,
            },
            Some("fresh compact instruction".to_string()),
        )
        .await
        .expect("in-memory compact install");

    {
        let state = session.state.lock().await;
        assert_eq!(state.history.raw_items(), compacted_history);
        assert!(state.reference_context_item().is_none());
        assert_eq!(
            state
                .session_configuration
                .user_instructions
                .combined()
                .as_deref(),
            Some("fresh compact instruction")
        );
    }

    let initial_context = session.build_initial_context(&turn_context).await;
    let initial_context_text = initial_context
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
    assert!(initial_context_text.contains("fresh compact instruction"));
}

#[tokio::test]
async fn resumed_compact_window_start_includes_persisted_post_compact_baseline() {
    let (_session, turn_context) = make_session_and_context().await;
    let compacted_item = CompactedItem {
        message: "summary after compaction".to_string(),
        replacement_history: None,
        visible_replacement_history_len: None,
    };
    let summary_echo: ResponseItem = compacted_item.clone().into();
    let fresh_context_item = assistant_message("fresh compact initial context");
    let retained_suffix_item = user_message("retained suffix user input");
    let rollout_items = vec![
        RolloutItem::Compacted(compacted_item),
        RolloutItem::ResponseItem(summary_echo),
        RolloutItem::ResponseItem(fresh_context_item),
        RolloutItem::ResponseItem(retained_suffix_item),
        RolloutItem::TurnContext(turn_context.to_turn_context_item()),
    ];

    assert_eq!(
        Session::last_compact_window_start_from_rollout(&rollout_items),
        Some(3)
    );
}

#[tokio::test]
async fn record_context_updates_and_set_reference_context_item_recovers_cleared_baseline_without_full_context()
 {
    let (session, turn_context) = make_session_and_context().await;
    let compacted_summary = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: format!("{}\nsummary", crate::compact::SUMMARY_PREFIX),
        }],
        phase: None,
    };
    session
        .record_into_history(std::slice::from_ref(&compacted_summary), &turn_context)
        .await;
    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(/*item*/ None);
    }
    session
        .replace_history_for_test(
            vec![compacted_summary.clone()],
            /*reference_context_item*/ None,
        )
        .await;

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;

    let history = session.clone_history().await;
    assert_eq!(history.raw_items().first(), Some(&compacted_summary));
    let appended_items = &history.raw_items()[1..];
    assert_ne!(
        appended_items,
        session.build_initial_context(&turn_context).await,
        "ordinary baseline recovery must not append full Init Context"
    );
    assert!(
        session.reference_context_item().await.is_some(),
        "ordinary baseline recovery should install a fresh reference context"
    );
}

#[tokio::test]
async fn record_context_updates_and_set_reference_context_item_persists_baseline_without_emitting_diffs()
 {
    let (mut session, previous_context) = make_session_and_context().await;
    let next_model = if previous_context.model_info.slug == "gpt-5.4" {
        "gpt-5.2"
    } else {
        "gpt-5.4"
    };
    let turn_context = previous_context
        .with_model(next_model.to_string(), &session.services.model_service)
        .await
        .expect("with_model");
    let previous_context_item = session
        .reference_context_item_for_turn(&previous_context)
        .await;
    let expected_context_item = session.reference_context_item_for_turn(&turn_context).await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(previous_context_item.clone()));
    }
    let rollout_path = attach_thread_persistence(&mut session).await;

    let update_items = session
        .build_settings_update_items(
            Some(&previous_context_item),
            expected_context_item.init_context_snapshot.as_ref(),
            &turn_context,
        )
        .await;
    assert_eq!(update_items, Vec::new());

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;

    assert_eq!(
        session.clone_history().await.raw_items().to_vec(),
        Vec::new()
    );
    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize current context item"),
        serde_json::to_value(Some(expected_context_item.clone()))
            .expect("serialize expected context item")
    );
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted_turn_context = resumed.history.iter().find_map(|item| match item {
        RolloutItem::TurnContext(ctx) => Some(ctx.clone()),
        _ => None,
    });
    assert_eq!(
        serde_json::to_value(persisted_turn_context)
            .expect("serialize persisted turn context item"),
        serde_json::to_value(Some(expected_context_item))
            .expect("serialize expected turn context item")
    );
}

/// Legacy rollout shape: the envelope still carries its own section copy.
fn legacy_assembly_prepared() -> protocol::items::InjectedContextItem {
    protocol::items::InjectedContextItem {
        id: "legacy-init".into(),
        kind: Some(protocol::items::InjectedContextKind::Initialization),
        injection_reason: Some("initialization".into()),
        title: "Initialization Context".into(),
        preview: "Tools".into(),
        sections: vec![protocol::items::InjectedContextSection {
            id: Some("legacy-init:0".into()),
            kind: "tools".into(),
            channel: Some("developer".into()),
            placement: Some("initialContext".into()),
            order: Some(0),
            label: "Tools".into(),
            text: "legacy tools payload".into(),
            structured: None,
        }],
    }
}

fn legacy_assembly_snapshot(
    prepared: &protocol::items::InjectedContextItem,
) -> protocol::protocol::InitContextSnapshot {
    protocol::protocol::InitContextSnapshot {
        developer_sections: vec!["legacy developer".into()],
        contextual_user_sections: vec!["legacy user".into()],
        prepared_display_item: Some(prepared.clone()),
        assembly: Some(protocol::protocol::InjectedContextEnvelope {
            id: prepared.id.clone(),
            injection_reason: prepared.injection_reason.clone(),
            sections: prepared.sections.clone(),
        }),
    }
}

#[tokio::test]
async fn resumed_legacy_rollout_writes_new_turn_context_without_assembly_sections() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;

    let legacy_prepared = legacy_assembly_prepared();
    let mut legacy_turn_context = turn_context.to_turn_context_item();
    legacy_turn_context.turn_id = Some("legacy-turn".into());
    legacy_turn_context.init_context_snapshot = Some(legacy_assembly_snapshot(&legacy_prepared));

    // Resume from an archive whose durable row still carries the legacy copy.
    session
        .record_initial_history(InitialHistory::Resumed(ResumedHistory {
            conversation_id: session.conversation_id,
            history: vec![RolloutItem::TurnContext(legacy_turn_context)],
            rollout_path: Some(rollout_path.clone()),
        }))
        .await;

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    session.flush_rollout().await.expect("rollout should flush");

    // Inspect the raw durable JSONL, not a reconstructed view.
    let raw = std::fs::read_to_string(&rollout_path).expect("read raw rollout");
    let newest_turn_context = raw
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["type"] == serde_json::json!("turn_context"))
        .next_back()
        .expect("a durable turn_context row");
    let snapshot = &newest_turn_context["payload"]["init_context_snapshot"];
    assert_eq!(
        snapshot["assembly"]["sections"],
        serde_json::json!([]),
        "resuming a legacy archive must not write an envelope section copy"
    );
    assert_eq!(
        snapshot["prepared_display_item"]["sections"],
        serde_json::to_value(&legacy_prepared.sections).expect("serialize prepared sections"),
        "the prepared display item keeps the exact payload"
    );
    assert_eq!(snapshot["assembly"]["id"], serde_json::json!(legacy_prepared.id));
    assert_eq!(
        snapshot["assembly"]["injectionReason"],
        serde_json::json!(legacy_prepared.injection_reason)
    );
}

#[tokio::test]
async fn record_context_updates_strips_legacy_assembly_sections_from_new_turn_context() {
    let (mut session, turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;

    // A thread resumed from a legacy rollout: the reference snapshot still
    // carries the old envelope section copy.
    let legacy_prepared = legacy_assembly_prepared();
    let mut legacy_reference = session.reference_context_item_for_turn(&turn_context).await;
    legacy_reference.init_context_snapshot = Some(legacy_assembly_snapshot(&legacy_prepared));
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(legacy_reference));
    }

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted = resumed
        .history
        .iter()
        .find_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context.clone()),
            _ => None,
        })
        .expect("persisted turn context");
    let snapshot = persisted.init_context_snapshot.expect("persisted snapshot");
    let prepared = snapshot
        .prepared_display_item
        .expect("persisted prepared display");
    assert_eq!(
        prepared.sections, legacy_prepared.sections,
        "the prepared display item stays the single byte-identical payload owner"
    );
    let assembly = snapshot.assembly.expect("persisted envelope identity");
    assert!(
        assembly.sections.is_empty(),
        "a resumed legacy envelope must not propagate its section copy"
    );
    assert_eq!(assembly.id, prepared.id);
    assert_eq!(assembly.injection_reason, prepared.injection_reason);
}

#[tokio::test]
async fn record_context_updates_does_not_propagate_legacy_assembly_across_turns() {
    let (mut session, mut turn_context) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;

    let legacy_prepared = legacy_assembly_prepared();
    let mut legacy_reference = session.reference_context_item_for_turn(&turn_context).await;
    legacy_reference.init_context_snapshot = Some(legacy_assembly_snapshot(&legacy_prepared));
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(legacy_reference));
    }

    for index in 0..2 {
        turn_context.sub_id = format!("resumed-turn-{index}");
        session
            .record_context_updates_and_set_reference_context_item(&turn_context)
            .await;
        let reference_assembly = session
            .reference_context_item()
            .await
            .and_then(|item| item.init_context_snapshot)
            .and_then(|snapshot| snapshot.assembly)
            .expect("reference envelope identity");
        assert!(
            reference_assembly.sections.is_empty(),
            "turn {index} reference envelope must stay section-free"
        );
    }
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted: Vec<_> = resumed
        .history
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(persisted.len(), 2, "one turn context per resumed turn");
    // The first resumed turn bootstraps the legacy identity in full; later turns
    // persist the identity only, and the payload is recovered from that first
    // durable record.
    let mut full = 0usize;
    let mut identity_only = 0usize;
    for context in persisted {
        let snapshot = context.init_context_snapshot.expect("persisted snapshot");
        let prepared = snapshot.prepared_display_item.expect("prepared display");
        assert!(
            snapshot.assembly.expect("envelope").sections.is_empty(),
            "the legacy copy must not reappear on a later turn"
        );
        if prepared.sections.is_empty() {
            identity_only += 1;
        } else {
            full += 1;
            assert_eq!(
                prepared.sections, legacy_prepared.sections,
                "the bootstrap turn persists the byte-identical payload"
            );
        }
    }
    assert_eq!(full, 1, "the legacy payload is written exactly once");
    assert_eq!(identity_only, 1, "later turns persist identity only");
}

#[tokio::test]
async fn record_context_updates_and_set_reference_context_item_persists_split_file_system_policy_to_rollout()
 {
    let (mut session, mut turn_context) = make_session_and_context().await;
    let file_system_sandbox_policy = file_system_policy_with_unreadable_glob(&turn_context);
    turn_context.permission_profile = PermissionProfile::from_runtime_permissions_with_enforcement(
        turn_context.permission_profile.enforcement(),
        &file_system_sandbox_policy,
        turn_context.network_sandbox_policy(),
    );
    let rollout_path = attach_thread_persistence(&mut session).await;

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted_file_system_sandbox_policy = resumed.history.iter().find_map(|item| match item {
        RolloutItem::TurnContext(ctx) => ctx.file_system_sandbox_policy.clone(),
        _ => None,
    });
    assert_eq!(
        persisted_file_system_sandbox_policy,
        Some(file_system_sandbox_policy)
    );
}

#[tokio::test]
async fn build_initial_context_prepends_model_switch_message() {
    let (session, turn_context) = make_session_and_context().await;
    let previous_turn_settings = PreviousTurnSettings {
        model: "previous-regular-model".to_string(),
    };

    session
        .set_previous_turn_settings(Some(previous_turn_settings))
        .await;
    let initial_context = session.build_initial_context(&turn_context).await;

    let ResponseItem::Message { role, content, .. } = &initial_context[0] else {
        panic!("expected developer message");
    };
    assert_eq!(role, "developer");
    let [ContentItem::InputText { text }, ..] = content.as_slice() else {
        panic!("expected developer text");
    };
    assert!(text.contains("<model_switch>"));
}

#[tokio::test]
async fn record_context_updates_and_set_reference_context_item_persists_recovered_baseline_to_rollout()
 {
    let (mut session, previous_context) = make_session_and_context().await;
    let next_model = if previous_context.model_info.slug == "gpt-5.4" {
        "gpt-5.2"
    } else {
        "gpt-5.4"
    };
    let turn_context = previous_context
        .with_model(next_model.to_string(), &session.services.model_service)
        .await
        .expect("with_model");
    let rollout_path = attach_thread_persistence(&mut session).await;

    session
        .persist_rollout_items(&[RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: "seed rollout".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))])
        .await;
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(/*item*/ None);
    }

    session
        .set_previous_turn_settings(Some(PreviousTurnSettings {
            model: previous_context.model_info.slug.clone(),
        }))
        .await;
    let expected_context_item = session.reference_context_item_for_turn(&turn_context).await;
    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted_turn_context = resumed.history.iter().find_map(|item| match item {
        RolloutItem::TurnContext(ctx) => Some(ctx.clone()),
        _ => None,
    });

    assert_eq!(
        serde_json::to_value(persisted_turn_context)
            .expect("serialize persisted turn context item"),
        serde_json::to_value(Some(expected_context_item))
            .expect("serialize expected turn context item")
    );
}

#[derive(Clone, Copy)]
pub(crate) struct NeverEndingTask {
    pub(crate) kind: TaskKind,
    pub(crate) listen_to_cancellation_token: bool,
}

impl SessionTask for NeverEndingTask {
    fn kind(&self) -> TaskKind {
        self.kind
    }

    fn span_name(&self) -> &'static str {
        "session_task.never_ending"
    }

    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> Option<String> {
        if self.listen_to_cancellation_token {
            cancellation_token.cancelled().await;
            return None;
        }
        loop {
            sleep(Duration::from_secs(60)).await;
        }
    }
}

#[derive(Clone)]
struct CommandExitNotificationOnFinishTask {
    notification: ResponseItem,
    observed_event: EventMsg,
}

impl SessionTask for CommandExitNotificationOnFinishTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }

    fn span_name(&self) -> &'static str {
        "session_task.command_exit_notification_on_finish"
    }

    async fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        _cancellation_token: CancellationToken,
    ) -> Option<String> {
        let session = session.clone_session();
        thread_service_api::ThreadContextCapability::append_conversation_item_with_observed_event(
            session.as_ref(),
            self.notification.clone(),
            self.observed_event.clone(),
        )
        .await
        .expect("append command exit notification");
        Some("command still finishing".to_string())
    }
}

#[derive(Clone, Copy)]
struct GuardianDeniedApprovalTask;

impl SessionTask for GuardianDeniedApprovalTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }

    fn span_name(&self) -> &'static str {
        "session_task.guardian_denied_approval"
    }

    async fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> Option<String> {
        let session = session.clone_session();
        for _ in 0..3 {
            crate::session::session::approval_review_runtime_impl::record_guardian_denial_for_test(
                &session,
                &ctx,
                &ctx.sub_id,
            )
            .await;
        }

        cancellation_token.cancelled().await;
        None
    }
}

/// Finishes on its own so `on_task_finished` runs (the `completed` path).
struct CompletesImmediatelyTask;

impl SessionTask for CompletesImmediatelyTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }

    fn span_name(&self) -> &'static str {
        "session_task.completes_immediately"
    }

    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        _cancellation_token: CancellationToken,
    ) -> Option<String> {
        Some("done".to_string())
    }
}

async fn wait_for_new_active_turn(sess: &Arc<Session>, finished_turn_id: &str) {
    timeout(Duration::from_secs(5), async {
        loop {
            let active_turn_id = sess
                .active_turn_context_and_cancellation_token()
                .await
                .map(|(turn, _)| turn.sub_id.clone());
            if active_turn_id.as_deref().is_some_and(|id| id != finished_turn_id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("queued input should start the next turn");
}

#[tokio::test]
async fn queued_input_is_consumed_once_after_completed_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        CompletesImmediatelyTask,
    )
    .await;
    sess.queue_user_input_for_next_turn(queued_text("queued"), None)
        .await
        .expect("queue user input");

    wait_for_new_active_turn(&sess, &tc.sub_id).await;
    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "queue must be empty once the next turn consumes it"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn queued_input_is_consumed_once_after_cancelled_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;
    sess.queue_user_input_for_next_turn(queued_text("queued"), None)
        .await
        .expect("queue user input");

    sess.abort_all_tasks(TurnAbortReason::Cancelled).await;
    wait_for_new_active_turn(&sess, &tc.sub_id).await;
    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "cancelling the turn must still consume the queued input exactly once"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

/// Fails immediately so the turn's terminal `failed` path runs.
struct FailsImmediatelyTask;

impl SessionTask for FailsImmediatelyTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }

    fn span_name(&self) -> &'static str {
        "session_task.fails_immediately"
    }

    async fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        _cancellation_token: CancellationToken,
    ) -> Option<String> {
        session
            .clone_session()
            .send_event(
                ctx.as_ref(),
                EventMsg::Error(protocol::protocol::ErrorEvent {
                    message: "forced failure".to_string(),
                    codex_error_info: Some(protocol::protocol::ErrorInfo::BadRequest),
                }),
            )
            .await;
        None
    }
}

#[tokio::test]
async fn queued_input_is_consumed_once_after_failed_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        FailsImmediatelyTask,
    )
    .await;
    sess.queue_user_input_for_next_turn(queued_text("queued"), None)
        .await
        .expect("queue user input");

    wait_for_new_active_turn(&sess, &tc.sub_id).await;
    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "failed turn must still consume the queued input exactly once"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guardian_auto_review_interrupts_after_three_consecutive_denials() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "trigger guardian denials".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(Arc::clone(&tc), input, GuardianDeniedApprovalTask)
        .await;

    let mut observed = Vec::new();
    let aborted = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::TurnAborted(event) = &event.msg {
                let event = event.clone();
                observed.push(EventMsg::TurnAborted(event.clone()));
                break event;
            }
            observed.push(event.msg);
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "guardian denial circuit breaker should interrupt the turn; observed events: {observed:?}"
        )
    });
    assert_eq!(aborted.reason, TurnAbortReason::Cancelled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guardian_helper_review_interrupts_after_three_consecutive_denials() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "keep turn active for helper reviews".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let session_for_review = Arc::clone(&sess);
    let turn_for_review = Arc::clone(&tc);
    let turn_id = tc.sub_id.clone();
    let review_thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("helper review runtime");
        runtime.block_on(async move {
            for _ in 0..3 {
                crate::session::session::approval_review_runtime_impl::record_guardian_denial_for_test(
                    &session_for_review,
                    &turn_for_review,
                    &turn_id,
                )
                .await;
            }
        });
    });
    review_thread.join().expect("helper review thread");

    let mut observed = Vec::new();
    let aborted = timeout(StdDuration::from_secs(5), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::TurnAborted(event) = &event.msg {
                let event = event.clone();
                observed.push(EventMsg::TurnAborted(event.clone()));
                break event;
            }
            observed.push(event.msg);
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "helper review circuit breaker should interrupt the turn; observed events: {observed:?}"
        )
    });
    assert_eq!(aborted.reason, TurnAbortReason::Cancelled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[test_log::test]
async fn abort_regular_task_emits_turn_aborted_only() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;

    // Interrupts persist a model-visible `<turn_aborted>` marker into history, but there is no
    // separate client-visible event for that marker (only `EventMsg::TurnAborted`).
    // Sealing the aborted turn also emits a cache-usage `TokenCount` checkpoint, which is a
    // separate fact and not a turn lifecycle signal; skip it while waiting for the abort.
    let evt = recv_until_turn_aborted(&rx).await;
    match evt.msg {
        EventMsg::TurnAborted(e) => assert_eq!(TurnAbortReason::Interrupted, e.reason),
        other => panic!("unexpected event: {other:?}"),
    }
    // No extra events should be emitted after an abort.
    assert!(rx.try_recv().is_err());
}

/// Receives events until the turn abort signal, skipping cache-usage `TokenCount`
/// checkpoints that `seal_cache_turn` emits while aborting the active turn.
async fn recv_until_turn_aborted(rx: &async_channel::Receiver<Event>) -> Event {
    loop {
        let evt = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("timeout waiting for event")
            .expect("event");
        if matches!(
            &evt.msg,
            EventMsg::TokenCount(event) if event.info.is_none() && event.cache_usage.is_some()
        ) {
            continue;
        }
        return evt;
    }
}

#[tokio::test]
async fn abort_gracefully_emits_turn_aborted_only() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;

    // Even if tasks handle cancellation gracefully, interrupts still result in `TurnAborted`
    // being the only client-visible signal.
    let evt = recv_until_turn_aborted(&rx).await;
    match evt.msg {
        EventMsg::TurnAborted(e) => assert_eq!(TurnAbortReason::Interrupted, e.reason),
        other => panic!("unexpected event: {other:?}"),
    }
    // No extra events should be emitted after an abort.
    assert!(rx.try_recv().is_err());
}

async fn recv_pending_input_lifecycle_event(rx: &async_channel::Receiver<Event>) -> Event {
    loop {
        let event = timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("expected pending input lifecycle event")
            .expect("channel open");
        if matches!(&event.msg, EventMsg::ThreadContextUsageUpdated(_)) {
            continue;
        }
        assert!(
            !matches!(&event.msg, EventMsg::RawResponseItem(_)),
            "pending input lifecycle should not emit raw response items"
        );
        return event;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn task_finish_emits_turn_item_lifecycle_for_leftover_pending_user_input() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    while rx.try_recv().is_ok() {}

    sess.inject_hook_inspectable_items(vec![ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    }])
    .await
    .expect("inject pending input into active turn");

    sess.on_task_finished(Arc::clone(&tc), /*last_agent_message*/ None)
        .await;

    let history = sess.clone_history().await;
    let expected = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    };
    assert!(
        history.raw_items().iter().any(|item| item == &expected),
        "expected pending input to be persisted into history on turn completion"
    );

    let first = recv_pending_input_lifecycle_event(&rx).await;
    assert!(matches!(
        first.msg,
        EventMsg::ItemStarted(ItemStartedEvent {
            item: TurnItem::UserMessage(UserMessageItem { content, .. }),
            ..
        }) if content == vec![UserInput::Text {
            text: "late pending input".to_string(),
            text_elements: Vec::new(),
        }]
    ));

    let second = recv_pending_input_lifecycle_event(&rx).await;
    assert!(matches!(
        second.msg,
        EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::UserMessage(UserMessageItem { content, .. }),
            ..
        }) if content == vec![UserInput::Text {
            text: "late pending input".to_string(),
            text_elements: Vec::new(),
        }]
    ));

    let third = recv_pending_input_lifecycle_event(&rx).await;
    assert!(matches!(
        third.msg,
        EventMsg::UserMessage(UserMessageEvent {
            message,
            images,
            text_elements,
            local_images,
            ..
        }) if message == "late pending input"
            && images == Some(Vec::new())
            && text_elements.is_empty()
            && local_images.is_empty()
    ));

    let fourth = recv_pending_input_lifecycle_event(&rx).await;
    assert!(matches!(
        fourth.msg,
        EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id,
            last_agent_message: None,
            time_to_first_token_ms: None,
            ..
        }) if turn_id == tc.sub_id
    ));
}

#[tokio::test]
async fn task_finish_restarts_turn_for_leftover_pending_user_input() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    sess.inject_hook_inspectable_items(vec![ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    }])
    .await
    .expect("inject pending input into active turn");

    sess.on_task_finished(Arc::clone(&tc), /*last_agent_message*/ None)
        .await;

    timeout(Duration::from_secs(5), async {
        loop {
            if sess
                .active_turn_context_and_cancellation_token()
                .await
                .is_some()
            {
                break;
            }
            let event = rx.recv().await.expect("event");
            if matches!(
                event.msg,
                EventMsg::TurnComplete(TurnCompleteEvent { turn_id, .. }) if turn_id != tc.sub_id
            ) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("late pending input should restart a follow-up turn");

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn terminal_handoff_clears_active_turn_without_auto_starting_leftover_input() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let queued_item = ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "continue after expected restart".to_string(),
        }],
        phase: None,
    };
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    sess.inject_hook_inspectable_items(vec![queued_item.clone()])
        .await
        .expect("inject pending input into active turn");
    sess.mark_current_turn_terminal_handoff().await;

    sess.on_task_finished(Arc::clone(&tc), /*last_agent_message*/ None)
        .await;
    tokio::task::yield_now().await;

    assert!(sess.active_turn.lock().await.is_none());
    assert!(
        sess.clone_history()
            .await
            .raw_items()
            .contains(&queued_item.clone().into()),
        "leftover input should remain in persisted model history for restart recovery"
    );

    let next_turn = sess.new_default_turn().await.expect("default turn context");
    sess.spawn_task(
        Arc::clone(&next_turn),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    assert_eq!(
        sess.active_turn_context_and_cancellation_token()
            .await
            .map(|(turn, _)| turn.sub_id.clone()),
        Some(next_turn.sub_id.clone())
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn task_finish_prioritizes_thread_pending_work_without_losing_leftover_input() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    sess.queue_response_items_for_next_turn(vec![PendingInputItem::from(
        ResponseInputItem::Message {
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "queued next turn work".to_string(),
            }],
            phase: None,
        },
    )])
    .await;

    sess.inject_hook_inspectable_items(vec![ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    }])
    .await
    .expect("inject pending input into active turn");

    sess.on_task_finished(Arc::clone(&tc), /*last_agent_message*/ None)
        .await;

    let history = sess.clone_history().await;
    let expected = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    };
    assert!(
        history.raw_items().iter().any(|item| item == &expected),
        "expected leftover pending input to be persisted before the follow-up turn starts"
    );

    timeout(Duration::from_secs(5), async {
        loop {
            if sess
                .active_turn_context_and_cancellation_token()
                .await
                .is_some()
            {
                break;
            }
            let event = rx.recv().await.expect("event");
            if matches!(
                event.msg,
                EventMsg::TurnComplete(TurnCompleteEvent { turn_id, .. }) if turn_id != tc.sub_id
            ) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("thread-level pending work should restart a follow-up turn");

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_task_continues_pending_input_with_regularized_metadata() {
    #[derive(Clone)]
    struct CompactContinuationProbeTask {
        started_tx: Arc<tokio::sync::Mutex<Option<oneshot::Sender<()>>>>,
        continue_rx: Arc<tokio::sync::Mutex<Option<oneshot::Receiver<()>>>>,
        observed_regular_phase: Arc<tokio::sync::Mutex<bool>>,
        drained_inputs: Arc<tokio::sync::Mutex<Vec<PendingInputItem>>>,
    }

    impl SessionTask for CompactContinuationProbeTask {
        fn kind(&self) -> TaskKind {
            TaskKind::Compact
        }

        fn span_name(&self) -> &'static str {
            "session_task.compact_probe"
        }

        async fn run(
            self: Arc<Self>,
            session: Arc<SessionTaskContext>,
            ctx: Arc<TurnContext>,
            _input: Vec<UserInput>,
            cancellation_token: CancellationToken,
        ) -> Option<String> {
            if let Some(tx) = self.started_tx.lock().await.take() {
                let _ = tx.send(());
            }
            let continue_rx = { self.continue_rx.lock().await.take() };
            if let Some(rx) = continue_rx {
                let _ = rx.await;
            }

            let observed_regular_phase = Arc::clone(&self.observed_regular_phase);
            let drained_inputs = Arc::clone(&self.drained_inputs);
            crate::tasks::compact::continue_compact_turn_after_success(
                session,
                ctx,
                cancellation_token,
                move |sess, ctx, _turn_extension_data, _cancellation_token| {
                    let observed_regular_phase = Arc::clone(&observed_regular_phase);
                    let drained_inputs = Arc::clone(&drained_inputs);
                    async move {
                        let regular_phase = {
                            let active = sess.active_turn.lock().await;
                            let active_turn = active
                                .as_ref()
                                .expect("active turn should exist during compact continuation");
                            let (sub_id, task) =
                                active_turn.tasks.first().expect("active task should exist");
                            *sub_id == ctx.sub_id
                                && task.kind == TaskKind::Regular
                                && task.records_turn_token_usage_on_span
                        };
                        *observed_regular_phase.lock().await = regular_phase;
                        *drained_inputs.lock().await = sess.get_pending_input().await;
                        Some("continued".to_string())
                    }
                },
            )
            .await
        }
    }

    // `spawn_task` acquires a runtime restart permit from the agent control, and
    // the default test control's manager is already dropped. Give the fixture a
    // live manager so the probe task actually starts.
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let config = build_test_config(codex_home.path()).await;
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("Test API Key"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        codex_home.path().to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let (sess, tc, rx) = make_session_and_context_with_auth_config_home_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        codex_home.path(),
        Some(manager.agent_control()),
        |_config| {},
    )
    .await;
    let (started_tx, started_rx) = oneshot::channel();
    let (continue_tx, continue_rx) = oneshot::channel();
    let observed_regular_phase = Arc::new(tokio::sync::Mutex::new(false));
    let drained_inputs = Arc::new(tokio::sync::Mutex::new(Vec::new()));

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        CompactContinuationProbeTask {
            started_tx: Arc::new(tokio::sync::Mutex::new(Some(started_tx))),
            continue_rx: Arc::new(tokio::sync::Mutex::new(Some(continue_rx))),
            observed_regular_phase: Arc::clone(&observed_regular_phase),
            drained_inputs: Arc::clone(&drained_inputs),
        },
    )
    .await;

    started_rx
        .await
        .expect("probe compact task should signal that it has started");

    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "compact mailbox continuation".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    sess.enqueue_mailbox_communication(communication.clone())
        .await;

    continue_tx
        .send(())
        .expect("probe compact task should still be waiting for continuation");

    let completed = timeout(Duration::from_secs(5), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::TurnComplete(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("compact continuation probe should complete the same turn");

    assert_eq!(completed.turn_id, tc.sub_id);
    assert!(
        *observed_regular_phase.lock().await,
        "compact continuation should switch the active task metadata to regular before draining pending input"
    );
    assert_eq!(
        *drained_inputs.lock().await,
        vec![PendingInputItem::from(communication)],
        "compact continuation should consume the pending mailbox input within the same turn"
    );
    timeout(Duration::from_secs(5), async {
        loop {
            if sess.active_turn.lock().await.is_none() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("compact continuation probe should eventually clear the active turn");
}

#[tokio::test]
async fn trigger_turn_mailbox_input_starts_idle_turn() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;

    crate::session::handlers::inter_agent_communication(
        &sess,
        "idle-trigger-turn".to_string(),
        InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("worker path should parse"),
            AgentPath::root(),
            Vec::new(),
            "wake idle turn".to_string(),
            protocol::protocol::InterAgentOperation::Unknown,
        )
        .with_trigger_turn(true),
    )
    .await;

    timeout(Duration::from_secs(2), async {
        loop {
            if sess
                .active_turn_context_and_cancellation_token()
                .await
                .is_some()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("trigger-turn mailbox input should start an idle turn");

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn explicit_record_conversation_items_emits_event_driven_tool_display_event() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let trigger = EventDrivenToolTrigger {
        tool: "fs_subscribe".to_string(),
        title: "File watch triggered".to_string(),
        text: "build.log changed".to_string(),
    };

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::EventDrivenTool {
            id: Some("typed-event-driven-tool".to_string()),
            trigger: trigger.clone(),
        }],
    )
    .await;

    let completed = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::EventDrivenToolCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected item completed event");

    assert_eq!(completed.thread_id, sess.conversation_id);
    assert_eq!(completed.turn_id, tc.sub_id);
    assert!(completed.completed_at_ms > 0);
    assert_eq!(completed.id, "typed-event-driven-tool");
    assert_eq!(completed.trigger, trigger);
}

#[tokio::test]
async fn explicit_record_conversation_items_emits_command_wait_display_event() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::CommandWait {
            id: None,
            command_id: "cmd-1".to_string(),
            status: protocol::models::CommandWaitStatus::Completed,
            notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
            exit_code: Some(0),
            wall_time_seconds: 1.25,
            wait_timeout_ms: 250,
            created_at_ms: 1234,
        }],
    )
    .await;

    let completed = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::CommandWaitCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected response item completed event");

    assert_eq!(completed.thread_id, sess.conversation_id);
    assert_eq!(completed.turn_id, tc.sub_id);
    assert!(completed.lifecycle_at_ms > 0);
    assert_eq!(completed.id.starts_with("response-item-"), true);
    assert_eq!(completed.command_id, "cmd-1");
    assert_eq!(
        completed.status,
        protocol::models::CommandWaitStatus::Completed
    );
    assert_eq!(
        completed.notification,
        Some(protocol::models::CommandWaitNotificationKind::Exit)
    );
    assert_eq!(completed.exit_code, Some(0));
    assert_eq!(completed.wall_time_seconds, 1.25);
    assert_eq!(completed.wait_timeout_ms, 250);
    assert_eq!(completed.created_at_ms, 1234);
}

#[tokio::test]
async fn command_execution_notification_display_is_not_recorded_as_conversation_item() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::CommandExecutionNotification {
            id: Some("cmd-1:notification:exit".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command cmd-1 has exited with code 0.".to_string(),
            output: Some("cargo test: 1 passed\n".to_string()),
            exit_code: Some(0),
            created_at_ms: 1234,
        }],
    )
    .await;

    assert!(
        !sess
            .clone_history()
            .await
            .raw_items()
            .iter()
            .any(|item| matches!(item, ResponseItem::CommandExecutionNotification { .. })),
        "command execution notification should remain display-only"
    );

    let completed = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::CommandExecutionNotificationCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected command notification display event");

    assert_eq!(completed.command_item_id, "cmd-1");
    assert_eq!(
        completed.kind,
        protocol::models::CommandExecutionNotificationKind::Exit
    );
}

#[tokio::test]
async fn record_conversation_items_does_not_emit_item_completed_for_structured_response_item() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let trigger = EventDrivenToolTrigger {
        tool: "fs_subscribe".to_string(),
        title: "File watch triggered".to_string(),
        text: "build.log changed".to_string(),
    };

    sess.record_conversation_items(
        &tc,
        &[ResponseItem::EventDrivenTool {
            id: Some("typed-event-driven-tool".to_string()),
            trigger,
        }],
    )
    .await;

    let completed = tokio::time::timeout(Duration::from_millis(200), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::ItemCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await;

    assert!(
        completed.is_err(),
        "plain conversation recording should not emit a structured completed item"
    );
}

#[tokio::test]
async fn record_response_item_emits_item_completed_for_hook_prompt() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let hook_prompt_message = build_hook_prompt_message(&[HookPromptFragment::from_single_hook(
        "Retry with the requested change.",
        "hook-run-1",
    )])
    .expect("hook prompt message");

    sess.record_response_item_and_emit_turn_item(&tc, hook_prompt_message)
        .await;

    let completed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::ItemCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected item completed event");

    let TurnItem::HookPrompt(item) = completed.item else {
        panic!("expected HookPrompt item");
    };
    assert_eq!(
        item.fragments,
        vec![HookPromptFragment {
            text: "Retry with the requested change.".to_string(),
            hook_run_id: "hook-run-1".to_string(),
        }]
    );
}

#[tokio::test]
async fn explicit_record_conversation_items_emits_event_command_display_event() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let event = EventCommandEvent {
        subscription_id: "sub-command".to_string(),
        kind: EventCommandEventKind::Output,
        label: Some("build log".to_string()),
        command: "tail -f /tmp/build.log".to_string(),
        cwd: Some("/repo".to_string()),
        line: Some("done".to_string()),
        sequence: Some(1),
        exit_code: None,
        signal: None,
        message: None,
        truncated: false,
        created_at: 1,
    };

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::EventCommandEvent {
            id: Some("typed-event-command".to_string()),
            event: event.clone(),
        }],
    )
    .await;

    let completed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::EventCommandEventCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected item completed event");

    assert_eq!(completed.id, "typed-event-command");
    assert_eq!(completed.event, event);
}

#[tokio::test]
async fn explicit_record_conversation_items_emits_inter_agent_display_event() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false);

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::InterAgentCommunication {
            id: Some("typed-collab".to_string()),
            communication: communication.clone(),
        }],
    )
    .await;

    let completed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::InterAgentCommunicationCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("expected response item completed event");

    assert_eq!(completed.id, "typed-collab");
    assert_eq!(completed.communication, communication);
}

#[tokio::test]
async fn explicit_record_conversation_items_ignores_unknown_collab_message() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "raw update".to_string(),
        InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);

    sess.record_model_items_and_emit_display_events(
        &tc,
        &[ResponseItem::InterAgentCommunication {
            id: Some("typed-unknown-collab".to_string()),
            communication,
        }],
    )
    .await;

    let completed = tokio::time::timeout(Duration::from_millis(200), async {
        loop {
            let event = rx.recv().await.expect("event");
            if let EventMsg::ItemCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await;

    assert!(
        completed.is_err(),
        "unknown collab communication should not emit a structured completed item"
    );
}

#[tokio::test]
async fn steer_input_returns_active_turn_id() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    let steer_input = vec![UserInput::Text {
        text: "steer".to_string(),
        text_elements: Vec::new(),
    }];
    let turn_id = sess
        .steer_input(
            steer_input,
            Some(&tc.sub_id),
            /*responsesapi_client_metadata*/ None,
        )
        .await
        .expect("steering with matching expected turn id should succeed");

    assert_eq!(turn_id, tc.sub_id);
    assert!(sess.has_pending_input().await);
}

fn queued_text(text: &str) -> Vec<UserInput> {
    vec![UserInput::Text {
        text: text.to_string(),
        text_elements: Vec::new(),
    }]
}

#[tokio::test]
async fn queue_user_input_returns_owning_turn_and_stays_unconsumed() {
    // Queuing behind an active turn must report that active turn as the owning
    // turn (the id the app-server returns in the `thread/input` response) while
    // leaving the input unconsumed until the next turn.
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    let owning_turn_id = sess
        .queue_user_input_for_next_turn(queued_text("queued"), None)
        .await
        .expect("queue user input");
    assert_eq!(
        owning_turn_id, tc.sub_id,
        "queueing behind an active turn must report that turn as the owner"
    );
    assert_eq!(
        sess.queued_user_input_summaries().await.len(),
        1,
        "the queued input must stay unconsumed until the next turn"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn queue_user_input_for_next_turn_projects_id_preview_and_time() {
    // Queue while a turn is active so the input stays pending for the next
    // turn. Queueing with no active turn instead admits a turn immediately and
    // the new turn consumes the queue (covered by
    // `queue_user_input_without_active_turn_starts_one_and_consumes_queue`).
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_millis() as i64;

    sess.queue_user_input_for_next_turn(queued_text("first line\nsecond line"), None)
        .await
        .expect("queue user input");

    let summaries = sess.queued_user_input_summaries().await;
    assert_eq!(summaries.len(), 1, "one queued user message");
    let summary = &summaries[0];
    assert!(!summary.id.is_empty(), "queued input needs a stable id");
    assert_eq!(summary.preview, "first line", "preview is the first line");
    assert!(
        summary.queued_at_ms >= before,
        "queued_at_ms must be the enqueue time"
    );
    // Tear down without a `Cancelled` abort: that reason would immediately
    // admit a new turn to drain the queue we just asserted on.
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn queue_user_input_preview_is_capped_by_backend() {
    // Keep an active turn so the queued input is not immediately consumed; this
    // asserts the backend's own preview cap, not the admission path.
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    let long = "x".repeat(500);
    sess.queue_user_input_for_next_turn(queued_text(&long), None)
        .await
        .expect("queue user input");

    let summaries = sess.queued_user_input_summaries().await;
    assert_eq!(summaries[0].preview.chars().count(), 200);
    // `Replaced` (not `Cancelled`) so the teardown cannot admit a new turn to
    // drain the queued input we just asserted on.
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn queue_user_input_rejects_a_stale_expected_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    let error = sess
        .queue_user_input_for_next_turn(queued_text("queued"), Some("stale-turn"))
        .await
        .expect_err("a stale expected turn must be rejected");
    assert!(matches!(error, SteerInputError::ExpectedTurnMismatch { .. }));
    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "rejected queueing must not add an item"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn queue_user_input_without_active_turn_starts_one_and_consumes_queue() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    sess.queue_user_input_for_next_turn(queued_text("queued while idle"), None)
        .await
        .expect("queue user input");

    assert!(
        sess.active_turn.lock().await.is_some(),
        "idle queueing must admit a turn immediately"
    );
    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "the new turn must consume the queued input"
    );
    sess.abort_all_tasks(TurnAbortReason::Cancelled).await;
}

#[tokio::test]
async fn queued_user_input_projection_never_reports_steered_input() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        queued_text("initial request"),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    sess.steer_input(queued_text("steered"), Some(&tc.sub_id), None)
        .await
        .expect("steer the active turn");

    assert!(
        sess.queued_user_input_summaries().await.is_empty(),
        "steered input belongs to the active turn, not the next-turn queue"
    );
}

#[tokio::test]
async fn steer_input_keeps_typed_annotation_with_model_visible_prompt() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    sess.start_task(
        Arc::clone(&tc),
        vec![UserInput::Text {
            text: "initial request".to_string(),
            text_elements: Vec::new(),
        }],
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    let annotation = UserInput::ConversationAnnotation {
        id: "annotation-1".to_string(),
        destination_thread_id: "thread-1".to_string(),
        source: protocol::user_input::ConversationAnnotationSource::AppDom {
            surface: "morpheus_app".to_string(),
        },
        comment: "Keep this annotation typed.".to_string(),
        selections: Vec::new(),
    };
    sess.steer_input(vec![annotation.clone()], Some(&tc.sub_id), None)
        .await
        .expect("typed annotation should steer the active turn");

    let pending = sess.get_pending_input().await;
    let [
        PendingInputItem::UserMessage {
            content,
            response_item,
            model_input_provenance,
            ..
        },
    ] = pending.as_slice()
    else {
        panic!("expected a typed pending user message, got {pending:?}");
    };
    assert_eq!(content, std::slice::from_ref(&annotation));
    assert!(
        response_input_text(std::slice::from_ref(response_item))
            .contains("Conversation annotation"),
        "provider input should retain the canonical annotation prompt"
    );
    assert_eq!(model_input_provenance.segments.len(), 1);
    let protocol::models::ContentItem::InputText { text } =
        &model_input_provenance.segments[0].content[0]
    else {
        panic!("expected annotation provenance text");
    };
    assert!(
        response_input_text(std::slice::from_ref(response_item)).contains(text),
        "steer provenance must be a segment of the exact queued provider item"
    );

    for pending_input_item in pending {
        match hooks::inspect_pending_input(sess.as_ref(), tc.as_ref(), pending_input_item).await {
            hooks::PendingInputHookDisposition::Accepted(pending_input) => {
                hooks::record_pending_input(sess.as_ref(), tc.as_ref(), *pending_input).await;
            }
            hooks::PendingInputHookDisposition::Blocked { .. } => {
                panic!("typed annotation should not be blocked")
            }
        }
    }

    let completed = timeout(Duration::from_secs(2), async {
        loop {
            if let EventMsg::ItemCompleted(completed) =
                rx.recv().await.expect("item completed event").msg
            {
                break completed;
            }
        }
    })
    .await
    .expect("typed annotation completion should be emitted");
    assert!(matches!(
        completed.item,
        TurnItem::UserMessage(UserMessageItem { content, .. })
            if content == vec![annotation]
    ));

    let history = sess.clone_history().await;
    assert!(
        response_input_text(history.raw_items()).contains("Conversation annotation"),
        "model-visible history should retain the canonical annotation prompt"
    );
}

#[tokio::test]
async fn prepend_pending_input_keeps_older_tail_ahead_of_newer_input() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "hello".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    let blocked = ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "blocked queued prompt".to_string(),
        }],
        phase: None,
    };
    let later = ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "later queued prompt".to_string(),
        }],
        phase: None,
    };
    let newer = ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "newer queued prompt".to_string(),
        }],
        phase: None,
    };

    sess.inject_hook_inspectable_items(vec![blocked.clone(), later.clone()])
        .await
        .expect("inject initial pending input into active turn");

    let drained = sess.get_pending_input().await;
    assert_eq!(
        drained,
        vec![
            PendingInputItem::from(blocked),
            PendingInputItem::from(later.clone()),
        ]
    );

    sess.inject_hook_inspectable_items(vec![newer.clone()])
        .await
        .expect("inject newer pending input into active turn");

    let mut drained_iter = drained.into_iter();
    let _blocked = drained_iter.next().expect("blocked prompt should exist");
    sess.prepend_pending_input(drained_iter.collect())
        .await
        .expect("requeue later pending input at the front of the queue");

    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(later), PendingInputItem::from(newer)]
    );
}

#[tokio::test]
async fn queued_response_items_for_next_turn_move_into_next_active_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let queued_item = ResponseInputItem::Message {
        role: "assistant".to_string(),
        content: vec![ContentItem::InputText {
            text: "queued before wake".to_string(),
        }],
        phase: None,
    };

    sess.queue_response_items_for_next_turn(vec![PendingInputItem::from(queued_item.clone())])
        .await;

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(queued_item)]
    );
}

#[tokio::test]
async fn idle_interrupt_does_not_wake_queued_next_turn_items() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    let queued_item = ResponseInputItem::Message {
        role: "assistant".to_string(),
        content: vec![ContentItem::InputText {
            text: "queued before interrupt".to_string(),
        }],
        phase: None,
    };

    sess.queue_response_items_for_next_turn(vec![PendingInputItem::from(queued_item)])
        .await;

    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;

    assert!(sess.active_turn.lock().await.is_none());
    assert!(sess.has_queued_response_items_for_next_turn().await);
}

#[tokio::test]
async fn abort_empty_active_turn_preserves_pending_input() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    let pending_item = ResponseInputItem::Message {
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "late pending input".to_string(),
        }],
        phase: None,
    };
    let turn_state = {
        let mut active = sess.active_turn.lock().await;
        let active_turn = active.get_or_insert_with(ActiveTurn::default);
        Arc::clone(&active_turn.turn_state)
    };
    turn_state
        .lock()
        .await
        .push_pending_input(PendingInputItem::from(pending_item.clone()));

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    assert!(sess.active_turn.lock().await.is_none());
    assert_eq!(
        turn_state.lock().await.take_pending_input(),
        vec![PendingInputItem::from(pending_item)]
    );
}

#[tokio::test]
async fn interrupt_accounts_active_goal_before_pausing() -> anyhow::Result<()> {
    let (sess, tc, _rx, _codex_home) = make_goal_session_and_context_with_rx().await;
    GoalService
        .create_thread_goal(
            sess.as_ref(),
            tc.as_ref(),
            "Keep improving the benchmark".to_string(),
            None,
        )
        .await
        .map_err(anyhow::Error::msg)?;

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    set_total_token_usage(&sess, post_goal_token_usage()).await;

    // A user Stop is `Cancelled`; only that pauses the active goal.
    sess.abort_all_tasks(TurnAbortReason::Cancelled).await;

    let goal = GoalService
        .get_thread_goal(sess.as_ref())
        .await
        .map_err(anyhow::Error::msg)?
        .expect("goal should remain persisted after interrupt");
    assert_eq!(protocol::protocol::ThreadGoalStatus::Paused, goal.status);
    assert_eq!(70, goal.tokens_used);

    assert!(sess.active_turn.lock().await.is_none());

    Ok(())
}

#[test]
fn active_goal_continuation_runs_again_after_no_tool_turn() {
    run_with_runtime_stack(|| async {
        if let Err(err) = active_goal_continuation_runs_again_after_no_tool_turn_inner().await {
            panic!("{err:?}");
        }
    });
}

async fn active_goal_continuation_runs_again_after_no_tool_turn_inner() -> anyhow::Result<()> {
    let server = start_mock_server().await;
    let mut builder = test_codex().with_config(|config| {
        config
            .features
            .enable(Feature::Goals)
            .expect("goal mode should be enableable in tests");
    });
    let test = builder.build(&server).await?;
    let responses = mount_sse_sequence(
        &server,
        vec![
            sse(vec![
                ev_response_created("resp-1"),
                ev_function_call(
                    "call-create-goal",
                    "create_goal",
                    r#"{"objective":"write a benchmark note"}"#,
                ),
                ev_completed("resp-1"),
            ]),
            sse(vec![
                ev_assistant_message("msg-1", "Draft ready."),
                ev_completed("resp-2"),
            ]),
            sse(vec![
                ev_assistant_message("msg-2", "I am still working on the benchmark note."),
                ev_completed("resp-3"),
            ]),
            sse(vec![
                ev_response_created("resp-4"),
                ev_function_call(
                    "call-complete-goal",
                    "update_goal",
                    r#"{"status":"complete"}"#,
                ),
                ev_completed("resp-4"),
            ]),
            sse(vec![
                ev_assistant_message("msg-3", "Goal complete."),
                ev_completed("resp-5"),
            ]),
        ],
    )
    .await;

    test.codex
        .submit(Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "write a benchmark note".into(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        })
        .await?;
    let mut completed_turns = 0;
    tokio::time::timeout(std::time::Duration::from_secs(120), async {
        loop {
            let event = test.codex.next_event().await?;
            if matches!(event.msg, EventMsg::TurnComplete(_)) {
                completed_turns += 1;
                if completed_turns == 3 {
                    return anyhow::Ok(());
                }
            }
        }
    })
    .await??;

    let continuation_request = responses
        .requests()
        .into_iter()
        .find(|request| request.body_contains_text("<goal_context>"))
        .expect("expected a goal continuation request");
    let body = continuation_request.body_json();
    let goal_context_message = body["input"]
        .as_array()
        .expect("input should be an array")
        .iter()
        .find(|item| item.to_string().contains("<goal_context>"))
        .expect("goal context message should be present");
    assert_eq!(goal_context_message["role"].as_str(), Some("user"));
    assert!(
        goal_context_message
            .to_string()
            .contains("Continue working toward the active thread goal.")
    );

    Ok(())
}

async fn set_total_token_usage(sess: &Session, total_token_usage: TokenUsage) {
    let mut state = sess.state.lock().await;
    state.set_token_info(Some(TokenUsageInfo {
        total_token_usage,
        last_token_usage: TokenUsage::default(),
        model_context_window: None,
    }));
}

fn post_goal_token_usage() -> TokenUsage {
    TokenUsage {
        input_tokens: 50,
        cached_input_tokens: 10,
        output_tokens: 30,
        reasoning_output_tokens: 5,
        total_tokens: 75,
    }
}

async fn goal_test_state_db(sess: &Session) -> anyhow::Result<crate::StateDbHandle> {
    if let Some(state_db) = sess.state_db() {
        return Ok(state_db);
    }
    let config = sess.get_config().await;
    state::StateRuntime::init(config.sqlite_home.clone(), config.model_provider_id.clone())
        .await
        .map(|state_db| state_db as crate::StateDbHandle)
}

#[tokio::test]
async fn budget_limited_accounting_steers_active_turn_without_aborting() -> anyhow::Result<()> {
    let (sess, tc, rx, _codex_home) = make_goal_session_and_context_with_rx().await;
    GoalService
        .create_thread_goal(
            sess.as_ref(),
            tc.as_ref(),
            "Keep improving the benchmark".to_string(),
            Some(10),
        )
        .await
        .map_err(anyhow::Error::msg)?;
    GoalService
        .begin_turn_goal_accounting(sess.as_ref(), tc.as_ref(), TokenUsage::default())
        .await
        .map_err(anyhow::Error::msg)?;
    // The shared fixture now owns a live thread manager, so creating the goal
    // above may already have reserved a goal-continuation turn. Use spawn_task
    // (which replaces any such turn) to deterministically start this fixture
    // task before exercising budget-limit steering.
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    assert!(sess.active_turn.lock().await.as_ref().is_some_and(|turn| !turn.tasks.is_empty()));
    while rx.try_recv().is_ok() {}

    set_total_token_usage(
        &sess,
        TokenUsage {
            input_tokens: 20,
            cached_input_tokens: 0,
            output_tokens: 5,
            reasoning_output_tokens: 0,
            total_tokens: 25,
        },
    )
    .await;

    GoalService
        .account_non_goal_tool_completed(sess.as_ref(), tc.as_ref(), "exec_command")
        .await
        .map_err(anyhow::Error::msg)?;

    let pending_input = sess.get_pending_input().await;
    let [PendingInputItem::GoalContext(ResponseItem::Message { role, content, .. })] =
        pending_input.as_slice()
    else {
        panic!("expected one budget-limit steering message, got {pending_input:#?}");
    };
    assert_eq!("user", role);
    let [ContentItem::InputText { text }] = content.as_slice() else {
        panic!("expected one text span in budget-limit steering message, got {content:#?}");
    };
    assert!(text.starts_with("<goal_context>"));
    assert!(text.trim_end().ends_with("</goal_context>"));
    assert!(text.contains("budget_limited"));
    assert!(text.to_lowercase().contains("wrap up this turn soon"));
    assert!(sess.active_turn.lock().await.is_some());
    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(event.msg, EventMsg::TurnAborted(_)),
            "budget limit should steer the active turn instead of aborting it"
        );
    }

    let state_db = goal_test_state_db(sess.as_ref()).await?;
    let goal = state_db
        .get_thread_goal(sess.conversation_id)
        .await?
        .expect("goal should remain persisted after accounting");
    assert_eq!(state_api::ThreadGoalStatus::BudgetLimited, goal.status);
    assert_eq!(25, goal.tokens_used);

    set_total_token_usage(
        &sess,
        TokenUsage {
            input_tokens: 30,
            cached_input_tokens: 0,
            output_tokens: 10,
            reasoning_output_tokens: 0,
            total_tokens: 40,
        },
    )
    .await;
    GoalService
        .account_goal_mutation_completed(sess.as_ref(), tc.as_ref())
        .await
        .map_err(anyhow::Error::msg)?;

    let goal = state_db
        .get_thread_goal(sess.conversation_id)
        .await?
        .expect("goal should remain persisted after follow-up accounting");
    assert_eq!(state_api::ThreadGoalStatus::BudgetLimited, goal.status);
    assert_eq!(40, goal.tokens_used);

    sess.abort_all_tasks(TurnAbortReason::Interrupted).await;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_goal_mutation_accounts_active_turn_before_status_change() -> anyhow::Result<()> {
    let (sess, tc, _rx, _codex_home) = make_goal_session_and_context_with_rx().await;
    GoalService
        .create_thread_goal(
            sess.as_ref(),
            tc.as_ref(),
            "Keep improving the benchmark".to_string(),
            None,
        )
        .await
        .map_err(anyhow::Error::msg)?;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    set_total_token_usage(&sess, post_goal_token_usage()).await;

    GoalService
        .prepare_external_goal_mutation(sess.as_ref())
        .await
        .map_err(anyhow::Error::msg)?;

    let state_db = goal_test_state_db(sess.as_ref()).await?;
    let goal = state_db
        .get_thread_goal(sess.conversation_id)
        .await?
        .expect("goal should remain persisted");
    assert_eq!(70, goal.tokens_used);

    let previous_goal = goal.clone();
    let goal_id = goal.goal_id.clone();
    let updated_goal = state_db
        .update_thread_goal(
            sess.conversation_id,
            state_api::ThreadGoalUpdate {
                objective: None,
                status: Some(state_api::ThreadGoalStatus::Complete),
                token_budget: None,
                expected_goal_id: Some(goal_id),
            },
        )
        .await?
        .expect("goal status update should succeed");
    GoalService
        .apply_external_goal_set(
            sess.as_ref(),
            ExternalGoalSet {
                goal: updated_goal,
                previous_status: ExternalGoalPreviousStatus::from(&previous_goal),
            },
        )
        .await
        .map_err(anyhow::Error::msg)?;

    assert!(sess.active_turn.lock().await.is_some());
    let goal = state_db
        .get_thread_goal(sess.conversation_id)
        .await?
        .expect("goal should remain persisted");
    assert_eq!(state_api::ThreadGoalStatus::Complete, goal.status);
    assert_eq!(70, goal.tokens_used);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_objective_change_steers_active_turn() -> anyhow::Result<()> {
    let (sess, tc, _rx, _codex_home) = make_goal_session_and_context_with_rx().await;
    // Exercise steering admission, not the absent fixture manager's permit.
    sess.start_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    assert!(sess.active_turn.lock().await.as_ref().is_some_and(|turn| !turn.tasks.is_empty()));

    let state_db = goal_test_state_db(sess.as_ref()).await?;
    let old_goal = state_db
        .replace_thread_goal(
            sess.conversation_id,
            "Keep improving the benchmark",
            state_api::ThreadGoalStatus::Active,
            /*token_budget*/ Some(10_000),
        )
        .await?;
    let new_goal = state_db
        .replace_thread_goal(
            sess.conversation_id,
            "Write a concise benchmark summary",
            state_api::ThreadGoalStatus::Active,
            /*token_budget*/ Some(10_000),
        )
        .await?;

    GoalService
        .apply_external_goal_set(
            sess.as_ref(),
            ExternalGoalSet {
                goal: new_goal,
                previous_status: ExternalGoalPreviousStatus::from(&old_goal),
            },
        )
        .await
        .map_err(anyhow::Error::msg)?;

    let pending_input = sess.get_pending_input().await;
    assert!(
        pending_input.iter().any(|item| {
            matches!(
                item,
                PendingInputItem::GoalContext(ResponseItem::Message { role, content, .. })
                    if role == "user"
                        && content.iter().any(|content| matches!(
                            content,
                            ContentItem::InputText { text }
                                if text.starts_with("<goal_context>")
                                    && text.trim_end().ends_with("</goal_context>")
                                    && text.contains("The active thread goal objective was edited")
                                    && text.contains("Write a concise benchmark summary")
                        ))
            )
        }),
        "expected objective-updated steering prompt in pending input: {pending_input:?}"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_active_goal_set_marks_current_turn_for_accounting() -> anyhow::Result<()> {
    let (sess, tc, _rx, _codex_home) = make_goal_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;
    set_total_token_usage(&sess, post_goal_token_usage()).await;

    let state_db = goal_test_state_db(sess.as_ref()).await?;
    let goal = state_db
        .replace_thread_goal(
            sess.conversation_id,
            "Keep improving the benchmark",
            state_api::ThreadGoalStatus::Active,
            /*token_budget*/ None,
        )
        .await?;
    GoalService
        .apply_external_goal_set(
            sess.as_ref(),
            ExternalGoalSet {
                goal,
                previous_status: ExternalGoalPreviousStatus::NewGoal,
            },
        )
        .await
        .map_err(anyhow::Error::msg)?;

    set_total_token_usage(
        &sess,
        TokenUsage {
            input_tokens: 65,
            cached_input_tokens: 10,
            output_tokens: 40,
            reasoning_output_tokens: 5,
            total_tokens: 110,
        },
    )
    .await;
    GoalService
        .account_non_goal_tool_completed(sess.as_ref(), tc.as_ref(), "exec_command")
        .await
        .map_err(anyhow::Error::msg)?;

    let goal = state_db
        .get_thread_goal(sess.conversation_id)
        .await?
        .expect("goal should remain persisted");
    assert_eq!(state_api::ThreadGoalStatus::Active, goal.status);
    assert_eq!(25, goal.tokens_used);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    Ok(())
}

#[test]
fn completed_goal_accounts_current_turn_tokens_before_tool_response() {
    run_with_runtime_stack(|| async {
        if let Err(err) =
            completed_goal_accounts_current_turn_tokens_before_tool_response_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn completed_goal_accounts_current_turn_tokens_before_tool_response_inner()
-> anyhow::Result<()> {
    let server = start_mock_server().await;
    let mut builder = test_codex().with_config(|config| {
        config
            .features
            .enable(Feature::Goals)
            .expect("goal mode should be enableable in tests");
    });
    let test = builder.build(&server).await?;
    let responses = mount_sse_sequence(
        &server,
        vec![
            sse(vec![
                ev_response_created("resp-1"),
                ev_function_call(
                    "call-create-goal",
                    "create_goal",
                    r#"{"objective":"write a report","token_budget":500}"#,
                ),
                ev_completed("resp-1"),
            ]),
            sse(vec![
                ev_response_created("resp-2"),
                ev_function_call(
                    "call-complete-goal",
                    "update_goal",
                    r#"{"status":"complete"}"#,
                ),
                ev_completed_with_tokens("resp-2", /*total_tokens*/ 580),
            ]),
            sse(vec![
                ev_assistant_message("msg-1", "Goal complete."),
                ev_completed("resp-3"),
            ]),
        ],
    )
    .await;

    test.codex
        .submit(Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "write a report".into(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        })
        .await?;

    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            let event = test.codex.next_event().await?;
            if matches!(event.msg, EventMsg::TurnComplete(_)) {
                return anyhow::Ok(());
            }
        }
    })
    .await??;

    let complete_output = responses
        .function_call_output_text("call-complete-goal")
        .expect("complete tool output should be sent to the model");
    let complete_output: serde_json::Value = serde_json::from_str(&complete_output)?;
    assert_eq!(complete_output["goal"]["tokensUsed"], 580);
    assert_eq!(complete_output["goal"]["status"], "complete");
    assert_eq!(complete_output["remainingTokens"], 0);
    assert_eq!(
        complete_output["completionBudgetReport"],
        "Goal achieved. Report final budget usage to the user: tokens used: 580 of 500."
    );
    let requests = responses.requests();
    let completion_followup_request = requests
        .last()
        .expect("completion tool output should be sent in a follow-up request");
    assert!(
        !completion_followup_request.body_contains_text("budget_limited"),
        "completion follow-up should not include budget-limit steering"
    );

    let state_db = state::StateRuntime::init(
        test.config.sqlite_home.clone(),
        test.config.model_provider_id.clone(),
    )
    .await?;
    let persisted_goal = state_db
        .get_thread_goal(test.session_configured.thread_id)
        .await?
        .expect("goal should be persisted");
    assert_eq!(state_api::ThreadGoalStatus::Complete, persisted_goal.status);
    assert_eq!(580, persisted_goal.tokens_used);

    Ok(())
}

#[tokio::test]
async fn queue_only_mailbox_mail_waits_for_next_turn_after_answer_boundary() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "late queue-only update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_mailbox_communication(communication.clone())
        .await;

    assert!(
        !sess.has_pending_input().await,
        "queue-only mailbox mail should stay buffered once the current turn emitted its answer"
    );
    assert_eq!(sess.get_pending_input().await, Vec::new());

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[tokio::test]
async fn typed_queue_only_inter_agent_message_does_not_trigger_idle_turn() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "queue-only typed update".to_string(),
        protocol::protocol::InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false);

    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::InterAgentCommunication {
            id: Some("typed-queue-only".to_string()),
            communication: communication.clone(),
        },
    ))
    .await;

    assert!(
        !sess.has_trigger_turn_mailbox_items().await,
        "queue-only typed inter-agent message should not request a new idle turn"
    );
    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[tokio::test]
async fn pending_mailbox_input_can_be_peeked_without_consuming() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "already pending".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false);

    sess.enqueue_mailbox_communication(communication.clone())
        .await;

    let found = sess
        .find_pending_input(|item| match item {
            PendingInputItem::InterAgentCommunication(mail)
                if mail.author == communication.author =>
            {
                Some(mail.clone())
            }
            _ => None,
        })
        .await;
    assert_eq!(found, Some(communication.clone()));
    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[tokio::test]
async fn inter_agent_unknown_communication_does_not_emit_live_collab_item() -> anyhow::Result<()> {
    let parent_thread_id = ThreadId::new();
    let (session, rx_event) = make_session_with_history_source_and_agent_control_and_rx(
        InitialHistory::Resumed(ResumedHistory {
            conversation_id: parent_thread_id,
            history: Vec::new(),
            rollout_path: None,
        }),
        SessionSource::Exec,
        AgentControl::default(),
    )
    .await?;
    let _configured = rx_event.recv().await?;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "internal update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);

    crate::session::handlers::inter_agent_communication(
        &session,
        "unknown-mail".to_string(),
        communication,
    )
    .await;
    assert!(session.has_pending_mailbox_items().await);

    let result = timeout(Duration::from_millis(200), async {
        loop {
            let event = rx_event.recv().await?;
            if let EventMsg::ItemCompleted(completed) = event.msg {
                return anyhow::Ok(completed);
            }
        }
    })
    .await;
    assert!(result.is_err());

    Ok(())
}

#[tokio::test]
async fn inter_agent_child_completion_live_item_waits_for_typed_recording() -> anyhow::Result<()> {
    let (session, turn_context, rx_event) = make_session_and_context_with_rx().await;
    let parent_thread_id = session.thread_id();
    let child_thread_id = ThreadId::new();
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id)
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".to_string(),
    )));

    crate::session::handlers::inter_agent_communication(
        &session,
        "child-completion-turn".to_string(),
        communication.clone(),
    )
    .await;
    assert!(session.has_pending_mailbox_items().await);

    let immediate_completed = timeout(Duration::from_millis(200), async {
        loop {
            let event = rx_event.recv().await?;
            match event.msg {
                EventMsg::InterAgentCommunicationCompleted(_) => return anyhow::Ok(()),
                EventMsg::ItemCompleted(completed)
                    if matches!(
                        completed.item,
                        protocol::items::TurnItem::CollabAgentMessage(_)
                    ) =>
                {
                    return anyhow::Ok(());
                }
                _ => {}
            }
        }
    })
    .await;
    assert!(
        immediate_completed.is_err(),
        "child completion should not emit a raw live collab item before typed pending input is recorded"
    );

    hooks::record_pending_input(
        session.as_ref(),
        turn_context.as_ref(),
        hooks::PendingInputRecord::InterAgentCommunication {
            pending_input: PendingInputItem::from(communication.clone()),
        },
    )
    .await;

    let completed = timeout(Duration::from_secs(2), async {
        loop {
            let event = rx_event.recv().await?;
            match event.msg {
                EventMsg::InterAgentCommunicationCompleted(completed) => {
                    return anyhow::Ok(completed);
                }
                EventMsg::ItemCompleted(completed)
                    if matches!(completed.item, protocol::items::TurnItem::CollabAgentMessage(_)) =>
                {
                    anyhow::bail!("child completion should use InterAgentCommunicationCompleted, not legacy ItemCompleted");
                }
                _ => {}
            }
        }
    })
    .await??;
    assert_eq!(completed.thread_id, parent_thread_id);
    assert_eq!(completed.turn_id, turn_context.sub_id.clone());
    assert!(completed.completed_at_ms > 0);
    assert_eq!(completed.communication, communication);

    let history_items = session.clone_history().await.raw_items().to_vec();
    assert!(
        history_items
            .iter()
            .any(|item| matches!(item, ResponseItem::InterAgentCommunication { communication: stored, .. } if stored == &communication)),
        "new inter-agent delivery should persist a typed communication item"
    );
    assert!(
        !history_items.iter().any(|item| matches!(
            item,
            ResponseItem::Message { content, .. }
                if content.iter().any(|part| matches!(
                    part,
                    protocol::models::ContentItem::InputText { text }
                        if text.contains("Inter-agent communication received.")
                ))
        )),
        "new inter-agent delivery must not persist the provider-visible envelope as an ordinary message"
    );

    let duplicate_completed = timeout(Duration::from_millis(200), async {
        loop {
            let event = rx_event.recv().await?;
            match event.msg {
                EventMsg::InterAgentCommunicationCompleted(_) => return anyhow::Ok(()),
                EventMsg::ItemCompleted(completed)
                    if matches!(
                        completed.item,
                        protocol::items::TurnItem::CollabAgentMessage(_)
                    ) =>
                {
                    return anyhow::Ok(());
                }
                _ => {}
            }
        }
    })
    .await;
    assert!(
        duplicate_completed.is_err(),
        "recording one typed child completion should emit exactly one live collab item"
    );

    Ok(())
}

#[tokio::test]
async fn turn_start_consumes_child_completion_like_other_pending_input() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    let child_thread_id = ThreadId::new();
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(true)
    .with_thread_ids(child_thread_id, sess.thread_id())
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".to_string(),
    )));
    sess.enqueue_mailbox_communication(communication).await;

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    assert!(
        !sess.has_pending_mailbox_items().await,
        "turn start should drain child completion from the mailbox like any other pending input"
    );
    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn clearing_stale_child_completion_preserves_non_completion_messages() {
    let (sess, _tc, _rx_event) = make_session_and_context_with_rx().await;
    let parent_thread_id = sess.thread_id();
    let child_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/worker").expect("worker path should parse");

    let stale_completion = InterAgentCommunication::new(
        child_agent_path.clone(),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id)
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".to_string(),
    )));
    let progress_update = InterAgentCommunication::new(
        child_agent_path,
        AgentPath::root(),
        Vec::new(),
        "still working".to_string(),
        protocol::protocol::InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id);

    sess.enqueue_mailbox_communication(stale_completion).await;
    sess.enqueue_mailbox_communication(progress_update.clone())
        .await;

    let removed = sess
        .clear_child_completion_pending_input(child_thread_id)
        .await;

    assert_eq!(removed, 1);
    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(progress_update)],
        "only the stale child completion should be removed"
    );

    assert_eq!(
        sess.get_pending_input().await,
        Vec::new(),
        "removing child completion input must not resurrect the old child completion"
    );
}

#[tokio::test]
async fn aborting_turn_drops_turn_scoped_child_completion_input() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    let parent_thread_id = sess.thread_id();
    let child_thread_id = ThreadId::new();
    let stale_completion = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id)
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".to_string(),
    )));

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;
    sess.prepend_pending_input(vec![PendingInputItem::from(stale_completion)])
        .await
        .expect("active turn should accept pending input");

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    assert!(
        !sess.has_pending_input().await,
        "aborting the turn should drop turn-scoped child completion input"
    );
}

#[tokio::test]
async fn clearing_stale_child_completion_from_idle_queue_preserves_other_idle_input() {
    let (sess, _tc, _rx_event) = make_session_and_context_with_rx().await;
    let parent_thread_id = sess.thread_id();
    let child_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/worker").expect("worker path should parse");

    let stale_completion = InterAgentCommunication::new(
        child_agent_path.clone(),
        AgentPath::root(),
        Vec::new(),
        "done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id)
    .with_status(protocol::protocol::AgentStatus::Completed(Some(
        "done".to_string(),
    )));
    let progress_update = InterAgentCommunication::new(
        child_agent_path,
        AgentPath::root(),
        Vec::new(),
        "still queued".to_string(),
        protocol::protocol::InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false)
    .with_thread_ids(child_thread_id, parent_thread_id);

    sess.queue_response_items_for_next_turn(vec![
        PendingInputItem::from(stale_completion),
        PendingInputItem::from(progress_update.clone()),
    ])
    .await;

    let removed = sess
        .clear_child_completion_pending_input(child_thread_id)
        .await;

    assert_eq!(removed, 1);
    assert_eq!(
        sess.take_queued_response_items_for_next_turn().await,
        vec![PendingInputItem::from(progress_update)],
        "idle non-completion input should be preserved"
    );
}

fn assert_poll_event_result_json_omits_payload(result: &thread_service_api::ThreadPollEventResult) {
    let serialized = serde_json::to_value(result).expect("serialize poll_event result");
    assert!(serialized.get("event").is_none());
    assert!(serialized.get("events").is_none());
}

async fn start_poll_event_test_turn(sess: &Arc<Session>, tc: &Arc<TurnContext>) {
    sess.start_task(
        Arc::clone(tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;
    assert_eq!(
        sess.active_turn_id().await.as_deref(),
        Some(tc.sub_id.as_str()),
        "poll_event test fixture must establish the active turn before steering input"
    );
}

#[tokio::test]
async fn poll_event_wakes_for_user_input() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    start_poll_event_test_turn(&sess, &tc).await;

    let waiter = {
        let sess = Arc::clone(&sess);
        tokio::spawn(async move {
            sess.poll_event(thread_service_api::ThreadPollEventRequest {
                initial_timeout_ms: Some(100),
                hard_cap_timeout_ms: Some(400),
            })
            .await
            .expect("poll_event should succeed")
        })
    };
    tokio::task::yield_now().await;

    sess.steer_input(
        vec![UserInput::Text {
            text: "wake".to_string(),
            text_elements: Vec::new(),
        }],
        None,
        None,
    )
    .await
    .expect("user input should steer active turn");

    let result = timeout(Duration::from_secs(2), waiter)
        .await
        .expect("poll_event should finish")
        .expect("poll_event task");
    assert!(!result.timed_out);
    assert_eq!(result.source_hint.as_deref(), Some("user_input"));
    assert_eq!(result.source_category.as_deref(), Some("user_input"));
    assert_poll_event_result_json_omits_payload(&result);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_returns_immediately_for_existing_pending_command_output() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-output-1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            message: "Command output notification received.".to_string(),
            output: Some("wake".to_string()),
            exit_code: None,
            created_at_ms: 1234,
        },
    ))
    .await;

    let result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should succeed");
    assert!(!result.timed_out);
    assert_eq!(result.waited_ms, 0);
    assert_eq!(result.source_hint.as_deref(), Some("command_output"));
    assert_eq!(result.source_category.as_deref(), Some("command"));
    assert_poll_event_result_json_omits_payload(&result);
    match result.event {
        Some(thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            command_item_id,
            kind,
            message,
            output,
            exit_code,
            created_at_ms,
        }) => {
            assert_eq!(command_item_id, "cmd-1");
            assert_eq!(
                kind,
                protocol::models::CommandExecutionNotificationKind::Output
            );
            assert_eq!(message, "Command output notification received.");
            assert_eq!(output.as_deref(), Some("wake"));
            assert_eq!(exit_code, None);
            assert_eq!(created_at_ms, 1234);
        }
        other => panic!("expected command output payload, got {other:?}"),
    }
    assert_eq!(result.events.len(), 1);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn pending_poll_event_counts_do_not_project_large_command_outputs_into_init_context() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let large_output = format!("{}LARGE_OUTPUT_MARKER", "x".repeat(64 * 1024));
    for index in 0..100 {
        sess.enqueue_async_input(PendingInputItem::from(
            ResponseItem::CommandExecutionNotification {
                id: Some(format!("cmd-output-{index}")),
                command_item_id: format!("cmd-{index}"),
                kind: protocol::models::CommandExecutionNotificationKind::Output,
                message: "Command output notification received.".to_string(),
                output: Some(large_output.clone()),
                exit_code: None,
                created_at_ms: index,
            },
        ))
        .await;
    }

    let counts = sess.pending_poll_event_counts().await;
    assert_eq!(counts.get("command_output"), Some(&100));
    assert_eq!(counts.len(), 1);

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    let initial_context_text = response_input_text(&initial_context);
    assert!(initial_context_text.contains("command_output"));
    assert!(initial_context_text.contains("<item_count>100</item_count>"));
    assert!(
        !initial_context_text.contains("LARGE_OUTPUT_MARKER"),
        "Init Context should contain pending source counts, not command payloads"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_existing_pending_events_keep_first_source_event_and_all_events() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-output-1".to_string()),
            command_item_id: "cmd-output".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            message: "Command output notification received.".to_string(),
            output: Some("wake".to_string()),
            exit_code: None,
            created_at_ms: 1234,
        },
    ))
    .await;
    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-exit-1".to_string()),
            command_item_id: "cmd-exit".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command exit notification received.".to_string(),
            output: None,
            exit_code: Some(0),
            created_at_ms: 1235,
        },
    ))
    .await;

    let result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should succeed");

    assert!(!result.timed_out);
    assert_eq!(result.waited_ms, 0);
    assert_eq!(result.source_hint.as_deref(), Some("command_output"));
    assert_eq!(result.source_category.as_deref(), Some("command"));
    assert_poll_event_result_json_omits_payload(&result);
    assert!(matches!(
        result.event,
        Some(
            thread_service_api::ThreadPollEvent::CommandExecutionNotification {
                kind: protocol::models::CommandExecutionNotificationKind::Output,
                ..
            }
        )
    ));
    assert_eq!(result.events.len(), 2);
    assert!(matches!(
        result.events[0],
        thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            ..
        }
    ));
    assert!(matches!(
        result.events[1],
        thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            ..
        }
    ));

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn pending_command_output_and_exit_record_bounded_model_visible_facts() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-1:notification:output:1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            message: "Command cmd-1 produced new output.".to_string(),
            output: Some("first chunk\n".to_string()),
            exit_code: None,
            created_at_ms: 1234,
        },
    ))
    .await;
    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-1:notification:exit".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command cmd-1 has exited with code 7.".to_string(),
            output: Some(format!(
                "running 1 test\nconversation-like text may be present in event payload\n{}END_MARKER_DO_NOT_INCLUDE",
                "compile log\n".repeat(500)
            )),
            exit_code: Some(7),
            created_at_ms: 1235,
        },
    ))
    .await;

    let poll_result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should wake");
    assert!(!poll_result.timed_out);
    assert_eq!(poll_result.source_hint.as_deref(), Some("command_output"));
    assert_eq!(poll_result.source_category.as_deref(), Some("command"));
    assert_poll_event_result_json_omits_payload(&poll_result);

    let pending_input = sess.get_pending_input().await;
    assert_eq!(pending_input.len(), 2);
    for pending_input_item in pending_input {
        match hooks::inspect_pending_input(sess.as_ref(), tc.as_ref(), pending_input_item).await {
            hooks::PendingInputHookDisposition::Accepted(pending_input) => {
                hooks::record_pending_input(sess.as_ref(), tc.as_ref(), *pending_input).await;
            }
            hooks::PendingInputHookDisposition::Blocked { .. } => {
                panic!("command notification should not be blocked")
            }
        }
    }

    let history = sess.clone_history().await;
    assert!(
        !history
            .raw_items()
            .iter()
            .any(|item| matches!(item, ResponseItem::CommandExecutionNotification { .. })),
        "raw command notifications should remain display-only"
    );
    let text = response_input_text(history.raw_items());
    assert!(text.contains("Command async event: command_item_id=cmd-1 kind=output"));
    assert!(text.contains("exit_code=none has_output=true created_at_ms=1234"));
    assert!(text.contains("Output preview:\nfirst chunk\n"));
    assert!(text.contains("Command async event: command_item_id=cmd-1 kind=exit"));
    assert!(text.contains("exit_code=7 has_output=true created_at_ms=1235"));
    assert!(text.contains(
        "Output preview:\nrunning 1 test\nconversation-like text may be present in event payload"
    ));
    assert!(text.contains("compile log"));
    assert!(
        !text.contains("END_MARKER_DO_NOT_INCLUDE"),
        "command async event output preview should be bounded"
    );
    assert!(
        history.raw_items().iter().any(|item| matches!(
            item,
            ResponseItem::Message { content, .. }
                if context_manager::is_contextual_user_message_content(content)
                    && turn_items::parse_turn_item(item).is_none()
        )),
        "command async facts should be model-visible contextual input, not user-visible conversation rows"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_user_input_source_does_not_hide_pending_command_event() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    start_poll_event_test_turn(&sess, &tc).await;

    sess.steer_input(
        vec![UserInput::Text {
            text: "wake first".to_string(),
            text_elements: Vec::new(),
        }],
        None,
        None,
    )
    .await
    .expect("user input should steer active turn");
    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-exit-1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command exit notification received.".to_string(),
            output: Some("done\n".to_string()),
            exit_code: Some(0),
            created_at_ms: 1234,
        },
    ))
    .await;

    let result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should succeed");

    assert!(!result.timed_out);
    assert_eq!(result.waited_ms, 0);
    assert_eq!(result.source_hint.as_deref(), Some("user_input"));
    assert_eq!(result.source_category.as_deref(), Some("user_input"));
    assert_poll_event_result_json_omits_payload(&result);
    match result.event {
        Some(thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            command_item_id,
            kind,
            output,
            exit_code,
            ..
        }) => {
            assert_eq!(command_item_id, "cmd-1");
            assert_eq!(
                kind,
                protocol::models::CommandExecutionNotificationKind::Exit
            );
            assert_eq!(output.as_deref(), Some("done\n"));
            assert_eq!(exit_code, Some(0));
        }
        other => panic!("expected command exit payload despite user_input source, got {other:?}"),
    }
    assert_eq!(result.events.len(), 1);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_user_input_and_command_event_drain_once_without_visible_async_fact() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    start_poll_event_test_turn(&sess, &tc).await;

    sess.steer_input(
        vec![UserInput::Text {
            text: "late user input".to_string(),
            text_elements: Vec::new(),
        }],
        None,
        None,
    )
    .await
    .expect("user input should steer active turn");
    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-exit-1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command exit notification received.".to_string(),
            output: Some("conversation text that must not be echoed from exit\n".to_string()),
            exit_code: Some(0),
            created_at_ms: 1234,
        },
    ))
    .await;

    let result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should succeed");

    assert!(!result.timed_out);
    assert_eq!(result.source_hint.as_deref(), Some("user_input"));
    assert_poll_event_result_json_omits_payload(&result);

    let pending_input = sess.get_pending_input().await;
    assert_eq!(
        pending_input.len(),
        2,
        "poll_event should wake without consuming or dropping queued pending input"
    );
    for pending_input_item in pending_input {
        match hooks::inspect_pending_input(sess.as_ref(), tc.as_ref(), pending_input_item).await {
            hooks::PendingInputHookDisposition::Accepted(pending_input) => {
                hooks::record_pending_input(sess.as_ref(), tc.as_ref(), *pending_input).await;
            }
            hooks::PendingInputHookDisposition::Blocked { .. } => {
                panic!("pending input should not be blocked")
            }
        }
    }

    assert!(
        !sess.has_pending_input().await,
        "accepted pending input should be drained after request construction"
    );

    let history = sess.clone_history().await;
    let user_message_count = history
        .raw_items()
        .iter()
        .filter(|item| {
            matches!(
                turn_items::parse_turn_item(item),
                Some(TurnItem::UserMessage(UserMessageItem { content, .. }))
                    if content == vec![UserInput::Text {
                        text: "late user input".to_string(),
                        text_elements: Vec::new(),
                    }]
            )
        })
        .count();
    assert_eq!(
        user_message_count, 1,
        "same async user input should not be projected twice"
    );

    let text = response_input_text(history.raw_items());
    assert!(text.contains("late user input"));
    assert!(text.contains("Command async event: command_item_id=cmd-1 kind=exit"));
    assert!(text.contains("exit_code=0 has_output=true created_at_ms=1234"));
    assert!(text.contains("conversation text that must not be echoed from exit"));
    assert!(
        history.raw_items().iter().any(|item| matches!(
            item,
            ResponseItem::Message { content, .. }
                if context_manager::is_contextual_user_message_content(content)
                    && turn_items::parse_turn_item(item).is_none()
        )),
        "async event fact should be context-only for display projection, even when it carries output"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_user_input_wake_includes_mailbox_command_event() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    start_poll_event_test_turn(&sess, &tc).await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-output-1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            message: "Command output notification received.".to_string(),
            output: Some("ready\n".to_string()),
            exit_code: None,
            created_at_ms: 1234,
        },
    ))
    .await;

    let mut waiter = {
        let sess = Arc::clone(&sess);
        tokio::spawn(async move {
            sess.poll_event(thread_service_api::ThreadPollEventRequest {
                initial_timeout_ms: Some(100),
                hard_cap_timeout_ms: Some(400),
            })
            .await
            .expect("poll_event should succeed")
        })
    };
    assert!(
        timeout(Duration::from_millis(20), &mut waiter)
            .await
            .is_err(),
        "poll_event should still be waiting before user_input wakes it"
    );

    sess.steer_input(
        vec![UserInput::Text {
            text: "wake first".to_string(),
            text_elements: Vec::new(),
        }],
        None,
        None,
    )
    .await
    .expect("user input should steer active turn");

    let result = timeout(Duration::from_secs(2), waiter)
        .await
        .expect("poll_event should finish")
        .expect("poll_event task");

    assert!(!result.timed_out);
    assert!(
        result.waited_ms > 0,
        "poll_event should be satisfied by the wait branch"
    );
    assert_eq!(result.source_hint.as_deref(), Some("user_input"));
    assert_eq!(result.source_category.as_deref(), Some("user_input"));
    assert_poll_event_result_json_omits_payload(&result);
    match result.event {
        Some(thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            command_item_id,
            kind,
            output,
            exit_code,
            ..
        }) => {
            assert_eq!(command_item_id, "cmd-1");
            assert_eq!(
                kind,
                protocol::models::CommandExecutionNotificationKind::Output
            );
            assert_eq!(output.as_deref(), Some("ready\n"));
            assert_eq!(exit_code, None);
        }
        other => panic!("expected command output payload despite user_input wake, got {other:?}"),
    }
    assert_eq!(result.events.len(), 1);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_wakes_for_child_completion() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let waiter = {
        let sess = Arc::clone(&sess);
        tokio::spawn(async move {
            sess.poll_event(thread_service_api::ThreadPollEventRequest {
                initial_timeout_ms: Some(100),
                hard_cap_timeout_ms: Some(400),
            })
            .await
            .expect("poll_event should succeed")
        })
    };
    tokio::task::yield_now().await;

    sess.enqueue_mailbox_communication(
        InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("worker path should parse"),
            AgentPath::root(),
            Vec::new(),
            "wake".to_string(),
            protocol::protocol::InterAgentOperation::ChildCompletion,
        )
        .with_trigger_turn(false)
        .with_status(protocol::protocol::AgentStatus::Completed(Some(
            "worker final output".to_string(),
        ))),
    )
    .await;

    let result = timeout(Duration::from_secs(2), waiter)
        .await
        .expect("poll_event should finish")
        .expect("poll_event task");
    assert!(!result.timed_out);
    assert_eq!(result.source_hint.as_deref(), Some("child_completion"));
    assert_eq!(result.source_category.as_deref(), Some("subagent"));
    assert_poll_event_result_json_omits_payload(&result);
    match result.event {
        Some(thread_service_api::ThreadPollEvent::InterAgentCommunication { communication }) => {
            assert_eq!(communication.content, "wake");
            assert_eq!(
                communication.status,
                Some(protocol::protocol::AgentStatus::Completed(Some(
                    "worker final output".to_string()
                )))
            );
        }
        other => panic!("expected child completion payload, got {other:?}"),
    }
    assert_eq!(result.events.len(), 1);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_lists_later_child_completion_while_older_completion_is_pending() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.enqueue_mailbox_communication(
        InterAgentCommunication::new(
            AgentPath::try_from("/root/explorer").expect("explorer path should parse"),
            AgentPath::root(),
            Vec::new(),
            "explorer done".to_string(),
            protocol::protocol::InterAgentOperation::ChildCompletion,
        )
        .with_trigger_turn(false)
        .with_status(protocol::protocol::AgentStatus::Completed(Some(
            "explorer done".to_string(),
        ))),
    )
    .await;

    let first = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("first poll_event should succeed");
    assert_eq!(first.source_category.as_deref(), Some("subagent"));
    assert_poll_event_result_json_omits_payload(&first);
    assert_eq!(first.events.len(), 1);

    sess.enqueue_mailbox_communication(
        InterAgentCommunication::new(
            AgentPath::try_from("/root/owner").expect("owner path should parse"),
            AgentPath::root(),
            Vec::new(),
            "owner done".to_string(),
            protocol::protocol::InterAgentOperation::ChildCompletion,
        )
        .with_trigger_turn(false)
        .with_status(protocol::protocol::AgentStatus::Completed(Some(
            "owner done".to_string(),
        ))),
    )
    .await;

    let second = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("second poll_event should succeed");
    assert_eq!(second.source_category.as_deref(), Some("subagent"));
    assert_poll_event_result_json_omits_payload(&second);
    let authors = second
        .events
        .iter()
        .map(|event| match event {
            thread_service_api::ThreadPollEvent::InterAgentCommunication { communication } => {
                communication.author.as_str()
            }
            other => panic!("expected inter-agent payload, got {other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(authors, vec!["/root/explorer", "/root/owner"]);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_wakes_for_command_exit_notification() {
    let (sess, tc, _rx_event) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let waiter = {
        let sess = Arc::clone(&sess);
        tokio::spawn(async move {
            sess.poll_event(thread_service_api::ThreadPollEventRequest {
                initial_timeout_ms: Some(100),
                hard_cap_timeout_ms: Some(400),
            })
            .await
            .expect("poll_event should succeed")
        })
    };
    tokio::task::yield_now().await;

    sess.enqueue_async_input(PendingInputItem::from(
        ResponseItem::CommandExecutionNotification {
            id: Some("cmd-exit-1".to_string()),
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command exit notification received.".to_string(),
            output: None,
            exit_code: Some(0),
            created_at_ms: 1234,
        },
    ))
    .await;

    let result = timeout(Duration::from_secs(2), waiter)
        .await
        .expect("poll_event should finish")
        .expect("poll_event task");
    assert!(!result.timed_out);
    assert_eq!(result.source_hint.as_deref(), Some("command_exit"));
    assert_eq!(result.source_category.as_deref(), Some("command"));
    assert_poll_event_result_json_omits_payload(&result);
    match result.event {
        Some(thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            command_item_id,
            kind,
            message,
            output,
            exit_code,
            created_at_ms,
        }) => {
            assert_eq!(command_item_id, "cmd-1");
            assert_eq!(
                kind,
                protocol::models::CommandExecutionNotificationKind::Exit
            );
            assert_eq!(message, "Command exit notification received.");
            assert_eq!(output, None);
            assert_eq!(exit_code, Some(0));
            assert_eq!(created_at_ms, 1234);
        }
        other => panic!("expected command exit payload, got {other:?}"),
    }
    assert_eq!(result.events.len(), 1);

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn deferred_command_exit_display_waits_for_request_construction_consumption() {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let config = build_test_config(codex_home.path()).await;
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("Test API Key"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        codex_home.path().to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let (sess, tc, rx) = make_session_and_context_with_auth_config_home_and_rx(
        AuthMethod::from_api_key("Test API Key"),
        Vec::new(),
        codex_home.path(),
        Some(manager.agent_control()),
        |_config| {},
    )
    .await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;
    assert_eq!(
        sess.active_turn_id().await.as_deref(),
        Some(tc.sub_id.as_str())
    );

    let command = vec!["sh".to_string(), "-c".to_string(), "echo done".to_string()];
    let notification = ResponseItem::CommandExecutionNotification {
        id: Some("cmd-1:notification:exit".to_string()),
        command_item_id: "cmd-1".to_string(),
        kind: protocol::models::CommandExecutionNotificationKind::Exit,
        message: "Command exit notification received.".to_string(),
        output: Some("done\n".to_string()),
        exit_code: Some(0),
        created_at_ms: 1234,
    };
    let exec_end = EventMsg::ExecCommandEnd(protocol::protocol::ExecCommandEndEvent {
        call_id: "cmd-1".to_string(),
        process_id: Some("1".to_string()),
        turn_id: tc.sub_id.clone(),
        completed_at_ms: 1235,
        command: command.clone(),
        #[allow(deprecated)]
        cwd: tc.cwd.clone(),
        parsed_cmd: shell_utils::parse_command::parse_command(&command),
        source: protocol::protocol::ExecCommandSource::UnifiedExecStartup,
        interaction_input: None,
        notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
        stdout: "done\n".to_string(),
        stderr: String::new(),
        aggregated_output: "done\n".to_string(),
        exit_code: 0,
        duration: Duration::from_millis(10),
        formatted_output: "done\n".to_string(),
        status: protocol::protocol::ExecCommandStatus::Completed,
    });

    thread_service_api::ThreadContextCapability::append_conversation_item_with_observed_event(
        sess.as_ref(),
        notification,
        exec_end,
    )
    .await
    .expect("append pending command notification");

    let poll_result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should wake");
    assert!(!poll_result.timed_out);
    assert_eq!(poll_result.source_hint.as_deref(), Some("command_exit"));
    assert_eq!(poll_result.source_category.as_deref(), Some("command"));
    assert_poll_event_result_json_omits_payload(&poll_result);
    assert!(matches!(
        poll_result.event,
        Some(
            thread_service_api::ThreadPollEvent::CommandExecutionNotification {
                kind: protocol::models::CommandExecutionNotificationKind::Exit,
                ..
            }
        )
    ));

    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(event.msg, EventMsg::ExecCommandEnd(_)),
            "ExecCommandEnd must not be displayed before request construction consumes the notification"
        );
    }

    let pending_input = sess.get_pending_input().await;
    assert_eq!(pending_input.len(), 1);
    for pending_input_item in pending_input {
        match hooks::inspect_pending_input(sess.as_ref(), tc.as_ref(), pending_input_item).await {
            hooks::PendingInputHookDisposition::Accepted(pending_input) => {
                hooks::record_pending_input(sess.as_ref(), tc.as_ref(), *pending_input).await;
            }
            hooks::PendingInputHookDisposition::Blocked { .. } => {
                panic!("command notification should not be blocked")
            }
        }
    }
    assert!(
        !sess
            .clone_history()
            .await
            .raw_items()
            .iter()
            .any(|item| matches!(item, ResponseItem::CommandExecutionNotification { .. })),
        "poll_event command notification should not be recorded as conversation history"
    );

    timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event channel open");
            assert!(
                !matches!(
                    event.msg,
                    EventMsg::CommandExecutionNotificationCompleted(_)
                ),
                "command notification display must not precede the deferred ExecCommandEnd"
            );
            if matches!(event.msg, EventMsg::ExecCommandEnd(_)) {
                break;
            }
        }
    })
    .await
    .expect("deferred exec end should be emitted before the notification display");
    timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event channel open");
            if matches!(
                event.msg,
                EventMsg::CommandExecutionNotificationCompleted(_)
            ) {
                break;
            }
        }
    })
    .await
    .expect("notification display should be emitted");

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
    drop(manager);
}

#[test]
fn leftover_command_exit_display_does_not_enter_provider_request_history() {
    run_with_runtime_stack(|| async {
        if let Err(err) =
            leftover_command_exit_display_does_not_enter_provider_request_history_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn leftover_command_exit_display_does_not_enter_provider_request_history_inner()
-> anyhow::Result<()> {
    let server = start_mock_server().await;
    let responses = mount_sse_sequence(
        &server,
        vec![sse(vec![
            ev_assistant_message("msg-followup", "Saw the command exit."),
            ev_completed("resp-followup"),
        ])],
    )
    .await;
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let mut manager_config = build_test_config(codex_home.path()).await;
    manager_config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("Test API Key"),
        manager_config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        codex_home.path().to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let (sess, rx) = make_session_with_config_home_and_agent_control_and_rx(
        codex_home.path(),
        manager.agent_control(),
        |config| {
            config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
            config.model_provider.supports_websockets = false;
            config.model_providers.insert(
                config.model_provider_id.clone(),
                config.model_provider.clone(),
            );
        },
    )
    .await?;
    let tc = sess.new_default_turn().await.expect("default turn context");

    let command = vec!["sh".to_string(), "-c".to_string(), "echo done".to_string()];
    let notification = ResponseItem::CommandExecutionNotification {
        id: Some("cmd-1:notification:exit".to_string()),
        command_item_id: "cmd-1".to_string(),
        kind: protocol::models::CommandExecutionNotificationKind::Exit,
        message: "Command exit notification received.".to_string(),
        output: Some("compile log echo should enter bounded async fact\n".to_string()),
        exit_code: Some(0),
        created_at_ms: 1234,
    };
    let exec_end = EventMsg::ExecCommandEnd(protocol::protocol::ExecCommandEndEvent {
        call_id: "cmd-1".to_string(),
        process_id: Some("1".to_string()),
        turn_id: tc.sub_id.clone(),
        completed_at_ms: 1235,
        command: command.clone(),
        #[allow(deprecated)]
        cwd: tc.cwd.clone(),
        parsed_cmd: shell_utils::parse_command::parse_command(&command),
        source: protocol::protocol::ExecCommandSource::UnifiedExecStartup,
        interaction_input: None,
        notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
        stdout: "compile log echo should enter bounded async fact\n".to_string(),
        stderr: String::new(),
        aggregated_output: "compile log echo should enter bounded async fact\n".to_string(),
        exit_code: 0,
        duration: Duration::from_millis(10),
        formatted_output: "compile log echo should enter bounded async fact\n".to_string(),
        status: protocol::protocol::ExecCommandStatus::Completed,
    });

    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        CommandExitNotificationOnFinishTask {
            notification,
            observed_event: exec_end,
        },
    )
    .await;

    timeout(Duration::from_secs(5), async {
        loop {
            let event = rx.recv().await.expect("event channel open");
            if matches!(
                event.msg,
                EventMsg::CommandExecutionNotificationCompleted(_)
            ) {
                break;
            }
        }
    })
    .await
    .expect("command notification display should be emitted before follow-up assertion");

    let followup_request = {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut observed_events = Vec::new();
        loop {
            if let Some(request) = responses.last_request() {
                break request;
            }
            while let Ok(event) = rx.try_recv() {
                observed_events.push(format!("{:?}", event.msg));
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "follow-up provider request did not start; observed events after display: {observed_events:#?}"
            );
            tokio::task::yield_now().await;
        }
    };
    let body = followup_request.body_json();
    let notification_item = body["input"]
        .as_array()
        .expect("provider request input should be an array")
        .iter()
        .find(|item| {
            item.get("command_item_id")
                .and_then(serde_json::Value::as_str)
                == Some("cmd-1")
        });
    assert!(
        notification_item.is_none(),
        "provider request input should not include display-only command notification: {body}"
    );
    assert!(
        !body.to_string().contains("cmd-1:notification:exit"),
        "provider request input should not include raw command notification id: {body}"
    );
    assert!(
        !body
            .to_string()
            .contains("Command exit notification received."),
        "provider request input should not include raw command notification message: {body}"
    );
    assert!(
        body.to_string()
            .contains("Command async event: command_item_id=cmd-1 kind=exit"),
        "provider request input should include bounded command async event fact: {body}"
    );
    assert!(
        body.to_string()
            .contains("exit_code=0 has_output=true created_at_ms=1234"),
        "provider request input should include bounded command exit metadata: {body}"
    );
    assert!(
        body.to_string()
            .contains("compile log echo should enter bounded async fact"),
        "notify_on=exit command output should remain model-visible through the bounded async exit fact: {body}"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
    drop(manager);
    Ok(())
}

#[tokio::test]
async fn pending_event_driven_tool_display_waits_for_request_construction_consumption() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let trigger = EventDrivenToolTrigger {
        tool: "fs_subscribe".to_string(),
        title: "File watch triggered".to_string(),
        text: "build.log changed".to_string(),
    };
    sess.enqueue_async_input(PendingInputItem::from(ResponseItem::EventDrivenTool {
        id: Some("subscription-event-1".to_string()),
        trigger: trigger.clone(),
    }))
    .await;

    let poll_result = sess
        .poll_event(thread_service_api::ThreadPollEventRequest {
            initial_timeout_ms: Some(100),
            hard_cap_timeout_ms: Some(400),
        })
        .await
        .expect("poll_event should wake");
    assert!(!poll_result.timed_out);
    assert_eq!(poll_result.source_hint.as_deref(), Some("async_input"));
    assert_eq!(poll_result.source_category.as_deref(), Some("async_input"));
    assert_poll_event_result_json_omits_payload(&poll_result);

    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(event.msg, EventMsg::EventDrivenToolCompleted(_)),
            "event-driven tool display must not be emitted before request construction consumes it"
        );
    }

    let pending_input = sess.get_pending_input().await;
    assert_eq!(pending_input.len(), 1);
    for pending_input_item in pending_input {
        match hooks::inspect_pending_input(sess.as_ref(), tc.as_ref(), pending_input_item).await {
            hooks::PendingInputHookDisposition::Accepted(pending_input) => {
                hooks::record_pending_input(sess.as_ref(), tc.as_ref(), *pending_input).await;
            }
            hooks::PendingInputHookDisposition::Blocked { .. } => {
                panic!("event-driven tool input should not be blocked")
            }
        }
    }

    let completed = timeout(Duration::from_secs(2), async {
        loop {
            let event = rx.recv().await.expect("event channel open");
            if let EventMsg::EventDrivenToolCompleted(completed) = event.msg {
                break completed;
            }
        }
    })
    .await
    .expect("event-driven tool display should be emitted after consumption");
    assert_eq!(completed.id, "subscription-event-1");
    assert_eq!(completed.trigger, trigger);
    assert!(
        sess.clone_history()
            .await
            .raw_items()
            .iter()
            .any(|item| matches!(
                item,
                ResponseItem::EventDrivenTool { trigger: stored, .. } if stored == &trigger
            )),
        "event-driven schedule/subscription firing should enter model-visible context through pending input"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn poll_event_backoff_is_thread_scoped_and_resets_after_event() {
    let (sess, _tc, _rx_event) = make_session_and_context_with_rx().await;
    let request = thread_service_api::ThreadPollEventRequest {
        initial_timeout_ms: Some(20),
        hard_cap_timeout_ms: Some(80),
    };

    let first = sess
        .poll_event(request.clone())
        .await
        .expect("first poll_event should succeed");
    assert!(first.timed_out);
    assert_eq!(first.event, None);
    assert_eq!(first.source_category, None);
    assert_poll_event_result_json_omits_payload(&first);
    assert_eq!(first.current_timeout_ms, 20);

    let second = sess
        .poll_event(request.clone())
        .await
        .expect("second poll_event should succeed");
    assert!(second.timed_out);
    assert_eq!(second.current_timeout_ms, 40);

    sess.enqueue_async_input(PendingInputItem::from(ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "wake".to_string(),
        }],
        phase: None,
    }))
    .await;
    let wake = sess
        .poll_event(request.clone())
        .await
        .expect("wake poll_event should succeed");
    assert!(!wake.timed_out);
    assert_eq!(wake.source_hint.as_deref(), Some("async_input"));
    assert_eq!(wake.source_category.as_deref(), Some("async_input"));
    assert_poll_event_result_json_omits_payload(&wake);
    let _ = sess.get_pending_input().await;

    let after_reset = sess
        .poll_event(request)
        .await
        .expect("reset poll_event should succeed");
    assert!(after_reset.timed_out);
    assert_eq!(after_reset.current_timeout_ms, 20);
}

#[tokio::test]
async fn inter_agent_send_message_queue_only_does_not_emit_live_collab_item() -> anyhow::Result<()>
{
    let parent_thread_id = ThreadId::new();
    let (session, rx_event) = make_session_with_history_source_and_agent_control_and_rx(
        InitialHistory::Resumed(ResumedHistory {
            conversation_id: parent_thread_id,
            history: Vec::new(),
            rollout_path: None,
        }),
        SessionSource::Exec,
        AgentControl::default(),
    )
    .await?;
    let _configured = rx_event.recv().await?;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "queued message".to_string(),
        protocol::protocol::InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false);

    crate::session::handlers::inter_agent_communication(
        &session,
        "queued-mail".to_string(),
        communication,
    )
    .await;
    assert!(session.has_pending_mailbox_items().await);

    let result = timeout(Duration::from_millis(200), async {
        loop {
            let event = rx_event.recv().await?;
            if let EventMsg::ItemCompleted(completed) = event.msg {
                return anyhow::Ok(completed);
            }
        }
    })
    .await;
    assert!(result.is_err());

    Ok(())
}

#[tokio::test]
async fn trigger_turn_mailbox_mail_waits_for_next_turn_after_answer_boundary() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_mailbox_communication(
        InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("worker path should parse"),
            AgentPath::root(),
            Vec::new(),
            "late trigger update".to_string(),
            protocol::protocol::InterAgentOperation::Unknown,
        )
        .with_trigger_turn(true),
    )
    .await;

    assert!(
        !sess.has_pending_input().await,
        "trigger-turn mailbox mail should not extend the current turn after its answer boundary"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;

    assert!(sess.has_trigger_turn_mailbox_items().await);
}

#[tokio::test]
async fn steered_input_reopens_async_input_for_current_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "queued child update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_mailbox_communication(communication.clone())
        .await;
    sess.steer_input(
        vec![UserInput::Text {
            text: "follow up".to_string(),
            text_elements: Vec::new(),
        }],
        Some(&tc.sub_id),
        /*responsesapi_client_metadata*/ None,
    )
    .await
    .expect("steered input should be accepted");

    assert_eq!(
        sess.get_pending_input().await,
        vec![
            PendingInputItem::user_message(
                vec![UserInput::Text {
                    text: "follow up".to_string(),
                    text_elements: Vec::new(),
                }],
                ResponseInputItem::from(vec![UserInput::Text {
                    text: "follow up".to_string(),
                    text_elements: Vec::new(),
                }])
                .into(),
                protocol::items::ModelInputProvenance {
                    segments: Vec::new(),
                },
            ),
            PendingInputItem::from(communication),
        ],
    );
}

#[tokio::test]
async fn stale_defer_async_input_does_not_override_steered_input() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "queued child update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_mailbox_communication(communication.clone())
        .await;
    sess.steer_input(
        vec![UserInput::Text {
            text: "follow up".to_string(),
            text_elements: Vec::new(),
        }],
        Some(&tc.sub_id),
        /*responsesapi_client_metadata*/ None,
    )
    .await
    .expect("steered input should be accepted");

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;

    assert_eq!(
        sess.get_pending_input().await,
        vec![
            PendingInputItem::user_message(
                vec![UserInput::Text {
                    text: "follow up".to_string(),
                    text_elements: Vec::new(),
                }],
                ResponseInputItem::from(vec![UserInput::Text {
                    text: "follow up".to_string(),
                    text_elements: Vec::new(),
                }])
                .into(),
                protocol::items::ModelInputProvenance {
                    segments: Vec::new(),
                },
            ),
            PendingInputItem::from(communication),
        ],
    );
}

#[tokio::test]
async fn tool_calls_reopen_async_input_for_current_turn() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    // Handling a tool-call output persists a model checkpoint, which requires a
    // persistence backend; seed the initial context too so dispatch writes the
    // prepared-context audit through the normal path.
    let (sess, tc) = with_test_persistence(sess, tc).await;
    Box::pin(sess.record_initial_context_and_set_reference_context_item(&tc)).await;
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("worker path should parse"),
        AgentPath::root(),
        Vec::new(),
        "queued child update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    sess.defer_async_input_to_next_turn(&tc.sub_id).await;
    sess.enqueue_mailbox_communication(communication.clone())
        .await;

    let item = ResponseItem::FunctionCall {
        id: None,
        name: "test_tool".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-1".to_string(),
    };
    let mut ctx = HandleOutputCtx {
        sess: Arc::clone(&sess),
        turn_context: Arc::clone(&tc),
        turn_store: Arc::new(extension_api::ExtensionData::new(tc.sub_id.clone())),
        tool_inputs: test_tool_inputs(Arc::clone(&sess), Arc::clone(&tc)),
        turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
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
        .expect("tool call should be handled");

    assert!(output.needs_follow_up);
    assert!(output.tool_future.is_some());
    assert_eq!(
        sess.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn abort_cancelled_task_emits_aborted_and_records_history() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;
    let input = vec![UserInput::Text {
        text: "start a long turn".to_string(),
        text_elements: Vec::new(),
    }];
    sess.spawn_task(
        Arc::clone(&tc),
        input,
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: false,
        },
    )
    .await;

    // A user Stop is `Cancelled`, and only that path records the model-visible
    // `<turn_aborted>` marker; a shutdown `Interrupted` is resumable and must
    // not look like a user interrupt (see `tasks/mod.rs`).
    sess.abort_all_tasks(TurnAbortReason::Cancelled).await;

    let evt = recv_until_turn_aborted(&rx).await;
    match evt.msg {
        EventMsg::TurnAborted(ev) => assert_eq!(TurnAbortReason::Cancelled, ev.reason),
        other => panic!("unexpected event: {other:?}"),
    }

    let history = sess.clone_history().await;
    // The `<turn_aborted>` marker is silent in the event stream, so verify it is still
    // recorded in history for the model. The marker role is config-driven:
    // `agents.interrupt_message` selects a contextual user fragment, while the
    // default (and MultiAgentV2) shape is a developer message.
    assert!(
        history.raw_items().iter().any(|item| {
            let ResponseItem::Message { role, content, .. } = item else {
                return false;
            };
            if role != "user" && role != "developer" {
                return false;
            }
            content.iter().any(|content_item| {
                let ContentItem::InputText { text } = content_item else {
                    return false;
                };
                TurnAborted::matches_text(text)
            })
        }),
        "expected a model-visible turn aborted marker in history after interrupt"
    );
}

async fn sample_rollout(
    session: &Session,
    _turn_context: &TurnContext,
) -> (Vec<RolloutItem>, Vec<ResponseItem>) {
    let mut rollout_items = Vec::new();
    let mut live_history = ContextManager::new();

    // Use the same turn_context source as record_initial_history so model_info (and thus
    // personality_spec) matches reconstruction.
    let reconstruction_turn = session.new_default_turn().await.expect("default turn context");
    let mut initial_context = session
        .build_initial_context(reconstruction_turn.as_ref())
        .await;
    // Ensure personality_spec is present when Personality is enabled, so expected matches
    // what reconstruction produces (build_initial_context may omit it when baked into model).
    if !initial_context.iter().any(|m| {
        matches!(m, ResponseItem::Message { role, content, .. }
        if role == "developer"
            && content.iter().any(|c| {
                matches!(c, ContentItem::InputText { text } if text.contains("<personality_spec>"))
            }))
    }) && let Some(p) = reconstruction_turn.personality
        && session.features.enabled(Feature::Personality)
        && let Some(personality_message) = reconstruction_turn
            .model_info
            .model_messages
            .as_ref()
            .and_then(|m| m.get_personality_message(Some(p)).filter(|s| !s.is_empty()))
    {
        let msg = ContextualUserFragment::into(
            context_manager::PersonalitySpecInstructions::new(personality_message),
        );
        let insert_at = initial_context
            .iter()
            .position(|m| matches!(m, ResponseItem::Message { role, .. } if role == "developer"))
            .map(|i| i + 1)
            .unwrap_or(0);
        initial_context.insert(insert_at, msg);
    }
    for item in &initial_context {
        rollout_items.push(RolloutItem::ResponseItem(item.clone()));
    }
    live_history.record_items(
        initial_context.iter(),
        reconstruction_turn.truncation_policy,
    );

    let user1 = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "first user".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&user1),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(user1.clone()));

    let assistant1 = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "assistant reply one".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&assistant1),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(assistant1.clone()));

    let summary1 = "summary one";
    let compacted1 = CompactedItem {
        message: summary1.to_string(),
        replacement_history: None,
        visible_replacement_history_len: None,
    };
    live_history.replace(vec![compacted1.clone().into()]);
    rollout_items.push(RolloutItem::Compacted(compacted1));

    let user2 = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "second user".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&user2),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(user2.clone()));

    let assistant2 = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "assistant reply two".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&assistant2),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(assistant2.clone()));

    let summary2 = "summary two";
    let compacted2 = CompactedItem {
        message: summary2.to_string(),
        replacement_history: None,
        visible_replacement_history_len: None,
    };
    live_history.replace(vec![compacted2.clone().into()]);
    rollout_items.push(RolloutItem::Compacted(compacted2));

    let user3 = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "third user".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&user3),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(user3));

    let assistant3 = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "assistant reply three".to_string(),
        }],
        phase: None,
    };
    live_history.record_items(
        std::iter::once(&assistant3),
        reconstruction_turn.truncation_policy,
    );
    rollout_items.push(RolloutItem::ResponseItem(assistant3));

    (
        rollout_items,
        live_history.for_prompt(&reconstruction_turn.model_info.input_modalities),
    )
}

#[tokio::test]
async fn rejects_escalated_permissions_when_policy_not_on_request() {
    use permissions_service::ExecPolicyApprovalRequest as ExecApprovalRequest;
    use protocol::models::SandboxPermissions;
    use protocol::protocol::AskForApproval;

    let (mut session, mut turn_context_raw) = make_session_and_context().await;
    let thread_runtime = std::sync::Weak::<crate::ThreadService>::new();
    session.services.tool_service = Arc::new(tool_service::ToolService::new(
        Arc::clone(&session.services.approval_service),
        Arc::clone(&session.services.command_service_api),
        Arc::clone(&session.services.goal_service),
        Arc::clone(&session.services.mcp_service),
        Arc::new(permissions_service::PermissionsService),
        thread_runtime,
    ));
    // Ensure policy is NOT OnRequest so the early rejection path triggers
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnFailure)
        .expect("test setup should allow updating approval policy");
    let session = Arc::new(session);
    session
        .self_weak
        .set(Arc::downgrade(&session))
        .expect("set session self reference");
    turn_context_raw.session = Arc::downgrade(&session);
    let turn_context = Arc::new(turn_context_raw);
    turn_context
        .self_weak
        .set(Arc::downgrade(&turn_context))
        .expect("set turn self reference");
    let tool_inputs = test_tool_inputs(Arc::clone(&session), Arc::clone(&turn_context));
    let specs =
        crate::session::turn::model_visible_tool_specs(&session, &turn_context, &tool_inputs);
    assert!(specs.iter().any(|spec| {
        matches!(spec, tool_service_api::ToolSpec::Function(tool) if tool.name == "exec_command")
    }));

    let command_script = "echo hi";
    let sandbox_permissions = SandboxPermissions::RequireEscalated;

    let call_id = "test-call".to_string();
    #[allow(deprecated)]
    let workdir = Some(turn_context.cwd.to_string_lossy().to_string());
    let resp = dispatch_exec_command_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        &call_id,
        serde_json::json!({
            "cmd": command_script,
            "workdir": workdir,
            "sandbox_permissions": sandbox_permissions,
            "justification": Some("test"),
        }),
    )
    .await;

    let Err(FunctionCallError::RespondToModel(output)) = resp else {
        panic!("expected approval policy rejection, got {resp:?}");
    };

    let expected = format!(
        "approval policy is {policy:?}; reject command — you cannot ask for escalated permissions if the approval policy is {policy:?}",
        policy = turn_context.approval_policy.value()
    );

    pretty_assertions::assert_eq!(output, expected);
    pretty_assertions::assert_eq!(session.granted_turn_permissions().await, None);

    // The rejection should not poison the non-escalated path for the same
    // command. Force DangerFullAccess so this check stays focused on approval
    // policy rather than platform-specific sandbox behavior.
    // Dispatch is finished. Take back the same context despite its self Weak;
    // the remaining manager check only reads its fields, not its lifecycle.
    let mut turn_context =
        Arc::try_unwrap(turn_context).expect("dispatch must release all strong turn references");
    turn_context.permission_profile = PermissionProfile::Disabled;

    let file_system_sandbox_policy = turn_context.file_system_sandbox_policy();
    let command = session
        .user_shell()
        .derive_exec_args(command_script, turn_context.tools_config.allow_login_shell);
    let exec_approval_requirement = session
        .services
        .exec_policy
        .create_exec_approval_requirement_for_command(ExecApprovalRequest {
            command: &command,
            approval_policy: turn_context.approval_policy.value(),
            permission_profile: turn_context.permission_profile(),
            file_system_sandbox_policy: &file_system_sandbox_policy,
            #[allow(deprecated)]
            sandbox_cwd: turn_context.cwd.as_path(),
            sandbox_permissions: SandboxPermissions::UseDefault,
            prefix_rule: None,
        })
        .await;
    assert!(matches!(
        exec_approval_requirement,
        ExecApprovalRequirement::Skip { .. }
    ));
}
#[tokio::test]
async fn session_start_hooks_only_load_from_trusted_project_layers() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let codex_home = temp.path().join("home");
    let project_root = temp.path().join("project");
    let nested = project_root.join("nested");
    let root_dot_codex = project_root.join(".morpheus");
    let nested_dot_codex = nested.join(".morpheus");

    std::fs::create_dir_all(&codex_home)?;
    std::fs::create_dir_all(&nested_dot_codex)?;
    std::fs::write(project_root.join(".git"), "gitdir: here")?;
    write_project_hooks(&root_dot_codex)?;
    write_project_hooks(&nested_dot_codex)?;
    write_project_trust_config(&codex_home, &[(&nested, TrustLevel::Trusted)]).await?;

    // Ignore any machine-level managed hooks so this test only observes the
    // project layers it wrote itself.
    let config = ConfigBuilder::without_managed_config_for_tests()
        .codex_home(codex_home)
        .fallback_cwd(Some(nested))
        .build()
        .await?;

    let hook_list = hooks::list_hooks(hooks::HooksConfig {
        feature_enabled: true,
        config_layer_stack: Some(
            crate::config::hook_config_layer_stack_from_config_layer_stack(
                &config.config_layer_stack,
            ),
        ),
        ..hooks::HooksConfig::default()
    });
    let expected_source_path = utils_absolute_path::AbsolutePathBuf::from_absolute_path(
        nested_dot_codex.join("hooks.json"),
    )?;
    assert_eq!(
        hook_list
            .hooks
            .iter()
            .map(|hook| &hook.source_path)
            .collect::<Vec<_>>(),
        vec![&expected_source_path],
    );
    assert_eq!(
        hook_list.hooks[0].trust_status,
        protocol::protocol::HookTrustStatus::Untrusted
    );
    assert!(preview_session_start_hooks(&config).await?.is_empty());

    Ok(())
}

#[tokio::test]
async fn session_start_hooks_require_project_trust_without_config_toml() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let project_root = temp.path().join("project");
    let nested = project_root.join("nested");
    let dot_codex = project_root.join(".morpheus");
    std::fs::create_dir_all(&nested)?;
    std::fs::write(project_root.join(".git"), "gitdir: here")?;
    write_project_hooks(&dot_codex)?;

    let cases = [
        ("unknown", Vec::<(&Path, TrustLevel)>::new(), 0_usize),
        (
            "untrusted",
            vec![(&project_root as &Path, TrustLevel::Untrusted)],
            0_usize,
        ),
        (
            "trusted",
            vec![(&project_root as &Path, TrustLevel::Trusted)],
            1_usize,
        ),
    ];

    for (name, trust_entries, expected_hooks) in cases {
        let codex_home = temp.path().join(format!("home_{name}"));
        std::fs::create_dir_all(&codex_home)?;
        write_project_trust_config(&codex_home, &trust_entries).await?;

        // Ignore any machine-level managed hooks so this test only observes the
        // project layers it wrote itself.
        let config = ConfigBuilder::without_managed_config_for_tests()
            .codex_home(codex_home)
            .fallback_cwd(Some(nested.clone()))
            .build()
            .await?;

        let hook_list = hooks::list_hooks(hooks::HooksConfig {
            feature_enabled: true,
            config_layer_stack: Some(
                crate::config::hook_config_layer_stack_from_config_layer_stack(
                    &config.config_layer_stack,
                ),
            ),
            ..hooks::HooksConfig::default()
        });
        assert_eq!(
            hook_list.hooks.len(),
            expected_hooks,
            "unexpected discovered hook count for {name}",
        );
        assert!(preview_session_start_hooks(&config).await?.is_empty());
        if expected_hooks == 1 {
            assert_eq!(
                hook_list.hooks[0].trust_status,
                protocol::protocol::HookTrustStatus::Untrusted
            );
        }
    }

    Ok(())
}

/// End-to-end wiring: `Session::prune_orphan_outputs` removes the stored orphan
/// and shifts `compact_window_start` left by only the pre-start removal count.
#[tokio::test]
async fn prune_orphan_outputs_shifts_compact_window_start() {
    use protocol::models::FunctionCallOutputPayload;

    let (session, _context) = make_session_and_context().await;
    {
        let mut state = session.state.lock().await;
        state.replace_history_with_compact_window_start(
            vec![
                ResponseItem::FunctionCallOutput {
                    call_id: "orphan".into(),
                    output: FunctionCallOutputPayload::from_text("ok".into()),
                },
                ResponseItem::Message {
                    id: None,
                    role: "user".into(),
                    content: vec![ContentItem::InputText { text: "a".into() }],
                    phase: None,
                },
                ResponseItem::Message {
                    id: None,
                    role: "assistant".into(),
                    content: vec![ContentItem::OutputText { text: "b".into() }],
                    phase: None,
                },
            ],
            None,
            Some(2),
        );
    }

    let removed = session.prune_orphan_outputs().await;
    assert_eq!(removed, 1, "the stored orphan must be pruned");

    let state = session.state.lock().await;
    assert_eq!(
        state.compact_replacement_history_len(),
        Some(1),
        "start must shift left by the one pre-start removal"
    );
    assert_eq!(state.history.raw_items().len(), 2);
}

/// Bootstrap safety: when no durable full record exists yet, an ordinary turn
/// must persist the FULL prepared sections (not identity-only), otherwise a
/// later resume would find no payload. This pins the `else` branch of
/// `record_context_updates_and_set_reference_context_item`.
#[tokio::test]
async fn record_context_updates_bootstrap_persists_full_sections_when_no_durable_record() {
    let (mut session, turn_context) = make_session_and_context().await;

    // Install an in-memory reference whose prepared display item owns a
    // non-empty section payload, but seed the display mirror so that NO durable
    // full record for that id exists yet (fresh session: nothing persisted).
    let full_display = protocol::items::InjectedContextItem {
        id: "bootstrap-ctx".to_string(),
        kind: Some(protocol::items::InjectedContextKind::Initialization),
        injection_reason: Some("initialization".to_string()),
        title: "Initialization Context".to_string(),
        preview: "2 sections".to_string(),
        sections: (0..2)
            .map(|order| protocol::items::InjectedContextSection {
                id: Some(format!("bootstrap-ctx:{order}")),
                kind: "other".to_string(),
                channel: Some("developer".to_string()),
                placement: Some("initialContext".to_string()),
                order: Some(order as u32),
                label: format!("section {order}"),
                text: format!("payload {order}"),
                structured: None,
            })
            .collect(),
    };
    let mut reference_item = session.reference_context_item_for_turn(&turn_context).await;
    reference_item.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
        developer_sections: Vec::new(),
        contextual_user_sections: Vec::new(),
        prepared_display_item: Some(full_display.clone()),
        assembly: None,
    });
    {
        let mut state = session.state.lock().await;
        state.set_reference_context_item(Some(reference_item));
    }
    let rollout_path = attach_thread_persistence(&mut session).await;

    session
        .record_context_updates_and_set_reference_context_item(&turn_context)
        .await;
    session.ensure_rollout_materialized().await;
    session.flush_rollout().await.expect("rollout should flush");

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let persisted_display = resumed
        .history
        .iter()
        .find_map(|item| match item {
            RolloutItem::TurnContext(ctx) => ctx
                .init_context_snapshot
                .as_ref()
                .and_then(|s| s.prepared_display_item.as_ref())
                .filter(|d| d.id == "bootstrap-ctx")
                .cloned(),
            _ => None,
        })
        .expect("a persisted TurnContext carrying the bootstrap display id");
    assert_eq!(
        persisted_display.sections.len(),
        2,
        "bootstrap must persist the FULL sections when no durable full record exists"
    );
    assert_eq!(persisted_display.sections, full_display.sections);
}

/// An MCP server push admitted through the session sink becomes a pending
/// `ResponseItem::McpInput` with connection-bound provenance, and the provider
/// projection renders the `<mcp_input>` marker with the connection-bound source.
/// Each push is treated as an independent input (there is no input id or dedup).
#[tokio::test]
async fn mcp_input_sink_enqueues_structured_mcp_input_for_next_turn() {
    let (mut session, context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));

    let sink = session.mcp_input_sink();
    sink.push(mcp_types::McpInputPush {
        server_name: "github".to_string(),
        text: None,
        attachments: Vec::new(),
        content: serde_json::json!({"hello": "world"}),
        source: None,
    })
    .await
    .expect("push should be admitted");
    sink.push(mcp_types::McpInputPush {
        server_name: "github".to_string(),
        text: None,
        attachments: Vec::new(),
        content: serde_json::json!({"hello": "again"}),
        source: None,
    })
    .await
    .expect("duplicate id push should still be admitted");

    let pending = session.get_pending_input().await;
    let inputs: Vec<&protocol::mcp_input::McpInput> = pending
        .iter()
        .filter_map(|item| match item {
            PendingInputItem::ResponseItem(ResponseItem::McpInput { input, .. }) => Some(input),
            _ => None,
        })
        .collect();
    assert_eq!(inputs.len(), 2, "both pushes are independent pending inputs");
    assert_eq!(inputs[0].kind, protocol::mcp_input::McpInputKind::McpServer);
    assert_eq!(inputs[0].server_name, "github");
    assert_eq!(inputs[0].content, serde_json::json!({"hello": "world"}));
    assert_eq!(inputs[1].content, serde_json::json!({"hello": "again"}));

    let projected = inputs[0].to_response_item();
    let ResponseItem::Message { content, role, .. } = projected else {
        panic!("mcp input should project to a user message");
    };
    assert_eq!(role, "user");
    let [ContentItem::InputText { text }] = content.as_slice() else {
        panic!("expected a single input-text content item");
    };
    assert!(text.starts_with("<mcp_input>"));
    assert!(text.ends_with("</mcp_input>"));
    // Content-only push keeps the legacy envelope: server name, no input id.
    assert!(text.contains("\"serverName\":\"github\""));
    assert!(!text.contains("\"inputId\""));

    // Durability: once drained into history (as a turn would), the input is
    // written to the rollout, so it survives restart and replays. `pending`
    // above already drained the queue.
    let drained_items: Vec<ResponseItem> =
        pending.into_iter().map(PendingInputItem::into_response_item).collect();
    session.record_conversation_items(&context, &drained_items).await;
    session.flush_rollout().await.expect("flush rollout");
    let raw = current_segment_raw_items(&session).await;
    let persisted: Vec<&protocol::mcp_input::McpInput> = raw
        .iter()
        .filter_map(|item| match item {
            RolloutItem::ResponseItem(ResponseItem::McpInput { input, .. }) => Some(input),
            _ => None,
        })
        .collect();
    assert_eq!(
        persisted.len(),
        2,
        "both MCP inputs must be persisted to the durable rollout"
    );
    assert_eq!(persisted[0].server_name, "github");
    assert_eq!(persisted[0].content, serde_json::json!({"hello": "world"}));
}

/// A pushed MCP input is assigned a stable id at the push source, so projecting
/// the same persisted item twice (e.g. two `thread/read` replays) yields the
/// same display id instead of a fresh uuid each time.
#[tokio::test]
async fn mcp_input_push_assigns_a_stable_id_across_projections() {
    let (session, _context) = make_session_and_context().await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));

    session
        .mcp_input_sink()
        .push(mcp_types::McpInputPush {
            server_name: "github".to_string(),
            text: Some("hi".to_string()),
            attachments: Vec::new(),
            content: serde_json::json!({}),
            source: None,
        })
        .await
        .expect("push should be admitted");

    let response_item = session
        .get_pending_input()
        .await
        .into_iter()
        .find_map(|item| match item {
            PendingInputItem::ResponseItem(item @ ResponseItem::McpInput { .. }) => Some(item),
            _ => None,
        })
        .expect("pushed mcp input");
    let ResponseItem::McpInput { id: Some(id), .. } = &response_item else {
        panic!("push source must assign a display id");
    };
    assert!(id.starts_with("mcp-input-"));

    let project_id = |item: &ResponseItem| match turn_items::parse_turn_item(item) {
        Some(TurnItem::McpInput(input)) => input.id,
        other => panic!("expected a projected McpInput item, got {other:?}"),
    };
    assert_eq!(project_id(&response_item), project_id(&response_item));
}

/// A push carrying the new `text`/`attachments` fields projects to a message
/// whose body is the text (not the inlined content JSON), and image attachments
/// with a data URL become `InputImage` parts.
#[tokio::test]
async fn mcp_input_sink_projects_text_and_image_attachments() {
    let (session, _context) = make_session_and_context().await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));

    let sink = session.mcp_input_sink();
    sink.push(mcp_types::McpInputPush {
        server_name: "github".to_string(),
        text: Some("deploy finished".to_string()),
        attachments: vec![protocol::mcp_input::McpAttachment {
            kind: Some("image".to_string()),
            mime: Some("image/png".to_string()),
            name: Some("shot.png".to_string()),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            ..protocol::mcp_input::McpAttachment::default()
        }],
        content: serde_json::json!({"legacy": true}),
        source: None,
    })
    .await
    .expect("push should be admitted");

    let pending = session.get_pending_input().await;
    let input = pending
        .iter()
        .find_map(|item| match item {
            PendingInputItem::ResponseItem(ResponseItem::McpInput { input, .. }) => Some(input),
            _ => None,
        })
        .expect("mcp input pending");
    assert_eq!(input.text.as_deref(), Some("deploy finished"));
    assert_eq!(input.attachments.len(), 1);

    let ResponseItem::Message { content, .. } = input.to_response_item() else {
        panic!("mcp input should project to a user message");
    };
    assert_eq!(content.len(), 3);
    let ContentItem::InputText { text: envelope } = &content[0] else {
        panic!("expected provenance envelope");
    };
    assert!(envelope.starts_with("<mcp_input>"));
    assert!(envelope.ends_with("</mcp_input>"));
    // Text-bearing push renders a source-only envelope (no server name/id).
    assert!(envelope.contains("\"source\":\"github\""));
    assert!(!envelope.contains("\"serverName\""));
    assert!(!envelope.contains("\"inputId\""));
    assert!(!envelope.contains("legacy"));
    assert_eq!(
        content[1],
        ContentItem::InputText {
            text: "deploy finished".to_string(),
        }
    );
    assert_eq!(
        content[2],
        ContentItem::InputImage {
            image_url: "data:image/png;base64,AAAA".to_string(),
            detail: None,
        }
    );
}

/// The canonical user-message projection is what gets persisted, so recording
/// it must keep the exact original image bytes. Compression happens only in
/// `for_prompt`.
#[tokio::test]
async fn recorded_user_prompt_keeps_original_image_bytes_in_rollout() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use image::ImageBuffer;
    use image::Rgba;

    let (mut session, context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;

    let mut png = ImageBuffer::from_pixel(2048, 1286, Rgba([250u8, 250, 250, 255]));
    for (x, y, pixel) in png.enumerate_pixels_mut() {
        *pixel = if (x / 3 + y / 3) % 2 == 0 {
            Rgba([16, 16, 16, 255])
        } else {
            Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 233) as u8, 255])
        };
    }
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(png)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("encode png");
    let png_bytes = encoded.into_inner();
    let original_url = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png_bytes));

    let input = vec![UserInput::Image {
        image_url: original_url.clone(),
        attachment_id: Some("img-raw".to_string()),
    }];
    let projected = model_input::project_user_input(input.clone());
    session
        .record_user_prompt_and_emit_turn_item(
            &context,
            &input,
            ResponseItem::from(projected.response_input_item),
            projected.model_input_provenance,
        )
        .await;
    session.flush_rollout().await.expect("flush rollout");

    let persisted = current_segment_raw_items(&session).await;
    let image_url = persisted
        .iter()
        .find_map(|item| match item {
            RolloutItem::ResponseItem(ResponseItem::Message { content, .. }) => content
                .iter()
                .find_map(|content| match content {
                    ContentItem::InputImage { image_url, .. } => Some(image_url.clone()),
                    _ => None,
                }),
            _ => None,
        })
        .expect("persisted image");
    assert_eq!(image_url, original_url);
}

/// Text parts of every user message in the live model history (the same
/// `ResponseItem`s sent to the model). Pre-existing contextual user messages
/// (environment/multi-agent context) are included, so callers select the
/// message they recorded.
async fn recorded_user_message_texts(session: &Session) -> Vec<Vec<String>> {
    session
        .clone_prompt_history_items()
        .await
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "user" => Some(
                content
                    .iter()
                    .filter_map(|part| match part {
                        ContentItem::InputText { text } => Some(text.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .collect()
}

/// Selects the recorded user message whose text parts contain `body`.
fn find_user_message_with_body<'a>(
    messages: &'a [Vec<String>],
    body: &str,
) -> &'a [String] {
    messages
        .iter()
        .find(|parts| parts.iter().any(|part| part == body))
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("no user message contains {body:?}: {messages:?}"))
}

async fn set_thread_source(session: &Session, thread_source: protocol::protocol::ThreadSource) {
    session
        .state
        .lock()
        .await
        .session_configuration
        .thread_source = Some(thread_source);
}

async fn record_text_user_prompt(session: &Session, context: &TurnContext, text: &str) {
    let input = vec![UserInput::Text {
        text: text.to_string(),
        text_elements: Vec::new(),
    }];
    let projected = model_input::project_user_input(input.clone());
    session
        .record_user_prompt_and_emit_turn_item(
            context,
            &input,
            ResponseItem::from(projected.response_input_item),
            projected.model_input_provenance,
        )
        .await;
}

#[tokio::test]
async fn client_thread_user_input_carries_visible_client_envelope() {
    let (session, context) = crate::test_support::make_session_and_context_with(
        Some(protocol::protocol::SessionSource::VSCode),
        |_| {},
    )
    .await;
    set_thread_source(&session, protocol::protocol::ThreadSource::User).await;

    record_text_user_prompt(&session, &context, "hello there").await;

    let messages = recorded_user_message_texts(&session).await;
    let texts = find_user_message_with_body(&messages, "hello there");
    let [envelope, body, ..] = texts else {
        panic!("expected envelope + body, got {texts:?}");
    };
    assert_eq!(
        envelope,
        r#"<mcp_input>{"source":"client"}</mcp_input>"#,
        "client envelope carries only the source, no server name or input id"
    );
    assert_eq!(body, "hello there");
}

#[tokio::test]
async fn non_client_threads_do_not_get_a_client_envelope() {
    // Sub-agent thread (thread_source = Subagent).
    let (subagent, sub_context) = crate::test_support::make_session_and_context_with(
        Some(protocol::protocol::SessionSource::VSCode),
        |_| {},
    )
    .await;
    set_thread_source(&subagent, protocol::protocol::ThreadSource::Subagent).await;
    record_text_user_prompt(&subagent, &sub_context, "child input").await;
    let sub_messages = recorded_user_message_texts(&subagent).await;
    let sub_texts = find_user_message_with_body(&sub_messages, "child input");
    assert!(
        sub_texts
            .iter()
            .all(|text| !protocol::mcp_input::is_client_provenance_envelope(text)),
        "sub-agent input must not get a client envelope: {sub_texts:?}"
    );
    assert_eq!(sub_texts, ["child input".to_string()]);

    // Exec-sourced thread with thread_source = User: still not an App client.
    let (exec, exec_context) = crate::test_support::make_session_and_context_with(
        Some(protocol::protocol::SessionSource::Exec),
        |_| {},
    )
    .await;
    set_thread_source(&exec, protocol::protocol::ThreadSource::User).await;
    record_text_user_prompt(&exec, &exec_context, "exec input").await;
    let exec_messages = recorded_user_message_texts(&exec).await;
    let exec_texts = find_user_message_with_body(&exec_messages, "exec input");
    assert_eq!(exec_texts, ["exec input".to_string()]);
}

#[test]
fn hook_input_text_strips_only_the_client_envelope() {
    let with_client = UserMessageItem::new(&[
        UserInput::Text {
            text: protocol::mcp_input::render_provenance_envelope("client"),
            text_elements: Vec::new(),
        },
        UserInput::Text {
            text: "real body".to_string(),
            text_elements: Vec::new(),
        },
    ]);
    assert_eq!(crate::session::turn::hook_input_message_text(&with_client), "real body");

    // A real MCP input envelope (a different source) must be preserved verbatim.
    let mcp_text = protocol::mcp_input::render_provenance_envelope("lark");
    let with_mcp = UserMessageItem::new(&[UserInput::Text {
        text: mcp_text.clone(),
        text_elements: Vec::new(),
    }]);
    assert_eq!(
        crate::session::turn::hook_input_message_text(&with_mcp),
        mcp_text
    );

    // Image-only client input has no trailing text: the hook must see the empty
    // string, never the envelope JSON.
    let image_only = UserMessageItem::new(&[
        UserInput::Text {
            text: protocol::mcp_input::render_provenance_envelope("client"),
            text_elements: Vec::new(),
        },
        UserInput::Image {
            image_url: "data:image/png;base64,AAAA".to_string(),
            attachment_id: None,
        },
    ]);
    assert_eq!(
        crate::session::turn::hook_input_message_text(&image_only),
        ""
    );
}

#[tokio::test]
async fn queue_model_observed_display_event_caps_one_item_history() {
    let (sess, _tc, _rx) = make_session_and_context_with_rx().await;
    for index in 0..80 {
        sess.queue_model_observed_display_event(
            "cmd-1".to_string(),
            EventMsg::Warning(WarningEvent {
                message: format!("notification {index}"),
            }),
        )
        .await;
    }
    let pending = sess.model_observed_display_events.lock().await;
    let events = pending.get("cmd-1").expect("deferred events kept");
    assert_eq!(events.len(), 64, "one item's deferred events stay bounded");
    let first = match &events[0] {
        EventMsg::Warning(warning) => warning.message.as_str(),
        other => panic!("unexpected event: {other:?}"),
    };
    let last = match &events[63] {
        EventMsg::Warning(warning) => warning.message.as_str(),
        other => panic!("unexpected event: {other:?}"),
    };
    assert_eq!(first, "notification 16", "oldest events are dropped first");
    assert_eq!(last, "notification 79", "the newest event survives");
}

#[tokio::test]
async fn aborting_turn_discards_deferred_model_observed_display_events() {
    let (sess, tc, _rx) = make_session_and_context_with_rx().await;
    sess.spawn_task(
        Arc::clone(&tc),
        Vec::new(),
        NeverEndingTask {
            kind: TaskKind::Regular,
            listen_to_cancellation_token: true,
        },
    )
    .await;

    let notification = ResponseItem::CommandExecutionNotification {
        id: Some("cmd-1:notification:exit".to_string()),
        command_item_id: "cmd-1".to_string(),
        kind: protocol::models::CommandExecutionNotificationKind::Exit,
        message: "Command exit notification received.".to_string(),
        output: None,
        exit_code: Some(0),
        created_at_ms: 1234,
    };
    let observed_event = EventMsg::ExecCommandEnd(protocol::protocol::ExecCommandEndEvent {
        call_id: "cmd-1".to_string(),
        process_id: Some("1".to_string()),
        turn_id: tc.sub_id.clone(),
        completed_at_ms: 1235,
        command: vec!["sh".to_string(), "-c".to_string(), "echo done".to_string()],
        #[allow(deprecated)]
        cwd: tc.cwd.clone(),
        parsed_cmd: Vec::new(),
        source: protocol::protocol::ExecCommandSource::UnifiedExecStartup,
        interaction_input: None,
        notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
        stdout: String::new(),
        stderr: String::new(),
        aggregated_output: String::new(),
        exit_code: 0,
        duration: Duration::from_millis(10),
        formatted_output: String::new(),
        status: protocol::protocol::ExecCommandStatus::Completed,
    });

    thread_service_api::ThreadContextCapability::append_conversation_item_with_observed_event(
        sess.as_ref(),
        notification,
        observed_event,
    )
    .await
    .expect("append pending command notification");
    assert_eq!(
        sess.model_observed_display_events.lock().await.len(),
        1,
        "deferred display event should be queued while the item is pending"
    );

    sess.abort_all_tasks(TurnAbortReason::Replaced).await;
    assert!(
        sess.model_observed_display_events.lock().await.is_empty(),
        "aborting the turn must drop deferred display events for discarded pending input"
    );
}
