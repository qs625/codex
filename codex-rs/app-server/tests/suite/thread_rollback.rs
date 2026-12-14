use anyhow::Result;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadResumeParams;
use app_server_protocol::ThreadResumeResponse;
use app_server_protocol::ThreadRollbackParams;
use app_server_protocol::ThreadRollbackResponse;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::ThreadInputParams;
use app_server_protocol::ThreadInputResponse;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::McpProcess;
use app_test_support::create_final_assistant_message_sse_response;
use app_test_support::create_mock_responses_server_sequence;
use app_test_support::to_response;
use pretty_assertions::assert_eq;
use serde_json::Value;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[tokio::test]
async fn thread_rollback_drops_last_turns_and_persists_to_rollout() -> Result<()> {
    // Initialization supplies context; only the two user turns sample the model.
    let first_reply = "First answer";
    let second_reply = "Second answer";
    let responses = vec![
        create_final_assistant_message_sse_response(first_reply)?,
        create_final_assistant_message_sse_response(second_reply)?,
    ];
    let server = create_mock_responses_server_sequence(responses).await;

    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    // Start a thread.
    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("mock-model".to_string()),
            ..Default::default()
        })
        .await?;
    let start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_resp)?;

    // Two turns.
    let first_text = "First";
    let turn1_id = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: first_text.to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn1_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn1_id)),
    )
    .await??;
    let turn1 = to_response::<ThreadInputResponse>(turn1_resp)?.turn.expect("thread/input turn");
    let completed1 = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_matching_notification("first turn completed", |notification| {
            notification.method == "turn/completed"
                && notification.params.as_ref().is_some_and(|params| {
                    params["threadId"] == thread.id && params["turn"]["id"] == turn1.id
                })
        }),
    )
    .await??;
    let completed1: TurnCompletedNotification =
        serde_json::from_value(completed1.params.expect("turn/completed params"))?;
    assert_eq!(completed1.thread_id, thread.id);
    assert_eq!(completed1.turn.id, turn1.id);
    assert_eq!(completed1.turn.status, TurnStatus::Completed);

    let turn2_id = mcp
        .send_turn_start_request(ThreadInputParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "Second".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn2_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn2_id)),
    )
    .await??;
    let turn2 = to_response::<ThreadInputResponse>(turn2_resp)?.turn.expect("thread/input turn");
    assert_ne!(turn1.id, turn2.id);
    let completed2 = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_matching_notification("second turn completed", |notification| {
            notification.method == "turn/completed"
                && notification.params.as_ref().is_some_and(|params| {
                    params["threadId"] == thread.id && params["turn"]["id"] == turn2.id
                })
        }),
    )
    .await??;
    let completed2: TurnCompletedNotification =
        serde_json::from_value(completed2.params.expect("turn/completed params"))?;
    assert_eq!(completed2.thread_id, thread.id);
    assert_eq!(completed2.turn.id, turn2.id);
    assert_eq!(completed2.turn.status, TurnStatus::Completed);

    // Freeze the actual history before rollback, independently checking both inputs and replies.
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let before = to_response::<ThreadReadResponse>(read_resp)?.thread;
    assert_eq!(before.turns.len(), 2);
    for (actual, (expected_id, user_text, assistant_text)) in before.turns.iter().zip([
        (&turn1.id, first_text, first_reply),
        (&turn2.id, "Second", second_reply),
    ]) {
        assert_eq!(&actual.id, expected_id);
        assert_eq!(actual.status, TurnStatus::Completed);
        assert_eq!(actual.items.len(), 2);
        match actual.items.as_slice() {
            [ThreadItem::UserMessage { content, .. }, ThreadItem::AgentMessage { text, .. }] => {
                assert_eq!(
                    content,
                    &vec![V2UserInput::Text {
                        text: user_text.to_string(),
                        text_elements: Vec::new(),
                    }]
                );
                assert_eq!(text, assistant_text);
            }
            other => panic!("expected complete user/assistant turn, got {other:?}"),
        }
    }

    // Roll back the last turn.
    let rollback_id = mcp
        .send_thread_rollback_request(ThreadRollbackParams {
            thread_id: thread.id.clone(),
            num_turns: 1,
        })
        .await?;
    let rollback_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(rollback_id)),
    )
    .await??;
    let rollback_result = rollback_resp.result.clone();
    let ThreadRollbackResponse {
        thread: rolled_back_thread,
    } = to_response::<ThreadRollbackResponse>(rollback_resp)?;

    // Wire contract: thread title field is `name`, serialized as null when unset.
    let thread_json = rollback_result
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/rollback result.thread must be an object");
    assert_eq!(rolled_back_thread.name, None);
    assert_eq!(rolled_back_thread.session_id, thread.session_id);
    assert_eq!(
        thread_json.get("name"),
        Some(&Value::Null),
        "thread/rollback must serialize `name: null` when unset"
    );
    assert_eq!(
        thread_json.get("sessionId").and_then(Value::as_str),
        Some(thread.session_id.as_str())
    );

    assert_eq!(rolled_back_thread.turns.len(), before.turns.len() - 1);
    assert_eq!(rolled_back_thread.turns[0].id, turn1.id);
    assert_eq!(rolled_back_thread.turns[0].items, before.turns[0].items);
    assert_eq!(rolled_back_thread.turns[0].status, TurnStatus::Completed);
    assert!(
        rolled_back_thread.turns.iter().all(|turn| turn.id != turn2.id),
        "rollback must remove the second turn identity"
    );
    assert_eq!(
        rolled_back_thread.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );
    assert_eq!(
        rolled_back_thread
            .turns
            .last()
            .expect("expected user turn after rollback")
            .items
            .len(),
        2
    );
    match &rolled_back_thread
        .turns
        .last()
        .expect("expected user turn after rollback")
        .items[0]
    {
        ThreadItem::UserMessage { content, .. } => {
            assert_eq!(
                content,
                &vec![V2UserInput::Text {
                    text: first_text.to_string(),
                    text_elements: Vec::new(),
                }]
            );
        }
        other => panic!("expected user message item, got {other:?}"),
    }

    // Resume while loaded and compare the complete surviving turn.
    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let resumed = to_response::<ThreadResumeResponse>(resume_resp)?.thread;

    assert_eq!(resumed.id, thread.id);
    assert_eq!(resumed.session_id, thread.session_id);
    assert_eq!(resumed.name, None);
    assert_eq!(resumed.turns.len(), 1);
    assert_eq!(resumed.turns[0].id, turn1.id);
    assert_eq!(resumed.turns[0].items, before.turns[0].items);
    assert_eq!(resumed.turns[0].status, TurnStatus::Completed);
    assert_eq!(
        resumed.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );
    assert_eq!(
        resumed
            .turns
            .last()
            .expect("expected user turn after resume")
            .items
            .len(),
        2
    );
    match &resumed
        .turns
        .last()
        .expect("expected user turn after resume")
        .items[0]
    {
        ThreadItem::UserMessage { content, .. } => {
            assert_eq!(
                content,
                &vec![V2UserInput::Text {
                    text: first_text.to_string(),
                    text_elements: Vec::new(),
                }]
            );
        }
        other => panic!("expected user message item, got {other:?}"),
    }

    // Release the original writer before exercising persisted history in a fresh process.
    drop(mcp);
    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let cold = to_response::<ThreadResumeResponse>(resume_resp)?.thread;
    assert_eq!(cold.id, thread.id);
    assert_eq!(cold.session_id, thread.session_id);
    assert_eq!(cold.name, None);
    assert_eq!(cold.turns.len(), 1);
    assert_eq!(cold.turns[0].id, turn1.id);
    assert_eq!(cold.turns[0].items, before.turns[0].items);
    assert_eq!(cold.turns[0].status, TurnStatus::Completed);
    assert_eq!(
        cold.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );

    Ok(())
}

fn create_config_toml(codex_home: &std::path::Path, server_uri: &str) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "never"
sandbox_mode = "read-only"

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
