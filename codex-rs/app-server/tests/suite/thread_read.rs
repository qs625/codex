use anyhow::Result;
use app_server::in_process;
use app_server::in_process::InProcessStartArgs;
use app_server_protocol::ClientInfo;
use app_server_protocol::ClientRequest;
use app_server_protocol::InitializeCapabilities;
use app_server_protocol::InitializeParams;
use app_server_protocol::ItemCompletedNotification;
use app_server_protocol::ItemStartedNotification;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::SandboxPolicy as ApiSandboxPolicy;
use app_server_protocol::SessionSource;
use app_server_protocol::SortDirection;
use app_server_protocol::ThreadCompactStartParams;
use app_server_protocol::ThreadForkParams;
use app_server_protocol::ThreadForkResponse;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleActiveFlag;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadLoadedListParams;
use app_server_protocol::ThreadLoadedListResponse;
use app_server_protocol::ThreadNameUpdatedNotification;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadResumeParams;
use app_server_protocol::ThreadResumeResponse;
use app_server_protocol::ThreadSetNameParams;
use app_server_protocol::ThreadSetNameResponse;
use app_server_protocol::ThreadSkill;
use app_server_protocol::ThreadSkillKind;
use app_server_protocol::ThreadSource;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadTurnsItemsListParams;
use app_server_protocol::ThreadTurnsListParams;
use app_server_protocol::ThreadTurnsListResponse;
use app_server_protocol::Turn;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::TurnItemsView;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput;
use protocol::user_input::ConversationAnnotationSelection;
use protocol::user_input::ConversationAnnotationSource;
use protocol::user_input::AppDomAnnotationDescriptor;
use app_test_support::McpProcess;
use app_test_support::create_fake_rollout_with_source;
use app_test_support::create_fake_rollout_with_text_elements;
use app_test_support::create_fake_rollout_with_token_usage;
use app_test_support::create_mock_responses_server_repeating_assistant;
use app_test_support::create_mock_responses_server_sequence_unchecked;
use app_test_support::rollout_path;
use app_test_support::test_absolute_path;
use app_test_support::to_response;
use app_test_support::write_mock_responses_config_toml;
use codex_arg0::Arg0DispatchPaths;
use codex_exec_server::EnvironmentManager;
use codex_feedback::CodexFeedback;
use config_service::CloudRequirementsLoader;
use config_service::LoaderOverrides;
use core_test_support::responses;
use core_test_support::streaming_sse::StreamingSseChunk;
use core_test_support::streaming_sse::start_streaming_sse_server;
use pretty_assertions::assert_eq;
use protocol::items::AgentMessageContent as CoreAgentMessageContent;
use protocol::items::AgentMessageItem as CoreAgentMessageItem;
use protocol::items::ContextCompactionItem as CoreContextCompactionItem;
use protocol::items::TurnItem as CoreTurnItem;
use protocol::models::BaseInstructions;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::AskForApproval;
use protocol::protocol::CompactedItem;
use protocol::protocol::ErrorEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::ExternalProviderSessionIdentity;
use protocol::protocol::ExternalReconnectDescriptor;
use protocol::protocol::ExternalReconnectTransport;
use protocol::protocol::ExternalRestorePlan;
use protocol::protocol::ExternalTerminalStatus;
use protocol::protocol::ExternalTerminalStatusEvent;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource as ProtocolSessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadContextUsage;
use protocol::protocol::ThreadContextUsageCategoryBreakdown;
use protocol::protocol::ThreadContextUsageLoadedSkills;
use protocol::protocol::ThreadContextUsageToolBreakdown;
use protocol::protocol::ThreadContextUsageToolBucket;
use protocol::protocol::ThreadContextUsageUpdatedEvent;
use protocol::protocol::ThreadMemoryMode;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::protocol::UserMessageEvent;
use protocol::subscriptions::PersistedSubscription;
use protocol::subscriptions::ScheduleSpec;
use protocol::user_input::ByteRange;
use protocol::user_input::TextElement;
use serde_json::Value;
use serde_json::json;
use state::StateRuntime;
use state::ThreadMetadataBuilder;
use std::collections::BTreeMap;
use std::future::Future;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use tempfile::TempDir;
use thread_service::config::ConfigBuilder;
use thread_store::AppendThreadItemsParams;
use thread_store::CreateThreadParams;
use thread_store::InMemoryThreadStore;
use thread_store::ThreadEventPersistenceMode;
use thread_store::ThreadMetadataPatch;
use thread_store::ThreadPersistenceMetadata;
use thread_store::ThreadStore;
use thread_store::UpdateThreadMetadataParams;
use tokio::time::Instant;
use tokio::time::sleep;
use tokio::time::timeout;
use uuid::Uuid;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);
const INVALID_REQUEST_ERROR_CODE: i64 = -32600;

fn write_fake_claude_cli(bin_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(bin_dir)?;
    let fake_claude = bin_dir.join("claude");
    std::fs::write(
        &fake_claude,
        "#!/bin/sh\n# Test double for hidden external root thread/read coverage.\nsleep 30\n",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&fake_claude)?.permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&fake_claude, permissions)?;
    }
    Ok(())
}

fn write_fake_claude_cli_with_assistant_output(bin_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(bin_dir)?;
    let fake_claude = bin_dir.join("claude");
    std::fs::write(
        &fake_claude,
        "#!/bin/sh\n# Test double for external root thread/read assistant coverage.\nif read _line; then\n  echo 'External assistant done'\nfi\n",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&fake_claude)?.permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&fake_claude, permissions)?;
    }
    Ok(())
}

fn prepend_path_env(path: &Path) -> Result<String> {
    let original_path = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(path.to_path_buf()).chain(std::env::split_paths(&original_path));
    Ok(std::env::join_paths(paths)?.to_string_lossy().into_owned())
}

async fn start_external_root_read_mcp(codex_home: &Path, fake_bin: &Path) -> Result<McpProcess> {
    let server = create_mock_responses_server_sequence_unchecked(Vec::new()).await;
    create_config_toml(codex_home, &server.uri())?;
    write_fake_claude_cli(fake_bin)?;
    let test_path = prepend_path_env(fake_bin)?;
    let mut mcp =
        McpProcess::new_with_env(codex_home, &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    Ok(mcp)
}

async fn start_external_root_read_mcp_with_assistant_output(
    codex_home: &Path,
    fake_bin: &Path,
) -> Result<McpProcess> {
    let server = create_mock_responses_server_sequence_unchecked(Vec::new()).await;
    create_config_toml(codex_home, &server.uri())?;
    write_fake_claude_cli_with_assistant_output(fake_bin)?;
    let test_path = prepend_path_env(fake_bin)?;
    let mut mcp =
        McpProcess::new_with_env(codex_home, &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    Ok(mcp)
}

async fn start_hidden_external_root_thread(mcp: &mut McpProcess, cwd: &Path) -> Result<String> {
    let thread_req = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("claude_cli".to_string()),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_req)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;

    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role, None);
    assert!(matches!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::Active { .. }
    ));
    Ok(thread.id)
}

async fn start_named_external_root_thread(
    mcp: &mut McpProcess,
    cwd: &Path,
    task_name: &str,
) -> Result<String> {
    let thread_req = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("claude_cli".to_string()),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            task_name: Some(task_name.to_string()),
            ..Default::default()
        })
        .await?;
    let thread_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(thread_req)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(thread_resp)?;

    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    let expected_agent_path = format!("/{task_name}");
    assert_eq!(
        thread.agent_path.as_deref(),
        Some(expected_agent_path.as_str())
    );
    assert_eq!(thread.agent_role.as_deref(), Some("claude_cli"));
    assert!(matches!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::Active { .. }
    ));
    Ok(thread.id)
}

async fn read_thread(
    mcp: &mut McpProcess,
    thread_id: &str,
    include_turns: bool,
) -> Result<app_server_protocol::Thread> {
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.to_string(),
            include_turns,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;
    Ok(thread)
}

async fn create_fake_rollout_with_persisted_thread_status(
    codex_home: &Path,
    filename_ts: &str,
    meta_rfc3339: &str,
    preview: &str,
    source: ProtocolSessionSource,
    status: ThreadLifecycleStatus,
) -> Result<String> {
    let thread_id = create_fake_rollout_with_source(
        codex_home,
        filename_ts,
        meta_rfc3339,
        preview,
        Some("mock_provider"),
        /*git_info*/ None,
        source.clone(),
    )?;
    let state_db =
        StateRuntime::init(codex_home.to_path_buf(), "mock_provider".to_string()).await?;
    let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;
    let rollout_path = rollout_path(codex_home, filename_ts, &thread_id);
    let mut builder = ThreadMetadataBuilder::new(
        thread_uuid,
        rollout_path,
        chrono::DateTime::parse_from_rfc3339(meta_rfc3339)?.with_timezone(&chrono::Utc),
        source,
    );
    builder.model_provider = Some("mock_provider".to_string());
    builder.cwd = PathBuf::from("/");
    let mut metadata = builder.build("mock_provider");
    metadata.thread_status = Some(status);
    state_db.upsert_thread(&metadata).await?;
    Ok(thread_id)
}

fn append_rollout_items(
    codex_home: &Path,
    filename_ts: &str,
    thread_id: &str,
    timestamp: &str,
    items: impl IntoIterator<Item = RolloutItem>,
) -> Result<()> {
    let thread_id = protocol::ThreadId::from_string(thread_id)?;
    let file_path = rollout_path(codex_home, filename_ts, &thread_id.to_string());
    let mut file = std::fs::OpenOptions::new().append(true).open(file_path)?;
    for item in items {
        let line = serde_json::to_string(&RolloutLine {
            timestamp: timestamp.to_string(),
            item,
        })?;
        writeln!(file, "{line}")?;
    }
    Ok(())
}

async fn list_threads(mcp: &mut McpProcess) -> Result<Vec<app_server_protocol::Thread>> {
    list_threads_with_state_db_only(mcp, false).await
}

async fn list_threads_with_state_db_only(
    mcp: &mut McpProcess,
    use_state_db_only: bool,
) -> Result<Vec<app_server_protocol::Thread>> {
    let list_id = mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: None,
            sort_key: None,
            sort_direction: None,
            model_providers: Some(Vec::new()),
            source_kinds: None,
            archived: None,
            cwd: None,
            use_state_db_only,
            search_term: None,
        })
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let ThreadListResponse { data, .. } = to_response::<ThreadListResponse>(list_resp)?;
    Ok(data)
}

async fn list_loaded_threads(mcp: &mut McpProcess) -> Result<Vec<String>> {
    let list_id = mcp
        .send_thread_loaded_list_request(ThreadLoadedListParams::default())
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let ThreadLoadedListResponse { data, .. } = to_response::<ThreadLoadedListResponse>(list_resp)?;
    Ok(data)
}

async fn try_read_thread(
    mcp: &mut McpProcess,
    thread_id: &str,
    include_turns: bool,
) -> Result<Option<app_server_protocol::Thread>> {
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.to_string(),
            include_turns,
        })
        .await?;
    let message = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_or_error_message(RequestId::Integer(read_id)),
    )
    .await??;
    match message {
        JSONRPCMessage::Response(response) => {
            let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(response)?;
            Ok(Some(thread))
        }
        JSONRPCMessage::Error(error)
            if error
                .error
                .message
                .contains("includeTurns is unavailable before first user message") =>
        {
            Ok(None)
        }
        JSONRPCMessage::Error(error) => anyhow::bail!("thread/read failed: {:?}", error.error),
        JSONRPCMessage::Notification(_) | JSONRPCMessage::Request(_) => {
            unreachable!("read_stream_until_response_or_error_message filters these variants")
        }
    }
}

fn assert_external_root_metadata(
    thread: &app_server_protocol::Thread,
    thread_id: &str,
    cwd: &Path,
) {
    assert_eq!(thread.id, thread_id);
    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role, None);
    let expected_cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| PathBuf::from(cwd));
    let actual_cwd =
        std::fs::canonicalize(thread.cwd.as_path()).unwrap_or_else(|_| thread.cwd.to_path_buf());
    assert_eq!(actual_cwd, expected_cwd);
    assert!(!thread.ephemeral);
    assert!(thread.path.as_ref().expect("thread path").is_absolute());
}

fn assert_named_external_root_metadata(
    thread: &app_server_protocol::Thread,
    thread_id: &str,
    cwd: &Path,
    task_name: &str,
) {
    assert_eq!(thread.id, thread_id);
    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    let expected_agent_path = format!("/{task_name}");
    assert_eq!(
        thread.agent_path.as_deref(),
        Some(expected_agent_path.as_str())
    );
    assert_eq!(thread.agent_role.as_deref(), Some("claude_cli"));
    let expected_cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| PathBuf::from(cwd));
    let actual_cwd =
        std::fs::canonicalize(thread.cwd.as_path()).unwrap_or_else(|_| thread.cwd.to_path_buf());
    assert_eq!(actual_cwd, expected_cwd);
    assert!(!thread.ephemeral);
    assert!(thread.path.as_ref().expect("thread path").is_absolute());
}

fn assert_single_user_message_turn(thread: &app_server_protocol::Thread, expected_text: &str) {
    assert_external_root_pre_input_init_context(thread, Some(expected_text));
    let turn = external_root_user_turn(thread).expect("expected one restored user turn");
    assert_eq!(turn.items_view, TurnItemsView::Full);
    let user_messages = turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::UserMessage { content, .. } => Some(content),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(user_messages.len(), 1, "expected one typed user message");
    assert_eq!(
        user_messages[0],
        &vec![UserInput::Text {
            text: expected_text.to_string(),
            text_elements: Vec::new(),
        }]
    );
}

fn assert_single_user_and_agent_message_turn(
    thread: &app_server_protocol::Thread,
    expected_user_text: &str,
    expected_agent_text: &str,
) {
    assert_external_root_pre_input_init_context(thread, Some(expected_user_text));
    let turn = external_root_user_turn(thread).expect("expected one restored user turn");
    assert_eq!(turn.items_view, TurnItemsView::Full);
    assert_eq!(turn.status, TurnStatus::Completed);
    let user_messages = turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::UserMessage { content, .. } => Some(content),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(user_messages.len(), 1, "expected one typed user message");
    assert_eq!(
        user_messages[0],
        &vec![UserInput::Text {
            text: expected_user_text.to_string(),
            text_elements: Vec::new(),
        }]
    );

    let agent_messages = turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { text, .. } => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(agent_messages.len(), 1, "expected one typed agent message");
    assert_eq!(agent_messages[0], expected_agent_text);
}

fn has_single_user_message_turn(thread: &app_server_protocol::Thread, expected_text: &str) -> bool {
    external_root_user_turn(thread).is_some_and(|turn| {
        turn.items.iter().any(|item| match item {
            ThreadItem::UserMessage { content, .. } => {
                content
                    == &vec![UserInput::Text {
                        text: expected_text.to_string(),
                        text_elements: Vec::new(),
                    }]
            }
            _ => false,
        })
    })
}

fn has_annotation_turn(thread: &app_server_protocol::Thread, expected: &UserInput) -> bool {
    external_root_user_turn(thread).is_some_and(|turn| {
        turn.items.iter().any(|item| match item {
            ThreadItem::UserMessage { content, .. } => content == &vec![expected.clone()],
            _ => false,
        })
    })
}

async fn wait_for_thread_annotation(
    mcp: &mut McpProcess,
    thread_id: &str,
    expected: &UserInput,
) -> Result<app_server_protocol::Thread> {
    let deadline = Instant::now() + DEFAULT_READ_TIMEOUT;
    loop {
        if let Some(thread) = try_read_thread(mcp, thread_id, /*include_turns*/ true).await?
            && has_annotation_turn(&thread, expected)
        {
            return Ok(thread);
        }
        if Instant::now() >= deadline {
            return read_thread(mcp, thread_id, /*include_turns*/ true).await;
        }
        sleep(std::time::Duration::from_millis(50)).await;
    }
}

async fn wait_for_user_message_item_completed(
    mcp: &mut McpProcess,
    thread_id: &str,
) -> Result<ItemCompletedNotification> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/completed"),
        )
        .await??;
        let completed: ItemCompletedNotification = serde_json::from_value(
            notification
                .params
                .ok_or_else(|| anyhow::anyhow!("item/completed params missing"))?,
        )?;
        if completed.thread_id == thread_id
            && matches!(completed.item, ThreadItem::UserMessage { .. })
        {
            return Ok(completed);
        }
    }
}

fn has_single_user_and_agent_message_turn(
    thread: &app_server_protocol::Thread,
    expected_user_text: &str,
    expected_agent_text: &str,
) -> bool {
    let Some(turn) = external_root_user_turn(thread) else {
        return false;
    };
    let has_user_message = turn.items.iter().any(|item| match item {
        ThreadItem::UserMessage { content, .. } => {
            content
                == &vec![UserInput::Text {
                    text: expected_user_text.to_string(),
                    text_elements: Vec::new(),
                }]
        }
        _ => false,
    });
    let has_agent_message = turn.items.iter().any(|item| match item {
        ThreadItem::AgentMessage { text, .. } => text == expected_agent_text,
        _ => false,
    });
    has_user_message && has_agent_message && turn.status == TurnStatus::Completed
}

fn assert_external_root_pre_input_init_context(
    thread: &app_server_protocol::Thread,
    forbidden_user_text: Option<&str>,
) {
    let init_turn = thread
        .turns
        .first()
        .expect("expected pre-input external init context turn");
    assert_eq!(init_turn.status, TurnStatus::Completed);
    let context_text = init_turn
        .items
        .iter()
        .find_map(|item| match item {
            ThreadItem::InjectedContext {
                title, sections, ..
            } if title == "Init Context" => Some(
                sections
                    .iter()
                    .map(|section| section.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        })
        .expect("expected pre-input Init Context item");
    assert!(context_text.contains("spawn_external_agent"));
    assert!(context_text.contains("Current external agent metadata"));
    if let Some(forbidden_user_text) = forbidden_user_text {
        assert!(!context_text.contains(forbidden_user_text));
    }
}

fn external_root_user_turn(thread: &app_server_protocol::Thread) -> Option<&Turn> {
    thread.turns.iter().find(|turn| {
        turn.items
            .iter()
            .any(|item| matches!(item, ThreadItem::UserMessage { .. }))
    })
}

async fn wait_for_thread_user_message(
    mcp: &mut McpProcess,
    thread_id: &str,
    expected_text: &str,
) -> Result<app_server_protocol::Thread> {
    let deadline = Instant::now() + DEFAULT_READ_TIMEOUT;
    let mut last_thread = None;
    loop {
        let thread = try_read_thread(mcp, thread_id, /*include_turns*/ true).await?;
        if let Some(thread) = thread {
            if has_single_user_message_turn(&thread, expected_text) {
                return Ok(thread);
            }
            last_thread = Some(thread);
        }
        if Instant::now() >= deadline {
            if let Some(thread) = last_thread {
                return Ok(thread);
            }
            let thread = read_thread(mcp, thread_id, /*include_turns*/ false).await?;
            return Ok(thread);
        }
        sleep(std::time::Duration::from_millis(50)).await;
    }
}

async fn wait_for_thread_user_and_agent_message(
    mcp: &mut McpProcess,
    thread_id: &str,
    expected_user_text: &str,
    expected_agent_text: &str,
) -> Result<app_server_protocol::Thread> {
    let deadline = Instant::now() + DEFAULT_READ_TIMEOUT;
    let mut last_thread = None;
    loop {
        let thread = try_read_thread(mcp, thread_id, /*include_turns*/ true).await?;
        if let Some(thread) = thread {
            if has_single_user_and_agent_message_turn(
                &thread,
                expected_user_text,
                expected_agent_text,
            ) {
                return Ok(thread);
            }
            last_thread = Some(thread);
        }
        if Instant::now() >= deadline {
            if let Some(thread) = last_thread {
                return Ok(thread);
            }
            let thread = read_thread(mcp, thread_id, /*include_turns*/ false).await?;
            return Ok(thread);
        }
        sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn thread_read_returns_summary_without_turns() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let preview = "Saved user message";
    let text_elements = [TextElement::new(
        ByteRange { start: 0, end: 5 },
        Some("<note>".into()),
    )];
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        "2025-01-05T12-00-00",
        "2025-01-05T12:00:00Z",
        preview,
        text_elements
            .iter()
            .map(|elem| serde_json::to_value(elem).expect("serialize text element"))
            .collect(),
        Some("mock_provider"),
        /*git_info*/ None,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: conversation_id.clone(),
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread,
        effective_init_context,
        ..
    } = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(effective_init_context, None);

    assert_eq!(thread.id, conversation_id);
    assert_eq!(thread.preview, preview);
    assert_eq!(thread.model_provider, "mock_provider");
    assert!(!thread.ephemeral, "stored rollouts should not be ephemeral");
    assert!(thread.path.as_ref().expect("thread path").is_absolute());
    assert_eq!(thread.cwd, test_absolute_path("/"));
    assert_eq!(thread.cli_version, "0.0.0");
    assert_eq!(thread.source, SessionSource::Cli);
    assert_eq!(thread.git_info, None);
    assert_eq!(thread.turns.len(), 0);
    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );

    Ok(())
}

/// A cold read must not resurrect a run config that later turns superseded.
///
/// The run config records an explicit `thread/runConfig/set`; subsequent turns
/// keep appending `turn_context`. Reconciling against the run config alone used
/// to rewrite the newer, correct model back to that stale value.
#[tokio::test]
async fn thread_read_keeps_newest_model_fact_over_superseded_run_config() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    // The run config names a different provider; it must exist so the read can
    // load config without failing on an unknown provider.
    let config_toml = codex_home.path().join("config.toml");
    let mut config = std::fs::read_to_string(&config_toml)?;
    config.push_str(&format!(
        r#"
model_options = [
  {{ model = "DeepSeek-V4.1-Flash", provider = "traex" }},
  {{ model = "deepseek-flash", provider = "deepseek" }},
]

[model_providers.deepseek]
name = "DeepSeek"
base_url = "{}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0

[model_providers.traex]
name = "TRAE"
base_url = "{}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
"#,
        server.uri(),
        server.uri()
    ));
    std::fs::write(&config_toml, config)?;

    let filename_ts = "2025-01-05T12-00-00";
    let meta_rfc3339 = "2025-01-05T12:00:00Z";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "Saved user message",
        Vec::new(),
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let stale_run_config = protocol::protocol::ThreadRunConfig {
        model: "deepseek-flash".to_string(),
        model_provider: "deepseek".to_string(),
        reasoning_effort: Some(ReasoningEffort::Low),
        service_tier: None,
    };
    let mut newer_turn_context = turn_context_item("DeepSeek-V4.1-Flash");
    newer_turn_context.effort = Some(ReasoningEffort::Low);
    append_rollout_items(
        codex_home.path(),
        filename_ts,
        &conversation_id,
        "2025-01-05T12:00:01Z",
        [
            RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
                protocol::protocol::ThreadRunConfigUpdatedEvent {
                    run_config: stale_run_config.clone(),
                },
            )),
            RolloutItem::TurnContext(newer_turn_context),
        ],
    )?;

    let thread_uuid = protocol::ThreadId::from_string(&conversation_id)?;
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let mut metadata = ThreadMetadataBuilder::new(
        thread_uuid,
        rollout_path(codex_home.path(), filename_ts, &conversation_id),
        chrono::DateTime::parse_from_rfc3339(meta_rfc3339)?.with_timezone(&chrono::Utc),
        ProtocolSessionSource::Cli,
    )
    .build("mock_provider");
    // The projection already reflects the newest turn, as `thread_metadata_sync`
    // would have written it while the thread was live.
    metadata.model = Some("DeepSeek-V4.1-Flash".to_string());
    // `turn_context` carries no provider, so this column keeps the last known
    // provider, exactly as the live metadata sync would leave it.
    metadata.model_provider = "deepseek".to_string();
    metadata.reasoning_effort = Some(ReasoningEffort::Low);
    metadata.run_config = Some(stale_run_config);
    metadata.cwd = PathBuf::from("/");
    state_db.upsert_thread(&metadata).await?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let thread = read_thread(&mut mcp, &conversation_id, /*include_turns*/ false).await?;
    assert_eq!(thread.model.as_deref(), Some("DeepSeek-V4.1-Flash"));

    let persisted = state_db
        .get_thread(thread_uuid)
        .await?
        .expect("thread metadata should remain durable");
    assert_eq!(
        persisted.model.as_deref(),
        Some("DeepSeek-V4.1-Flash"),
        "thread/read must not rewrite the model from a superseded run config"
    );
    // `turn_context` carries no provider, so the run config's provider stays.
    assert_eq!(persisted.model_provider, "deepseek");
    Ok(())
}

fn turn_context_item(model: &str) -> protocol::protocol::TurnContextItem {
    protocol::protocol::TurnContextItem {
        turn_id: None,
        trace_id: None,
        cwd: PathBuf::from("/"),
        current_date: None,
        timezone: None,
        approval_policy: AskForApproval::Never,
        sandbox_policy: SandboxPolicy::new_read_only_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: model.to_string(),
        personality: None,
        collaboration_mode: None,
        realtime_active: None,
        effort: None,
        summary: protocol::config_types::ReasoningSummary::Auto,
        user_instructions: None,
        developer_instructions: None,
        init_context_snapshot: None,
        final_output_json_schema: None,
        truncation_policy: None,
    }
}

#[tokio::test]
async fn thread_read_preserves_cold_persisted_active_status_over_completed_history() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let parent_thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000320")?;
    let thread_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-05-00",
        "2025-01-05T12:05:00Z",
        "running persisted thread",
        ProtocolSessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: Some(
                protocol::AgentPath::from_string("/root/retired_owner".to_string())
                    .map_err(anyhow::Error::msg)?,
            ),
            agent_nickname: Some("retired_owner".to_string()),
            agent_role: Some("removed_agent_type".to_string()),
        }),
        ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        },
    )
    .await?;
    append_rollout_items(
        codex_home.path(),
        "2025-01-05T12-05-00",
        &thread_id,
        "2025-01-05T12:05:01Z",
        [
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-active-completed".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-active-completed".to_string(),
                last_agent_message: Some("done".to_string()),
                completed_at: Some(2),
                duration_ms: None,
                time_to_first_token_ms: None,
            })),
        ],
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let summary = read_thread(&mut mcp, &thread_id, /*include_turns*/ false).await?;
    let active = ThreadLifecycleStatus::Active {
        active_flags: vec![ThreadLifecycleActiveFlag::Running],
    };
    assert_eq!(summary.lifecycle_status, active);

    let with_turns = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;
    assert_eq!(with_turns.lifecycle_status, active);

    Ok(())
}

#[tokio::test]
async fn cold_thread_read_preserves_durable_status_over_completed_history() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let parent_thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000321")?;
    let stale_system_error_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-07-00",
        "2025-01-05T12:07:00Z",
        "stale system error completed thread",
        ProtocolSessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: Some(
                protocol::AgentPath::from_string("/root/cold_system_error".to_string())
                    .map_err(anyhow::Error::msg)?,
            ),
            agent_nickname: Some("cold_system_error".to_string()),
            agent_role: Some("removed_agent_type".to_string()),
        }),
        ThreadLifecycleStatus::system_error(Some("stale failure".to_string())),
    )
    .await?;
    let stale_terminal_error_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-07-30",
        "2025-01-05T12:07:30Z",
        "stale terminal error completed thread",
        ProtocolSessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: Some(
                protocol::AgentPath::from_string("/root/cold_terminal_error".to_string())
                    .map_err(anyhow::Error::msg)?,
            ),
            agent_nickname: Some("cold_terminal_error".to_string()),
            agent_role: Some("removed_agent_type".to_string()),
        }),
        ThreadLifecycleStatus::errored(Some("old failure".to_string())),
    )
    .await?;
    for (filename_ts, thread_id, turn_id) in [
        (
            "2025-01-05T12-07-00",
            stale_system_error_id.as_str(),
            "turn-system-error-completed",
        ),
        (
            "2025-01-05T12-07-30",
            stale_terminal_error_id.as_str(),
            "turn-terminal-error-completed",
        ),
    ] {
        append_rollout_items(
            codex_home.path(),
            filename_ts,
            thread_id,
            "2025-01-05T12:08:00Z",
            [
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: turn_id.to_string(),
                    started_at: Some(1),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                    turn_id: turn_id.to_string(),
                    last_agent_message: Some("done".to_string()),
                    completed_at: Some(2),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                })),
            ],
        )?;
    }

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let system_error = ThreadLifecycleStatus::system_error(Some("stale failure".to_string()));
    let terminal_error = ThreadLifecycleStatus::errored(Some("old failure".to_string()));
    let loaded_threads = list_loaded_threads(&mut mcp).await?;
    assert!(
        [&stale_system_error_id, &stale_terminal_error_id]
            .into_iter()
            .all(|thread_id| !loaded_threads.contains(thread_id)),
        "durable-over-history assertions require cold threads, loaded: {loaded_threads:?}"
    );

    for (thread_id, expected) in [
        (&stale_system_error_id, &system_error),
        (&stale_terminal_error_id, &terminal_error),
    ] {
        let read = read_thread(&mut mcp, thread_id, /*include_turns*/ true).await?;
        assert_eq!(
            &read.lifecycle_status, expected,
            "cold thread/read must not replace durable lifecycle with older history"
        );
    }

    Ok(())
}

#[tokio::test]
async fn cold_failed_history_preserves_genuine_system_error() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let thread_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-08-00",
        "2025-01-05T12:08:00Z",
        "genuine system error thread",
        ProtocolSessionSource::Cli,
        ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
    )
    .await?;
    append_rollout_items(
        codex_home.path(),
        "2025-01-05T12-08-00",
        &thread_id,
        "2025-01-05T12:09:00Z",
        [
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-failed".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::Error(ErrorEvent {
                message: "runtime failed".to_string(),
                codex_error_info: None,
            })),
            RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-failed".to_string(),
                last_agent_message: Some("partial".to_string()),
                completed_at: Some(2),
                duration_ms: None,
                time_to_first_token_ms: None,
            })),
        ],
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;
    assert_eq!(
        read.lifecycle_status,
        ThreadLifecycleStatus::system_error(Some("runtime failed".to_string()))
    );

    Ok(())
}

#[tokio::test]
async fn cold_failed_history_replaces_stale_completed_metadata() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let thread_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-09-00",
        "2025-01-05T12:09:00Z",
        "stale completed failed thread",
        ProtocolSessionSource::Cli,
        ThreadLifecycleStatus::completed(Some("old completion".to_string())),
    )
    .await?;
    append_rollout_items(
        codex_home.path(),
        "2025-01-05T12-09-00",
        &thread_id,
        "2025-01-05T12:10:00Z",
        [
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-failed-after-completion".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::Error(ErrorEvent {
                message: "latest failure".to_string(),
                codex_error_info: None,
            })),
            RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-failed-after-completion".to_string(),
                last_agent_message: Some("partial".to_string()),
                completed_at: Some(2),
                duration_ms: None,
                time_to_first_token_ms: None,
            })),
        ],
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let listed_before_read = list_threads_with_state_db_only(&mut mcp, true)
        .await?
        .into_iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include failed thread");
    assert_eq!(
        listed_before_read.lifecycle_status,
        ThreadLifecycleStatus::completed(Some("old completion".to_string()))
    );

    let read = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;
    assert_eq!(
        read.lifecycle_status,
        ThreadLifecycleStatus::errored(Some("latest failure".to_string()))
    );

    let listed_after_read = list_threads_with_state_db_only(&mut mcp, true)
        .await?
        .into_iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include repaired failed thread");
    assert_eq!(
        listed_after_read.lifecycle_status,
        ThreadLifecycleStatus::errored(Some("latest failure".to_string()))
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_preserves_cold_persisted_subagent_completed_status() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let parent_thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000321")?;
    let thread_id = create_fake_rollout_with_persisted_thread_status(
        codex_home.path(),
        "2025-01-05T12-10-00",
        "2025-01-05T12:10:00Z",
        "completed persisted subagent",
        ProtocolSessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: None,
            agent_nickname: Some("reviewer".to_string()),
            agent_role: Some("code-review".to_string()),
        }),
        ThreadLifecycleStatus::completed(Some("done".to_string())),
    )
    .await?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread = read_thread(&mut mcp, &thread_id, /*include_turns*/ false).await?;
    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string()))
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_cold_replay_preserves_compact_identity_and_typed_summary() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let filename_ts = "2025-01-05T12-15-00";
    let meta_rfc3339 = "2025-01-05T12:15:00Z";
    let thread_id = create_fake_rollout_with_source(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "cold compact replay",
        Some("mock_provider"),
        /*git_info*/ None,
        ProtocolSessionSource::Cli,
    )?;
    append_cold_compaction_items(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        &thread_id,
        "turn-compact",
        "live-compact-id",
        "durable compact summary",
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;
    let compact_items = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, summary } => {
                Some((id.as_str(), summary.as_deref()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(compact_items, vec![("live-compact-id", None)]);
    let display_item_ids = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
        .collect::<Vec<_>>();
    let marker_index = display_item_ids
        .iter()
        .position(|id| *id == "live-compact-id")
        .expect("cold replay compact marker");
    assert_eq!(
        display_item_ids.get(marker_index + 1).copied(),
        Some("live-compact-id:summary"),
        "cold replay should keep the typed summary immediately after its marker"
    );
    assert_eq!(
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(|item| matches!(
                item,
                ThreadItem::AgentMessage { id, text, .. }
                    if id == "live-compact-id:summary"
                        && text == "durable compact summary"
            ))
            .count(),
        1
    );
    assert_eq!(
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(|item| matches!(
                item,
                ThreadItem::AgentMessage { text, .. } if text == "durable compact summary"
            ))
            .count(),
        1,
        "cold replay must consume the historical legacy alias instead of creating a synthetic duplicate"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_hidden_external_root_preserves_metadata_before_turns() -> Result<()> {
    let codex_home = TempDir::new()?;
    let fake_bin = TempDir::new()?;
    let mut mcp = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let thread_id = start_hidden_external_root_thread(&mut mcp, codex_home.path()).await?;

    let summary = read_thread(&mut mcp, &thread_id, /*include_turns*/ false).await?;
    assert_external_root_metadata(&summary, &thread_id, codex_home.path());
    assert_eq!(summary.turns, Vec::new());
    assert_ne!(summary.lifecycle_status, ThreadLifecycleStatus::NotLoaded);

    let with_turns = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;
    assert_external_root_metadata(&with_turns, &thread_id, codex_home.path());
    assert_external_root_pre_input_init_context(&with_turns, None);
    assert_ne!(
        with_turns.lifecycle_status,
        ThreadLifecycleStatus::NotLoaded
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_hidden_external_root_restores_text_turn_after_restart() -> Result<()> {
    let codex_home = TempDir::new()?;
    let fake_bin = TempDir::new()?;
    let mut mcp = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let thread_id = start_hidden_external_root_thread(&mut mcp, codex_home.path()).await?;
    let input_text = "Hello persisted external root";

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![UserInput::Text {
                text: input_text.to_string(),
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
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_resp)?;

    let live_read = wait_for_thread_user_message(&mut mcp, &thread_id, input_text).await?;
    assert_external_root_metadata(&live_read, &thread_id, codex_home.path());
    assert_single_user_message_turn(&live_read, input_text);

    drop(mcp);

    let mut restarted = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let reloaded_summary = read_thread(&mut restarted, &thread_id, /*include_turns*/ false).await?;
    assert_external_root_metadata(&reloaded_summary, &thread_id, codex_home.path());
    assert_eq!(reloaded_summary.turns, Vec::new());
    assert_eq!(
        reloaded_summary.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        }
    );

    let reloaded_with_turns =
        read_thread(&mut restarted, &thread_id, /*include_turns*/ true).await?;
    assert_external_root_metadata(&reloaded_with_turns, &thread_id, codex_home.path());
    assert_single_user_message_turn(&reloaded_with_turns, input_text);
    assert_eq!(
        reloaded_with_turns.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        }
    );

    let reloaded_listed = list_threads(&mut restarted).await?;
    let listed = reloaded_listed
        .iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include restarted external root");
    assert_external_root_metadata(listed, &thread_id, codex_home.path());
    assert_eq!(
        listed.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        }
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_hidden_external_root_restores_browser_annotation_after_restart() -> Result<()>
{
    let codex_home = TempDir::new()?;
    let fake_bin = TempDir::new()?;
    let mut mcp = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let thread_id =
        start_named_external_root_thread(&mut mcp, codex_home.path(), "annotation_root").await?;
    let annotation = UserInput::ConversationAnnotation {
        id: "annotation-1".to_string(),
        destination_thread_id: thread_id.clone(),
        source: ConversationAnnotationSource::BrowserDom {
            annotation_session_id: "tab-1:7".to_string(),
            browser_tab_id: "tab-1".to_string(),
            page_url: "https://example.com/settings".to_string(),
            page_title: "Settings".to_string(),
        },
        comment: "Clarify this action.".to_string(),
        selections: vec![ConversationAnnotationSelection::BrowserDom {
            id: "tab-1:7:1".to_string(),
            summary: "Save changes".to_string(),
            selector_hint: "button#save".to_string(),
            role: Some("button".to_string()),
        }],
    };

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![annotation.clone()],
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_resp)?;

    let live_read = wait_for_thread_annotation(&mut mcp, &thread_id, &annotation).await?;
    assert!(
        has_annotation_turn(&live_read, &annotation),
        "live external history should retain the typed browser annotation"
    );

    drop(mcp);

    let mut restarted = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let reloaded = read_thread(&mut restarted, &thread_id, /*include_turns*/ true).await?;
    assert!(
        has_annotation_turn(&reloaded, &annotation),
        "cold external history should retain the typed browser annotation"
    );
    Ok(())
}

#[tokio::test]
async fn external_root_app_annotation_is_typed_live_and_after_restart() -> Result<()> {
    let codex_home = TempDir::new()?;
    let fake_bin = TempDir::new()?;
    let mut mcp = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let thread_id =
        start_named_external_root_thread(&mut mcp, codex_home.path(), "app_annotation_root").await?;
    let annotation = UserInput::ConversationAnnotation {
        id: "app-annotation-1".to_string(),
        destination_thread_id: thread_id.clone(),
        source: ConversationAnnotationSource::AppDom {
            surface: "morpheus_app".to_string(),
        },
        comment: "Tighten the response.".to_string(),
        selections: vec![ConversationAnnotationSelection::AppDom {
            id: "app-selection-1".to_string(),
            ordinal: 1,
            summary: "Assistant response".to_string(),
            comment: "Tighten the response.".to_string(),
            descriptor: AppDomAnnotationDescriptor {
                surface: "morpheus_app".to_string(),
                region: "conversation".to_string(),
                tag: "article".to_string(),
                role: Some("article".to_string()),
                label: Some("Assistant response".to_string()),
                text_excerpt: None,
                ancestry_hints: vec!["main[role=main]".to_string()],
            },
        }],
    };

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![annotation.clone()],
            ..Default::default()
        })
        .await?;
    let turn_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_req)),
    )
    .await??;
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_resp)?;

    let completed = wait_for_user_message_item_completed(&mut mcp, &thread_id).await?;
    let ThreadItem::UserMessage { content, .. } = completed.item else {
        unreachable!("helper only returns user messages");
    };
    assert_eq!(
        content,
        vec![annotation.clone()],
        "live item/completed must retain the typed App annotation"
    );

    let live_read = wait_for_thread_annotation(&mut mcp, &thread_id, &annotation).await?;
    assert!(
        has_annotation_turn(&live_read, &annotation),
        "live external history should retain the typed App annotation"
    );

    drop(mcp);

    let mut restarted = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let reloaded = read_thread(&mut restarted, &thread_id, /*include_turns*/ true).await?;
    assert!(
        has_annotation_turn(&reloaded, &annotation),
        "cold external history should retain the typed App annotation"
    );
    Ok(())
}

#[tokio::test]
async fn thread_read_external_root_restores_assistant_response_after_restart() -> Result<()> {
    let codex_home = TempDir::new()?;
    let fake_bin = TempDir::new()?;
    let mut mcp =
        start_external_root_read_mcp_with_assistant_output(codex_home.path(), fake_bin.path())
            .await?;
    let task_name = "foo_project";
    let thread_id =
        start_named_external_root_thread(&mut mcp, codex_home.path(), task_name).await?;
    let input_text = "Hello persisted external assistant";
    let output_text = "External assistant done";

    let turn_req = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![UserInput::Text {
                text: input_text.to_string(),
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
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_resp)?;

    let live_read =
        wait_for_thread_user_and_agent_message(&mut mcp, &thread_id, input_text, output_text)
            .await?;
    assert_named_external_root_metadata(&live_read, &thread_id, codex_home.path(), task_name);
    assert_single_user_and_agent_message_turn(&live_read, input_text, output_text);
    assert_eq!(
        live_read.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed {
                last_agent_message: None,
            },
        }
    );

    drop(mcp);

    let mut restarted = start_external_root_read_mcp(codex_home.path(), fake_bin.path()).await?;
    let reloaded_summary = read_thread(&mut restarted, &thread_id, /*include_turns*/ false).await?;
    assert_named_external_root_metadata(
        &reloaded_summary,
        &thread_id,
        codex_home.path(),
        task_name,
    );
    assert_eq!(reloaded_summary.turns, Vec::new());
    assert_eq!(
        reloaded_summary.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed {
                last_agent_message: Some(output_text.to_string()),
            },
        }
    );

    let reloaded_with_turns =
        read_thread(&mut restarted, &thread_id, /*include_turns*/ true).await?;
    assert_named_external_root_metadata(
        &reloaded_with_turns,
        &thread_id,
        codex_home.path(),
        task_name,
    );
    assert_single_user_and_agent_message_turn(&reloaded_with_turns, input_text, output_text);
    assert_eq!(
        reloaded_with_turns.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed {
                last_agent_message: Some(output_text.to_string()),
            },
        }
    );

    let reloaded_listed = list_threads(&mut restarted).await?;
    let listed = reloaded_listed
        .iter()
        .find(|thread| thread.id == thread_id)
        .expect("thread/list should include completed external root");
    assert_named_external_root_metadata(listed, &thread_id, codex_home.path(), task_name);
    assert_eq!(
        listed.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed {
                last_agent_message: Some(output_text.to_string()),
            },
        }
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_can_include_turns() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let preview = "Saved user message";
    let text_elements = vec![TextElement::new(
        ByteRange { start: 0, end: 5 },
        Some("<note>".into()),
    )];
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        "2025-01-05T12-00-00",
        "2025-01-05T12:00:00Z",
        preview,
        text_elements
            .iter()
            .map(|elem| serde_json::to_value(elem).expect("serialize text element"))
            .collect(),
        Some("mock_provider"),
        /*git_info*/ None,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: conversation_id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread,
        effective_init_context,
        ..
    } = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(effective_init_context, None);

    assert_eq!(thread.turns.len(), 1);
    let turn = &thread.turns[0];
    assert_eq!(turn.status, TurnStatus::Completed);
    assert_eq!(turn.items_view, TurnItemsView::Full);
    assert_eq!(turn.items.len(), 1, "expected user message item");
    match &turn.items[0] {
        ThreadItem::UserMessage { content, .. } => {
            assert_eq!(
                content,
                &vec![UserInput::Text {
                    text: preview.to_string(),
                    text_elements: text_elements.clone().into_iter().map(Into::into).collect(),
                }]
            );
        }
        other => panic!("expected user message item, got {other:?}"),
    }
    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_unknown_agent_role_returns_persisted_read_only_view() -> Result<()> {
    let server = create_mock_responses_server_sequence_unchecked(Vec::new()).await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;
    let parent_thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000321")?;
    let source = ProtocolSessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id,
        depth: 1,
        agent_path: None,
        agent_nickname: Some("reviewer".to_string()),
        agent_role: Some("missing-reviewer-role".to_string()),
    });
    let thread_id = create_fake_rollout_with_source(
        codex_home.path(),
        "2025-01-05T12-20-00",
        "2025-01-05T12:20:00Z",
        "review history",
        Some("mock_provider"),
        /*git_info*/ None,
        source,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let thread = read_thread(&mut mcp, &thread_id, /*include_turns*/ true).await?;

    assert_eq!(thread.id, thread_id);
    assert_eq!(thread.agent_nickname.as_deref(), Some("reviewer"));
    assert_eq!(thread.agent_role.as_deref(), Some("missing-reviewer-role"));
    assert!(
        !thread.turns.is_empty(),
        "thread/read should preserve persisted history when auto-resume cannot load an agent role"
    );
    assert_eq!(thread.active_command_items, Some(Vec::new()));
    Ok(())
}

#[tokio::test]
async fn thread_read_projects_active_schedule_after_compact_without_loaded_list_restore()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let meta_rfc3339 = "2025-01-05T12:00:00Z";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "Schedule exists",
        Vec::new(),
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    append_compacted_item(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        &conversation_id,
    )?;
    append_schedule_subscription_snapshot(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        &conversation_id,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let listed = list_threads(&mut mcp).await?;
    let listed_thread = listed
        .iter()
        .find(|thread| thread.id == conversation_id)
        .expect("thread/list should include the scheduled thread metadata");
    assert_eq!(
        listed_thread.lifecycle_status,
        ThreadLifecycleStatus::completed(None),
        "thread/list should expose semantic completion without synchronously restoring the thread"
    );
    let loaded = list_loaded_threads(&mut mcp).await?;
    assert!(
        !loaded.iter().any(|thread_id| thread_id == &conversation_id),
        "thread/loaded/list should not recover missing-status scheduled threads"
    );

    let thread = read_thread(&mut mcp, &conversation_id, /*include_turns*/ true).await?;
    assert!(
        thread
            .turns
            .iter()
            .all(|turn| turn.id != "active-subscriptions"),
        "thread/read should keep active subscription snapshots out of ordinary turns"
    );
    let schedule_item = thread
        .active_subscription_items
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|item| {
            matches!(
                item,
                ThreadItem::BuiltinToolCall {
                    tool,
                    status,
                    output: Some(output),
                    ..
                } if tool == "schedule_subscribe"
                    && *status == app_server_protocol::DynamicToolCallStatus::Completed
                    && output
                        .get("subscription_id")
                        .and_then(|value| value.as_str())
                        == Some("sub-schedule")
            )
        });
    assert!(
        schedule_item.is_some(),
        "thread/read should include schedule_subscribe current-state items from persisted subscriptions"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_empty_subscription_state_overrides_legacy_rollout_active_schedule()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-10-00";
    let meta_rfc3339 = "2025-01-05T12:10:00Z";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "Schedule was cleared",
        Vec::new(),
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    append_schedule_subscription_snapshot(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        &conversation_id,
    )?;
    let thread_id = protocol::ThreadId::from_string(&conversation_id)?;
    let rollout_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".to_string()).await?;
    let mut builder = ThreadMetadataBuilder::new(
        thread_id,
        rollout_path,
        chrono::DateTime::parse_from_rfc3339(meta_rfc3339)?.with_timezone(&chrono::Utc),
        ProtocolSessionSource::Cli,
    );
    builder.model_provider = Some("mock_provider".to_string());
    builder.cwd = PathBuf::from("/");
    let mut metadata = builder.build("mock_provider");
    metadata.subscriptions = Some(Vec::new());
    state_db.upsert_thread(&metadata).await?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let loaded = list_loaded_threads(&mut mcp).await?;
    assert!(
        !loaded.iter().any(|thread_id| thread_id == &conversation_id),
        "empty current-state subscriptions should not trigger startup restore"
    );
    let thread = read_thread(&mut mcp, &conversation_id, /*include_turns*/ true).await?;
    let schedule_item = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .find(|item| {
            matches!(
                item,
                ThreadItem::BuiltinToolCall { tool, .. } if tool == "schedule_subscribe"
            )
        });
    assert!(
        schedule_item.is_none(),
        "empty current-state subscriptions should suppress legacy rollout active monitor"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_effective_usage_without_prior_resume_or_notification_oracle() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let meta_rfc3339 = "2025-01-05T12:00:00Z";
    let conversation_id = create_fake_rollout_with_token_usage(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "Saved user message",
        Some("mock_provider"),
    )?;
    let rollout_file_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    let persisted_rollout = std::fs::read_to_string(&rollout_file_path)?;
    let appended_rollout = json!({
        "timestamp": meta_rfc3339,
        "type": "event_msg",
        "payload": serde_json::to_value(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
                    budget_tokens: None,
                    budget_context_window: None,
                    reasoning_bytes_known: None,
                    tools_metadata_source: Some(protocol::protocol::ToolsMetadataSource::RegisteredTools),
                    total_bytes: 123456,
                    budget_used_percent: Some(61),
                    categories: ThreadContextUsageCategoryBreakdown {
                        compact: 10,
                        skills_metadata: 11,
                        concrete_skills: 12,
                        tools_metadata: 13,
                        tool_calls: 14,
                        user_messages: 15,
                        llm_messages: 16,
                        reasoning: 17,
                    },
                    loaded_skills: ThreadContextUsageLoadedSkills {
                        loaded_count: 1,
                        total_count: Some(4),
                        skills: Vec::new(),
                    },
                    tool_breakdown: ThreadContextUsageToolBreakdown {
                        commands: ThreadContextUsageToolBucket {
                            input: 42,
                            output: 7,
                        },
                        ..Default::default()
                    },
                },
            },
        ))?,
    })
    .to_string();
    std::fs::write(
        &rollout_file_path,
        format!("{persisted_rollout}{appended_rollout}\n"),
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    // Read directly: neither explicitly resume nor use a usage notification as the oracle.
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: conversation_id.clone(),
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;

    assert_eq!(thread.id, conversation_id);
    let user_messages = thread
        .turns
        .iter()
        .flat_map(|turn| &turn.items)
        .filter_map(|item| match item {
            ThreadItem::UserMessage { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        user_messages,
        vec![vec![UserInput::Text {
            text: "Saved user message".into(),
            text_elements: Vec::new(),
        }]]
    );

    let token_usage = thread.token_usage.expect("thread/read token usage");
    assert_eq!(token_usage.total.total_tokens, 150);
    assert_eq!(token_usage.last.total_tokens, 90);
    assert_eq!(token_usage.model_context_window, Some(200_000));

    let context_usage = thread.context_usage.expect("thread/read context usage");
    // The fixture's model history contains only this message. The conflicting persisted
    // aggregate above must not replace live composition; only registered definitions survive.
    let expected_user_bytes = serde_json::to_vec(&protocol::models::ResponseItem::Message {
        id: None,
        role: "user".into(),
        phase: None,
        content: vec![protocol::models::ContentItem::InputText {
            text: "Saved user message".into(),
        }],
    })?
    .len() as i64;
    assert_eq!(
        context_usage,
        app_server_protocol::ThreadContextUsage {
            budget_tokens: None,
            budget_context_window: None,
            reasoning_bytes_known: Some(false),
            tools_metadata_source: Some("registeredTools".into()),
            total_bytes: expected_user_bytes + 13,
            budget_used_percent: Some(0),
            categories: app_server_protocol::ThreadContextUsageCategoryBreakdown {
                compact: 0,
                skills_metadata: 0,
                concrete_skills: 0,
                tools_metadata: 13,
                tool_calls: 0,
                user_messages: expected_user_bytes,
                llm_messages: 0,
                reasoning: 0,
            },
            loaded_skills: app_server_protocol::ThreadContextUsageLoadedSkills {
                loaded_count: 0,
                total_count: None,
                skills: Vec::new(),
            },
            tool_breakdown: app_server_protocol::ThreadContextUsageToolBreakdown::default(),
        }
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_recomputes_context_usage_preserving_registered_definitions_after_resume() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let meta_rfc3339 = "2025-01-05T12:00:00Z";
    let conversation_id = create_fake_rollout_with_token_usage(
        codex_home.path(),
        filename_ts,
        meta_rfc3339,
        "Saved user message",
        Some("mock_provider"),
    )?;
    let rollout_file_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    let persisted_rollout = std::fs::read_to_string(&rollout_file_path)?;
    let appended_rollout = json!({
        "timestamp": meta_rfc3339,
        "type": "event_msg",
        "payload": serde_json::to_value(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
                    budget_tokens: None,
                    budget_context_window: None,
                    reasoning_bytes_known: None,
                    tools_metadata_source: Some(protocol::protocol::ToolsMetadataSource::RegisteredTools),
                    total_bytes: 123456,
                    budget_used_percent: Some(61),
                    categories: ThreadContextUsageCategoryBreakdown {
                        compact: 10,
                        skills_metadata: 11,
                        concrete_skills: 12,
                        tools_metadata: 13,
                        tool_calls: 14,
                        user_messages: 15,
                        llm_messages: 16,
                        reasoning: 17,
                    },
                    loaded_skills: ThreadContextUsageLoadedSkills {
                        loaded_count: 1,
                        total_count: Some(4),
                        skills: Vec::new(),
                    },
                    tool_breakdown: ThreadContextUsageToolBreakdown {
                        commands: ThreadContextUsageToolBucket {
                            input: 42,
                            output: 7,
                        },
                        ..Default::default()
                    },
                },
            },
        ))?,
    })
    .to_string();
    std::fs::write(
        &rollout_file_path,
        format!("{persisted_rollout}{appended_rollout}\n"),
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: conversation_id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse { thread, .. } = to_response::<ThreadResumeResponse>(resume_resp)?;
    let resume_context_usage = thread
        .context_usage
        .expect("thread/resume should restore context usage");
    assert_eq!(resume_context_usage.total_bytes, 123456);
    assert_eq!(resume_context_usage.budget_used_percent, Some(61));
    assert_eq!(resume_context_usage.tool_breakdown.commands.input, 42);

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: conversation_id,
            include_turns: true,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;

    let context_usage = thread
        .context_usage
        .expect("thread/read should project live history after resume");
    let expected_history_bytes = serde_json::to_vec(&protocol::models::ResponseItem::Message {
        id: None, role: "user".into(), phase: None,
        content: vec![protocol::models::ContentItem::InputText {
            text: "Saved user message".into(),
        }],
    })?.len() as i64;
    assert_eq!(context_usage.categories.user_messages, expected_history_bytes);
    assert_eq!(context_usage.categories.tools_metadata, 13);
    assert_eq!(context_usage.tools_metadata_source.as_deref(), Some("registeredTools"));
    assert_eq!(context_usage.total_bytes, expected_history_bytes + 13);
    assert_eq!(context_usage.categories.tool_calls, 0);
    assert_eq!(context_usage.loaded_skills.loaded_count, 0);

    Ok(())
}

#[tokio::test]
async fn thread_turns_list_can_page_backward_and_forward() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        "2025-01-05T12:00:00Z",
        "first",
        vec![],
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let rollout_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    append_user_message(rollout_path.as_path(), "2025-01-05T12:01:00Z", "second")?;
    append_user_message(rollout_path.as_path(), "2025-01-05T12:02:00Z", "third")?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: conversation_id.clone(),
            cursor: None,
            limit: Some(2),
            sort_direction: Some(SortDirection::Desc),
            items_view: None,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadTurnsListResponse {
        data,
        next_cursor,
        backwards_cursor,
    } = to_response::<ThreadTurnsListResponse>(read_resp)?;
    assert_eq!(turn_user_texts(&data), vec!["third", "second"]);
    assert!(
        data.iter()
            .all(|turn| turn.items_view == TurnItemsView::Summary)
    );
    let next_cursor = next_cursor.expect("expected nextCursor for older turns");
    let backwards_cursor = backwards_cursor.expect("expected backwardsCursor for newest turn");

    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: conversation_id.clone(),
            cursor: Some(next_cursor),
            limit: Some(10),
            sort_direction: Some(SortDirection::Desc),
            items_view: None,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadTurnsListResponse { data, .. } = to_response::<ThreadTurnsListResponse>(read_resp)?;
    assert_eq!(turn_user_texts(&data), vec!["first"]);

    append_user_message(rollout_path.as_path(), "2025-01-05T12:03:00Z", "fourth")?;

    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: conversation_id,
            cursor: Some(backwards_cursor),
            limit: Some(10),
            sort_direction: Some(SortDirection::Asc),
            items_view: None,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadTurnsListResponse { data, .. } = to_response::<ThreadTurnsListResponse>(read_resp)?;
    assert_eq!(turn_user_texts(&data), vec!["third", "fourth"]);

    Ok(())
}

#[tokio::test]
async fn thread_turns_list_supports_requested_items_view() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        "2025-01-05T12:00:00Z",
        "first",
        vec![],
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let rollout_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    append_agent_message(rollout_path.as_path(), "2025-01-05T12:01:00Z", "draft")?;
    append_agent_message(rollout_path.as_path(), "2025-01-05T12:02:00Z", "final")?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let full = read_single_turn_items_view(
        &mut mcp,
        conversation_id.as_str(),
        Some(TurnItemsView::Full),
    )
    .await?;
    assert_eq!(full.items_view, TurnItemsView::Full);
    assert_eq!(
        turn_agent_texts(std::slice::from_ref(&full)),
        vec!["draft", "final"]
    );

    let summary = read_single_turn_items_view(
        &mut mcp,
        conversation_id.as_str(),
        Some(TurnItemsView::Summary),
    )
    .await?;
    assert_eq!(summary.items_view, TurnItemsView::Summary);
    assert_eq!(
        turn_user_texts(std::slice::from_ref(&summary)),
        vec!["first"]
    );
    assert_eq!(
        turn_agent_texts(std::slice::from_ref(&summary)),
        vec!["final"]
    );

    let not_loaded = read_single_turn_items_view(
        &mut mcp,
        conversation_id.as_str(),
        Some(TurnItemsView::NotLoaded),
    )
    .await?;
    assert_eq!(not_loaded.items_view, TurnItemsView::NotLoaded);
    assert!(not_loaded.items.is_empty());
    assert_eq!(not_loaded.id, full.id);
    assert_eq!(not_loaded.status, full.status);
    assert_eq!(not_loaded.started_at, full.started_at);
    assert_eq!(not_loaded.completed_at, full.completed_at);
    assert_eq!(not_loaded.duration_ms, full.duration_ms);

    Ok(())
}

#[test]
fn thread_turns_list_reads_store_history_without_rollout_path() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000123")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_pathless_store_thread(&store, thread_id).await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let result = client
            .request(ClientRequest::ThreadTurnsList {
                request_id: RequestId::Integer(1),
                params: ThreadTurnsListParams {
                    thread_id: thread_id.to_string(),
                    cursor: None,
                    limit: Some(10),
                    sort_direction: Some(SortDirection::Asc),
                    items_view: None,
                },
            })
            .await?
            .expect("thread/turns/list should succeed");
        let ThreadTurnsListResponse { data, .. } = serde_json::from_value(result)?;

        assert_eq!(turn_user_texts(&data), vec!["history from store"]);

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn thread_read_loaded_include_turns_uses_live_history_without_rollout_path() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let result = client
            .request(ClientRequest::ThreadStart {
                request_id: RequestId::Integer(1),
                params: ThreadStartParams {
                    model: Some("mock-model".to_string()),
                    ..Default::default()
                },
            })
            .await?
            .expect("thread/start should succeed");
        let ThreadStartResponse { thread, .. } = serde_json::from_value(result)?;
        assert_eq!(thread.path, None);

        let thread_id = protocol::ThreadId::from_string(&thread.id)?;
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: store_history_items(),
            })
            .await?;

        let result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(2),
                params: ThreadReadParams {
                    thread_id: thread.id,
                    include_turns: true,
                },
            })
            .await?
            .expect("thread/read should succeed");
        let ThreadReadResponse { thread, .. } = serde_json::from_value(result)?;

        assert_eq!(turn_user_texts(&thread.turns), Vec::<String>::new());

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn thread_list_includes_store_thread_without_rollout_path() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000124")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_pathless_store_thread(&store, thread_id).await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let result = client
            .request(ClientRequest::ThreadList {
                request_id: RequestId::Integer(1),
                params: ThreadListParams {
                    include_restart_recovery: None,
                    cursor: None,
                    limit: Some(10),
                    sort_key: None,
                    sort_direction: None,
                    model_providers: Some(Vec::new()),
                    source_kinds: None,
                    archived: None,
                    cwd: None,
                    use_state_db_only: false,
                    search_term: None,
                },
            })
            .await?
            .expect("thread/list should succeed");
        let ThreadListResponse { data, .. } = serde_json::from_value(result)?;

        assert_eq!(data.len(), 1);
        let thread = &data[0];
        assert_eq!(thread.id, thread_id.to_string());
        assert_eq!(thread.path, None);
        assert_eq!(thread.preview, "");
        assert_eq!(thread.name.as_deref(), Some("named pathless thread"));

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn thread_read_cold_include_turns_reuses_authoritative_store_history() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000124")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_external_root_store_thread(&store, thread_id, codex_home.path(), Vec::new()).await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let calls_before_summary = store.calls().await;
        let summary_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(1),
                params: ThreadReadParams {
                    thread_id: thread_id.to_string(),
                    include_turns: false,
                },
            })
            .await?
            .expect("cold metadata-only thread/read should succeed");
        let summary: ThreadReadResponse = serde_json::from_value(summary_result)?;
        let calls_after_summary = store.calls().await;
        let summary_read_delta = calls_after_summary.read_thread - calls_before_summary.read_thread;
        assert!(summary_read_delta >= 2);
        assert!(summary.thread.turns.is_empty());
        assert!(summary.runtime_restart_history.is_empty());

        let calls_before_with_turns = store.calls().await;
        let with_turns_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(2),
                params: ThreadReadParams {
                    thread_id: thread_id.to_string(),
                    include_turns: true,
                },
            })
            .await?
            .expect("cold includeTurns thread/read should succeed");
        let with_turns: ThreadReadResponse = serde_json::from_value(with_turns_result)?;
        let calls_after_with_turns = store.calls().await;
        assert_eq!(
            calls_after_with_turns.read_thread - calls_before_with_turns.read_thread,
            summary_read_delta,
            "cold includeTurns read should not add a response-local history reload"
        );
        assert_eq!(
            turn_user_texts(&with_turns.thread.turns),
            vec!["history from store"]
        );
        assert_eq!(with_turns.runtime_restart_history.len(), 1);
        assert_eq!(
            with_turns.runtime_restart_history[0].message.as_deref(),
            Some("history from store")
        );

        let loaded = client
            .request(ClientRequest::ThreadLoadedList {
                request_id: RequestId::Integer(3),
                params: ThreadLoadedListParams {
                    cursor: None,
                    limit: Some(10),
                },
            })
            .await?
            .expect("thread/loaded/list should succeed");
        let loaded: ThreadLoadedListResponse = serde_json::from_value(loaded)?;
        assert!(
            loaded.data.iter().all(|id| id != &thread_id.to_string()),
            "external cold reads should not load the thread"
        );

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn thread_read_and_list_project_external_root_terminal_facts_without_live_runtime() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let completed_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000125")?;
        let errored_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000126")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_external_root_store_thread(
            &store,
            completed_id,
            codex_home.path(),
            vec![RolloutItem::EventMsg(EventMsg::TurnComplete(
                TurnCompleteEvent {
                    turn_id: "turn-completed".to_string(),
                    last_agent_message: Some("done".to_string()),
                    completed_at: Some(1),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            ))],
        )
        .await?;
        seed_external_root_store_thread(
            &store,
            errored_id,
            codex_home.path(),
            vec![RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(
                ExternalTerminalStatusEvent {
                    thread_id: errored_id,
                    turn_id: "turn-errored".to_string(),
                    status: ExternalTerminalStatus::Errored,
                    message: Some("provider failed".to_string()),
                    terminal_at_ms: 1,
                },
            ))],
        )
        .await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let completed_status = ThreadLifecycleStatus::completed(Some("done".to_string()));
        let errored_status = ThreadLifecycleStatus::errored(Some("provider failed".to_string()));

        let completed_summary_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(1),
                params: ThreadReadParams {
                    thread_id: completed_id.to_string(),
                    include_turns: false,
                },
            })
            .await?
            .expect("completed thread/read summary should succeed");
        let ThreadReadResponse {
            thread: completed_summary,
            ..
        } = serde_json::from_value(completed_summary_result)?;
        assert_eq!(completed_summary.lifecycle_status, completed_status);

        let completed_with_turns_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(2),
                params: ThreadReadParams {
                    thread_id: completed_id.to_string(),
                    include_turns: true,
                },
            })
            .await?
            .expect("completed thread/read with turns should succeed");
        let ThreadReadResponse {
            thread: completed_with_turns,
            ..
        } = serde_json::from_value(completed_with_turns_result)?;
        assert_eq!(completed_with_turns.lifecycle_status, completed_status);
        assert_eq!(
            turn_user_texts(&completed_with_turns.turns),
            vec!["history from store"]
        );

        let errored_summary_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(3),
                params: ThreadReadParams {
                    thread_id: errored_id.to_string(),
                    include_turns: false,
                },
            })
            .await?
            .expect("errored thread/read summary should succeed");
        let ThreadReadResponse {
            thread: errored_summary,
            ..
        } = serde_json::from_value(errored_summary_result)?;
        assert_eq!(errored_summary.lifecycle_status, errored_status);

        let errored_with_turns_result = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(4),
                params: ThreadReadParams {
                    thread_id: errored_id.to_string(),
                    include_turns: true,
                },
            })
            .await?
            .expect("errored thread/read with turns should succeed");
        let ThreadReadResponse {
            thread: errored_with_turns,
            ..
        } = serde_json::from_value(errored_with_turns_result)?;
        assert_eq!(errored_with_turns.lifecycle_status, errored_status);
        assert_eq!(
            turn_user_texts(&errored_with_turns.turns),
            vec!["history from store"]
        );

        let list_result = client
            .request(ClientRequest::ThreadList {
                request_id: RequestId::Integer(5),
                params: ThreadListParams {
                    include_restart_recovery: None,
                    cursor: None,
                    limit: Some(10),
                    sort_key: None,
                    sort_direction: None,
                    model_providers: Some(Vec::new()),
                    source_kinds: None,
                    archived: None,
                    cwd: None,
                    use_state_db_only: false,
                    search_term: None,
                },
            })
            .await?
            .expect("thread/list should succeed");
        let ThreadListResponse { data, .. } = serde_json::from_value(list_result)?;
        let listed_completed = data
            .iter()
            .find(|thread| thread.id == completed_id.to_string())
            .expect("thread/list should include completed external root");
        assert_eq!(listed_completed.lifecycle_status, completed_status);
        let listed_errored = data
            .iter()
            .find(|thread| thread.id == errored_id.to_string())
            .expect("thread/list should include errored external root");
        assert_eq!(listed_errored.lifecycle_status, errored_status);

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn external_root_resume_returns_readonly_snapshot_and_fork_creates_native_thread() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let persisted_workspace = TempDir::new()?;
        let project_config_dir = persisted_workspace.path().join(".morpheus");
        let project_instruction_dir = project_config_dir.join("instructions");
        std::fs::create_dir_all(&project_instruction_dir)?;
        std::fs::write(persisted_workspace.path().join(".git"), "gitdir: here")?;
        std::fs::write(project_config_dir.join("config.toml"), "")?;
        let project_instruction = project_instruction_dir.join("project.md");
        std::fs::write(&project_instruction, "persisted workspace instructions")?;
        let completed_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000127")?;
        let errored_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000128")?;
        let running_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000129")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let config_path = codex_home.path().join("config.toml");
        let mut config =
            std::fs::read_to_string(&config_path)?.parse::<toml_edit::DocumentMut>()?;
        let workspace_key = persisted_workspace.path().to_string_lossy().into_owned();
        config["projects"][workspace_key.as_str()]["trust_level"] = toml_edit::value("trusted");
        std::fs::write(config_path, config.to_string())?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_external_root_store_thread(
            &store,
            completed_id,
            persisted_workspace.path(),
            vec![RolloutItem::EventMsg(EventMsg::TurnComplete(
                TurnCompleteEvent {
                    turn_id: "turn-completed".to_string(),
                    last_agent_message: Some("done".to_string()),
                    completed_at: Some(1),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            ))],
        )
        .await?;
        seed_external_root_store_thread(
            &store,
            errored_id,
            persisted_workspace.path(),
            vec![RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(
                ExternalTerminalStatusEvent {
                    thread_id: errored_id,
                    turn_id: "turn-errored".to_string(),
                    status: ExternalTerminalStatus::Errored,
                    message: Some("provider failed".to_string()),
                    terminal_at_ms: 1,
                },
            ))],
        )
        .await?;
        seed_external_root_store_thread(&store, running_id, persisted_workspace.path(), Vec::new())
            .await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let completed_resume_result = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(1),
                params: ThreadResumeParams {
                    thread_id: completed_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("completed external root thread/resume should return read-only snapshot");
        let ThreadResumeResponse {
            thread: completed_resume,
            instruction_sources,
            model,
            service_tier,
            approval_policy,
            sandbox,
            reasoning_effort,
            ..
        } = serde_json::from_value(completed_resume_result)?;
        assert_eq!(completed_resume.id, completed_id.to_string());
        assert_eq!(instruction_sources.len(), 1);
        assert_eq!(
            instruction_sources[0].as_path(),
            project_instruction.as_path()
        );
        assert_eq!(completed_resume.model_provider, "claude_cli");
        assert_eq!(model, "stored-external-model");
        assert_eq!(service_tier, None);
        assert_eq!(approval_policy, app_server_protocol::AskForApproval::Never);
        assert_eq!(sandbox, ApiSandboxPolicy::DangerFullAccess);
        assert_eq!(reasoning_effort, Some(ReasoningEffort::High));
        assert_eq!(
            completed_resume.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(
            turn_user_texts(&completed_resume.turns),
            vec!["history from store"]
        );

        let completed_exclude_turns_result = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(2),
                params: ThreadResumeParams {
                    thread_id: completed_id.to_string(),
                    exclude_turns: true,
                    ..Default::default()
                },
            })
            .await?
            .expect("excludeTurns external root thread/resume should return metadata snapshot");
        let ThreadResumeResponse {
            thread: completed_exclude_turns,
            ..
        } = serde_json::from_value(completed_exclude_turns_result)?;
        assert_eq!(
            completed_exclude_turns.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(completed_exclude_turns.turns, Vec::new());

        let errored_resume_result = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(3),
                params: ThreadResumeParams {
                    thread_id: errored_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("errored external root thread/resume should return read-only snapshot");
        let ThreadResumeResponse {
            thread: errored_resume,
            ..
        } = serde_json::from_value(errored_resume_result)?;
        assert_eq!(
            errored_resume.lifecycle_status,
            ThreadLifecycleStatus::errored(Some("provider failed".to_string()))
        );
        assert_eq!(
            turn_user_texts(&errored_resume.turns),
            vec!["history from store"]
        );

        let running_resume_result = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(4),
                params: ThreadResumeParams {
                    thread_id: running_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("running external root without live runtime should return read-only snapshot");
        let ThreadResumeResponse {
            thread: running_resume,
            ..
        } = serde_json::from_value(running_resume_result)?;
        assert_eq!(
            running_resume.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            }
        );
        assert_eq!(
            turn_user_texts(&running_resume.turns),
            vec!["history from store"]
        );

        let turn_start_error = client
            .request(ClientRequest::TurnStart {
                request_id: RequestId::Integer(5),
                params: TurnStartParams {
                    thread_id: completed_id.to_string(),
                    input: vec![UserInput::Text {
                        text: "should not continue".to_string(),
                        text_elements: Vec::new(),
                    }],
                    ..Default::default()
                },
            })
            .await?
            .expect_err("read-only external root thread/resume should not create a live session");
        assert_eq!(turn_start_error.code, INVALID_REQUEST_ERROR_CODE);
        assert!(
            turn_start_error
                .message
                .contains("thread provider 'claude_cli'")
                && turn_start_error.message.contains("turn/start")
                && turn_start_error.message.contains("does not support")
                && turn_start_error.message.contains("external root threads"),
            "unexpected turn/start error: {}",
            turn_start_error.message
        );
        assert!(
            !turn_start_error.message.contains("thread not found"),
            "unexpected turn/start error: {}",
            turn_start_error.message
        );

        let completed_fork_result = client
            .request(ClientRequest::ThreadFork {
                request_id: RequestId::Integer(6),
                params: ThreadForkParams {
                    thread_id: completed_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("completed external root thread/fork should create a native thread");
        let ThreadForkResponse {
            thread: completed_fork,
            model_provider,
            ..
        } = serde_json::from_value(completed_fork_result)?;
        assert_ne!(completed_fork.id, completed_id.to_string());
        assert_eq!(
            completed_fork.forked_from_id,
            Some(completed_id.to_string())
        );
        assert_eq!(completed_fork.model_provider, "mock_provider");
        assert_eq!(model_provider, "mock_provider");
        assert_eq!(
            turn_user_texts(&completed_fork.turns),
            vec!["history from store"]
        );

        let errored_fork_result = client
            .request(ClientRequest::ThreadFork {
                request_id: RequestId::Integer(7),
                params: ThreadForkParams {
                    thread_id: errored_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("errored external root thread/fork should create a native thread");
        let ThreadForkResponse {
            thread: errored_fork,
            model_provider,
            ..
        } = serde_json::from_value(errored_fork_result)?;
        assert_ne!(errored_fork.id, errored_id.to_string());
        assert_eq!(errored_fork.forked_from_id, Some(errored_id.to_string()));
        assert_eq!(errored_fork.model_provider, "mock_provider");
        assert_eq!(model_provider, "mock_provider");
        assert_eq!(
            turn_user_texts(&errored_fork.turns),
            vec!["history from store"]
        );

        let running_fork_result = client
            .request(ClientRequest::ThreadFork {
                request_id: RequestId::Integer(8),
                params: ThreadForkParams {
                    thread_id: running_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("running external root thread/fork should create a native thread");
        let ThreadForkResponse {
            thread: running_fork,
            model_provider,
            ..
        } = serde_json::from_value(running_fork_result)?;
        assert_ne!(running_fork.id, running_id.to_string());
        assert_eq!(running_fork.forked_from_id, Some(running_id.to_string()));
        assert_eq!(running_fork.model_provider, "mock_provider");
        assert_eq!(model_provider, "mock_provider");
        assert_eq!(
            turn_user_texts(&running_fork.turns),
            vec!["history from store"]
        );

        let completed_resume_after_fork_result = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(9),
                params: ThreadResumeParams {
                    thread_id: completed_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect("source external root should remain a read-only snapshot after fork");
        let ThreadResumeResponse {
            thread: completed_resume_after_fork,
            ..
        } = serde_json::from_value(completed_resume_after_fork_result)?;
        assert_eq!(
            completed_resume_after_fork.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(completed_resume_after_fork.model_provider, "claude_cli");

        let loaded_result = client
            .request(ClientRequest::ThreadLoadedList {
                request_id: RequestId::Integer(10),
                params: ThreadLoadedListParams::default(),
            })
            .await?
            .expect("thread/loaded/list should succeed after native forks");
        let ThreadLoadedListResponse { data, next_cursor } = serde_json::from_value(loaded_result)?;
        assert_eq!(next_cursor, None);
        for forked_id in [
            completed_fork.id.as_str(),
            errored_fork.id.as_str(),
            running_fork.id.as_str(),
        ] {
            assert!(
                data.iter().any(|loaded_id| loaded_id == forked_id),
                "native fork {forked_id} should be loaded"
            );
        }
        for source_id in [
            completed_id.to_string(),
            errored_id.to_string(),
            running_id.to_string(),
        ] {
            assert!(
                data.iter().all(|loaded_id| loaded_id != &source_id),
                "source external root {source_id} should stay read-only and not be live restored"
            );
        }

        client.shutdown().await?;
        Ok(())
    })
}

#[test]
fn external_root_persisted_subscription_restart_stays_readonly() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let server =
            create_mock_responses_server_repeating_assistant("native should not run").await;
        create_config_toml_with_claude_cli_model_provider(codex_home.path(), &server.uri())?;
        let no_descriptor_thread_id = create_external_root_rollout_with_subscription(
            codex_home.path(),
            "2025-01-06T12-00-00",
            "2025-01-06T12:00:00Z",
            "claude_cli",
            None,
        )?;
        let descriptor_thread_id = create_external_root_rollout_with_subscription(
            codex_home.path(),
            "2025-01-06T12-01-00",
            "2025-01-06T12:01:00Z",
            "opencode",
            Some(ExternalReconnectDescriptor {
                provider: "opencode".to_string(),
                transport: ExternalReconnectTransport::OpencodeHttp,
                session_identity: ExternalProviderSessionIdentity {
                    session_id: "opencode-session-123".to_string(),
                },
                restore_plan: Some(ExternalRestorePlan::opencode_restore_disabled(true)),
            }),
        )?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let list_result = client
            .request(ClientRequest::ThreadList {
                request_id: RequestId::Integer(1),
                params: ThreadListParams {
                    include_restart_recovery: None,
                    cursor: None,
                    limit: Some(10),
                    sort_key: None,
                    sort_direction: None,
                    model_providers: Some(Vec::new()),
                    source_kinds: None,
                    archived: None,
                    cwd: None,
                    use_state_db_only: false,
                    search_term: None,
                },
            })
            .await?
            .expect("thread/list should succeed");
        let ThreadListResponse { data, .. } = serde_json::from_value(list_result)?;
        for (thread_id, provider) in [
            (&no_descriptor_thread_id, "claude_cli"),
            (&descriptor_thread_id, "opencode"),
        ] {
            let listed = data
                .iter()
                .find(|thread| thread.id == *thread_id)
                .expect("thread/list should include persisted external root");
            assert_eq!(listed.model_provider, provider);
            assert_eq!(listed.thread_source, Some(ThreadSource::User));
            assert_eq!(listed.agent_path, None);
            assert_eq!(listed.agent_role, None);
            assert_eq!(
                listed.lifecycle_status,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Interrupted,
                }
            );
        }

        let loaded_result = client
            .request(ClientRequest::ThreadLoadedList {
                request_id: RequestId::Integer(2),
                params: ThreadLoadedListParams::default(),
            })
            .await?
            .expect("thread/loaded/list should succeed");
        let ThreadLoadedListResponse { data, next_cursor } = serde_json::from_value(loaded_result)?;
        assert_eq!(data, Vec::<String>::new());
        assert_eq!(next_cursor, None);

        for (index, (thread_id, provider)) in [
            (&no_descriptor_thread_id, "claude_cli"),
            (&descriptor_thread_id, "opencode"),
        ]
        .into_iter()
        .enumerate()
        {
            let read_result = client
                .request(ClientRequest::ThreadRead {
                    request_id: RequestId::Integer(3 + index as i64),
                    params: ThreadReadParams {
                        thread_id: thread_id.clone(),
                        include_turns: true,
                    },
                })
                .await?
                .expect("thread/read should return persisted external root snapshot");
            let ThreadReadResponse { thread, .. } = serde_json::from_value(read_result)?;
            assert_eq!(thread.model_provider, provider);
            assert_eq!(
                thread.lifecycle_status,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Interrupted,
                }
            );
            assert_eq!(turn_user_texts(&thread.turns), vec!["history from store"]);
        }

        let turn_start_error = client
            .request(ClientRequest::TurnStart {
                request_id: RequestId::Integer(5),
                params: TurnStartParams {
                    thread_id: descriptor_thread_id.clone(),
                    input: vec![UserInput::Text {
                        text: "should still be read-only".to_string(),
                        text_elements: Vec::new(),
                    }],
                    ..Default::default()
                },
            })
            .await?
            .expect_err("descriptor-present external root should remain read-only");
        assert_eq!(turn_start_error.code, INVALID_REQUEST_ERROR_CODE);
        assert!(
            turn_start_error
                .message
                .contains("thread provider 'opencode'")
                && turn_start_error.message.contains("turn/start")
                && turn_start_error.message.contains("does not support")
                && turn_start_error.message.contains("external root threads"),
            "unexpected turn/start error: {}",
            turn_start_error.message
        );
        assert!(
            !turn_start_error.message.contains("thread not found"),
            "unexpected turn/start error: {}",
            turn_start_error.message
        );

        let compact_error = client
            .request(ClientRequest::ThreadCompactStart {
                request_id: RequestId::Integer(6),
                params: ThreadCompactStartParams {
                    thread_id: descriptor_thread_id.clone(),
                },
            })
            .await?
            .expect_err("persisted external root should reject native-only compact");
        assert_eq!(compact_error.code, INVALID_REQUEST_ERROR_CODE);
        assert!(
            compact_error.message.contains("thread provider 'opencode'")
                && compact_error.message.contains("thread/compact/start")
                && compact_error.message.contains("does not support")
                && compact_error.message.contains("external root threads"),
            "unexpected compact error: {}",
            compact_error.message
        );
        assert!(
            !compact_error.message.contains("thread not found"),
            "unexpected compact error: {}",
            compact_error.message
        );

        client.shutdown().await?;
        Ok(())
    })
}

fn run_current_thread_test_with_stack<Fut>(future: Fut) -> Result<()>
where
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(future)
        })?
        .join()
        .unwrap_or_else(|err| panic!("thread_read test thread should not panic: {err:?}"))
}

#[test]
fn thread_read_includes_persisted_thread_skills_for_pathless_store_threads() -> Result<()> {
    run_current_thread_test_with_stack(async {
        let codex_home = TempDir::new()?;
        let thread_id = protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000125")?;
        let store_id = Uuid::new_v4().to_string();
        create_config_toml_with_thread_store(codex_home.path(), &store_id)?;
        let store = InMemoryThreadStore::for_id(store_id.clone());
        let _in_memory_store = InMemoryThreadStoreId { store_id };
        seed_pathless_store_thread(&store, thread_id).await?;
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    skills: Some(vec![protocol::protocol::ThreadSkill {
                        name: "demo".to_string(),
                        path: "/tmp/demo/SKILL.md".to_string(),
                        kind: protocol::protocol::ThreadSkillKind::All,
                    }]),
                    ..Default::default()
                },
                include_archived: true,
            })
            .await?;

        let loader_overrides = LoaderOverrides::without_managed_config_for_tests();
        let config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .fallback_cwd(Some(codex_home.path().to_path_buf()))
            .loader_overrides(loader_overrides.clone())
            .build()
            .await?;
        let client = in_process::start(InProcessStartArgs {
            arg0_paths: Arg0DispatchPaths::default(),
            config: Arc::new(config),
            cli_overrides: Vec::new(),
            loader_overrides,
            strict_config: false,
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(config_service::NoopThreadConfigLoader),
            feedback: CodexFeedback::new(),
            log_db: None,
            state_db: None,
            environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
            config_warnings: Vec::new(),
            session_source: SessionSource::Cli.into(),
            enable_codex_api_key_env: false,
            initialize: InitializeParams {
                client_info: ClientInfo {
                    name: "codex-app-server-tests".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                },
                capabilities: Some(InitializeCapabilities {
                    experimental_api: true,
                    ..Default::default()
                }),
            },
            channel_capacity: in_process::DEFAULT_IN_PROCESS_CHANNEL_CAPACITY,
        })
        .await?;

        let read = client
            .request(ClientRequest::ThreadRead {
                request_id: RequestId::Integer(1),
                params: ThreadReadParams {
                    thread_id: thread_id.to_string(),
                    include_turns: false,
                },
            })
            .await?
            .expect("thread/read should succeed");
        let ThreadReadResponse {
            thread: read_thread,
            ..
        } = serde_json::from_value(read)?;
        assert_eq!(
            read_thread.skills,
            vec![ThreadSkill {
                name: "demo".to_string(),
                path: "/tmp/demo/SKILL.md".to_string(),
                kind: ThreadSkillKind::All,
            }]
        );

        let resume_error = client
            .request(ClientRequest::ThreadResume {
                request_id: RequestId::Integer(2),
                params: ThreadResumeParams {
                    thread_id: thread_id.to_string(),
                    ..Default::default()
                },
            })
            .await?
            .expect_err("thread/resume should reject pathless store threads");
        assert!(
            resume_error.message.contains("rollout path missing"),
            "expected missing rollout path error, got: {resume_error:?}"
        );

        client.shutdown().await?;
        Ok(())
    })
}

#[tokio::test]
async fn thread_turns_list_rejects_cursor_when_anchor_turn_is_rolled_back() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let filename_ts = "2025-01-05T12-00-00";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        filename_ts,
        "2025-01-05T12:00:00Z",
        "first",
        vec![],
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let rollout_path = rollout_path(codex_home.path(), filename_ts, &conversation_id);
    append_user_message(rollout_path.as_path(), "2025-01-05T12:01:00Z", "second")?;
    append_user_message(rollout_path.as_path(), "2025-01-05T12:02:00Z", "third")?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: conversation_id.clone(),
            cursor: None,
            limit: Some(2),
            sort_direction: Some(SortDirection::Desc),
            items_view: None,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadTurnsListResponse {
        backwards_cursor, ..
    } = to_response::<ThreadTurnsListResponse>(read_resp)?;
    let backwards_cursor = backwards_cursor.expect("expected backwardsCursor for newest turn");

    append_thread_rollback(
        rollout_path.as_path(),
        "2025-01-05T12:03:00Z",
        /*num_turns*/ 1,
    )?;

    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: conversation_id,
            cursor: Some(backwards_cursor),
            limit: Some(10),
            sort_direction: Some(SortDirection::Asc),
            items_view: None,
        })
        .await?;
    let read_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(read_id)),
    )
    .await??;

    assert_eq!(
        read_err.error.message,
        "invalid cursor: anchor turn is no longer present"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_returns_forked_from_id_for_forked_threads() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        "2025-01-05T12-00-00",
        "2025-01-05T12:00:00Z",
        "Saved user message",
        vec![],
        Some("mock_provider"),
        /*git_info*/ None,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let fork_id = mcp
        .send_thread_fork_request(ThreadForkParams {
            thread_id: conversation_id.clone(),
            ..Default::default()
        })
        .await?;
    let fork_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(fork_id)),
    )
    .await??;
    let ThreadForkResponse { thread: forked, .. } = to_response::<ThreadForkResponse>(fork_resp)?;

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: forked.id,
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;

    assert_eq!(thread.forked_from_id, Some(conversation_id));

    Ok(())
}

#[tokio::test]
async fn thread_read_loaded_thread_returns_precomputed_path_before_materialization() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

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
    let thread_path = thread.path.clone().expect("thread path");
    assert!(
        thread_path.exists(),
        "fresh thread rollout should be materialized at thread start"
    );

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread: read, .. } = to_response::<ThreadReadResponse>(read_resp)?;

    assert_eq!(read.id, thread.id);
    assert_eq!(read.path, Some(thread_path));
    assert!(read.preview.is_empty());
    assert_eq!(read.turns.len(), 0);
    assert_eq!(
        read.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );

    Ok(())
}

#[tokio::test]
async fn thread_name_set_is_reflected_in_read_list_and_resume() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let preview = "Saved user message";
    let conversation_id = create_fake_rollout_with_text_elements(
        codex_home.path(),
        "2025-01-05T12-00-00",
        "2025-01-05T12:00:00Z",
        preview,
        vec![],
        Some("mock_provider"),
        /*git_info*/ None,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    // Set a user-facing thread title.
    let new_name = "My renamed thread";
    let set_id = mcp
        .send_thread_set_name_request(ThreadSetNameParams {
            thread_id: conversation_id.clone(),
            name: new_name.to_string(),
        })
        .await?;
    let set_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(set_id)),
    )
    .await??;
    let _: ThreadSetNameResponse = to_response::<ThreadSetNameResponse>(set_resp)?;
    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/name/updated"),
    )
    .await??;
    let notification: ThreadNameUpdatedNotification =
        serde_json::from_value(notification.params.expect("thread/name/updated params"))?;
    assert_eq!(notification.thread_id, conversation_id);
    assert_eq!(notification.thread_name.as_deref(), Some(new_name));

    // Read should now surface `thread.name`, and the wire payload must include `name`.
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: conversation_id.clone(),
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let read_result = read_resp.result.clone();
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(thread.id, conversation_id);
    assert_eq!(thread.name.as_deref(), Some(new_name));
    let thread_json = read_result
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/read result.thread must be an object");
    assert_eq!(
        thread_json.get("name").and_then(Value::as_str),
        Some(new_name),
        "thread/read must serialize `thread.name` on the wire"
    );
    assert_eq!(
        thread_json.get("ephemeral").and_then(Value::as_bool),
        Some(false),
        "thread/read must serialize `thread.ephemeral` on the wire"
    );

    // List should also surface the name.
    let list_id = mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: Some(50),
            sort_key: None,
            sort_direction: None,
            model_providers: Some(vec!["mock_provider".to_string()]),
            source_kinds: None,
            archived: None,
            cwd: None,
            use_state_db_only: false,
            search_term: None,
        })
        .await?;
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let list_result = list_resp.result.clone();
    let ThreadListResponse { data, .. } = to_response::<ThreadListResponse>(list_resp)?;
    let listed = data
        .iter()
        .find(|t| t.id == conversation_id)
        .expect("thread/list should include the created thread");
    assert_eq!(listed.name.as_deref(), Some(new_name));
    let listed_json = list_result
        .get("data")
        .and_then(Value::as_array)
        .expect("thread/list result.data must be an array")
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(&conversation_id))
        .and_then(Value::as_object)
        .expect("thread/list should include the created thread as an object");
    assert_eq!(
        listed_json.get("name").and_then(Value::as_str),
        Some(new_name),
        "thread/list must serialize `thread.name` on the wire"
    );
    assert_eq!(
        listed_json.get("ephemeral").and_then(Value::as_bool),
        Some(false),
        "thread/list must serialize `thread.ephemeral` on the wire"
    );

    // Resume should also surface the name.
    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: conversation_id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let resume_result = resume_resp.result.clone();
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_resp)?;
    assert_eq!(resumed.id, conversation_id);
    assert_eq!(resumed.name.as_deref(), Some(new_name));
    let resumed_json = resume_result
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/resume result.thread must be an object");
    assert_eq!(
        resumed_json.get("name").and_then(Value::as_str),
        Some(new_name),
        "thread/resume must serialize `thread.name` on the wire"
    );
    assert_eq!(
        resumed_json.get("ephemeral").and_then(Value::as_bool),
        Some(false),
        "thread/resume must serialize `thread.ephemeral` on the wire"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_preserves_effective_initialization_identity_and_filters_display_items()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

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
    let thread_path = thread.path.clone().expect("thread path");
    assert!(
        thread_path.exists(),
        "fresh thread rollout should be materialized at thread start"
    );
    let fresh = wait_for_initialization_completed_for_thread_read(
        &mut mcp,
        &thread.id,
        None,
        false,
    )
    .await?;
    let mut fresh_effective_context = None;
    for tools_ready in [false, true] {
        let completed_turn_id = if tools_ready {
            Some(send_turn_and_wait_for_thread_read(&mut mcp, &thread.id, "Hello").await?)
        } else {
            None
        };
        let expected = if tools_ready {
            wait_for_initialization_completed_for_thread_read(
                &mut mcp,
                &thread.id,
                Some(fresh.id()),
                true,
            )
            .await?
        } else {
            fresh.clone()
        };
        assert_initialization_notification(&fresh, &expected, tools_ready);
        let read_id = mcp
            .send_thread_read_request(ThreadReadParams {
                thread_id: thread.id.clone(),
                include_turns: true,
            })
            .await?;
        let read_resp: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
        )
        .await??;
        let ThreadReadResponse {
            thread: read_thread,
            effective_init_context,
            ..
        } = to_response::<ThreadReadResponse>(read_resp)?;
        assert_eq!(read_thread.id, thread.id);
        let effective = effective_init_context.expect("durable effective initialization identity");
        assert_eq!(effective.id, fresh.id());
        assert!(!effective.effective_from_turn_id.is_empty());
        if tools_ready {
            assert_eq!(Some(&effective), fresh_effective_context.as_ref());
        } else {
            fresh_effective_context = Some(effective);
        }
        assert_initialization_display_turns(&read_thread.turns, completed_turn_id.as_deref());
    }

    Ok(())
}

#[tokio::test]
async fn thread_read_after_auto_compaction_preserves_init_context_without_dup_live_assistant_items()
-> Result<()> {
    const ROLE_BODY: &str = "ROLE_COMPACT_AGENT_MD_UNIQUE_INSTRUCTION";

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
        /*auto_compact_token_limit*/ 1_000,
        /*requires_openai_auth*/ None,
        "mock_provider",
        "Summarize the conversation.",
    )?;
    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    let agents_dir = project_config_dir.join("agents");
    std::fs::create_dir_all(&agents_dir)?;
    std::fs::write(
        agents_dir.join("compact-role.agent.md"),
        format!(
            r#"---
name: compact-role
description: Compact role fixture.
---

{ROLE_BODY}
"#
        ),
    )?;
    let instruction_dir = workspace.path().join("instructions");
    std::fs::create_dir_all(&instruction_dir)?;
    std::fs::write(
        instruction_dir.join("project-understanding.md"),
        "# Project Understanding\nPersisted init context should survive compaction.",
    )?;
    std::fs::write(
        instruction_dir.join("user-preferences.md"),
        "# User Preferences\nNever duplicate live assistant output after restoring Init Context.",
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

    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            environments: Some(Vec::new()),
            agent_type: Some("compact-role".to_string()),
            ..Default::default()
        })
        .await?;
    let start_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_resp)?;
    let thread_id = thread.id.clone();

    for message in ["first", "second", "third"] {
        send_turn_and_wait_for_thread_read(&mut mcp, &thread.id, message).await?;
    }
    let compact_started = wait_for_context_compaction_started_for_thread_read(&mut mcp).await?;
    let compact_completed = wait_for_context_compaction_completed_for_thread_read(&mut mcp).await?;
    let ThreadItem::ContextCompaction {
        id: started_compact_id,
        summary: started_summary,
    } = compact_started.item
    else {
        unreachable!("compaction start helper returned a non-compaction item");
    };
    let ThreadItem::ContextCompaction {
        id: completed_compact_id,
        summary: completed_summary,
    } = compact_completed.item
    else {
        unreachable!("compaction completion helper returned a non-compaction item");
    };
    assert_eq!(started_compact_id, completed_compact_id);
    assert_eq!(started_summary, None);
    assert_eq!(completed_summary.as_deref(), Some("LOCAL_SUMMARY"));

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

    let compact_items = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, summary } => {
                Some((id.as_str(), summary.as_deref()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        compact_items,
        vec![(completed_compact_id.as_str(), None)],
        "thread/read should preserve the completed typed compact item exactly once"
    );
    let display_item_ids = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
        .collect::<Vec<_>>();
    let marker_index = display_item_ids
        .iter()
        .position(|id| *id == completed_compact_id.as_str())
        .expect("live compact marker");
    let expected_summary_id = format!("{completed_compact_id}:summary");
    assert_eq!(
        display_item_ids.get(marker_index + 1).copied(),
        Some(expected_summary_id.as_str()),
        "live thread/read should keep the typed summary immediately after its marker"
    );
    assert_eq!(
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(|item| matches!(
                item,
                ThreadItem::AgentMessage { id, text, .. }
                    if id == &format!("{completed_compact_id}:summary")
                        && text == "LOCAL_SUMMARY"
            ))
            .count(),
        1,
        "thread/read should project exactly one canonical compact summary message"
    );
    assert_eq!(
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(|item| matches!(
                item,
                ThreadItem::AgentMessage { text, .. } if text == "LOCAL_SUMMARY"
            ))
            .count(),
        1,
        "auto compact summary must not also appear as a synthetic agent message"
    );

    assert!(
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .any(|item| matches!(item, ThreadItem::InjectedContext { .. })),
        "thread/read should preserve an injected init context item after compaction, got {:?}",
        thread_visible_texts(&thread)
    );
    assert!(
        thread_visible_texts(&thread)
            .iter()
            .any(|text| text.contains(ROLE_BODY)),
        "thread/read should preserve agent role body in injected init context after compaction, got {:?}",
        thread_visible_texts(&thread)
    );

    let final_reply_count = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter(
            |item| matches!(item, ThreadItem::AgentMessage { text, .. } if text == "FINAL_REPLY"),
        )
        .count();
    assert_eq!(final_reply_count, 1);

    let live_tools = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind:
                    Some(
                        protocol::items::InjectedContextKind::InitializationTools
                        | protocol::items::InjectedContextKind::CompactionTools,
                    ),
                sections,
                ..
            } => Some((id.clone(), sections.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        live_tools.len(),
        1,
        "loaded thread/read should expose exactly one canonical typed Tools fact"
    );

    drop(mcp);
    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let cold_thread = read_thread(&mut restarted, &thread_id, /*include_turns*/ true).await?;
    let cold_tools = cold_thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind:
                    Some(
                        protocol::items::InjectedContextKind::InitializationTools
                        | protocol::items::InjectedContextKind::CompactionTools,
                    ),
                sections,
                ..
            } => Some((id.clone(), sections.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        cold_tools, live_tools,
        "cold restart-equivalent thread/read must preserve the canonical Tools id and payload"
    );

    Ok(())
}

#[tokio::test]
async fn thread_turns_list_filters_initialization_but_preserves_completed_user_turn() -> Result<()>
{
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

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
    let thread_path = thread.path.clone().expect("thread path");
    assert!(
        thread_path.exists(),
        "fresh thread rollout should be materialized at thread start"
    );
    let fresh = wait_for_initialization_completed_for_thread_read(
        &mut mcp,
        &thread.id,
        None,
        false,
    )
    .await?;
    for tools_ready in [false, true] {
        let completed_turn_id = if tools_ready {
            Some(send_turn_and_wait_for_thread_read(&mut mcp, &thread.id, "Hello").await?)
        } else {
            None
        };
        let expected = if tools_ready {
            wait_for_initialization_completed_for_thread_read(
                &mut mcp,
                &thread.id,
                Some(fresh.id()),
                true,
            )
            .await?
        } else {
            fresh.clone()
        };
        assert_initialization_notification(&fresh, &expected, tools_ready);
        let read_id = mcp
            .send_thread_turns_list_request(ThreadTurnsListParams {
                thread_id: thread.id.clone(),
                cursor: None,
                limit: None,
                sort_direction: None,
                items_view: Some(TurnItemsView::Full),
            })
            .await?;
        let read_resp: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
        )
        .await??;
        let ThreadTurnsListResponse { data, .. } = to_response::<ThreadTurnsListResponse>(read_resp)?;

        assert_initialization_display_turns(&data, completed_turn_id.as_deref());
    }

    Ok(())
}

#[tokio::test]
async fn thread_turns_items_list_returns_unsupported() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let read_id = mcp
        .send_thread_turns_items_list_request(ThreadTurnsItemsListParams {
            thread_id: "thr_123".to_string(),
            turn_id: "turn_456".to_string(),
            cursor: None,
            limit: None,
            sort_direction: None,
        })
        .await?;
    let read_err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(read_id)),
    )
    .await??;

    assert_eq!(read_err.error.code, -32601);
    assert_eq!(
        read_err.error.message,
        "thread/turns/items/list is not supported yet"
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_reports_system_error_idle_flag_after_failed_turn() -> Result<()> {
    let server = responses::start_mock_server().await;
    let _response_mock = responses::mount_sse_once(
        &server,
        responses::sse_failed("resp-1", "server_error", "simulated failure"),
    )
    .await;
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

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

    let turn_start_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![UserInput::Text {
                text: "fail this turn".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_start_response)?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("error"),
    )
    .await??;

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id,
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_resp)?;

    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::system_error(None),
    );

    Ok(())
}

#[tokio::test]
async fn thread_read_without_turns_reports_active_loaded_turn() -> Result<()> {
    let (complete_turn_tx, complete_turn_rx) = tokio::sync::oneshot::channel();
    let (server, mut completions) = start_streaming_sse_server(vec![vec![
        StreamingSseChunk {
            gate: None,
            body: responses::sse(vec![responses::ev_response_created("resp-1")]),
        },
        StreamingSseChunk {
            gate: Some(complete_turn_rx),
            body: responses::sse(vec![responses::ev_completed("resp-1")]),
        },
    ]])
    .await;
    let response_completed = completions.remove(0);
    let codex_home = TempDir::new()?;
    create_config_toml(codex_home.path(), server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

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

    let turn_start_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![UserInput::Text {
                text: "keep this turn running".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_start_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response::<TurnStartResponse>(turn_start_response)?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/started"),
    )
    .await??;

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id,
            include_turns: false,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread,
        effective_init_context,
        ..
    } = to_response::<ThreadReadResponse>(read_resp)?;

    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        }
    );
    assert_eq!(thread.turns, Vec::new());
    let effective_init_context =
        effective_init_context.expect("running turn should expose its effective init context");
    assert!(!effective_init_context.id.is_empty());
    assert!(!effective_init_context.effective_from_turn_id.is_empty());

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
    let with_turns = to_response::<ThreadReadResponse>(read_resp)?;
    assert_eq!(with_turns.thread.id, thread.id);
    assert!(!with_turns.thread.turns.is_empty());
    assert_eq!(with_turns.thread.lifecycle_status, thread.lifecycle_status);
    assert_eq!(with_turns.effective_init_context, Some(effective_init_context));

    let _ = complete_turn_tx.send(());
    timeout(DEFAULT_READ_TIMEOUT, response_completed).await??;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("turn/completed"),
    )
    .await??;
    server.shutdown().await;

    Ok(())
}

fn append_user_message(path: &Path, timestamp: &str, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    writeln!(
        file,
        "{}",
        json!({
            "timestamp": timestamp,
            "type":"event_msg",
            "payload": {
                "type":"user_message",
                "message": text,
                "text_elements": [],
                "local_images": []
            }
        })
    )
}

fn append_agent_message(path: &Path, timestamp: &str, text: &str) -> anyhow::Result<()> {
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    writeln!(
        file,
        "{}",
        json!({
            "timestamp": timestamp,
            "type": "event_msg",
            "payload": serde_json::to_value(EventMsg::AgentMessage(AgentMessageEvent {
                message: text.to_string(),
                phase: None,
                memory_citation: None,
            }))?,
        })
    )?;
    Ok(())
}

fn append_thread_rollback(path: &Path, timestamp: &str, num_turns: u32) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    writeln!(
        file,
        "{}",
        json!({
            "timestamp": timestamp,
            "type":"event_msg",
            "payload": {
                "type":"thread_rolled_back",
                "num_turns": num_turns
            }
        })
    )
}

async fn read_single_turn_items_view(
    mcp: &mut McpProcess,
    thread_id: &str,
    items_view: Option<TurnItemsView>,
) -> anyhow::Result<app_server_protocol::Turn> {
    let read_id = mcp
        .send_thread_turns_list_request(ThreadTurnsListParams {
            thread_id: thread_id.to_string(),
            cursor: None,
            limit: Some(10),
            sort_direction: Some(SortDirection::Asc),
            items_view,
        })
        .await?;
    let read_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadTurnsListResponse { mut data, .. } =
        to_response::<ThreadTurnsListResponse>(read_resp)?;
    assert_eq!(data.len(), 1);
    Ok(data.remove(0))
}

fn turn_user_texts(turns: &[app_server_protocol::Turn]) -> Vec<&str> {
    turns
        .iter()
        .filter_map(|turn| match turn.items.first()? {
            ThreadItem::UserMessage { content, .. } => match content.first()? {
                UserInput::Text { text, .. } => Some(text.as_str()),
                UserInput::Image { .. }
                | UserInput::LocalImage { .. }
                | UserInput::Skill { .. }
                | UserInput::Mention { .. }
                | UserInput::ConversationAnnotation { .. } => None,
            },
            _ => None,
        })
        .collect()
}

fn turn_agent_texts(turns: &[app_server_protocol::Turn]) -> Vec<&str> {
    turns
        .iter()
        .flat_map(|turn| &turn.items)
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

struct InMemoryThreadStoreId {
    store_id: String,
}

impl Drop for InMemoryThreadStoreId {
    fn drop(&mut self) {
        InMemoryThreadStore::remove_id(&self.store_id);
    }
}

async fn seed_pathless_store_thread(
    store: &InMemoryThreadStore,
    thread_id: protocol::ThreadId,
) -> Result<()> {
    store
        .create_thread(CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: ProtocolSessionSource::Cli,
            thread_source: None,
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: ThreadPersistenceMetadata {
                cwd: None,
                model_provider: "test-provider".to_string(),
                memory_mode: ThreadMemoryMode::Disabled,
                root_agent_role: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: ThreadEventPersistenceMode::default(),
        })
        .await?;
    store
        .append_items(AppendThreadItemsParams {
            thread_id,
            items: store_history_items(),
        })
        .await?;
    store
        .update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                name: Some(Some("named pathless thread".to_string())),
                ..Default::default()
            },
            include_archived: true,
        })
        .await?;
    Ok(())
}

async fn seed_external_root_store_thread(
    store: &InMemoryThreadStore,
    thread_id: protocol::ThreadId,
    cwd: &Path,
    mut items: Vec<RolloutItem>,
) -> Result<()> {
    store
        .create_thread(CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: ProtocolSessionSource::VSCode,
            thread_source: Some(protocol::protocol::ThreadSource::User),
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: ThreadPersistenceMetadata {
                cwd: Some(cwd.to_path_buf()),
                model_provider: "claude_cli".to_string(),
                memory_mode: ThreadMemoryMode::Disabled,
                root_agent_role: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: ThreadEventPersistenceMode::default(),
        })
        .await?;
    store
        .update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                model_provider: Some("claude_cli".to_string()),
                model: Some("stored-external-model".to_string()),
                reasoning_effort: Some(ReasoningEffort::High),
                source: Some(ProtocolSessionSource::VSCode),
                thread_source: Some(Some(protocol::protocol::ThreadSource::User)),
                cwd: Some(cwd.to_path_buf()),
                approval_mode: Some(AskForApproval::Never),
                sandbox_policy: Some(SandboxPolicy::DangerFullAccess),
                ..Default::default()
            },
            include_archived: true,
        })
        .await?;
    let mut history = store_history_items();
    history.append(&mut items);
    store
        .append_items(AppendThreadItemsParams {
            thread_id,
            items: history,
        })
        .await?;
    Ok(())
}

fn store_history_items() -> Vec<RolloutItem> {
    vec![RolloutItem::EventMsg(EventMsg::UserMessage(
        UserMessageEvent {
            message: "history from store".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        },
    ))]
}

fn create_external_root_rollout_with_subscription(
    codex_home: &Path,
    filename_ts: &str,
    meta_rfc3339: &str,
    model_provider: &str,
    external_reconnect: Option<ExternalReconnectDescriptor>,
) -> Result<String> {
    let uuid = Uuid::new_v4();
    let thread_id = protocol::ThreadId::from_string(&uuid.to_string())?;
    let file_path = rollout_path(codex_home, filename_ts, &uuid.to_string());
    let dir = file_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing rollout parent directory"))?;
    std::fs::create_dir_all(dir)?;

    let meta = SessionMeta {
        id: thread_id,
        forked_from_id: None,
        timestamp: meta_rfc3339.to_string(),
        cwd: codex_home.to_path_buf(),
        originator: "codex".to_string(),
        cli_version: "0.0.0".to_string(),
        source: ProtocolSessionSource::VSCode,
        thread_source: Some(protocol::protocol::ThreadSource::User),
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        agent_path: None,
        model_provider: Some(model_provider.to_string()),
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: Some(vec![PersistedSubscription::EventCommand {
            subscription_id: "sub-command".to_string(),
            command: "printf subscription".to_string(),
            cwd: None,
            label: Some("subscription".to_string()),
        }]),
        external_reconnect,
    };
    let meta_payload = serde_json::to_value(SessionMetaLine { meta, git: None })?;
    let user_payload = serde_json::to_value(EventMsg::UserMessage(UserMessageEvent {
        message: "history from store".to_string(),
        images: None,
        local_images: Vec::new(),
        skills: Vec::new(),
        text_elements: Vec::new(),
    }))?;
    let lines = [
        json!({
            "timestamp": meta_rfc3339,
            "type": "session_meta",
            "payload": meta_payload,
        })
        .to_string(),
        json!({
            "timestamp": meta_rfc3339,
            "type": "event_msg",
            "payload": user_payload,
        })
        .to_string(),
    ];
    std::fs::write(file_path, lines.join("\n") + "\n")?;
    Ok(uuid.to_string())
}

fn append_schedule_subscription_snapshot(
    codex_home: &Path,
    filename_ts: &str,
    meta_rfc3339: &str,
    thread_id: &str,
) -> Result<()> {
    let thread_id = protocol::ThreadId::from_string(thread_id)?;
    let file_path = rollout_path(codex_home, filename_ts, &thread_id.to_string());
    let meta = SessionMeta {
        id: thread_id,
        forked_from_id: None,
        timestamp: meta_rfc3339.to_string(),
        cwd: PathBuf::from("/"),
        originator: "codex".to_string(),
        cli_version: "0.0.0".to_string(),
        source: ProtocolSessionSource::Cli,
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        agent_path: None,
        model_provider: Some("mock_provider".to_string()),
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: Some(vec![PersistedSubscription::Schedule {
            subscription_id: "sub-schedule".to_string(),
            schedule: ScheduleSpec::EveryInterval {
                interval_ms: 60_000,
            },
            label: Some("standup".to_string()),
            message: Some("Run standup checks".to_string()),
        }]),
        external_reconnect: None,
    };
    let line = json!({
        "timestamp": meta_rfc3339,
        "type": "session_meta",
        "payload": serde_json::to_value(SessionMetaLine { meta, git: None })?,
    })
    .to_string();
    let mut file = std::fs::OpenOptions::new().append(true).open(file_path)?;
    writeln!(file, "{line}")?;
    Ok(())
}

fn append_compacted_item(
    codex_home: &Path,
    filename_ts: &str,
    meta_rfc3339: &str,
    thread_id: &str,
) -> Result<()> {
    let thread_id = protocol::ThreadId::from_string(thread_id)?;
    let file_path = rollout_path(codex_home, filename_ts, &thread_id.to_string());
    let line = serde_json::to_string(&RolloutLine {
        timestamp: meta_rfc3339.to_string(),
        item: RolloutItem::Compacted(CompactedItem {
            message: "old display history compacted".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
    })?;
    let mut file = std::fs::OpenOptions::new().append(true).open(file_path)?;
    writeln!(file, "{line}")?;
    Ok(())
}

fn append_cold_compaction_items(
    codex_home: &Path,
    filename_ts: &str,
    meta_rfc3339: &str,
    thread_id: &str,
    turn_id: &str,
    compact_id: &str,
    summary: &str,
) -> Result<()> {
    let thread_id = protocol::ThreadId::from_string(thread_id)?;
    let file_path = rollout_path(codex_home, filename_ts, &thread_id.to_string());
    let items = [
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.to_string(),
            item: CoreTurnItem::AgentMessage(CoreAgentMessageItem {
                id: format!("{compact_id}:summary"),
                content: vec![CoreAgentMessageContent::Text {
                    text: summary.to_string(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: summary.to_string(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::Compacted(CompactedItem {
            message: summary.to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.to_string(),
            item: CoreTurnItem::ContextCompaction(CoreContextCompactionItem {
                id: compact_id.to_string(),
                summary: Some(summary.to_string()),
                replacement_history: Vec::new(),
            }),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: turn_id.to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];
    let mut file = std::fs::OpenOptions::new().append(true).open(file_path)?;
    for item in items {
        let line = serde_json::to_string(&RolloutLine {
            timestamp: meta_rfc3339.to_string(),
            item,
        })?;
        writeln!(file, "{line}")?;
    }
    Ok(())
}

fn create_config_toml_with_thread_store(codex_home: &Path, store_id: &str) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "never"
sandbox_mode = "read-only"
experimental_thread_store = {{ type = "in_memory", id = "{store_id}" }}

model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "http://127.0.0.1:1/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
"#
        ),
    )
}

fn create_config_toml_with_claude_cli_model_provider(
    codex_home: &Path,
    server_uri: &str,
) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "never"
sandbox_mode = "read-only"

model_provider = "claude_cli"

[model_providers.claude_cli]
name = "Mock Claude CLI provider for startup restore test"
base_url = "{server_uri}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
"#
        ),
    )
}

// Helper to create a config.toml pointing at the mock model server.
fn create_config_toml(codex_home: &Path, server_uri: &str) -> std::io::Result<()> {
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

async fn send_turn_and_wait_for_thread_read(
    mcp: &mut McpProcess,
    thread_id: &str,
    text: &str,
) -> Result<String> {
    let turn_request_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.to_string(),
            input: vec![UserInput::Text {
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
    wait_for_turn_completed_for_thread_read(mcp, thread_id, &turn.id).await?;
    Ok(turn.id)
}

async fn wait_for_turn_completed_for_thread_read(
    mcp: &mut McpProcess,
    thread_id: &str,
    turn_id: &str,
) -> Result<()> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("turn/completed"),
        )
        .await??;
        let completed: TurnCompletedNotification = serde_json::from_value(
            notification
                .params
                .ok_or_else(|| anyhow::anyhow!("turn/completed params missing"))?,
        )?;
        if completed.thread_id == thread_id && completed.turn.id == turn_id {
            return Ok(());
        }
    }
}

async fn wait_for_context_compaction_started_for_thread_read(
    mcp: &mut McpProcess,
) -> Result<ItemStartedNotification> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/started"),
        )
        .await??;
        let started: ItemStartedNotification = serde_json::from_value(
            notification
                .params
                .ok_or_else(|| anyhow::anyhow!("item/started params missing"))?,
        )?;
        if let ThreadItem::ContextCompaction { .. } = started.item {
            return Ok(started);
        }
    }
}

async fn wait_for_context_compaction_completed_for_thread_read(
    mcp: &mut McpProcess,
) -> Result<ItemCompletedNotification> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/completed"),
        )
        .await??;
        let completed: ItemCompletedNotification = serde_json::from_value(
            notification
                .params
                .ok_or_else(|| anyhow::anyhow!("item/completed params missing"))?,
        )?;
        if let ThreadItem::ContextCompaction { .. } = completed.item {
            return Ok(completed);
        }
    }
}

async fn wait_for_initialization_completed_for_thread_read(
    mcp: &mut McpProcess,
    thread_id: &str,
    item_id: Option<&str>,
    tools_ready: bool,
) -> Result<ThreadItem> {
    loop {
        let notification: JSONRPCNotification = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_notification_message("item/completed"),
        )
        .await??;
        let completed: ItemCompletedNotification = serde_json::from_value(
            notification
                .params
                .ok_or_else(|| anyhow::anyhow!("item/completed params missing"))?,
        )?;
        if completed.thread_id == thread_id && matches!(
            &completed.item,
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::Initialization),
                sections,
                ..
            } if item_id.is_none_or(|expected| id == expected)
                && sections.iter().any(|section| section.kind == "tools") == tools_ready
        ) {
            return Ok(completed.item);
        }
    }
}

fn assert_initialization_notification(
    fresh: &ThreadItem,
    expected: &ThreadItem,
    tools_ready: bool,
) {
    let ThreadItem::InjectedContext {
        id, kind, injection_reason, title, sections, ..
    } = expected else { panic!("typed canonical initialization notification required") };
    assert!(!id.is_empty());
    assert_eq!(id, fresh.id());
    assert_eq!(*kind, Some(protocol::items::InjectedContextKind::Initialization));
    assert_eq!(injection_reason.as_deref(), Some("initialization"));
    assert_eq!(title, "Initialization Context");
    let ThreadItem::InjectedContext { sections: fresh_sections, .. } = fresh else {
        unreachable!()
    };
    assert!(!fresh_sections.is_empty());
    assert!(sections.starts_with(fresh_sections), "Tools must preserve original context sections");
    let tools_sections = sections.iter().filter(|section| section.kind == "tools")
        .collect::<Vec<_>>();
    assert_eq!(tools_sections.len(), usize::from(tools_ready));
    if tools_ready {
        let section = tools_sections[0];
        assert_eq!(section.label, "Tools");
        assert_eq!(section.channel.as_deref(), Some("developer"));
        assert_eq!(section.placement.as_deref(), Some("initialContext"));
        assert_eq!(section.order, Some(fresh_sections.len() as u32));
        assert_eq!(section.id.as_deref(),
            Some(format!("{id}:{}", fresh_sections.len()).as_str()));
        let tools: Value = serde_json::from_str(&section.text).expect("complete Tools JSON");
        let tools = tools.as_array().expect("Tools JSON array");
        assert!(!tools.is_empty());
        let Some(protocol::protocol::InitContextStructured::Tools { tools: facts }) =
            section.structured.as_ref() else { panic!("typed structured Tools required") };
        let expected_audits = tools.iter().flat_map(|tool| {
            if tool.get("type").and_then(Value::as_str) == Some("namespace") {
                tool["tools"].as_array().expect("namespace tools array").iter().collect::<Vec<_>>()
            } else { vec![tool] }
        }).collect::<Vec<_>>();
        assert_eq!(facts.iter().map(|fact| &fact.audit_json).collect::<Vec<_>>(), expected_audits);
    }
}

fn assert_initialization_display_turns(turns: &[Turn], completed_turn_id: Option<&str>) {
    assert!(!turns.iter().flat_map(|turn| &turn.items).any(|item| matches!(
        item,
        ThreadItem::InjectedContext {
            kind: Some(protocol::items::InjectedContextKind::Initialization
                | protocol::items::InjectedContextKind::InitializationTools),
            ..
        }
    )), "ordinary initialization must not leak into the display projection");
    let Some(completed_turn_id) = completed_turn_id else {
        assert!(turns.is_empty(), "fresh initialization is not a conversation turn");
        return;
    };
    let completed = turns.iter().filter(|turn| turn.id == completed_turn_id).collect::<Vec<_>>();
    assert_eq!(completed.len(), 1, "the actual user turn must be returned exactly once");
    let turn = completed[0];
    assert_eq!(turn.status, TurnStatus::Completed);
    let user_messages = turn.items.iter().filter_map(|item| match item {
        ThreadItem::UserMessage { content, .. } => Some(content),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(user_messages.len(), 1);
    assert_eq!(serde_json::to_value(user_messages[0]).unwrap(),
        serde_json::to_value(vec![UserInput::Text {
            text: "Hello".to_string(),
            text_elements: Vec::new(),
        }]).unwrap());
    let assistant_messages = turn.items.iter().filter_map(|item| match item {
        ThreadItem::AgentMessage { text, .. } => Some(text.as_str()),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(assistant_messages, vec!["Done"]);
}

fn thread_visible_texts(thread: &app_server_protocol::Thread) -> Vec<String> {
    thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .flat_map(|item| match item {
            ThreadItem::InjectedContext { sections, .. } => sections
                .iter()
                .map(|section| section.text.clone())
                .collect::<Vec<_>>(),
            ThreadItem::UserMessage { content, .. } => content
                .iter()
                .filter_map(|input| match input {
                    UserInput::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            ThreadItem::AgentMessage { text, .. } => vec![text.clone()],
            _ => Vec::new(),
        })
        .collect()
}
