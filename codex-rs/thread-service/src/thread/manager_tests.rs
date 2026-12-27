use super::*;
use crate::config::test_config;
use crate::installation_id::INSTALLATION_ID_FILENAME;
use crate::session::SessionSettingsUpdate;
use crate::session::tests::make_session_and_context;
use crate::state_db_bridge::init_state_db;
use agent_runtime::AgentMetadata;
use extension_api::empty_extension_registry;
use features::Feature;
use core_test_support::PathBufExt;
use core_test_support::PathExt;
use core_test_support::responses::mount_models_once;
use futures::FutureExt;
use model_service_api::ModelCatalogRefresh;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::models::BaseInstructions;
use protocol::models::ContentItem;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::models::ResponseItem;
use protocol::openai_models::ModelsResponse;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::InitialHistory;
use protocol::protocol::InternalSessionSource;
use protocol::protocol::ResumedHistory;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::protocol::UserMessageEvent;
use protocol::user_input::UserInput;
use rollout::RolloutRecorder;
use rollout_api::ForkSnapshot;
use rollout_api::InterruptedTurnHistoryMarker;
use rollout_api::SnapshotTurnState;
use rollout_api::append_interrupted_boundary;
use rollout_api::interrupted_turn_history_marker;
use rollout_api::snapshot_turn_state;
use rollout_api::truncate_before_nth_user_message;
use std::time::Duration;
use tempfile::tempdir;
use thread_store_api::ReadThreadParams;
use wiremock::MockServer;

const TEST_INSTALLATION_ID: &str = "11111111-1111-4111-8111-111111111111";

#[tokio::test]
async fn agent_delete_termination_wait_returns_on_completion() {
    let thread_id = ThreadId::new();
    let started = std::time::Instant::now();
    wait_for_bounded_shutdown_termination(
        thread_id,
        AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT,
        "agent deletion",
        std::future::ready(()),
    )
    .await;
    assert!(started.elapsed() < AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn agent_delete_termination_wait_is_bounded_for_wedged_session_loop() {
    let thread_id = ThreadId::new();
    let started = tokio::time::Instant::now();
    wait_for_bounded_shutdown_termination(
        thread_id,
        AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT,
        "agent deletion",
        std::future::pending::<()>(),
    )
    .await;
    // Returns instead of hanging, and only after the configured deadline.
    assert_eq!(started.elapsed(), AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT);
}

// Guards the shared shutdown path against someone re-introducing a timeout
// there: a wedged session loop must keep this future pending so app-server can
// still classify it as `TimedOut` instead of `Complete`. If any timeout is put
// back into the shared path, this assertion goes red.
#[tokio::test(start_paused = true)]
async fn shared_shutdown_termination_wait_stays_unbounded_for_wedged_session_loop() {
    let mut wait = std::pin::pin!(wait_for_shared_shutdown_termination(
        std::future::pending::<()>(),
    ));
    assert!(futures::poll!(&mut wait).is_pending());
    // Advance far past any plausible future timeout so a re-introduced bound of
    // any length (not just ~10s) still trips this assertion.
    tokio::time::advance(Duration::from_secs(60 * 60)).await;
    assert!(
        futures::poll!(&mut wait).is_pending(),
        "shared shutdown wait must not resolve after the deletion deadline; \
         a timeout here would misreport a wedged loop as complete"
    );
}

#[tokio::test]
async fn archive_thread_for_agent_delete_uses_metadata_and_moves_rollout() -> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager.start_thread(config.clone()).await?;
    let thread_id = started.thread_id;
    started.thread.flush_rollout().await?;
    let rollout_path = started
        .thread
        .rollout_path()
        .expect("persisted thread should have a rollout path");

    assert!(
        manager
            .state
            .archive_thread_for_agent_delete(thread_id)
            .await?,
        "first archive must report a new archive"
    );
    assert!(
        !rollout_path.exists(),
        "rollout must be moved out of sessions"
    );
    let archived = state_db
        .as_ref()
        .unwrap()
        .get_thread(thread_id)
        .await?
        .expect("metadata row should remain");
    assert!(archived.archived_at.is_some());
    assert_ne!(archived.rollout_path, rollout_path);

    // Already-archived threads must not be archived again.
    assert!(
        !manager
            .state
            .archive_thread_for_agent_delete(thread_id)
            .await?,
        "second archive must report an already-archived thread"
    );
    assert_eq!(
        state_db
            .as_ref()
            .unwrap()
            .get_thread(thread_id)
            .await?
            .expect("metadata row should remain")
            .rollout_path,
        archived.rollout_path,
        "a no-op archive must not move the rollout again"
    );
    manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    Ok(())
}

#[tokio::test]
async fn resume_thread_from_rollout_succeeds_for_archived_rollout() -> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager.start_thread(config.clone()).await?;
    let thread_id = started.thread_id;
    started.thread.flush_rollout().await?;
    let _rollout_path = started
        .thread
        .rollout_path()
        .expect("persisted thread should have a rollout path");
    started.thread.shutdown_and_wait().await?;
    manager.remove_thread(&thread_id).await;

    // Archive the thread so its metadata row and rollout are archived; resume
    // reads archived threads (`include_archived = true`) and must be able to
    // write the resumed cwd back without turning the resume into a fatal error.
    assert!(
        manager
            .state
            .archive_thread_for_agent_delete(thread_id)
            .await?,
        "archive should report a new archive"
    );
    let archived = state_db
        .as_ref()
        .unwrap()
        .get_thread(thread_id)
        .await?
        .expect("archived metadata row should remain");
    let archived_rollout_path = archived.rollout_path.clone();
    assert!(archived.archived_at.is_some());

    let resumed = manager
        .resume_thread_from_rollout(
            config.clone(),
            archived_rollout_path,
            /*parent_trace*/ None,
        )
        .await
        .expect("archived rollout resume should succeed");
    assert_eq!(resumed.thread_id, thread_id);
    assert!(resumed.thread.is_running());

    // The resume must write back the resumed cwd while leaving the thread
    // archived (resume is not an implicit unarchive).
    let persisted = state_db
        .as_ref()
        .unwrap()
        .get_thread(thread_id)
        .await?
        .expect("resumed metadata row should remain");
    assert_eq!(persisted.cwd, config.cwd.to_path_buf());
    assert!(
        persisted.archived_at.is_some(),
        "resuming an archived thread must not implicitly unarchive it"
    );

    manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    Ok(())
}

#[tokio::test]
async fn archive_thread_for_agent_delete_reports_unknown_thread_as_not_archived()
-> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    assert!(
        !manager
            .state
            .archive_thread_for_agent_delete(ThreadId::new())
            .await?,
        "a thread with no durable record has nothing to archive"
    );
    Ok(())
}

#[tokio::test]
async fn archive_thread_for_agent_delete_treats_missing_rollout_as_nothing_to_archive()
-> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager.start_thread(config.clone()).await?;
    let thread_id = started.thread_id;
    started.thread.flush_rollout().await?;
    let rollout_path = started
        .thread
        .rollout_path()
        .expect("persisted thread should have a rollout path");
    manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;

    // Remove the whole rollout container (directory layout) or file (flat).
    // The metadata row must outlive it: the delete-path archive then has
    // nothing to archive and must report that rather than erroring.
    let rollout_container = rollout::rollout_container_path(&rollout_path);
    if rollout_container.is_dir() {
        std::fs::remove_dir_all(&rollout_container).expect("remove rollout container");
    } else {
        std::fs::remove_file(&rollout_container).expect("remove rollout file");
    }
    let metadata = state_db
        .as_ref()
        .unwrap()
        .get_thread(thread_id)
        .await?
        .expect("metadata row should still exist");
    // Precondition: the row must look unarchived, otherwise the fast path would
    // short-circuit on `archived` and this test would pass vacuously.
    assert!(
        metadata.archived_at.is_none(),
        "row must be unarchived so the test exercises the missing-rollout branch"
    );
    assert!(
        !manager
            .state
            .archive_thread_for_agent_delete(thread_id)
            .await?,
        "a metadata row whose rollout is gone has nothing to archive"
    );
    Ok(())
}

fn thread_store_from_config(
    config: &Config,
    state_db: Option<StateDbHandle>,
) -> Arc<dyn ThreadStore> {
    match &config.experimental_thread_store {
        crate::config::ThreadStoreConfig::Local => Arc::new(thread_store::LocalThreadStore::new(
            thread_store::LocalThreadStoreConfig::from_config(config),
            state_db,
        )),
        crate::config::ThreadStoreConfig::InMemory { id } => {
            thread_store::InMemoryThreadStore::for_id(id)
        }
    }
}

fn test_thread_service_manager(
    config: &Config,
    auth_manager: Arc<AuthManager>,
    thread_store: Arc<dyn ThreadStore>,
    state_db: Option<StateDbHandle>,
    installation_id: String,
) -> ThreadService {
    test_thread_service_manager_with_api_runtime(config, auth_manager, thread_store,
        state_db, installation_id, Arc::new(DisabledApiRuntimeFactory))
}

fn test_thread_service_manager_with_api_runtime(
    config: &Config,
    auth_manager: Arc<AuthManager>,
    thread_store: Arc<dyn ThreadStore>,
    state_db: Option<StateDbHandle>,
    installation_id: String,
    api_runtime_factory: SharedApiRuntimeFactory,
) -> ThreadService {
    test_thread_service_manager_with_startup_factory(
        config, auth_manager, thread_store, state_db, installation_id,
        api_runtime_factory, Arc::new(thread_store::DefaultLiveThreadFactory),
    )
}

fn test_thread_service_manager_with_startup_factory(
    config: &Config,
    auth_manager: Arc<AuthManager>,
    thread_store: Arc<dyn ThreadStore>,
    state_db: Option<StateDbHandle>,
    installation_id: String,
    api_runtime_factory: SharedApiRuntimeFactory,
    live_thread_factory: Arc<dyn LiveThreadFactory>,
) -> ThreadService {
    crate::test_support::set_thread_service_test_mode(/*enabled*/ true);
    let mut config = config.clone();
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let command_service = Arc::new(command_service::CommandService::new());
    let approval_service = Arc::new(approval_service::ApprovalService);
    let mcp_service = Arc::new(mcp_service::McpService::new(approval_service.clone()));
    ThreadService::new_with_openai_file_uploader(
        &config,
        crate::test_support::thread_auth_runtimes_from_auth_manager(auth_manager),
        SessionSource::Exec,
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        empty_extension_registry(),
        /*analytics_events_client*/ None,
        thread_store,
        state_db,
        live_thread_factory,
        installation_id,
        /*attestation_provider*/ None,
        crate::test_support::model_provider_factory_for_tests(),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        command_service,
        approval_service,
        Arc::new(goal_service::GoalService),
        Arc::new(mcp_service::DefaultMcpAuthRuntime),
        Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        Arc::new(DisabledOpenAiFileUploader),
        Arc::new(EmptyExecPolicyLoader),
        api_runtime_factory,
        Arc::new(DisabledNetworkProxyRuntimeFactory),
        Arc::new(DisabledSandboxRuntime),
        Arc::new(DisabledSessionTelemetryFactory),
        Arc::new(DisabledHookRuntimeFactory),
        Arc::new(DisabledMemoryToolDeveloperInstructionsProvider),
        Arc::new(DisabledSkillService),
        Arc::new(crate::test_support::DisabledToolServiceForTests),
        mcp_service,
    )
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn projected_resume_rejects_owner_replaced_during_apply() -> anyhow::Result<()> {
    use thread_service_api::{LiveThreadListenerRuntime, LiveThreadTurnRuntime};
    let temp = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth = AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let manager = test_thread_service_manager(
        &config, auth, thread_store_from_config(&config, None), None,
        TEST_INSTALLATION_ID.into(),
    );
    let original = manager.start_thread(config.clone()).await?;
    let mut replacement_config = config.clone();
    replacement_config.cwd = temp.path().join("replacement").abs();
    std::fs::create_dir_all(&replacement_config.cwd)?;
    let replacement = manager.start_thread(replacement_config).await?;
    let id = original.thread_id;
    let owner = manager.live_thread_listener_handle(id).await?.unwrap();
    let settings = crate::session::tests::hold_settings_update_for_test(&original.thread.codex.session).await;
    let mut applying = std::pin::pin!(manager.apply_live_thread_persisted_resume_metadata(
        id,
        Some(owner),
        Arc::new(config.clone()),
        config.cwd.clone(),
        None,
        None,
        None,
        None,
        thread_service_api::LiveThreadHooksPolicy::Rebuild,
    ));
    assert!(futures::poll!(&mut applying).is_pending());
    manager.state.threads.write().await.insert(id, replacement.thread.clone());
    drop(settings);
    assert!(matches!(applying.await, Err(ProtocolErr::ThreadNotFound(found)) if found == id));
    original.thread.shutdown_and_wait().await?;
    replacement.thread.shutdown_and_wait().await?;
    Ok(())
}

fn user_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}
fn assistant_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn contextual_user_interrupted_marker() -> ResponseItem {
    interrupted_turn_history_marker(InterruptedTurnHistoryMarker::ContextualUser)
        .expect("contextual-user interrupted marker should be enabled")
}

fn developer_interrupted_marker() -> ResponseItem {
    interrupted_turn_history_marker(InterruptedTurnHistoryMarker::Developer)
        .expect("developer interrupted marker should be enabled")
}

#[test]
fn truncates_before_requested_user_message() {
    let items = [
        user_msg("u1"),
        assistant_msg("a1"),
        assistant_msg("a2"),
        user_msg("u2"),
        assistant_msg("a3"),
        ResponseItem::Reasoning {
            id: "r1".to_string(),
            summary: vec![ReasoningItemReasoningSummary::SummaryText {
                text: "s".to_string(),
            }],
            content: None,
            encrypted_content: None,
        },
        ResponseItem::FunctionCall {
            id: None,
            call_id: "c1".to_string(),
            name: "tool".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
        },
        assistant_msg("a4"),
    ];

    let initial: Vec<RolloutItem> = items
        .iter()
        .cloned()
        .map(RolloutItem::ResponseItem)
        .collect();
    let truncated = truncate_before_nth_user_message(
        InitialHistory::Forked(initial),
        /*n*/ 1,
        &SnapshotTurnState {
            ends_mid_turn: false,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
    let got_items = truncated.get_rollout_items();
    let expected_items = vec![
        RolloutItem::ResponseItem(items[0].clone()),
        RolloutItem::ResponseItem(items[1].clone()),
        RolloutItem::ResponseItem(items[2].clone()),
    ];
    assert_eq!(
        serde_json::to_value(&got_items).unwrap(),
        serde_json::to_value(&expected_items).unwrap()
    );

    let initial2: Vec<RolloutItem> = items
        .iter()
        .cloned()
        .map(RolloutItem::ResponseItem)
        .collect();
    let truncated2 = truncate_before_nth_user_message(
        InitialHistory::Forked(initial2.clone()),
        /*n*/ 2,
        &SnapshotTurnState {
            ends_mid_turn: false,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
    assert_eq!(
        serde_json::to_value(truncated2.get_rollout_items()).unwrap(),
        serde_json::to_value(initial2).unwrap()
    );
}

#[test]
fn out_of_range_truncation_drops_only_unfinished_suffix_mid_turn() {
    let items = vec![
        RolloutItem::ResponseItem(user_msg("u1")),
        RolloutItem::ResponseItem(assistant_msg("a1")),
        RolloutItem::ResponseItem(user_msg("u2")),
        RolloutItem::ResponseItem(assistant_msg("partial")),
    ];

    let truncated = truncate_before_nth_user_message(
        InitialHistory::Forked(items.clone()),
        usize::MAX,
        &SnapshotTurnState {
            ends_mid_turn: true,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );

    assert_eq!(
        serde_json::to_value(truncated.get_rollout_items()).unwrap(),
        serde_json::to_value(items[..2].to_vec()).unwrap()
    );
}

#[test]
fn fork_thread_accepts_legacy_usize_snapshot_argument() {
    fn assert_legacy_snapshot_callsite(
        manager: &ThreadService,
        config: Config,
        path: std::path::PathBuf,
    ) {
        let _future = manager.fork_thread(
            usize::MAX,
            config,
            path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        );
    }

    let _: fn(&ThreadService, Config, std::path::PathBuf) = assert_legacy_snapshot_callsite;
}

#[test]
fn out_of_range_truncation_drops_pre_user_active_turn_prefix() {
    let items = vec![
        RolloutItem::ResponseItem(user_msg("u1")),
        RolloutItem::ResponseItem(assistant_msg("a1")),
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: "turn-2".to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        })),
        RolloutItem::ResponseItem(user_msg("u2")),
        RolloutItem::ResponseItem(assistant_msg("partial")),
    ];

    let snapshot_state = snapshot_turn_state(&InitialHistory::Forked(items.clone()));
    assert_eq!(
        snapshot_state,
        SnapshotTurnState {
            ends_mid_turn: true,
            active_turn_id: Some("turn-2".to_string()),
            active_turn_start_index: Some(2),
        },
    );

    let truncated = truncate_before_nth_user_message(
        InitialHistory::Forked(items.clone()),
        usize::MAX,
        &snapshot_state,
    );

    assert_eq!(
        serde_json::to_value(truncated.get_rollout_items()).unwrap(),
        serde_json::to_value(items[..2].to_vec()).unwrap()
    );
}

#[tokio::test]
async fn ignores_session_prefix_messages_when_truncating() {
    let (session, turn_context) = make_session_and_context().await;
    let mut items = session.build_initial_context(&turn_context).await;
    items.push(user_msg("feature request"));
    items.push(assistant_msg("ack"));
    items.push(user_msg("second question"));
    items.push(assistant_msg("answer"));

    let rollout_items: Vec<RolloutItem> = items
        .iter()
        .cloned()
        .map(RolloutItem::ResponseItem)
        .collect();

    let truncated = truncate_before_nth_user_message(
        InitialHistory::Forked(rollout_items),
        /*n*/ 1,
        &SnapshotTurnState {
            ends_mid_turn: false,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
    let got_items = truncated.get_rollout_items();

    let expected: Vec<RolloutItem> = vec![
        RolloutItem::ResponseItem(items[0].clone()),
        RolloutItem::ResponseItem(items[1].clone()),
        RolloutItem::ResponseItem(items[2].clone()),
        RolloutItem::ResponseItem(items[3].clone()),
    ];

    assert_eq!(
        serde_json::to_value(&got_items).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
}

#[tokio::test]
async fn shutdown_all_threads_bounded_submits_shutdown_to_every_thread() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let thread_1 = manager
        .start_thread(config.clone())
        .await
        .expect("start first thread")
        .thread_id;
    config.cwd = temp_dir.path().join("second-project").abs();
    std::fs::create_dir_all(&config.cwd).expect("create second project");
    let thread_2 = manager
        .start_thread(config.clone())
        .await
        .expect("start second thread")
        .thread_id;

    let report = manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;

    let mut expected_completed = vec![thread_1, thread_2];
    expected_completed.sort_by_key(std::string::ToString::to_string);
    assert_eq!(report.completed, expected_completed);
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    assert!(manager.list_thread_ids().await.is_empty());
}

#[tokio::test]
async fn start_thread_rejects_explicit_local_environment_when_default_provider_is_disabled() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let runtime_paths = exec_server_api::ExecServerRuntimePaths::new(
        std::env::current_exe().expect("current exe path"),
        /*codex_linux_sandbox_exe*/ None,
    )
    .expect("runtime paths");
    let environment_manager = Arc::new(
        exec_server::EnvironmentManager::create_for_tests(
            Some("none".to_string()),
            runtime_paths,
        )
        .await,
    );
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        environment_manager,
    );

    let result = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: vec![TurnEnvironmentSelection {
                environment_id: "local".to_string(),
                cwd: config.cwd.clone(),
            }],
        })
        .await;
    let err = match result {
        Ok(_) => panic!("explicit local environment should not resolve when provider is disabled"),
        Err(err) => err,
    };

    assert_eq!(err.to_string(), "unknown turn environment id `local`");
    assert!(manager.list_thread_ids().await.is_empty());
}

// Paused clock: `start_thread` schedules a startup-prewarm websocket connect
// whose failure timeout would otherwise wait out real wall-clock time. The
// test only asserts on the materialized environment context, so advancing the
// virtual clock past that timeout is correct.
#[tokio::test(start_paused = true)]
async fn start_thread_uses_all_default_environments_from_codex_home() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::write(
        config.codex_home.join("environments.toml"),
        r#"
default = "dev"

[[environments]]
id = "dev"
program = "ssh"
args = ["dev", "cd /tmp && true"]
"#,
    )
    .expect("write environments.toml");

    let runtime_paths = exec_server_api::ExecServerRuntimePaths::new(
        std::env::current_exe().expect("current exe path"),
        /*codex_linux_sandbox_exe*/ None,
    )
    .expect("runtime paths");
    let environment_manager = Arc::new(
        exec_server::EnvironmentManager::from_codex_home(
            config.codex_home.clone(),
            runtime_paths,
        )
        .await
        .expect("environment manager"),
    );
    assert_eq!(
        environment_manager.default_environment_ids(),
        vec!["dev".to_string(), "local".to_string()]
    );

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        environment_manager,
    );

    let thread = manager
        .start_thread(config)
        .await
        .expect("thread should start");

    let prompt_items = crate::prompt_debug::build_prompt_input_from_session(
        Arc::clone(&thread.thread.codex.session),
        Vec::<UserInput>::new(),
    )
    .await
    .expect("prompt input");
    let environment_context = prompt_items
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { content, .. } => Some(content),
            _ => None,
        })
        .flatten()
        .find_map(|content| match content {
            ContentItem::InputText { text } if text.contains("<environment_context>") => {
                Some(text.as_str())
            }
            _ => None,
        })
        .expect("environment context prompt item");
    assert!(environment_context.contains("<environments>"));
    let cwd = thread.session_configured.cwd.display().to_string();
    let dev_entry = format!(
        r#"<environment id="dev">
      <cwd>{cwd}</cwd>
      <shell>"#
    );
    let local_entry = format!(
        r#"<environment id="local">
      <cwd>{cwd}</cwd>
      <shell>"#
    );
    let dev_position = environment_context
        .find(&dev_entry)
        .expect("dev environment entry");
    let local_position = environment_context
        .find(&local_entry)
        .expect("local environment entry");
    assert!(dev_position < local_position);
    assert!(!environment_context.contains("\n  <cwd>"));
    assert!(!environment_context.contains("\n  <shell>"));
}

#[tokio::test]
async fn ephemeral_root_start_preserves_default_identity_without_persistence() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("ephemeral-project").abs();
    config.ephemeral = true;
    // Static model metadata plus disabled API runtime: no model/network request.
    config.model_catalog = Some(model_service::bundled_models_response().expect("bundled models"));
    std::fs::create_dir_all(&config.codex_home).expect("create home");
    std::fs::create_dir_all(&config.cwd).expect("create cwd");
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
        thread_store_from_config(&config, None),
        None,
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager.start_thread_with_options(StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: Some(SessionSource::VSCode),
        agent_metadata: None,
        thread_source: Some(ThreadSource::User),
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    }).await.unwrap_or_else(|err| panic!("ephemeral root startup failed: {err}"));
    let snapshot = started.thread.config_snapshot().await;
    assert_eq!(snapshot.cwd, config.cwd);
    assert!(snapshot.ephemeral);
    assert_eq!(
        manager.agent_control().get_agent_metadata(started.thread_id)
            .and_then(|metadata| metadata.agent_path),
        None,
    );
    assert!(started.session_configured.rollout_path.is_none());
    assert!(started.thread.rollout_path().is_none());
    assert!(started.thread.state_db().is_none());
    assert!(started.thread.codex.session.live_thread().is_none());
    assert!(!config.codex_home.join("sessions").exists());
    assert_eq!(crate::session::tests::root_mode_for_startup_test(
        &started.thread.codex.session).await, None);
    manager.state.shutdown_live_thread(started.thread_id).await.expect("shutdown");
}

#[derive(Default)]
struct StartupPersistenceProbe {
    creates: std::sync::atomic::AtomicUsize,
    created_ids: std::sync::Mutex<Vec<ThreadId>>,
    updates: std::sync::atomic::AtomicUsize,
    shutdowns: std::sync::atomic::AtomicUsize,
    shutdown_notify: tokio::sync::Notify,
    fail_update: AtomicBool,
}

struct StartupProbeFactory(Arc<StartupPersistenceProbe>);
struct StartupProbeHandle {
    inner: thread_store_api::SharedLiveThread,
    probe: Arc<StartupPersistenceProbe>,
}

impl LiveThreadFactory for StartupProbeFactory {
    fn create(
        &self, store: Arc<dyn ThreadStore>, params: thread_store_api::CreateThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::SharedLiveThread>> {
        Box::pin(async move {
            self.0.creates.fetch_add(1, Ordering::SeqCst);
            self.0.created_ids.lock().expect("probe lock").push(params.thread_id);
            let inner = thread_store::DefaultLiveThreadFactory.create(store, params).await?;
            Ok(Arc::new(StartupProbeHandle { inner, probe: self.0.clone() })
                as thread_store_api::SharedLiveThread)
        })
    }

    fn resume(
        &self, store: Arc<dyn ThreadStore>, params: thread_store_api::ResumeThreadParams,
    ) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::SharedLiveThread>> {
        Box::pin(async move {
            thread_store::DefaultLiveThreadFactory.resume(store, params).await
        })
    }
}

impl thread_store_api::LiveThreadHandle for StartupProbeHandle {
    fn append_items<'a>(&'a self, items: &'a [RolloutItem])
        -> thread_store_api::ThreadStoreFuture<'a, thread_store_api::ThreadStoreResult<()>> {
        self.inner.append_items(items)
    }
    fn persist(&self) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.persist()
    }
    fn flush(&self) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.flush()
    }
    fn shutdown(&self) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        Box::pin(async move {
            self.inner.shutdown().await?;
            self.probe.shutdowns.fetch_add(1, Ordering::SeqCst);
            self.probe.shutdown_notify.notify_one();
            Ok(())
        })
    }
    fn discard(&self) -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.discard()
    }
    fn load_history(&self, include_archived: bool)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::StoredThreadHistory>> {
        self.inner.load_history(include_archived)
    }
    fn read_thread(&self, include_archived: bool, include_history: bool)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>> {
        self.inner.read_thread(include_archived, include_history)
    }
    fn update_memory_mode(&self, mode: protocol::protocol::ThreadMemoryMode, include_archived: bool)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<()>> {
        self.inner.update_memory_mode(mode, include_archived)
    }
    fn update_metadata(&self, patch: thread_store_api::ThreadMetadataPatch, include_archived: bool)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::StoredThread>> {
        Box::pin(async move {
            self.probe.updates.fetch_add(1, Ordering::SeqCst);
            if self.probe.fail_update.swap(false, Ordering::SeqCst) {
                return Err(thread_store_api::ThreadStoreError::Internal {
                    message: "injected startup metadata failure".to_string(),
                });
            }
            self.inner.update_metadata(patch, include_archived).await
        })
    }
    fn set_title_if_absent(&self, title: String, include_archived: bool)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<thread_store_api::ThreadTitleUpdate>> {
        self.inner.set_title_if_absent(title, include_archived)
    }
    fn local_rollout_path(&self)
        -> thread_store_api::ThreadStoreFuture<'_, thread_store_api::ThreadStoreResult<Option<std::path::PathBuf>>> {
        self.inner.local_rollout_path()
    }
}

#[tokio::test]
async fn ephemeral_root_start_modes_keep_memory_identity_and_skip_durable_factory() {
    use protocol::protocol::RootThreadMode;
    for (mode, explicit_path) in [
        (None, Some("/explicit_root")),
        (Some(RootThreadMode::Chat), Some("/chat_root")),
        (Some(RootThreadMode::Project), Some("/project_root")),
        (Some(RootThreadMode::Project), None),
    ] {
        let temp_dir = tempdir().expect("tempdir");
        let mut config = test_config().await;
        config.codex_home = temp_dir.path().join("codex-home").abs();
        config.cwd = temp_dir.path().join("workspace").abs();
        config.ephemeral = true;
        config.model_catalog = Some(model_service::bundled_models_response().expect("models"));
        std::fs::create_dir_all(&config.codex_home).expect("home");
        std::fs::create_dir_all(&config.cwd).expect("cwd");
        let probe = Arc::new(StartupPersistenceProbe::default());
        let manager = test_thread_service_manager_with_startup_factory(
            &config, AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
            thread_store_from_config(&config, None), None, TEST_INSTALLATION_ID.to_string(),
            Arc::new(DisabledApiRuntimeFactory), Arc::new(StartupProbeFactory(probe.clone())),
        );
        let expected_path = if mode == Some(RootThreadMode::Chat) {
            Some(
                AgentPath::try_from("/chat_0123456789abcdef0123456789abcdef")
                    .expect("chat root path"),
            )
        } else {
            explicit_path.map(|p| AgentPath::try_from(p).expect("path"))
        };
        let metadata = Some(AgentMetadata {
            agent_path: expected_path.clone(),
            agent_role: Some("test-role".into()),
            ..Default::default()
        });
        let options = || StartThreadOptions {
            config: config.clone(), initial_history: InitialHistory::New,
            session_source: Some(SessionSource::VSCode), agent_metadata: metadata.clone(),
            thread_source: Some(ThreadSource::User), dynamic_tools: Vec::new(),
            persist_extended_history: false, metrics_service_name: None,
            parent_trace: None, environments: Vec::new(),
        };
        let started = manager.start_thread_with_options_and_root_mode(options(), mode)
            .await.unwrap_or_else(|err| panic!("mode {mode:?}: {err}"));
        let snapshot = started.thread.config_snapshot().await;
        assert!(snapshot.ephemeral);
        // Role is retained even when the client-supplied path is absent: only
        // `agent_path` is client-owned/cleared, the role still materializes.
        assert_eq!(snapshot.root_agent_role.as_deref(), Some("test-role"));
        assert_eq!(snapshot.cwd, config.cwd);
        assert_eq!(crate::session::tests::root_mode_for_startup_test(
            &started.thread.codex.session).await, mode);
        let registered = manager.agent_control().get_agent_metadata(started.thread_id);
        assert_eq!(registered.as_ref().and_then(|m| m.agent_path.clone()), None);
        assert_eq!(registered.and_then(|m| m.agent_role), Some("test-role".into()));
        assert!(started.session_configured.rollout_path.is_none());
        assert!(started.thread.rollout_path().is_none());
        assert!(started.thread.state_db().is_none());
        assert!(started.thread.codex.session.live_thread().is_none());
        assert!(!config.codex_home.join("sessions").exists());
        assert_eq!(probe.creates.load(Ordering::SeqCst), 0);
        assert_eq!(probe.updates.load(Ordering::SeqCst), 0);
        {
            let second = manager
                .start_thread_with_options_and_root_mode(options(), mode)
                .await
                .unwrap_or_else(|err| panic!("mode {mode:?}: same path root must start: {err}"));
            assert_eq!(manager.list_thread_ids().await.len(), 2);
            manager
                .state
                .shutdown_live_thread(second.thread_id)
                .await
                .expect("shutdown second");
        }
        manager.state.shutdown_live_thread(started.thread_id).await.expect("shutdown");
    }
}

#[tokio::test]
async fn persistent_root_start_checks_metadata_write_and_releases_failed_reservation() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("workspace").abs();
    config.model_catalog = Some(model_service::bundled_models_response().expect("models"));
    std::fs::create_dir_all(&config.codex_home).expect("home");
    std::fs::create_dir_all(&config.cwd).expect("cwd");
    let store = thread_store_from_config(&config, None);
    let probe = Arc::new(StartupPersistenceProbe::default());
    probe.fail_update.store(true, Ordering::SeqCst);
    let manager = test_thread_service_manager_with_startup_factory(
        &config, AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
        store.clone(), None, TEST_INSTALLATION_ID.to_string(),
        Arc::new(DisabledApiRuntimeFactory), Arc::new(StartupProbeFactory(probe.clone())),
    );
    let options = || StartThreadOptions {
        config: config.clone(), initial_history: InitialHistory::New,
        session_source: Some(SessionSource::VSCode),
        agent_metadata: Some(AgentMetadata {
            agent_role: Some("test-role".into()),
            ..Default::default()
        }),
        thread_source: Some(ThreadSource::User), dynamic_tools: Vec::new(),
        persist_extended_history: false, metrics_service_name: None,
        parent_trace: None, environments: Vec::new(),
    };
    let mode = Some(protocol::protocol::RootThreadMode::Project);
    let error = manager.start_thread_with_options_and_root_mode(options(), mode)
        .await.err().expect("metadata failure must be checked");
    assert!(error.to_string().contains("failed to persist root agent metadata"));
    assert!(error.to_string().contains("injected startup metadata failure"));
    assert!(manager.list_thread_ids().await.is_empty());
    assert_eq!(probe.updates.load(Ordering::SeqCst), 1);
    assert_eq!(probe.shutdowns.load(Ordering::SeqCst), 1);
    let failed_id = probe.created_ids.lock().expect("probe lock")[0];
    assert!(manager.agent_control().get_agent_metadata(failed_id).is_none());
    // Root paths are no longer reserved, so reusing the same path after a
    // failed create is always allowed.
    // A failed persistent create can leave durable metadata; use a new path for
    // the healthy control, rather than assuming rollback deletes stored facts.
    let started = manager.start_thread_with_options_and_root_mode(options(), mode)
        .await.expect("healthy persistent write");
    assert_eq!(probe.updates.load(Ordering::SeqCst), 2);
    started.thread.flush_rollout().await.expect("flush persistent metadata");
    let stored = store.read_thread(ReadThreadParams {
        thread_id: started.thread_id, include_archived: true, include_history: false,
    }).await.expect("read actual stored thread");
    assert_eq!(stored.agent_path, None);
    assert_eq!(stored.agent_role.as_deref(), Some("test-role"));
    assert_eq!(stored.root_thread_mode, mode);
    assert_eq!(stored.cwd, config.cwd.to_path_buf());
    assert!(started.session_configured.rollout_path.is_some());
    assert_eq!(manager.agent_control().get_agent_metadata(started.thread_id)
        .and_then(|m| m.agent_path), None);
    manager.state.shutdown_live_thread(started.thread_id).await.expect("shutdown");
}

#[tokio::test(start_paused = true)]
async fn persistent_root_metadata_failure_bounds_cleanup_of_a_wedged_session_loop() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("workspace").abs();
    config.model_catalog = Some(model_service::bundled_models_response().expect("models"));
    std::fs::create_dir_all(&config.codex_home).expect("home");
    std::fs::create_dir_all(&config.cwd).expect("cwd");
    let store = thread_store_from_config(&config, None);
    let probe = Arc::new(StartupPersistenceProbe::default());
    probe.fail_update.store(true, Ordering::SeqCst);
    let manager = test_thread_service_manager_with_startup_factory(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
        store.clone(),
        None,
        TEST_INSTALLATION_ID.to_string(),
        Arc::new(DisabledApiRuntimeFactory),
        Arc::new(StartupProbeFactory(probe.clone())),
    );
    *manager
        .state
        .session_loop_termination_override
        .lock()
        .expect("override lock") =
        Some(futures::future::pending::<()>().boxed().shared());
    let options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: Some(SessionSource::VSCode),
        agent_metadata: Some(AgentMetadata {
            agent_role: Some("test-role".into()),
            ..Default::default()
        }),
        thread_source: Some(ThreadSource::User),
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };

    let started = tokio::time::Instant::now();
    let result = tokio::time::timeout(
        METADATA_FAILURE_SHUTDOWN_TERMINATION_TIMEOUT + Duration::from_secs(1),
        manager.start_thread_with_options_and_root_mode(
            options(),
            Some(protocol::protocol::RootThreadMode::Project),
        ),
    )
    .await
    .expect("metadata failure cleanup must not wait forever for a wedged session loop");
    let error = result
        .err()
        .expect("metadata failure must still be returned");
    assert!(
        error
            .to_string()
            .contains("failed to persist root agent metadata")
    );
    assert!(
        error
            .to_string()
            .contains("injected startup metadata failure")
    );
    assert!(
        started.elapsed() >= METADATA_FAILURE_SHUTDOWN_TERMINATION_TIMEOUT,
        "cleanup must wait up to the configured bounded deadline"
    );
    assert!(
        manager.list_thread_ids().await.is_empty(),
        "the failed thread must be removed even when its loop never terminates"
    );
    tokio::time::timeout(
        Duration::from_secs(1),
        probe.shutdown_notify.notified(),
    )
    .await
    .expect("the session loop must complete its persistence shutdown");
    assert_eq!(probe.updates.load(Ordering::SeqCst), 1);
    assert_eq!(probe.shutdowns.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn pathless_roots_do_not_register_root_agent_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: None,
        thread_source: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };

    let first = manager
        .start_thread_with_options(start_options())
        .await
        .expect("first thread should start");
    let second = manager
        .start_thread_with_options(start_options())
        .await
        .expect("second pathless root should start");
    assert_eq!(manager.list_thread_ids().await.len(), 2);
    for thread_id in [first.thread_id, second.thread_id] {
        assert_eq!(
            manager
                .agent_control()
                .get_agent_metadata(thread_id)
                .and_then(|metadata| metadata.agent_path),
            None
        );
    }
}

#[tokio::test]
async fn concurrent_pathless_roots_do_not_register_root_agent_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: None,
        thread_source: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };

    let (first, second) = tokio::join!(
        manager.start_thread_with_options(start_options()),
        manager.start_thread_with_options(start_options())
    );

    let first = first.expect("first concurrent root should start");
    let second = second.expect("second concurrent root should start");
    assert_eq!(manager.list_thread_ids().await.len(), 2);
    for thread_id in [first.thread_id, second.thread_id] {
        assert_eq!(
            manager
                .agent_control()
                .get_agent_metadata(thread_id)
                .and_then(|metadata| metadata.agent_path),
            None
        );
    }
}

#[tokio::test]
async fn concurrent_pathless_roots_with_the_same_cwd_both_start_without_derived_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );

    let (first, second) = tokio::join!(
        manager.start_thread(config.clone()),
        manager.start_thread(config.clone())
    );

    // Pathless roots no longer derive a path from cwd, so both start with no
    // agent_path and there is no derived-path collision.
    let first = first.expect("first pathless root should start");
    let second = second.expect("second pathless root should start");
    assert_eq!(manager.list_thread_ids().await.len(), 2);
    for thread_id in [first.thread_id, second.thread_id] {
        assert_eq!(
            manager
                .agent_control()
                .get_agent_metadata(thread_id)
                .and_then(|metadata| metadata.agent_path),
            None
        );
    }
}

#[tokio::test]
async fn resume_and_fork_do_not_register_root_agent_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("start source thread");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread");
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove source thread");

    // A fresh fork does not carry the source's client-owned path (fork passes
    // no agent_metadata), so it starts without claiming that path.
    let forked = manager
        .fork_thread_from_history(
            ForkSnapshot::Interrupted,
            config.clone(),
            InitialHistory::Resumed(ResumedHistory {
                conversation_id: source.thread_id,
                history: vec![RolloutItem::ResponseItem(user_msg("fork me"))],
                rollout_path: source.thread.rollout_path(),
            }),
            /*agent_metadata*/ None,
            /*root_thread_mode*/ None,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fresh fork should start");
    assert_eq!(
        manager
            .agent_control()
            .get_agent_metadata(forked.thread_id)
            .and_then(|metadata| metadata.agent_path),
        None
    );
    manager
        .remove_thread(&forked.thread_id)
        .await
        .expect("remove fork thread");

    let resume = || {
        manager.resume_thread_with_history(
            config.clone(),
            InitialHistory::Resumed(ResumedHistory {
                conversation_id: source.thread_id,
                history: vec![RolloutItem::ResponseItem(user_msg("resume me"))],
                rollout_path: source.thread.rollout_path(),
            }),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
    };
    let (first_resume, second_resume) = tokio::join!(resume(), resume());
    assert!(first_resume.is_ok() || second_resume.is_ok());
    if let Err(error) = first_resume.as_ref() {
        assert!(error.to_string().contains("already being resumed"));
    }
    if let Err(error) = second_resume.as_ref() {
        assert!(error.to_string().contains("already being resumed"));
    }
    if let (Ok(first), Ok(second)) = (&first_resume, &second_resume) {
        assert!(Arc::ptr_eq(&first.thread, &second.thread));
    }
    let resumed = first_resume
        .ok()
        .or_else(|| second_resume.ok())
        .expect("explicit thread id resume may reclaim its persisted path");
    assert_eq!(resumed.thread_id, source.thread_id);
    assert_eq!(
        manager
            .agent_control()
            .get_agent_metadata(resumed.thread_id)
            .and_then(|metadata| metadata.agent_path),
        None
    );
    assert_eq!(manager.list_thread_ids().await, vec![source.thread_id]);
}

#[tokio::test]
async fn fork_thread_copies_source_role_file_and_applies_pending_role_after_compact()
-> anyhow::Result<()> {
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("project").abs();
    std::fs::create_dir_all(&config.codex_home)?;
    std::fs::create_dir_all(&config.cwd)?;

    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );
    let source = manager.start_thread(config.clone()).await?;
    source.thread.ensure_rollout_materialized().await;
    source.thread.flush_rollout().await?;
    let source_rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    let role_description = "Forked owner role.";
    let role_instructions = "Pending fork role instructions that the source never compacted.";
    crate::role_file::write_role_file(
        &source_rollout_path,
        Some(role_description),
        role_instructions,
    )
    .await?;
    let source_role_contents = std::fs::read_to_string(
        crate::role_file::role_file_path_for_rollout(&source_rollout_path),
    )?;

    let mut fork_config = config.clone();
    fork_config.cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_config.cwd)?;
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            fork_config,
            source_rollout_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await?;
    let fork_rollout_path = forked
        .thread
        .rollout_path()
        .expect("fork rollout path should exist");
    let fork_role_path = crate::role_file::role_file_path_for_rollout(&fork_rollout_path);
    let fork_role_contents = std::fs::read_to_string(&fork_role_path)?;
    assert_eq!(
        fork_role_contents, source_role_contents,
        "fork must copy the source role.md, including pending edits"
    );
    assert_eq!(
        crate::session::tests::durable_agent_role_for_test(&forked.thread.codex.session).await,
        (
            Some(role_description.to_string()),
            Some(role_instructions.to_string())
        ),
        "fork startup must load the copied role.md into its session configuration"
    );
    assert_eq!(
        crate::session::tests::role_file_path_for_test(&forked.thread.codex.session)
            .await
            .as_deref(),
        Some(fork_role_path.as_path()),
        "fork must attach its copied role.md as the writable role file"
    );

    let turn = forked.thread.codex.session.new_default_turn().await?;
    let fresh = forked
        .thread
        .codex
        .session
        .build_fresh_compact_initial_context(turn.as_ref())
        .await?;
    let role_fact = fresh
        .initialization_display_item
        .sections
        .iter()
        .find_map(|section| match &section.structured {
            Some(protocol::protocol::InitContextStructured::AgentRole(fact)) => Some(fact),
            _ => None,
        })
        .expect("fork init context must carry the agent role fact");
    let expected_role_path = fork_role_path.display().to_string();
    assert_eq!(
        role_fact.role_file_path.as_deref(),
        Some(expected_role_path.as_str()),
        "fork init context must expose the role.md path so the agent can maintain it"
    );

    forked
        .thread
        .codex
        .session
        .replace_compacted_history(
            vec![],
            vec![],
            None,
            protocol::protocol::CompactedItem {
                message: "compact forked role".to_string(),
                replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            },
            None,
        )
        .await?;
    assert_eq!(
        forked
            .thread
            .codex
            .session
            .base_instructions_for_turn()
            .await,
        role_instructions,
        "compacting the fork must apply the copied pending role"
    );

    forked.thread.shutdown_and_wait().await?;
    manager
        .remove_thread(&forked.thread_id)
        .await
        .expect("remove fork thread");
    source.thread.shutdown_and_wait().await?;
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove source thread");
    Ok(())
}

#[tokio::test]
async fn fork_from_history_keeps_clean_base_when_source_base_is_agent_role() -> anyhow::Result<()> {
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("project").abs();
    std::fs::create_dir_all(&config.codex_home)?;
    std::fs::create_dir_all(&config.cwd)?;

    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );
    let source = manager.start_thread(config.clone()).await?;
    let model_base =
        crate::session::tests::clean_base_instructions_for_test(&source.thread.codex.session)
            .await;
    source.thread.shutdown_and_wait().await?;
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove source thread");

    let role_base = "Role base instructions that must stay applied after fork.";
    let source_thread_id = ThreadId::new();
    let source_history = InitialHistory::Resumed(ResumedHistory {
        conversation_id: source_thread_id,
        history: vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: source_thread_id,
                cwd: config.cwd.to_path_buf(),
                base_instructions: Some(BaseInstructions {
                    text: role_base.to_string(),
                }),
                ..Default::default()
            },
            git: None,
        })],
        rollout_path: None,
    });
    let source_agent_metadata = AgentMetadata {
        agent_role: Some("forked-role".to_string()),
        agent_role_description: Some("Forked role.".to_string()),
        agent_role_instructions: Some(role_base.to_string()),
        applied_base_instructions: Some(role_base.to_string()),
        ..Default::default()
    };

    let mut fork_config = config.clone();
    fork_config.base_instructions = None;
    fork_config.cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_config.cwd)?;
    let forked = manager
        .fork_thread_from_history(
            ForkSnapshot::Interrupted,
            fork_config,
            source_history,
            Some(source_agent_metadata),
            /*root_thread_mode*/ None,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await?;

    assert_eq!(
        forked.thread.codex.session.base_instructions_for_turn().await,
        role_base,
        "fork must keep the source role base applied"
    );
    let fork_clean_base =
        crate::session::tests::clean_base_instructions_for_test(&forked.thread.codex.session)
            .await;
    let fork_durable_role =
        crate::session::tests::durable_agent_role_for_test(&forked.thread.codex.session).await;
    assert_eq!(
        fork_clean_base,
        model_base,
        "fork must recompute the clean base instead of treating the source role base as clean"
    );
    assert_eq!(
        fork_durable_role,
        (
            Some("Forked role.".to_string()),
            Some(role_base.to_string())
        )
    );

    forked.thread.shutdown_and_wait().await?;
    manager
        .remove_thread(&forked.thread_id)
        .await
        .expect("remove fork thread");
    Ok(())
}

#[tokio::test]
async fn concurrent_cold_resume_of_same_thread_id_reuses_one_live_thread() {
    let temp_dir = tempdir().expect("tempdir");
    let mut base_config = test_config().await;
    base_config.codex_home = temp_dir.path().join("codex-home").abs();
    base_config.cwd = temp_dir.path().join("original").abs();
    std::fs::create_dir_all(&base_config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&base_config.cwd).expect("create original cwd");
    let mut first_config = base_config.clone();
    first_config.cwd = temp_dir.path().join("first").abs();
    let mut second_config = base_config.clone();
    second_config.cwd = temp_dir.path().join("second").abs();
    std::fs::create_dir_all(&first_config.cwd).expect("create first cwd");
    std::fs::create_dir_all(&second_config.cwd).expect("create second cwd");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&base_config).await;
    let manager = test_thread_service_manager(
        &base_config,
        auth_manager,
        thread_store_from_config(&base_config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );
    let source = manager
        .start_thread(base_config.clone())
        .await
        .expect("start persisted source thread");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown persisted source thread");
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove source from live registry");
    let thread_id = source.thread_id;
    let rollout_path = source.thread.rollout_path();
    let resume = |config: Config| {
        manager.resume_thread_with_history(
            config,
            InitialHistory::Resumed(ResumedHistory {
                conversation_id: thread_id,
                history: vec![RolloutItem::ResponseItem(user_msg("resume"))],
                rollout_path: rollout_path.clone(),
            }),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
    };
    let (missed_tx, missed_rx) = tokio::sync::oneshot::channel();
    let (continue_tx, continue_rx) = tokio::sync::oneshot::channel();
    *manager
        .state
        .resume_before_claim_hook
        .lock()
        .expect("lock resume hook") = Some(Arc::new(ResumeBeforeClaimHook {
        missed_tx: std::sync::Mutex::new(Some(missed_tx)),
        continue_rx: tokio::sync::Mutex::new(Some(continue_rx)),
    }));

    let first_resume = resume(first_config);
    let second_resume = async {
        missed_rx
            .await
            .expect("first resume should miss live state");
        let result = resume(second_config).await;
        continue_tx
            .send(())
            .expect("release first resume after second completes");
        result
    };
    let (first, second) = tokio::join!(first_resume, second_resume);
    let first = first.expect("first resume should reuse second live thread");
    let second = second.expect("second resume should materialize the thread");
    assert!(Arc::ptr_eq(&first.thread, &second.thread));
    assert_eq!(manager.list_thread_ids().await, vec![thread_id]);
    let turn = first
        .thread
        .codex
        .session
        .new_turn_with_sub_id("consistency".to_string(), SessionSettingsUpdate::default())
        .await
        .expect("build live turn context");
    let selected_environment = turn
        .environments
        .primary()
        .expect("live turn should have a selected environment");
    assert_eq!(
        selected_environment.cwd,
        temp_dir.path().join("second").abs()
    );
    let persisted = state_db
        .as_ref()
        .expect("sqlite state db should be available")
        .get_thread(thread_id)
        .await
        .expect("read persisted thread")
        .expect("persisted thread metadata");
    assert_eq!(
        persisted.cwd,
        std::fs::canonicalize(temp_dir.path().join("second"))
            .expect("canonicalize persisted winner cwd")
    );
}

#[tokio::test]
async fn live_fork_with_parent_cwd_materializes_as_non_root() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let parent = manager
        .start_thread(config.clone())
        .await
        .expect("start parent thread");

    let forked = manager
        .fork_live_thread_from_current_history(
            parent.thread_id,
            ForkSnapshot::Interrupted,
            config,
            Some(SessionSource::SubAgent(
                protocol::protocol::SubAgentSource::Compact,
            )),
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("live fork should not compete for the parent root path");

    assert_ne!(forked.thread_id, parent.thread_id);
    assert!(
        manager
            .agent_control()
            .get_agent_metadata(forked.thread_id)
            .is_none()
    );
}

#[tokio::test]
async fn root_threads_start_repeatedly_without_server_identity_registration() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: None,
        thread_source: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };

    let first = manager
        .start_thread_with_options(start_options())
        .await
        .expect("first thread should start");
    let removed = manager.remove_thread(&first.thread_id).await;
    assert!(removed.is_some());
    manager
        .start_thread_with_options(start_options())
        .await
        .expect("a new root should start after live removal");

    let report = manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    manager
        .start_thread_with_options(start_options())
        .await
        .expect("a new root should start after shutdown removal");
}

#[tokio::test]
async fn start_thread_keeps_internal_threads_hidden_from_normal_lookups() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let thread = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: Some(SessionSource::Internal(
                InternalSessionSource::MemoryConsolidation,
            )),
            agent_metadata: None,
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("internal thread should start");

    assert_eq!(manager.list_thread_ids().await, Vec::new());
    assert!(manager.get_thread(thread.thread_id).await.is_err());
    assert!(
        manager
            .agent_control()
            .get_agent_metadata(thread.thread_id)
            .is_none()
    );

    let root_thread = manager
        .start_thread(config)
        .await
        .expect("internal thread must not claim the cwd-derived root path");
    assert!(
        manager
            .agent_control()
            .get_agent_metadata(root_thread.thread_id)
            .and_then(|metadata| metadata.agent_path)
            .is_none()
    );

    let report = manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    assert_eq!(report.completed.len(), 2);
    assert!(report.completed.contains(&thread.thread_id));
    assert!(report.completed.contains(&root_thread.thread_id));
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    assert!(manager.list_thread_ids().await.is_empty());
}

#[tokio::test]
async fn resume_and_fork_do_not_restore_thread_environments_from_rollout() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config
        .web_search_mode
        .set(protocol::config_types::WebSearchMode::Live)
        .expect("test config should allow live web search");
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );
    let selected_cwd =
        AbsolutePathBuf::try_from(config.cwd.as_path().join("selected")).expect("absolute path");
    let environments = vec![TurnEnvironmentSelection {
        environment_id: "local".to_string(),
        cwd: selected_cwd.clone(),
    }];
    let default_cwd = config.cwd.clone();
    let source = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: environments.clone(),
        })
        .await
        .expect("start source thread");
    source.thread.ensure_rollout_materialized().await;
    source
        .thread
        .flush_rollout()
        .await
        .expect("flush source rollout");
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread before resume");
    let _ = manager.remove_thread(&source.thread_id).await;

    let resumed = manager
        .resume_thread_from_rollout(
            config.clone(),
            rollout_path.clone(),
            /*parent_trace*/ None,
        )
        .await
        .expect("resume source thread");
    let resumed_turn = resumed
        .thread
        .codex
        .session
        .new_turn_with_sub_id("resume-turn".to_string(), SessionSettingsUpdate::default())
        .await
        .expect("build resumed turn context");
    assert_eq!(resumed_turn.environments.turn_environments.len(), 1);
    assert_eq!(
        resumed_turn.environments.turn_environments[0].cwd,
        default_cwd
    );
    assert_ne!(
        resumed_turn.environments.turn_environments[0].cwd,
        selected_cwd
    );
    assert_eq!(
        resumed_turn.tools_config.web_search_mode, None,
        "resumed rustponsesapi thread must not restore hosted web_search"
    );

    let fork_cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_cwd).expect("create fork cwd");
    let mut fork_config = config;
    fork_config.cwd = fork_cwd.clone();
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            fork_config,
            rollout_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fork source thread");
    let forked_turn = forked
        .thread
        .codex
        .session
        .new_turn_with_sub_id("fork-turn".to_string(), SessionSettingsUpdate::default())
        .await
        .expect("build forked turn context");
    assert_eq!(forked_turn.environments.turn_environments.len(), 1);
    assert_eq!(forked_turn.environments.turn_environments[0].cwd, fork_cwd);
    assert_ne!(
        forked_turn.environments.turn_environments[0].cwd,
        selected_cwd
    );
    assert_eq!(
        forked_turn.tools_config.web_search_mode, None,
        "forked rustponsesapi thread must not restore hosted web_search"
    );
}

#[tokio::test]
async fn explicit_installation_id_skips_codex_home_file() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let installation_id = uuid::Uuid::new_v4().to_string();
    let state_db = init_state_db(&config).await;
    let thread_store = thread_store_from_config(&config, state_db.clone());
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store,
        state_db.clone(),
        installation_id.clone(),
    );

    let thread = manager
        .start_thread(config.clone())
        .await
        .expect("start thread with explicit installation id");

    assert!(!config.codex_home.join(INSTALLATION_ID_FILENAME).exists());
    assert_eq!(thread.thread.codex.session.installation_id, installation_id);

    thread
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown thread");
    let _ = manager.remove_thread(&thread.thread_id).await;
}

#[tokio::test]
async fn resume_active_thread_from_rollout_returns_running_thread() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .start_thread(config.clone())
        .await
        .expect("start source thread");
    source.thread.ensure_rollout_materialized().await;
    source
        .thread
        .flush_rollout()
        .await
        .expect("flush source rollout");
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");

    let resumed = manager
        .resume_thread_from_rollout(config, rollout_path, /*parent_trace*/ None)
        .await
        .expect("resume active source thread");
    assert_eq!(resumed.thread_id, source.thread_id);
    assert!(Arc::ptr_eq(&resumed.thread, &source.thread));

    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread");
}

#[tokio::test]
async fn resume_stopped_thread_from_rollout_spawns_new_thread() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .start_thread(config.clone())
        .await
        .expect("start source thread");
    source.thread.ensure_rollout_materialized().await;
    source
        .thread
        .flush_rollout()
        .await
        .expect("flush source rollout");
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread");
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove stopped source thread");

    let resumed = manager
        .resume_thread_from_rollout(config, rollout_path, /*parent_trace*/ None)
        .await
        .expect("resume stopped source thread");
    assert_eq!(resumed.thread_id, source.thread_id);
    assert!(!Arc::ptr_eq(&resumed.thread, &source.thread));

    resumed
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown resumed thread");
}

#[tokio::test]
async fn resume_stopped_thread_from_rollout_preserves_thread_source() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let thread_store = thread_store_from_config(&config, state_db.clone());
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store,
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: Some(ThreadSource::User),
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("start source thread");
    source.thread.ensure_rollout_materialized().await;
    source
        .thread
        .flush_rollout()
        .await
        .expect("flush source rollout");
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread before resume");
    let _ = manager.remove_thread(&source.thread_id).await;

    let resumed = manager
        .resume_thread_from_rollout(config, rollout_path, /*parent_trace*/ None)
        .await
        .expect("resume source thread");

    assert_eq!(
        resumed
            .thread
            .config_snapshot()
            .await
            .thread_source
            .as_ref(),
        Some(&ThreadSource::User)
    );

    resumed
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown resumed thread");
}

#[tokio::test]
async fn rollout_path_resume_and_fork_read_history_through_thread_store() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config.experimental_thread_store = crate::config::ThreadStoreConfig::InMemory {
        id: format!("thread-manager-{}", uuid::Uuid::new_v4()),
    };
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let thread_store = thread_store_from_config(&config, state_db.clone());
    let in_memory_store = thread_store
        .as_any()
        .downcast_ref::<thread_store::InMemoryThreadStore>()
        .expect("configured in-memory store");
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store.clone(),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .start_thread(config.clone())
        .await
        .expect("start source thread");
    source
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown source thread");
    let _ = manager.remove_thread(&source.thread_id).await;

    let rollout_path = config
        .codex_home
        .join("rollouts/source.jsonl")
        .to_path_buf();
    let resumed = manager
        .resume_thread_with_history(
            config.clone(),
            InitialHistory::Resumed(ResumedHistory {
                conversation_id: source.thread_id,
                history: vec![RolloutItem::ResponseItem(user_msg("hello"))],
                rollout_path: Some(rollout_path.clone()),
            }),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("seed rollout path in store");
    resumed
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown seeded resumed thread");
    let _ = manager.remove_thread(&resumed.thread_id).await;

    let resumed_from_path = manager
        .resume_thread_from_rollout(
            config.clone(),
            rollout_path.clone(),
            /*parent_trace*/ None,
        )
        .await
        .expect("resume from rollout path");
    assert_eq!(resumed_from_path.thread_id, resumed.thread_id);

    let fork_cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_cwd).expect("create fork cwd");
    config.cwd = fork_cwd;
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            config,
            rollout_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fork from rollout path");
    assert_ne!(forked.thread_id, resumed.thread_id);

    let calls = in_memory_store.calls().await;
    assert_eq!(calls.read_thread_by_rollout_path, 2);

    resumed_from_path
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown path-resumed thread");
    forked
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown forked thread");
}

#[tokio::test]
async fn new_uses_active_provider_for_model_refresh() {
    let server = MockServer::start().await;
    let models_mock = mount_models_once(&server, ModelsResponse { models: vec![] }).await;

    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    config.model_catalog = None;
    config.model_provider.base_url = Some(server.uri());
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, /*state_db*/ None),
        /*state_db*/ None,
        TEST_INSTALLATION_ID.to_string(),
    );

    let _ = manager.list_models(ModelCatalogRefresh::Online).await;
    assert_eq!(models_mock.requests().len(), 1);
}

#[test]
fn interrupted_fork_snapshot_appends_interrupt_boundary() {
    let committed_history =
        InitialHistory::Forked(vec![RolloutItem::ResponseItem(user_msg("hello"))]);

    assert_eq!(
        serde_json::to_value(
            append_interrupted_boundary(
                committed_history,
                /*turn_id*/ None,
                InterruptedTurnHistoryMarker::ContextualUser,
            )
            .get_rollout_items()
        )
        .expect("serialize interrupted fork history"),
        serde_json::to_value(vec![
            RolloutItem::ResponseItem(user_msg("hello")),
            RolloutItem::ResponseItem(contextual_user_interrupted_marker()),
            RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: None,
                reason: TurnAbortReason::Interrupted,
                completed_at: None,
                duration_ms: None,
            })),
        ])
        .expect("serialize expected interrupted fork history"),
    );
    assert_eq!(
        serde_json::to_value(
            append_interrupted_boundary(
                InitialHistory::New,
                /*turn_id*/ None,
                InterruptedTurnHistoryMarker::ContextualUser,
            )
            .get_rollout_items()
        )
        .expect("serialize interrupted empty fork history"),
        serde_json::to_value(vec![
            RolloutItem::ResponseItem(contextual_user_interrupted_marker()),
            RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: None,
                reason: TurnAbortReason::Interrupted,
                completed_at: None,
                duration_ms: None,
            })),
        ])
        .expect("serialize expected interrupted empty history"),
    );
}

#[test]
fn disabled_interrupted_fork_snapshot_appends_only_interrupt_event() {
    let committed_history =
        InitialHistory::Forked(vec![RolloutItem::ResponseItem(user_msg("hello"))]);

    assert_eq!(
        serde_json::to_value(
            append_interrupted_boundary(
                committed_history,
                /*turn_id*/ None,
                InterruptedTurnHistoryMarker::Disabled,
            )
            .get_rollout_items()
        )
        .expect("serialize disabled interrupted fork history"),
        serde_json::to_value(vec![
            RolloutItem::ResponseItem(user_msg("hello")),
            RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: None,
                reason: TurnAbortReason::Interrupted,
                completed_at: None,
                duration_ms: None,
            })),
        ])
        .expect("serialize expected disabled interrupted fork history"),
    );
    assert_eq!(
        serde_json::to_value(
            append_interrupted_boundary(
                InitialHistory::New,
                /*turn_id*/ None,
                InterruptedTurnHistoryMarker::Disabled,
            )
            .get_rollout_items()
        )
        .expect("serialize disabled interrupted empty fork history"),
        serde_json::to_value(vec![RolloutItem::EventMsg(EventMsg::TurnAborted(
            TurnAbortedEvent {
                turn_id: None,
                reason: TurnAbortReason::Interrupted,
                completed_at: None,
                duration_ms: None,
            },
        ))])
        .expect("serialize expected disabled interrupted empty fork history"),
    );
}

#[test]
fn interrupted_snapshot_is_not_mid_turn() {
    let interrupted_history = InitialHistory::Forked(vec![
        RolloutItem::ResponseItem(user_msg("hello")),
        RolloutItem::ResponseItem(assistant_msg("partial")),
        RolloutItem::ResponseItem(contextual_user_interrupted_marker()),
        RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some("turn-1".to_string()),
            reason: TurnAbortReason::Interrupted,
            completed_at: None,
            duration_ms: None,
        })),
    ]);

    assert_eq!(
        snapshot_turn_state(&interrupted_history),
        SnapshotTurnState {
            ends_mid_turn: false,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
}

#[test]
fn multi_agent_v2_interrupted_marker_uses_developer_input_message() {
    let marker = developer_interrupted_marker();

    let ResponseItem::Message { role, content, .. } = marker else {
        panic!("expected interrupted marker to be a message");
    };
    assert_eq!(role, "developer");
    assert!(
        matches!(
            content.as_slice(),
            [ContentItem::InputText { text }]
                if text.contains(rollout_api::TurnAborted::INTERRUPTED_DEVELOPER_GUIDANCE)
        ),
        "expected interrupted marker to use developer InputText content"
    );
}

#[test]
fn completed_legacy_event_history_is_not_mid_turn() {
    let completed_history = InitialHistory::Forked(vec![
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "hello".to_string(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "done".to_string(),
            phase: None,
            memory_citation: None,
        })),
    ]);

    assert_eq!(
        snapshot_turn_state(&completed_history),
        SnapshotTurnState {
            ends_mid_turn: false,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
}

#[test]
fn mixed_response_and_legacy_user_event_history_is_mid_turn() {
    let mixed_history = InitialHistory::Forked(vec![
        RolloutItem::ResponseItem(user_msg("hello")),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "hello".to_string(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
    ]);

    assert_eq!(
        snapshot_turn_state(&mixed_history),
        SnapshotTurnState {
            ends_mid_turn: true,
            active_turn_id: None,
            active_turn_start_index: None,
        },
    );
}

#[tokio::test]
async fn interrupted_fork_snapshot_does_not_synthesize_turn_id_for_legacy_history() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .resume_thread_with_history(
            config.clone(),
            InitialHistory::Forked(vec![
                RolloutItem::ResponseItem(user_msg("hello")),
                RolloutItem::ResponseItem(assistant_msg("partial")),
            ]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("create source thread from completed history");
    let source_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    let source_history = RolloutRecorder::get_rollout_history(&source_path)
        .await
        .expect("read source rollout history");
    let source_snapshot_state = snapshot_turn_state(&source_history);
    assert!(source_snapshot_state.ends_mid_turn);
    let expected_turn_id = source_snapshot_state.active_turn_id.clone();
    assert_eq!(expected_turn_id, None);

    let mut fork_config = config.clone();
    fork_config.cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_config.cwd).expect("create fork cwd");
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            fork_config,
            source_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fork interrupted snapshot");
    let forked_path = forked
        .thread
        .rollout_path()
        .expect("forked rollout path should exist");
    let history = RolloutRecorder::get_rollout_history(&forked_path)
        .await
        .expect("read forked rollout history");
    assert!(!snapshot_turn_state(&history).ends_mid_turn);
    let rollout_items: Vec<_> = history
        .get_rollout_items()
        .into_iter()
        .filter(|item| !matches!(item, RolloutItem::SessionMeta(_)))
        .collect();
    let interrupted_marker_json =
        serde_json::to_value(RolloutItem::ResponseItem(developer_interrupted_marker()))
            .expect("serialize interrupted marker");
    let interrupted_abort_json = serde_json::to_value(RolloutItem::EventMsg(
        EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: expected_turn_id,
            reason: TurnAbortReason::Interrupted,
            completed_at: None,
            duration_ms: None,
        }),
    ))
    .expect("serialize interrupted abort event");
    assert_eq!(
        rollout_items
            .iter()
            .filter(|item| {
                serde_json::to_value(item).expect("serialize rollout item")
                    == interrupted_marker_json
            })
            .count(),
        1,
    );
    assert_eq!(
        rollout_items
            .iter()
            .filter(|item| {
                serde_json::to_value(item).expect("serialize rollout item")
                    == interrupted_abort_json
            })
            .count(),
        1,
    );
}

#[tokio::test]
async fn interrupted_fork_snapshot_preserves_explicit_turn_id() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .resume_thread_with_history(
            config.clone(),
            InitialHistory::Forked(vec![
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-explicit".to_string(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::ResponseItem(user_msg("hello")),
                RolloutItem::ResponseItem(assistant_msg("partial")),
            ]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("create source thread from explicit partial history");
    let source_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    let source_history = RolloutRecorder::get_rollout_history(&source_path)
        .await
        .expect("read source rollout history");
    let source_snapshot_state = snapshot_turn_state(&source_history);
    assert_eq!(
        source_snapshot_state,
        SnapshotTurnState {
            ends_mid_turn: true,
            active_turn_id: Some("turn-explicit".to_string()),
            active_turn_start_index: Some(1),
        },
    );

    let mut fork_config = config.clone();
    fork_config.cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_config.cwd).expect("create fork cwd");
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            fork_config,
            source_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fork interrupted snapshot");
    let forked_path = forked
        .thread
        .rollout_path()
        .expect("forked rollout path should exist");
    let history = RolloutRecorder::get_rollout_history(&forked_path)
        .await
        .expect("read forked rollout history");
    let rollout_items: Vec<_> = history
        .get_rollout_items()
        .into_iter()
        .filter(|item| !matches!(item, RolloutItem::SessionMeta(_)))
        .collect();

    assert!(rollout_items.iter().any(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: Some(turn_id),
                reason: TurnAbortReason::Interrupted,
            completed_at: None,
            duration_ms: None,
            })) if turn_id == "turn-explicit"
        )
    }));
}

#[tokio::test]
async fn interrupted_fork_snapshot_uses_persisted_mid_turn_history_without_live_source() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .resume_thread_with_history(
            config.clone(),
            InitialHistory::Forked(vec![
                RolloutItem::ResponseItem(user_msg("hello")),
                RolloutItem::ResponseItem(assistant_msg("partial")),
            ]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("create source thread from partial history");
    let source_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    let source_history = RolloutRecorder::get_rollout_history(&source_path)
        .await
        .expect("read source rollout history");
    assert!(snapshot_turn_state(&source_history).ends_mid_turn);
    manager.remove_thread(&source.thread_id).await;

    let mut fork_config = config.clone();
    fork_config.cwd = temp_dir.path().join("fork-project").abs();
    std::fs::create_dir_all(&fork_config.cwd).expect("create fork cwd");
    let forked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            fork_config,
            source_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("fork interrupted snapshot");
    let forked_path = forked
        .thread
        .rollout_path()
        .expect("forked rollout path should exist");
    let history = RolloutRecorder::get_rollout_history(&forked_path)
        .await
        .expect("read forked rollout history");
    assert!(!snapshot_turn_state(&history).ends_mid_turn);

    let forked_rollout_items: Vec<_> = history
        .get_rollout_items()
        .into_iter()
        .filter(|item| !matches!(item, RolloutItem::SessionMeta(_)))
        .collect();
    let interrupted_marker_json =
        serde_json::to_value(RolloutItem::ResponseItem(developer_interrupted_marker()))
            .expect("serialize interrupted marker");
    assert_eq!(
        forked_rollout_items
            .iter()
            .filter(|item| {
                serde_json::to_value(item).expect("serialize forked rollout item")
                    == interrupted_marker_json
            })
            .count(),
        1,
    );

    manager.remove_thread(&forked.thread_id).await;
    let mut refork_config = config.clone();
    refork_config.cwd = temp_dir.path().join("refork-project").abs();
    std::fs::create_dir_all(&refork_config.cwd).expect("create refork cwd");
    let reforked = manager
        .fork_thread(
            ForkSnapshot::Interrupted,
            refork_config,
            forked_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("re-fork interrupted snapshot");
    let reforked_path = reforked
        .thread
        .rollout_path()
        .expect("re-forked rollout path should exist");
    let reforked_history = RolloutRecorder::get_rollout_history(&reforked_path)
        .await
        .expect("read re-forked rollout history");
    let reforked_rollout_items: Vec<_> = reforked_history
        .get_rollout_items()
        .into_iter()
        .filter(|item| !matches!(item, RolloutItem::SessionMeta(_)))
        .collect();

    assert_eq!(
        reforked_rollout_items
            .iter()
            .filter(|item| {
                serde_json::to_value(item).expect("serialize re-forked rollout item")
                    == interrupted_marker_json
            })
            .count(),
        1,
    );
    assert_eq!(
        reforked_rollout_items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                        reason: TurnAbortReason::Interrupted,
                        ..
                    }))
                )
            })
            .count(),
        1,
    );
}

#[tokio::test]
async fn resumed_thread_keeps_paused_goal_paused() -> anyhow::Result<()> {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config
        .features
        .enable(Feature::Goals)
        .expect("goals should be enableable in tests");
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager.clone(),
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .resume_thread_with_history(
            config.clone(),
            InitialHistory::Forked(vec![RolloutItem::ResponseItem(user_msg("keep working"))]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("create source thread");
    let source_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source.thread.flush_rollout().await?;
    let state_db = source
        .thread
        .state_db()
        .expect("source thread should have a state db");
    state_db
        .replace_thread_goal(
            source.thread_id,
            "Keep working until the task is done",
            state_api::ThreadGoalStatus::Paused,
            /*token_budget*/ None,
        )
        .await?;
    source.thread.shutdown_and_wait().await?;
    manager.remove_thread(&source.thread_id).await;

    let resumed = manager
        .resume_thread_from_rollout(config.clone(), source_path, /*parent_trace*/ None)
        .await
        .expect("resume source thread");
    let goal = state_db
        .get_thread_goal(resumed.thread_id)
        .await?
        .expect("goal should still exist after resume");
    assert_eq!(state_api::ThreadGoalStatus::Paused, goal.status);
    assert!(
        resumed
            .thread
            .codex
            .session
            .active_turn
            .lock()
            .await
            .is_none()
    );

    resumed.thread.continue_active_goal_if_idle().await?;
    assert!(
        resumed
            .thread
            .codex
            .session
            .active_turn
            .lock()
            .await
            .is_none()
    );

    resumed.thread.shutdown_and_wait().await?;
    Ok(())
}

#[tokio::test]
async fn normal_shutdown_preserves_idle_active_goal() -> anyhow::Result<()> {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config
        .features
        .enable(Feature::Goals)
        .expect("goals should be enableable in tests");
    std::fs::create_dir_all(&config.codex_home)?;
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let source = manager
        .resume_thread_with_history(
            config,
            InitialHistory::Forked(vec![RolloutItem::ResponseItem(user_msg("keep working"))]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await?;
    let state_db = source.thread.state_db().expect("state db");
    state_db
        .replace_thread_goal(
            source.thread_id,
            "Preserve active goal across ordinary shutdown",
            state_api::ThreadGoalStatus::Active,
            /*token_budget*/ None,
        )
        .await?;

    let report = manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    assert_eq!(report.completed, vec![source.thread_id]);
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    // `shutdown_native_threads_bounded` only shuts the session down and drops
    // the map entry; it never touches goal state. Since `55f6bbc667` ("goals:
    // keep pause transitions explicit"), pausing a goal is always an explicit
    // client action and is never an implicit side effect of generic interrupt
    // or shutdown handling, so an idle active goal must stay `Active`.
    assert_eq!(
        state_api::ThreadGoalStatus::Active,
        state_db
            .get_thread_goal(source.thread_id)
            .await?
            .expect("goal after ordinary shutdown")
            .status,
    );

    Ok(())
}

/// A thread entry whose session loop already exited must be reclaimed (not just
/// dropped from the map) before the same thread is resumed, otherwise its MCP
/// child processes are orphaned: dropping a `Session` does not terminate them.
#[tokio::test]
async fn resume_reclaims_stale_thread_entry_before_spawning_again() -> anyhow::Result<()> {
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager.start_thread(config.clone()).await?;
    let thread_id = started.thread_id;

    // Drive the session loop to exit so the entry looks present but dead, which
    // is exactly the state that used to be removed without a shutdown.
    started.thread.shutdown_and_wait().await?;
    assert!(
        !started.thread.is_running(),
        "session loop must have exited for this test to be meaningful"
    );

    let probe = InitialHistory::Resumed(ResumedHistory {
        conversation_id: thread_id,
        history: Vec::new(),
        rollout_path: None,
    });
    let resumed = manager.state.resume_live_thread_if_running(&probe).await?;

    assert!(
        resumed.is_none(),
        "a dead entry must not be reported as a running thread"
    );
    assert!(
        manager.state.threads.read().await.get(&thread_id).is_none(),
        "the stale entry must be removed so the caller materializes a fresh session"
    );
    Ok(())
}

/// A stale entry must also release its agent metadata so a following resume
/// does not observe leftover thread-keyed registration for the dead thread.
#[tokio::test]
async fn resume_releases_stale_root_agent_metadata() -> anyhow::Result<()> {
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let started = manager
        .start_thread_with_options(StartThreadOptions {
            config: config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await?;
    let thread_id = started.thread_id;
    assert_eq!(
        manager
            .agent_control()
            .get_agent_metadata(thread_id)
            .and_then(|metadata| metadata.agent_path),
        None
    );

    started.thread.shutdown_and_wait().await?;
    assert!(!started.thread.is_running());

    let probe = InitialHistory::Resumed(ResumedHistory {
        conversation_id: thread_id,
        history: Vec::new(),
        rollout_path: None,
    });
    let resumed = manager.state.resume_live_thread_if_running(&probe).await?;
    assert!(resumed.is_none(), "a dead entry must not be resumed live");
    assert_eq!(
        manager
            .agent_control()
            .get_agent_metadata(thread_id),
        None,
        "stale resume must release the agent metadata"
    );

    // The client-owned path is always reusable; no server-side reservation
    // remains to reclaim.
    Ok(())
}

/// The prewarm policy must follow the caller, not be hard-coded in the restore
/// implementation.
///
/// `thread/read` restores a thread only to read its history and must not start
/// MCP children or issue a provider request, so it passes `Defer`. `turn/start`
/// passes `Schedule` because a turn is about to run and should not pay tool
/// construction on its critical path. A hard-coded `Defer` inside the restore
/// path would make the `Schedule` half of this test fail, which is exactly the
/// regression this guards.
#[tokio::test]
async fn resume_prewarm_policy_follows_the_caller() -> anyhow::Result<()> {
    let config = test_config().await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
        thread_store_from_config(&config, None),
        None,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager.start_thread(config.clone()).await?;
    source.thread.ensure_rollout_materialized().await;
    source.thread.flush_rollout().await?;
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source.thread.shutdown_and_wait().await?;
    let _ = manager.remove_thread(&source.thread_id).await;

    let deferred = manager
        .resume_thread_from_rollout_with_prewarm_policy_for_tests(
            config.clone(),
            rollout_path.clone(),
            crate::StartupPrewarmPolicy::Defer,
        )
        .await?;
    assert!(
        deferred
            .thread
            .codex
            .session
            .take_session_startup_prewarm()
            .await
            .is_none(),
        "a read-only restore must not schedule a prewarm"
    );
    deferred.thread.shutdown_and_wait().await?;
    let _ = manager.remove_thread(&deferred.thread_id).await;

    let scheduled = manager
        .resume_thread_from_rollout_with_prewarm_policy_for_tests(
            config,
            rollout_path,
            crate::StartupPrewarmPolicy::Schedule,
        )
        .await?;
    assert!(
        scheduled
            .thread
            .codex
            .session
            .take_session_startup_prewarm()
            .await
            .is_some(),
        "a turn-path restore must schedule a prewarm"
    );
    scheduled.thread.shutdown_and_wait().await?;
    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
    Ok(())
}

/// A thread restored only to serve `thread/read` stays loaded without a
/// prewarm. A later turn must be able to request one, otherwise the first
/// message after a read silently builds tools on its critical path.
///
/// This is the regression test for the app-server `joined_loaded` branch: a
/// hard-coded `Defer` (or a missing reschedule) leaves the handle absent and
/// fails here.
#[tokio::test]
async fn deferred_read_restore_is_rescheduled_before_the_first_turn() -> anyhow::Result<()> {
    let config = test_config().await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy")),
        thread_store_from_config(&config, None),
        None,
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager.start_thread(config.clone()).await?;
    source.thread.ensure_rollout_materialized().await;
    source.thread.flush_rollout().await?;
    let rollout_path = source
        .thread
        .rollout_path()
        .expect("source rollout path should exist");
    source.thread.shutdown_and_wait().await?;
    let _ = manager.remove_thread(&source.thread_id).await;

    // `thread/read` restore: deferred, so no prewarm is scheduled.
    let read_loaded = manager
        .resume_thread_from_rollout_with_prewarm_policy_for_tests(
            config,
            rollout_path,
            crate::StartupPrewarmPolicy::Defer,
        )
        .await?;
    let thread_id = read_loaded.thread_id;
    assert!(
        !read_loaded
            .thread
            .codex
            .session
            .has_session_startup_prewarm()
            .await,
        "a read-only restore must not have a prewarm"
    );

    // `turn/start` on the already-loaded thread requests the prewarm.
    thread_service_api::LiveThreadTurnRuntime::ensure_live_thread_startup_prewarm(
        &manager, thread_id,
    )
    .await?;
    assert!(
        manager
            .get_thread(thread_id)
            .await?
            .codex
            .session
            .has_session_startup_prewarm()
            .await,
        "the first turn after a read must schedule a prewarm"
    );

    // Idempotent: asking again must not replace the pending handle.
    thread_service_api::LiveThreadTurnRuntime::ensure_live_thread_startup_prewarm(
        &manager, thread_id,
    )
    .await?;
    assert!(
        manager
            .get_thread(thread_id)
            .await?
            .codex
            .session
            .has_session_startup_prewarm()
            .await,
        "repeated requests must keep a single prewarm"
    );

    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
    Ok(())
}

/// With the provider-phase gate off, the outer spawn-thread laps must read no
/// clock and leave every bucket unset; the sink is written only when enabled.
#[test]
fn restore_spawn_thread_laps_inert_when_disabled() {
    let mut laps = RestoreSpawnThreadLaps::start(/*enabled*/ false);
    laps.mark_live();
    laps.mark_env();
    laps.mark_codex_spawn();
    laps.mark_finalize();
    laps.mark_lifecycle();
    let mut timings = thread_service_api::RestoreTimings::default();
    laps.write_into(&mut timings, None);
    assert_eq!(timings.spawn_thread_live, None);
    assert_eq!(timings.spawn_thread_env, None);
    assert_eq!(timings.spawn_thread_codex_spawn, None);
    assert_eq!(timings.spawn_thread_finalize, None);
    assert_eq!(timings.spawn_thread_lifecycle, None);
    assert_eq!(timings.spawn_id, None);
}

/// When enabled, the laps are recorded in call order and tile the wrapper.
#[test]
fn restore_spawn_thread_laps_record_when_enabled() {
    let mut laps = RestoreSpawnThreadLaps::start(/*enabled*/ true);
    laps.mark_live();
    laps.mark_env();
    laps.mark_codex_spawn();
    laps.mark_finalize();
    laps.mark_lifecycle();
    let spawn_id = protocol::ThreadId::new();
    let mut timings = thread_service_api::RestoreTimings::default();
    laps.write_into(&mut timings, Some(spawn_id));
    assert!(timings.spawn_thread_live.is_some());
    assert!(timings.spawn_thread_env.is_some());
    assert!(timings.spawn_thread_codex_spawn.is_some());
    assert!(timings.spawn_thread_finalize.is_some());
    assert!(timings.spawn_thread_lifecycle.is_some());
    assert_eq!(timings.spawn_id, Some(spawn_id));
}
