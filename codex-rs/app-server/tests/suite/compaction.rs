//! End-to-end compaction flow tests.
//!
//! Phases:
//! 1) Arrange: mock local Responses SSE compact flow + config.
//! 2) Act: start a thread and submit multiple turns to trigger auto-compaction.
//! 3) Assert: verify item/started + item/completed notifications for context compaction.

#![expect(clippy::expect_used)]

use anyhow::Result;
use app_server_protocol::AgentMessageDeltaNotification;
use app_server_protocol::ItemCompletedNotification;
use app_server_protocol::ItemStartedNotification;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadCompactStartParams;
use app_server_protocol::ThreadCompactStartResponse;
use app_server_protocol::ThreadContextUsageUpdatedNotification;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadResumeParams;
use app_server_protocol::ThreadResumeResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::ChatGptAuthFixture;
use app_test_support::McpProcess;
use app_test_support::to_response;
use app_test_support::write_chatgpt_auth;
use app_test_support::write_mock_responses_config_toml;
use config_service::types::AuthCredentialsStoreMode;
use core_test_support::responses;
use core_test_support::skip_if_no_network;
use pretty_assertions::assert_eq;
use std::collections::BTreeMap;
use tempfile::TempDir;
use tokio::time::timeout;

// macOS and Windows Bazel CI can spend tens of seconds starting app-server
// subprocesses or processing test RPCs under load.
#[cfg(any(target_os = "macos", windows))]
const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
#[cfg(not(any(target_os = "macos", windows)))]
const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const AUTO_COMPACT_LIMIT: i64 = 1_000;
const COMPACT_PROMPT: &str = "Summarize the conversation.";
const INVALID_REQUEST_ERROR_CODE: i64 = -32600;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_compaction_local_emits_started_and_completed_items() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = responses::start_mock_server().await;
    let sse1 = responses::sse(vec![
        responses::ev_assistant_message("m1", "FIRST_REPLY"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 70_000),
    ]);
    let sse2 = responses::sse(vec![
        responses::ev_assistant_message("m2", "SECOND_REPLY"),
        responses::ev_completed_with_tokens("r2", /*total_tokens*/ 330_000),
    ]);
    let sse3 = responses::sse(vec![
        responses::ev_assistant_message("m3", "LOCAL_SUMMARY"),
        responses::ev_completed_with_tokens("r3", /*total_tokens*/ 200),
    ]);
    let sse4 = responses::sse(vec![
        responses::ev_assistant_message("m4", "FINAL_REPLY"),
        responses::ev_completed_with_tokens("r4", /*total_tokens*/ 120),
    ]);
    responses::mount_sse_sequence(&server, vec![sse1, sse2, sse3, sse4]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    for message in ["first", "second", "third"] {
        send_turn_and_wait(&mut mcp, &thread_id, message).await?;
    }

    let started = wait_for_context_compaction_started(&mut mcp).await?;
    wait_for_compact_context_usage_updated(&mut mcp, &thread_id).await?;
    let completed = wait_for_context_compaction_completed(&mut mcp).await?;

    assert_context_compaction_lifecycle(started, completed, &thread_id, "LOCAL_SUMMARY")?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_compaction_with_chatgpt_auth_still_uses_local_compact() -> Result<()> {
    skip_if_no_network!(Ok(()));
    const CHATGPT_AUTO_COMPACT_LIMIT: i64 = 200_000;

    let server = responses::start_mock_server().await;
    let sse1 = responses::sse(vec![
        responses::ev_assistant_message("m1", "FIRST_REPLY"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 70_000),
    ]);
    let sse2 = responses::sse(vec![
        responses::ev_assistant_message("m2", "SECOND_REPLY"),
        responses::ev_completed_with_tokens("r2", /*total_tokens*/ 330_000),
    ]);
    let sse3 = responses::sse(vec![
        responses::ev_assistant_message("m3", "LOCAL_SUMMARY"),
        responses::ev_completed_with_tokens("r3", /*total_tokens*/ 200),
    ]);
    let sse4 = responses::sse(vec![
        responses::ev_assistant_message("m4", "FINAL_REPLY"),
        responses::ev_completed_with_tokens("r4", /*total_tokens*/ 120),
    ]);
    let responses_log = responses::mount_sse_sequence(&server, vec![sse1, sse2, sse3, sse4]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        CHATGPT_AUTO_COMPACT_LIMIT,
        Some(true),
        "mock_provider",
        COMPACT_PROMPT,
    )?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("access-chatgpt").plan_type("pro"),
        AuthCredentialsStoreMode::File,
    )?;

    let mut mcp = McpProcess::new_with_env(codex_home.path(), &[("OPENAI_API_KEY", None)]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    for message in ["first", "second", "third"] {
        send_turn_and_wait(&mut mcp, &thread_id, message).await?;
    }

    let started = wait_for_context_compaction_started(&mut mcp).await?;
    let completed = wait_for_context_compaction_completed(&mut mcp).await?;

    assert_context_compaction_lifecycle(started, completed, &thread_id, "LOCAL_SUMMARY")?;

    let response_requests = responses_log.requests();
    assert_eq!(response_requests.len(), 4);
    assert!(
        response_requests[2]
            .body_json()
            .to_string()
            .contains(COMPACT_PROMPT)
    );
    assert!(
        response_requests[3]
            .body_json()
            .to_string()
            .contains("LOCAL_SUMMARY")
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mid_turn_auto_compaction_reinjects_project_agent_role_into_followup_request() -> Result<()>
{
    skip_if_no_network!(Ok(()));
    const ROLE_BODY: &str = "ROLE_MID_TURN_COMPACT_AGENT_MD_UNIQUE_INSTRUCTION";

    let server = responses::start_mock_server().await;
    let first_body = responses::sse(vec![
        responses::ev_assistant_message("m1", "NEEDS_FOLLOWUP"),
        response_completed_with_tokens_and_end_turn("r1", 330_000, false),
    ]);
    let compact_body = responses::sse(vec![
        responses::ev_assistant_message("m2", "MID_TURN_SUMMARY"),
        responses::ev_completed_with_tokens("r2", /*total_tokens*/ 200),
    ]);
    let final_body = responses::sse(vec![
        responses::ev_assistant_message("m3", "MID_TURN_FINAL"),
        responses::ev_completed_with_tokens("r3", /*total_tokens*/ 120),
    ]);
    let responses_log =
        responses::mount_sse_sequence(&server, vec![first_body, compact_body, final_body]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    let agents_dir = project_config_dir.join("agents");
    std::fs::create_dir_all(&agents_dir)?;
    std::fs::write(
        agents_dir.join("mid-turn-compact-role.agent.md"),
        format!(
            r#"---
name: mid-turn-compact-role
description: Mid-turn compact role fixture.
---

{ROLE_BODY}
"#
        ),
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id =
        start_thread_with_cwd_and_agent_type(&mut mcp, workspace.path(), "mid-turn-compact-role")
            .await?;
    send_turn_and_wait(&mut mcp, &thread_id, "trigger mid-turn compact").await?;
    let completed = wait_for_context_compaction_completed(&mut mcp).await?;
    let ThreadItem::ContextCompaction { .. } = completed.item else {
        unreachable!("completed item should be context compaction");
    };

    let response_requests = responses_log.requests();
    assert_eq!(response_requests.len(), 3);
    let followup_request = response_requests
        .last()
        .expect("expected follow-up model request after mid-turn compact");
    assert!(
        followup_request.body_contains_text(ROLE_BODY),
        "mid-turn follow-up request should include agent role body, got {:?}",
        followup_request.body_json()
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_compact_start_triggers_compaction_and_returns_empty_response() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = responses::start_mock_server().await;
    let sse = responses::sse(vec![
        serde_json::json!({
            "type": "response.output_item.added",
            "item": {
                "type": "message",
                "role": "assistant",
                "id": "commentary",
                "phase": "commentary",
                "content": [{"type": "output_text", "text": ""}]
            }
        }),
        responses::ev_output_text_delta("IGNORED_COMMENTARY"),
        serde_json::json!({
            "type": "response.output_item.done",
            "item": {
                "type": "message",
                "role": "assistant",
                "id": "commentary",
                "phase": "commentary",
                "content": [{"type": "output_text", "text": "IGNORED_COMMENTARY"}]
            }
        }),
        responses::ev_message_item_added("m1", ""),
        responses::ev_output_text_delta("MANUAL_COMPACT_"),
        responses::ev_output_text_delta("SUMMARY"),
        responses::ev_assistant_message("m1", "MANUAL_COMPACT_SUMMARY"),
        responses::ev_message_item_added("extra", ""),
        responses::ev_output_text_delta("IGNORED_EXTRA"),
        responses::ev_assistant_message("extra", "IGNORED_EXTRA"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 200),
    ]);
    responses::mount_sse_sequence(&server, vec![sse]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread(&mut mcp).await?;
    let compact_id = mcp
        .send_thread_compact_start_request(ThreadCompactStartParams {
            thread_id: thread_id.clone(),
        })
        .await?;
    let compact_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(compact_id)),
    )
    .await??;
    let _compact: ThreadCompactStartResponse =
        to_response::<ThreadCompactStartResponse>(compact_resp)?;

    let mut started = None;
    let mut expected_summary_id = None;
    let mut summary_lifecycle = Vec::new();
    let completed = loop {
        let message = timeout(DEFAULT_READ_TIMEOUT, mcp.read_next_message()).await??;
        let JSONRPCMessage::Notification(notification) = message else {
            continue;
        };
        match notification.method.as_str() {
            "item/started" => {
                let item: ItemStartedNotification = serde_json::from_value(
                    notification.params.clone().expect("item/started params"),
                )?;
                match &item.item {
                    ThreadItem::ContextCompaction {
                        id,
                        summary: None,
                        created_at_ms: None,
                    } => {
                        anyhow::ensure!(started.is_none(), "compact marker started more than once");
                        expected_summary_id = Some(format!("{id}:summary"));
                        summary_lifecycle.push("marker_started".to_string());
                        started = Some(item.clone());
                    }
                    ThreadItem::AgentMessage { id, text, .. } => {
                        anyhow::ensure!(
                            expected_summary_id.as_deref() == Some(id.as_str()),
                            "unexpected agent message started during compact: {id}"
                        );
                        assert_eq!(text, "");
                        summary_lifecycle.push("summary_started".to_string());
                    }
                    _ => {}
                }
            }
            "item/agentMessage/delta" => {
                let delta: AgentMessageDeltaNotification = serde_json::from_value(
                    notification
                        .params
                        .clone()
                        .expect("item/agentMessage/delta params"),
                )?;
                anyhow::ensure!(
                    expected_summary_id.as_deref() == Some(delta.item_id.as_str()),
                    "unexpected agent message delta during compact: {}",
                    delta.item_id
                );
                summary_lifecycle.push(format!("delta:{}", delta.delta));
            }
            "item/completed" => {
                let item: ItemCompletedNotification = serde_json::from_value(
                    notification.params.clone().expect("item/completed params"),
                )?;
                match &item.item {
                    ThreadItem::AgentMessage { id, text, .. } => {
                        anyhow::ensure!(
                            expected_summary_id.as_deref() == Some(id.as_str()),
                            "unexpected agent message completed during compact: {id}"
                        );
                        assert_eq!(text, "MANUAL_COMPACT_SUMMARY");
                        summary_lifecycle.push("summary_completed".to_string());
                    }
                    ThreadItem::ContextCompaction { .. } => {
                        summary_lifecycle.push("marker_completed".to_string());
                        break item.clone();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    };
    assert_eq!(
        summary_lifecycle,
        [
            "marker_started",
            "summary_started",
            "delta:MANUAL_COMPACT_",
            "delta:SUMMARY",
            "summary_completed",
            "marker_completed",
        ]
    );
    let started = started.expect("compact marker should start");
    let expected_summary_id = expected_summary_id.expect("compact summary id should be known");

    assert_context_compaction_lifecycle(
        started,
        completed.clone(),
        &thread_id,
        "MANUAL_COMPACT_SUMMARY",
    )?;
    wait_for_turn_completed(&mut mcp, &completed.turn_id).await?;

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
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;
    let summaries = thread
        .turns
        .iter()
        .flat_map(|turn| &turn.items)
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { id, text, .. } if id == &expected_summary_id => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(summaries, ["MANUAL_COMPACT_SUMMARY"]);
    assert_eq!(
        thread
            .turns
            .iter()
            .flat_map(|turn| &turn.items)
            .filter(|item| matches!(
                item,
                ThreadItem::AgentMessage { text, .. } if text == "MANUAL_COMPACT_SUMMARY"
            ))
            .count(),
        1,
        "manual compact summary must not also appear as a synthetic agent message"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("recorded requests")
            .iter()
            .filter(|request| request.url.path().ends_with("/responses"))
            .count(),
        1,
        "one compact submission must produce one model request"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_compact_start_preserves_project_agent_path() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = responses::start_mock_server().await;
    let sse = responses::sse(vec![
        responses::ev_assistant_message("m1", "PROJECT_COMPACT_SUMMARY"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 200),
    ]);
    responses::mount_sse_sequence(&server, vec![sse]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let (thread_id, agent_path) = start_project_thread(&mut mcp, "/my_project").await?;
    compact_thread_and_wait(&mut mcp, &thread_id, "PROJECT_COMPACT_SUMMARY").await?;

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
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(thread.agent_path.as_deref(), Some(agent_path.as_str()));

    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread_id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse { thread, .. } = to_response::<ThreadResumeResponse>(resume_resp)?;
    assert_eq!(thread.agent_path.as_deref(), Some(agent_path.as_str()));

    let list_id = mcp
        .send_thread_list_request(thread_list_params(Some(10)))
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let ThreadListResponse { data, .. } = to_response::<ThreadListResponse>(list_resp)?;
    let listed_thread = data
        .iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include compacted project thread");
    assert_eq!(
        listed_thread.agent_path.as_deref(),
        Some(agent_path.as_str())
    );
    drop(mcp);

    let mut reloaded_mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, reloaded_mcp.initialize()).await??;

    let read_id = reloaded_mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        reloaded_mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(thread.agent_path.as_deref(), Some(agent_path.as_str()));

    let list_id = reloaded_mcp
        .send_thread_list_request(thread_list_params(Some(10)))
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        reloaded_mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let ThreadListResponse { data, .. } = to_response::<ThreadListResponse>(list_resp)?;
    let listed_thread = data
        .iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include reloaded compacted project thread");
    assert_eq!(
        listed_thread.agent_path.as_deref(),
        Some(agent_path.as_str())
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_compact_start_preserves_project_agent_role_in_compact_request() -> Result<()> {
    skip_if_no_network!(Ok(()));
    const ROLE_BODY: &str = "ROLE_MANUAL_COMPACT_AGENT_MD_UNIQUE_INSTRUCTION";

    let server = responses::start_mock_server().await;
    let sse = responses::sse(vec![
        responses::ev_assistant_message("m1", "ROLE_COMPACT_SUMMARY"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 200),
    ]);
    let responses_log = responses::mount_sse_sequence(&server, vec![sse]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let workspace = TempDir::new()?;
    let agents_dir = workspace.path().join(".morpheus").join("agents");
    std::fs::create_dir_all(&agents_dir)?;
    std::fs::write(
        agents_dir.join("manual-compact-role.agent.md"),
        format!(
            r#"---
name: manual-compact-role
description: Manual compact role fixture.
---

{ROLE_BODY}
"#
        ),
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id =
        start_thread_with_cwd_and_agent_type(&mut mcp, workspace.path(), "manual-compact-role")
            .await?;
    let completed =
        compact_thread_and_wait_for_completed(&mut mcp, &thread_id, "ROLE_COMPACT_SUMMARY").await?;
    let ThreadItem::ContextCompaction { .. } = completed.item else {
        unreachable!("completed item should be context compaction");
    };

    let response_requests = responses_log.requests();
    let compact_request = response_requests
        .last()
        .expect("expected compact model request after manual compaction");
    assert!(
        compact_request.body_contains_text(ROLE_BODY),
        "compact request should include agent role body, got {:?}",
        compact_request.body_json()
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_compaction_reinjects_project_role_and_instructions_into_next_turn() -> Result<()> {
    skip_if_no_network!(Ok(()));
    const ROLE_BODY: &str = "ROLE_MANUAL_COMPACT_NEXT_TURN_AGENT_MD_UNIQUE_INSTRUCTION";
    const USER_PREFS: &str = "USER_PREFS_AFTER_MANUAL_COMPACT_NEXT_TURN_SENTINEL";
    const PROJECT_UNDERSTANDING: &str =
        "PROJECT_UNDERSTANDING_AFTER_MANUAL_COMPACT_NEXT_TURN_SENTINEL";

    let server = responses::start_mock_server().await;
    let compact_sse = responses::sse(vec![
        responses::ev_assistant_message("m1", "ROLE_NEXT_TURN_COMPACT_SUMMARY"),
        responses::ev_completed_with_tokens("r1", /*total_tokens*/ 200),
    ]);
    let next_turn_sse = responses::sse(vec![
        responses::ev_assistant_message("m2", "ROLE_NEXT_TURN_FINAL"),
        responses::ev_completed_with_tokens("r2", /*total_tokens*/ 120),
    ]);
    let responses_log =
        responses::mount_sse_sequence(&server, vec![compact_sse, next_turn_sse]).await;

    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    let agents_dir = project_config_dir.join("agents");
    std::fs::create_dir_all(&agents_dir)?;
    std::fs::write(
        agents_dir.join("manual-compact-next-turn-role.agent.md"),
        format!(
            r#"---
name: manual-compact-next-turn-role
description: Manual compact next-turn role fixture.
---

{ROLE_BODY}
"#
        ),
    )?;
    let instruction_dir = workspace.path().join("instructions");
    std::fs::create_dir_all(&instruction_dir)?;
    std::fs::write(
        instruction_dir.join("user-preferences.md"),
        format!("# User Preferences\n{USER_PREFS}"),
    )?;
    std::fs::write(
        instruction_dir.join("project-understanding.md"),
        format!("# Project Understanding\n{PROJECT_UNDERSTANDING}"),
    )?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
instruction_files = [
  "instructions/user-preferences.md",
  "instructions/project-understanding.md",
]
"#,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread_id = start_thread_with_cwd_and_agent_type(
        &mut mcp,
        workspace.path(),
        "manual-compact-next-turn-role",
    )
    .await?;
    compact_thread_and_wait(&mut mcp, &thread_id, "ROLE_NEXT_TURN_COMPACT_SUMMARY").await?;
    send_turn_start(&mut mcp, &thread_id, "after manual compact").await?;
    wait_for_response_request_count(&responses_log, 2).await?;

    let response_requests = responses_log.requests();
    assert_eq!(response_requests.len(), 2);
    let next_turn_request = response_requests
        .last()
        .expect("expected next normal model request after manual compaction");
    assert!(
        next_turn_request.body_contains_text(ROLE_BODY),
        "next user turn request after manual compact should include agent role body, got {:?}",
        next_turn_request.body_json()
    );
    assert!(
        next_turn_request.body_contains_text(USER_PREFS),
        "next user turn request after manual compact should include user preferences, got {:?}",
        next_turn_request.body_json()
    );
    assert!(
        next_turn_request.body_contains_text(PROJECT_UNDERSTANDING),
        "next user turn request after manual compact should include project understanding, got {:?}",
        next_turn_request.body_json()
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_compact_start_rejects_invalid_thread_id() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = responses::start_mock_server().await;
    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_compact_start_request(ThreadCompactStartParams {
            thread_id: "not-a-thread-id".to_string(),
        })
        .await?;
    let error: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
    )
    .await??;

    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(error.error.message.contains("invalid thread id"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_compact_start_rejects_unknown_and_cold_thread_ids() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = responses::start_mock_server().await;
    let codex_home = TempDir::new()?;
    write_mock_responses_config_toml(
        codex_home.path(),
        &server.uri(),
        &BTreeMap::default(),
        AUTO_COMPACT_LIMIT,
        /*requires_openai_auth*/ None,
        "mock_provider",
        COMPACT_PROMPT,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let cold_thread_id = start_thread(&mut mcp).await?;
    drop(mcp);
    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    for thread_id in [
        "67e55044-10b1-426f-9247-bb680e5fe0c8".to_string(),
        cold_thread_id,
    ] {
        let request_id = mcp
            .send_thread_compact_start_request(ThreadCompactStartParams {
                thread_id: thread_id.clone(),
            })
            .await?;
        let error: JSONRPCError = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
        )
        .await??;

        assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
        assert_eq!(
            error.error.message,
            format!("thread not found: {thread_id}")
        );
        assert_eq!(error.error.data, None);
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("recorded requests")
            .iter()
            .all(|request| !request.url.path().ends_with("/responses")),
        "rejected compact operations must not reach the model"
    );

    Ok(())
}

async fn start_project_thread(mcp: &mut McpProcess, agent_path: &str) -> Result<(String, String)> {
    let thread_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            task_name: Some(agent_path.to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;
    assert_eq!(thread.agent_path.as_deref(), Some(agent_path));
    Ok((thread.id, agent_path.to_string()))
}

async fn start_thread_with_cwd_and_agent_type(
    mcp: &mut McpProcess,
    cwd: &std::path::Path,
    agent_type: &str,
) -> Result<String> {
    let thread_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            cwd: Some(cwd.display().to_string()),
            environments: Some(Vec::new()),
            agent_type: Some(agent_type.to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;
    Ok(thread.id)
}

fn thread_list_params(limit: Option<u32>) -> ThreadListParams {
    ThreadListParams {
        include_restart_recovery: None,
        cursor: None,
        limit,
        sort_key: None,
        sort_direction: None,
        model_providers: None,
        source_kinds: None,
        archived: None,
        cwd: None,
        use_state_db_only: false,
        search_term: None,
    }
}

async fn start_thread(mcp: &mut McpProcess) -> Result<String> {
    let thread_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;
    Ok(thread.id)
}

fn response_completed_with_tokens_and_end_turn(
    id: &str,
    total_tokens: i64,
    end_turn: bool,
) -> serde_json::Value {
    serde_json::json!({
        "type": "response.completed",
        "response": {
            "id": id,
            "end_turn": end_turn,
            "usage": {
                "input_tokens": total_tokens,
                "input_tokens_details": null,
                "output_tokens": 0,
                "output_tokens_details": null,
                "total_tokens": total_tokens
            }
        }
    })
}

async fn compact_thread_and_wait(
    mcp: &mut McpProcess,
    thread_id: &str,
    expected_final_output: &str,
) -> Result<()> {
    compact_thread_and_wait_for_completed(mcp, thread_id, expected_final_output)
        .await
        .map(|_| ())
}

async fn compact_thread_and_wait_for_completed(
    mcp: &mut McpProcess,
    thread_id: &str,
    expected_final_output: &str,
) -> Result<ItemCompletedNotification> {
    let compact_id = mcp
        .send_thread_compact_start_request(ThreadCompactStartParams {
            thread_id: thread_id.to_string(),
        })
        .await?;
    let compact_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(compact_id)),
    )
    .await??;
    let _compact: ThreadCompactStartResponse =
        to_response::<ThreadCompactStartResponse>(compact_resp)?;

    let started = wait_for_context_compaction_started(mcp).await?;
    let completed = wait_for_context_compaction_completed(mcp).await?;
    assert_context_compaction_lifecycle(
        started,
        completed.clone(),
        thread_id,
        expected_final_output,
    )?;
    wait_for_turn_completed(mcp, &completed.turn_id).await?;
    Ok(completed)
}

async fn send_turn_and_wait(mcp: &mut McpProcess, thread_id: &str, text: &str) -> Result<String> {
    let turn_id = send_turn_start(mcp, thread_id, text).await?;
    wait_for_turn_completed(mcp, &turn_id).await?;
    Ok(turn_id)
}

async fn send_turn_start(mcp: &mut McpProcess, thread_id: &str, text: &str) -> Result<String> {
    let turn_request_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.to_string(),
            input: vec![V2UserInput::Text {
                text: text.to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_request_id)),
    )
    .await??;
    let TurnStartResponse { turn } = to_response::<TurnStartResponse>(turn_resp)?;
    Ok(turn.id)
}

async fn wait_for_response_request_count(
    responses_log: &responses::ResponseMock,
    expected_count: usize,
) -> Result<()> {
    timeout(DEFAULT_READ_TIMEOUT, async {
        loop {
            let actual_count = responses_log.requests().len();
            if actual_count == expected_count {
                return Ok(());
            }
            if actual_count > expected_count {
                anyhow::bail!("expected {expected_count} Responses requests, got {actual_count}");
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await??;
    Ok(())
}

async fn wait_for_turn_completed(mcp: &mut McpProcess, turn_id: &str) -> Result<()> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("turn/completed"),
        )
        .await??;
        let completed: TurnCompletedNotification =
            serde_json::from_value(notification.params.expect("turn/completed params"))?;
        if completed.turn.id == turn_id {
            return Ok(());
        }
    }
}

async fn wait_for_compact_context_usage_updated(
    mcp: &mut McpProcess,
    thread_id: &str,
) -> Result<()> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("thread/contextUsage/updated"),
        )
        .await??;
        let updated: ThreadContextUsageUpdatedNotification = serde_json::from_value(
            notification
                .params
                .expect("thread/contextUsage/updated params"),
        )?;
        if updated.thread_id == thread_id && updated.context_usage.categories.compact > 0 {
            return Ok(());
        }
    }
}

fn assert_context_compaction_lifecycle(
    started: ItemStartedNotification,
    completed: ItemCompletedNotification,
    thread_id: &str,
    expected_final_output: &str,
) -> Result<()> {
    let ThreadItem::ContextCompaction {
        id: started_id,
        summary: started_summary,
        created_at_ms: None,
    } = started.item
    else {
        unreachable!("started item should be context compaction");
    };
    let ThreadItem::ContextCompaction {
        id: completed_id,
        summary: completed_summary,
        created_at_ms: None,
    } = completed.item
    else {
        unreachable!("completed item should be context compaction");
    };

    assert_eq!(started.thread_id, thread_id);
    assert_eq!(completed.thread_id, thread_id);
    assert_eq!(started_id, completed_id);
    assert_eq!(started_summary, None);
    assert_eq!(completed_summary.as_deref(), Some(expected_final_output));

    Ok(())
}

async fn wait_for_context_compaction_started(
    mcp: &mut McpProcess,
) -> Result<ItemStartedNotification> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/started"),
        )
        .await??;
        let started: ItemStartedNotification =
            serde_json::from_value(notification.params.expect("item/started params"))?;
        if let ThreadItem::ContextCompaction { .. } = started.item {
            return Ok(started);
        }
    }
}

async fn wait_for_context_compaction_completed(
    mcp: &mut McpProcess,
) -> Result<ItemCompletedNotification> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/completed"),
        )
        .await??;
        let completed: ItemCompletedNotification =
            serde_json::from_value(notification.params.expect("item/completed params"))?;
        if let ThreadItem::ContextCompaction { .. } = completed.item {
            return Ok(completed);
        }
    }
}
