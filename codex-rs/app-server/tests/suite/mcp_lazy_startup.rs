//! End-to-end proof that reading a cold thread does not start MCP children.
//!
//! These tests drive the real `app-server` binary over stdio against the real
//! `test_stdio_server` MCP child, so the evidence is a spawned process, not a
//! mock. `test_stdio_server` writes its pid to `MCP_TEST_PID_FILE` on startup,
//! which gives an exact "did a child start" signal.
//!
//! These cover the process-level contract (read spawns nothing, a turn still
//! gets tools). They cannot prove *when* the prewarm is scheduled: a turn that
//! skipped the prewarm would still build tools inline and spawn the same child.
//! The routing-level guard for that lives in
//! `crate::message_processor_tracing_tests::turn_after_read_schedules_the_startup_prewarm`.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadInputParams;
use app_server_protocol::ThreadInputResponse;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_mock_responses_server_repeating_assistant;
use app_test_support::to_response;
use app_test_support::write_mock_responses_config_toml;
use std::collections::BTreeMap;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(20);
const MCP_SERVER_NAME: &str = "lazy_probe";
const MCP_TOOL_NAME: &str = "echo";
/// Model-visible namespace the app-server assigns to `MCP_SERVER_NAME`.
const MCP_TOOL_NAMESPACE: &str = "mcp__lazy_probe__";

/// Locate the sibling `test_stdio_server` binary.
///
/// `test_stdio_server` lives in `rmcp-client`, not in the package under
/// test, so `CARGO_BIN_EXE_*` is not exported for it. Fail loudly instead of
/// skipping: a silently-skipped test would let this contract regress unnoticed.
/// Build it first with `cargo build -p rmcp-client --bin test_stdio_server`.
fn test_stdio_server_bin() -> String {
    if let Ok(path) = core_test_support::stdio_server_bin() {
        return path;
    }
    // `stdio_server_bin` resolves through `CARGO_BIN_EXE_*` / assert_cmd, which
    // is not guaranteed for a binary owned by another package. Fall back to the
    // real target dir that `cargo_bin("app-server")` resolves.
    if let Ok(app_server) = utils_cargo_bin::cargo_bin("app-server")
        && let Some(dir) = app_server.parent()
    {
        for candidate in [
            dir.join("test_stdio_server"),
            dir.join("deps/test_stdio_server"),
        ] {
            if candidate.is_file() {
                return candidate.to_string_lossy().to_string();
            }
        }
    }
    panic!(
        "test_stdio_server is required by these tests but was not built; \
         run `cargo build -p rmcp-client --bin test_stdio_server` first"
    )
}

fn write_config_with_stdio_mcp(
    codex_home: &Path,
    provider_uri: &str,
    pid_file: &Path,
    bin: &str,
) -> std::io::Result<()> {
    write_mock_responses_config_toml(
        codex_home,
        provider_uri,
        &BTreeMap::new(),
        /*auto_compact_limit*/ 100_000,
        /*requires_openai_auth*/ None,
        "mock_provider",
        "compact",
    )?;
    let config_path = codex_home.join("config.toml");
    let mut config_toml = std::fs::read_to_string(&config_path)?;
    config_toml.push_str(&format!(
        r#"
[agents]
thread_idle_unload_sec = 1

[mcp_servers.{MCP_SERVER_NAME}]
command = "{}"
env = {{ MCP_TEST_PID_FILE = "{}" }}
"#,
        bin,
        pid_file.display()
    ));
    std::fs::write(config_path, config_toml)
}

/// Make the thread genuinely cold: wait until it leaves `thread/loaded/list`.
///
/// Unsubscribing only detaches a connection; the session stays loaded until
/// the idle-unload watcher runs. Asserting the unload actually happened keeps
/// these tests from passing on a still-warm thread.
async fn wait_for_thread_unloaded(mcp: &mut McpProcess, thread_id: &str) -> Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        let list_id = mcp
            .send_thread_loaded_list_request(app_server_protocol::ThreadLoadedListParams::default())
            .await?;
        let list_resp: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
        )
        .await??;
        let loaded: app_server_protocol::ThreadLoadedListResponse = to_response(list_resp)?;
        if !loaded.data.iter().any(|id| id == thread_id) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    anyhow::bail!("thread {thread_id} never became cold")
}

async fn start_thread(mcp: &mut McpProcess) -> Result<String> {
    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response(resp)?;
    Ok(thread.id)
}

/// `thread/input` must cold-load a persisted thread that was idle-unloaded,
/// instead of failing with a spurious "thread not found". This is the delivery
/// path behind inter-agent follow-ups and the composer, so an unloaded agent
/// thread has to stay reachable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_input_to_unloaded_thread_cold_loads_and_starts_a_turn() -> Result<()> {
    let bin = test_stdio_server_bin();
    let provider = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    let pid_file = codex_home.path().join("mcp-child.pid");
    write_config_with_stdio_mcp(codex_home.path(), &provider.uri(), &pid_file, &bin)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    // Detach and wait for the real idle unload so delivery has to restore the
    // thread from disk.
    mcp.send_thread_unsubscribe_request(app_server_protocol::ThreadUnsubscribeParams {
        thread_id: thread_id.clone(),
    })
    .await?;
    wait_for_thread_unloaded(&mut mcp, &thread_id).await?;

    let input_id = mcp
        .send_thread_input_request(app_server_protocol::ThreadInputParams {
            thread_id: thread_id.clone(),
            input: vec![V2UserInput::Text {
                text: "hello after unload".to_string(),
                text_elements: Vec::new(),
            }],
            queue_for_next_turn: false,
            ..Default::default()
        })
        .await?;
    let input_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(input_id)),
    )
    .await??;
    let _: app_server_protocol::ThreadInputResponse = to_response(input_resp)?;

    // Idle input starts a turn, so the thread must be live again and the turn
    // must run to completion.
    let _started: app_server_protocol::JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;
    let _completed: app_server_protocol::JSONRPCNotification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    Ok(())
}

/// Reading a thread that was closed (so it must be restored from disk) must
/// not spawn the MCP child.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_read_of_unloaded_thread_does_not_spawn_mcp_child() -> Result<()> {
    let bin = test_stdio_server_bin();
    let provider = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    let pid_file = codex_home.path().join("mcp-child.pid");
    write_config_with_stdio_mcp(codex_home.path(), &provider.uri(), &pid_file, &bin)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    // Detach, then wait for the real idle unload so the read has to restore the
    // thread from disk. Unsubscribing alone leaves it loaded and would make
    // this test pass without exercising the lazy path.
    mcp.send_thread_unsubscribe_request(app_server_protocol::ThreadUnsubscribeParams {
        thread_id: thread_id.clone(),
    })
    .await?;
    wait_for_thread_unloaded(&mut mcp, &thread_id).await?;
    // `thread/start` scheduled a prewarm that started the child, so the marker
    // exists. Unload shut that child down; clearing the marker now makes any
    // later marker a genuine new spawn caused by the read.
    let _ = std::fs::remove_file(&pid_file);
    assert!(
        !pid_file.exists(),
        "no MCP child should be running before the read"
    );

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let _: ThreadReadResponse = to_response(read_resp)?;

    // Give a would-be spawn a moment to land, then assert it never happened.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !pid_file.exists(),
        "thread/read must not start an MCP child; pid file: {pid_file:?}"
    );

    Ok(())
}

/// The same thread must still get a full tool catalog once a turn runs, which
/// proves lazy startup did not turn `list_all_tools` into an empty list.
///
/// The assertion is on the tools sent to the model provider: that is the real
/// product surface, and it is immune to the MCP child having been reused from
/// an earlier phase of the test.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turn_start_after_read_exposes_mcp_tools_to_the_model() -> Result<()> {
    let bin = test_stdio_server_bin();
    let provider = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    let pid_file = codex_home.path().join("mcp-child.pid");
    write_config_with_stdio_mcp(codex_home.path(), &provider.uri(), &pid_file, &bin)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    mcp.send_thread_unsubscribe_request(app_server_protocol::ThreadUnsubscribeParams {
        thread_id: thread_id.clone(),
    })
    .await?;
    wait_for_thread_unloaded(&mut mcp, &thread_id).await?;
    let _ = std::fs::remove_file(&pid_file);

    // Cold read: no child.
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let _: ThreadReadResponse = to_response(read_resp)?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !pid_file.exists(),
        "cold read must not start an MCP child before the turn"
    );

    // A real turn must start the child, i.e. the tool catalog is non-empty.
    let turn_id = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread_id.clone(),
            input: vec![V2UserInput::Text {
                text: format!("use {MCP_TOOL_NAME}"),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_id)),
    )
    .await??;
    let _: ThreadInputResponse = to_response(turn_resp)?;

    // Wait for the provider request the turn makes, then assert the MCP tool is
    // part of the catalog the model was given.
    let mut tool_names: Vec<String> = Vec::new();
    for _ in 0..80 {
        if let Some(requests) = provider.received_requests().await {
            for request in requests {
                let body: serde_json::Value = serde_json::from_slice(&request.body)
                    .unwrap_or(serde_json::Value::Null);
                let Some(tools) = body.get("tools").and_then(|tools| tools.as_array()) else {
                    continue;
                };
                for tool in tools {
                    if let Some(name) = tool.get("name").and_then(|name| name.as_str()) {
                        tool_names.push(name.to_string());
                    }
                }
            }
        }
        if tool_names.iter().any(|name| name.contains(MCP_TOOL_NAMESPACE)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        tool_names.iter().any(|name| name.contains(MCP_TOOL_NAMESPACE)),
        "the turn's tool catalog must include the MCP tool; got {tool_names:?}"
    );
    assert!(
        pid_file.exists(),
        "exposing the MCP tool requires a live child"
    );

    Ok(())
}
