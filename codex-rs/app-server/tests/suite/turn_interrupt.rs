#![cfg(unix)]

use anyhow::Result;
use app_server_protocol::ClientInfo;
use app_server_protocol::ClientLifecycleRegisterParams;
use app_server_protocol::ClientLifecycleRegisterResponse;
use app_server_protocol::ClientLifecycleShutdownParams;
use app_server_protocol::ClientLifecycleShutdownResponse;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::RuntimeRestartPrepareParams;
use app_server_protocol::RuntimeRestartPrepareStatus;
use app_server_protocol::ServerRequest;
use app_server_protocol::ServerRequestResolvedNotification;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadLoadedListParams;
use app_server_protocol::ThreadLoadedListResponse;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::TurnInterruptParams;
use app_server_protocol::TurnInterruptResponse;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::TurnStartedNotification;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_mock_responses_server_sequence;
use app_test_support::create_mock_responses_server_sequence_unchecked;
use app_test_support::create_shell_command_sse_response;
use app_test_support::to_response;
use protocol::ThreadId;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const INVALID_REQUEST_ERROR_CODE: i64 = -32600;

#[tokio::test]
async fn turn_interrupt_aborts_running_turn() -> Result<()> {
    // Use a portable sleep command to keep the turn running.
    #[cfg(target_os = "windows")]
    let shell_command = vec![
        "powershell".to_string(),
        "-Command".to_string(),
        "Start-Sleep -Seconds 10".to_string(),
    ];
    #[cfg(not(target_os = "windows"))]
    let shell_command = vec!["sleep".to_string(), "10".to_string()];

    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;
    let working_directory = tmp.path().join("workdir");
    std::fs::create_dir(&working_directory)?;

    // Mock server: long-running shell command then (after abort) nothing else needed.
    let server =
        create_mock_responses_server_sequence_unchecked(vec![create_shell_command_sse_response(
            shell_command.clone(),
            Some(&working_directory),
            Some(10_000),
            "call_sleep",
        )?])
        .await;
    create_config_toml(&codex_home, &server.uri(), "never", "workspace-write")?;

    let mut mcp = McpProcess::new(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    // Start a thread and capture its id.
    let thread_req = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_req)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;

    // Start a turn that triggers a long-running command.
    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "run sleep".to_string(),
                text_elements: Vec::new(),
            }],
            cwd: Some(working_directory.clone()),
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let TurnStartResponse { turn } = to_response::<TurnStartResponse>(turn_resp)?;
    let turn_id = turn.id.clone();

    // Give the command a brief moment to start.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    let thread_id = thread.id.clone();
    // Interrupt the in-progress turn by id.
    let interrupt_id = mcp
        .send_turn_interrupt_request(TurnInterruptParams {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
        })
        .await?;
    let interrupt_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(interrupt_id)),
    )
    .await??;
    let _resp: TurnInterruptResponse = to_response::<TurnInterruptResponse>(interrupt_resp)?;

    let completed_notif: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;
    let completed: TurnCompletedNotification = serde_json::from_value(
        completed_notif
            .params
            .expect("turn/completed params must be present"),
    )?;
    assert_eq!(completed.thread_id, thread_id);
    assert_eq!(completed.turn.status, TurnStatus::Interrupted);

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runtime_restart_shutdown_survives_transport_cleanup() -> Result<()> {
    let shell_command = vec!["sleep".to_string(), "30".to_string()];
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;
    let working_directory = tmp.path().join("workdir");
    std::fs::create_dir(&working_directory)?;
    let server = create_mock_responses_server_sequence_unchecked(vec![
        create_final_assistant_message_sse_response("already done")?,
        create_shell_command_sse_response(
            shell_command,
            Some(&working_directory),
            Some(30_000),
            "call_restart_sleep",
        )?,
        create_shell_command_sse_response(
            vec!["sleep".to_string(), "3".to_string()],
            Some(&working_directory),
            Some(3_000),
            "call_recovery_sleep",
        )?,
        create_final_assistant_message_sse_response("recovered")?,
    ])
    .await;
    create_config_toml(&codex_home, &server.uri(), "never", "workspace-write")?;

    let (thread_id, completed_thread_id) = {
        let mut mcp = McpProcess::new(&codex_home).await?;
        timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.initialize_with_client_info(ClientInfo {
                name: "root_worker_prototype_electron".to_string(),
                title: None,
                version: "test".to_string(),
            }),
        )
        .await??;
        let register_id = mcp
            .send_client_lifecycle_register_request(ClientLifecycleRegisterParams {
                host_id: "runtime-restart-shutdown-test".to_string(),
            })
            .await?;
        let registered: ClientLifecycleRegisterResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(register_id)),
            )
            .await??,
        )?;
        assert!(registered.registered);

        let completed_request = mcp
            .send_thread_start_request(ThreadStartParams {
                model: Some("mock-model".to_string()),
                cwd: Some(working_directory.to_string_lossy().into_owned()),
                ..Default::default()
            })
            .await?;
        let completed_thread: ThreadStartResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(completed_request)),
            )
            .await??,
        )?;
        let completed_id = completed_thread.thread.id;
        let completed_turn = mcp
            .send_turn_start_request(TurnStartParams {
                thread_id: completed_id.clone(),
                input: vec![V2UserInput::Text {
                    text: "finish before restart".to_string(),
                    text_elements: Vec::new(),
                }],
                ..Default::default()
            })
            .await?;
        let _: TurnStartResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(completed_turn)),
            )
            .await??,
        )?;
        let notification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("turn/completed"),
        )
        .await??;
        let completed: TurnCompletedNotification =
            serde_json::from_value(notification.params.expect("completed params"))?;
        assert_eq!(completed.thread_id, completed_id);
        assert_eq!(completed.turn.status, TurnStatus::Completed);

        let thread_request = mcp
            .send_thread_start_request(ThreadStartParams {
                model: Some("mock-model".to_string()),
                ..Default::default()
            })
            .await?;
        let ThreadStartResponse { thread, .. } = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(thread_request)),
            )
            .await??,
        )?;
        let turn_request = mcp
            .send_turn_start_request(TurnStartParams {
                thread_id: thread.id.clone(),
                input: vec![V2UserInput::Text {
                    text: "run sleep".to_string(),
                    text_elements: Vec::new(),
                }],
                cwd: Some(working_directory),
                ..Default::default()
            })
            .await?;
        let _: TurnStartResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(turn_request)),
            )
            .await??,
        )?;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;

        let shutdown_request = mcp
            .send_client_lifecycle_shutdown_request(ClientLifecycleShutdownParams {
                reason: Some("runtime restart teardown regression".to_string()),
                runtime_restart: Some(RuntimeRestartPrepareParams {}),
            })
            .await?;
        let shutdown: ClientLifecycleShutdownResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(shutdown_request)),
            )
            .await??,
        )?;
        assert!(shutdown.shutdown);
        assert_eq!(
            Some(RuntimeRestartPrepareStatus::Prepared),
            shutdown.runtime_restart.map(|report| report.status)
        );

        let loaded_request = mcp
            .send_thread_loaded_list_request(ThreadLoadedListParams::default())
            .await?;
        let loaded: ThreadLoadedListResponse = to_response(
            timeout(
                DEFAULT_READ_TIMEOUT,
                mcp.read_stream_until_response_message(RequestId::Integer(loaded_request)),
            )
            .await??,
        )?;
        assert!(
            loaded.data.contains(&thread.id),
            "prepare leaves thread teardown to transport shutdown"
        );
        assert!(timeout(DEFAULT_READ_TIMEOUT, mcp.close_stdin_and_wait_for_exit()).await??.success());

        (thread.id, completed_id)
    };

    let state_db =
        state::StateRuntime::init(codex_home.clone(), "mock_provider".to_string()).await?;
    let stored = state_db
        .get_thread(ThreadId::from_string(&thread_id)?)
        .await?
        .expect("runtime restart thread metadata after transport cleanup");
    assert_eq!(
        stored.thread_status,
        Some(ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        }),
    );
    let completed = state_db
        .get_thread(ThreadId::from_string(&completed_thread_id)?)
        .await?
        .expect("completed thread after runtime restart and transport cleanup");
    assert_eq!(
        completed.thread_status,
        Some(ThreadLifecycleStatus::completed(Some(
            "already done".to_string()
        ))),
    );

    // A fresh process must list only the genuinely interrupted thread as a
    // restart recovery candidate. The desktop consumes this exact typed fact.
    let mut restarted = McpProcess::new(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let list_request = restarted
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            limit: Some(100),
            cursor: None,
            sort_key: None,
            sort_direction: None,
            model_providers: None,
            source_kinds: None,
            archived: None,
            cwd: None,
            use_state_db_only: false,
            search_term: None,
        })
        .await?;
    let listed: ThreadListResponse = to_response(
        timeout(
            DEFAULT_READ_TIMEOUT,
            restarted.read_stream_until_response_message(RequestId::Integer(list_request)),
        )
        .await??,
    )?;
    let interrupted_ids: Vec<_> = listed
        .data
        .iter()
        .filter(|thread| {
            matches!(
                thread.lifecycle_status,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Interrupted
                }
            )
        })
        .map(|thread| thread.id.as_str())
        .collect();
    assert_eq!(interrupted_ids, vec![thread_id.as_str()]);
    assert_eq!(
        listed
            .data
            .iter()
            .find(|thread| thread.id == completed_thread_id)
            .expect("completed thread remains listed")
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("already done".to_string())),
    );

    // The desktop sends ordinary turn/start directly to a cold interrupted
    // thread; it does not issue thread/resume first.
    let recovery_request = restarted
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![V2UserInput::Text {
                text: "continue after restart".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let recovery: TurnStartResponse = to_response(
        timeout(
            DEFAULT_READ_TIMEOUT,
            restarted.read_stream_until_response_message(RequestId::Integer(recovery_request)),
        )
        .await??,
    )?;
    let started = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_notification_message("turn/started"),
    )
    .await??;
    let started: TurnStartedNotification =
        serde_json::from_value(started.params.expect("started params"))?;
    assert_eq!(started.thread_id, thread_id);
    assert_eq!(started.turn.id, recovery.turn.id);
    timeout(DEFAULT_READ_TIMEOUT, async {
        loop {
            let stored = state_db
                .get_thread(ThreadId::from_string(&thread_id)?)
                .await?
                .expect("recovering thread");
            if matches!(
                stored.thread_status,
                Some(ThreadLifecycleStatus::Active { .. })
            ) {
                return Ok::<(), anyhow::Error>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await??;
    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_notification_message("turn/completed"),
    )
    .await??;
    let recovered: TurnCompletedNotification =
        serde_json::from_value(notification.params.expect("completed params"))?;
    assert_eq!(recovered.thread_id, thread_id);
    assert_eq!(recovered.turn.id, recovery.turn.id);
    assert_eq!(recovered.turn.status, TurnStatus::Completed);
    assert!(
        timeout(
            std::time::Duration::from_millis(200),
            restarted.read_stream_until_matching_notification(
                "duplicate lifecycle event",
                |event| {
                    matches!(event.method.as_str(), "turn/started" | "turn/completed")
                        && event
                            .params
                            .as_ref()
                            .and_then(|params| params.get("threadId"))
                            .and_then(serde_json::Value::as_str)
                            == Some(thread_id.as_str())
                }
            ),
        )
        .await
        .is_err(),
        "recovery emits one start and one completion"
    );
    let completed_status = ThreadLifecycleStatus::completed(Some("recovered".to_string()));
    assert_eq!(
        state_db
            .get_thread(ThreadId::from_string(&thread_id)?)
            .await?
            .expect("recovered thread")
            .thread_status,
        Some(completed_status.clone()),
    );
    drop(restarted);
    let mut cold = McpProcess::new(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, cold.initialize()).await??;
    let list_request = cold
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: Some(100),
            sort_key: None,
            sort_direction: None,
            model_providers: None,
            source_kinds: None,
            archived: None,
            cwd: None,
            use_state_db_only: false,
            search_term: None,
        })
        .await?;
    let listed: ThreadListResponse = to_response(
        timeout(
            DEFAULT_READ_TIMEOUT,
            cold.read_stream_until_response_message(RequestId::Integer(list_request)),
        )
        .await??,
    )?;
    assert_eq!(
        listed
            .data
            .iter()
            .find(|thread| thread.id == thread_id)
            .expect("cold recovered thread")
            .lifecycle_status,
        completed_status,
    );
    let read_request = cold
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: true,
        })
        .await?;
    let read: ThreadReadResponse = to_response(
        timeout(
            DEFAULT_READ_TIMEOUT,
            cold.read_stream_until_response_message(RequestId::Integer(read_request)),
        )
        .await??,
    )?;
    assert_eq!(
        read.thread.lifecycle_status,
        ThreadLifecycleStatus::completed(Some("recovered".to_string())),
    );

    Ok(())
}

#[tokio::test]
async fn turn_interrupt_rejects_completed_turn() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence_unchecked(vec![
        create_final_assistant_message_sse_response("done")?,
    ])
    .await;
    create_config_toml(&codex_home, &server.uri(), "never", "workspace-write")?;

    let mut mcp = McpProcess::new(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_req = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_req)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "say done".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let TurnStartResponse { turn } = to_response::<TurnStartResponse>(turn_resp)?;

    let completed_notif: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;
    let completed: TurnCompletedNotification = serde_json::from_value(
        completed_notif
            .params
            .expect("turn/completed params must be present"),
    )?;
    assert_eq!(completed.thread_id, thread.id);
    assert_eq!(completed.turn.id, turn.id);
    assert_eq!(completed.turn.status, TurnStatus::Completed);

    let interrupt_id = mcp
        .send_turn_interrupt_request(TurnInterruptParams {
            thread_id: thread.id,
            turn_id: turn.id,
        })
        .await?;

    let interrupt_err: JSONRPCError = timeout(
        std::time::Duration::from_millis(500),
        mcp.read_stream_until_error_message(RequestId::Integer(interrupt_id)),
    )
    .await??;
    assert_eq!(interrupt_err.error.code, INVALID_REQUEST_ERROR_CODE);

    Ok(())
}

#[tokio::test]
async fn turn_interrupt_resolves_pending_command_approval_request() -> Result<()> {
    #[cfg(target_os = "windows")]
    let shell_command = vec![
        "powershell".to_string(),
        "-Command".to_string(),
        "Start-Sleep -Seconds 10".to_string(),
    ];
    #[cfg(not(target_os = "windows"))]
    let shell_command = vec![
        "python3".to_string(),
        "-c".to_string(),
        "import time; time.sleep(10)".to_string(),
    ];

    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;
    let working_directory = tmp.path().join("workdir");
    std::fs::create_dir(&working_directory)?;

    let server = create_mock_responses_server_sequence(vec![create_shell_command_sse_response(
        shell_command.clone(),
        Some(&working_directory),
        Some(10_000),
        "call_sleep_approval",
    )?])
    .await;
    create_config_toml(&codex_home, &server.uri(), "untrusted", "read-only")?;

    let mut mcp = McpProcess::new(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_req = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_req)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "run python".to_string(),
                text_elements: Vec::new(),
            }],
            cwd: Some(working_directory),
            approval_policy: Some(app_server_protocol::AskForApproval::UnlessTrusted),
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let TurnStartResponse { turn } = to_response::<TurnStartResponse>(turn_resp)?;

    let request = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_request_message(),
    )
    .await??;
    let ServerRequest::CommandExecutionRequestApproval { request_id, params } = request else {
        panic!("expected CommandExecutionRequestApproval request");
    };
    assert!(params.item_id.starts_with("call_sleep_approval-attempt-"));
    assert_eq!(params.thread_id, thread.id);
    assert_eq!(params.turn_id, turn.id);

    let interrupt_id = mcp
        .send_turn_interrupt_request(TurnInterruptParams {
            thread_id: thread.id.clone(),
            turn_id: turn.id.clone(),
        })
        .await?;
    let interrupt_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(interrupt_id)),
    )
    .await??;
    let _resp: TurnInterruptResponse = to_response::<TurnInterruptResponse>(interrupt_resp)?;

    let resolved_notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("serverRequest/resolved"),
    )
    .await??;
    let resolved: ServerRequestResolvedNotification = serde_json::from_value(
        resolved_notification
            .params
            .clone()
            .expect("serverRequest/resolved params must be present"),
    )?;
    assert_eq!(resolved.thread_id, thread.id);
    assert_eq!(resolved.request_id, request_id);

    let completed_notif: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;
    let completed: TurnCompletedNotification = serde_json::from_value(
        completed_notif
            .params
            .expect("turn/completed params must be present"),
    )?;
    assert_eq!(completed.thread_id, thread.id);
    assert_eq!(completed.turn.status, TurnStatus::Interrupted);

    Ok(())
}

// Helper to create a config.toml pointing at the mock model server.
fn create_config_toml(
    codex_home: &std::path::Path,
    server_uri: &str,
    approval_policy: &str,
    sandbox_mode: &str,
) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "{approval_policy}"
approvals_reviewer = "user"
sandbox_mode = "{sandbox_mode}"

model_provider = "mock_provider"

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
