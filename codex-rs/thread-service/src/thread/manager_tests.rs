use super::*;
use crate::TaskKind;
use crate::TurnContext;
use crate::config::test_config;
use crate::installation_id::INSTALLATION_ID_FILENAME;
use crate::session::SessionSettingsUpdate;
use crate::session::tests::make_session_and_context;
use crate::state_db_bridge::init_state_db;
use crate::tasks::SessionTask;
use crate::tasks::SessionTaskContext;
use codex_agent_runtime::AgentMetadata;
use codex_extension_api::empty_extension_registry;
use codex_features::Feature;
use core_test_support::PathBufExt;
use core_test_support::PathExt;
use core_test_support::responses::mount_models_once;
use model_service_api::ModelCatalogRefresh;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::SessionId;
use protocol::models::ContentItem;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::models::ResponseItem;
use protocol::openai_models::ModelsResponse;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::ExternalProviderSessionIdentity;
use protocol::protocol::ExternalReconnectDescriptor;
use protocol::protocol::ExternalReconnectTransport;
use protocol::protocol::ExternalRestorePlan;
use protocol::protocol::ExternalTerminalStatus;
use protocol::protocol::ExternalTerminalStatusEvent;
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
use std::sync::Weak;
use tempfile::tempdir;
use thread_service_api::PersistedThreadProviderFactsSelector;
use thread_store_api::AppendThreadItemsParams;
use thread_store_api::ExternalLiveRestoreEligibility;
use thread_store_api::ReadThreadParams;
use thread_store_api::ResumeThreadParams;
use tokio_util::sync::CancellationToken;
use wiremock::MockServer;

const TEST_INSTALLATION_ID: &str = "11111111-1111-4111-8111-111111111111";

struct RuntimeRestartBlockingTask;

#[tokio::test]
async fn agent_delete_termination_wait_returns_on_completion() {
    let thread_id = ThreadId::new();
    let started = std::time::Instant::now();
    wait_for_agent_delete_termination(thread_id, std::future::ready(())).await;
    assert!(started.elapsed() < AGENT_DELETE_SHUTDOWN_TERMINATION_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn agent_delete_termination_wait_is_bounded_for_wedged_session_loop() {
    let thread_id = ThreadId::new();
    let started = tokio::time::Instant::now();
    wait_for_agent_delete_termination(thread_id, std::future::pending::<()>()).await;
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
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
async fn archive_thread_for_agent_delete_reports_unknown_thread_as_not_archived()
-> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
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

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn runtime_restart_cancelled_prepare_tracks_accepted_and_retries_rejected_snapshot() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        use crate::session::tests::{RetractionFailingThreadStore, RetractionPersistenceFailure};
        let config = test_config().await;
        let store = Arc::new(RetractionFailingThreadStore::new(RetractionPersistenceFailure::BlockedRestartFlush));
        struct Release(Arc<RetractionFailingThreadStore>);
        impl Drop for Release { fn drop(&mut self) { self.0.append_release.notify_one(); } }
        let _release = Release(store.clone());
        let manager = Arc::new(test_thread_service_manager(&config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            store.clone(), None, TEST_INSTALLATION_ID.to_string()));
        let first = manager.start_thread(config.clone()).await?;
        let mut second_config = config.clone();
        second_config.cwd = config.codex_home.join("accepted-retry-second").abs();
        std::fs::create_dir_all(&second_config.cwd)?;
        let second = manager.start_thread(second_config).await?;
        for (thread, id) in [(&first, "accepted-turn"), (&second, "rejected-turn")] {
            let context = thread.thread.codex.session.new_default_turn_with_sub_id(id.into()).await;
            thread.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
        }
        let settings = crate::session::tests::hold_settings_update_for_test(&second.thread.codex.session).await;
        second.thread.submit(Op::UserInput {
            items: Vec::new(), environments: None, final_output_json_schema: None,
            responsesapi_client_metadata: None,
        }).await?;
        while !second.thread.codex.tx_sub.is_empty() { tokio::task::yield_now().await; }
        while second.thread.codex.tx_sub.try_send(crate::session::QueuedSubmission::new(protocol::protocol::Submission {
            id: uuid::Uuid::now_v7().to_string(),
            op: Op::RuntimeRestartPrepare { turn_id: "unrelated-queue-entry".into() }, trace: None,
        }, &second.thread.codex.session)).is_ok() {}

        // Cancellation after snapshotting, before submission, has no send side effect.
        let registration = manager.state.restart_prepare_gate.accepted_operations.lock().await;
        let preparing = {
            let manager = manager.clone();
            tokio::spawn(async move { manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await })
        };
        while manager.state.restart_prepare_gate.pending_turns.lock().await.len() != 2 {
            tokio::task::yield_now().await;
        }
        preparing.abort();
        let _ = preparing.await;
        assert!(registration.is_empty());
        assert!(!manager.captured_ops().iter().any(|(_, op)|
            matches!(op, Op::RuntimeRestartPrepare { .. })));
        drop(registration);

        let preparing = {
            let manager = manager.clone();
            tokio::spawn(async move { manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await })
        };
        store.append_entered.notified().await;
        preparing.abort();
        let _ = preparing.await;
        let accepted = manager.state.restart_prepare_gate.accepted_operations.lock().await;
        assert!(accepted.contains_key(&first.thread_id));
        assert!(!accepted.contains_key(&second.thread_id), "Full is rejected, never accepted");
        drop(accepted);
        assert!(manager.state.restart_prepare_gate.pending_turns.lock().await.contains_key(&second.thread_id));
        drop(settings);
        while !second.thread.codex.tx_sub.is_empty() { tokio::task::yield_now().await; }
        let retry = {
            let manager = manager.clone();
            tokio::spawn(async move { manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await })
        };
        let mut second_ack = second.thread.codex.session.runtime_restart_interruption.subscribe();
        loop {
            if second_ack.borrow().as_ref().is_some_and(|(id, result)|
                id == "rejected-turn" && result.is_ok()) { break; }
            second_ack.changed().await?;
        }
        assert!(!retry.is_finished(), "retry must dispatch B before waiting for A");
        retry.abort();
        let _ = retry.await;
        let mut recovery = {
            let manager = manager.clone();
            let id = first.thread_id;
            tokio::spawn(async move { manager.notify_runtime_restart_failure(
                id, "cancelled-prepare".into(), "prepare stage: controlled failure".into(),
            ).await })
        };
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut recovery).await.is_err(),
            "recovery must wait for the accepted handler");
        assert!(manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        store.append_release.notify_one();
        recovery.await??;
        assert!(!manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("accepted/rejected cancellation fixture timed out"))?
}

struct RuntimeRestartFailureHost {
    service: Weak<ThreadService>,
}

impl codex_tool_service::HostLifecycleToolRuntime for RuntimeRestartFailureHost {
    fn request_client_relaunch<'a>(
        &'a self, request: codex_tool_service::HostRelaunchRequest,
    ) -> tool_service_api::ToolServiceFuture<'a, codex_tool_service::HostRelaunchResult> {
        Box::pin(async move {
            self.service.upgrade().unwrap().notify_runtime_restart_failure(
                ThreadId::from_string(request.requested_by_thread_id.as_deref().unwrap()).unwrap(),
                request.request_id.clone(), "prepare stage: controlled Host rejection".into(),
            ).await.unwrap();
            codex_tool_service::HostRelaunchResult {
                request_id: request.request_id,
                status: codex_tool_service::HostRelaunchStatus::Failed,
                accepted: false, restarting: false,
                message: "prepare stage: controlled Host rejection".into(),
                reason: request.reason, resume_strategy: "expected_restart_intent".into(),
            }
        })
    }
}

struct RuntimeRestartLiveToolTask {
    service: Weak<ThreadService>,
}

impl SessionTask for RuntimeRestartLiveToolTask {
    fn kind(&self) -> TaskKind { TaskKind::Regular }
    fn span_name(&self) -> &'static str { "session_task.live_restart_tool_fixture" }
    async fn run(
        self: Arc<Self>, session: Arc<SessionTaskContext>, context: Arc<TurnContext>,
        _input: Vec<UserInput>, cancellation: CancellationToken,
    ) -> Option<String> {
        let session = session.clone_session();
        let service = Arc::new(codex_tool_service::ToolService::new_with_host_lifecycle(
            session.services.approval_service.clone(),
            session.services.command_service_api.clone(),
            session.services.goal_service.clone(),
            session.services.mcp_service.clone(),
            Arc::new(permissions_service::PermissionsService),
            Arc::new(codex_workflow::WorkflowService::new(
                context.config.codex_home.clone(), self.service.clone(),
            )),
            self.service.clone(),
            Some(Arc::new(RuntimeRestartFailureHost { service: self.service.clone() })),
        ));
        let result = crate::session::turn::handle_tool_call(
            service, session.clone(), context.clone(),
            crate::session::tests::test_tool_inputs(session.clone(), context.clone()),
            Arc::new(tokio::sync::Mutex::new(thread_service_api::TurnDiffTracker::new())),
            tool_service_api::ToolCall {
                call_id: "original-restart-call".into(),
                tool_name: tool_service_api::ToolName::plain("request_runtime_restart"),
                payload: tool_service_api::ToolPayload::Function { arguments: "{}".into() },
            },
            "restart-display".into(), model_service_api::unavailable_model_attempt_context(), cancellation,
        ).await;
        assert!(!crate::session::turn::process_tool_result_for_test(
            result, session.as_ref(), context.as_ref(),
        ).await.unwrap());
        None
    }
}

#[tokio::test]
async fn runtime_restart_idle_loaded_writer_flush_failure_is_not_prepared() -> anyhow::Result<()> {
    use crate::session::tests::{RetractionFailingThreadStore, RetractionPersistenceFailure};
    let config = test_config().await;
    let store = Arc::new(RetractionFailingThreadStore::new(RetractionPersistenceFailure::IdleFlush));
    let manager = test_thread_service_manager(&config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        store.clone(), None, TEST_INSTALLATION_ID.to_string());
    let thread = manager.start_thread(config).await?;
    store.fail_idle_flush.store(true, Ordering::SeqCst);
    let blocked = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
    assert_eq!(blocked.status, thread_service_api::RuntimeRestartPrepareStatus::Blocked);
    assert!(blocked.reason.unwrap().contains("injected idle loaded writer flush failure"));
    assert!(futures::FutureExt::now_or_never(thread.thread.codex.session_loop_termination.clone()).is_none());
    let retried = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
    assert_eq!(retried.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
    Ok(())
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the mcp manager write lock across shutdown awaits to verify runtime-restart ordering")]
async fn runtime_restart_waits_for_owned_canonical_commit_but_not_mcp_cleanup() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        use crate::session::tests::{RetractionFailingThreadStore, RetractionPersistenceFailure};
        let config = test_config().await;
        let store = Arc::new(RetractionFailingThreadStore::new(RetractionPersistenceFailure::BlockedCanonicalAppend));
        struct Release(Arc<RetractionFailingThreadStore>);
        impl Drop for Release {
            fn drop(&mut self) { self.0.append_release.notify_one(); }
        }
        let _release = Release(store.clone());
        let manager = test_thread_service_manager(&config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            store.clone(), None, TEST_INSTALLATION_ID.to_string());
        let thread = manager.start_thread(config).await?;
        let session = thread.thread.codex.session.clone();
        let context = session.new_default_turn_with_sub_id("commit-before-exit".into()).await;
        let caller = tokio::spawn(async move {
            session.commit_code_mode_initial_output(context, ResponseItem::FunctionCallOutput {
                call_id: "blocked-canonical".into(),
                output: protocol::models::FunctionCallOutputPayload::from_text("completed effect".into()),
            }).await
        });
        store.append_entered.notified().await;
        caller.abort();
        let _ = caller.await;
        let mcp = thread.thread.codex.session.services.mcp_connection_manager.write().await;
        let prepare = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {});
        tokio::pin!(prepare);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            _ = &mut prepare => panic!("unflushed canonical commit must prevent Prepared"),
        }
        store.append_release.notify_one();
        let report = prepare.await;
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        let history = thread.thread.codex.session.live_thread().unwrap().load_history(true).await?;
        assert_eq!(history.items.iter().filter(|item| matches!(item,
            RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { call_id, .. })
                if call_id == "blocked-canonical")).count(), 1);
        assert!(futures::FutureExt::now_or_never(thread.thread.codex.session_loop_termination.clone()).is_none());
        drop(mcp);
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("canonical commit barrier fixture timed out"))?
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the mcp manager write lock across shutdown awaits to verify runtime-restart ordering")]
async fn runtime_restart_timed_out_canonical_commit_remains_owned_for_retry() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        use crate::session::tests::{RetractionFailingThreadStore, RetractionPersistenceFailure};
        let config = test_config().await;
        let store = Arc::new(RetractionFailingThreadStore::new(RetractionPersistenceFailure::BlockedCanonicalAppend));
        struct Release(Arc<RetractionFailingThreadStore>);
        impl Drop for Release {
            fn drop(&mut self) { self.0.append_release.notify_one(); }
        }
        let _release = Release(store.clone());
        let manager = test_thread_service_manager(&config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            store.clone(), None, TEST_INSTALLATION_ID.to_string());
        let thread = manager.start_thread(config).await?;
        let session = thread.thread.codex.session.clone();
        let context = session.new_default_turn_with_sub_id("commit-before-exit".into()).await;
        let caller = tokio::spawn(async move {
            session.commit_code_mode_initial_output(context, ResponseItem::FunctionCallOutput {
                call_id: "blocked-canonical".into(),
                output: protocol::models::FunctionCallOutputPayload::from_text("completed effect".into()),
            }).await
        });
        store.append_entered.notified().await;
        caller.abort();
        let _ = caller.await;
        let mcp = thread.thread.codex.session.services.mcp_connection_manager.write().await;
        let before = tokio::time::Instant::now();
        let blocked = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
        assert!(before.elapsed() >= Duration::from_secs(10));
        assert_eq!(blocked.status, thread_service_api::RuntimeRestartPrepareStatus::Blocked);
        assert!(blocked.reason.as_deref().unwrap().contains("commit"));
        store.append_release.notify_one();
        let report = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        let history = thread.thread.codex.session.live_thread().unwrap().load_history(true).await?;
        assert_eq!(history.items.iter().filter(|item| matches!(item,
            RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { call_id, .. })
                if call_id == "blocked-canonical")).count(), 1);
        assert!(futures::FutureExt::now_or_never(thread.thread.codex.session_loop_termination.clone()).is_none());
        drop(mcp);
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("canonical commit barrier fixture timed out"))?
}

#[test]
fn runtime_restart_failure_restores_admission_and_is_consumed_as_one_self_input() {
    crate::session::tests::run_with_current_thread_runtime_stack(|| async {
        if let Err(err) =
            runtime_restart_failure_restores_admission_and_is_consumed_as_one_self_input_inner()
                .await
        {
            panic!("{err:?}");
        }
    });
}

#[expect(clippy::print_stderr, reason = "test emits diagnostic output to stderr")]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn runtime_restart_failure_restores_admission_and_is_consumed_as_one_self_input_inner()
-> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        use core_test_support::responses::{mount_sse_once, sse, ev_response_created, ev_assistant_message, ev_completed};
        let server = MockServer::start().await;
        let response = mount_sse_once(&server, sse(vec![
            ev_response_created("restart-failure-followup"),
            ev_assistant_message("failure-answer", "Restart failed; the original process is usable."),
            ev_completed("restart-failure-followup"),
        ])).await;
        let test = core_test_support::test_codex::test_codex()
            .with_config(|config| config.model_provider.supports_websockets = false)
            .build(&server).await?;
        // Build the local crate's service; core-test-support's service is a
        // separate dependency instance whose private fields cannot be accessed.
        let mut config = test.config.clone();
        config.cwd = config.codex_home.join("self").abs();
        std::fs::create_dir_all(&config.cwd)?;
        let manager = Arc::new(test_thread_service_manager_with_api_runtime(&config, test.auth_manager.clone(),
            thread_store_from_config(&config, None), None, TEST_INSTALLATION_ID.to_string(),
            Arc::new(model_service::DefaultApiRuntimeFactory::default())));
        let thread = manager.start_thread(config).await?.thread;
        let id = thread.codex.session.conversation_id;
        let context = thread.codex.session.new_default_turn_with_sub_id("restart-origin".into()).await;
        thread.codex.session.record_conversation_items(&context, &[ResponseItem::FunctionCall {
            id: None, name: "request_runtime_restart".into(), namespace: None,
            arguments: "{}".into(), call_id: "original-restart-call".into(),
        }]).await;
        thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
        thread.codex.session.send_event_raw(Event {
            id: "restart-origin".into(),
            msg: EventMsg::BuiltinToolCallStarted(protocol::protocol::BuiltinToolCallDisplayEvent {
                thread_id: id, turn_id: "restart-origin".into(),
                id: "original-restart-call".into(), tool: "request_runtime_restart".into(),
                arguments: serde_json::json!({}), status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                output: None, lifecycle_at_ms: 1,
            }),
        }).await;
        let prepared = manager.shutdown_for_runtime_restart(
            thread_service_api::RuntimeRestartPrepareRequest {}).await;
        assert_eq!(prepared.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        assert!(manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        manager.notify_runtime_restart_failure(
            id, "original-restart-call".into(),
            "terminal persistence stage: synthetic Host failure after checkpoint".into(),
        ).await?;
        loop {
            let event = match tokio::time::timeout(Duration::from_secs(5), thread.next_event()).await {
                Ok(result) => result?,
                Err(_) => anyhow::bail!("failure-input diagnostic: requests={}, active={:?}, idle_pending={}, received_paths={:?}",
                    response.requests().len(), thread.codex.session.active_turn_id().await,
                    thread.codex.session.idle_pending_input.lock().await.len(),
                    server.received_requests().await.unwrap_or_default().iter()
                        .map(|request| request.url.path().to_owned()).collect::<Vec<_>>()),
            };
            match event.msg {
                EventMsg::Error(error) => eprintln!("failure-input session error: {}", error.message),
                EventMsg::TurnStarted(event) => eprintln!("failure-input started {}", event.turn_id),
                EventMsg::TurnComplete(_) if !response.requests().is_empty() => break,
                _ => {}
            }
        }
        let requests = response.requests();
        assert_eq!(requests.len(), 1, "failure must drive exactly one ordinary model request");
        assert_eq!(requests[0].inputs_of_type("function_call_output").iter()
            .filter(|item| item["call_id"] == "original-restart-call").count(), 1);
        let inputs = requests[0].message_input_texts("user");
        assert_eq!(inputs.iter().filter(|text| text.contains("original-restart-call")
            && text.contains("terminal persistence stage")).count(), 1);
        assert!(!manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        thread.flush_rollout().await?;
        let history = RolloutRecorder::get_rollout_history(&thread.rollout_path().unwrap()).await?;
        assert!(!history.scan_rollout_items(|item| matches!(item,
            RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { call_id, .. })
                if call_id == "original-restart-call")), "cancelled call uses existing model-input normalization rather than a fabricated canonical result");
        thread.shutdown_and_wait().await?;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("failure followup was not consumed by the normal turn path"))?
}

#[test]
fn runtime_restart_live_tool_failure_consumes_one_input_and_one_matching_output() {
    crate::session::tests::run_with_current_thread_runtime_stack(|| async {
        if let Err(err) =
            runtime_restart_live_tool_failure_consumes_one_input_and_one_matching_output_inner()
                .await
        {
            panic!("{err:?}");
        }
    });
}

#[expect(clippy::print_stderr, reason = "test emits diagnostic output to stderr")]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn runtime_restart_live_tool_failure_consumes_one_input_and_one_matching_output_inner()
-> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        use core_test_support::responses::{mount_sse_once, sse, ev_response_created, ev_assistant_message, ev_completed};
        let server = MockServer::start().await;
        let response = mount_sse_once(&server, sse(vec![
            ev_response_created("restart-failure-followup"),
            ev_assistant_message("failure-answer", "Restart failed; the original process is usable."),
            ev_completed("restart-failure-followup"),
        ])).await;
        let test = core_test_support::test_codex::test_codex()
            .with_config(|config| config.model_provider.supports_websockets = false)
            .build(&server).await?;
        // Build the local crate's service; core-test-support's service is a
        // separate dependency instance whose private fields cannot be accessed.
        let mut config = test.config.clone();
        config.cwd = config.codex_home.join("self").abs();
        std::fs::create_dir_all(&config.cwd)?;
        let manager = Arc::new(test_thread_service_manager_with_api_runtime(&config, test.auth_manager.clone(),
            thread_store_from_config(&config, None), None, TEST_INSTALLATION_ID.to_string(),
            Arc::new(model_service::DefaultApiRuntimeFactory::default())));
        let thread = manager.start_thread(config).await?.thread;
        let context = thread.codex.session.new_default_turn_with_sub_id("restart-origin".into()).await;
        thread.codex.session.record_conversation_items(&context, &[ResponseItem::FunctionCall {
            id: None, name: "request_runtime_restart".into(), namespace: None,
            arguments: "{}".into(), call_id: "original-restart-call".into(),
        }]).await;
        thread.codex.session.start_task(context, Vec::new(), RuntimeRestartLiveToolTask {
            service: Arc::downgrade(&manager),
        }).await;
        loop {
            let event = match tokio::time::timeout(Duration::from_secs(5), thread.next_event()).await {
                Ok(result) => result?,
                Err(_) => anyhow::bail!("failure-input diagnostic: requests={}, active={:?}, idle_pending={}, received_paths={:?}",
                    response.requests().len(), thread.codex.session.active_turn_id().await,
                    thread.codex.session.idle_pending_input.lock().await.len(),
                    server.received_requests().await.unwrap_or_default().iter()
                        .map(|request| request.url.path().to_owned()).collect::<Vec<_>>()),
            };
            match event.msg {
                EventMsg::Error(error) => eprintln!("failure-input session error: {}", error.message),
                EventMsg::TurnStarted(event) => eprintln!("failure-input started {}", event.turn_id),
                EventMsg::TurnComplete(_) if !response.requests().is_empty() => break,
                _ => {}
            }
        }
        let requests = response.requests();
        assert_eq!(requests.len(), 1, "failure must drive exactly one ordinary model request");
        assert_eq!(requests[0].inputs_of_type("function_call_output").iter()
            .filter(|item| item["call_id"] == "original-restart-call").count(), 1);
        let inputs = requests[0].message_input_texts("user");
        assert_eq!(inputs.iter().filter(|text| text.contains("original-restart-call")
            && text.contains("prepare stage: controlled Host rejection")).count(), 1);
        assert!(!manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        thread.flush_rollout().await?;
        let history = RolloutRecorder::get_rollout_history(&thread.rollout_path().unwrap()).await?;
        let mut outputs = 0;
        let mut failed = 0;
        history.scan_rollout_items(|item| {
            match item {
                RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { call_id, .. })
                    if call_id == "original-restart-call" => outputs += 1,
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(event))
                    if event.id == "original-restart-call"
                        && event.status == protocol::protocol::BuiltinToolCallStatus::Failed => failed += 1,
                _ => {}
            }
            false
        });
        assert_eq!(outputs, 1);
        assert_eq!(failed, 1);
        thread.shutdown_and_wait().await?;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("failure followup was not consumed by the normal turn path"))?
}

// A direct Host request is an owned response future, not an exec-cell owner.
// Deliberately ignore cancellation inside that future so the real turn abort
// must drop it. The concrete Host dispatch is tested in tool-service.
struct RuntimeRestartPendingHostTask {
    entered: Arc<tokio::sync::Notify>,
    reply: Arc<tokio::sync::Notify>,
    dropped: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

impl SessionTask for RuntimeRestartPendingHostTask {
    fn kind(&self) -> TaskKind { TaskKind::Regular }
    fn span_name(&self) -> &'static str { "session_task.restart_pending_host_fixture" }
    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        cancellation: CancellationToken,
    ) -> Option<String> {
        struct OwnedReply {
            dropped: Arc<AtomicBool>,
            cancelled: Arc<AtomicBool>,
            cancellation: CancellationToken,
        }
        impl Drop for OwnedReply {
            fn drop(&mut self) {
                self.cancelled.store(self.cancellation.is_cancelled(), Ordering::Release);
                self.dropped.store(true, Ordering::Release);
            }
        }
        let _reply_owner = OwnedReply {
            dropped: self.dropped.clone(), cancelled: self.cancelled.clone(), cancellation,
        };
        self.entered.notify_one();
        self.reply.notified().await;
        None
    }
}

#[tokio::test]
async fn runtime_restart_pending_owned_host_future_is_dropped_without_self_wait() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let config = test_config().await;
        let state_db = init_state_db(&config).await;
        let manager = test_thread_service_manager(
            &config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            thread_store_from_config(&config, state_db.clone()), state_db.clone(),
            TEST_INSTALLATION_ID.to_string(),
        );
        let entered = Arc::new(tokio::sync::Notify::new());
        let reply = Arc::new(tokio::sync::Notify::new());
        struct ReleaseReply(Arc<tokio::sync::Notify>);
        impl Drop for ReleaseReply { fn drop(&mut self) { self.0.notify_one(); } }
        let _release_on_drop = ReleaseReply(reply.clone());
        let dropped = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let first = manager.start_thread(config.clone()).await?;
        let mut second_config = config.clone();
        second_config.cwd = config.codex_home.join("pending-host-second").abs();
        std::fs::create_dir_all(&second_config.cwd)?;
        let second = manager.start_thread(second_config).await?;
        let context = first.thread.codex.session.new_default_turn_with_sub_id("pending-host".into()).await;
        first.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartPendingHostTask {
            entered: entered.clone(), reply: reply.clone(),
            dropped: dropped.clone(), cancelled: cancelled.clone(),
        }).await;
        entered.notified().await;
        let context = second.thread.codex.session.new_default_turn_with_sub_id("other-active".into()).await;
        second.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
        let report = manager.shutdown_for_runtime_restart(
            thread_service_api::RuntimeRestartPrepareRequest {},
        ).await;
        // Never release the Host response: completion must be real cancellation,
        // not a test pretending the Host finished preparing itself.
        assert!(dropped.load(Ordering::Acquire));
        assert!(cancelled.load(Ordering::Acquire));
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        for id in [first.thread_id, second.thread_id] {
            assert!(manager.captured_ops().iter().any(|(thread, op)|
                *thread == id && matches!(op, Op::RuntimeRestartPrepare { .. })));
            let stored = state_db.as_ref().unwrap().get_thread(id).await?.unwrap();
            assert_eq!(stored.thread_status, Some(protocol::protocol::ThreadLifecycleStatus::Final {
                result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
            }));
        }
        assert_eq!(manager.list_thread_ids().await.len(), 2);
        assert!(futures::FutureExt::now_or_never(first.thread.codex.session_loop_termination.clone()).is_none());
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("bounded pending-Host fixture timed out"))?
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn runtime_restart_prepares_durable_snapshots_without_waiting_for_resource_teardown() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let config = test_config().await;
        let state_db = init_state_db(&config).await;
        let manager = test_thread_service_manager(
            &config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            thread_store_from_config(&config, state_db.clone()), state_db,
            TEST_INSTALLATION_ID.to_string(),
        );
        let mut threads = Vec::new();
        for name in ["slow-teardown-a", "slow-teardown-b"] {
            let mut thread_config = config.clone();
            thread_config.cwd = config.codex_home.join(name).abs();
            std::fs::create_dir_all(&thread_config.cwd)?;
            let thread = manager.start_thread(thread_config).await?;
            let context = thread.thread.codex.session.new_default_turn_with_sub_id(name.into()).await;
            thread.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
            threads.push((thread, name));
        }
        // Use an existing real teardown owner, not a new production test hook.
        // Guards release on timeout/unwind, so no session-loop owner is stranded.
        let first_mcp = threads[0].0.thread.codex.session.services.mcp_connection_manager.write().await;
        let second_mcp = threads[1].0.thread.codex.session.services.mcp_connection_manager.write().await;
        let started = tokio::time::Instant::now();
        let report = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
        assert_eq!(manager.captured_ops().iter()
            .filter(|(_, op)| matches!(op, Op::RuntimeRestartPrepare { .. })).count(), 2,
            "all snapshots must be submitted before waiting for the first teardown");
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        assert!(started.elapsed() < Duration::from_secs(10));
        let submitted = manager.captured_ops().into_iter()
            .filter(|(_, op)| matches!(op, Op::RuntimeRestartPrepare { .. })).collect::<Vec<_>>();
        assert_eq!(submitted.len(), 2, "both snapshots were submitted within the shared budget");
        assert_ne!(submitted[0].0, submitted[1].0);
        assert!(manager.state.restart_prepare_gate.closed.load(Ordering::Acquire));
        assert!(matches!(manager.state.acquire_runtime_restart_permit().await,
            Err(CodexErr::RuntimeRestartPreparing)));
        assert_eq!(manager.list_thread_ids().await.len(), 2);
        for (thread, turn) in &threads {
            assert!(futures::FutureExt::now_or_never(
                thread.thread.codex.session_loop_termination.clone()).is_none());
            let history = RolloutRecorder::get_rollout_history(&thread.thread.rollout_path().unwrap()).await?;
            assert!(history.scan_rollout_items(|item| matches!(item,
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event))
                    if event.turn_id.as_deref() == Some(*turn)
                    && event.reason == TurnAbortReason::RuntimeRestartInterrupted)));
        }
        // Resource guards remain held through Prepared. Release only for this
        // test's explicit cleanup; preparation never waits for them.
        drop(first_mcp);
        drop(second_mcp);
        let retried = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
        assert_eq!(retried.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        assert_eq!(manager.list_thread_ids().await.len(), 2);
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("bounded durable-abort/slow-teardown fixture timed out"))?
}

struct RuntimeRestartCompletingTask {
    finish: Arc<tokio::sync::Notify>,
}

#[tokio::test]
async fn runtime_restart_completed_snapshot_is_flushed_without_duplicate_terminal() -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let config = test_config().await;
        let state_db = init_state_db(&config).await;
        let manager = test_thread_service_manager(
            &config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            thread_store_from_config(&config, state_db.clone()), state_db,
            TEST_INSTALLATION_ID.to_string(),
        );
        let thread = manager.start_thread(config).await?;
        let turn_id = "completed-before-dispatch".to_string();
        let finish = Arc::new(tokio::sync::Notify::new());
        let context = thread.thread.codex.session.new_default_turn_with_sub_id(turn_id.clone()).await;
        thread.thread.codex.session.start_task(context, Vec::new(),
            RuntimeRestartCompletingTask { finish: finish.clone() }).await;
        // Freeze the actual snapshot before allowing normal completion. No prepare
        // op has been submitted yet.
        manager.state.restart_prepare_gate.pending_turns.lock().await.insert(
            thread.thread_id, (thread.thread.clone(), turn_id.clone()));
        let mut completion = thread.thread.codex.session.runtime_restart_interruption.subscribe();
        finish.notify_one();
        loop {
            if matches!(completion.borrow().as_ref(),
                Some((turn, Ok(crate::session::session::RuntimeRestartTurnCompletion::CompletedAwaitingFlush)))
                    if turn == &turn_id) {
                break;
            }
            completion.changed().await?;
        }
        let path = thread.thread.rollout_path().unwrap();
        let observer: thread_service_api::RuntimeRestartInterruptionObserver =
            Arc::new(|_| Box::pin(async { panic!("completed turn must not publish interruption") }));
        let report = manager.shutdown_for_runtime_restart_with_observer(
            thread_service_api::RuntimeRestartPrepareRequest {}, Some(observer)).await;
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
        assert_eq!(manager.list_thread_ids().await, vec![thread.thread_id]);
        let history = RolloutRecorder::get_rollout_history(&path).await?;
        let mut normal = 0;
        let mut interrupted = 0;
        history.scan_rollout_items(|item| {
            match item {
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(event))
                    if event.turn_id == turn_id => normal += 1,
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event))
                    if event.turn_id.as_deref() == Some(turn_id.as_str()) => interrupted += 1,
                _ => {}
            }
            false
        });
        assert_eq!(normal, 1);
        assert_eq!(interrupted, 0);
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
        Ok::<_, anyhow::Error>(())
    }).await.map_err(|_| anyhow::anyhow!("completed snapshot fixture timed out"))?
}

impl SessionTask for RuntimeRestartCompletingTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }
    fn span_name(&self) -> &'static str {
        "session_task.restart_completing"
    }
    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        _cancellation_token: CancellationToken,
    ) -> Option<String> {
        self.finish.notified().await;
        Some("finished".to_string())
    }
}

impl SessionTask for RuntimeRestartBlockingTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }

    fn span_name(&self) -> &'static str {
        "session_task.runtime_restart_blocking"
    }

    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> Option<String> {
        cancellation_token.cancelled().await;
        None
    }
}







#[tokio::test]
async fn duplicate_runtime_restart_prepare_is_blocked() {
    let config = test_config().await;
    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );
    manager
        .state
        .restart_prepare_gate
        .closed
        .store(true, Ordering::Release);

    let report = manager
        .shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {})
        .await;

    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Blocked,
        report.status,
    );
}

#[tokio::test]
async fn concurrent_runtime_restart_shutdown_returns_one_prepared_and_one_duplicate_blocked() {
    let config = test_config().await;
    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let (first, second) = tokio::join!(
        manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}),
        manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}),
    );

    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Prepared,
        first.status,
    );
    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Blocked,
        second.status,
    );
}

// Invariant: once a restart prepare is queued for the write guard, a spawn that
// arrives later must be *rejected* (`RuntimeRestartPreparing`), not merely
// queued behind the drain. The rejection comes from the gate's `closed` check,
// not from the lock: `closed` is set before the write guard is queued, so the
// late spawn's first `closed` check fails and it never reaches `read_owned`.
//
// This was verified by experiment: replacing the FIFO-fair `read_owned` with a
// reader-preferring `try_read` spin (which ignores the writer wait-queue) still
// makes this test pass, because the `closed` check rejects the late spawn before
// any lock is acquired. Do not delete the `closed` check believing the RwLock's
// fairness covers correctness — fairness only helps liveness (a spawn that
// already passed the first check and is waiting on `read` will not be starved by
// later reads); it does not reject anything.
#[tokio::test]
async fn spawn_after_pending_restart_prepare_is_rejected_not_queued_ahead() {
    let config = test_config().await;
    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    // A live read permit keeps the write guard (and thus prepare's drain) parked.
    let held_read = Arc::clone(&manager.state.restart_prepare_gate.lock)
        .read_owned()
        .await;

    // Queue a restart prepare on its own task; it sets `closed = true` then
    // blocks on the write guard behind our read permit.
    let manager = Arc::new(manager);
    let prepare = tokio::spawn({
        let manager = Arc::clone(&manager);
        async move {
            manager
                .shutdown_for_runtime_restart(
                    thread_service_api::RuntimeRestartPrepareRequest {},
                )
                .await
        }
    });
    // Drive the prepare until it has flipped `closed` and parked on the write.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if manager
                .state
                .restart_prepare_gate
                .closed
                .load(Ordering::Acquire)
            {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("prepare should observe the gate as closed before draining");

    // A spawn arriving now must be rejected, not allowed to run ahead of the
    // pending drain.
    assert!(matches!(
        manager.state.acquire_runtime_restart_permit().await,
        Err(CodexErr::RuntimeRestartPreparing)
    ));

    // Release the read permit so prepare can drain and finish.
    drop(held_read);
    let _ = tokio::time::timeout(Duration::from_secs(10), prepare)
        .await
        .expect("prepare task should not panic")
        .expect("prepare should complete after the read permit is released");
}

#[tokio::test]
async fn waiting_restart_request_rechecks_gate_after_preflight_reopens() {
    let config = test_config().await;
    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let held_permit = Arc::clone(&manager.state.restart_prepare_gate.lock)
        .read_owned()
        .await;
    manager
        .state
        .restart_prepare_gate
        .closed
        .store(true, Ordering::Release);

    let (report, ()) = tokio::join!(
        manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}),
        async {
            tokio::task::yield_now().await;
            manager
                .state
                .restart_prepare_gate
                .closed
                .store(false, Ordering::Release);
            drop(held_permit);
        },
    );

    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Prepared,
        report.status,
    );
}

#[tokio::test(start_paused = true)]
async fn runtime_restart_prepare_drain_timeout_is_blocked_and_reopens_gate() {
    let config = test_config().await;
    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let held_permit = Arc::clone(&manager.state.restart_prepare_gate.lock)
        .read_owned()
        .await;
    let request = thread_service_api::RuntimeRestartPrepareRequest {};
    let (report, ()) = tokio::join!(manager.shutdown_for_runtime_restart(request), async {
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(11)).await;
    });
    drop(held_permit);

    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Blocked,
        report.status,
    );
    assert!(
        !manager
            .state
            .restart_prepare_gate
            .closed
            .load(Ordering::Acquire),
    );
    // The rollback uses virtual time; actual writer/task work below uses real
    // time so filesystem scheduling cannot auto-advance the prepare deadline.
    tokio::time::resume();
    let thread = manager.start_thread(config).await.expect("start after rollback");
    let entered = Arc::new(tokio::sync::Notify::new());
    let context = thread.thread.codex.session
        .new_default_turn_with_sub_id("input-after-preflight".into()).await;
    let dropped = Arc::new(AtomicBool::new(false));
    thread.thread.codex.session.start_task(context, vec![UserInput::Text {
        text: "input after safe preflight rollback".into(),
        text_elements: Vec::new(),
    }], RuntimeRestartPendingHostTask {
        entered: entered.clone(),
        reply: Arc::new(tokio::sync::Notify::new()),
        dropped: dropped.clone(),
        cancelled: Arc::new(AtomicBool::new(false)),
    }).await;
    tokio::time::timeout(Duration::from_secs(5), entered.notified()).await
        .expect("real task enters after preflight rollback");
    let cleanup = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
    assert_eq!(
        cleanup.status,
        thread_service_api::RuntimeRestartPrepareStatus::Prepared,
        "ack={:?}; submitted={:?}; terminated={}; has_state_db={}",
        thread.thread.codex.session.runtime_restart_interruption.borrow().as_ref(),
        manager.captured_ops(),
        futures::FutureExt::now_or_never(thread.thread.codex.session_loop_termination.clone()).is_some(),
        manager.state.state_db.is_some(),
    );
    assert!(dropped.load(Ordering::Acquire));
    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
}

#[tokio::test]
async fn runtime_restart_prepares_canonical_history_without_optional_state_db() -> anyhow::Result<()> {
    let config = test_config().await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, None), None,
        TEST_INSTALLATION_ID.to_string(),
    );
    let thread = manager.start_thread(config).await?;
    let context = thread.thread.codex.session.new_default_turn_with_sub_id("no-sqlite".into()).await;
    thread.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
    let report = manager.shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {}).await;
    assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
    let history = RolloutRecorder::get_rollout_history(&thread.thread.rollout_path().unwrap()).await?;
    assert!(history.scan_rollout_items(|item| matches!(item,
        RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event))
            if event.turn_id.as_deref() == Some("no-sqlite")
            && event.reason == TurnAbortReason::RuntimeRestartInterrupted)));
    assert_eq!(manager.list_thread_ids().await, vec![thread.thread_id]);
    assert!(futures::FutureExt::now_or_never(thread.thread.codex.session_loop_termination.clone()).is_none());
    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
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
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
        empty_extension_registry(),
        /*analytics_events_client*/ None,
        thread_store,
        state_db,
        live_thread_factory,
        installation_id,
        /*attestation_provider*/ None,
        crate::test_support::model_provider_factory_for_tests(),
        Arc::new(codex_code_mode_api::DisabledCodeModeRuntimeFactory),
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
        Arc::new(DisabledPluginRuntime),
        Arc::new(crate::test_support::DisabledToolServiceForTests),
        mcp_service,
    )
}

fn live_thread_snapshot_for_config(
    config: &Config,
    thread_id: ThreadId,
) -> thread_service_api::LiveThreadSnapshot {
    thread_service_api::LiveThreadSnapshot {
        info: thread_service_api::LiveThreadInfo {
            session_id: SessionId::from(thread_id),
            rollout_path: None,
        },
        config_snapshot: thread_service_api::ThreadConfigSnapshot {
            model: config.model.clone().unwrap_or_default(),
            model_provider_id: config.model_provider_id.clone(),
            service_tier: config.service_tier.clone(),
            approval_policy: config.permissions.approval_policy.value(),
            approvals_reviewer: config.approvals_reviewer,
            permission_profile: config.permissions.effective_permission_profile(),
            active_permission_profile: config.permissions.active_permission_profile(),
            cwd: config.cwd.clone(),
            workspace_roots: config.workspace_roots.clone(),
            ephemeral: config.ephemeral,
            reasoning_effort: config.model_reasoning_effort,
            personality: config.personality,
            session_source: SessionSource::Exec,
            root_agent_path: None,
            root_agent_role: None,
            thread_source: Some(ThreadSource::User),
        },
    }
}

#[tokio::test]
async fn feedback_rollout_path_reads_native_and_external_live_threads() -> anyhow::Result<()> {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let native_thread = manager.start_thread(config.clone()).await?;
    assert_eq!(
        thread_service_api::LiveThreadFeedbackRuntime::live_thread_rollout_path(
            manager.state.as_ref(),
            native_thread.thread_id,
        )
        .await?,
        native_thread.thread.rollout_path(),
    );

    let external_thread_id = ThreadId::new();
    let external_rollout_path = config
        .codex_home
        .join("external-rollout.jsonl")
        .to_path_buf();
    let mut external_snapshot = live_thread_snapshot_for_config(&config, external_thread_id);
    external_snapshot.info.rollout_path = Some(external_rollout_path.clone());
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            external_thread_id,
            external_snapshot,
            Vec::new(),
            None,
            codex_features::Features::with_defaults(),
            AgentStatus::Running,
            Vec::new(),
        )
        .await;
    assert_eq!(
        thread_service_api::LiveThreadFeedbackRuntime::live_thread_rollout_path(
            manager.state.as_ref(),
            external_thread_id,
        )
        .await?,
        Some(external_rollout_path),
    );

    let missing_thread_id = ThreadId::new();
    assert!(matches!(
        thread_service_api::LiveThreadFeedbackRuntime::live_thread_rollout_path(
            manager.state.as_ref(),
            missing_thread_id,
        )
        .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == missing_thread_id
    ));

    native_thread.thread.shutdown_and_wait().await?;
    Ok(())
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
    let auth = AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        thread_service_api::LiveThreadHooksPolicy::Rebuild,
    ));
    assert!(futures::poll!(&mut applying).is_pending());
    manager.state.threads.write().await.insert(id, replacement.thread.clone());
    drop(settings);
    assert!(matches!(applying.await, Err(CodexErr::ThreadNotFound(found)) if found == id));
    original.thread.shutdown_and_wait().await?;
    replacement.thread.shutdown_and_wait().await?;
    Ok(())
}

#[tokio::test]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn presentation_identity_matches_native_external_and_missing_display() -> anyhow::Result<()> {
    use thread_service_api::LiveThreadPresentationRuntime;
    use thread_service_api::LiveThreadHistoryRuntime;
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth = AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config, auth, thread_store_from_config(&config, state_db.clone()),
        state_db, TEST_INSTALLATION_ID.into(),
    );
    let native = manager.start_thread(config.clone()).await?;
    let session = &native.thread.codex.session;
    let forked_from_id = Some(ThreadId::new());
    {
        let mut presentation = session.display_presentation.lock().await;
        presentation.name = Some("/self".into());
        presentation.forked_from_id = forked_from_id;
    }
    session.append_display_rollout_items(&[RolloutItem::ResponseItem(
        ResponseItem::FunctionCallOutput {
            call_id: "identity-fixture".into(),
            output: protocol::models::FunctionCallOutputPayload::from_text("x".repeat(1024 * 1024)),
        },
    )]).await;
    // Identity must not wait for, inspect or copy the display item owner.
    let display_guard = session.display_rollout_items.lock().await;
    let identity = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        manager.live_thread_presentation_identity(native.thread_id),
    ).await??;
    drop(display_guard);
    let display = manager.live_thread_display_snapshot(native.thread_id).await?;
    assert_eq!(identity.name, display.presentation.name);
    assert_eq!(identity.forked_from_id, display.presentation.forked_from_id);
    assert_eq!(identity.name.as_deref(), Some("/self"));
    assert_eq!(identity.forked_from_id, forked_from_id);

    let external_id = ThreadId::new();
    manager.state.register_external_live_thread_snapshot_with_features(
        external_id, live_thread_snapshot_for_config(&config, external_id),
        Vec::new(), None, codex_features::Features::with_defaults(),
        AgentStatus::Running, Vec::new(),
    ).await;
    {
        let mut records = manager.state.external_live_threads.write().await;
        let record = records.get_mut(&external_id).unwrap();
        record.presentation.name = Some("external name".into());
        record.presentation.forked_from_id = forked_from_id;
    }
    let external = manager.live_thread_presentation_identity(external_id).await?;
    let display = manager.live_thread_display_snapshot(external_id).await?;
    assert_eq!(external.name, display.presentation.name);
    assert_eq!(external.forked_from_id, display.presentation.forked_from_id);
    assert_eq!(external.name.as_deref(), Some("external name"));
    let missing = ThreadId::new();
    assert!(matches!(manager.live_thread_presentation_identity(missing).await,
        Err(CodexErr::ThreadNotFound(id)) if id == missing));
    native.thread.shutdown_and_wait().await?;
    Ok(())
}

fn external_display_session_meta(
    thread_id: ThreadId,
    subscriptions: Option<Vec<protocol::subscriptions::PersistedSubscription>>,
) -> RolloutItem {
    RolloutItem::SessionMeta(SessionMetaLine {
        meta: SessionMeta {
            id: thread_id,
            subscriptions,
            ..Default::default()
        },
        git: None,
    })
}

fn external_display_turn_started(turn_id: &str) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: turn_id.to_string(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: Default::default(),
    }))
}

fn external_display_token_checkpoint(epoch_id: &str, input: u64) -> RolloutItem {
    RolloutItem::EventMsg(EventMsg::TokenCount(
        protocol::protocol::TokenCountEvent {
            info: None,
            rate_limits: None,
            cache_usage: Some(protocol::protocol::CacheUsageCheckpoint {
                snapshot: protocol::protocol::CacheUsageSnapshot {
                    epoch_id: epoch_id.to_string(),
                    reported_requests: "1".to_string(),
                    ended_requests: Some("1".to_string()),
                    reported_usage: None,
                    generation: None,
                    result: protocol::protocol::CacheUsageResult::Known {
                        input_tokens: input.to_string(),
                        cached_input_tokens: "5".to_string(),
                    },
                },
                turn_id: Some("turn-0".to_string()),
                settled: true,
            }),
        },
    ))
}

async fn external_display_fixture(
    thread_id: ThreadId,
    initial_display_items: Vec<RolloutItem>,
) -> anyhow::Result<(ThreadService, tempfile::TempDir, ThreadId)> {
    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth = AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            thread_id,
            live_thread_snapshot_for_config(&config, thread_id),
            Vec::new(),
            None,
            codex_features::Features::with_defaults(),
            AgentStatus::Running,
            initial_display_items,
        )
        .await;
    // The caller owns the temp dir so the fixture outlives registration.
    Ok((manager, temp_dir, thread_id))
}

#[tokio::test]
async fn external_live_display_snapshot_shares_payloads_and_isolates_appends() -> anyhow::Result<()> {
    use thread_service_api::LiveThreadHistoryRuntime;

    let first = RolloutItem::ResponseItem(assistant_msg("first"));
    let second = RolloutItem::ResponseItem(assistant_msg("second"));
    let (manager, _temp_dir, thread_id) =
        external_display_fixture(ThreadId::new(), vec![first.clone(), second.clone()]).await?;

    let before = manager.live_thread_display_snapshot(thread_id).await?;
    assert_eq!(
        serde_json::to_value(&before.items).unwrap(),
        serde_json::to_value(vec![first.clone(), second.clone()]).unwrap(),
    );
    // The snapshot must alias the record's payloads instead of re-allocating them.
    {
        let records = manager.state.external_live_threads.read().await;
        let record = records.get(&thread_id).expect("external record");
        for (snapshot_item, record_item) in before.items.iter().zip(record.display_items.iter()) {
            assert!(Arc::ptr_eq(snapshot_item, record_item));
        }
    }

    let appended = RolloutItem::ResponseItem(assistant_msg("appended"));
    manager
        .state
        .append_external_live_thread_display_items(
            thread_id,
            std::slice::from_ref(&appended),
            None,
        )
        .await;

    // The already returned snapshot must not observe the append.
    assert_eq!(before.items.len(), 2);
    assert_eq!(
        serde_json::to_value(before.items[0].as_ref()).unwrap(),
        serde_json::to_value(&first).unwrap(),
    );

    let after = manager.live_thread_display_snapshot(thread_id).await?;
    assert_eq!(
        serde_json::to_value(&after.items).unwrap(),
        serde_json::to_value(vec![first, second, appended]).unwrap(),
    );
    Ok(())
}

#[tokio::test]
async fn external_live_record_revision_is_unique_across_rebuilds() -> anyhow::Result<()> {
    use thread_service_api::LiveThreadHistoryRuntime;

    // The same thread id is unloaded and re-registered, which is what happens
    // when a thread idle-unloads and is resumed. The two records are distinct
    // instances with different display content, so their revisions must differ;
    // otherwise the projection cache would serve the retired record's turns.
    let thread_id = ThreadId::new();
    let (manager, temp_dir, _) =
        external_display_fixture(thread_id, vec![RolloutItem::ResponseItem(assistant_msg("a"))])
            .await?;
    let first_revision = manager
        .live_thread_display_snapshot(thread_id)
        .await?
        .items_revision;

    // Simulate unload: drop the record, then register the same id again.
    manager.state.external_live_threads.write().await.remove(&thread_id);
    let mut rebuilt_config = test_config().await;
    rebuilt_config.codex_home = temp_dir.path().join("codex-home").abs();
    rebuilt_config.cwd = rebuilt_config.codex_home.abs();
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            thread_id,
            live_thread_snapshot_for_config(&rebuilt_config, thread_id),
            Vec::new(),
            None,
            codex_features::Features::with_defaults(),
            AgentStatus::Running,
            vec![RolloutItem::ResponseItem(assistant_msg("b"))],
        )
        .await;
    let second_revision = manager
        .live_thread_display_snapshot(thread_id)
        .await?
        .items_revision;

    assert_ne!(
        first_revision, second_revision,
        "a rebuilt external record must not reuse a retired instance's revision"
    );
    Ok(())
}

#[tokio::test]
async fn external_live_display_snapshot_matches_rollout_cache_and_subscription_facts()
-> anyhow::Result<()> {
    use thread_service_api::LiveThreadHistoryRuntime;

    let thread_id = ThreadId::new();
    let subscriptions = Some(vec![protocol::subscriptions::PersistedSubscription::EventCommand {
        subscription_id: "sub-1".to_string(),
        command: "true".to_string(),
        cwd: None,
        label: None,
    }]);
    let items = vec![
        external_display_session_meta(thread_id, subscriptions.clone()),
        external_display_turn_started("turn-0"),
        external_display_token_checkpoint(&thread_id.to_string(), 42),
        external_display_session_meta(thread_id, subscriptions),
        external_display_turn_started("turn-1"),
    ];
    let (manager, _temp_dir, thread_id) = external_display_fixture(thread_id, items).await?;

    let snapshot = manager.live_thread_display_snapshot(thread_id).await?;
    // Two turns start but neither completes, so the replay is unknown; the
    // expected shape is pinned here rather than recomputed with the same
    // borrowed implementation the snapshot path uses.
    let cache_usage = snapshot.cache_usage.expect("external cache usage");
    assert_eq!(cache_usage.epoch_id, thread_id.to_string());
    assert_eq!(
        cache_usage.result,
        protocol::protocol::CacheUsageResult::Unknown {
            reason: protocol::protocol::CacheUsageUnknownReason::UnclosedScope,
        },
    );
    assert_eq!(cache_usage.ended_requests, None);
    assert!(cache_usage.generation.is_none());
    // The last SessionMeta carrying subscriptions starts the active window.
    assert_eq!(snapshot.active_subscription_events_start, 4);
    Ok(())
}

#[tokio::test]
async fn external_live_thread_feature_enabled_reads_registered_features() -> anyhow::Result<()> {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config
        .features
        .enable(Feature::Apps)
        .expect("apps should be enableable in tests");
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let native_thread = manager.start_thread(config.clone()).await?;
    assert!(
        thread_service_api::LiveThreadInspectionRuntime::live_thread_feature_enabled(
            manager.state.as_ref(),
            native_thread.thread_id,
            Feature::Apps,
        )
        .await?
    );
    native_thread.thread.shutdown_and_wait().await?;

    let enabled_thread_id = ThreadId::new();
    let mut enabled_features = codex_features::Features::with_defaults();
    enabled_features.enable(Feature::Apps);
    let session_layer = config_service::ConfigLayerEntry::new(
        codex_config_types::ConfigLayerSource::SessionFlags,
        toml::from_str(r#"instruction_files = ["/tmp/external-role.md"]"#).expect("session config"),
    );
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            enabled_thread_id,
            live_thread_snapshot_for_config(&config, enabled_thread_id),
            vec![session_layer.clone()],
            None,
            enabled_features,
            AgentStatus::Running,
            Vec::new(),
        )
        .await;

    assert!(
        thread_service_api::LiveThreadInspectionRuntime::live_thread_feature_enabled(
            manager.state.as_ref(),
            enabled_thread_id,
            Feature::Apps,
        )
        .await?
    );
    let refresh_snapshot =
        thread_service_api::LiveThreadInspectionRuntime::live_thread_config_refresh_snapshot(
            manager.state.as_ref(),
            enabled_thread_id,
        )
        .await?;
    assert_eq!(refresh_snapshot.session_layers, vec![session_layer]);

    let disabled_thread_id = ThreadId::new();
    let mut disabled_features = codex_features::Features::with_defaults();
    disabled_features.disable(Feature::Apps);
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            disabled_thread_id,
            live_thread_snapshot_for_config(&config, disabled_thread_id),
            Vec::new(),
            None,
            disabled_features,
            AgentStatus::Running,
            Vec::new(),
        )
        .await;

    assert!(
        !thread_service_api::LiveThreadInspectionRuntime::live_thread_feature_enabled(
            manager.state.as_ref(),
            disabled_thread_id,
            Feature::Apps,
        )
        .await?
    );

    let missing_thread_id = ThreadId::new();
    let err = thread_service_api::LiveThreadInspectionRuntime::live_thread_feature_enabled(
        manager.state.as_ref(),
        missing_thread_id,
        Feature::Apps,
    )
    .await
    .expect_err("unknown thread should still fail");
    assert!(matches!(err, CodexErr::ThreadNotFound(id) if id == missing_thread_id));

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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
        codex_exec_server::EnvironmentManager::create_for_tests(
            Some("none".to_string()),
            runtime_paths,
        )
        .await,
    );
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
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

#[tokio::test]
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
        codex_exec_server::EnvironmentManager::from_codex_home(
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
        CodexAuth::from_api_key("dummy"),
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
        AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy")),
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
    let expected_path = root_agent_path_from_cwd(config.cwd.as_path()).expect("root path");
    assert_eq!(snapshot.root_agent_path.as_deref(), Some(expected_path.as_str()));
    assert_eq!(snapshot.cwd, config.cwd);
    assert!(snapshot.ephemeral);
    assert_eq!(
        manager.agent_control().get_agent_metadata(started.thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(expected_path),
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
            &config, AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy")),
            thread_store_from_config(&config, None), None, TEST_INSTALLATION_ID.to_string(),
            Arc::new(DisabledApiRuntimeFactory), Arc::new(StartupProbeFactory(probe.clone())),
        );
        let expected_path = if mode == Some(RootThreadMode::Chat) {
            Some(thread_service_api::new_chat_root_agent_path())
        } else {
            explicit_path.map(|p| AgentPath::try_from(p).expect("path"))
        };
        let metadata = expected_path.clone().map(|path| AgentMetadata {
            agent_path: Some(path), agent_role: Some("test-role".into()), ..Default::default()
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
        assert_eq!(snapshot.root_agent_path, expected_path.as_ref().map(ToString::to_string));
        assert_eq!(snapshot.root_agent_role.as_deref(), explicit_path.map(|_| "test-role"));
        assert_eq!(snapshot.cwd, config.cwd);
        assert_eq!(crate::session::tests::root_mode_for_startup_test(
            &started.thread.codex.session).await, mode);
        let registered = manager.agent_control().get_agent_metadata(started.thread_id);
        assert_eq!(registered.as_ref().and_then(|m| m.agent_path.clone()), expected_path);
        assert_eq!(registered.and_then(|m| m.agent_role), explicit_path.map(|_| "test-role".into()));
        assert!(started.session_configured.rollout_path.is_none());
        assert!(started.thread.rollout_path().is_none());
        assert!(started.thread.state_db().is_none());
        assert!(started.thread.codex.session.live_thread().is_none());
        assert!(!config.codex_home.join("sessions").exists());
        assert_eq!(probe.creates.load(Ordering::SeqCst), 0);
        assert_eq!(probe.updates.load(Ordering::SeqCst), 0);
        if explicit_path.is_some() {
            let error = manager.start_thread_with_options_and_root_mode(options(), mode)
                .await.err().expect("same root path must still conflict");
            assert!(error.to_string().contains("already exists"));
            assert_eq!(manager.list_thread_ids().await.len(), 1);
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
        &config, AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy")),
        store.clone(), None, TEST_INSTALLATION_ID.to_string(),
        Arc::new(DisabledApiRuntimeFactory), Arc::new(StartupProbeFactory(probe.clone())),
    );
    let path = AgentPath::try_from("/persistent_root").expect("path");
    let options = |agent_path: AgentPath| StartThreadOptions {
        config: config.clone(), initial_history: InitialHistory::New,
        session_source: Some(SessionSource::VSCode),
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path), agent_role: Some("test-role".into()),
            ..Default::default()
        }),
        thread_source: Some(ThreadSource::User), dynamic_tools: Vec::new(),
        persist_extended_history: false, metrics_service_name: None,
        parent_trace: None, environments: Vec::new(),
    };
    let mode = Some(protocol::protocol::RootThreadMode::Project);
    let error = manager.start_thread_with_options_and_root_mode(options(path.clone()), mode)
        .await.err().expect("metadata failure must be checked");
    assert!(error.to_string().contains("failed to persist root agent metadata"));
    assert!(error.to_string().contains("injected startup metadata failure"));
    assert!(manager.list_thread_ids().await.is_empty());
    assert_eq!(probe.updates.load(Ordering::SeqCst), 1);
    assert_eq!(probe.shutdowns.load(Ordering::SeqCst), 1);
    let failed_id = probe.created_ids.lock().expect("probe lock")[0];
    assert!(manager.agent_control().get_agent_metadata(failed_id).is_none());
    // The reservation must be reusable even though the failed spawn had an ID.
    let reservation = manager.agent_control().reserve_root_scope_agent_path(&path)
        .expect("failed root reservation must be released");
    drop(reservation);
    // A failed persistent create can leave durable metadata; use a new path for
    // the healthy control, rather than assuming rollback deletes stored facts.
    let healthy_path = AgentPath::try_from("/persistent_healthy").expect("path");
    let started = manager.start_thread_with_options_and_root_mode(options(healthy_path.clone()), mode)
        .await.expect("healthy persistent write");
    assert_eq!(probe.updates.load(Ordering::SeqCst), 2);
    started.thread.flush_rollout().await.expect("flush persistent metadata");
    let stored = store.read_thread(ReadThreadParams {
        thread_id: started.thread_id, include_archived: true, include_history: false,
    }).await.expect("read actual stored thread");
    assert_eq!(stored.agent_path.as_deref(), Some(healthy_path.as_str()));
    assert_eq!(stored.agent_role.as_deref(), Some("test-role"));
    assert_eq!(stored.root_thread_mode, mode);
    assert_eq!(stored.cwd, config.cwd.to_path_buf());
    assert!(started.session_configured.rollout_path.is_some());
    assert_eq!(manager.agent_control().get_agent_metadata(started.thread_id)
        .and_then(|m| m.agent_path), Some(healthy_path));
    manager.state.shutdown_live_thread(started.thread_id).await.expect("shutdown");
}

#[tokio::test]
async fn start_thread_rejects_duplicate_root_scope_agent_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let agent_path = AgentPath::try_from("/project_alpha").expect("agent path");
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        }),
        thread_source: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };

    manager
        .start_thread_with_options(start_options())
        .await
        .expect("first thread should start");
    let duplicate = manager.start_thread_with_options(start_options()).await;

    let Err(error) = duplicate else {
        panic!("duplicate agent path should fail");
    };
    assert!(error.to_string().contains("already exists"));
    assert_eq!(manager.list_thread_ids().await.len(), 1);
}

// Two independent sessions must be able to hold the restart-admission permit at
// the same time. The hook parks every spawn that acquired the permit on a shared
// barrier of size 2: it only releases once both spawns are simultaneously past
// `acquire_runtime_restart_permit`. With the old exclusive `Mutex<()>` the first
// spawn holds the lock while waiting at the barrier, the second can never reach
// it, and the spawn never returns (the guard would have to fail to prove it).
// Reverse-verified: reverting `RestartPrepareGate` to `Mutex` makes this deadlock
// and fail the surrounding timeout.
#[tokio::test]
async fn concurrent_spawns_hold_restart_permit_simultaneously() {
    let temp_dir = tempdir().expect("tempdir");
    let mut base_config = test_config().await;
    base_config.codex_home = temp_dir.path().join("codex-home").abs();
    std::fs::create_dir_all(&base_config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&base_config).await;
    let manager = Arc::new(test_thread_service_manager(
        &base_config,
        auth_manager,
        thread_store_from_config(&base_config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    ));

    *manager
        .state
        .spawn_permit_hook
        .lock()
        .expect("lock spawn permit hook") = Some(Arc::new(SpawnPermitHook {
        barrier: Arc::new(tokio::sync::Barrier::new(2)),
    }));

    let config_for = |name: &str| {
        let mut config = base_config.clone();
        let cwd = temp_dir.path().join(name).abs();
        std::fs::create_dir_all(&cwd).expect("create cwd");
        config.cwd = cwd;
        config
    };
    let first = config_for("first");
    let second = config_for("second");

    // A barrier of 2 only resolves if both spawns reach it while holding the
    // permit. If they serialized, the first would block forever and this timeout
    // would fire.
    let started = tokio::time::Instant::now();
    let (first_result, second_result) = tokio::time::timeout(
        Duration::from_secs(30),
        async {
            tokio::join!(manager.start_thread(first), manager.start_thread(second))
        },
    )
    .await
    .expect("two spawns must reach the permit barrier concurrently");
    let elapsed = started.elapsed();

    first_result.expect("first concurrent spawn should succeed");
    second_result.expect("second concurrent spawn should succeed");
    assert_eq!(manager.list_thread_ids().await.len(), 2);
    assert!(
        elapsed < Duration::from_secs(20),
        "concurrent spawns should overlap, took {elapsed:?}",
    );
}

#[tokio::test]
async fn concurrent_start_thread_materializes_only_one_root_scope_agent_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let agent_path = AgentPath::try_from("/project_alpha").expect("agent path");
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        }),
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

    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let error = first.err().or_else(|| second.err()).expect("one rejection");
    assert!(error.to_string().contains("already exists"));
    assert_eq!(manager.list_thread_ids().await.len(), 1);
}

#[tokio::test]
async fn concurrent_pathless_roots_with_the_same_cwd_materialize_only_one_derived_path() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );

    let (first, second) = tokio::join!(
        manager.start_thread(config.clone()),
        manager.start_thread(config.clone())
    );

    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let successful_thread_id = first
        .as_ref()
        .ok()
        .or_else(|| second.as_ref().ok())
        .map(|thread| thread.thread_id)
        .expect("one successful thread");
    let error = first.err().or_else(|| second.err()).expect("one rejection");
    assert!(error.to_string().contains("already exists"));
    let derived_path = AgentPath::try_from("/shared_project").expect("derived path");
    assert_eq!(
        manager
            .agent_control()
            .get_agent_metadata(successful_thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(derived_path)
    );
    assert_eq!(manager.list_thread_ids().await.len(), 1);
}

#[tokio::test]
async fn plain_resume_reclaims_its_persisted_path_but_fork_cannot_take_it() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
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
    manager
        .remove_thread(&source.thread_id)
        .await
        .expect("remove source thread");

    let fork_error = match manager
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
    {
        Ok(_) => panic!("fresh fork must not claim the persisted cwd-derived path"),
        Err(error) => error,
    };
    assert!(
        fork_error
            .to_string()
            .contains("already belongs to persisted thread")
    );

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
        Some(AgentPath::try_from("/shared_project").expect("derived path"))
    );
    assert_eq!(manager.list_thread_ids().await, vec![source.thread_id]);
}

#[tokio::test]
async fn concurrent_cold_resume_of_same_thread_id_cannot_materialize_two_paths() {
    let temp_dir = tempdir().expect("tempdir");
    let mut base_config = test_config().await;
    base_config.codex_home = temp_dir.path().join("codex-home").abs();
    base_config.cwd = temp_dir.path().join("original").abs();
    std::fs::create_dir_all(&base_config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&base_config.cwd).expect("create original cwd");
    let first_path = AgentPath::try_from("/first").expect("first path");
    let second_path = AgentPath::try_from("/second").expect("second path");
    let mut first_config = base_config.clone();
    first_config.cwd = temp_dir.path().join("first").abs();
    let mut second_config = base_config.clone();
    second_config.cwd = temp_dir.path().join("second").abs();
    std::fs::create_dir_all(&first_config.cwd).expect("create first cwd");
    std::fs::create_dir_all(&second_config.cwd).expect("create second cwd");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
    let first_owner = manager
        .state
        .root_agent_registry
        .agent_id_for_path(&first_path);
    let second_owner = manager
        .state
        .root_agent_registry
        .agent_id_for_path(&second_path);
    assert_eq!(first_owner, None);
    assert_eq!(second_owner, Some(thread_id));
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
    assert_eq!(persisted.agent_path.as_deref(), Some("/second"));
}

#[tokio::test]
async fn detached_review_fork_with_parent_cwd_materializes_as_non_root() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = temp_dir.path().join("shared-project").abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    std::fs::create_dir_all(&config.cwd).expect("create shared cwd");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let parent = manager
        .start_thread(config.clone())
        .await
        .expect("start parent thread");

    let review_thread_id = crate::NativeDetachedReviewRuntime::fork_detached_review_thread(
        &manager,
        parent.thread_id,
        config,
        /*trace*/ None,
    )
    .await
    .expect("detached review should not compete for the parent root path");

    assert_ne!(review_thread_id, parent.thread_id);
    assert!(
        manager
            .agent_control()
            .get_agent_metadata(review_thread_id)
            .is_none()
    );
}

#[tokio::test]
async fn removed_root_scope_agent_path_can_be_reused() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let agent_path = AgentPath::try_from("/project_alpha").expect("agent path");
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        }),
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
        .expect("agent path should be reusable after live removal");
}

#[tokio::test]
async fn shutdown_root_scope_agent_path_can_be_reused() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let agent_path = AgentPath::try_from("/project_alpha").expect("agent path");
    let start_options = || StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        }),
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
    let report = manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    assert_eq!(report.completed, vec![first.thread_id]);
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());

    manager
        .start_thread_with_options(start_options())
        .await
        .expect("agent path should be reusable after shutdown removal");
}

#[tokio::test]
async fn root_scope_project_agent_path_is_not_listed_under_root_prefix() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
    );
    let alpha_path = AgentPath::try_from("/project_alpha").expect("agent path");
    let beta_path = AgentPath::try_from("/project_beta").expect("agent path");
    let start_root = |agent_path: AgentPath| StartThreadOptions {
        config: config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(agent_path),
            ..Default::default()
        }),
        thread_source: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };
    let alpha_thread = manager
        .start_thread_with_options(start_root(alpha_path.clone()))
        .await
        .expect("alpha thread should start");
    manager
        .start_thread_with_options(start_root(beta_path.clone()))
        .await
        .expect("beta thread should start");

    let control = manager.agent_control();
    let root_prefixed = control
        .list_agents(alpha_thread.thread_id, &SessionSource::Exec, Some("/root"))
        .await
        .expect("list root prefix");
    assert!(root_prefixed.is_empty());

    let all_agents = control
        .list_agents(alpha_thread.thread_id, &SessionSource::Exec, None)
        .await
        .expect("list all agents");
    assert!(
        all_agents
            .iter()
            .any(|agent| agent.agent_name == alpha_path.to_string())
    );
    assert!(
        all_agents
            .iter()
            .any(|agent| agent.agent_name == beta_path.to_string())
    );
}

#[tokio::test]
async fn start_thread_keeps_internal_threads_hidden_from_normal_lookups() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
            .is_some()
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
async fn persisted_external_thread_facts_classifies_stored_threads() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    let store_id = format!("thread-provider-facts-{}", uuid::Uuid::new_v4());
    config.experimental_thread_store = crate::config::ThreadStoreConfig::InMemory {
        id: store_id.clone(),
    };
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let thread_store = thread_store_from_config(&config, state_db.clone());
    let in_memory_store = thread_store::InMemoryThreadStore::for_id(&store_id);
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store.clone(),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );

    let native_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000701").expect("native id");
    let terminal_external_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000702").expect("terminal id");
    let running_external_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000703").expect("running id");
    let descriptor_external_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000704").expect("descriptor id");
    let missing_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000705").expect("missing id");
    let external_subagent_id =
        ThreadId::from_string("00000000-0000-4000-8000-000000000706").expect("subagent id");
    let live_native_thread = manager
        .start_thread(config.clone())
        .await
        .expect("start live native thread");

    seed_provider_facts_thread(
        thread_store.as_ref(),
        native_id,
        "mock_provider",
        Vec::new(),
        &config.cwd,
    )
    .await;
    seed_provider_facts_thread(
        thread_store.as_ref(),
        terminal_external_id,
        "claude_cli",
        vec![RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(
            ExternalTerminalStatusEvent {
                thread_id: terminal_external_id,
                turn_id: "terminal-turn".to_string(),
                status: ExternalTerminalStatus::Errored,
                message: Some("provider failed".to_string()),
                terminal_at_ms: 1,
            },
        ))],
        &config.cwd,
    )
    .await;
    seed_provider_facts_thread(
        thread_store.as_ref(),
        running_external_id,
        "claude_cli",
        Vec::new(),
        &config.cwd,
    )
    .await;
    seed_provider_facts_thread(
        thread_store.as_ref(),
        descriptor_external_id,
        "opencode",
        vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: descriptor_external_id,
                cwd: config.cwd.to_path_buf(),
                source: SessionSource::VSCode,
                thread_source: Some(ThreadSource::User),
                model_provider: Some("opencode".to_string()),
                external_reconnect: Some(ExternalReconnectDescriptor {
                    provider: "opencode".to_string(),
                    transport: ExternalReconnectTransport::OpencodeHttp,
                    session_identity: ExternalProviderSessionIdentity {
                        session_id: "opencode-session".to_string(),
                    },
                    restore_plan: Some(ExternalRestorePlan::opencode_restore_disabled(true)),
                }),
                ..Default::default()
            },
            git: None,
        })],
        &config.cwd,
    )
    .await;
    seed_external_subagent_provider_facts_thread(
        thread_store.as_ref(),
        external_subagent_id,
        native_id,
        "claude_cli",
        &config.cwd,
    )
    .await;
    let descriptor_rollout_path = config.codex_home.join("descriptor-rollout.jsonl");
    thread_store
        .resume_thread(ResumeThreadParams {
            thread_id: descriptor_external_id,
            rollout_path: Some(descriptor_rollout_path.to_path_buf()),
            history: None,
            include_archived: true,
            metadata: provider_facts_metadata("opencode", &config.cwd),
            event_persistence_mode: ThreadEventPersistenceMode::default(),
        })
        .await
        .expect("register descriptor rollout path");

    assert_eq!(
        manager
            .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::ThreadId(
                native_id,
            ))
            .await
            .expect("native facts should load"),
        None
    );

    let terminal_facts = manager
        .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::ThreadId(
            terminal_external_id,
        ))
        .await
        .expect("terminal external facts should load")
        .expect("terminal external root facts");
    assert_eq!(terminal_facts.provider_id, "claude_cli");
    assert_eq!(
        terminal_facts.restore_eligibility,
        ExternalLiveRestoreEligibility::TerminalReadOnly
    );
    assert_eq!(
        manager
            .external_thread_input_route(terminal_external_id)
            .await
            .expect("terminal external input route should load"),
        thread_service_api::ExternalThreadInputRoute::PersistedExternal {
            thread_id: terminal_external_id,
            provider_id: "claude_cli".to_string(),
        }
    );

    let running_facts = manager
        .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::ThreadId(
            running_external_id,
        ))
        .await
        .expect("running external facts should load")
        .expect("running external root facts");
    assert_eq!(
        running_facts.restore_eligibility,
        ExternalLiveRestoreEligibility::RunningNoDescriptor
    );

    let descriptor_facts = manager
        .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::RolloutPath(
            descriptor_rollout_path.to_path_buf(),
        ))
        .await
        .expect("descriptor external facts should load by path")
        .expect("descriptor external root facts");
    assert_eq!(descriptor_facts.thread_id, descriptor_external_id);
    assert_eq!(descriptor_facts.provider_id, "opencode");
    assert!(matches!(
        descriptor_facts.restore_eligibility,
        ExternalLiveRestoreEligibility::RunningDescriptorPresentRestoreDisabled { .. }
    ));

    let subagent_facts = manager
        .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::ThreadId(
            external_subagent_id,
        ))
        .await
        .expect("external subagent facts should load")
        .expect("external subagent should be classified");
    assert_eq!(subagent_facts.provider_id, "claude_cli");
    assert_eq!(
        manager
            .external_thread_input_route(external_subagent_id)
            .await
            .expect("external subagent input route should load"),
        thread_service_api::ExternalThreadInputRoute::PersistedExternal {
            thread_id: external_subagent_id,
            provider_id: "claude_cli".to_string(),
        }
    );

    assert_eq!(
        manager
            .persisted_external_thread_facts(PersistedThreadProviderFactsSelector::ThreadId(
                missing_id,
            ))
            .await
            .expect("missing thread facts should load"),
        None
    );
    assert_eq!(
        manager
            .external_thread_input_route(native_id)
            .await
            .expect("native input route should load"),
        thread_service_api::ExternalThreadInputRoute::NativeRequired
    );
    let calls_before_live_native_route = in_memory_store.calls().await;
    assert_eq!(
        manager
            .external_thread_input_route(live_native_thread.thread_id)
            .await
            .expect("live native input route should load"),
        thread_service_api::ExternalThreadInputRoute::NativeRequired
    );
    let calls_after_live_native_route = in_memory_store.calls().await;
    assert_eq!(
        calls_after_live_native_route.read_thread, calls_before_live_native_route.read_thread,
        "live native input route should not read persisted thread facts"
    );
    assert_eq!(
        manager
            .external_thread_input_route(missing_id)
            .await
            .expect("missing input route should load"),
        thread_service_api::ExternalThreadInputRoute::NativeRequired
    );

    let calls_before_persisted_routes = in_memory_store.calls().await;
    let persisted_route_ids = [
        terminal_external_id,
        running_external_id,
        external_subagent_id,
        native_id,
    ];
    for persisted_id in persisted_route_ids {
        manager
            .external_thread_input_route(persisted_id)
            .await
            .expect("persisted input route should load");
    }
    let calls_after_persisted_routes = in_memory_store.calls().await;
    assert_eq!(
        calls_after_persisted_routes.read_thread, calls_before_persisted_routes.read_thread,
        "persisted input routing must not read stored thread history"
    );
    assert_eq!(
        calls_after_persisted_routes.read_thread_provider_facts
            - calls_before_persisted_routes.read_thread_provider_facts,
        4,
        "each persisted input route resolves provider facts exactly once"
    );

    live_native_thread
        .thread
        .shutdown_and_wait()
        .await
        .expect("shutdown live native thread");
    let _ = thread_store::InMemoryThreadStore::remove_id(&store_id);
}

async fn seed_external_subagent_provider_facts_thread(
    thread_store: &dyn ThreadStore,
    thread_id: ThreadId,
    parent_thread_id: ThreadId,
    provider: &str,
    cwd: &AbsolutePathBuf,
) {
    let agent_path = AgentPath::derive(None, "external_worker").expect("external agent path");
    let agent_path_string = agent_path.to_string();
    let mut metadata = provider_facts_metadata("openai", cwd);
    metadata.root_agent_role = Some(provider.to_string());
    metadata.root_agent_path = Some(agent_path_string.clone());
    let source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id,
        depth: 1,
        agent_path: Some(agent_path),
        agent_nickname: Some(provider.to_string()),
        agent_role: Some(provider.to_string()),
    });
    thread_store
        .create_thread(CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: source.clone(),
            thread_source: Some(ThreadSource::Subagent),
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata,
            event_persistence_mode: ThreadEventPersistenceMode::default(),
        })
        .await
        .expect("create external subagent provider facts thread");
    thread_store
        .update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                model_provider: Some("openai".to_string()),
                source: Some(source.clone()),
                thread_source: Some(Some(ThreadSource::Subagent)),
                agent_nickname: Some(Some(provider.to_string())),
                agent_role: Some(Some(provider.to_string())),
                agent_path: Some(Some(agent_path_string.clone())),
                cwd: Some(cwd.to_path_buf()),
                ..Default::default()
            },
            include_archived: true,
        })
        .await
        .expect("materialize external subagent provider facts metadata");
    let stored = thread_store
        .read_thread(ReadThreadParams {
            thread_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read external subagent provider facts thread");
    assert_eq!(stored.model_provider, "openai");
    assert_eq!(stored.source, source);
    assert_eq!(stored.agent_nickname.as_deref(), Some(provider));
    assert_eq!(stored.agent_role.as_deref(), Some(provider));
    assert_eq!(
        stored.agent_path.as_deref(),
        Some(agent_path_string.as_str())
    );
}

async fn seed_provider_facts_thread(
    thread_store: &dyn ThreadStore,
    thread_id: ThreadId,
    model_provider: &str,
    items: Vec<RolloutItem>,
    cwd: &AbsolutePathBuf,
) {
    thread_store
        .create_thread(CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: SessionSource::VSCode,
            thread_source: Some(ThreadSource::User),
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: provider_facts_metadata(model_provider, cwd),
            event_persistence_mode: ThreadEventPersistenceMode::default(),
        })
        .await
        .expect("create provider facts thread");
    thread_store
        .update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                model_provider: Some(model_provider.to_string()),
                source: Some(SessionSource::VSCode),
                thread_source: Some(Some(ThreadSource::User)),
                cwd: Some(cwd.to_path_buf()),
                ..Default::default()
            },
            include_archived: true,
        })
        .await
        .expect("update provider facts metadata");
    if !items.is_empty() {
        thread_store
            .append_items(AppendThreadItemsParams { thread_id, items })
            .await
            .expect("append provider facts items");
    }
}

fn provider_facts_metadata(
    model_provider: &str,
    cwd: &AbsolutePathBuf,
) -> ThreadPersistenceMetadata {
    ThreadPersistenceMetadata {
        cwd: Some(cwd.to_path_buf()),
        model_provider: model_provider.to_string(),
        memory_mode: ThreadMemoryMode::Disabled,
        root_agent_role: None,
        root_agent_path: None,
        root_thread_mode: None,
    }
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
async fn runtime_restart_prepare_interrupts_all_snapshotted_active_native_turns()
-> anyhow::Result<()> {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");

    let auth_manager =
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let state_db_runtime = state_db.clone().expect("state db");
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let first = manager.start_thread(config.clone()).await?;
    let mut second_config = config.clone();
    second_config.cwd = temp_dir.path().join("second-project").abs();
    std::fs::create_dir_all(&second_config.cwd).expect("create second project");
    let second = manager.start_thread(second_config).await?;
    let expected = [
        (first.thread_id, "restart-turn-first"),
        (second.thread_id, "restart-turn-second"),
    ];
    for (thread, (_, turn_id)) in [
        (first.thread.clone(), expected[0]),
        (second.thread.clone(), expected[1]),
    ] {
        let turn_context = thread
            .codex
            .session
            .new_default_turn_with_sub_id(turn_id.to_string())
            .await;
        thread
            .codex
            .session
            .start_task(turn_context, Vec::new(), RuntimeRestartBlockingTask)
            .await;
        assert_eq!(
            thread.codex.session.active_turn_id().await.as_deref(),
            Some(turn_id),
        );
    }

    let (observed_tx, mut observed_rx) = tokio::sync::mpsc::channel(2);
    let observer: thread_service_api::RuntimeRestartInterruptionObserver = Arc::new(move |id| {
        let observed_tx = observed_tx.clone();
        Box::pin(async move {
            observed_tx.send(id).await.map_err(|error| error.to_string())
        })
    });
    let report = manager
        .shutdown_for_runtime_restart_with_observer(
            thread_service_api::RuntimeRestartPrepareRequest {},
            Some(observer),
        )
        .await;

    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Prepared,
        report.status,
    );
    assert_eq!(manager.list_thread_ids().await.len(), 2,
        "prepare preserves live sessions and writers until the Host exits");
    let mut observed = vec![
        observed_rx.try_recv().expect("first confirmed interruption published before return"),
        observed_rx.try_recv().expect("second confirmed interruption published before return"),
    ];
    observed.sort_by_key(ToString::to_string);
    let mut expected_ids = expected.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    expected_ids.sort_by_key(ToString::to_string);
    assert_eq!(observed, expected_ids);
    for (thread_id, _) in expected {
        let stored = state_db_runtime
            .get_thread(thread_id)
            .await?
            .expect("interrupted thread metadata");
        assert_eq!(
            stored.thread_status,
            Some(protocol::protocol::ThreadLifecycleStatus::Final {
                result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
            }),
        );
    }

    let cleanup = manager
        .shutdown_all_threads_for_runtime_teardown_bounded(Duration::from_secs(10))
        .await;
    assert_eq!(cleanup.completed.len(), 2);
    assert!(cleanup.submit_failed.is_empty());
    assert!(cleanup.timed_out.is_empty());
    for (thread_id, _) in expected {
        let stored = state_db_runtime
            .get_thread(thread_id)
            .await?
            .expect("interrupted thread metadata after generic cleanup");
        assert_eq!(
            stored.thread_status,
            Some(protocol::protocol::ThreadLifecycleStatus::Final {
                result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
            }),
        );
    }

    Ok(())
}

#[tokio::test]
async fn runtime_restart_failed_ack_never_publishes_interruption() -> anyhow::Result<()> {
    use crate::session::tests::{RetractionFailingThreadStore, RetractionPersistenceFailure};
    for failure in [
        RetractionPersistenceFailure::RestartAppend,
        RetractionPersistenceFailure::RestartFlush,
    ] {
        let config = test_config().await;
        let store = Arc::new(RetractionFailingThreadStore::new(failure));
        let manager = test_thread_service_manager(
            &config,
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
            store,
            None,
            TEST_INSTALLATION_ID.to_string(),
        );
        let thread = manager.start_thread(config).await?;
        let context = thread.thread.codex.session
            .new_default_turn_with_sub_id("failed-interruption".into()).await;
        thread.thread.codex.session
            .start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
        let observer: thread_service_api::RuntimeRestartInterruptionObserver =
            Arc::new(|_| Box::pin(async { panic!("failed ack must not publish interruption") }));
        let report = manager.shutdown_for_runtime_restart_with_observer(
            thread_service_api::RuntimeRestartPrepareRequest {},
            Some(observer),
        ).await;
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Blocked);
        manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
    }
    Ok(())
}

#[tokio::test]
async fn runtime_restart_projection_failure_does_not_replace_canonical_authority() -> anyhow::Result<()> {
    let config = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        thread_store_from_config(&config, state_db.clone()), state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let thread = manager.start_thread(config).await?;
    let context = thread.thread.codex.session.new_default_turn_with_sub_id("projection-failure".into()).await;
    thread.thread.codex.session.start_task(context, Vec::new(), RuntimeRestartBlockingTask).await;
    manager.state.restart_prepare_gate.fail_status_persistence_once.store(true, Ordering::Release);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observer: thread_service_api::RuntimeRestartInterruptionObserver = {
        let calls = calls.clone();
        Arc::new(move |_| {
            let calls = calls.clone();
            Box::pin(async move {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err("publication failed once".to_string())
                } else {
                    Ok(())
                }
            })
        })
    };
    let blocked = manager.shutdown_for_runtime_restart_with_observer(
        thread_service_api::RuntimeRestartPrepareRequest {}, Some(observer.clone())).await;
    assert_eq!(blocked.status, thread_service_api::RuntimeRestartPrepareStatus::Blocked);
    assert!(blocked.reason.unwrap().contains("publication failed once"));
    for _ in 0..2 {
        let report = manager.shutdown_for_runtime_restart_with_observer(
            thread_service_api::RuntimeRestartPrepareRequest {}, Some(observer.clone())).await;
        assert_eq!(report.status, thread_service_api::RuntimeRestartPrepareStatus::Prepared);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2,
        "retry publishes before optional projection failure; settled prepare is idempotent");
    assert_eq!(manager.captured_ops().iter().filter(|(_, op)| matches!(op, Op::RuntimeRestartPrepare { .. })).count(), 1);
    let history = RolloutRecorder::get_rollout_history(&thread.thread.rollout_path().unwrap()).await?;
    let mut aborts = 0;
    history.scan_rollout_items(|item| {
        if matches!(item, RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event))
            if event.turn_id.as_deref() == Some("projection-failure")
            && event.reason == TurnAbortReason::RuntimeRestartInterrupted) { aborts += 1; }
        false
    });
    assert_eq!(aborts, 1);
    assert_eq!(manager.list_thread_ids().await, vec![thread.thread_id]);
    manager.shutdown_all_threads_bounded(Duration::from_secs(10)).await;
    Ok(())
}

#[tokio::test]
async fn runtime_restart_preserves_idle_active_goal_and_usage() -> anyhow::Result<()> {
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth_manager,
        thread_store_from_config(&config, state_db.clone()),
        state_db.clone(),
        TEST_INSTALLATION_ID.to_string(),
    );

    let source = manager
        .resume_thread_with_history(
            config,
            InitialHistory::Forked(vec![RolloutItem::ResponseItem(user_msg("keep working"))]),
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await
        .expect("create source thread");
    source.thread.flush_rollout().await?;
    let state_db = source
        .thread
        .state_db()
        .expect("source thread should have a state db");
    let objective = "Keep working across a Runtime Capsule restart";
    let goal = state_db
        .replace_thread_goal(
            source.thread_id,
            objective,
            state_api::ThreadGoalStatus::Active,
            /*token_budget*/ Some(100_000),
        )
        .await?;
    let goal = match state_db
        .account_thread_goal_usage(
            source.thread_id,
            /*time_delta_seconds*/ 101,
            /*token_delta*/ 32_605,
            state_api::ThreadGoalAccountingMode::ActiveOnly,
            Some(goal.goal_id.as_str()),
        )
        .await?
    {
        state_api::ThreadGoalAccountingOutcome::Updated(goal) => goal,
        state_api::ThreadGoalAccountingOutcome::Unchanged(_) => {
            anyhow::bail!("active goal usage should update")
        }
    };

    let report = manager
        .shutdown_for_runtime_restart(thread_service_api::RuntimeRestartPrepareRequest {})
        .await;
    assert_eq!(
        thread_service_api::RuntimeRestartPrepareStatus::Prepared,
        report.status
    );

    let after_restart = state_db
        .get_thread_goal(source.thread_id)
        .await?
        .expect("goal should survive restart preparation");
    assert_eq!(goal.goal_id, after_restart.goal_id);
    assert_eq!(objective, after_restart.objective);
    assert_eq!(state_api::ThreadGoalStatus::Active, after_restart.status);
    assert_eq!(32_605, after_restart.tokens_used);
    assert_eq!(101, after_restart.time_used_seconds);

    Ok(())
}

#[tokio::test]
async fn normal_shutdown_pauses_idle_active_goal() -> anyhow::Result<()> {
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
            "Pause on ordinary shutdown",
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
    assert_eq!(
        state_api::ThreadGoalStatus::Paused,
        state_db
            .get_thread_goal(source.thread_id)
            .await?
            .expect("goal after ordinary shutdown")
            .status,
    );

    Ok(())
}

/// Isolated measurement of the external live thread display snapshot.
///
/// Run with `cargo test -p thread-service --release --lib
/// external_live_display_snapshot_measurement -- --ignored --nocapture`.
///
/// `EXTERNAL_DISPLAY_SIZES` points at a rollout `.jsonl`; each generated item
/// then carries a payload as large as the corresponding rollout line, so the
/// measurement tracks real archive weight instead of tiny fixture strings.
/// Line lengths include the JSON envelope, so payloads are slightly oversized.
///
/// Memory note: with the built-in default size table the payload is ~3.3GiB,
/// and the pre-fix baseline transiently holds roughly twice that. Prefer
/// `EXTERNAL_DISPLAY_SIZES` (real archive line widths, ~580MiB for 5000 items)
/// on machines with limited memory.
#[tokio::test]
#[ignore = "isolated external live display snapshot measurement"]
#[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
async fn external_live_display_snapshot_measurement() -> anyhow::Result<()> {
    use thread_service_api::LiveThreadHistoryRuntime;

    let item_count: usize = std::env::var("EXTERNAL_DISPLAY_ITEMS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(5_000);
    let rounds: usize = std::env::var("EXTERNAL_DISPLAY_ROUNDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(7);
    assert!(rounds > 0, "EXTERNAL_DISPLAY_ROUNDS must be positive");
    let (sizes, sizes_source): (Vec<usize>, String) =
        match std::env::var("EXTERNAL_DISPLAY_SIZES") {
            Ok(path) => (
                std::fs::read(&path)?
                    .split(|byte| *byte == b'\n')
                    .filter(|line| !line.is_empty())
                    .map(<[u8]>::len)
                    .collect(),
                path,
            ),
            Err(_) => (
                vec![785, 869, 4_434, 1_049_481, 2_439_329],
                "default".to_string(),
            ),
    };
    assert!(!sizes.is_empty(), "size table must not be empty");
    let total_bytes: usize = (0..item_count).map(|index| sizes[index % sizes.len()]).sum();
    let items: Vec<RolloutItem> = (0..item_count)
        .map(|index| {
            let bytes = sizes[index % sizes.len()];
            RolloutItem::ResponseItem(assistant_msg(&"x".repeat(bytes)))
        })
        .collect();

    let temp_dir = tempdir()?;
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    std::fs::create_dir_all(&config.codex_home)?;
    let auth = AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
    let state_db = init_state_db(&config).await;
    let manager = test_thread_service_manager(
        &config,
        auth,
        thread_store_from_config(&config, state_db.clone()),
        state_db,
        TEST_INSTALLATION_ID.to_string(),
    );
    let thread_id = ThreadId::new();
    manager
        .state
        .register_external_live_thread_snapshot_with_features(
            thread_id,
            live_thread_snapshot_for_config(&config, thread_id),
            Vec::new(),
            None,
            codex_features::Features::with_defaults(),
            AgentStatus::Running,
            items,
        )
        .await;

    let mut samples = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let started = std::time::Instant::now();
        let snapshot = manager.live_thread_display_snapshot(thread_id).await?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(snapshot.items.len(), item_count);
        drop(snapshot);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "external_display_snapshot items={item_count} payload_mib={:.1} rounds={rounds} sizes={sizes_source} p50_ms={:.3} min_ms={:.3} max_ms={:.3}",
        total_bytes as f64 / (1024.0 * 1024.0),
        samples[samples.len() / 2],
        samples[0],
        samples[samples.len() - 1],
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
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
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
        AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy")),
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
        AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy")),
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

/// Mirrors `state::extract::enum_to_string`: a bare token for unit variants
/// (`vscode`, `exec`), a JSON object for data variants.
fn stored_source_string(source: &SessionSource) -> String {
    match serde_json::to_value(source) {
        Ok(serde_json::Value::String(token)) => token,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

fn metadata_for_external_classification(
    thread_id: ThreadId,
    source: SessionSource,
    thread_source: Option<ThreadSource>,
    model_provider: &str,
    agent_role: Option<&str>,
    agent_nickname: Option<&str>,
) -> state_api::ThreadMetadata {
    let now = chrono::Utc::now();
    state_api::ThreadMetadata {
        id: thread_id,
        rollout_path: std::path::PathBuf::from("/does/not/exist/rollout.jsonl"),
        created_at: now,
        updated_at: now,
        source: stored_source_string(&source),
        thread_source,
        root_thread_mode: None,
        agent_nickname: agent_nickname.map(str::to_string),
        agent_role: agent_role.map(str::to_string),
        agent_path: None,
        model_provider: model_provider.to_string(),
        model: None,
        reasoning_effort: None,
        run_config: None,
        cwd: std::path::PathBuf::from("/tmp"),
        cli_version: String::new(),
        title: String::new(),
        title_initialized: false,
        preview: None,
        sandbox_policy: String::new(),
        approval_mode: String::new(),
        tokens_used: 0,
        first_user_message: None,
        archived_at: None,
        git_sha: None,
        git_branch: None,
        git_origin_url: None,
        subscriptions: None,
        thread_status: None,
    }
}

/// The metadata fast path must agree with `is_persisted_external_thread` on the
/// same identity fields for every shape that matters in production.
#[test]
fn metadata_external_classification_matches_stored_thread_rule() {
    let subagent_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: ThreadId::new(),
        depth: 1,
        agent_path: None,
        agent_nickname: None,
        agent_role: None,
    });
    let cases = [
        // name, source, thread_source, provider, role, nickname, expected
        ("native root", SessionSource::VSCode, Some(ThreadSource::User), "traex", Some("psm-dispatch"), None, false),
        ("native subagent", subagent_source.clone(), Some(ThreadSource::Subagent), "traex", Some("psm-dispatch"), None, false),
        ("external root", SessionSource::VSCode, Some(ThreadSource::User), "claude_cli", None, None, true),
        ("external subagent", subagent_source.clone(), Some(ThreadSource::Subagent), "traex", Some("codex_cli"), None, true),
        // A blank/unknown thread_source must not read as User.
        ("native root, no thread_source", SessionSource::VSCode, None, "traex", None, None, false),
        ("external provider but thread_source None", SessionSource::VSCode, None, "claude_cli", None, None, false),
        // Only nickname (no role) still classifies an external subagent.
        ("external subagent via nickname only", subagent_source, Some(ThreadSource::Subagent), "traex", None, Some("opencode"), true),
        // Root that is an internal agent is not a root thread.
        ("external provider on internal source", SessionSource::Internal(InternalSessionSource::MemoryConsolidation), Some(ThreadSource::User), "claude_cli", None, None, false),
        // `exec` source is a bare token in SQLite; it must parse, not degrade.
        ("external root on exec source", SessionSource::Exec, Some(ThreadSource::User), "opencode", None, None, true),
    ];

    for (name, source, thread_source, provider, role, nickname, expected) in cases {
        let metadata = metadata_for_external_classification(
            ThreadId::new(),
            source.clone(),
            thread_source,
            provider,
            role,
            nickname,
        );
        let fast = metadata_external_thread(metadata.id, &metadata)
            .unwrap_or_else(|| panic!("{name}: fast path must classify"));
        assert_eq!(fast, expected, "{name}: fast path");

        let stored = StoredThread {
            thread_id: metadata.id,
            rollout_path: Some(metadata.rollout_path.clone()),
            forked_from_id: None,
            preview: String::new(),
            name: None,
            model_provider: provider.to_string(),
            model: None,
            reasoning_effort: None,
            created_at: metadata.created_at,
            updated_at: metadata.updated_at,
            archived_at: None,
            cwd: std::path::PathBuf::from("/tmp"),
            cli_version: String::new(),
            source,
            thread_source,
            root_thread_mode: None,
            agent_nickname: nickname.map(str::to_string),
            agent_role: role.map(str::to_string),
            agent_path: None,
            git_info: None,
            approval_mode: protocol::protocol::AskForApproval::OnRequest,
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            token_usage: None,
            first_user_message: None,
            thread_status: None,
            skills: Vec::new(),
            history: None,
        };
        assert_eq!(
            fast,
            thread_store_api::is_persisted_external_thread(&stored),
            "{name}: fast path must equal is_persisted_external_thread"
        );
    }
}

#[test]
fn metadata_external_classification_rejects_a_row_for_another_thread() {
    let metadata = metadata_for_external_classification(
        ThreadId::new(),
        SessionSource::VSCode,
        Some(ThreadSource::User),
        "claude_cli",
        None,
        None,
    );
    assert_eq!(
        metadata_external_thread(ThreadId::new(), &metadata),
        None,
        "a row whose id differs from the requested thread must fall back"
    );
}

/// The fast path classifies from the SQLite identity row, not from a rollout
/// head that may contradict it.
///
/// Real installs have compacted segments whose head carries a foreign (parent)
/// `session_meta`. The old `read_thread(include_history: false)` path reads that
/// head for `source` / `thread_source` whenever the head may contain a preview,
/// so a contradicting head could flip the verdict. This test builds exactly that
/// split: a real native thread whose rollout head says native, with SQLite
/// rewritten to say external. The SQLite answer must win.
///
/// This is load-bearing: if the fast path is disabled, the head read returns
/// native and the assertion fails.
#[tokio::test]
async fn external_classification_uses_sqlite_identity_not_a_contradicting_rollout_head() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config.experimental_thread_store = crate::config::ThreadStoreConfig::Local;
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    let state_db = init_state_db(&config).await.expect("state db");
    let thread_store = thread_store_from_config(&config, Some(state_db.clone()));
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        thread_store.clone(),
        Some(state_db.clone()),
        TEST_INSTALLATION_ID.to_string(),
    );

    // A real native thread (vscode / user) with a materialized rollout whose head
    // carries a user message, so `head_window_may_contain_preview` returns true
    // and the old path would read the head instead of the SQLite projection.
    let started = manager
        .start_thread_with_options(StartThreadOptions {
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
        })
        .await
        .expect("start native thread");
    let thread_id = started.thread_id;
    started.thread.ensure_rollout_materialized().await;
    started
        .thread
        .flush_rollout()
        .await
        .expect("flush rollout");
    let rollout_path = started
        .thread
        .rollout_path()
        .expect("materialized rollout path");
    // Write a real `user_message` event so the rollout head carries the
    // `user_message` discriminator. Without it `head_window_may_contain_preview`
    // returns false and the old path would take the same pure-SQLite branch,
    // making this test unable to tell the two paths apart. A
    // `ResponseItem::Message` would not work: it serializes as `response_item`.
    started
        .thread
        .codex
        .session
        .persist_rollout_items_without_display(&[RolloutItem::EventMsg(
            EventMsg::UserMessage(UserMessageEvent {
                message: "native preview".to_string(),
                images: None,
                text_elements: Vec::new(),
                local_images: Vec::new(),
                skills: Vec::new(),
            }),
        )])
        .await;
    started
        .thread
        .flush_rollout()
        .await
        .expect("flush rollout after user message");
    // Pin the premise: the old path would read the head, not the SQLite row.
    assert_eq!(
        rollout::head_window_may_contain_preview(&rollout_path)
            .await
            .expect("probe rollout head"),
        true,
        "fixture must make the old path read the rollout head"
    );

    // Rewrite only the SQLite provider column: source / thread_source stay
    // native (vscode / user), but the provider now says external. A head read
    // would see native; only SQLite says external.
    let pool = sqlx::SqlitePool::connect(
        format!(
            "sqlite://{}",
            state::state_db_path(config.sqlite_home.as_path()).display()
        )
        .as_str(),
    )
    .await
    .expect("open state db directly");
    sqlx::query("UPDATE threads SET model_provider = ? WHERE id = ?")
        .bind("claude_cli")
        .bind(thread_id.to_string())
        .execute(&pool)
        .await
        .expect("rewrite provider");
    pool.close().await;
    let stored = state_db
        .get_thread(thread_id)
        .await
        .expect("read metadata")
        .expect("metadata row");
    assert_eq!(stored.model_provider, "claude_cli");
    assert_eq!(
        stored.thread_source,
        Some(ThreadSource::User),
        "the row must still look like a native root apart from the provider"
    );

    let (is_external, probed_path) = manager
        .state
        .thread_external_and_rollout_path(thread_id)
        .await
        .expect("classification must succeed");
    assert!(
        is_external,
        "SQLite says external; the rollout head (native) must not override it"
    );
    assert_eq!(
        probed_path,
        Some(rollout_path.to_path_buf()),
        "the raw SQLite rollout path must be returned unchanged"
    );
}

/// A SQLite row whose `thread_source` is not a known variant makes the typed
/// `get_thread` projection fail. The fast path must then fall back to the full
/// read instead of returning a wrong classification.
#[tokio::test]
async fn unknown_thread_source_falls_back_to_the_full_read() {
    let temp_dir = tempdir().expect("tempdir");
    let mut config = test_config().await;
    config.codex_home = temp_dir.path().join("codex-home").abs();
    config.cwd = config.codex_home.abs();
    config.experimental_thread_store = crate::config::ThreadStoreConfig::Local;
    std::fs::create_dir_all(&config.codex_home).expect("create codex home");
    let state_db = init_state_db(&config).await.expect("state db");
    let thread_store = thread_store_from_config(&config, Some(state_db.clone()));
    let manager = test_thread_service_manager(
        &config,
        AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        thread_store.clone(),
        Some(state_db.clone()),
        TEST_INSTALLATION_ID.to_string(),
    );

    // A real native thread with a materialized rollout, so the fallback full
    // read has a rollout to read. Then poison only the SQLite `thread_source`.
    let started = manager
        .start_thread(config.clone())
        .await
        .expect("start native thread");
    let thread_id = started.thread_id;
    started.thread.ensure_rollout_materialized().await;
    started
        .thread
        .flush_rollout()
        .await
        .expect("flush rollout");
    let state_db_path = state::state_db_path(config.sqlite_home.as_path());
    let pool = sqlx::SqlitePool::connect(
        format!("sqlite://{}", state_db_path.display()).as_str(),
    )
    .await
    .expect("open state db directly");
    sqlx::query("UPDATE threads SET thread_source = ? WHERE id = ?")
        .bind("agent_created_thread")
        .bind(thread_id.to_string())
        .execute(&pool)
        .await
        .expect("poison thread_source");
    pool.close().await;
    assert!(
        state_db.get_thread(thread_id).await.is_err(),
        "an unknown thread_source must make the typed projection fail"
    );

    let (is_external, rollout_path) = manager
        .state
        .thread_external_and_rollout_path(thread_id)
        .await
        .expect("probe must fall back, not give up");
    assert!(!is_external, "native fallback must classify as native");
    assert!(
        rollout_path.is_some(),
        "the fallback must still return the thread's rollout path"
    );
}

/// With the provider-phase gate off, the outer spawn-thread laps must read no
/// clock and leave every bucket unset; the sink is written only when enabled.
#[test]
fn restore_spawn_thread_laps_inert_when_disabled() {
    let mut laps = RestoreSpawnThreadLaps::start(/*enabled*/ false);
    laps.mark_permit();
    laps.mark_live();
    laps.mark_env();
    laps.mark_codex_spawn();
    laps.mark_finalize();
    laps.mark_lifecycle();
    let mut timings = thread_service_api::RestoreTimings::default();
    laps.write_into(&mut timings, None);
    assert_eq!(timings.spawn_thread_permit, None);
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
    laps.mark_permit();
    laps.mark_live();
    laps.mark_env();
    laps.mark_codex_spawn();
    laps.mark_finalize();
    laps.mark_lifecycle();
    let spawn_id = protocol::ThreadId::new();
    let mut timings = thread_service_api::RestoreTimings::default();
    laps.write_into(&mut timings, Some(spawn_id));
    assert!(timings.spawn_thread_permit.is_some());
    assert!(timings.spawn_thread_live.is_some());
    assert!(timings.spawn_thread_env.is_some());
    assert!(timings.spawn_thread_codex_spawn.is_some());
    assert!(timings.spawn_thread_finalize.is_some());
    assert!(timings.spawn_thread_lifecycle.is_some());
    assert_eq!(timings.spawn_id, Some(spawn_id));
}
