use anyhow::Context;
use anyhow::Result;
use app_server_protocol::ClientInfo;
use app_server_protocol::ClientLifecycleRegisterParams;
use app_server_protocol::ClientLifecycleRegisterResponse;
use app_server_protocol::ClientLifecycleShutdownParams;
use app_server_protocol::ClientLifecycleShutdownResponse;
use app_server_protocol::DynamicToolCallStatus;
use app_server_protocol::InitializeCapabilities;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleActiveFlag;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadLifecycleWaitReason;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadLoadedListParams;
use app_server_protocol::ThreadLoadedListResponse;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadStatusChangedNotification;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::TurnSteerParams;
use app_server_protocol::TurnSteerResponse;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_mock_responses_server_sequence;
use app_test_support::create_mock_responses_server_sequence_unchecked;
use app_test_support::to_response;
use core_test_support::responses;
use core_test_support::streaming_sse::StreamingSseChunk;
use core_test_support::streaming_sse::start_streaming_sse_server;
use core_test_support::streaming_sse::start_streaming_sse_server_with_request_order;
use serde_json::json;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

async fn restart_status_slots(
    home: &std::path::Path,
    id: &str,
) -> Result<(Option<String>, Option<String>)> {
    use sqlx::Connection;
    let mut db = sqlx::SqliteConnection::connect_with(
        &sqlx::sqlite::SqliteConnectOptions::new()
            .filename(home.join(state::STATE_DB_FILENAME))
            .read_only(true),
    )
    .await?;
    Ok(sqlx::query_as("SELECT thread_status, last_run_status FROM threads WHERE id = ?")
        .bind(id)
        .fetch_one(&mut db)
        .await?)
}


#[cfg(unix)]
#[tokio::test]
async fn restart_prepare_then_teardown_recovers_legacy_waiting_projection() -> Result<()> {
    restart_waiting_thread_across_processes(ThreadLifecycleWaitReason::Command, RestartExit::LegacyWaiting, false).await
}

#[cfg(unix)]
#[tokio::test]
async fn restart_prepare_then_teardown_recovers_stale_active_projection() -> Result<()> {
    restart_waiting_thread_across_processes(ThreadLifecycleWaitReason::Command, RestartExit::StaleActive, false).await
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_prepare_then_teardown_preserves_command_wait_candidate() -> Result<()> {
    restart_waiting_thread_across_processes(ThreadLifecycleWaitReason::Command, RestartExit::Eof, false).await
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_prepare_then_teardown_preserves_command_wait_candidate_on_sigterm() -> Result<()> {
    restart_waiting_thread_across_processes(ThreadLifecycleWaitReason::Command, RestartExit::Sigterm, false).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_prepare_then_teardown_preserves_child_wait_candidate() -> Result<()> {
    restart_waiting_thread_across_processes(ThreadLifecycleWaitReason::Child, RestartExit::Eof, false).await
}

enum RestartExit {
    Eof,
    ManualStop,
    LegacyWaiting,
    StaleActive,
    #[cfg(unix)]
    Sigterm,
}

async fn restart_waiting_thread_across_processes(
    reason: ThreadLifecycleWaitReason,
    exit: RestartExit,
    historical: bool,
) -> Result<()> {
    let home = TempDir::new()?;
    let (_release, blocked) = tokio::sync::oneshot::channel();
    let command_args = serde_json::to_string(&json!({
        "cmd": "exec sleep 30",
    }))?;
    let (tool, args) = match reason {
        // Schedule moved to the client-owned MCP server; no backend tool can
        // drive an EventSubscription wait, so no caller requests this reason.
        ThreadLifecycleWaitReason::EventSubscription => {
            unreachable!("no backend subscription tool drives an EventSubscription wait")
        }
        ThreadLifecycleWaitReason::Command => ("exec_command", command_args),
        ThreadLifecycleWaitReason::Child => (
            "spawn_agent",
            json!({"task_name": "restart_child", "message": "restart-stage-child-probe"}).to_string(),
        ),
    };
    let waiting = ThreadLifecycleStatus::Waiting { reason };
    let subscription_wait = matches!(waiting, ThreadLifecycleStatus::Waiting {
        reason: ThreadLifecycleWaitReason::EventSubscription,
    });
    let restart = ThreadLifecycleStatus::Final {
        result: ThreadLifecycleFinalStatus::Interrupted,
    };
    let child_wait = matches!(waiting, ThreadLifecycleStatus::Waiting {
        reason: ThreadLifecycleWaitReason::Child,
    });
    let mut streams = vec![
        vec![StreamingSseChunk {
            gate: None,
            body: responses::sse(vec![
                responses::ev_response_created("subscription"),
                responses::ev_function_call("call-wait-tool", tool, &args),
                responses::ev_completed("subscription"),
            ]),
        }],
        vec![StreamingSseChunk {
            gate: None,
            body: create_final_assistant_message_sse_response("scheduled")?,
        }],
        vec![
            StreamingSseChunk {
                gate: None,
                body: responses::sse(vec![responses::ev_response_created("before-restart")]),
            },
            StreamingSseChunk {
                gate: Some(blocked),
                body: create_final_assistant_message_sse_response("must be interrupted")?,
            },
        ],
        vec![StreamingSseChunk {
            gate: None,
            body: create_final_assistant_message_sse_response("recovered")?,
        }],
    ];
    let (_release_child, blocked_child) = tokio::sync::oneshot::channel();
    if child_wait {
        streams.insert(1, vec![StreamingSseChunk {
            gate: Some(blocked_child),
            body: create_final_assistant_message_sse_response("child completed")?,
        }]);
    }
    let (server, _completions) = start_streaming_sse_server_with_request_order(streams, move |body, queued| {
        // After spawn, the child dispatch and parent tool continuation may race.
        // Only the child input contains the probe without the spawn call id.
        if child_wait && queued == 4
            && body.windows(b"call-wait-tool".len()).any(|value| value == b"call-wait-tool")
        {
            1
        } else {
            0
        }
    })
    .await;
    create_config_toml(home.path(), server.uri())?;
    let thread_id = {
        let mut first = McpProcess::new(home.path()).await?;
        first.initialize_with_client_info(ClientInfo {
            name: "root_worker_prototype_electron".into(),
            title: None,
            version: "test".into(),
        }).await?;
        let request = first.send_client_lifecycle_register_request(
            ClientLifecycleRegisterParams { host_id: "restart-regression".into() },
        ).await?;
        let _: ClientLifecycleRegisterResponse = to_response(
            first.read_stream_until_response_message(RequestId::Integer(request)).await?,
        )?;
        let request = first.send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".into()),
            approval_policy: Some(app_server_protocol::AskForApproval::Never),
            ..Default::default()
        }).await?;
        let started: ThreadStartResponse = to_response(
            first.read_stream_until_response_message(RequestId::Integer(request)).await?,
        )?;
        let id = started.thread.id;
        let request = first.send_turn_start_request(TurnStartParams {
            thread_id: id.clone(),
            input: vec![V2UserInput::Text {
                text: "establish a passive wait".into(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        }).await?;
        let _: TurnStartResponse = to_response(
            first.read_stream_until_response_message(RequestId::Integer(request)).await?,
        )?;
        timeout(DEFAULT_READ_TIMEOUT,
            first.read_stream_until_notification_message("turn/completed"),
        ).await??;
        timeout(DEFAULT_READ_TIMEOUT, async {
            let expected = serde_json::to_string(&waiting)?;
            loop {
                let (current, last_run) = restart_status_slots(home.path(), &id).await?;
                if current.as_deref() == Some(expected.as_str()) && current == last_run {
                    return Ok::<_, anyhow::Error>(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }).await.context("initial ordinary wait did not reach both DB slots")??;
        let request = first.send_turn_start_request(TurnStartParams {
            thread_id: id.clone(),
            input: vec![V2UserInput::Text {
                text: "work before restart".into(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        }).await?;
        let active: TurnStartResponse = to_response(
            first.read_stream_until_response_message(RequestId::Integer(request)).await?,
        )?;
        // Observe actual model dispatch before preparing, without a paid provider.
        timeout(DEFAULT_READ_TIMEOUT, server.wait_for_request_count(if child_wait { 4 } else { 3 })).await?;
        if matches!(exit, RestartExit::ManualStop) {
            let request = first.send_turn_interrupt_request(app_server_protocol::TurnInterruptParams {
                thread_id: id.clone(),
                turn_id: active.turn.id,
            }).await?;
            let _: app_server_protocol::TurnInterruptResponse = to_response(
                timeout(DEFAULT_READ_TIMEOUT,
                    first.read_stream_until_response_message(RequestId::Integer(request)),
                ).await??,
            )?;
        } else {
        let request = first.send_client_lifecycle_shutdown_request(
            ClientLifecycleShutdownParams {
                reason: Some("restart regression".into()),
                runtime_restart: Some(app_server_protocol::RuntimeRestartPrepareParams {}),
            },
        ).await?;
        let response: ClientLifecycleShutdownResponse = to_response(
            timeout(DEFAULT_READ_TIMEOUT,
                first.read_stream_until_response_message(RequestId::Integer(request)),
            ).await??,
        )?;
        assert!(response.shutdown);
        eprintln!("after prepare response: {:?}", restart_status_slots(home.path(), &id).await?);
        }
        match exit {
            RestartExit::Eof | RestartExit::ManualStop | RestartExit::LegacyWaiting | RestartExit::StaleActive => {
                assert!(timeout(DEFAULT_READ_TIMEOUT, first.close_stdin_and_wait_for_exit()).await??.success());
            }
            #[cfg(unix)]
            RestartExit::Sigterm => {
                use std::os::unix::process::ExitStatusExt;
                let status = timeout(DEFAULT_READ_TIMEOUT, first.terminate_and_wait_for_exit()).await??;
                assert_eq!(status.signal(), Some(15), "single-stdio child exit: {status}");
            }
        }
        let rollout_path = started.thread.path.context("durable root rollout path")?;
        let rollout = std::fs::read_to_string(rollout_path)?;
        assert!(rollout.lines().any(|line| {
            let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
                return false;
            };
            record["type"] == "event_msg"
                && record["payload"]["type"] == "turn_aborted"
                && record["payload"]["reason"] == if matches!(exit, RestartExit::ManualStop) {
                    "interrupted"
                } else {
                    "runtime_restart_interrupted"
                }
        }), "outgoing process must persist the expected abort reason");
        id
    };
    let after_exit = restart_status_slots(home.path(), &thread_id).await?;
    let ordinary = serde_json::to_string(&restart)?;
    assert_eq!(after_exit, (Some(ordinary.clone()), Some(ordinary)));
    let restart = if historical || matches!(exit, RestartExit::LegacyWaiting | RestartExit::ManualStop | RestartExit::StaleActive) {
        let legacy = if historical { ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::RuntimeRestartInterrupted,
        } } else if matches!(exit, RestartExit::StaleActive) {
            ThreadLifecycleStatus::Active { active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running] }
        } else { waiting.clone() };
        let db = state::StateRuntime::init(home.path().to_path_buf(), "mock_provider".into()).await?;
        assert!(db.set_thread_status(protocol::ThreadId::from_string(&thread_id)?, Some(&legacy)).await?);
        let serialized = serde_json::to_string(&legacy)?;
        assert_eq!(restart_status_slots(home.path(), &thread_id).await?, (Some(serialized.clone()), Some(serialized)));
        legacy
    } else {
        restart
    };
    eprintln!("after process exit: {after_exit:?}");
    let mut second = McpProcess::new(home.path()).await?;
    second.initialize().await?;
    eprintln!("after initialize: {:?}", restart_status_slots(home.path(), &thread_id).await?);
    let request = second.send_thread_list_request(ThreadListParams {
        include_restart_recovery: Some(true),
        use_state_db_only: true,
        model_providers: Some(Vec::new()),
        cursor: None,
        limit: Some(10),
        sort_key: None,
        sort_direction: None,
        source_kinds: None,
        archived: None,
        cwd: None,
        search_term: None,
    }).await?;
    let listed: ThreadListResponse = to_response(
        timeout(DEFAULT_READ_TIMEOUT,
            second.read_stream_until_response_message(RequestId::Integer(request)),
        ).await??,
    )?;
    let after_list = restart_status_slots(home.path(), &thread_id).await?;
    let expected_ids = if matches!(exit, RestartExit::ManualStop) {
        &[][..]
    } else {
        std::slice::from_ref(&thread_id)
    };
    assert_eq!(listed.restart_recovery_thread_ids.as_deref(), Some(expected_ids));
    eprintln!("after first list: {after_list:?}");
    if subscription_wait {
        let expected = serde_json::to_string(&restart)?;
        let expected = (Some(expected.clone()), Some(expected));
        assert_eq!(after_list, expected, "first list DB slots");
        assert_eq!(
            listed.data.iter().find(|thread| thread.id == thread_id).unwrap().lifecycle_status,
            restart,
        );
        if !matches!(exit, RestartExit::LegacyWaiting) {
            return Ok(());
        }
    }
    if !matches!(exit, RestartExit::LegacyWaiting | RestartExit::StaleActive) {
    let before_read = restart_status_slots(home.path(), &thread_id).await?;
    eprintln!("before first read: {before_read:?}");
    let request = second.send_thread_read_request(ThreadReadParams {
        thread_id: thread_id.clone(),
        include_turns: false,
    }).await?;
    let read_response = timeout(DEFAULT_READ_TIMEOUT,
        second.read_stream_until_response_or_error_message(RequestId::Integer(request)),
    ).await??;
    let after_read = restart_status_slots(home.path(), &thread_id).await?;
    eprintln!("after first read: {after_read:?}");
    let expected = serde_json::to_string(&restart)?;
    let expected = (Some(expected.clone()), Some(expected));
    assert_eq!(after_exit, expected, "old process exit");
    assert_eq!(after_list, expected, "first list DB slots");
    assert_eq!(before_read, expected, "before first read");
    assert_eq!(after_read, expected, "after first read");
    assert_eq!(
        listed.data.iter().find(|thread| thread.id == thread_id).unwrap().lifecycle_status,
        restart,
    );
    let read: ThreadReadResponse = match read_response {
        JSONRPCMessage::Response(response) => to_response(response)?,
        other => anyhow::bail!("first read returned {other:?}"),
    };
    assert_eq!(
        read.thread.lifecycle_status,
        restart,
    );
    }
    if matches!(exit, RestartExit::LegacyWaiting | RestartExit::StaleActive) {
        let serialized = serde_json::to_string(&restart)?;
        assert_eq!(after_list, (Some(serialized.clone()), Some(serialized)));
        assert_eq!(
            listed.data.iter().find(|thread| thread.id == thread_id).unwrap().lifecycle_status,
            restart,
        );
    }
    let request = second.send_turn_start_request(TurnStartParams {
        thread_id: thread_id.clone(),
        input: vec![V2UserInput::Text {
            text: "normal recovery input".into(),
            text_elements: Vec::new(),
        }],
        ..Default::default()
    }).await?;
    let _: TurnStartResponse = to_response(
        timeout(DEFAULT_READ_TIMEOUT,
            second.read_stream_until_response_message(RequestId::Integer(request)),
        ).await??,
    )?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        second.read_stream_until_notification_message("turn/completed"),
    ).await??;
    assert_eq!(server.requests().await.len(), if child_wait { 5 } else { 4 }, "wait tool roundtrip, original and recovery input");
    let request = second.send_thread_list_request(ThreadListParams {
        include_restart_recovery: Some(true),
        use_state_db_only: true,
        model_providers: Some(Vec::new()),
        cursor: None,
        limit: Some(10),
        sort_key: None,
        sort_direction: None,
        source_kinds: None,
        archived: None,
        cwd: None,
        search_term: None,
    }).await?;
    let listed: ThreadListResponse = to_response(
        timeout(DEFAULT_READ_TIMEOUT,
            second.read_stream_until_response_message(RequestId::Integer(request)),
        ).await??,
    )?;
    let status = &listed.data.iter().find(|thread| thread.id == thread_id).unwrap().lifecycle_status;
    assert_eq!(listed.restart_recovery_thread_ids, Some(Vec::new()));
    if subscription_wait {
        assert_eq!(status, &waiting);
        return Ok(());
    }
    assert!(matches!(status, ThreadLifecycleStatus::Final {
        result: ThreadLifecycleFinalStatus::Completed { .. },
    }));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thread_status_changed_emits_runtime_updates() -> Result<()> {
    let codex_home = TempDir::new()?;
    let responses = vec![create_final_assistant_message_sse_response("done")?];
    let server = create_mock_responses_server_sequence(responses).await;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("RUST_LOG", Some("info"))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_resp)?;

    let turn_start_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "collect status updates".to_string(),
                text_elements: Vec::new(),
            }],
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let turn_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(turn_start_resp)?;

    let mut saw_active_running = false;
    let mut saw_idle_after_turn = false;
    let deadline = tokio::time::Instant::now() + DEFAULT_READ_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let message = match timeout(remaining, mcp.read_next_message()).await {
            Ok(Ok(message)) => message,
            _ => break,
        };
        match message {
            JSONRPCMessage::Notification(JSONRPCNotification {
                method,
                params: Some(params),
            }) if method == "thread/status/changed" => {
                let notification: ThreadStatusChangedNotification = serde_json::from_value(params)?;
                if notification.thread_id != thread.id {
                    continue;
                }
                match notification.lifecycle_status {
                    ThreadLifecycleStatus::Initializing => {}
                    ThreadLifecycleStatus::Active { .. } => {
                        saw_active_running = true;
                    }
                    ThreadLifecycleStatus::Waiting { .. } => {}
                    ThreadLifecycleStatus::Final {
                        result:
                            ThreadLifecycleFinalStatus::Completed { .. }
                            | ThreadLifecycleFinalStatus::Errored { .. }
                            | ThreadLifecycleFinalStatus::Interrupted
                            | ThreadLifecycleFinalStatus::RuntimeRestartInterrupted
                            | ThreadLifecycleFinalStatus::Shutdown,
                    } => {
                        if saw_active_running {
                            saw_idle_after_turn = true;
                        }
                    }
                    ThreadLifecycleStatus::SystemError { .. } => {
                        if saw_active_running {
                            saw_idle_after_turn = true;
                        }
                    }
                    ThreadLifecycleStatus::NotLoaded => {
                        if saw_active_running {
                            saw_idle_after_turn = true;
                        }
                    }
                }
            }
            _ => {}
        }

        if saw_active_running && saw_idle_after_turn {
            break;
        }
    }

    assert!(
        saw_active_running,
        "expected running active flag in thread/status/changed notifications"
    );
    assert!(
        saw_idle_after_turn,
        "expected idle status after turn completion in thread/status/changed notifications"
    );
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_turn_reopens_persisted_final_status_and_returns_to_final() -> Result<()> {
    let codex_home = TempDir::new()?;
    let (complete_second_turn_tx, complete_second_turn_rx) = tokio::sync::oneshot::channel();
    let mut complete_second_turn_tx = Some(complete_second_turn_tx);
    let (server, _completions) = start_streaming_sse_server(vec![
        vec![StreamingSseChunk {
            gate: None,
            body: create_final_assistant_message_sse_response("first done")?,
        }],
        vec![
            StreamingSseChunk {
                gate: None,
                body: responses::sse(vec![responses::ev_response_created("resp-2")]),
            },
            StreamingSseChunk {
                gate: Some(complete_second_turn_rx),
                body: responses::sse(vec![
                    responses::ev_assistant_message("msg-2", "second done"),
                    responses::ev_completed("resp-2"),
                ]),
            },
        ],
    ])
    .await;
    create_config_toml(codex_home.path(), server.uri())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("RUST_LOG", Some("info"))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_resp)?;

    for text in ["finish the first turn", "start new work"] {
        let turn_start_id = mcp
            .send_turn_start_request(TurnStartParams {
                thread_id: thread.id.clone(),
                input: vec![V2UserInput::Text {
                    text: text.to_string(),
                    text_elements: Vec::new(),
                }],
                model: Some("mock-model".to_string()),
                ..Default::default()
            })
            .await?;
        let turn_start_resp: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
        )
        .await??;
        let _: TurnStartResponse = to_response(turn_start_resp)?;

        if text == "finish the first turn" {
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_notification_message("turn/completed"),
            )
            .await??;
            mcp.clear_message_buffer();
            continue;
        }

        let mut saw_reopened_active = false;
        let deadline = tokio::time::Instant::now() + DEFAULT_READ_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let message = timeout(remaining, mcp.read_next_message()).await??;
            match message {
                JSONRPCMessage::Notification(JSONRPCNotification {
                    method,
                    params: Some(params),
                }) if method == "thread/status/changed" => {
                    let notification: ThreadStatusChangedNotification =
                        serde_json::from_value(params)?;
                    if notification.thread_id == thread.id
                        && matches!(
                            notification.lifecycle_status,
                            ThreadLifecycleStatus::Active { ref active_flags }
                                if active_flags
                                    == &[ThreadLifecycleActiveFlag::Running]
                        )
                    {
                        saw_reopened_active = true;
                    }
                }
                _ => {}
            }
            if saw_reopened_active {
                break;
            }
        }
        assert!(
            saw_reopened_active,
            "new work must reopen a previously completed thread as active"
        );

        let active_list_id = mcp
            .send_thread_list_request(ThreadListParams {
                include_restart_recovery: None,
                cursor: None,
                limit: Some(10),
                sort_key: None,
                sort_direction: None,
                model_providers: Some(Vec::new()),
                source_kinds: None,
                archived: None,
                cwd: None,
                use_state_db_only: true,
                search_term: None,
            })
            .await?;
        let active_list_resp: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(active_list_id)),
        )
        .await??;
        let ThreadListResponse {
            data: active_threads,
            ..
        } = to_response(active_list_resp)?;
        let active_thread = active_threads
            .into_iter()
            .find(|candidate| candidate.id == thread.id)
            .context("active thread missing from state-db-only list")?;
        assert_eq!(
            active_thread.lifecycle_status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            "TurnStarted must persist Active/Running before model completion"
        );

        complete_second_turn_tx
            .take()
            .context("second turn completion gate already released")?
            .send(())
            .map_err(|_| anyhow::anyhow!("second turn completion gate was dropped"))?;
        timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("turn/completed"),
        )
        .await??;
    }

    let list_id = mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: Some(10),
            sort_key: None,
            sort_direction: None,
            model_providers: Some(Vec::new()),
            source_kinds: None,
            archived: None,
            cwd: None,
            use_state_db_only: true,
            search_term: None,
        })
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let ThreadListResponse { data, .. } = to_response(list_resp)?;
    let listed = data
        .into_iter()
        .find(|candidate| candidate.id == thread.id)
        .context("completed thread missing from state-db-only list")?;
    assert!(
        matches!(
            listed.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Completed { .. }
            }
        ),
        "completed second turn must persist Final, got {:?}",
        listed.lifecycle_status
    );

    Ok(())
}

#[tokio::test]
async fn thread_status_changed_can_be_opted_out() -> Result<()> {
    let codex_home = TempDir::new()?;
    let responses = vec![create_final_assistant_message_sse_response("done")?];
    let server = create_mock_responses_server_sequence(responses).await;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    let message = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.initialize_with_capabilities(
            ClientInfo {
                name: "codex_vscode".to_string(),
                title: Some("Codex VS Code Extension".to_string()),
                version: "0.1.0".to_string(),
            },
            Some(InitializeCapabilities {
                experimental_api: true,
                request_attestation: false,
                opt_out_notification_methods: Some(vec!["thread/status/changed".to_string()]),
            }),
        ),
    )
    .await??;
    let JSONRPCMessage::Response(_) = message else {
        anyhow::bail!("expected initialize response, got {message:?}");
    };

    let thread_start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_resp)?;

    let turn_start_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id,
            input: vec![V2UserInput::Text {
                text: "run once".to_string(),
                text_elements: Vec::new(),
            }],
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let turn_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(turn_start_resp)?;

    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    let status_update = timeout(
        std::time::Duration::from_millis(500),
        mcp.read_stream_until_notification_message("thread/status/changed"),
    )
    .await;
    match status_update {
        Err(_) => {}
        Ok(Ok(notification)) => {
            anyhow::bail!(
                "thread/status/changed should be filtered by optOutNotificationMethods; got: {notification:?}"
            );
        }
        Ok(Err(err)) => {
            anyhow::bail!(
                "expected timeout waiting for filtered thread/status/changed, got: {err}"
            );
        }
    }

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn in_progress_poll_event_turn_reads_active_status() -> Result<()> {
    let codex_home = TempDir::new()?;
    let responses = vec![
        responses::sse(vec![
            responses::ev_response_created("resp-1"),
            responses::ev_function_call("call-poll", "poll_event", "{}"),
            responses::ev_completed("resp-1"),
        ]),
        create_final_assistant_message_sse_response("woke")?,
    ];
    let server = create_mock_responses_server_sequence(responses).await;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("RUST_LOG", Some("info"))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_resp)?;

    let turn_start_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "wait for the next event".to_string(),
                text_elements: Vec::new(),
            }],
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let turn_start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
    )
    .await??;
    let turn: TurnStartResponse = to_response(turn_start_resp)?;

    let deadline = tokio::time::Instant::now() + DEFAULT_READ_TIMEOUT;
    let mut saw_in_progress_poll_event = false;
    while tokio::time::Instant::now() < deadline {
        let thread_read_id = mcp
            .send_thread_read_request(ThreadReadParams {
                thread_id: thread.id.clone(),
                include_turns: true,
            })
            .await?;
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let thread_read_resp: JSONRPCResponse = timeout(
            remaining,
            mcp.read_stream_until_response_message(RequestId::Integer(thread_read_id)),
        )
        .await??;
        let ThreadReadResponse { thread, .. } = to_response(thread_read_resp)?;
        saw_in_progress_poll_event = thread
            .turns
            .iter()
            .flat_map(|turn| &turn.items)
            .any(|item| {
                matches!(
                    item,
                    ThreadItem::BuiltinToolCall {
                        tool,
                        status,
                        ..
                    } if tool == "poll_event" && *status == DynamicToolCallStatus::InProgress
                )
            });
        if saw_in_progress_poll_event {
            assert!(
                matches!(
                    thread.lifecycle_status,
                    ThreadLifecycleStatus::Active { .. }
                ),
                "in-progress turn must stay active, got {:?}",
                thread.lifecycle_status
            );
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        saw_in_progress_poll_event,
        "expected poll_event builtin call to be in progress"
    );

    let steer_id = mcp
        .send_turn_steer_request(TurnSteerParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "wake".to_string(),
                text_elements: Vec::new(),
            }],
            responsesapi_client_metadata: None,
            expected_turn_id: turn.turn.id,
        })
        .await?;
    let steer_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(steer_id)),
    )
    .await??;
    let _: TurnSteerResponse = to_response(steer_resp)?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    Ok(())
}

fn create_config_toml(codex_home: &std::path::Path, server_uri: &str) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "untrusted"
sandbox_mode = "read-only"

model_provider = "mock_provider"

[features]
collaboration_modes = true

[features.multi_agent_v2]
default_wait_timeout_ms = 60000
max_wait_timeout_ms = 60000

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "{server_uri}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
"#
        ),
    )
}
