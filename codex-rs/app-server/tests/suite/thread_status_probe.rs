use anyhow::Result;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadInputParams;
use app_server_protocol::ThreadInputResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadStatusParams;
use app_server_protocol::ThreadStatusResponse;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_mock_responses_server_repeating_assistant;
use app_test_support::to_response;
use core_test_support::responses;
use core_test_support::streaming_sse::StreamingSseChunk;
use core_test_support::streaming_sse::start_streaming_sse_server;
use pretty_assertions::assert_eq;
use tempfile::TempDir;
use tokio::time::timeout;

use super::test_config::create_config_toml;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

async fn thread_status(mcp: &mut McpProcess, thread_id: &str) -> Result<ThreadStatusResponse> {
    let request_id = mcp
        .send_thread_status_request(ThreadStatusParams {
            thread_id: thread_id.to_string(),
        })
        .await?;
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    to_response::<ThreadStatusResponse>(resp)
}

async fn start_thread(mcp: &mut McpProcess) -> Result<String> {
    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(resp)?;
    Ok(thread.id)
}

async fn send_turn_input(mcp: &mut McpProcess, thread_id: &str, text: &str) -> Result<()> {
    let request_id = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread_id.to_string(),
            input: vec![V2UserInput::Text {
                text: text.to_string(),
                text_elements: Vec::new(),
            }],
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let _: ThreadInputResponse = to_response::<ThreadInputResponse>(resp)?;
    Ok(())
}

/// A thread that has never run a turn reports `completed` with no turn id, so a
/// control plane treats it as idle rather than stuck.
#[tokio::test]
async fn thread_status_without_turns_reports_completed() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;

    // `thread/start` injects the initial context on a background "turn"
    // (`auto-compact-0`), so the thread can briefly report `inProgress`. Wait
    // for that to settle, then a never-run thread must read as idle.
    let deadline = tokio::time::Instant::now() + DEFAULT_READ_TIMEOUT;
    let status = loop {
        let status = thread_status(&mut mcp, &thread_id).await?;
        if status.status == TurnStatus::Completed {
            break status;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "thread never settled to completed: last status {:?}",
            status.status
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!(status.status, TurnStatus::Completed);
    assert_eq!(status.turn_id, None);

    Ok(())
}

/// While a turn is running (gated model stream), `thread/status` reports
/// `inProgress` and carries the active turn id.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thread_status_reports_in_progress_for_active_turn() -> Result<()> {
    let codex_home = TempDir::new()?;
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let (server, _completions) = start_streaming_sse_server(vec![vec![
        StreamingSseChunk {
            gate: None,
            body: responses::sse(vec![responses::ev_response_created("resp-1")]),
        },
        StreamingSseChunk {
            gate: Some(release_rx),
            body: create_final_assistant_message_sse_response("done")?,
        },
    ]])
    .await;
    create_config_toml(codex_home.path(), server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    send_turn_input(&mut mcp, &thread_id, "keep running").await?;
    let started = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;
    let active_turn_id = started
        .params
        .as_ref()
        .and_then(|params| params.get("turn"))
        .and_then(|turn| turn.get("id"))
        .and_then(|value| value.as_str())
        .expect("turn/started must carry a turnId")
        .to_string();

    let status = thread_status(&mut mcp, &thread_id).await?;
    assert_eq!(status.status, TurnStatus::InProgress);
    assert_eq!(
        status.turn_id.as_deref(),
        Some(active_turn_id.as_str()),
        "an active turn must report the real active turn id"
    );
    assert!(
        status.updated_at.is_some(),
        "a live thread must report its last-updated timestamp"
    );

    // Let the turn finish so the process shuts down cleanly.
    let _ = release_tx.send(());
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    Ok(())
}

/// After a turn completes, `thread/status` reports `completed`.
#[tokio::test]
async fn thread_status_reports_completed_for_finished_turn() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    send_turn_input(&mut mcp, &thread_id, "finish a turn").await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    let status = thread_status(&mut mcp, &thread_id).await?;
    assert_eq!(status.status, TurnStatus::Completed);

    Ok(())
}

/// An unknown thread id is reported with the existing thread-not-found shape.
#[tokio::test]
async fn thread_status_unknown_thread_errors() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let missing_id = "00000000-0000-0000-0000-0000000000ff";
    let request_id = mcp
        .send_thread_status_request(ThreadStatusParams {
            thread_id: missing_id.to_string(),
        })
        .await?;
    let err = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
    )
    .await??;

    assert_eq!(
        err.error.message,
        format!("thread not found: {missing_id}")
    );

    Ok(())
}
