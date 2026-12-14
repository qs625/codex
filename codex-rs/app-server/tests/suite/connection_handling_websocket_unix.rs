use super::connection_handling_websocket::DEFAULT_READ_TIMEOUT;
use super::connection_handling_websocket::WsClient;
use super::connection_handling_websocket::connect_websocket;
use super::connection_handling_websocket::create_config_toml;
use super::connection_handling_websocket::read_jsonrpc_message;
use super::connection_handling_websocket::read_response_for_id;
use super::connection_handling_websocket::send_initialize_request;
use super::connection_handling_websocket::send_request;
use super::connection_handling_websocket::spawn_websocket_server;
use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use app_server_protocol::RequestId;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadInputParams;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_shell_command_sse_response;
use app_test_support::to_response;
use core_test_support::responses;
use futures::SinkExt;
use futures::StreamExt;
use std::process::Command as StdCommand;
use tempfile::TempDir;
use tokio::process::Child;
use tokio::time::Duration;
use tokio::time::Instant;
use tokio::time::sleep;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message as WebSocketMessage;
use wiremock::Mock;
use wiremock::matchers::method;
use wiremock::matchers::path_regex;

#[tokio::test]
async fn websocket_transport_ctrl_c_aborts_running_turn_and_exits() -> Result<()> {
    let GracefulCtrlCFixture {
        _codex_home,
        _server,
        mut process,
        mut ws,
        rollout_path,
    } = start_ctrl_c_restart_fixture(Duration::from_secs(3)).await?;

    send_sigint(&process)?;

    let status = wait_for_process_exit_within(
        &mut process,
        Duration::from_secs(10),
        "timed out waiting for Ctrl-C shutdown",
    )
    .await?;
    assert!(status.success(), "expected graceful exit, got {status}");

    expect_websocket_disconnect(&mut ws).await?;
    assert_turn_aborted_interrupted(&rollout_path)?;

    Ok(())
}

#[tokio::test]
async fn websocket_transport_sigterm_aborts_running_turn_and_exits() -> Result<()> {
    let GracefulCtrlCFixture {
        _codex_home,
        _server,
        mut process,
        mut ws,
        rollout_path,
    } = start_ctrl_c_restart_fixture(Duration::from_secs(3)).await?;

    send_sigterm(&process)?;

    let status = wait_for_process_exit_within(
        &mut process,
        Duration::from_secs(10),
        "timed out waiting for SIGTERM shutdown",
    )
    .await?;
    assert!(status.success(), "expected graceful exit, got {status}");

    expect_websocket_disconnect(&mut ws).await?;
    // A SIGTERM must durably abort the active turn as `Interrupted`, exactly
    // like `client/lifecycle/shutdown`, so a relaunch can resume it.
    assert_turn_aborted_interrupted(&rollout_path)?;

    Ok(())
}

#[tokio::test]
async fn websocket_transport_repeated_sighup_shuts_down_like_one_signal() -> Result<()> {
    let GracefulCtrlCFixture {
        _codex_home,
        _server,
        mut process,
        mut ws,
        rollout_path,
    } = start_ctrl_c_restart_fixture(Duration::from_secs(3)).await?;

    // SIGHUP is graceful-only (never escalates to a hard exit), so repeated
    // SIGHUPs still complete one graceful shutdown.
    send_sighup(&process)?;
    send_sighup(&process)?;

    let status = wait_for_process_exit_within(
        &mut process,
        Duration::from_secs(10),
        "timed out waiting for repeated SIGHUP shutdown",
    )
    .await?;
    assert!(status.success(), "expected graceful exit, got {status}");

    expect_websocket_disconnect(&mut ws).await?;
    assert_turn_aborted_interrupted(&rollout_path)?;

    Ok(())
}

/// A turn parked on a command-execution approval cannot be settled locally:
/// the session shutdown waits for the (never-arriving) external response, so a
/// single shutdown signal cannot finish within the short window below. This
/// is what makes the two tests below able to tell "second signal forced an
/// exit" apart from "the first signal's bounded graceful teardown completed".
///
/// The first signal must still be graceful (it does not exit within 2s),
/// while a second forceable signal must escalate to an exit within 5s. If the
/// forced-break logic regresses, the second signal is ignored and the process
/// stays parked until the ~10s shutdown timeout, exceeding the 5s window.
#[tokio::test]
async fn websocket_transport_single_signal_waits_for_pending_approval() -> Result<()> {
    let PendingApprovalFixture {
        _codex_home,
        _server,
        mut process,
        ws: _ws,
    } = start_pending_approval_fixture().await?;

    send_sigterm(&process)?;
    assert_process_does_not_exit_within(
        &mut process,
        Duration::from_secs(2),
        "single signal must not force-exit while the turn waits on approval",
    )
    .await?;

    process.start_kill().context("failed to kill parked process")?;
    let _ = process.wait().await;

    Ok(())
}

#[tokio::test]
async fn websocket_transport_second_signal_forces_exit_during_teardown() -> Result<()> {
    let PendingApprovalFixture {
        _codex_home,
        _server,
        mut process,
        mut ws,
    } = start_pending_approval_fixture().await?;

    // The first signal starts the durable graceful teardown, which is parked
    // on the pending approval response. A second forceable signal during that
    // teardown must escalate to an immediate exit instead of waiting for the
    // shutdown timeout.
    send_sigterm(&process)?;
    sleep(Duration::from_millis(50)).await;
    send_sigint(&process)?;

    let status = wait_for_process_exit_within(
        &mut process,
        Duration::from_secs(5),
        "timed out waiting for forced exit after a second shutdown signal",
    )
    .await?;
    assert!(status.success(), "expected clean forced exit, got {status}");

    expect_websocket_disconnect(&mut ws).await?;

    Ok(())
}

struct GracefulCtrlCFixture {
    _codex_home: TempDir,
    _server: wiremock::MockServer,
    process: Child,
    ws: WsClient,
    rollout_path: std::path::PathBuf,
}

struct PendingApprovalFixture {
    _codex_home: TempDir,
    _server: wiremock::MockServer,
    process: Child,
    ws: WsClient,
}

/// Start an app-server whose only turn is parked on a command-execution
/// approval. The client never answers that request, so the turn's shutdown
/// settlement waits on an external response that never arrives.
async fn start_pending_approval_fixture() -> Result<PendingApprovalFixture> {
    let server = responses::start_mock_server().await;
    Mock::given(method("POST"))
        .and(path_regex(".*/responses$"))
        .respond_with(responses::sse_response(create_shell_command_sse_response(
            vec![
                "python3".to_string(),
                "-c".to_string(),
                "print(42)".to_string(),
            ],
            /*workdir*/ None,
            Some(5000),
            "call-approval",
        )?))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    // `untrusted` forces the shell command to raise an approval request that
    // this client never answers, parking the turn on an external response.
    create_config_toml(codex_home.path(), &server.uri(), "untrusted")?;

    let (process, bind_addr) = spawn_websocket_server(codex_home.path()).await?;
    let mut ws = connect_websocket(bind_addr).await?;

    send_initialize_request(&mut ws, /*id*/ 1, "ws_pending_approval").await?;
    let init_response = read_response_for_id(&mut ws, /*id*/ 1).await?;
    assert_eq!(init_response.id, RequestId::Integer(1));

    send_thread_start_request(&mut ws, /*id*/ 2).await?;
    let thread_start_response = read_response_for_id(&mut ws, /*id*/ 2).await?;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_response)?;

    send_turn_start_request(&mut ws, /*id*/ 3, &thread.id).await?;
    // Read until both the turn/start response and the approval request have
    // arrived. Consuming them in one loop avoids a setup-order race where the
    // approval request could arrive before the response and be dropped.
    wait_for_turn_start_and_command_approval(&mut ws, /*turn_start_id*/ 3).await?;

    Ok(PendingApprovalFixture {
        _codex_home: codex_home,
        _server: server,
        process,
        ws,
    })
}

async fn start_ctrl_c_restart_fixture(turn_delay: Duration) -> Result<GracefulCtrlCFixture> {
    let server = responses::start_mock_server().await;
    let delayed_turn_response = create_final_assistant_message_sse_response("Done")?;
    Mock::given(method("POST"))
        .and(path_regex(".*/responses$"))
        .respond_with(responses::sse_response(delayed_turn_response).set_delay(turn_delay))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri(), "never")?;

    let (process, bind_addr) = spawn_websocket_server(codex_home.path()).await?;
    let mut ws = connect_websocket(bind_addr).await?;

    send_initialize_request(&mut ws, /*id*/ 1, "ws_graceful_shutdown").await?;
    let init_response = read_response_for_id(&mut ws, /*id*/ 1).await?;
    assert_eq!(init_response.id, RequestId::Integer(1));

    send_thread_start_request(&mut ws, /*id*/ 2).await?;
    let thread_start_response = read_response_for_id(&mut ws, /*id*/ 2).await?;
    let ThreadStartResponse { thread, .. } = to_response(thread_start_response)?;
    let rollout_path = thread
        .path
        .clone()
        .context("thread/start should return a durable rollout path")?;

    send_turn_start_request(&mut ws, /*id*/ 3, &thread.id).await?;
    let turn_start_response = read_response_for_id(&mut ws, /*id*/ 3).await?;
    assert_eq!(turn_start_response.id, RequestId::Integer(3));

    wait_for_responses_post(&server, Duration::from_secs(5)).await?;

    Ok(GracefulCtrlCFixture {
        _codex_home: codex_home,
        _server: server,
        process,
        ws,
        rollout_path,
    })
}

async fn send_thread_start_request(stream: &mut WsClient, id: i64) -> Result<()> {
    send_request(
        stream,
        "thread/start",
        id,
        Some(serde_json::to_value(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })?),
    )
    .await
}

async fn send_turn_start_request(stream: &mut WsClient, id: i64, thread_id: &str) -> Result<()> {
    send_request(
        stream,
        "thread/input",
        id,
        Some(serde_json::to_value(ThreadInputParams {
            thread_id: thread_id.to_string(),
            input: vec![V2UserInput::Text {
                text: "Hello".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })?),
    )
    .await
}

/// Wait until the turn/start response and the command-approval server request
/// have both arrived, in either order. The approval proves the turn is parked
/// on an external response that the client never answers.
async fn wait_for_turn_start_and_command_approval(
    stream: &mut WsClient,
    turn_start_id: i64,
) -> Result<()> {
    let target_id = RequestId::Integer(turn_start_id);
    let mut saw_turn_start = false;
    let mut saw_approval = false;
    loop {
        let message = timeout(DEFAULT_READ_TIMEOUT, read_jsonrpc_message(stream))
            .await
            .context("timed out waiting for command approval server request")??;
        match message {
            JSONRPCMessage::Response(response) if response.id == target_id => {
                saw_turn_start = true;
            }
            JSONRPCMessage::Request(request)
                if request.method == "item/commandExecution/requestApproval" =>
            {
                saw_approval = true;
            }
            _ => continue,
        }
        if saw_turn_start && saw_approval {
            return Ok(());
        }
    }
}

async fn wait_for_responses_post(server: &wiremock::MockServer, wait_for: Duration) -> Result<()> {
    let deadline = Instant::now() + wait_for;
    loop {
        let requests = server
            .received_requests()
            .await
            .context("failed to read mock server requests")?;
        if requests
            .iter()
            .any(|request| request.method == "POST" && request.url.path().ends_with("/responses"))
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for /responses request");
        }
        sleep(Duration::from_millis(10)).await;
    }
}

/// Assert the rollout persisted a durable `turn_aborted` with `interrupted`.
fn assert_turn_aborted_interrupted(rollout_path: &std::path::Path) -> Result<()> {
    let rollout = std::fs::read_to_string(rollout_path)
        .with_context(|| format!("failed to read rollout {}", rollout_path.display()))?;
    let aborted = rollout.lines().any(|line| {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            return false;
        };
        record["type"] == "event_msg"
            && record["payload"]["type"] == "turn_aborted"
            && record["payload"]["reason"] == "interrupted"
    });
    anyhow::ensure!(
        aborted,
        "shutdown must durably persist a turn_aborted{{reason:interrupted}} in {}",
        rollout_path.display()
    );
    Ok(())
}

fn send_sigint(process: &Child) -> Result<()> {
    send_signal(process, "-INT")
}

fn send_sigterm(process: &Child) -> Result<()> {
    send_signal(process, "-TERM")
}

fn send_sighup(process: &Child) -> Result<()> {
    send_signal(process, "-HUP")
}

fn send_signal(process: &Child, signal: &str) -> Result<()> {
    let pid = process
        .id()
        .context("websocket app-server process has no pid")?;
    let status = StdCommand::new("kill")
        .arg(signal)
        .arg(pid.to_string())
        .status()
        .with_context(|| format!("failed to invoke kill {signal}"))?;
    if !status.success() {
        bail!("kill {signal} exited with {status}");
    }
    Ok(())
}

async fn wait_for_process_exit_within(
    process: &mut Child,
    window: Duration,
    timeout_context: &'static str,
) -> Result<std::process::ExitStatus> {
    timeout(window, process.wait())
        .await
        .context(timeout_context)?
        .context("failed waiting for websocket app-server process exit")
}

/// Assert the process is still running after `window`. Returns once the window
/// elapses without an exit; panics if the process exited early.
async fn assert_process_does_not_exit_within(
    process: &mut Child,
    window: Duration,
    failure_context: &'static str,
) -> Result<()> {
    match timeout(window, process.wait()).await {
        Err(_) => Ok(()),
        Ok(status) => bail!(
            "{failure_context}: process exited early with {:?}",
            status.context("failed waiting for websocket app-server process exit")
        ),
    }
}

async fn expect_websocket_disconnect(stream: &mut WsClient) -> Result<()> {
    loop {
        let frame = timeout(DEFAULT_READ_TIMEOUT, stream.next())
            .await
            .context("timed out waiting for websocket disconnect")?;
        match frame {
            None => return Ok(()),
            Some(Ok(WebSocketMessage::Close(_))) => return Ok(()),
            Some(Ok(WebSocketMessage::Ping(payload))) => {
                stream
                    .send(WebSocketMessage::Pong(payload))
                    .await
                    .context("failed to reply to ping while waiting for disconnect")?;
            }
            Some(Ok(WebSocketMessage::Pong(_))) => {}
            Some(Ok(WebSocketMessage::Frame(_))) => {}
            Some(Ok(WebSocketMessage::Text(_))) => {}
            Some(Ok(WebSocketMessage::Binary(_))) => {}
            Some(Err(_)) => return Ok(()),
        }
    }
}
