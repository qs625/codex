use anyhow::Result;
use app_server_protocol::AskForApproval;
use app_server_protocol::DeprecationNoticeNotification;
use app_server_protocol::ItemCompletedNotification;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::McpServerStartupState;
use app_server_protocol::McpServerStatusUpdatedNotification;
use app_server_protocol::RequestId;
use app_server_protocol::SandboxMode;
use app_server_protocol::ServerNotification;
use app_server_protocol::SystemThreadKind;
use app_server_protocol::Thread;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadMode;
use app_server_protocol::ThreadNameUpdatedNotification;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadResumeParams;
use app_server_protocol::ThreadResumeResponse;
use app_server_protocol::ThreadRunConfigSetResponse;
use app_server_protocol::ThreadSource;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadStartedNotification;
use app_server_protocol::ThreadStatusChangedNotification;
use app_server_protocol::Turn;
use app_server_protocol::TurnEnvironmentParams;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput as V2UserInput;
use app_test_support::ChatGptAuthFixture;
use app_test_support::McpProcess;
use app_test_support::PathBufExt;
use app_test_support::create_fake_rollout;
use app_test_support::create_mock_responses_server_repeating_assistant;
use app_test_support::rollout_path;
use app_test_support::to_response;
use app_test_support::write_chatgpt_auth;
use codex_exec_server::LOCAL_FS;
use codex_git_info::resolve_root_git_project_for_trust;
use codex_login::REFRESH_TOKEN_URL_OVERRIDE_ENV_VAR;
use codex_utils_absolute_path::AbsolutePathBuf;
use config_service::loader::project_trust_key;
use config_service::types::AuthCredentialsStoreMode;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::config_types::TrustLevel;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::SessionSource as ProtocolSessionSource;
use protocol::protocol::ThreadRunConfig;
use protocol::protocol::ThreadSource as ProtocolThreadSource;
use serde_json::Value;
use serde_json::json;
use state::StateRuntime;
use state::ThreadMetadataBuilder;
use std::path::Path;
use std::path::PathBuf;
use tempfile::TempDir;
use thread_service::config::set_project_trust_level;
use thread_store_api::normalize_chat_thread_title;
use tokio::time::timeout;
use wiremock::Mock;
use wiremock::MockServer;
use wiremock::ResponseTemplate;
use wiremock::matchers::method;
use wiremock::matchers::path;

use super::analytics::assert_basic_thread_initialized_event;
use super::analytics::mount_analytics_capture;
use super::analytics::thread_initialized_event;
use super::analytics::wait_for_analytics_payload;

const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const INVALID_REQUEST_ERROR_CODE: i64 = -32600;

fn thread_list_params(use_state_db_only: bool) -> ThreadListParams {
    ThreadListParams {
        include_restart_recovery: None,
        cursor: None,
        limit: None,
        sort_key: None,
        sort_direction: None,
        model_providers: None,
        source_kinds: None,
        archived: None,
        cwd: None,
        use_state_db_only,
        search_term: None,
    }
}

#[tokio::test]
async fn thread_run_config_survives_full_app_server_restart_and_drives_next_turn() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("initial-model".to_string()),
            model_provider: Some("mock_provider".to_string()),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: Some(Some("priority".to_string())),
            ..Default::default()
        })
        .await?;
    let start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_response)?;

    let committed = ThreadRunConfig {
        model: "persisted-model".to_string(),
        model_provider: "mock_provider".to_string(),
        reasoning_effort: None,
        service_tier: None,
    };
    let set_id = mcp
        .send_raw_request(
            "thread/runConfig/set",
            Some(json!({
                "threadId": thread.id,
                "runConfig": committed,
            })),
        )
        .await?;
    let set_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(set_id)),
    )
    .await??;
    let set = to_response::<ThreadRunConfigSetResponse>(set_response)?;
    assert_eq!(set.run_config, committed);

    // Simulate a failed/stale SQLite projection after the rollout fact has
    // committed. Both the live read and the cold restart must still use the
    // rollout fact as the single authority.
    let stale_projection = ThreadRunConfig {
        model: "initial-model".to_string(),
        model_provider: "mock_provider".to_string(),
        reasoning_effort: Some(ReasoningEffort::Low),
        service_tier: Some("priority".to_string()),
    };
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".to_string()).await?;
    let thread_id = ThreadId::from_string(&thread.id)?;
    let mut stale_metadata = state_db
        .get_thread(thread_id)
        .await?
        .expect("thread metadata should exist");
    stale_metadata.run_config = Some(stale_projection.clone());
    stale_metadata.model = Some(stale_projection.model.clone());
    stale_metadata.model_provider = stale_projection.model_provider.clone();
    stale_metadata.reasoning_effort = stale_projection.reasoning_effort;
    state_db.upsert_thread(&stale_metadata).await?;
    assert_eq!(
        state_db
            .get_thread(thread_id)
            .await?
            .and_then(|metadata| metadata.run_config),
        Some(stale_projection)
    );

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let read = to_response::<ThreadReadResponse>(read_response)?;
    assert_eq!(read.run_config.as_ref(), Some(&committed));

    drop(mcp);

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let cold_read_id = restarted
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let cold_read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(cold_read_id)),
    )
    .await??;
    let cold_read = to_response::<ThreadReadResponse>(cold_read_response)?;
    assert_eq!(cold_read.run_config.as_ref(), Some(&committed));

    let turn_id = restarted
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "use the restored run config".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(turn_id)),
    )
    .await??;
    timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_notification_message("turn/completed"),
    )
    .await??;

    let request = server
        .received_requests()
        .await
        .expect("read model requests")
        .into_iter()
        .find(|request| request.url.path().ends_with("/responses"))
        .expect("next turn should issue a model request");
    let body: Value = serde_json::from_slice(&request.body)?;
    assert_eq!(body["model"], json!("persisted-model"));
    assert!(
        matches!(body.pointer("/reasoning/effort"), None | Some(Value::Null)),
        "explicit provider-default reasoning effort must not revive the pre-Apply low effort"
    );
    assert!(
        !body
            .as_object()
            .expect("model request should be an object")
            .contains_key("service_tier"),
        "explicit provider-default service tier must not revive the pre-Apply priority tier"
    );

    let after_turn_read_id = restarted
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id,
            include_turns: false,
        })
        .await?;
    let after_turn_read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(after_turn_read_id)),
    )
    .await??;
    let after_turn_read = to_response::<ThreadReadResponse>(after_turn_read_response)?;
    assert_eq!(after_turn_read.run_config.as_ref(), Some(&committed));

    Ok(())
}

#[tokio::test]
async fn legacy_state_run_config_survives_full_app_server_restart() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("legacy-model".to_string()),
            model_provider: Some("mock_provider".to_string()),
            reasoning_effort: Some(ReasoningEffort::Low),
            ..Default::default()
        })
        .await?;
    let start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_response)?;
    drop(mcp);

    // Simulate a thread last used by a release that projected its live run
    // configuration to SQLite but did not append ThreadRunConfigUpdated.
    let legacy_run_config = ThreadRunConfig {
        model: "legacy-model".to_string(),
        model_provider: "mock_provider".to_string(),
        reasoning_effort: Some(ReasoningEffort::Low),
        service_tier: Some("priority".to_string()),
    };
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let thread_id = ThreadId::from_string(&thread.id)?;
    let mut metadata = state_db
        .get_thread(thread_id)
        .await?
        .expect("thread metadata should exist");
    metadata.run_config = Some(legacy_run_config.clone());
    metadata.model = Some(legacy_run_config.model.clone());
    metadata.model_provider = legacy_run_config.model_provider.clone();
    metadata.reasoning_effort = legacy_run_config.reasoning_effort;
    state_db.upsert_thread(&metadata).await?;

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let cold_read_id = restarted
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let cold_read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(cold_read_id)),
    )
    .await??;
    let cold_read = to_response::<ThreadReadResponse>(cold_read_response)?;
    assert_eq!(
        cold_read.run_config.as_ref(),
        Some(&legacy_run_config),
        "thread/read must hydrate a legacy atomic state projection when history has no newer fact"
    );

    Ok(())
}

fn write_workflow(root: &Path, id: &str, description: &str) -> Result<()> {
    let workflow_dir = root.join(id);
    std::fs::create_dir_all(&workflow_dir)?;
    std::fs::write(workflow_dir.join("workflow.ts"), "export default {};")?;
    std::fs::write(
        workflow_dir.join("WORKFLOW.md"),
        format!(
            r#"---
id: {id}
name: Feature Development
description: {description}
entry: workflow.ts
when_to_use:
  - feature work
inputs:
  objective:
    type: string
    description: Goal
---
Use this workflow when feature work needs a structured process.
"#
        ),
    )?;
    Ok(())
}

fn write_fake_claude_cli(bin_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(bin_dir)?;
    let fake_claude = bin_dir.join("claude");
    std::fs::write(
        &fake_claude,
        "#!/bin/sh\n# Test double for hidden external root start wiring.\nwhile true; do sleep 0.1; done\n",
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

fn write_fake_codex_cli(bin_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(bin_dir)?;
    let fake_codex = bin_dir.join("codex");
    std::fs::write(
        &fake_codex,
        "#!/bin/sh\n# Test double for hidden external root codex_cli start wiring.\nsleep 30\n",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&fake_codex)?.permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&fake_codex, permissions)?;
    }
    Ok(())
}

fn prepend_path_env(path: &Path) -> Result<String> {
    let original_path = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(path.to_path_buf()).chain(std::env::split_paths(&original_path));
    Ok(std::env::join_paths(paths)?.to_string_lossy().into_owned())
}

async fn wait_for_startup_injected_context_completed(
    mcp: &mut McpProcess,
    thread_id: &str,
) -> Result<ItemCompletedNotification> {
    loop {
        let message = match timeout(DEFAULT_READ_TIMEOUT, mcp.read_next_message()).await {
            Ok(result) => result?,
            Err(_) => {
                anyhow::bail!("thread/start should replay Init Context as live item/completed")
            }
        };
        if is_injected_context_item_completed_for_thread(&message, thread_id) {
            let JSONRPCMessage::Notification(notification) = message else {
                unreachable!(
                    "is_injected_context_item_completed_for_thread only matches notifications"
                );
            };
            return Ok(serde_json::from_value(
                notification
                    .params
                    .expect("item/completed params should be present"),
            )?);
        }
    }
}

fn is_injected_context_item_completed_for_thread(
    message: &JSONRPCMessage,
    thread_id: &str,
) -> bool {
    let JSONRPCMessage::Notification(notification) = message else {
        return false;
    };
    if notification.method != "item/completed" {
        return false;
    }
    let Some(params) = notification.params.as_ref() else {
        return false;
    };
    params.get("threadId").and_then(Value::as_str) == Some(thread_id)
        && params
            .get("item")
            .and_then(|item| item.get("type"))
            .and_then(Value::as_str)
            == Some("injectedContext")
}

async fn assert_startup_injected_context_replayed_if_present(
    mcp: &mut McpProcess,
    thread: &Thread,
) -> Result<()> {
    if thread
        .turns
        .iter()
        .flat_map(|turn| &turn.items)
        .any(|item| matches!(item, ThreadItem::InjectedContext { .. }))
    {
        let completed = wait_for_startup_injected_context_completed(mcp, &thread.id).await?;
        assert_completed_init_context_item(
            completed,
            &thread.id,
            "startup item/completed notification",
        );
    }
    Ok(())
}

fn assert_single_completed_init_context_turn(turns: &[Turn], context: &str) {
    let mut injected_context_count = 0;
    let mut init_context_text = String::new();
    for turn in turns {
        for item in &turn.items {
            if let ThreadItem::InjectedContext {
                title, sections, ..
            } = item
            {
                injected_context_count += 1;
                assert_eq!(title, "Init Context", "{context}");
                assert_eq!(turn.status, TurnStatus::Completed, "{context}");
                for section in sections {
                    init_context_text.push_str(&section.text);
                    init_context_text.push('\n');
                }
            }
        }
    }
    assert_eq!(
        injected_context_count, 1,
        "{context} should include exactly one Init Context display item"
    );
    for expected in [
        "<external_agent_tools>",
        "独立的外部 CLI agent 协作总线",
        "模型 API tool config",
        "spawn_external_agent",
        "followup_external_task",
        "poll_external_event",
        "list_external_agents",
        "close_external_agent",
        "\"parameters\"",
        "\"provider\"",
    ] {
        assert!(
            init_context_text.contains(expected),
            "{context} should include external agent tool spec text {expected}, got {init_context_text}"
        );
    }
    for unexpected in [
        "<model_visible_tools>",
        "\"name\": \"exec_command\"",
        "\"name\": \"apply_patch\"",
        "\"name\": \"spawn_agent\"",
        "\"name\": \"followup_task\"",
        "\"name\": \"poll_event\"",
    ] {
        assert!(
            !init_context_text.contains(unexpected),
            "{context} should not include native/model-visible tool spec text {unexpected}, got {init_context_text}"
        );
    }
}

fn assert_single_completed_external_init_context_turn(
    turns: &[Turn],
    agent_path: &str,
    agent_role: &str,
    context: &str,
) {
    let mut injected_context_count = 0;
    let mut init_context_text = String::new();
    for turn in turns {
        for item in &turn.items {
            if let ThreadItem::InjectedContext {
                title,
                preview,
                sections,
                ..
            } = item
            {
                injected_context_count += 1;
                assert_eq!(title, "Init Context", "{context}");
                assert_eq!(
                    preview, "External provider initialization context",
                    "{context}"
                );
                assert_eq!(turn.status, TurnStatus::Completed, "{context}");
                for section in sections {
                    init_context_text.push_str(&section.text);
                    init_context_text.push('\n');
                }
            }
        }
    }
    assert_eq!(
        injected_context_count, 1,
        "{context} should include exactly one external Init Context display item"
    );
    for expected in [
        "spawn_external_agent".to_string(),
        "followup_external_task".to_string(),
        "poll_external_event".to_string(),
        "external_tool_call".to_string(),
        "Current external agent metadata".to_string(),
        format!("agent_path: {agent_path}"),
        format!("agent_role: {agent_role}"),
    ] {
        assert!(
            init_context_text.contains(&expected),
            "{context} should include external init context text {expected}, got {init_context_text}"
        );
    }
    assert!(
        !init_context_text.contains("Original task:"),
        "{context} should not include a concrete user task before first input"
    );
}

fn assert_completed_init_context_item(
    completed: ItemCompletedNotification,
    thread_id: &str,
    context: &str,
) {
    assert_eq!(completed.thread_id, thread_id, "{context}");
    let turn = Turn {
        id: completed.turn_id,
        items: vec![completed.item],
        items_view: app_server_protocol::TurnItemsView::Full,
        status: TurnStatus::Completed,
        error: None,
        started_at: None,
        completed_at: Some(completed.completed_at_ms / 1000),
        duration_ms: None,
    };
    assert_single_completed_init_context_turn(&[turn], context);
}

fn assert_completed_external_init_context_item(
    completed: ItemCompletedNotification,
    thread_id: &str,
    agent_path: &str,
    agent_role: &str,
    context: &str,
) {
    assert_eq!(completed.thread_id, thread_id, "{context}");
    let turn = Turn {
        id: completed.turn_id,
        items: vec![completed.item],
        items_view: app_server_protocol::TurnItemsView::Full,
        status: TurnStatus::Completed,
        error: None,
        started_at: None,
        completed_at: Some(completed.completed_at_ms / 1000),
        duration_ms: None,
    };
    assert_single_completed_external_init_context_turn(&[turn], agent_path, agent_role, context);
}

#[tokio::test]
async fn thread_start_deprecates_persist_extended_history_true() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            persist_extended_history: true,
            ..Default::default()
        })
        .await?;

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("deprecationNotice"),
    )
    .await??;
    let notice: DeprecationNoticeNotification = serde_json::from_value(
        notification
            .params
            .expect("deprecationNotice params should be present"),
    )?;
    assert_eq!(
        notice.summary,
        "persistExtendedHistory is deprecated and ignored"
    );

    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;

    Ok(())
}

#[tokio::test]
async fn thread_start_accepts_native_thread_provider_and_rejects_unknown_provider() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let native_req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("native".to_string()),
            ..Default::default()
        })
        .await?;
    let native_response = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(native_req_id)),
    )
    .await??;
    let _native_started: ThreadStartResponse = to_response(native_response)?;

    let unknown_req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("unknown_provider".to_string()),
            ..Default::default()
        })
        .await?;
    let unknown_error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(unknown_req_id)),
    )
    .await??;
    assert_eq!(unknown_error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(
        unknown_error
            .error
            .message
            .contains("unknown thread provider 'unknown_provider' for thread/start")
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_accepts_hidden_external_root_provider_and_emits_started() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_claude_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("claude_cli".to_string()),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse {
        thread,
        model_provider,
        cwd,
        ..
    } = to_response::<ThreadStartResponse>(response)?;
    assert!(!thread.id.is_empty(), "thread id should not be empty");
    assert!(
        !thread.session_id.is_empty(),
        "session id should not be empty"
    );
    assert_eq!(model_provider, "claude_cli");
    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role, None);
    assert_eq!(cwd.as_path(), codex_home.path());
    assert_eq!(thread.cwd.as_path(), codex_home.path());
    assert_single_completed_external_init_context_turn(
        &thread.turns,
        "/root",
        "claude_cli",
        "thread/start response",
    );
    assert!(matches!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::Active { .. }
    ));

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/started"),
    )
    .await??;
    let started: ThreadStartedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread/started params should be present"),
    )?;
    assert_eq!(started.thread.id, thread.id);
    assert_eq!(started.thread.session_id, thread.session_id);
    assert_eq!(started.thread.model_provider, "claude_cli");
    assert_eq!(started.thread.thread_source, Some(ThreadSource::User));
    assert_eq!(started.thread.agent_path, None);
    assert_eq!(started.thread.agent_role, None);
    assert_single_completed_external_init_context_turn(
        &started.thread.turns,
        "/root",
        "claude_cli",
        "thread/started notification",
    );
    let completed = wait_for_startup_injected_context_completed(&mut mcp, &thread.id).await?;
    assert_completed_external_init_context_item(
        completed,
        &thread.id,
        "/root",
        "claude_cli",
        "startup item/completed notification",
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_external_root_preserves_session_instruction_sources_on_running_resume()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_claude_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;
    let session_instruction = codex_home.path().join("external-session.md");
    std::fs::write(&session_instruction, "external session instructions")?;
    let mut request_config = std::collections::HashMap::new();
    request_config.insert(
        "instruction_files".to_string(),
        serde_json::json!([session_instruction]),
    );

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("claude_cli".to_string()),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            config: Some(request_config),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse {
        thread,
        instruction_sources,
        ..
    } = to_response::<ThreadStartResponse>(response)?;
    let expected_sources = vec![AbsolutePathBuf::try_from(session_instruction)?];
    assert_eq!(instruction_sources, expected_sources);
    let expected_session_id = thread.session_id.clone();
    let expected_model_provider = thread.model_provider.clone();
    let expected_cwd = thread.cwd.clone();
    let expected_token_usage = thread.token_usage.clone();
    let expected_context_usage = thread.context_usage.clone();

    let resume_req_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id,
            ..Default::default()
        })
        .await?;
    let resume_response = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_req_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed_thread,
        instruction_sources: resumed_sources,
        ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert_eq!(resumed_sources, expected_sources);
    assert_eq!(resumed_thread.session_id, expected_session_id);
    assert_eq!(resumed_thread.model_provider, expected_model_provider);
    assert_eq!(resumed_thread.cwd, expected_cwd);
    assert_eq!(resumed_thread.token_usage, expected_token_usage);
    assert_eq!(resumed_thread.context_usage, expected_context_usage);
    assert!(!resumed_thread.turns.is_empty());

    Ok(())
}

#[tokio::test]
async fn thread_start_external_root_ignores_role_only_agent_type_metadata() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_claude_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("claude_cli".to_string()),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            agent_type: Some("feature-owner".to_string()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(thread.model_provider, "claude_cli");
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role, None);
    assert_single_completed_external_init_context_turn(
        &thread.turns,
        "/root",
        "claude_cli",
        "thread/start response",
    );

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/started"),
    )
    .await??;
    let started: ThreadStartedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread/started params should be present"),
    )?;
    assert_eq!(started.thread.id, thread.id);
    assert_eq!(started.thread.agent_path, None);
    assert_eq!(started.thread.agent_role, None);

    Ok(())
}

#[tokio::test]
async fn thread_start_external_chat_assigns_unique_identity() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_codex_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let mut paths = Vec::new();
    for _ in 0..2 {
        let req_id = mcp
            .send_thread_start_request(ThreadStartParams {
                thread_provider: Some("codex_cli".to_string()),
                thread_mode: Some(ThreadMode::Chat),
                cwd: Some(codex_home.path().to_string_lossy().into_owned()),
                task_name: Some("same visible title".to_string()),
                thread_source: Some(ThreadSource::User),
                ..Default::default()
            })
            .await?;
        let response: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
        )
        .await??;
        let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
        paths.push(thread.agent_path.expect("external chat should have a path"));
    }
    assert!(paths.iter().all(|path| path.starts_with("/chat_")));
    assert_ne!(paths[0], paths[1]);

    Ok(())
}

#[tokio::test]
async fn thread_start_external_project_keeps_cwd_identity_virtual() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_codex_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;
    let project_parent = TempDir::new()?;
    let project_dir = project_parent.path().join("External Project");
    std::fs::create_dir_all(&project_dir)?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(project_dir.to_string_lossy().into_owned()),
            task_name: Some("ignored_external_identity".to_string()),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(thread.agent_path.as_deref(), Some("/external_project"));

    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let persisted = state_db
        .get_thread(ThreadId::from_string(&thread.id)?)
        .await?
        .expect("external project metadata should persist");
    assert_eq!(
        persisted.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project)
    );
    assert_eq!(persisted.agent_path, None);
    let thread_id = ThreadId::from_string(&thread.id)?;
    drop(mcp);
    assert_eq!(state_db.delete_thread(thread_id).await?, 1);

    let mut restarted =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let list_id = restarted
        .send_thread_list_request(thread_list_params(false))
        .await?;
    let list_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let rebuilt = to_response::<ThreadListResponse>(list_response)?
        .data
        .into_iter()
        .find(|candidate| candidate.id == thread.id)
        .expect("external project should rebuild from its rollout");
    assert_eq!(rebuilt.agent_path.as_deref(), Some("/external_project"));
    let rebuilt_metadata = state_db
        .get_thread(thread_id)
        .await?
        .expect("external project metadata should rebuild");
    assert_eq!(
        rebuilt_metadata.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project)
    );
    assert_eq!(rebuilt_metadata.agent_path, None);

    Ok(())
}

#[tokio::test]
async fn thread_start_external_root_accepts_common_params_and_persists_agent_path() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_codex_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            task_name: Some("foo_project".to_string()),
            agent_type: Some("feature-owner".to_string()),
            approval_policy: Some(AskForApproval::Never),
            sandbox: Some(SandboxMode::DangerFullAccess),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(thread.model_provider, "codex_cli");
    assert_eq!(thread.agent_path.as_deref(), Some("/foo_project"));
    assert_eq!(thread.agent_role.as_deref(), Some("codex_cli"));
    assert_single_completed_external_init_context_turn(
        &thread.turns,
        "/foo_project",
        "codex_cli",
        "thread/start response",
    );

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/started"),
    )
    .await??;
    let started: ThreadStartedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread/started params should be present"),
    )?;
    assert_eq!(started.thread.id, thread.id);
    assert_eq!(started.thread.agent_path.as_deref(), Some("/foo_project"));
    assert_eq!(started.thread.agent_role.as_deref(), Some("codex_cli"));
    assert_single_completed_external_init_context_turn(
        &started.thread.turns,
        "/foo_project",
        "codex_cli",
        "thread/started notification",
    );

    let list_req_id = mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: None,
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
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_req_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_resp)?
        .data
        .into_iter()
        .find(|listed| listed.id == thread.id)
        .expect("created external root should appear in thread/list");
    assert_eq!(listed.agent_path.as_deref(), Some("/foo_project"));
    assert_eq!(listed.agent_role.as_deref(), Some("codex_cli"));

    let duplicate_req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            task_name: Some("foo_project".to_string()),
            ..Default::default()
        })
        .await?;
    let duplicate_error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(duplicate_req_id)),
    )
    .await??;
    assert_eq!(duplicate_error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(
        duplicate_error
            .error
            .message
            .contains("agent path `/foo_project` already exists"),
        "unexpected duplicate path error: {}",
        duplicate_error.error.message
    );
    drop(mcp);

    let mut restarted =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;

    let resume_req_id = restarted
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(resume_req_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_resp)?;
    assert_eq!(resumed.model_provider, "codex_cli");
    assert_eq!(resumed.agent_path.as_deref(), Some("/foo_project"));
    assert_eq!(resumed.agent_role.as_deref(), Some("codex_cli"));

    let turn_req = restarted
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id,
            input: vec![V2UserInput::Text {
                text: "persisted external root input".to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_error = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_error_message(RequestId::Integer(turn_req)),
    )
    .await??;
    assert_eq!(turn_error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(
        turn_error.error.message.contains("turn/start")
            && turn_error.error.message.contains("external root threads"),
        "unexpected turn/start error: {}",
        turn_error.error.message
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_external_project_persists_canonical_agent_path() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let fake_bin = TempDir::new()?;
    write_fake_codex_cli(fake_bin.path())?;
    let test_path = prepend_path_env(fake_bin.path())?;

    let mut mcp =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            agent_path: Some("/typed_external_project".to_string()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(
        thread.agent_path.as_deref(),
        Some("/typed_external_project")
    );

    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let persisted = state_db
        .get_thread(ThreadId::from_string(&thread.id)?)
        .await?
        .expect("typed external Project metadata should persist");
    assert_eq!(
        persisted.agent_path.as_deref(),
        Some("/typed_external_project")
    );

    let duplicate_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            agent_path: Some("/typed_external_project".to_string()),
            ..Default::default()
        })
        .await?;
    let duplicate_error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(duplicate_id)),
    )
    .await??;
    assert_eq!(duplicate_error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(
        duplicate_error
            .error
            .message
            .contains("agent path `/typed_external_project` already exists"),
        "unexpected duplicate path error: {}",
        duplicate_error.error.message
    );
    drop(mcp);

    let mut restarted =
        McpProcess::new_with_env(codex_home.path(), &[("PATH", Some(test_path.as_str()))]).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let resume_id = restarted
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id,
            ..Default::default()
        })
        .await?;
    let resume_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert_eq!(
        resumed.agent_path.as_deref(),
        Some("/typed_external_project")
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_external_root_rejects_invalid_task_name() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            task_name: Some("OwnerDev".to_string()),
            ..Default::default()
        })
        .await?;
    let error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(req_id)),
    )
    .await??;
    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(error.error.message.contains("invalid taskName"));

    Ok(())
}

#[tokio::test]
async fn thread_start_project_rejects_malformed_agent_path() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            agent_path: Some("relative_path".to_string()),
            ..Default::default()
        })
        .await?;
    let error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(req_id)),
    )
    .await??;
    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(error.error.message.contains("invalid agentPath"));

    Ok(())
}

#[tokio::test]
async fn thread_start_external_root_still_rejects_clear_history_start() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_provider: Some("codex_cli".to_string()),
            session_start_source: Some(app_server_protocol::ThreadStartSource::Clear),
            ..Default::default()
        })
        .await?;
    let error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(req_id)),
    )
    .await??;
    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(error.error.message.contains("clear history"));

    Ok(())
}

#[tokio::test]
async fn thread_start_creates_thread_and_emits_started() -> Result<()> {
    // Provide a mock server and config so model wiring is valid.
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    // Start server and initialize.
    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    // Start a thread with an explicit model override.
    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("gpt-5.2".to_string()),
            developer_instructions: Some(
                "Agent type file body: always inspect the active task.".to_string(),
            ),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;

    // Expect a proper JSON-RPC response with a thread id.
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let resp_result = resp.result.clone();
    let ThreadStartResponse {
        thread,
        model_provider,
        ..
    } = to_response::<ThreadStartResponse>(resp)?;
    assert!(
        !thread.session_id.is_empty(),
        "session id should not be empty"
    );
    assert!(!thread.id.is_empty(), "thread id should not be empty");
    assert!(
        thread.preview.is_empty(),
        "new threads should start with an empty preview"
    );
    assert_eq!(model_provider, "mock_provider");
    assert!(
        thread.created_at > 0,
        "created_at should be a positive UNIX timestamp"
    );
    assert!(
        !thread.ephemeral,
        "new persistent threads should not be ephemeral"
    );
    assert_eq!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::completed(None)
    );
    assert_eq!(thread.thread_source, Some(ThreadSource::User));
    assert_single_completed_init_context_turn(
        &thread.turns,
        "thread/start response should include initial context display turns",
    );
    let thread_path = thread.path.clone().expect("thread path should be present");
    assert!(thread_path.is_absolute(), "thread path should be absolute");
    assert!(
        thread_path.exists(),
        "fresh thread rollout should be materialized at thread start"
    );

    // Wire contract: thread title field is `name`, serialized as null when unset.
    let thread_json = resp_result
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/start result.thread must be an object");
    assert_eq!(
        thread_json.get("sessionId").and_then(Value::as_str),
        Some(thread.session_id.as_str()),
        "new threads should serialize `sessionId` on the thread object"
    );
    assert_eq!(
        thread_json.get("name"),
        Some(&Value::Null),
        "new threads should serialize `name: null`"
    );
    assert_eq!(
        resp_result.get("sessionId"),
        None,
        "thread/start should not serialize a top-level `sessionId`"
    );
    assert_eq!(
        thread_json.get("ephemeral").and_then(Value::as_bool),
        Some(false),
        "new persistent threads should serialize `ephemeral: false`"
    );
    assert_eq!(
        thread_json.get("threadSource").and_then(Value::as_str),
        Some("user"),
        "new threads should serialize the caller-supplied thread origin"
    );
    assert_eq!(thread.name, None);

    // A corresponding thread/started notification should arrive.
    let deadline = tokio::time::Instant::now() + DEFAULT_READ_TIMEOUT;
    let notif = loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let message = timeout(remaining, mcp.read_next_message()).await??;
        let JSONRPCMessage::Notification(notif) = message else {
            continue;
        };
        if notif.method == "thread/status/changed" {
            let status_changed: ThreadStatusChangedNotification =
                serde_json::from_value(notif.params.expect("params must be present"))?;
            if status_changed.thread_id == thread.id {
                anyhow::bail!(
                    "thread/start should introduce the thread without a preceding thread/status/changed"
                );
            }
            continue;
        }
        if notif.method == "thread/started" {
            break notif;
        }
    };
    let started_params = notif.params.clone().expect("params must be present");
    let started_thread_json = started_params
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/started params.thread must be an object");
    assert_eq!(
        started_thread_json.get("name"),
        Some(&Value::Null),
        "thread/started should serialize `name: null` for new threads"
    );
    assert_eq!(
        started_thread_json
            .get("ephemeral")
            .and_then(Value::as_bool),
        Some(false),
        "thread/started should serialize `ephemeral: false` for new persistent threads"
    );
    assert_eq!(
        started_thread_json
            .get("threadSource")
            .and_then(Value::as_str),
        Some("user"),
        "thread/started should preserve the caller-supplied thread origin"
    );
    let started: ThreadStartedNotification =
        serde_json::from_value(notif.params.expect("params must be present"))?;
    assert_eq!(started.thread, thread);
    assert_startup_injected_context_replayed_if_present(&mut mcp, &thread).await?;

    Ok(())
}

#[tokio::test]
async fn thread_start_project_accepts_legacy_task_name_agent_path_alias() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            task_name: Some("/owner_dev".to_string()),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(resp)?;
    assert_eq!(thread.agent_path.as_deref(), Some("/owner_dev"));

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/started"),
    )
    .await??;
    let started: ThreadStartedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread/started params should be present"),
    )?;
    assert_eq!(started.thread.id, thread.id);
    assert_eq!(started.thread.agent_path.as_deref(), Some("/owner_dev"));

    let list_req_id = mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: None,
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
    let list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_req_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_resp)?
        .data
        .into_iter()
        .find(|listed| listed.id == thread.id)
        .expect("created thread should appear in thread/list");
    assert_eq!(listed.agent_path.as_deref(), Some("/owner_dev"));
    drop(mcp);

    let mut reloaded_mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, reloaded_mcp.initialize()).await??;

    let resume_req_id = reloaded_mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        reloaded_mcp.read_stream_until_response_message(RequestId::Integer(resume_req_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_resp)?;
    assert_eq!(resumed.agent_path.as_deref(), Some("/owner_dev"));

    let resumed_list_req_id = reloaded_mcp
        .send_thread_list_request(ThreadListParams {
            include_restart_recovery: None,
            cursor: None,
            limit: None,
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
    let resumed_list_resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        reloaded_mcp.read_stream_until_response_message(RequestId::Integer(resumed_list_req_id)),
    )
    .await??;
    let resumed_listed = to_response::<ThreadListResponse>(resumed_list_resp)?
        .data
        .into_iter()
        .find(|listed| listed.id == thread.id)
        .expect("resumed thread should appear in thread/list after restart");
    assert_eq!(resumed_listed.agent_path.as_deref(), Some("/owner_dev"));

    Ok(())
}

#[tokio::test]
async fn thread_start_self_project_preserves_exact_system_identity_after_restart() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Project),
            system_thread: Some(SystemThreadKind::SelfProject),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(thread.agent_path.as_deref(), Some("/self"));

    let thread_id = ThreadId::from_string(&thread.id)?;
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let persisted = state_db
        .get_thread(thread_id)
        .await?
        .expect("self project metadata should persist");
    assert_eq!(
        persisted.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project)
    );
    assert_eq!(persisted.agent_path.as_deref(), Some("/self"));
    drop(mcp);

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let resume_id = restarted
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert_eq!(resumed.agent_path.as_deref(), Some("/self"));

    let list_id = restarted
        .send_thread_list_request(thread_list_params(true))
        .await?;
    let list_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_response)?
        .data
        .into_iter()
        .find(|candidate| candidate.id == thread.id)
        .expect("self project should remain listed after restart");
    assert_eq!(listed.agent_path.as_deref(), Some("/self"));

    Ok(())
}

#[tokio::test]
async fn thread_start_chat_assigns_unique_identity_independent_of_cwd_and_task_name() -> Result<()>
{
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let mut started_threads = Vec::new();
    for _ in 0..2 {
        let req_id = mcp
            .send_thread_start_request(ThreadStartParams {
                thread_mode: Some(ThreadMode::Chat),
                cwd: Some(codex_home.path().to_string_lossy().into_owned()),
                task_name: Some("same visible title".to_string()),
                thread_source: Some(ThreadSource::User),
                ..Default::default()
            })
            .await?;
        let response: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
        )
        .await??;
        let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
        started_threads.push(thread);
    }

    let first_path = started_threads[0]
        .agent_path
        .as_deref()
        .expect("first chat should have an agent path");
    let second_path = started_threads[1]
        .agent_path
        .as_deref()
        .expect("second chat should have an agent path");
    assert!(first_path.starts_with("/chat_"));
    assert!(second_path.starts_with("/chat_"));
    assert_ne!(first_path, second_path);
    assert_ne!(first_path, "/same_visible_title");
    assert_ne!(second_path, "/same_visible_title");
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    for thread in &started_threads {
        let persisted = state_db
            .get_thread(ThreadId::from_string(&thread.id)?)
            .await?
            .expect("chat metadata should persist");
        assert_eq!(
            persisted.root_thread_mode,
            Some(protocol::protocol::RootThreadMode::Chat)
        );
        assert_eq!(
            persisted.agent_path.as_deref(),
            thread.agent_path.as_deref()
        );
    }

    Ok(())
}

#[tokio::test]
async fn chat_first_accepted_user_text_sets_one_persisted_title_after_restart() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Chat),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_response)?;
    assert_eq!(thread.name, None);
    let agent_path = thread
        .agent_path
        .clone()
        .expect("typed Chat should have a durable path");

    let prompt = format!(
        "  {} \n {}  ",
        "Explain durable Chat title behavior and why it must remain independent of agent paths.",
        "This suffix makes the accepted text exceed the display title limit."
    );
    let expected_title =
        normalize_chat_thread_title(&prompt).expect("non-empty prompt should produce a title");
    let turn_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: prompt.clone(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(turn_response)?;

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/name/updated"),
    )
    .await??;
    let notification: ThreadNameUpdatedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread name notification params"),
    )?;
    assert_eq!(notification.thread_id, thread.id);
    assert_eq!(
        notification.thread_name.as_deref(),
        Some(expected_title.as_str())
    );

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread: loaded_thread,
        ..
    } = to_response::<ThreadReadResponse>(read_response)?;
    assert_eq!(
        loaded_thread.name.as_deref(),
        Some(expected_title.as_str()),
        "the name notification must not race ahead of loaded live authority"
    );

    let repeated_turn_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: prompt.clone(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let repeated_turn_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(repeated_turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(repeated_turn_response)?;
    assert!(
        timeout(
            std::time::Duration::from_millis(300),
            mcp.read_stream_until_notification_message("thread/name/updated"),
        )
        .await
        .is_err(),
        "later identical text must not emit another name notification"
    );

    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let persisted = state_db
        .get_thread(ThreadId::from_string(&thread.id)?)
        .await?
        .expect("Chat metadata should persist");
    assert_eq!(persisted.title, expected_title);
    assert_eq!(persisted.agent_path.as_deref(), Some(agent_path.as_str()));
    drop(mcp);

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let list_id = restarted
        .send_thread_list_request(thread_list_params(true))
        .await?;
    let list_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_response)?
        .data
        .into_iter()
        .find(|candidate| candidate.id == thread.id)
        .expect("Chat should remain discoverable after restart");
    assert_eq!(listed.name.as_deref(), Some(expected_title.as_str()));
    assert_eq!(listed.agent_path.as_deref(), Some(agent_path.as_str()));

    Ok(())
}

#[tokio::test]
async fn concurrent_chat_turn_starts_keep_the_first_accepted_title() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let start_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Chat),
            cwd: Some(codex_home.path().to_string_lossy().into_owned()),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let start_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(start_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(start_response)?;

    let first_prompt = "First accepted concurrent Chat message";
    let second_prompt = "Second competing concurrent Chat message";
    let first_turn_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: first_prompt.to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let second_turn_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: second_prompt.to_string(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;

    let first_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(first_turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(first_response)?;
    let second_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(second_turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(second_response)?;

    let notification = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/name/updated"),
    )
    .await??;
    let notification: ThreadNameUpdatedNotification = serde_json::from_value(
        notification
            .params
            .expect("thread name notification params"),
    )?;
    assert_eq!(notification.thread_id, thread.id);
    assert_eq!(
        notification.thread_name.as_deref(),
        Some(first_prompt),
        "the first request accepted by the serialized turn/start path owns the title"
    );

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id,
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_response)?;
    assert_eq!(thread.name.as_deref(), Some(first_prompt));

    Ok(())
}

#[tokio::test]
async fn thread_start_project_persists_explicit_agent_path_after_restart() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let project_dir = tempfile::Builder::new()
        .prefix("Typed Project ")
        .tempdir()?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(project_dir.path().to_string_lossy().into_owned()),
            agent_path: Some("/sia_agent_session_hub".to_string()),
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    let project_path = "/sia_agent_session_hub";
    assert_eq!(thread.agent_path.as_deref(), Some(project_path));
    let turn_id = mcp
        .send_turn_start_request(TurnStartParams {
            thread_id: thread.id.clone(),
            input: vec![V2UserInput::Text {
                text: "Project messages must not become navigation titles".into(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(turn_response)?;
    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread: project_after_message,
        ..
    } = to_response::<ThreadReadResponse>(read_response)?;
    assert_eq!(
        project_after_message.name, None,
        "Project messages must not initialize a navigation title"
    );
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let persisted = state_db
        .get_thread(ThreadId::from_string(&thread.id)?)
        .await?
        .expect("typed project metadata should persist");
    assert_eq!(
        persisted.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project)
    );
    assert_eq!(
        persisted.agent_path.as_deref(),
        Some(project_path),
        "explicit Project identity must be durable"
    );

    let duplicate_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_mode: Some(ThreadMode::Project),
            cwd: Some(project_dir.path().to_string_lossy().into_owned()),
            agent_path: Some(project_path.to_string()),
            ..Default::default()
        })
        .await?;
    let duplicate_error = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(duplicate_id)),
    )
    .await??;
    assert_eq!(duplicate_error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert!(
        duplicate_error
            .error
            .message
            .contains("agent path `/sia_agent_session_hub` already exists"),
        "unexpected duplicate path error: {}",
        duplicate_error.error.message
    );

    drop(mcp);
    let thread_id = ThreadId::from_string(&thread.id)?;
    assert_eq!(state_db.delete_thread(thread_id).await?, 1);

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let resume_id = restarted
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread.id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert_eq!(resumed.agent_path.as_deref(), Some(project_path));
    let persisted_after_resume = state_db
        .get_thread(thread_id)
        .await?
        .expect("typed project metadata should survive resume");
    assert_eq!(
        persisted_after_resume.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Project),
        "resume must recover typed Project mode from the canonical rollout"
    );
    assert_eq!(
        persisted_after_resume.agent_path.as_deref(),
        Some(project_path),
        "resume must retain the explicit reserved path"
    );

    let list_id = restarted
        .send_thread_list_request(thread_list_params(true))
        .await?;
    let list_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_response)?
        .data
        .into_iter()
        .find(|candidate| candidate.id == thread.id)
        .expect("typed project should remain listed after restart");
    assert_eq!(listed.agent_path.as_deref(), Some(project_path));

    Ok(())
}

#[tokio::test]
async fn thread_start_projects_with_duplicate_cwd_basenames_remain_ambiguous_not_reserved()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let first_parent = TempDir::new()?;
    let second_parent = TempDir::new()?;
    let first_project = first_parent.path().join("Shared Project");
    let second_project = second_parent.path().join("Shared Project");
    std::fs::create_dir_all(&first_project)?;
    std::fs::create_dir_all(&second_project)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let mut threads = Vec::new();
    for cwd in [&first_project, &second_project] {
        let request_id = mcp
            .send_thread_start_request(ThreadStartParams {
                thread_mode: Some(ThreadMode::Project),
                cwd: Some(cwd.to_string_lossy().into_owned()),
                thread_source: Some(ThreadSource::User),
                ..Default::default()
            })
            .await?;
        let response: JSONRPCResponse = timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
        )
        .await??;
        threads.push(to_response::<ThreadStartResponse>(response)?.thread);
    }

    assert_ne!(threads[0].id, threads[1].id);
    assert_eq!(threads[0].agent_path, threads[1].agent_path);
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    for thread in threads {
        let persisted = state_db
            .get_thread(ThreadId::from_string(&thread.id)?)
            .await?
            .expect("typed project metadata should persist");
        assert_eq!(
            persisted.root_thread_mode,
            Some(protocol::protocol::RootThreadMode::Project)
        );
        assert_eq!(persisted.agent_path, None);
    }

    Ok(())
}

#[tokio::test]
async fn untyped_legacy_user_roots_stay_non_chat_on_resume_and_cold_turn() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let filename_ts = "2025-01-05T12-00-00";
    let created_at = "2025-01-05T12:00:00Z";
    let thread_id = create_fake_rollout(
        codex_home.path(),
        filename_ts,
        created_at,
        "untyped legacy user root",
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let parsed_thread_id = ThreadId::from_string(&thread_id)?;
    let mut builder = ThreadMetadataBuilder::new(
        parsed_thread_id,
        rollout_path(codex_home.path(), filename_ts, &thread_id),
        chrono::DateTime::parse_from_rfc3339(created_at)?.with_timezone(&chrono::Utc),
        ProtocolSessionSource::Cli,
    );
    builder.thread_source = Some(ProtocolThreadSource::User);
    builder.cwd = codex_home.path().join("legacy-project-cwd");
    builder.model_provider = Some("mock_provider".to_string());
    state_db
        .upsert_thread(&builder.build("mock_provider"))
        .await?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread_id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert!(
        resumed
            .agent_path
            .as_deref()
            .is_none_or(|path| { !thread_service_api::is_generated_chat_root_agent_path(path) }),
        "resume must not infer Chat identity from source=User without typed Chat facts"
    );
    assert_eq!(resumed.name, None);
    let resumed_persisted = state_db
        .get_thread(parsed_thread_id)
        .await?
        .expect("resumed legacy root metadata should remain available");
    assert_eq!(resumed_persisted.root_thread_mode, None);
    assert!(
        resumed_persisted
            .agent_path
            .as_deref()
            .is_none_or(|path| { !thread_service_api::is_generated_chat_root_agent_path(path) }),
        "resume may reconcile a project identity but must not persist a generated Chat path"
    );
    assert!(
        resumed_persisted.title.is_empty(),
        "resume must not initialize a Chat navigation title"
    );
    drop(mcp);

    let mut restarted = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, restarted.initialize()).await??;
    let turn_id = restarted
        .send_turn_start_request(TurnStartParams {
            thread_id: thread_id.clone(),
            input: vec![V2UserInput::Text {
                text: "Legacy project messages must not become Chat titles".into(),
                text_elements: Vec::new(),
            }],
            ..Default::default()
        })
        .await?;
    let turn_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(turn_id)),
    )
    .await??;
    let _: TurnStartResponse = to_response(turn_response)?;
    assert!(
        timeout(
            std::time::Duration::from_millis(300),
            restarted.read_stream_until_notification_message("thread/name/updated"),
        )
        .await
        .is_err(),
        "cold turn materialization must not initialize a Chat title"
    );

    let read_id = restarted
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        restarted.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse {
        thread: cold_thread,
        ..
    } = to_response::<ThreadReadResponse>(read_response)?;
    assert!(
        cold_thread
            .agent_path
            .as_deref()
            .is_none_or(|path| { !thread_service_api::is_generated_chat_root_agent_path(path) }),
        "cold turn materialization must not infer a generated Chat path"
    );
    assert_eq!(cold_thread.name, None);
    let cold_persisted = state_db
        .get_thread(parsed_thread_id)
        .await?
        .expect("cold legacy root metadata should remain available");
    assert_eq!(cold_persisted.root_thread_mode, None);
    assert!(
        cold_persisted
            .agent_path
            .as_deref()
            .is_none_or(|path| { !thread_service_api::is_generated_chat_root_agent_path(path) }),
        "cold turn may reconcile a project identity but must not persist a generated Chat path"
    );
    assert!(
        cold_persisted.title.is_empty(),
        "cold turn materialization must not persist a Chat navigation title"
    );

    Ok(())
}

#[tokio::test]
async fn legacy_chat_resume_returns_and_lists_the_migrated_identity() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let filename_ts = "2025-01-05T12-00-00";
    let created_at = "2025-01-05T12:00:00Z";
    let thread_id = create_fake_rollout(
        codex_home.path(),
        filename_ts,
        created_at,
        "legacy chat",
        Some("mock_provider"),
        /*git_info*/ None,
    )?;
    let parsed_thread_id = ThreadId::from_string(&thread_id)?;
    let state_db =
        StateRuntime::init(codex_home.path().to_path_buf(), "mock_provider".into()).await?;
    let mut builder = ThreadMetadataBuilder::new(
        parsed_thread_id,
        rollout_path(codex_home.path(), filename_ts, &thread_id),
        chrono::DateTime::parse_from_rfc3339(created_at)?.with_timezone(&chrono::Utc),
        ProtocolSessionSource::Cli,
    );
    builder.thread_source = Some(ProtocolThreadSource::User);
    let legacy_generated_path = thread_service_api::new_chat_root_agent_path();
    builder.agent_path = Some(legacy_generated_path.to_string());
    builder.cwd = codex_home.path().join("shared-chat-cwd");
    builder.model_provider = Some("mock_provider".to_string());
    state_db
        .upsert_thread(&builder.build("mock_provider"))
        .await?;

    let expected_path = thread_service_api::chat_root_agent_path(parsed_thread_id);
    assert_ne!(legacy_generated_path, expected_path);
    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;
    let resume_id = mcp
        .send_thread_resume_request(ThreadResumeParams {
            thread_id: thread_id.clone(),
            ..Default::default()
        })
        .await?;
    let resume_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(resume_id)),
    )
    .await??;
    let ThreadResumeResponse {
        thread: resumed, ..
    } = to_response::<ThreadResumeResponse>(resume_response)?;
    assert_eq!(
        resumed.agent_path.as_deref(),
        Some(expected_path.as_str()),
        "the first resume response should expose the migrated live identity"
    );

    let list_id = mcp
        .send_thread_list_request(thread_list_params(true))
        .await?;
    let list_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(list_id)),
    )
    .await??;
    let listed = to_response::<ThreadListResponse>(list_response)?
        .data
        .into_iter()
        .find(|candidate| candidate.id == thread_id)
        .expect("legacy chat should remain listed");
    assert_eq!(listed.agent_path.as_deref(), Some(expected_path.as_str()));

    Ok(())
}

#[tokio::test]
async fn thread_start_resolves_runtime_workspace_roots_against_cwd() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let cwd_tmp = TempDir::new()?;
    let cwd = cwd_tmp.path().to_path_buf();
    let relative_root = PathBuf::from("extra-root");
    std::fs::create_dir_all(cwd.join(&relative_root))?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(cwd.to_string_lossy().to_string()),
            runtime_workspace_roots: Some(vec![relative_root.clone()]),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse {
        cwd: response_cwd,
        runtime_workspace_roots,
        ..
    } = to_response::<ThreadStartResponse>(resp)?;

    assert_eq!(response_cwd, cwd.abs());
    assert_eq!(
        runtime_workspace_roots,
        vec![cwd_tmp.path().join(relative_root).abs()]
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_excludes_profile_workspace_roots_from_runtime_workspace_roots() -> Result<()>
{
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    let cwd = TempDir::new()?;
    let profile_root = TempDir::new()?;
    create_config_toml_with_profile_workspace_root(
        codex_home.path(),
        &server.uri(),
        profile_root.path(),
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(cwd.path().to_string_lossy().to_string()),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse {
        runtime_workspace_roots,
        ..
    } = to_response::<ThreadStartResponse>(resp)?;

    assert_eq!(
        runtime_workspace_roots,
        vec![cwd.path().to_path_buf().abs()]
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_rejects_unknown_environment_as_invalid_request() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            environments: Some(vec![TurnEnvironmentParams {
                environment_id: "missing".to_string(),
                cwd: codex_home.path().to_path_buf().try_into()?,
            }]),
            ..Default::default()
        })
        .await?;

    let error: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
    )
    .await??;

    assert_eq!(error.id, RequestId::Integer(request_id));
    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert_eq!(error.error.message, "unknown turn environment id `missing`");

    Ok(())
}

#[tokio::test]
async fn thread_start_response_includes_loaded_instruction_sources() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let home_instruction_dir = codex_home.path().join("instructions");
    std::fs::create_dir_all(&home_instruction_dir)?;
    let home_instruction_path = home_instruction_dir.join("user-preferences.md");
    std::fs::write(&home_instruction_path, "home instructions")?;
    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    let instruction_dir = project_config_dir.join("instructions");
    std::fs::create_dir_all(&instruction_dir)?;
    let project_instruction_path = instruction_dir.join("project-understanding.md");
    let user_instruction_path = instruction_dir.join("user-preferences.md");
    std::fs::write(&project_instruction_path, "project instructions")?;
    std::fs::write(&user_instruction_path, "user instructions")?;
    std::fs::write(project_config_dir.join("config.toml"), "")?;
    let config_path = codex_home.path().join("config.toml");
    let mut config = std::fs::read_to_string(&config_path)?.parse::<toml_edit::DocumentMut>()?;
    let workspace_key = workspace.path().to_string_lossy().into_owned();
    config["projects"][workspace_key.as_str()]["trust_level"] = toml_edit::value("trusted");
    std::fs::write(config_path, config.to_string())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse {
        instruction_sources,
        ..
    } = to_response::<ThreadStartResponse>(response)?;

    let instruction_sources = instruction_sources
        .into_iter()
        .map(normalize_path_for_comparison)
        .collect::<Vec<_>>();
    let expected_instruction_sources = vec![
        std::fs::canonicalize(home_instruction_path)?,
        project_instruction_path,
        user_instruction_path,
    ]
    .into_iter()
    .map(normalize_path_for_comparison)
    .collect::<Vec<_>>();

    assert_eq!(instruction_sources, expected_instruction_sources);

    Ok(())
}

#[tokio::test]
async fn thread_start_with_project_context_displays_initial_context() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;
    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(project_config_dir.join("workflows"))?;
    let instruction_dir = workspace.path().join("instructions");
    std::fs::create_dir_all(&instruction_dir)?;
    let project_instruction_path = instruction_dir.join("project-understanding.md");
    let user_instruction_path = instruction_dir.join("user-preferences.md");
    std::fs::write(
        &project_instruction_path,
        "Project understanding: payment API, cache invalidation, and release checklist.",
    )?;
    std::fs::write(
        &user_instruction_path,
        "User preference: keep migrations separate from behavior changes.",
    )?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
instruction_files = [
  "instructions/project-understanding.md",
  "instructions/user-preferences.md",
]
"#,
    )?;
    write_workflow(
        &project_config_dir.join("workflows"),
        "feature-dev",
        "structured feature workflow",
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            environments: Some(Vec::new()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;

    assert_single_completed_init_context_turn(
        &thread.turns,
        "project thread/start response should include initial context display turns",
    );
    let started = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_notification_message("thread/started"),
    )
    .await??;
    let started: ThreadStartedNotification =
        serde_json::from_value(started.params.expect("params must be present"))?;
    assert_eq!(started.thread.id, thread.id);
    assert_single_completed_init_context_turn(
        &started.thread.turns,
        "project thread/started notification should include initial context display turns",
    );
    let completed = wait_for_startup_injected_context_completed(&mut mcp, &thread.id).await?;
    assert_completed_init_context_item(
        completed,
        &thread.id,
        "project startup item/completed notification",
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_preserves_role_only_agent_type_metadata() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;
    let agents_dir = workspace.path().join(".morpheus").join("agents");
    std::fs::create_dir_all(&agents_dir)?;
    std::fs::write(
        agents_dir.join("role-only.agent.md"),
        r#"---
name: role-only
description: Role-only root fixture.
---

Role-only developer instructions.
"#,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            agent_type: Some("role-only".to_string()),
            environments: Some(Vec::new()),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(response)?;
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role.as_deref(), Some("role-only"));

    let read_id = mcp
        .send_thread_read_request(ThreadReadParams {
            thread_id: thread.id.clone(),
            include_turns: false,
        })
        .await?;
    let read_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(read_id)),
    )
    .await??;
    let ThreadReadResponse { thread, .. } = to_response::<ThreadReadResponse>(read_response)?;
    assert_eq!(thread.agent_path, None);
    assert_eq!(thread.agent_role.as_deref(), Some("role-only"));

    Ok(())
}

#[cfg(windows)]
fn normalize_path_for_comparison(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    let path = path.display().to_string();
    PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(&path))
}

#[cfg(not(windows))]
fn normalize_path_for_comparison(path: impl AsRef<Path>) -> PathBuf {
    path.as_ref().to_path_buf()
}

#[tokio::test]
async fn thread_start_tracks_thread_initialized_analytics() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_with_chatgpt_base_url(codex_home.path(), &server.uri(), &server.uri())?;
    mount_analytics_capture(&server, codex_home.path()).await?;

    let mut mcp = McpProcess::new_without_managed_config(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            thread_source: Some(ThreadSource::User),
            ..Default::default()
        })
        .await?;
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(resp)?;

    let payload = wait_for_analytics_payload(&server, DEFAULT_READ_TIMEOUT).await?;
    assert_eq!(payload["events"].as_array().expect("events array").len(), 1);
    let event = thread_initialized_event(&payload)?;
    assert_basic_thread_initialized_event(event, &thread.id, "mock-model", "new", "user");
    Ok(())
}

#[tokio::test]
async fn thread_start_respects_project_config_from_cwd() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
model_reasoning_effort = "high"
"#,
    )?;
    set_project_trust_level(codex_home.path(), workspace.path(), TrustLevel::Trusted)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().to_string_lossy().into_owned()),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse {
        reasoning_effort, ..
    } = to_response::<ThreadStartResponse>(resp)?;

    assert_eq!(reasoning_effort, Some(ReasoningEffort::High));
    Ok(())
}

#[tokio::test]
async fn thread_start_accepts_arbitrary_service_tier_id() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let service_tier_id = "experimental-tier-id".to_string();
    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            service_tier: Some(Some(service_tier_id.clone())),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { service_tier, .. } = to_response::<ThreadStartResponse>(resp)?;

    assert_eq!(service_tier, Some(service_tier_id));
    Ok(())
}

#[tokio::test]
async fn thread_start_accepts_metrics_service_name() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            service_name: Some("my_app_server_client".to_string()),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(resp)?;
    assert!(!thread.id.is_empty(), "thread id should not be empty");

    Ok(())
}

#[tokio::test]
async fn thread_start_ephemeral_remains_pathless() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;
    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams {
            model: Some("gpt-5.2".to_string()),
            ephemeral: Some(true),
            ..Default::default()
        })
        .await?;

    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
    )
    .await??;
    let resp_result = resp.result.clone();
    let ThreadStartResponse { thread, .. } = to_response::<ThreadStartResponse>(resp)?;
    assert!(
        thread.ephemeral,
        "ephemeral threads should be marked explicitly"
    );
    assert_eq!(
        thread.path, None,
        "ephemeral threads should not expose a path"
    );
    let thread_json = resp_result
        .get("thread")
        .and_then(Value::as_object)
        .expect("thread/start result.thread must be an object");
    assert_eq!(
        thread_json.get("ephemeral").and_then(Value::as_bool),
        Some(true),
        "ephemeral threads should serialize `ephemeral: true`"
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_fails_when_required_mcp_server_fails_to_initialize() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_with_required_broken_mcp(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams::default())
        .await?;

    let err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(req_id)),
    )
    .await??;

    assert!(
        err.error
            .message
            .contains("required MCP servers failed to initialize"),
        "unexpected error message: {}",
        err.error.message
    );
    assert!(
        err.error.message.contains("required_broken"),
        "unexpected error message: {}",
        err.error.message
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_emits_mcp_server_status_updated_notifications() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_with_optional_broken_mcp(codex_home.path(), &server.uri())?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams::default())
        .await?;

    let _: ThreadStartResponse = to_response(
        timeout(
            DEFAULT_READ_TIMEOUT,
            mcp.read_stream_until_response_message(RequestId::Integer(req_id)),
        )
        .await??,
    )?;

    let starting = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_matching_notification(
            "mcpServer/startupStatus/updated starting",
            |notification| {
                notification.method == "mcpServer/startupStatus/updated"
                    && notification
                        .params
                        .as_ref()
                        .and_then(|params| params.get("name"))
                        .and_then(Value::as_str)
                        == Some("optional_broken")
                    && notification
                        .params
                        .as_ref()
                        .and_then(|params| params.get("status"))
                        .and_then(Value::as_str)
                        == Some("starting")
            },
        ),
    )
    .await??;
    let starting: ServerNotification = starting.try_into()?;
    let ServerNotification::McpServerStatusUpdated(starting) = starting else {
        anyhow::bail!("unexpected notification variant");
    };
    assert_eq!(
        starting,
        McpServerStatusUpdatedNotification {
            name: "optional_broken".to_string(),
            status: McpServerStartupState::Starting,
            error: None,
        }
    );

    let failed = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_matching_notification(
            "mcpServer/startupStatus/updated failed",
            |notification| {
                notification.method == "mcpServer/startupStatus/updated"
                    && notification
                        .params
                        .as_ref()
                        .and_then(|params| params.get("name"))
                        .and_then(Value::as_str)
                        == Some("optional_broken")
                    && notification
                        .params
                        .as_ref()
                        .and_then(|params| params.get("status"))
                        .and_then(Value::as_str)
                        == Some("failed")
            },
        ),
    )
    .await??;
    let failed: ServerNotification = failed.try_into()?;
    let ServerNotification::McpServerStatusUpdated(failed) = failed else {
        anyhow::bail!("unexpected notification variant");
    };
    assert_eq!(failed.name, "optional_broken");
    assert_eq!(failed.status, McpServerStartupState::Failed);
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|error| error.contains("MCP client for `optional_broken` failed to start")),
        "unexpected MCP startup error: {:?}",
        failed.error
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_surfaces_cloud_requirements_load_errors() -> Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/backend-api/wham/config/requirements"))
        .respond_with(
            ResponseTemplate::new(401)
                .insert_header("content-type", "text/html")
                .set_body_string("<html>nope</html>"),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": { "code": "refresh_token_invalidated" }
        })))
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    let model_server = create_mock_responses_server_repeating_assistant("Done").await;
    let chatgpt_base_url = format!("{}/backend-api", server.uri());
    create_config_toml_with_chatgpt_base_url(
        codex_home.path(),
        &model_server.uri(),
        &chatgpt_base_url,
    )?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-token")
            .refresh_token("stale-refresh-token")
            .plan_type("business")
            .chatgpt_user_id("user-123")
            .chatgpt_account_id("account-123")
            .account_id("account-123"),
        AuthCredentialsStoreMode::File,
    )?;

    let refresh_token_url = format!("{}/oauth/token", server.uri());
    let mut mcp = McpProcess::new_with_env(
        codex_home.path(),
        &[
            ("OPENAI_API_KEY", None),
            (
                REFRESH_TOKEN_URL_OVERRIDE_ENV_VAR,
                Some(refresh_token_url.as_str()),
            ),
        ],
    )
    .await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let req_id = mcp
        .send_thread_start_request(ThreadStartParams::default())
        .await?;

    let err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(req_id)),
    )
    .await??;

    assert!(
        err.error.message.contains("failed to load configuration"),
        "unexpected error message: {}",
        err.error.message
    );
    assert_eq!(
        err.error.data,
        Some(json!({
            "reason": "cloudRequirements",
            "errorCode": "Auth",
            "action": "relogin",
            "statusCode": 401,
            "detail": "Your access token could not be refreshed because your refresh token was revoked. Please log out and sign in again.",
        }))
    );

    Ok(())
}

#[tokio::test]
async fn thread_start_with_elevated_sandbox_trusts_project_and_followup_loads_project_config()
-> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
model_reasoning_effort = "high"
"#,
    )?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let first_request = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            sandbox: Some(SandboxMode::WorkspaceWrite),
            ..Default::default()
        })
        .await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(first_request)),
    )
    .await??;

    let second_request = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            ..Default::default()
        })
        .await?;
    let second_response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(second_request)),
    )
    .await??;
    let ThreadStartResponse {
        approval_policy,
        reasoning_effort,
        ..
    } = to_response::<ThreadStartResponse>(second_response)?;

    assert_eq!(approval_policy, AskForApproval::OnRequest);
    assert_eq!(reasoning_effort, Some(ReasoningEffort::High));

    let config_toml = std::fs::read_to_string(codex_home.path().join("config.toml"))?;
    let workspace_abs = workspace.path().to_path_buf().abs();
    let trusted_root = resolve_root_git_project_for_trust(LOCAL_FS.as_ref(), &workspace_abs)
        .await
        .unwrap_or(workspace_abs);
    let trusted_root_key = project_trust_key(trusted_root.as_path());
    assert!(config_toml.contains(&trusted_root_key));
    assert!(config_toml.contains("trust_level = \"trusted\""));

    Ok(())
}

#[tokio::test]
async fn thread_start_with_nested_git_cwd_trusts_repo_root() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let repo_root = TempDir::new()?;
    std::fs::create_dir(repo_root.path().join(".git"))?;
    let nested = repo_root.path().join("nested/project");
    std::fs::create_dir_all(&nested)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(nested.display().to_string()),
            sandbox: Some(SandboxMode::WorkspaceWrite),
            ..Default::default()
        })
        .await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;

    let config_toml = std::fs::read_to_string(codex_home.path().join("config.toml"))?;
    let nested_abs = nested.abs();
    let trusted_root = resolve_root_git_project_for_trust(LOCAL_FS.as_ref(), &nested_abs)
        .await
        .expect("git root should resolve");
    let trusted_root_key = project_trust_key(trusted_root.as_path());
    let nested_key = project_trust_key(&nested);
    assert!(config_toml.contains(&trusted_root_key));
    assert!(!config_toml.contains(&nested_key));

    Ok(())
}

#[tokio::test]
async fn thread_start_with_read_only_sandbox_does_not_persist_project_trust() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            ..Default::default()
        })
        .await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;

    let config_toml = std::fs::read_to_string(codex_home.path().join("config.toml"))?;
    assert!(!config_toml.contains("trust_level = \"trusted\""));
    assert!(!config_toml.contains(&workspace.path().display().to_string()));

    Ok(())
}

#[tokio::test]
async fn thread_start_preserves_untrusted_project_trust() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;
    let config_path = codex_home.path().join("config.toml");
    let workspace_key = workspace.path().display().to_string();
    let mut config_toml =
        std::fs::read_to_string(&config_path)?.parse::<toml_edit::DocumentMut>()?;
    config_toml["projects"][workspace_key.as_str()]["trust_level"] = toml_edit::value("untrusted");
    std::fs::write(&config_path, config_toml.to_string())?;
    let config_before = std::fs::read_to_string(&config_path)?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            sandbox: Some(SandboxMode::WorkspaceWrite),
            ..Default::default()
        })
        .await?;
    timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;

    let config_after = std::fs::read_to_string(&config_path)?;
    assert_eq!(config_after, config_before);

    Ok(())
}

#[tokio::test]
async fn thread_start_skips_trust_write_when_project_is_already_trusted() -> Result<()> {
    let server = create_mock_responses_server_repeating_assistant("Done").await;

    let codex_home = TempDir::new()?;
    create_config_toml_without_approval_policy(codex_home.path(), &server.uri())?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
model_reasoning_effort = "high"
"#,
    )?;
    set_project_trust_level(codex_home.path(), workspace.path(), TrustLevel::Trusted)?;
    let config_before = std::fs::read_to_string(codex_home.path().join("config.toml"))?;

    let mut mcp = McpProcess::new(codex_home.path()).await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().display().to_string()),
            sandbox: Some(SandboxMode::WorkspaceWrite),
            ..Default::default()
        })
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let ThreadStartResponse {
        approval_policy,
        reasoning_effort,
        ..
    } = to_response::<ThreadStartResponse>(response)?;

    assert_eq!(approval_policy, AskForApproval::OnRequest);
    assert_eq!(reasoning_effort, Some(ReasoningEffort::High));

    let config_after = std::fs::read_to_string(codex_home.path().join("config.toml"))?;
    assert_eq!(config_after, config_before);

    Ok(())
}

fn create_config_toml_without_approval_policy(
    codex_home: &Path,
    server_uri: &str,
) -> std::io::Result<()> {
    create_config_toml_with_optional_approval_policy(
        codex_home, server_uri, /*approval_policy*/ None,
    )
}

fn create_config_toml_with_optional_approval_policy(
    codex_home: &Path,
    server_uri: &str,
    approval_policy: Option<&str>,
) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    let approval_policy = approval_policy
        .map(|policy| format!("approval_policy = \"{policy}\"\n"))
        .unwrap_or_default();
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
{approval_policy}sandbox_mode = "read-only"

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

fn create_config_toml_with_profile_workspace_root(
    codex_home: &Path,
    server_uri: &str,
    profile_root: &Path,
) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    let profile_root_key = profile_root
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
default_permissions = "dev"
model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "{server_uri}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0

[permissions.dev.workspace_roots]
"{profile_root_key}" = true

[permissions.dev.filesystem.":workspace_roots"]
"." = "write"
"#,
        ),
    )
}

fn create_config_toml_with_chatgpt_base_url(
    codex_home: &Path,
    server_uri: &str,
    chatgpt_base_url: &str,
) -> std::io::Result<()> {
    let config_toml = codex_home.join("config.toml");
    std::fs::write(
        config_toml,
        format!(
            r#"
model = "mock-model"
approval_policy = "never"
sandbox_mode = "read-only"
chatgpt_base_url = "{chatgpt_base_url}"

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

fn create_config_toml_with_required_broken_mcp(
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

model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "{server_uri}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0

[mcp_servers.required_broken]
{required_broken_transport}
required = true
"#,
            required_broken_transport = broken_mcp_transport_toml()
        ),
    )
}

fn create_config_toml_with_optional_broken_mcp(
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

model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "{server_uri}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0

[mcp_servers.optional_broken]
{optional_broken_transport}
"#,
            optional_broken_transport = broken_mcp_transport_toml()
        ),
    )
}

#[cfg(target_os = "windows")]
fn broken_mcp_transport_toml() -> &'static str {
    r#"command = "cmd"
args = ["/C", "exit 1"]"#
}

#[cfg(not(target_os = "windows"))]
fn broken_mcp_transport_toml() -> &'static str {
    r#"command = "/bin/sh"
args = ["-c", "exit 1"]"#
}
