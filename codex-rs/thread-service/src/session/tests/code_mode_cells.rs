use super::*;
use pretty_assertions::assert_eq;
use code_mode_api::FunctionCallOutputContentItem as CellContent;
use code_mode_api::RuntimeResponse;
use protocol::models::CodeModeCellStatus;

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn ephemeral_active_shutdown_and_channel_close_preserve_pending_work() {
    for shutdown_op in [false, true] {
        let (_, config_turn) = make_session_and_context().await;
        let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
            AuthMethod::from_api_key("dummy"),
            config_turn.config.model_provider.clone(),
            crate::test_support::model_provider_factory_for_tests(),
            config_turn.config.codex_home.to_path_buf(),
            Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        );
        // This existing helper constructs Session::new with config.ephemeral,
        // rather than detaching a persistent session's writer.
        let (session, events) = make_session_with_history_source_and_agent_control_and_rx(
            InitialHistory::New, SessionSource::Exec, manager.agent_control(),
        ).await.unwrap();
        assert!(session.get_config().await.ephemeral);
        assert!(session.live_thread().is_none());
        let origin = session.new_default_turn().await.expect("default turn context");
        session.spawn_task(origin.clone(), Vec::new(), NeverEndingTask {
            kind: TaskKind::Regular, listen_to_cancellation_token: true,
        }).await;
        let active_input = PendingInputItem::from(user_message("active pending"));
        let idle_input = PendingInputItem::from(user_message("idle pending"));
        session.active_turn.lock().await.as_ref().unwrap()
            .turn_state.lock().await.push_pending_input(active_input.clone());
        session.idle_pending_input.lock().await.push(idle_input.clone());
        let (sender, receiver) = async_channel::bounded(1);
        if shutdown_op {
            sender.send(QueuedSubmission::new(
                Submission { id: "ephemeral-shutdown".into(), op: Op::Shutdown, trace: None },
                &session,
            ))
                .await.unwrap();
        }
        drop(sender);
        submission_loop(session.clone(), origin.config.clone(), SubmissionReceiver(receiver)).await;
        assert!(session.active_turn.lock().await.is_none());
        assert!(session.code_mode_shutdown_tasks.lock().await.is_empty());
        assert_eq!(*session.idle_pending_input.lock().await, vec![active_input, idle_input]);
        let mut aborted = 0;
        let mut completed = 0;
        while let Ok(event) = events.try_recv() {
            match event.msg {
                EventMsg::TurnAborted(event) => {
                    assert_eq!(event.turn_id.as_deref(), Some(origin.sub_id.as_str()));
                    assert_eq!(event.reason, TurnAbortReason::Interrupted);
                    aborted += 1;
                }
                EventMsg::ShutdownComplete => completed += 1,
                EventMsg::TurnStarted(_) => panic!("shutdown restarted pending work"),
                EventMsg::Error(error) => panic!("ephemeral shutdown failed: {error:?}"),
                _ => {}
            }
        }
        assert_eq!(aborted, 1);
        assert_eq!(completed, usize::from(shutdown_op));
    }
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn persistent_shutdown_without_writer_retains_failed_settlement() {
    let (mut session, mut origin) = make_session_and_context().await;
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"), origin.config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        origin.config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    session.services.agent_control = manager.agent_control();
    let (sender, events) = async_channel::unbounded();
    session.tx_event = sender;
    assert!(!origin.config.ephemeral);
    assert!(session.live_thread().is_none());
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    session.spawn_task(origin.clone(), Vec::new(), NeverEndingTask {
        kind: TaskKind::Regular, listen_to_cancellation_token: true,
    }).await;
    let pending = PendingInputItem::from(user_message("keep on failed shutdown"));
    session.active_turn.lock().await.as_ref().unwrap()
        .turn_state.lock().await.push_pending_input(pending.clone());
    for _ in 0..2 {
        assert!(!crate::session::handlers::shutdown(&session, "missing-writer".into()).await);
        {
            let active = session.active_turn.lock().await;
            assert_eq!(active.as_ref().unwrap().turn_state.lock().await.pending_input(), &[pending.clone()]);
        }
        assert_eq!(session.code_mode_shutdown_tasks.lock().await.len(), 1);
    }
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event.msg, EventMsg::TurnAborted(_) | EventMsg::ShutdownComplete));
    }
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn shutdown_finalizer_cancel_at_last_lock_preserves_pending_until_retry() {
    let (session, origin, events, _manager) = cell_execution_fixture().await;
    let rollout = session.current_rollout_path().await.unwrap().unwrap();
    session.spawn_task(origin.clone(), Vec::new(), NeverEndingTask {
        kind: TaskKind::Regular, listen_to_cancellation_token: true,
    }).await;
    let active_input = PendingInputItem::from(user_message("active before shutdown"));
    let idle_input = PendingInputItem::from(user_message("idle before shutdown"));
    let mail_input = PendingInputItem::from(user_message("mail before shutdown"));
    session.active_turn.lock().await.as_ref().unwrap()
        .turn_state.lock().await.push_pending_input(active_input.clone());
    session.idle_pending_input.lock().await.push(idle_input.clone());
    session.mailbox.send(mail_input.clone());

    // A queued writer blocks subsequent readers. This proves shutdown has
    // finished the notification drain and reached the real MCP teardown.
    let mcp = session.services.mcp_connection_manager.read().await;
    let worker = session.clone();
    let waiter = tokio::spawn(async move {
        crate::session::handlers::shutdown(&worker, "finalizer-cancel".into()).await
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if session.services.mcp_connection_manager.try_read().is_err() {
                break;
            }
            tokio::task::yield_now().await;
        }
    }).await.expect("shutdown is queued for the MCP write lock after owner settlement");
    let mut mailbox = session.mailbox_rx.lock().await;
    drop(mcp);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if session.idle_pending_input.try_lock().is_err() {
                break;
            }
            tokio::task::yield_now().await;
        }
    }).await.expect("finalizer owns idle input and is waiting for the last mailbox lock");
    waiter.abort();
    assert!(waiter.await.unwrap_err().is_cancelled());
    {
        let active = session.active_turn.lock().await;
        assert!(active.as_ref().unwrap().tasks.is_empty());
        assert_eq!(active.as_ref().unwrap().turn_state.lock().await.pending_input(), &[active_input.clone()]);
    }
    assert_eq!(*session.idle_pending_input.lock().await, vec![idle_input.clone()]);
    assert_eq!(mailbox.pending().cloned().collect::<Vec<_>>(), vec![mail_input.clone()]);
    drop(mailbox);
    assert!(crate::session::handlers::shutdown(&session, "finalizer-retry".into()).await);
    assert!(session.active_turn.lock().await.is_none());
    assert_eq!(*session.idle_pending_input.lock().await, vec![active_input, idle_input]);
    assert_eq!(session.mailbox_rx.lock().await.pending().cloned().collect::<Vec<_>>(), vec![mail_input]);
    let raw = RolloutRecorder::load_rollout_items(&rollout).await.unwrap().0;
    assert_eq!(raw.iter().filter(|item| matches!(item,
        RolloutItem::EventMsg(EventMsg::TurnAborted(event))
            if event.turn_id.as_deref() == Some(origin.sub_id.as_str())
    )).count(), 1);
    let mut completions = 0;
    let mut aborts = 0;
    while let Ok(event) = events.try_recv() {
        match event.msg {
            EventMsg::TurnAborted(event) => {
                assert_eq!(event.turn_id.as_deref(), Some(origin.sub_id.as_str()));
                assert_eq!(event.reason, TurnAbortReason::Interrupted);
                aborts += 1;
            }
            EventMsg::ShutdownComplete => completions += 1,
            EventMsg::Error(error) => panic!("shutdown failed: {error:?}"),
            EventMsg::TurnStarted(_) => panic!("shutdown restarted queued input"),
            _ => {}
        }
    }
    assert_eq!(aborts, 1);
    assert_eq!(completions, 1);
}

#[tokio::test]
async fn failed_shutdown_still_aborts_mcp_idle_scan_handle() {
    let (mut session, mut origin) = make_session_and_context().await;
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"), origin.config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        origin.config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    session.services.agent_control = manager.agent_control();
    let (sender, _events) = async_channel::unbounded();
    session.tx_event = sender;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    session.spawn_mcp_idle_release_scan(Duration::from_secs(60)).await;
    assert!(session.mcp_idle_scan_handle.lock().await.is_some());
    session.spawn_task(origin.clone(), Vec::new(), NeverEndingTask {
        kind: TaskKind::Regular, listen_to_cancellation_token: true,
    }).await;
    // Force a failure in `settle_all_tasks_for_code_mode_shutdown`, which used
    // to return before the idle-scan handle was aborted.
    *session.code_mode_output_error.lock().await = Some("forced settlement failure".into());
    assert!(!crate::session::handlers::shutdown(&session, "failed-settlement".into()).await);
    assert!(
        session.mcp_idle_scan_handle.lock().await.is_none(),
        "failed shutdown must still abort the idle-release scan that holds Arc<Session>",
    );
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn shutdown_notification_drain_cancel_preserves_current_tail_and_order() {
    for outcome in [0, 1, 2] {
        let (mut session, mut origin) = make_session_and_context().await;
        let rollout = attach_thread_persistence(&mut session).await;
        let persistence = session.services.live_thread.clone().unwrap();
        let entered = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        let failure = match outcome {
            0 => CompactCheckpointFailure::CellAppendPause { entered: entered.clone(), resume: resume.clone() },
            1 => CompactCheckpointFailure::CellFlushPause { entered: entered.clone(), resume: resume.clone() },
            _ => CompactCheckpointFailure::CellFlushSuccessPause { entered: entered.clone(), resume: resume.clone() },
        };
        session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
            inner: persistence.clone(), failure, cache_control: None,
        }));
        let session = Arc::new(session);
        let _ = session.self_weak.set(Arc::downgrade(&session));
        origin.session = Arc::downgrade(&session);
        let origin = Arc::new(origin);
        let mut notifications = Vec::new();
        for sequence in 0..3 {
            let item = ResponseItem::CodeModeCellNotification {
                id: Some(format!("shutdown-drain-{sequence}")),
                origin_turn_id: origin.sub_id.clone(), origin_call_id: "drain-call".into(),
                cell_id: "drain-cell".into(), status: CodeModeCellStatus::Completed,
                content: vec![ContentItem::InputText { text: sequence.to_string() }],
            };
            let permit = Arc::new(session.code_mode_output_budget.clone().try_acquire_owned().unwrap());
            notifications.push(Arc::new(thread_service_api::CodeModePendingNotification::new(
                item, origin.clone(), permit,
            )));
        }
        let user = PendingInputItem::from(user_message("keep user"));
        session.idle_pending_input.lock().await.extend([
            PendingInputItem::CodeModeNotification(notifications[0].clone()),
            user.clone(),
            PendingInputItem::CodeModeNotification(notifications[1].clone()),
        ]);
        session.mailbox.send(PendingInputItem::CodeModeNotification(notifications[2].clone()));
        // Cancellation while waiting for a queue lock must not dequeue anything.
        let idle = session.idle_pending_input.lock().await;
        let worker = session.clone();
        let waiter = tokio::spawn(async move { worker.drain_code_mode_notifications_for_shutdown().await });
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if session.code_mode_output_commit.try_lock().is_err() {
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.expect("drain holds commit ownership while waiting for the held queue lock");
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        assert_eq!(idle.len(), 3);
        drop(idle);
        assert!(session.retained_code_mode_notification_for_test().await.is_none());

        let worker = session.clone();
        let waiter = tokio::spawn(async move { worker.drain_code_mode_notifications_for_shutdown().await });
        tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        assert!(Arc::ptr_eq(
            &session.retained_code_mode_notification_for_test().await.unwrap(), &notifications[0],
        ));
        assert_eq!(session.idle_pending_input.lock().await.len(), 2);
        resume.notify_one();
        if outcome == 2 {
            // Each later notification reaches the same real flush boundary.
            let worker = session.clone();
            let retry = tokio::spawn(async move { worker.drain_code_mode_notifications_for_shutdown().await });
            for _ in 0..2 {
                tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
                resume.notify_one();
            }
            assert!(retry.await.unwrap().is_ok());
            assert_eq!(*session.idle_pending_input.lock().await, vec![user]);
            assert!(session.mailbox_rx.lock().await.pending().next().is_none());
        } else {
            assert!(session.drain_code_mode_notifications_for_shutdown().await.is_err());
            assert!(Arc::ptr_eq(
                &session.retained_code_mode_notification_for_test().await.unwrap(), &notifications[0],
            ));
            let idle = session.idle_pending_input.lock().await;
            assert_eq!(idle.len(), 2);
            assert_eq!(idle[0], user);
            assert!(matches!(&idle[1], PendingInputItem::CodeModeNotification(item)
                if Arc::ptr_eq(item, &notifications[1])));
            drop(idle);
            assert!(session.mailbox_rx.lock().await.pending().any(|item| matches!(item,
                PendingInputItem::CodeModeNotification(item) if Arc::ptr_eq(item, &notifications[2])
            )));
        }
        persistence.flush().await.unwrap();
        let raw = RolloutRecorder::load_rollout_items(&rollout).await.unwrap().0;
        let ids = raw.iter().filter_map(|item| match item {
            RolloutItem::ResponseItem(ResponseItem::CodeModeCellNotification { id, .. }) => id.clone(),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(ids, if outcome == 2 {
            vec!["shutdown-drain-0", "shutdown-drain-1", "shutdown-drain-2"]
        } else { vec!["shutdown-drain-0"] });
        let before = tokio::fs::read(&rollout).await.unwrap();
        assert_eq!(session.drain_code_mode_notifications_for_shutdown().await.is_ok(), outcome == 2);
        persistence.flush().await.unwrap();
        assert_eq!(tokio::fs::read(&rollout).await.unwrap(), before);
    }
}

#[test]
#[serial_test::serial(code_mode_exec_yield_override)]
fn normal_done_cell_output_automatically_starts_a_fresh_model_turn() {
    super::run_with_runtime_stack(|| async {
        if let Err(err) =
            normal_done_cell_output_automatically_starts_a_fresh_model_turn_inner().await
        {
            panic!("{err:?}");
        }
    });
}

async fn normal_done_cell_output_automatically_starts_a_fresh_model_turn_inner()
-> anyhow::Result<()> {
    let server = start_mock_server().await;
    // The foreground exec yield is a fixed 10s default; shrink it for this test
    // so the cell hands off to the background quickly, then emits its terminal.
    let _restore_yield = code_mode::set_exec_yield_time_ms_for_test(200);
    // The cell must still be running when the initial turn completes. If it
    // finishes while that turn is still active (e.g. while the second model
    // request is in flight), the terminal notification is drained into the
    // *current* turn instead of waking a fresh continuation turn, and this test
    // then waits for a TurnStarted that never comes. Keep a wide margin over the
    // 200ms foreground yield so the 500ms race cannot re-appear on a slow CI
    // runner.
    let script = "await new Promise(r => setTimeout(r, 2000)); text('after-normal-done');";
    mount_sse_sequence(&server, vec![
        sse(vec![
            ev_response_created("cell-call"),
            core_test_support::responses::ev_custom_tool_call("live-cell", "exec", script),
            ev_completed("cell-call"),
        ]),
        sse(vec![
            ev_response_created("initial-final"),
            ev_assistant_message("initial-answer", "The cell continues in the background."),
            ev_completed("initial-final"),
        ]),
        sse(vec![
            ev_response_created("automatic-follow-up"),
            ev_assistant_message("follow-up-answer", "Received the cell result."),
            ev_completed("automatic-follow-up"),
        ]),
    ]).await;
    let mut builder = test_codex()
        .with_code_mode_runtime(Arc::new(code_mode::V8CodeModeRuntimeFactory::default()))
        .with_config(|config| { config.model_provider.supports_websockets = false; });
    let test = builder.build(&server).await?;
    test.submit_turn("Start the background cell.").await?;
    // submit_turn consumed the original normal TurnComplete. No user input or
    // manual scheduler call is issued below.
    let mut cell_origin = None;
    let mut saw_cell_text = false;
    let mut continuation = None;
    let mut cache_checkpoints = Vec::new();
    let continuation_loop = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let event = test.codex.next_event().await?;
            match event.msg {
                EventMsg::CodeModeCellNotificationCompleted(notification) => {
                    assert!(!matches!(notification.status, CodeModeCellStatus::Failed | CodeModeCellStatus::Terminated),
                        "unexpected notification: {notification:?}");
                    saw_cell_text |= notification.content.iter().any(|item| matches!(
                        item, ContentItem::InputText { text } if text == "after-normal-done"
                    ));
                    cell_origin = Some(notification.origin_turn_id);
                }
                EventMsg::TurnStarted(turn) => continuation = Some(turn.turn_id),
                EventMsg::TokenCount(usage) => {
                    if let Some(checkpoint) = usage.cache_usage {
                        assert_eq!(checkpoint.turn_id.as_deref(), Some(event.id.as_str()));
                        cache_checkpoints.push(checkpoint);
                    }
                }
                EventMsg::TurnComplete(turn) if continuation.as_ref() == Some(&turn.turn_id) => break,
                EventMsg::TurnAborted(abort) => panic!("normal continuation was aborted: {abort:?}"),
                _ => {}
            }
        }
        Ok::<_, protocol::error::ProtocolErr>(())
    }).await;
    // Report a timeout/failure directly: if it propagated as an `Err` out of
    // this function, `server` would be dropped first and wiremock's drop-time
    // expectation check would panic with "Expected == 3, matched 2" and hide
    // the real cause.
    match continuation_loop {
        Ok(Ok(())) => {}
        Ok(Err(err)) => panic!("continuation event loop failed: {err:?}"),
        Err(_) => panic!(
            "timed out waiting for the automatic continuation turn: cell_origin={cell_origin:?}, \
             continuation={continuation:?}, saw_cell_text={saw_cell_text}"
        ),
    }
    assert!(cell_origin.is_some());
    assert!(saw_cell_text);
    assert!(continuation.is_some());
    assert_ne!(cell_origin, continuation);
    let continuation_cache = cache_checkpoints.iter()
        .filter(|checkpoint| checkpoint.turn_id.as_ref() == continuation.as_ref())
        .collect::<Vec<_>>();
    assert!(continuation_cache.first().is_some_and(|checkpoint| !checkpoint.settled),
        "the automatic continuation must publish its own pending cache scope");
    assert!(continuation_cache.last().is_some_and(|checkpoint| checkpoint.settled),
        "the same continuation must durably close its cache scope before Done");
    // The third `/v1/responses` request is issued asynchronously as the cell
    // result is folded back into a fresh model turn. Waiting for the
    // continuation `TurnComplete` does not guarantee wiremock has already
    // recorded that request, and `MockServer`'s expectation is verified when it
    // drops at the end of this function. Bounded-poll the recorded requests so
    // the drop-time verification always sees all three, and so a real miss
    // fails with a clear count instead of a wiremock-internal panic.
    let responses = wait_for_responses_requests(&server, 3, Duration::from_secs(15)).await;
    assert!(responses[2]["input"].to_string().contains("after-normal-done"));
    assert!(responses.iter().all(|request| !request["tools"].to_string().contains(r#""name":"wait""#)));
    Ok(())
}

/// Polls the mock server until it has recorded at least `expected` POSTs to
/// `/v1/responses`, returning their parsed bodies. Bounded by `timeout`; on
/// timeout panics with the observed count so the race is diagnosable.
async fn wait_for_responses_requests(
    server: &wiremock::MockServer,
    expected: usize,
    timeout: Duration,
) -> Vec<serde_json::Value> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let responses = server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == "/v1/responses")
            .map(|request| serde_json::from_slice::<serde_json::Value>(&request.body).unwrap())
            .collect::<Vec<_>>();
        if responses.len() >= expected {
            return responses;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!(
                "timed out after {timeout:?} waiting for {expected} /v1/responses requests; \
                 observed {}",
                responses.len()
            );
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn cell_execution_fixture() -> (
    Arc<Session>, Arc<TurnContext>, async_channel::Receiver<Event>, crate::ThreadService,
) {
    cell_execution_fixture_with_failure(None, false).await
}

async fn cell_execution_fixture_with_failure(
    failure: Option<CompactCheckpointFailure>,
    ephemeral_with_writer: bool,
) -> (
    Arc<Session>, Arc<TurnContext>, async_channel::Receiver<Event>, crate::ThreadService,
) {
    let (mut session, mut origin) = make_session_and_context().await;
    if ephemeral_with_writer {
        let mut config = (*origin.config).clone();
        config.ephemeral = true;
        origin.config = Arc::new(config);
        session.state.get_mut().session_configuration.original_config_do_not_use = origin.config.clone();
    }
    // AgentControl retains a weak manager reference. Keep the real manager alive
    // in the caller so idle continuation admission uses the normal restart gate.
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        origin.config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        origin.config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    session.services.agent_control = manager.agent_control();
    origin.dynamic_tools.push(protocol::dynamic_tools::DynamicToolSpec {
        namespace: None,
        name: "callback_probe".into(),
        description: "Test callback cancellation through real tool dispatch".into(),
        input_schema: serde_json::json!({"type":"object","properties":{}}),
        defer_loading: false,
    });
    let (sender, receiver) = async_channel::unbounded();
    session.tx_event = sender;
    let runtime = std::sync::Weak::<crate::ThreadService>::new();
    session.services.tool_service = Arc::new(tool_service::ToolService::new(
        Arc::clone(&session.services.approval_service),
        Arc::clone(&session.services.command_service_api),
        Arc::clone(&session.services.goal_service),
        Arc::clone(&session.services.mcp_service),
        Arc::new(permissions_service::PermissionsService),
        runtime,
    ));
    attach_thread_persistence(&mut session).await;
    if let Some(failure) = failure {
        session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
            inner: session.services.live_thread.clone().unwrap(), failure, cache_control: None,
        }));
    }
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    let _ = origin.self_weak.set(Arc::downgrade(&origin));
    (session, origin, receiver, manager)
}

async fn nested_tool_dispatch(
    session: Arc<Session>, origin: Arc<TurnContext>, cancellation: CancellationToken,
) -> Result<tool_service_api::ToolCallOutcome, FunctionCallError> {
    session.dispatch_code_mode_nested(
        origin.clone(),
        test_tool_inputs(session.clone(), origin),
        Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
        tool_service_api::ToolCall {
            call_id: uuid::Uuid::new_v4().to_string(),
            tool_name: tool_service_api::ToolName::plain("list_commands"),
            payload: ToolPayload::Function { arguments: "{}".into() },
        },
        "nested-tool-display".into(),
        ToolCallSource::CodeMode {
            cell_id: "execution-cell".into(),
            runtime_tool_call_id: "nested-tool".into(),
        },
        model_service_api::unavailable_model_attempt_context(),
        cancellation,
    ).await
}

#[tokio::test]
async fn nested_tool_uses_original_active_or_distinct_continuation_owner() {
    for original_active in [true, false] {
        let (session, origin, events, _manager) = cell_execution_fixture().await;
        if original_active { start_poll_event_test_turn(&session, &origin).await; }
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            nested_tool_dispatch(session.clone(), origin.clone(), CancellationToken::new()),
        ).await;
        let result = match result {
            Ok(result) => result.expect("real function tool dispatch"),
            Err(error) => {
                let owner = tokio::time::timeout(Duration::from_millis(100), session.active_turn_id()).await;
                let queued = tokio::time::timeout(Duration::from_millis(100), session.code_mode_pending_count_for_test()).await;
                panic!("nested operation did not finish: {error}; original_active={original_active}; owner={owner:?}; queued={queued:?}");
            }
        };
        assert!(matches!(result, tool_service_api::ToolCallOutcome::ReturnToModel(_)));
        let execution_owner = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let event = events.recv().await.unwrap();
                if matches!(event.msg, EventMsg::BuiltinToolCallCompleted(_)) { break event.id; }
            }
        }).await.unwrap();
        if original_active {
            assert_eq!(execution_owner, origin.sub_id);
        } else {
            assert_ne!(execution_owner, origin.sub_id, "Done origin cannot be revived");
        }
        session.close_code_mode_continuations().await;
        session.join_code_mode_continuations().await.unwrap();
        session.abort_all_tasks(TurnAbortReason::Interrupted).await;
    }
}

#[tokio::test]
async fn cancelling_queued_nested_call_does_not_wait_for_or_borrow_other_active_turn() {
    let (session, origin, events, _manager) = cell_execution_fixture().await;
    let other = session.new_default_turn_with_sub_id("other-active".into()).await.expect("turn context");
    start_poll_event_test_turn(&session, &other).await;
    let cancel = CancellationToken::new();
    let invocation = tokio::spawn(nested_tool_dispatch(session.clone(), origin.clone(), cancel.clone()));
    tokio::time::timeout(Duration::from_secs(2), async {
        while session.code_mode_pending_count_for_test().await != 1 {
            tokio::task::yield_now().await;
        }
    }).await.expect("cancel only after the operation is actually queued");
    assert!(!invocation.is_finished());
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(2), invocation)
        .await.expect("unissued queued call must settle without stopping the other turn")
        .unwrap();
    assert!(matches!(result, Err(FunctionCallError::RespondToModel(_))));
    assert_eq!(session.active_turn_id().await.as_deref(), Some("other-active"));
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event.msg, EventMsg::BuiltinToolCallStarted(_)),
            "cancelled call must never dispatch");
    }
    let next = tokio::spawn(nested_tool_dispatch(session.clone(), origin.clone(), CancellationToken::new()));
    tokio::time::timeout(Duration::from_secs(2), async {
        while session.code_mode_pending_count_for_test().await != 1 {
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
    assert!(!next.is_finished());
    session.abort_all_tasks(TurnAbortReason::Replaced).await;
    session.maybe_start_turn_for_pending_work().await;
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), next).await.unwrap().unwrap(),
        Ok(tool_service_api::ToolCallOutcome::ReturnToModel(_))
    ));
    let owner = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = events.recv().await.unwrap();
            if matches!(event.msg, EventMsg::BuiltinToolCallCompleted(_)) { break event.id; }
        }
    }).await.unwrap();
    assert_ne!(owner, origin.sub_id);
    assert_ne!(owner, other.sub_id, "another active turn cannot lend its execution identity");
    session.close_code_mode_continuations().await;
    session.join_code_mode_continuations().await.unwrap();
    session.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn mcp_elicitation_rechecks_owner_after_manager_wait_and_turn_replacement() {
    let (session, origin, events) = make_session_and_context_with_rx().await;
    let _ = origin.self_weak.set(Arc::downgrade(&origin));
    let other = session.new_default_turn_with_sub_id("elicitation-other".into()).await.expect("turn context");
    start_poll_event_test_turn(&session, &origin).await;
    assert!(crate::session_capability::approval_origin_active(origin.as_ref()).await);
    let manager = session.services.mcp_connection_manager.write().await;
    let caller_session = session.clone();
    let caller_origin = origin.clone();
    let caller = tokio::spawn(async move {
        caller_session.request_mcp_server_elicitation(
            caller_origin.as_ref(),
            protocol::mcp::RequestId::String("old-origin-request".into()),
            mcp_types::McpServerElicitationRequestParams {
                thread_id: caller_session.conversation_id.to_string(),
                turn_id: Some(caller_origin.sub_id.clone()),
                server_name: "owner-race".into(),
                request: mcp_types::McpServerElicitationRequest::Form {
                    meta: None,
                    message: "approval from a finished origin".into(),
                    requested_schema: serde_json::from_value(serde_json::json!({
                        "type": "object", "properties": {},
                    })).unwrap(),
                },
            },
        ).await
    });
    tokio::task::yield_now().await;
    session.abort_all_tasks(TurnAbortReason::Replaced).await;
    start_poll_event_test_turn(&session, &other).await;
    drop(manager);
    assert!(tokio::time::timeout(Duration::from_secs(2), caller).await.unwrap().unwrap().is_none());
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event.msg, EventMsg::ElicitationRequest(_)));
    }
    assert_eq!(session.active_turn_id().await, Some(other.sub_id.clone()));
    session.abort_all_tasks(TurnAbortReason::Replaced).await;
}

#[tokio::test]
async fn shutdown_cannot_settle_issued_dynamic_effect_without_its_real_response() {
    for (ephemeral_with_writer, fail) in [(false, false), (false, true), (true, true)] {
    let entered = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Notify::new());
    let (session, origin, events, _manager) = cell_execution_fixture_with_failure(Some(
        CompactCheckpointFailure::ShutdownAbortPause { entered: entered.clone(), resume: resume.clone(), fail },
    ), ephemeral_with_writer).await;
    let rollout_path = session.current_rollout_path().await.unwrap().unwrap();
    let known = protocol::protocol::CacheUsageSnapshot {
        epoch_id: "shared-epoch".into(), reported_requests: "1".into(), ended_requests: Some("1".into()),
        reported_usage: None,
        generation: None,
        result: protocol::protocol::CacheUsageResult::Known { input_tokens: "10".into(), cached_input_tokens: "5".into() },
    };
    let baseline = [
    RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
        info: None, rate_limits: None,
        cache_usage: Some(protocol::protocol::CacheUsageCheckpoint {
            snapshot: crate::cache_usage::CacheUsageState::new("shared-epoch".into()).snapshot(),
            turn_id: Some("previous".into()), settled: false,
        }),
    })),
    RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
        info: None, rate_limits: None,
        cache_usage: Some(protocol::protocol::CacheUsageCheckpoint {
            snapshot: known.clone(), turn_id: Some("previous".into()), settled: true,
        }),
    }))];
    let writer = session.services.live_thread.clone().unwrap();
    writer.append_items(&baseline).await.unwrap();
    writer.flush().await.unwrap();
    *session.cache_usage.lock().unwrap() = crate::cache_usage::CacheUsageState::from_rollout(
        "shared-epoch".into(), &baseline,
    );
    assert_eq!(session.cache_usage.lock().unwrap().snapshot(), known);
    let caller_session = session.clone();
    let caller_origin = origin.clone();
    let invocation = tokio::spawn(async move {
        caller_session.dispatch_code_mode_nested(
            caller_origin.clone(),
            test_tool_inputs(caller_session.clone(), caller_origin),
            Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            tool_service_api::ToolCall {
                call_id: "pending-dynamic".into(),
                tool_name: tool_service_api::ToolName::plain("callback_probe"),
                payload: ToolPayload::Function { arguments: "{}".into() },
            },
            "pending-dynamic-display".into(),
            ToolCallSource::CodeMode { cell_id: "callback-cell".into(), runtime_tool_call_id: "callback".into() },
            model_service_api::unavailable_model_attempt_context(),
            CancellationToken::new(),
        ).await
    });
    let execution_owner = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = events.recv().await.unwrap();
            if matches!(event.msg, EventMsg::DynamicToolCallRequest(_)) {
                break event.id;
            }
        }
    }).await.expect("real domain must register its pending callback");
    assert_ne!(execution_owner, origin.sub_id, "idle nested work needs its own continuation");
    assert!(tokio::time::timeout(
        Duration::from_millis(100),
        crate::session::handlers::shutdown(&session, "callback-shutdown".into()),
    ).await.is_err(), "unknown external execution must block the shutdown barrier");
    assert!(!invocation.is_finished(), "the real effect owner must remain alive");
    session.notify_dynamic_tool_response("pending-dynamic", protocol::dynamic_tools::DynamicToolResponse {
        content_items: vec![protocol::dynamic_tools::DynamicToolCallOutputContentItem::InputText {
            text: "external effect settled".into(),
        }],
        success: true,
    }).await;
    let retry_session = session.clone();
    let waiter = tokio::spawn(async move {
        crate::session::handlers::shutdown(&retry_session, "callback-shutdown-retry".into()).await
    });
    tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
    waiter.abort();
    assert!(waiter.await.unwrap_err().is_cancelled(),
        "cancel the waiter only after the real abort writer has entered");
    resume.notify_one();
    let completed = tokio::time::timeout(
        Duration::from_secs(5),
        crate::session::handlers::shutdown(&session, "callback-shutdown-final".into()),
    ).await.unwrap();
    assert_eq!(completed, !fail);
    assert!(matches!(invocation.await.unwrap(), Ok(tool_service_api::ToolCallOutcome::ReturnToModel(_))));
    let raw = RolloutRecorder::load_rollout_items(&rollout_path).await.unwrap().0;
    assert_eq!(raw.iter().filter(|item| matches!(item,
        RolloutItem::EventMsg(EventMsg::TurnAborted(event)) if event.turn_id.as_deref() == Some(execution_owner.as_str())
    )).count(), 1, "waiter cancellation must not append the typed terminal twice");
    let live = session.cache_usage.lock().unwrap().snapshot();
    assert_eq!(live, known, "zero-model continuation retains the known epoch");
    if fail {
        assert!(!tokio::time::timeout(Duration::from_secs(2),
            crate::session::handlers::shutdown(&session, "failed-abort-retry".into()),
        ).await.unwrap());
        assert_eq!(RolloutRecorder::load_rollout_items(&rollout_path).await.unwrap().0.iter().filter(|item| matches!(item,
            RolloutItem::EventMsg(EventMsg::TurnAborted(_))
        )).count(), 1, "failed durable operation cannot append again");
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event.msg, EventMsg::TurnAborted(_) | EventMsg::ShutdownComplete));
        }
    } else {
        let cold = crate::cache_usage::CacheUsageState::from_rollout("shared-epoch".into(), &raw).snapshot();
        assert_eq!(cold, live, "durable terminal must close replay's active turn");
        assert!(raw.iter().any(|item| matches!(item,
            RolloutItem::EventMsg(EventMsg::TurnStarted(event)) if event.turn_id == execution_owner
        )));
    }
    }
}

#[tokio::test]
async fn shutdown_and_normal_completion_claim_exactly_one_terminal() {
    struct FinishingTask;
    impl crate::tasks::SessionTask for FinishingTask {
        fn kind(&self) -> TaskKind { TaskKind::Regular }
        fn span_name(&self) -> &'static str { "test.shutdown_completion_claim" }
        async fn run(
            self: Arc<Self>, context: Arc<crate::tasks::SessionTaskContext>, owner: Arc<TurnContext>,
            _: Vec<UserInput>, _: CancellationToken,
        ) -> Option<String> {
            context.clone_session().send_event(&owner, EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: owner.sub_id.clone(),
                started_at: owner.turn_timing_state.started_at_unix_secs().await,
                model_context_window: owner.model_context_window(),
                collaboration_mode_kind: owner.collaboration_mode.mode,
            })).await;
            None
        }
    }
    for shutdown_wins in [true, false] {
        let (session, origin, events, _manager) = cell_execution_fixture().await;
        let rollout_path = session.current_rollout_path().await.unwrap().unwrap();
        origin.extension_data.insert(crate::tasks::CompletionClaimHook::default());
        let hook = origin.extension_data.get::<crate::tasks::CompletionClaimHook>().unwrap();
        session.start_task(origin.clone(), Vec::new(), FinishingTask).await;
        tokio::time::timeout(Duration::from_secs(5), hook.entered.notified()).await.unwrap();
        if shutdown_wins {
            let shutdown_session = session.clone();
            let waiter = tokio::spawn(async move {
                crate::session::handlers::shutdown(&shutdown_session, "claim-race".into()).await
            });
            tokio::time::timeout(Duration::from_secs(5), async {
                while session.active_turn_id().await.is_some() { tokio::task::yield_now().await; }
            }).await.unwrap();
            hook.resume.notify_one();
            assert!(tokio::time::timeout(Duration::from_secs(5), waiter).await.unwrap().unwrap());
        } else {
            hook.resume.notify_one();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if matches!(events.recv().await.unwrap().msg, EventMsg::TurnComplete(_)) { break; }
                }
            }).await.unwrap();
            assert!(crate::session::handlers::shutdown(&session, "already-done".into()).await);
        }
        let raw = RolloutRecorder::load_rollout_items(&rollout_path).await.unwrap().0;
        let done = raw.iter().filter(|item| matches!(item,
            RolloutItem::EventMsg(EventMsg::TurnComplete(event)) if event.turn_id == origin.sub_id
        )).count();
        let aborted = raw.iter().filter(|item| matches!(item,
            RolloutItem::EventMsg(EventMsg::TurnAborted(event)) if event.turn_id.as_deref() == Some(origin.sub_id.as_str())
        )).count();
        assert_eq!((done, aborted), if shutdown_wins { (0, 1) } else { (1, 0) });
        let live = session.cache_usage.lock().unwrap().snapshot();
        let cold = crate::cache_usage::CacheUsageState::from_rollout(live.epoch_id.clone(), &raw).snapshot();
        assert_eq!(cold, live);
    }
}

#[tokio::test]
async fn continuation_cannot_borrow_approval_authority_from_another_owner() {
    use approval_service_api::ApprovalSessionCapability;
    use protocol::protocol::ReviewDecision;
    for owner_active in [false, true] {
        let (session, origin, events) = make_session_and_context_with_rx().await;
        let owner = session.new_default_turn_with_sub_id("approval-continuation".into()).await.expect("turn context");
        if owner_active { start_poll_event_test_turn(&session, &owner).await; }
        let bound = crate::bound_tool_execution::BoundTurnCapabilities::new(
            origin.clone(), owner, CancellationToken::new(),
        );
        let command = ApprovalSessionCapability::request_command_approval(
            session.as_ref(), &bound, "command".into(), "command-display".into(),
            None, vec!["echo".into(), "test".into()], origin.config.cwd.clone(),
            None, None, None, None, None,
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), command).await.unwrap(),
            ReviewDecision::Abort,
        );
        let patch = ApprovalSessionCapability::request_patch_approval(
            session.as_ref(), &bound, "patch".into(), "patch-display".into(),
            HashMap::new(), None, None,
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), patch).await.unwrap(),
            ReviewDecision::Abort,
        );
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event.msg,
                EventMsg::ExecApprovalRequest(_) | EventMsg::ApplyPatchApprovalRequest(_)));
        }
        session.abort_all_tasks(TurnAbortReason::Replaced).await;
    }
}

#[tokio::test]
// The process-wide exec yield override below is shared across this test binary;
// serialize the tests that set it. While the 200ms window is active, any other
// concurrently-running code-mode fixture in this binary also sees a 200ms yield
// (still far above their synchronous completion time, so they are unaffected).
#[serial_test::serial(code_mode_exec_yield_override)]
async fn v8_yield_durable_ready_poll_and_multimodal_terminal_without_wait() {
    use code_mode_api::CodeModeRuntimeFactory;
    // Shrink the foreground exec yield so the initial handoff is fast; the
    // production default is a fixed 10s.
    let _restore_yield = code_mode::set_exec_yield_time_ms_for_test(200);
    let (mut session, mut origin) = make_session_and_context().await;
    session.services.code_mode_service =
        code_mode::V8CodeModeRuntimeFactory::default().create_service();
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    let _ = origin.self_weak.set(Arc::downgrade(&origin));
    start_poll_event_test_turn(&session, &origin).await;
    session.accept_async_input_for_current_turn(&origin.sub_id).await;
    let image = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jN1kAAAAASUVORK5CYII=";
    let cell_id = session.code_mode_allocate_cell_id();
    let initial = session.code_mode_execute(
        code_mode_api::ExecuteRequest {
            cell_id: cell_id.clone(),
            tool_call_id: "origin-exec".into(),
            enabled_tools: Vec::new(),
            source: format!(
                "text('initial'); await new Promise(r => setTimeout(r, 500)); text('before-image'); image({image:?}); notify('after-image');"
            ),
            v8_session: None,
            destroy: false,
            max_output_tokens: None,
        },
        Box::pin(std::future::pending()),
        cell_host(&session, &origin),
    ).await.unwrap();
    let RuntimeResponse::Yielded { content_items, .. } = initial else {
        panic!("explicit yield must return initial result");
    };
    assert_eq!(content_items, vec![CellContent::InputText { text: "initial".into() }]);
    assert!(session.get_pending_input().await.is_empty(), "durable handoff blocks publication");
    crate::session::turn::record_code_mode_initial_output_for_test(
        ResponseItem::CustomToolCallOutput {
            call_id: "origin-exec".into(),
            name: Some("exec".into()),
            output: protocol::models::FunctionCallOutputPayload::from_text("initial".into()),
        },
        session.as_ref(),
        origin.as_ref(),
    ).await.unwrap();
    let mut collected = Vec::new();
    let mut terminal_count = 0;
    tokio::time::timeout(Duration::from_secs(5), async {
        while terminal_count == 0 {
            let wake = session.poll_event(thread_service_api::ThreadPollEventRequest {
                initial_timeout_ms: Some(100),
                hard_cap_timeout_ms: Some(400),
            }).await.unwrap();
            assert_poll_event_result_json_omits_payload(&wake);
            for pending in session.get_pending_input().await {
                let PendingInputItem::CodeModeNotification(notification) = pending else {
                    panic!("expected cell notification");
                };
                let ResponseItem::CodeModeCellNotification {
                    cell_id: actual_cell, content, status, ..
                } = notification.item() else { panic!("typed notification") };
                assert_eq!(actual_cell, &cell_id);
                collected.extend(content.clone());
                if *status == CodeModeCellStatus::Completed { terminal_count += 1; }
                assert_ne!(*status, CodeModeCellStatus::Failed);
                session.commit_code_mode_notification(notification).await.unwrap();
            }
        }
    }).await.expect("V8 terminal must arrive through poll without wait");
    assert_eq!(terminal_count, 1);
    assert_eq!(collected, vec![
        ContentItem::InputText { text: "before-image".into() },
        ContentItem::InputImage {
            image_url: image.into(),
            detail: Some(protocol::models::DEFAULT_IMAGE_DETAIL),
        },
        ContentItem::InputText { text: "after-image".into() },
    ]);
    session.services.code_mode_service.shutdown().await.unwrap();
    session.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

#[tokio::test]
async fn aborted_initial_commit_waiter_keeps_real_writer_and_resolves_ready_or_ambiguity() {
    use code_mode_api::CodeModeRuntimeFactory;
    for success in [false, true] {
        let (mut session, mut origin) = make_session_and_context().await;
        session.services.code_mode_service =
            code_mode::V8CodeModeRuntimeFactory::default().create_service();
        let rollout = attach_thread_persistence(&mut session).await;
        let writer = session.services.live_thread.clone().unwrap();
        let entered = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        let failure = if success {
            CompactCheckpointFailure::CellFlushSuccessPause {
                entered: entered.clone(), resume: resume.clone(),
            }
        } else {
            CompactCheckpointFailure::CellFlushPause {
                entered: entered.clone(), resume: resume.clone(),
            }
        };
        session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
            inner: writer.clone(), failure, cache_control: None,
        }));
        let session = Arc::new(session);
        let _ = session.self_weak.set(Arc::downgrade(&session));
        origin.session = Arc::downgrade(&session);
        let origin = Arc::new(origin);
        let _ = origin.self_weak.set(Arc::downgrade(&origin));
        let external = CancellationToken::new();
        let result = session.code_mode_execute(
            code_mode_api::ExecuteRequest {
                cell_id: session.code_mode_allocate_cell_id(),
                tool_call_id: "origin-exec".into(),
                enabled_tools: Vec::new(),
                source: "text('initial');".into(),
                v8_session: None,
                destroy: false,
                max_output_tokens: None,
            },
            Box::pin(external.clone().cancelled_owned()),
            cell_host(&session, &origin),
        ).await.unwrap();
        assert!(matches!(result, RuntimeResponse::Result { error_text: None, .. }));
        assert_eq!(session.code_mode_output_budget.available_permits(), 7);
        let caller_session = session.clone();
        let caller_origin = origin.clone();
        let waiter = tokio::spawn(async move {
            crate::session::turn::record_code_mode_initial_output_for_test(
                ResponseItem::CustomToolCallOutput {
                    call_id: "origin-exec".into(), name: Some("exec".into()),
                    output: protocol::models::FunctionCallOutputPayload::from_text("initial".into()),
                },
                caller_session.as_ref(), caller_origin.as_ref(),
            ).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        external.cancel();
        assert_eq!(session.code_mode_output_budget.available_permits(), 7);
        resume.notify_one();
        let committed = tokio::time::timeout(
            Duration::from_secs(5), session.join_code_mode_output_commit(),
        ).await.expect("actual writer must settle after its caller is gone");
        assert_eq!(committed.is_ok(), success);
        let stopped = tokio::time::timeout(
            Duration::from_secs(5), session.services.code_mode_service.shutdown(),
        ).await.unwrap();
        assert_eq!(stopped.is_ok(), success, "unresolved or failed initial cannot become restart success");
        writer.flush().await.unwrap();
        let before = tokio::fs::read(&rollout).await.unwrap();
        assert_eq!(session.join_code_mode_output_commit().await.is_ok(), success);
        writer.flush().await.unwrap();
        assert_eq!(tokio::fs::read(&rollout).await.unwrap(), before, "join must not append twice");
        assert_eq!(session.code_mode_output_budget.available_permits(), if success { 8 } else { 7 });
    }
}

fn cell_host(
    session: &Arc<Session>,
    origin: &Arc<TurnContext>,
) -> Arc<dyn code_mode_api::CodeModeTurnHost> {
    try_cell_host(session, origin).expect("cell delivery admission")
}

fn try_cell_host(
    session: &Arc<Session>,
    origin: &Arc<TurnContext>,
) -> Result<Arc<dyn code_mode_api::CodeModeTurnHost>, FunctionCallError> {
    crate::code_mode_cell_host::CellHost::new(
        session,
        origin.clone(),
        "origin-exec".into(),
        test_tool_inputs(session.clone(), origin.clone()),
        Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
        model_service_api::unavailable_model_attempt_context(),
        None,
    )
}

#[tokio::test]
async fn eight_host_budget_follows_taken_envelope_clones_through_commit_and_drop() {
    let (mut session, mut origin) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    start_poll_event_test_turn(&session, &origin).await;
    session.accept_async_input_for_current_turn(&origin.sub_id).await;

    let mut hosts = (0..8).map(|_| cell_host(&session, &origin)).collect::<Vec<_>>();
    assert_eq!(session.code_mode_output_budget.available_permits(), 0);
    assert!(matches!(
        try_cell_host(&session, &origin),
        Err(FunctionCallError::RespondToModel(message)) if message.contains("capacity is full")
    ));
    let producer = hosts.pop().unwrap();
    producer.publish(RuntimeResponse::Yielded {
        cell_id: "budget-cell".into(),
        content_items: vec![CellContent::InputText { text: "chunk".into() }],
    }).await.unwrap();
    producer.publish(RuntimeResponse::Terminated {
        cell_id: "budget-cell".into(),
        content_items: Vec::new(),
    }).await.unwrap();
    let pending = session.get_pending_input().await;
    assert_eq!(pending.len(), 2);
    let mut notifications = pending.into_iter().map(|input| {
        let PendingInputItem::CodeModeNotification(notification) = input else {
            panic!("expected cell envelope");
        };
        notification
    }).collect::<Vec<_>>();
    let cloned_envelope = notifications[0].clone();
    drop(producer);
    assert_eq!(session.code_mode_output_budget.available_permits(), 0);
    assert!(matches!(try_cell_host(&session, &origin), Err(FunctionCallError::RespondToModel(_))));

    // Successful commit consumes this reference but cannot release the cell's
    // shared permit while another taken notification or clone still owns it.
    session.commit_code_mode_notification(notifications.remove(0)).await.unwrap();
    assert_eq!(session.code_mode_output_budget.available_permits(), 0);
    assert!(matches!(try_cell_host(&session, &origin), Err(FunctionCallError::RespondToModel(_))));
    drop(notifications);
    assert_eq!(session.code_mode_output_budget.available_permits(), 0);
    drop(cloned_envelope);
    assert_eq!(session.code_mode_output_budget.available_permits(), 1);
    let replacement = try_cell_host(&session, &origin).expect("last envelope releases admission");
    assert_eq!(session.code_mode_output_budget.available_permits(), 0);
    drop(replacement);
    drop(hosts);
    assert_eq!(session.code_mode_output_budget.available_permits(), 8);
    session.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

// Exercise the real delivery host and pending-input consumer, not a second
// output collector. Runtime/V8 admission is covered separately by service tests.
#[tokio::test]
async fn yielded_cell_batches_wake_poll_without_consuming_text_images_or_terminal() {
    let (mut session, mut origin) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    start_poll_event_test_turn(&session, &origin).await;
    session.accept_async_input_for_current_turn(&origin.sub_id).await;
    let host = cell_host(&session, &origin);
    let image = "data:image/png;base64,aW1hZ2U=";
    host.publish(RuntimeResponse::Yielded {
        cell_id: "opaque-cell".into(),
        content_items: vec![
            CellContent::InputText { text: "first".into() },
            CellContent::InputImage { image_url: image.into(), detail: None },
            CellContent::InputText { text: "last".into() },
        ],
    }).await.unwrap();
    host.publish(RuntimeResponse::Result {
        cell_id: "opaque-cell".into(),
        content_items: vec![CellContent::InputText { text: "terminal".into() }],
        error_text: None,
    }).await.unwrap();

    let wake = session.poll_event(thread_service_api::ThreadPollEventRequest {
        initial_timeout_ms: Some(100),
        hard_cap_timeout_ms: Some(400),
    }).await.unwrap();
    assert!(!wake.timed_out);
    assert_poll_event_result_json_omits_payload(&wake);
    // Poll reports readiness only: both original owned multimodal facts remain.
    let pending = session.get_pending_input().await;
    let mut items = Vec::new();
    for input in pending {
        let PendingInputItem::CodeModeNotification(notification) = input else {
            panic!("unexpected pending input");
        };
        items.push(notification.item().clone());
        session.commit_code_mode_notification(notification).await.unwrap();
    }
    assert_eq!(items.len(), 2);
    let mut ids = Vec::new();
    for (item, expected_status) in items.iter().zip([
        CodeModeCellStatus::Output, CodeModeCellStatus::Completed,
    ]) {
        let ResponseItem::CodeModeCellNotification {
            id, origin_turn_id, origin_call_id, cell_id, status, ..
        } = item else { panic!("typed cell notification") };
        ids.push(id.clone().unwrap());
        assert_eq!(origin_turn_id, &origin.sub_id);
        assert_eq!(origin_call_id, "origin-exec");
        assert_eq!(cell_id, "opaque-cell");
        assert_eq!(status, &expected_status);
    }
    assert_ne!(ids[0], ids[1]);
    let ResponseItem::CodeModeCellNotification { content, .. } = &items[0] else { unreachable!() };
    assert_eq!(content, &vec![
        ContentItem::InputText { text: "first".into() },
        ContentItem::InputImage {
            image_url: image.into(),
            detail: Some(protocol::models::DEFAULT_IMAGE_DETAIL),
        },
        ContentItem::InputText { text: "last".into() },
    ]);
    let history = session.clone_history().await;
    let committed = history.raw_items().iter().filter(|item| matches!(
        item, ResponseItem::CodeModeCellNotification { .. }
    )).cloned().collect::<Vec<_>>();
    assert_eq!(committed, items);
    assert!(session.get_pending_input().await.is_empty());
    session.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

#[tokio::test]
async fn shutdown_cell_flush_failure_retains_operation_and_does_not_retry_append() {
    let (mut session, mut origin) = make_session_and_context().await;
    let rollout_path = attach_thread_persistence(&mut session).await;
    let persistence = session.services.live_thread.clone().unwrap();
    session.services.live_thread = Some(Arc::new(FailingCompactCheckpointLiveThread {
        inner: persistence.clone(),
        failure: CompactCheckpointFailure::Flush,
        cache_control: None,
    }));
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    // Keep delivery queued for the actual shutdown drain instead of starting
    // model sampling; the active task owns no notification consumer.
    start_poll_event_test_turn(&session, &origin).await;
    let host = cell_host(&session, &origin);
    host.publish(RuntimeResponse::Terminated {
        cell_id: "cancelled-cell".into(),
        content_items: vec![CellContent::InputText { text: "settled".into() }],
    }).await.unwrap();
    assert!(session.drain_code_mode_notifications_for_shutdown().await.is_err());
    let retained = session.retained_code_mode_notification_for_test().await
        .expect("ambiguous flush retains exact operation");
    assert!(session.code_mode_output_error.lock().await.is_some());
    let before = session.clone_history().await.raw_items().to_vec();
    // Flush only the underlying test writer to observe any partial append.
    // The Session's failed durability barrier remains failed and retained.
    persistence.flush().await.unwrap();
    let persisted_before = tokio::fs::read(&rollout_path).await.unwrap();
    assert!(session.drain_code_mode_notifications_for_shutdown().await.is_err());
    let after = session.retained_code_mode_notification_for_test().await.unwrap();
    assert!(Arc::ptr_eq(&retained, &after));
    assert_eq!(session.clone_history().await.raw_items(), before);
    persistence.flush().await.unwrap();
    assert_eq!(tokio::fs::read(&rollout_path).await.unwrap(), persisted_before);
    session.abort_all_tasks(TurnAbortReason::Interrupted).await;
}

/// `exec_command` yield deadline or a transport retry backoff) must not hold
/// shutdown hostage: archive observed 5.4s here while the thread's exclusive
/// request queue blocked every concurrent `thread/read`.
#[tokio::test]
async fn shutdown_settles_a_task_that_ignores_cancellation_within_the_grace() {
    let (session, origin, _events, _manager) = cell_execution_fixture().await;
    let rollout = session.current_rollout_path().await.unwrap().unwrap();
    session
        .spawn_task(
            origin.clone(),
            Vec::new(),
            NeverEndingTask {
                kind: TaskKind::Regular,
                listen_to_cancellation_token: false,
            },
        )
        .await;
    // Wait until the task really owns a cache turn, so sealing is observable.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let checkpoint = session
                .cache_usage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .checkpoint();
            if checkpoint.turn_id.as_deref() == Some(origin.sub_id.as_str()) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("task began its cache turn");

    let started = std::time::Instant::now();
    assert!(
        crate::session::handlers::shutdown(&session, "ignores-cancellation".into()).await,
        "shutdown must still complete the archive"
    );
    let elapsed = started.elapsed();
    // The grace is 100ms; allow generous scheduling slack but far below the
    // multi-second waits that used to leak into archive.
    assert!(
        elapsed < Duration::from_secs(3),
        "shutdown must be bounded, took {elapsed:?}"
    );

    // Durability is unchanged: the abort is appended and flushed.
    let raw = RolloutRecorder::load_rollout_items(&rollout)
        .await
        .unwrap()
        .0;
    assert_eq!(
        raw.iter()
            .filter(|item| matches!(item,
                RolloutItem::EventMsg(EventMsg::TurnAborted(event))
                    if event.turn_id.as_deref() == Some(origin.sub_id.as_str())
            ))
            .count(),
        1,
        "the abort path must still commit exactly one durable TurnAborted"
    );

    // Aborting must not leave an unsealed cache turn behind.
    let checkpoint = session
        .cache_usage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .checkpoint();
    assert!(
        checkpoint.settled,
        "the cache turn must be sealed before shutdown returns: {checkpoint:?}"
    );
    let live = session.cache_usage.lock().unwrap().snapshot();
    let cold =
        crate::cache_usage::CacheUsageState::from_rollout(live.epoch_id.clone(), &raw).snapshot();
    assert_eq!(cold, live, "durable cache state must match the live state");

    // Ordering matters for replay: a settled cache checkpoint must be durable
    // before the TurnAborted, otherwise the aborted turn replays as a gap.
    let settled_positions: Vec<_> = raw
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            matches!(item,
            RolloutItem::EventMsg(EventMsg::TokenCount(event))
                if event.cache_usage.as_ref().is_some_and(|checkpoint|
                    checkpoint.settled
                        && checkpoint.turn_id.as_deref() == Some(origin.sub_id.as_str())))
            .then_some(index)
        })
        .collect();
    assert_eq!(
        settled_positions.len(),
        1,
        "the aborted turn must have exactly one durable settled cache checkpoint: {settled_positions:?}"
    );
    let settled_at = settled_positions[0];
    let aborted_at = raw
        .iter()
        .position(|item| {
            matches!(item,
                RolloutItem::EventMsg(EventMsg::TurnAborted(event))
                    if event.turn_id.as_deref() == Some(origin.sub_id.as_str())
            )
        })
        .expect("the aborted turn must be durable");
    assert!(
        settled_at < aborted_at,
        "settled cache checkpoint ({settled_at}) must precede TurnAborted ({aborted_at})"
    );
    assert!(session.active_turn.lock().await.is_none());
    assert!(session.code_mode_shutdown_tasks.lock().await.is_empty());
}

/// A task that finishes inside the grace keeps the exact previous behaviour.
#[tokio::test]
async fn shutdown_settles_a_task_that_completes_within_the_grace_unchanged() {
    struct CompletesImmediately;
    impl crate::tasks::SessionTask for CompletesImmediately {
        fn kind(&self) -> TaskKind {
            TaskKind::Regular
        }
        fn span_name(&self) -> &'static str {
            "test.shutdown_completes_immediately"
        }
        async fn run(
            self: Arc<Self>,
            _context: Arc<crate::tasks::SessionTaskContext>,
            _owner: Arc<TurnContext>,
            _: Vec<UserInput>,
            cancellation: CancellationToken,
        ) -> Option<String> {
            cancellation.cancelled().await;
            None
        }
    }

    let (session, origin, _events, _manager) = cell_execution_fixture().await;
    let rollout = session.current_rollout_path().await.unwrap().unwrap();
    session
        .spawn_task(origin.clone(), Vec::new(), CompletesImmediately)
        .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if session
                .active_turn
                .lock()
                .await
                .as_ref()
                .is_some_and(|turn| !turn.tasks.is_empty())
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("task is active");

    assert!(crate::session::handlers::shutdown(&session, "completes".into()).await);
    let raw = RolloutRecorder::load_rollout_items(&rollout)
        .await
        .unwrap()
        .0;
    assert_eq!(
        raw.iter()
            .filter(|item| matches!(item,
                RolloutItem::EventMsg(EventMsg::TurnAborted(event))
                    if event.turn_id.as_deref() == Some(origin.sub_id.as_str())
            ))
            .count(),
        1
    );
    assert_eq!(
        raw.iter()
            .filter(|item| matches!(item,
                RolloutItem::EventMsg(EventMsg::TurnComplete(event))
                    if event.turn_id == origin.sub_id
            ))
            .count(),
        0,
        "a cancelled turn must not also complete"
    );
    assert!(
        session
            .cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .checkpoint()
            .settled
    );
}

/// A turn waiting on an external response gets a longer grace than the
/// ordinary 100ms settle, but the wait is bounded: an unanswered approval or
/// dynamic-tool request must not wedge runtime teardown forever. Past the
/// external grace shutdown aborts the task and still commits the durable
/// `Interrupted` record.
#[tokio::test]
async fn shutdown_bounds_its_wait_for_a_pending_external_response() {
    let (session, origin, _events, _manager) = cell_execution_fixture().await;
    session
        .spawn_task(
            origin.clone(),
            Vec::new(),
            NeverEndingTask {
                kind: TaskKind::Regular,
                listen_to_cancellation_token: false,
            },
        )
        .await;
    let turn_state = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(active) = session.active_turn.lock().await.as_ref() {
                break Arc::clone(&active.turn_state);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("task registered an active turn");

    // Keep the receiver alive: this is a real outstanding external wait, not an
    // abandoned one.
    let (tx, _keep_alive) =
        tokio::sync::oneshot::channel::<protocol::dynamic_tools::DynamicToolResponse>();
    turn_state
        .lock()
        .await
        .insert_pending_dynamic_tool("external".into(), tx);
    assert!(turn_state.lock().await.has_pending_external_response());

    let worker = session.clone();
    let mut waiter = tokio::spawn(async move {
        crate::session::handlers::shutdown(&worker, "external-pending".into()).await
    });
    // Far past the 100ms ordinary grace the external wait is still respected.
    let early = tokio::time::timeout(Duration::from_millis(600), &mut waiter).await;
    assert!(
        early.is_err(),
        "shutdown must give an outstanding external response a longer grace than 100ms"
    );
    // But it is bounded: shutdown completes on its own after the grace expires.
    let outcome = tokio::time::timeout(Duration::from_secs(6), &mut waiter)
        .await
        .expect("shutdown must not wait forever for an external response")
        .expect("shutdown task must not panic");
    assert!(outcome, "shutdown must still complete after aborting the task");
}

/// A read-only MCP path can hold the manager read guard across an await. Even
/// if it never releases, session teardown must not block on the manager write
/// lock and must still finish the remaining shutdown phases.
#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn shutdown_bounds_its_wait_for_the_mcp_manager_write_lock() {
    let (session, origin, _events, _manager) = cell_execution_fixture().await;
    session
        .spawn_task(
            origin.clone(),
            Vec::new(),
            NeverEndingTask {
                kind: TaskKind::Regular,
                listen_to_cancellation_token: true,
            },
        )
        .await;
    let mcp_read_guard = session.services.mcp_connection_manager.read().await;
    let pending = PendingInputItem::from(user_message("preserve across bounded lock wait"));
    session.idle_pending_input.lock().await.push(pending.clone());

    let worker = session.clone();
    let waiter = tokio::spawn(async move {
        crate::session::handlers::shutdown(&worker, "mcp-write-lock-timeout".into()).await
    });
    let outcome = tokio::time::timeout(Duration::from_secs(5), waiter)
        .await
        .expect("shutdown must not wait forever for the MCP manager write lock")
        .expect("shutdown task must not panic");
    assert!(outcome, "shutdown must continue after the bounded lock wait");
    assert!(session.active_turn.lock().await.is_none());
    assert_eq!(*session.idle_pending_input.lock().await, vec![pending]);
    drop(mcp_read_guard);
}

/// A writer that never completes the durable turn-abort commit must not hold
/// shutdown open forever. The bounded wait surfaces a durable checkpoint
/// failure, retains the failed settlement for retry diagnostics, and emits no
/// terminal event.
#[tokio::test]
async fn shutdown_bounds_its_wait_for_a_stalled_abort_commit_writer() {
    let entered = Arc::new(tokio::sync::Notify::new());
    let (session, origin, events, _manager) = cell_execution_fixture_with_failure(
        Some(CompactCheckpointFailure::ShutdownAbortHang {
            entered: entered.clone(),
        }),
        false,
    )
    .await;
    session
        .spawn_task(
            origin.clone(),
            Vec::new(),
            NeverEndingTask {
                kind: TaskKind::Regular,
                listen_to_cancellation_token: true,
            },
        )
        .await;

    let worker = session.clone();
    let waiter = tokio::spawn(async move {
        crate::session::handlers::shutdown(&worker, "stalled-abort-writer".into()).await
    });
    tokio::time::timeout(Duration::from_secs(5), entered.notified())
        .await
        .expect("shutdown reached the durable abort writer");
    let outcome = tokio::time::timeout(Duration::from_secs(6), waiter)
        .await
        .expect("shutdown must not wait forever for a stalled abort commit writer")
        .expect("shutdown task must not panic");
    assert!(!outcome, "stalled durable abort commit must fail shutdown");
    assert_eq!(
        session.code_mode_shutdown_tasks.lock().await.len(),
        1,
        "failed settlement must remain for diagnostics and retry"
    );
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event.msg, EventMsg::TurnAborted(_) | EventMsg::ShutdownComplete),
            "a stalled writer must not emit terminal events"
        );
    }
}
