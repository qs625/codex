#![cfg(unix)]

use anyhow::Result;
use app_server::INPUT_TOO_LARGE_ERROR_CODE;
use app_server::INVALID_PARAMS_ERROR_CODE;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadInputParams;
use app_server_protocol::ThreadInputResponse;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_mock_responses_server_sequence;
use app_test_support::create_mock_responses_server_sequence_unchecked;
use app_test_support::create_shell_command_sse_response;
use app_test_support::to_response;
use app_test_support::write_mock_responses_config_toml_with_chatgpt_base_url;
use protocol::user_input::MAX_USER_INPUT_TEXT_CHARS;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn text_input(text: &str) -> Vec<V2UserInput> {
    vec![V2UserInput::Text {
        text: text.to_string(),
        text_elements: Vec::new(),
    }]
}

async fn start_thread(mcp: &mut McpProcess) -> Result<ThreadStartResponse> {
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
    to_response::<ThreadStartResponse>(thread_resp)
}

#[tokio::test]
async fn thread_input_on_idle_thread_starts_a_turn() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence(vec![
        create_final_assistant_message_sse_response("done")?,
    ])
    .await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input("hello"),
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(input_req)),
    )
    .await??;
    // `thread/input` returns the accepted turn so callers can apply it directly.
    let turn = to_response::<ThreadInputResponse>(input_resp)?.turn.expect("thread/input turn");
    assert!(!turn.id.is_empty(), "thread/input must return a turn id");

    // Idle input must admit a turn immediately and drain to completion.
    let _started: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;
    let _completed: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    Ok(())
}

#[tokio::test]
async fn thread_input_queue_for_next_turn_parks_without_starting_a_new_turn() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;
    let working_directory = tmp.path().join("workdir");
    std::fs::create_dir(&working_directory)?;

    let server =
        create_mock_responses_server_sequence_unchecked(vec![create_shell_command_sse_response(
            vec!["sleep".to_string(), "10".to_string()],
            Some(&working_directory),
            Some(10_000),
            "call_sleep",
        )?])
        .await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let turn_req = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input("run sleep"),
            cwd: Some(working_directory.clone()),
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let turn = to_response::<ThreadInputResponse>(turn_resp)?.turn.expect("thread/input turn");
    let _started: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;

    // Queue input for the next turn while the turn is active.
    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input("queued"),
            queue_for_next_turn: true,
            ..Default::default()
        })
        .await?;
    let input_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(input_req)),
    )
    .await??;
    // Queued input still reports the owning turn (the active turn it parked
    // behind), so callers can apply it without guessing.
    let queued_turn =
        to_response::<ThreadInputResponse>(input_resp)?.turn.expect("thread/input turn");
    assert_eq!(
        queued_turn.id, turn.id,
        "queued thread/input must report the active turn it parked behind"
    );

    // The queued input must surface as pending next-turn input and must not
    // have started a competing turn: the original turn is still the active one.
    let read_req = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_req)),
    )
    .await??;
    let read: ThreadReadResponse = to_response::<ThreadReadResponse>(read_resp)?;
    let pending = read
        .thread
        .pending_input
        .expect("queued input must surface as pending next-turn input");
    assert_eq!(pending.count, 1);
    assert!(!pending.items[0].id.is_empty(), "queued input needs a stable id");
    assert!(
        pending.items[0].queued_at_ms > 0,
        "queued input needs an enqueue timestamp"
    );
    assert_eq!(pending.items[0].preview, "queued");

    mcp.interrupt_turn_and_wait_for_aborted(thread.id, turn.id, DEFAULT_READ_TIMEOUT)
        .await?;

    Ok(())
}

/// Default `thread/input` (no `queueForNextTurn`) is a direct send: while a
/// turn is running it injects into that turn instead of parking on the idle
/// next-turn queue.
#[tokio::test]
async fn thread_input_defaults_to_injecting_into_the_active_turn() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;
    let working_directory = tmp.path().join("workdir");
    std::fs::create_dir(&working_directory)?;

    let server =
        create_mock_responses_server_sequence_unchecked(vec![create_shell_command_sse_response(
            vec!["sleep".to_string(), "10".to_string()],
            Some(&working_directory),
            Some(10_000),
            "call_sleep",
        )?])
        .await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let turn_req = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input("run sleep"),
            cwd: Some(working_directory.clone()),
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let turn = to_response::<ThreadInputResponse>(turn_resp)?.turn.expect("thread/input turn");
    let _started: JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;

    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input("steer now"),
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(input_req)),
    )
    .await??;
    // The default path injects into the active turn (not the next-turn queue);
    // the submission returns a turn id like the old turn/start ack did. The
    // injection-vs-queue distinction is asserted below via pending_count == 0.
    let injected_turn =
        to_response::<ThreadInputResponse>(input_resp)?.turn.expect("thread/input turn");
    assert!(!injected_turn.id.is_empty());

    // Injected input must not sit on the idle next-turn queue.
    let read_req = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_req)),
    )
    .await??;
    let read: ThreadReadResponse = to_response::<ThreadReadResponse>(read_resp)?;
    let pending_count = read.thread.pending_input.map(|pending| pending.count).unwrap_or(0);
    assert_eq!(
        pending_count, 0,
        "default thread/input must inject into the active turn, not the next-turn queue"
    );

    mcp.interrupt_turn_and_wait_for_aborted(thread.id, turn.id, DEFAULT_READ_TIMEOUT)
        .await?;

    Ok(())
}

#[tokio::test]
async fn thread_input_unknown_thread_is_rejected() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence(vec![]).await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let missing_thread_id = uuid::Uuid::new_v4().to_string();
    assert_ne!(missing_thread_id, thread.id);
    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: missing_thread_id.clone(),
            input: text_input("hello"),
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(input_req)),
    )
    .await??;
    assert_eq!(input_err.error.code, -32600);
    assert!(
        input_err.error.message.contains("thread not found"),
        "unexpected error message: {}",
        input_err.error.message
    );

    Ok(())
}

#[tokio::test]
async fn thread_input_rejects_oversized_text_input() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence(vec![]).await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let oversized_input = "x".repeat(MAX_USER_INPUT_TEXT_CHARS + 1);
    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: text_input(&oversized_input),
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(input_req)),
    )
    .await??;

    assert_eq!(input_err.error.code, INVALID_PARAMS_ERROR_CODE);
    assert_eq!(
        input_err.error.message,
        format!("Input exceeds the maximum length of {MAX_USER_INPUT_TEXT_CHARS} characters.")
    );
    let data = input_err
        .error
        .data
        .expect("expected structured error data");
    assert_eq!(data["input_error_code"], INPUT_TOO_LARGE_ERROR_CODE);
    assert_eq!(data["max_chars"], MAX_USER_INPUT_TEXT_CHARS);
    assert_eq!(data["actual_chars"], oversized_input.chars().count());

    Ok(())
}

#[tokio::test]
async fn thread_input_rejects_oversized_inter_agent_content() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence(vec![]).await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let oversized_content = "x".repeat(MAX_USER_INPUT_TEXT_CHARS + 1);
    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::InterAgent {
                author: "/self/owner".to_string(),
                recipient: "/self".to_string(),
                operation: "followup_task".to_string(),
                content: oversized_content.clone(),
            }],
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(input_req)),
    )
    .await??;

    assert_eq!(input_err.error.code, INVALID_PARAMS_ERROR_CODE);
    let data = input_err
        .error
        .data
        .expect("expected structured error data");
    assert_eq!(data["input_error_code"], INPUT_TOO_LARGE_ERROR_CODE);

    Ok(())
}

#[tokio::test]
async fn thread_input_rejects_empty_input() -> Result<()> {
    let tmp = TempDir::new()?;
    let codex_home = tmp.path().join("codex_home");
    std::fs::create_dir(&codex_home)?;

    let server = create_mock_responses_server_sequence(vec![]).await;
    write_mock_responses_config_toml_with_chatgpt_base_url(
        &codex_home,
        &server.uri(),
        &server.uri(),
    )?;

    let mut mcp = McpProcess::new_without_managed_config(&codex_home).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let ThreadStartResponse { thread, .. } = start_thread(&mut mcp).await?;

    let input_req = mcp
        .send_thread_input_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: Vec::new(),
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(input_req)),
    )
    .await??;
    assert_eq!(input_err.error.code, -32600);
    assert_eq!(input_err.error.message, "input must not be empty");

    Ok(())
}
