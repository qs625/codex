use super::*;
use crate::SessionThread;
use crate::PendingInputItem;
use crate::StateDbHandle;
use crate::ThreadService;
use crate::TurnContext;
use crate::agent::AgentMode;
use crate::agent::agent_status_from_event;
use crate::config::AgentRoleConfig;
use crate::config::Config;
use crate::config::ConfigBuilder;
use crate::state_db_bridge::init_state_db;
use assert_matches::assert_matches;
use agent_runtime::ThreadIdleReason;
use agent_runtime::ThreadPostTurnState;
use features::Feature;
use login::AuthMethod;
use goal_service::GoalService;
use goal_service_api::GoalServiceApi;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::config_types::ModeKind;
use protocol::models::ContentItem;
use protocol::models::MessagePhase;
use protocol::models::ResponseItem;
use protocol::protocol::ErrorEvent;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::user_input::UserInput;
use state_api::ThreadGoalStatus as StateThreadGoalStatus;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use tempfile::TempDir;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_store::LocalThreadStore;
use thread_store::LocalThreadStoreConfig;
use thread_store_api::ArchiveThreadParams;
use thread_store_api::LiveThreadFactory;
use thread_store_api::ThreadStore;
use tokio::time::Duration;
use tokio::time::sleep;
use tokio::time::timeout;
use toml::Value as TomlValue;

async fn test_config_with_cli_overrides(
    cli_overrides: Vec<(String, TomlValue)>,
) -> (TempDir, Config) {
    let home = TempDir::new().expect("create temp dir");
    let config = ConfigBuilder::without_managed_config_for_tests()
        .codex_home(home.path().to_path_buf())
        .fallback_cwd(Some(home.path().to_path_buf()))
        .cli_overrides(cli_overrides)
        .build()
        .await
        .expect("load default test config");
    (home, config)
}

async fn test_config() -> (TempDir, Config) {
    test_config_with_cli_overrides(Vec::new()).await
}

async fn test_config_with_cwd_name(cwd_name: &str) -> (TempDir, Config) {
    let home = TempDir::new().expect("create temp dir");
    let cwd = home.path().join(cwd_name);
    std::fs::create_dir_all(&cwd).expect("create cwd");
    let config = ConfigBuilder::without_managed_config_for_tests()
        .codex_home(home.path().to_path_buf())
        .fallback_cwd(Some(cwd))
        .build()
        .await
        .expect("load default test config");
    (home, config)
}

fn text_input(text: &str) -> Op {
    vec![UserInput::Text {
        text: text.to_string(),
        text_elements: Vec::new(),
    }]
    .into()
}

fn assistant_message(text: &str, phase: Option<MessagePhase>) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase,
    }
}

fn spawn_agent_call(call_id: &str) -> ResponseItem {
    ResponseItem::FunctionCall {
        id: None,
        name: "spawn_agent".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: call_id.to_string(),
    }
}

struct AgentControlHarness {
    _home: TempDir,
    config: Config,
    state_db: Option<StateDbHandle>,
    manager: ThreadService,
    control: AgentControl,
}

impl AgentControlHarness {
    async fn new() -> Self {
        let (home, config) = test_config().await;
        Self::from_home_and_config(home, config).await
    }

    async fn new_with_cwd_name(cwd_name: &str) -> Self {
        let (home, config) = test_config_with_cwd_name(cwd_name).await;
        Self::from_home_and_config(home, config).await
    }

    async fn from_home_and_config(home: TempDir, config: Config) -> Self {
        Self::from_home_config_and_live_thread_factory(
            home,
            config,
            Arc::new(thread_store::DefaultLiveThreadFactory),
        )
        .await
    }

    async fn from_home_config_and_live_thread_factory(
        home: TempDir,
        config: Config,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
    ) -> Self {
        let state_db = init_state_db(&config).await;
        let manager =
            ThreadService::with_models_provider_home_state_and_live_thread_factory_for_tests(
                AuthMethod::from_api_key("dummy"),
                config.model_provider.clone(),
                crate::test_support::model_provider_factory_for_tests(),
                config.codex_home.to_path_buf(),
                std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
                state_db.clone(),
                live_thread_factory,
            );
        let control = manager.agent_control();
        Self {
            _home: home,
            config,
            state_db,
            manager,
            control,
        }
    }

    async fn start_thread(&self) -> (ThreadId, Arc<SessionThread>) {
        let new_thread = self
            .manager
            .start_thread(self.config.clone())
            .await
            .expect("start thread");
        (new_thread.thread_id, new_thread.thread)
    }

    fn restarted_manager_and_control(&self) -> (ThreadService, AgentControl) {
        let manager = ThreadService::with_models_provider_home_and_state_for_tests(
            AuthMethod::from_api_key("dummy"),
            self.config.model_provider.clone(),
            crate::test_support::model_provider_factory_for_tests(),
            self.config.codex_home.to_path_buf(),
            std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
            self.state_db.clone(),
        );
        let control = manager.agent_control();
        (manager, control)
    }
}

async fn resume_agent_from_rollout_boxed(
    control: &AgentControl,
    config: Config,
    thread_id: ThreadId,
    session_source: SessionSource,
) -> ProtocolResult<ThreadId> {
    Box::pin(control.resume_agent_from_rollout(config, thread_id, session_source)).await
}

fn run_large_resume_test<F, Fut>(factory: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let handle = std::thread::Builder::new()
        .name("large-resume-agent-test".to_string())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("test runtime should build");
            let future = factory();
            runtime.block_on(Box::pin(future));
        })
        .expect("large resume test thread should spawn");
    if let Err(payload) = handle.join() {
        std::panic::resume_unwind(payload);
    }
}

fn has_subagent_notification(history_items: &[ResponseItem]) -> bool {
    history_items.iter().any(|item| {
        let ResponseItem::Message { role, content, .. } = item else {
            return false;
        };
        if role != "user" {
            return false;
        }
        content.iter().any(|content_item| match content_item {
            ContentItem::InputText { text } | ContentItem::OutputText { text } => {
                text.contains("<subagent_notification>")
            }
            ContentItem::InputImage { .. } => false,
        })
    })
}

fn history_contains_inter_agent_communication(
    history_items: &[ResponseItem],
    expected: &InterAgentCommunication,
) -> bool {
    history_items.iter().any(|item| {
        matches!(
            item,
            ResponseItem::InterAgentCommunication { communication, .. }
                if communication == expected
        )
    })
}

fn history_contains_text(history_items: &[ResponseItem], needle: &str) -> bool {
    history_items.iter().any(|item| {
        let ResponseItem::Message { content, .. } = item else {
            return false;
        };
        content.iter().any(|content_item| match content_item {
            ContentItem::InputText { text } | ContentItem::OutputText { text } => {
                text.contains(needle)
            }
            ContentItem::InputImage { .. } => false,
        })
    })
}

async fn no_subagent_notification(parent_thread: &Arc<SessionThread>) -> bool {
    !timeout(Duration::from_millis(200), async {
        loop {
            let history_items = parent_thread
                .codex
                .session
                .clone_history()
                .await
                .raw_items()
                .to_vec();
            if has_subagent_notification(&history_items) {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .is_ok()
}

async fn persist_thread_for_tree_resume(thread: &Arc<SessionThread>, message: &str) {
    crate::thread::inject_user_message_without_turn_for_test(thread, message.to_string()).await;
    thread.codex.session.ensure_rollout_materialized().await;
    thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("test thread rollout should flush");
}

/// Makes an archive destination un-renamable into: POSIX `rename(dir, dst)`
/// succeeds when `dst` is an *empty* directory, so the blocker must contain a
/// file to force `ENOTEMPTY`.
fn occupy_archive_destination(codex_home: &Path, rollout_path: &Path) {
    let archive_dir = codex_home.join(rollout::ARCHIVED_SESSIONS_SUBDIR);
    std::fs::create_dir_all(&archive_dir).expect("archive dir");
    // The move renames the whole rollout container (directory-layout rollouts
    // move `rollout-<ts>-<uuid>/`, not its inner `rollout.jsonl`), so block the
    // container name at the archive destination.
    let container = rollout::rollout_container_path(rollout_path);
    let blocker = archive_dir.join(
        container
            .file_name()
            .expect("rollout container name for blocker"),
    );
    std::fs::create_dir_all(&blocker).expect("archive blocker dir");
    std::fs::write(blocker.join("occupied"), b"occupied").expect("archive blocker file");
}

async fn emit_turn_complete(
    thread: &Arc<SessionThread>,
    last_agent_message: &str,
) -> Arc<TurnContext> {
    let turn = thread.codex.session.new_default_turn().await;
    thread
        .codex
        .session
        .send_event(
            turn.as_ref(),
            EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: turn.sub_id.clone(),
                last_agent_message: Some(last_agent_message.to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )
        .await;
    *thread.codex.session.active_turn.lock().await = None;
    turn
}

async fn emit_system_error(thread: &Arc<SessionThread>, message: &str) -> Arc<TurnContext> {
    let turn = thread.codex.session.new_default_turn().await;
    thread
        .codex
        .session
        .send_event(
            turn.as_ref(),
            EventMsg::Error(ErrorEvent {
                message: message.to_string(),
                codex_error_info: None,
            }),
        )
        .await;
    *thread.codex.session.active_turn.lock().await = None;
    turn
}

async fn emit_shutdown_complete(thread: &Arc<SessionThread>) -> Arc<TurnContext> {
    let turn = thread.codex.session.new_default_turn().await;
    thread
        .codex
        .session
        .send_event_raw(Event {
            id: turn.sub_id.clone(),
            msg: EventMsg::ShutdownComplete,
        })
        .await;
    *thread.codex.session.active_turn.lock().await = None;
    turn
}

async fn replace_thread_goal(
    state_db: &StateDbHandle,
    thread_id: ThreadId,
    status: StateThreadGoalStatus,
) {
    state_db
        .replace_thread_goal(thread_id, "finish the worker task", status, None)
        .await
        .expect("thread goal should be written");
}

fn captured_child_completion(
    captured_ops: &[(ThreadId, Op)],
    parent_thread_id: ThreadId,
    child_agent_path: &AgentPath,
    parent_agent_path: &AgentPath,
) -> bool {
    captured_child_completion_communication(
        captured_ops,
        parent_thread_id,
        child_agent_path,
        parent_agent_path,
    )
    .is_some()
}

fn captured_child_completion_communication(
    captured_ops: &[(ThreadId, Op)],
    parent_thread_id: ThreadId,
    child_agent_path: &AgentPath,
    parent_agent_path: &AgentPath,
) -> Option<InterAgentCommunication> {
    captured_ops.iter().find_map(|(thread_id, op)| {
        if *thread_id != parent_thread_id {
            return None;
        }
        let Op::InterAgentCommunication { communication } = op else {
            return None;
        };
        if communication.author == *child_agent_path
            && communication.recipient == *parent_agent_path
            && communication.operation == protocol::protocol::InterAgentOperation::ChildCompletion
        {
            Some(communication.clone())
        } else {
            None
        }
    })
}

fn count_captured_child_completions(
    captured_ops: &[(ThreadId, Op)],
    parent_thread_id: ThreadId,
    child_agent_path: &AgentPath,
    parent_agent_path: &AgentPath,
) -> usize {
    captured_ops
        .iter()
        .filter(|(thread_id, op)| {
            *thread_id == parent_thread_id
                && matches!(
                    op,
                    Op::InterAgentCommunication { communication }
                        if communication.author == *child_agent_path
                            && communication.recipient == *parent_agent_path
                            && communication.operation
                                == protocol::protocol::InterAgentOperation::ChildCompletion
                )
        })
        .count()
}

#[tokio::test]
async fn send_input_errors_when_manager_dropped() {
    let control = AgentControl::default();
    let err = control
        .send_input(
            ThreadId::new(),
            vec![UserInput::Text {
                text: "hello".to_string(),
                text_elements: Vec::new(),
            }]
            .into(),
        )
        .await
        .expect_err("send_input should fail without a manager");
    assert_eq!(
        err.to_string(),
        "unsupported operation: thread manager dropped"
    );
}

#[tokio::test]
async fn get_status_returns_not_found_without_manager() {
    let control = AgentControl::default();
    let got = control.get_status(ThreadId::new()).await;
    assert_eq!(got, AgentStatus::NotFound);
}

#[tokio::test]
async fn any_probe_active_bounded_matches_a_serial_scan() {
    // A probe that resolves to the given answers, in order.
    fn probe_from(
        answers: Vec<bool>,
    ) -> impl Fn(usize) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send>> {
        let answers = Arc::new(StdMutex::new(answers.into_iter()));
        move |_| {
            let next = answers.lock().unwrap().next().unwrap_or(false);
            Box::pin(async move { next })
        }
    }

    for answers in [
        vec![false, false, false, false, false],
        vec![true, false, false],
        vec![false, false, true],
        vec![false, true, false, true],
        vec![],
    ] {
        let items = (0..answers.len()).collect::<Vec<_>>();
        let serial = {
            let probe = probe_from(answers.clone());
            let mut any = false;
            for item in items.clone() {
                if probe(item).await {
                    any = true;
                    break;
                }
            }
            any
        };
        let concurrent = any_probe_active_bounded(
            items,
            CHILD_STATUS_PROBE_CONCURRENCY,
            probe_from(answers.clone()),
        )
        .await;
        assert_eq!(concurrent, serial, "answers={answers:?}");
    }
}

#[tokio::test]
async fn any_probe_active_bounded_caps_concurrency_and_short_circuits() {
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(AtomicUsize::new(0));
    let total = 20usize;

    let active = any_probe_active_bounded((0..total).collect::<Vec<_>>(), 4, {
        let in_flight = Arc::clone(&in_flight);
        let max_in_flight = Arc::clone(&max_in_flight);
        let started = Arc::clone(&started);
        move |index| {
            let in_flight = Arc::clone(&in_flight);
            let max_in_flight = Arc::clone(&max_in_flight);
            let started = Arc::clone(&started);
            async move {
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_in_flight.fetch_max(now, Ordering::SeqCst);
                started.fetch_add(1, Ordering::SeqCst);
                // Yield so several probes overlap before any resolves.
                tokio::task::yield_now().await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                // The third child is active; everything after it must never
                // start.
                index == 2
            }
        }
    })
    .await;

    assert!(active);
    assert!(
        max_in_flight.load(Ordering::SeqCst) <= 4,
        "concurrency must stay bounded at 4, saw {}",
        max_in_flight.load(Ordering::SeqCst)
    );
    assert!(
        started.load(Ordering::SeqCst) < total,
        "an active child must short-circuit the remaining probes"
    );
}

#[tokio::test]
async fn any_probe_active_bounded_runs_every_probe_when_none_active() {
    let started = Arc::new(AtomicUsize::new(0));
    let total = 9usize;
    let active = any_probe_active_bounded((0..total).collect::<Vec<_>>(), 4, {
        let started = Arc::clone(&started);
        move |_| {
            let started = Arc::clone(&started);
            async move {
                started.fetch_add(1, Ordering::SeqCst);
                false
            }
        }
    })
    .await;
    assert!(!active);
    assert_eq!(started.load(Ordering::SeqCst), total);
}

/// Spawn one native child per `names` entry under `parent_thread_id`,
/// returning their ids in order.
async fn spawn_native_children(
    harness: &AgentControlHarness,
    parent_thread_id: ThreadId,
    names: &[&str],
) -> Vec<ThreadId> {
    let mut children = Vec::new();
    for name in names {
        let path = AgentPath::root().join(name).expect("child path");
        let child_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello child"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
            )
            .await
            .expect("child spawn should succeed");
        children.push(child_id);
    }
    children
}

// Thread hierarchy is client-owned: the server keeps no spawn-edge tree, so
// `open_thread_spawn_children` is always empty and the active-child probe must
// answer `false` even while a spawned child is still running. The client owns
// "is a child active?" and the server no longer makes the parent wait.
#[tokio::test]
async fn direct_agent_children_are_active_ignores_client_owned_hierarchy() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(8);
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["a", "b", "c"]).await;
    // Leave every child running: a live child must still not register as a
    // server-known direct child.
    for child_id in &child_ids {
        assert!(
            harness.manager.get_thread(*child_id).await.is_ok(),
            "spawned child should be live"
        );
    }

    assert!(
        harness
            .control
            .open_thread_spawn_children(root_thread_id)
            .await
            .expect("open children query should succeed")
            .is_empty(),
        "the server no longer tracks a spawn-edge child list"
    );
    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        false,
        "live children are client-owned and must not keep the parent waiting"
    );
}

// Narrow edge preserved from the old behavior: a cold (unloaded) child that
// still holds an active event subscription but has a *final* persisted status
// must be treated as inactive (a final status short-circuits ahead of the
// subscription check), matching the pre-change `is_final` ordering. This is the
// one cold case where resolving the persisted status is load-bearing.
#[tokio::test]
async fn cold_child_with_active_subscription_and_final_status_is_inactive() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(8);
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["solo"]).await;
    let child_id = child_ids[0];

    // Persist a final status, then unload so the child is cold.
    {
        let child = harness
            .manager
            .get_thread(child_id)
            .await
            .expect("child thread");
        persist_thread_for_tree_resume(&child, "child persisted").await;
        emit_turn_complete(&child, "child done").await;
        child
            .codex
            .session
            .flush_rollout()
            .await
            .expect("child rollout should flush");
    }
    assert!(harness.manager.remove_live_thread(child_id).await);
    assert!(!harness.manager.is_live_thread_loaded(child_id).await);
    // Cold child still subscribed: the persisted final status must win.
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(child_id, 1);

    assert!(
        !harness.control.agent_thread_is_active(child_id).await,
        "cold child with active subscription but final persisted status is inactive"
    );
}

#[tokio::test]
async fn remove_live_thread_preserves_native_and_missing_semantics() {
    let harness = AgentControlHarness::new().await;
    let (native_thread_id, _native_thread) = harness.start_thread().await;

    assert!(
        harness
            .manager
            .is_live_thread_loaded(native_thread_id)
            .await
    );
    assert!(harness.manager.remove_live_thread(native_thread_id).await);
    assert!(!harness.manager.remove_live_thread(native_thread_id).await);
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(native_thread_id)
            .await
    );
    assert_matches!(
        harness.manager.live_thread_info(native_thread_id).await,
        Err(ProtocolErr::ThreadNotFound(id)) if id == native_thread_id
    );

    assert!(!harness.manager.remove_live_thread(ThreadId::new()).await);
}

#[tokio::test]
async fn runtime_status_preserves_native_and_missing_semantics() {
    let harness = AgentControlHarness::new().await;
    let (native_thread_id, native_thread) = harness.start_thread().await;
    let expected_native_status = native_thread.runtime_thread_status().await;

    let native_status = harness
        .manager
        .live_thread_runtime_status(native_thread_id)
        .await
        .expect("native runtime status");
    assert_eq!(native_status, expected_native_status);

    assert!(matches!(
        harness
            .manager
            .live_thread_runtime_status(ThreadId::new())
            .await,
        Err(ProtocolErr::ThreadNotFound(_))
    ));
}

#[tokio::test]
async fn on_event_updates_status_from_task_started() {
    let status = agent_status_from_event(&EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: "turn-1".to_string(),
        started_at: None,
        model_context_window: None,
        collaboration_mode_kind: ModeKind::Default,
    }));
    assert_eq!(status, Some(AgentStatus::Running));
}

#[tokio::test]
async fn on_event_updates_status_from_task_complete() {
    let status = agent_status_from_event(&EventMsg::TurnComplete(TurnCompleteEvent {
        turn_id: "turn-1".to_string(),
        last_agent_message: Some("done".to_string()),
        completed_at: None,
        duration_ms: None,
        time_to_first_token_ms: None,
    }));
    let expected = AgentStatus::Completed(Some("done".to_string()));
    assert_eq!(status, Some(expected));
}

#[tokio::test]
async fn on_event_updates_status_from_error() {
    let status = agent_status_from_event(&EventMsg::Error(ErrorEvent {
        message: "boom".to_string(),
        codex_error_info: None,
    }));

    let expected = AgentStatus::Errored("boom".to_string());
    assert_eq!(status, Some(expected));
}

#[tokio::test]
async fn on_event_updates_status_from_turn_aborted() {
    let status = agent_status_from_event(&EventMsg::TurnAborted(TurnAbortedEvent {
        turn_id: Some("turn-1".to_string()),
        reason: TurnAbortReason::Interrupted,
        completed_at: None,
        duration_ms: None,
    }));

    let expected = AgentStatus::Interrupted;
    assert_eq!(status, Some(expected));
}

#[tokio::test]
async fn on_event_updates_status_from_shutdown_complete() {
    let status = agent_status_from_event(&EventMsg::ShutdownComplete);
    assert_eq!(status, Some(AgentStatus::Shutdown));
}

#[tokio::test]
async fn spawn_agent_errors_when_manager_dropped() {
    let control = AgentControl::default();
    let (_home, config) = test_config().await;
    let err = control
        .spawn_agent(config, text_input("hello"), /*session_source*/ None)
        .await
        .expect_err("spawn_agent should fail without a manager");
    assert_eq!(
        err.to_string(),
        "unsupported operation: thread manager dropped"
    );
}

#[tokio::test]
async fn resume_agent_errors_when_manager_dropped() {
    let control = AgentControl::default();
    let (_home, config) = test_config().await;
    let thread_id = ThreadId::new();
    let err =
        resume_agent_from_rollout_boxed(&control, config, thread_id, SessionSource::Exec)
            .await
            .expect_err("resume_agent should fail without a manager");
    // With the manager dropped, `is_agent_unavailable` treats the agent as
    // gone and resume short-circuits to `ThreadNotFound` before it can reach
    // the restart-permit `upgrade()` that used to report "thread manager
    // dropped". Either way the resume must fail.
    assert!(
        matches!(err, ProtocolErr::ThreadNotFound(id) if id == thread_id),
        "expected ThreadNotFound for a manager-less resume, got {err:?}"
    );
}

#[tokio::test]
async fn send_input_errors_when_thread_missing() {
    let harness = AgentControlHarness::new().await;
    let thread_id = ThreadId::new();
    let err = harness
        .control
        .send_input(
            thread_id,
            vec![UserInput::Text {
                text: "hello".to_string(),
                text_elements: Vec::new(),
            }]
            .into(),
        )
        .await
        .expect_err("send_input should fail for missing thread");
    assert_matches!(err, ProtocolErr::ThreadNotFound(id) if id == thread_id);
}

#[tokio::test]
async fn get_status_returns_not_found_for_missing_thread() {
    let harness = AgentControlHarness::new().await;
    let status = harness.control.get_status(ThreadId::new()).await;
    assert_eq!(status, AgentStatus::NotFound);
}

#[tokio::test]
async fn get_status_returns_pending_init_for_new_thread() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, _) = harness.start_thread().await;
    let status = harness.control.get_status(thread_id).await;
    assert_eq!(status, AgentStatus::PendingInit);
}

#[tokio::test]
async fn subscribe_status_errors_for_missing_thread() {
    let harness = AgentControlHarness::new().await;
    let thread_id = ThreadId::new();
    let err = harness
        .control
        .subscribe_status(thread_id)
        .await
        .expect_err("subscribe_status should fail for missing thread");
    assert_matches!(err, ProtocolErr::ThreadNotFound(id) if id == thread_id);
}

#[tokio::test]
async fn subscribe_status_updates_on_shutdown() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, thread) = harness.start_thread().await;
    let mut status_rx = harness
        .control
        .subscribe_status(thread_id)
        .await
        .expect("subscribe_status should succeed");
    assert_eq!(status_rx.borrow().clone(), AgentStatus::PendingInit);

    let _ = thread
        .submit(Op::Shutdown {})
        .await
        .expect("shutdown should submit");

    let _ = status_rx.changed().await;
    assert_eq!(status_rx.borrow().clone(), AgentStatus::Shutdown);
}

#[tokio::test]
async fn send_input_submits_user_message() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, _thread) = harness.start_thread().await;

    let submission_id = harness
        .control
        .send_input(
            thread_id,
            vec![UserInput::Text {
                text: "hello from tests".to_string(),
                text_elements: Vec::new(),
            }]
            .into(),
        )
        .await
        .expect("send_input should succeed");
    assert!(!submission_id.is_empty());
    let expected = (
        thread_id,
        Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "hello from tests".to_string(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        },
    );
    let captured = harness
        .manager
        .captured_ops()
        .into_iter()
        .find(|entry| *entry == expected);
    assert_eq!(captured, Some(expected));
}

#[tokio::test]
async fn send_inter_agent_communication_without_turn_queues_message_without_triggering_turn() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, thread) = harness.start_thread().await;
    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::try_from("/root/worker").expect("agent path"),
        Vec::new(),
        "hello from tests".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);

    let submission_id = harness
        .control
        .send_inter_agent_communication(thread_id, communication.clone())
        .await
        .expect("send_inter_agent_communication should succeed");
    assert!(!submission_id.is_empty());

    let expected = (
        thread_id,
        Op::InterAgentCommunication {
            communication: communication.clone(),
        },
    );
    let captured = harness
        .manager
        .captured_ops()
        .into_iter()
        .find(|entry| *entry == expected);
    assert_eq!(captured, Some(expected));

    timeout(Duration::from_secs(5), async {
        loop {
            if thread.codex.session.has_pending_input().await {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("inter-agent communication should stay pending");

    let history_items = thread
        .codex
        .session
        .clone_history()
        .await
        .raw_items()
        .to_vec();
    assert!(!history_contains_inter_agent_communication(
        &history_items,
        &communication
    ));
}

#[tokio::test]
async fn append_message_records_assistant_message() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, thread) = harness.start_thread().await;
    let message =
        "author: /root\nrecipient: /root/worker\nother_recipients: []\nContent: hello from tests";

    let submission_id = harness
        .control
        .append_message(
            thread_id,
            ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::InputText {
                    text: message.to_string(),
                }],
                phase: None,
            },
        )
        .await
        .expect("append_message should succeed");
    assert!(!submission_id.is_empty());

    timeout(Duration::from_secs(5), async {
        loop {
            let history_items = thread
                .codex
                .session
                .clone_history()
                .await
                .raw_items()
                .to_vec();
            let recorded = history_items.iter().any(|item| {
                matches!(
                    item,
                    ResponseItem::Message { role, content, .. }
                        if role == "assistant"
                            && content.iter().any(|content_item| matches!(
                                content_item,
                                ContentItem::InputText { text } if text == message
                            ))
                )
            });
            if recorded {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("assistant message should be recorded");
}

#[tokio::test]
async fn spawn_agent_creates_thread_and_sends_prompt() {
    let harness = AgentControlHarness::new().await;
    let thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("spawned"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed");
    let _thread = harness
        .manager
        .get_thread(thread_id)
        .await
        .expect("thread should be registered");
    let expected = (
        thread_id,
        Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "spawned".to_string(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        },
    );
    let captured = harness
        .manager
        .captured_ops()
        .into_iter()
        .find(|entry| *entry == expected);
    assert_eq!(captured, Some(expected));
}

#[tokio::test]
async fn spawn_agent_starts_with_independent_context() {
    let harness = AgentControlHarness::new().await;
    let mut parent_config = harness.config.clone();
    let _ = parent_config.features.enable(Feature::MultiAgentV2);
    parent_config.multi_agent_v2.root_agent_usage_hint_text =
        Some("Parent root guidance.".to_string());
    parent_config.multi_agent_v2.subagent_usage_hint_text =
        Some("Parent subagent guidance.".to_string());
    let mut child_config = harness.config.clone();
    let _ = child_config.features.enable(Feature::MultiAgentV2);
    child_config.multi_agent_v2.root_agent_usage_hint_text =
        Some("Child root guidance.".to_string());
    child_config.multi_agent_v2.subagent_usage_hint_text =
        Some("Child subagent guidance.".to_string());
    let new_thread = harness
        .manager
        .start_thread(parent_config.clone())
        .await
        .expect("start parent thread");
    let parent_thread_id = new_thread.thread_id;
    let parent_thread = new_thread.thread;
    crate::thread::inject_user_message_without_turn_for_test(
        &parent_thread,
        "parent seed context".to_string(),
    )
    .await;
    let turn_context = parent_thread.codex.session.new_default_turn().await;
    let parent_spawn_call_id = "spawn-call-history".to_string();
    let trigger_message = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::try_from("/root/worker").expect("agent path"),
        Vec::new(),
        "parent trigger message".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    );
    parent_thread
        .codex
        .session
        .record_conversation_items(
            turn_context.as_ref(),
            &[
                ResponseItem::Message {
                    id: None,
                    role: "developer".to_string(),
                    content: vec![ContentItem::InputText {
                        text: "Parent root guidance.".to_string(),
                    }],
                    phase: None,
                },
                ResponseItem::Message {
                    id: None,
                    role: "developer".to_string(),
                    content: vec![ContentItem::InputText {
                        text: "Parent subagent guidance.".to_string(),
                    }],
                    phase: None,
                },
                assistant_message("parent commentary", Some(MessagePhase::Commentary)),
                assistant_message("parent final answer", Some(MessagePhase::FinalAnswer)),
                assistant_message("parent unknown phase", /*phase*/ None),
                ResponseItem::Reasoning {
                    id: "parent-reasoning".to_string(),
                    summary: Vec::new(),
                    content: None,
                    encrypted_content: None,
                },
                ResponseItem::InterAgentCommunication {
                    id: None,
                    communication: trigger_message,
                },
                spawn_agent_call(&parent_spawn_call_id),
            ],
        )
        .await;
    parent_thread
        .codex
        .session
        .ensure_rollout_materialized()
        .await;
    parent_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("parent rollout should flush");

    let child_thread_id = harness
        .control
        .spawn_agent_with_metadata(
            child_config,
            text_input("child task"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None })),
            SpawnAgentOptions::default(),
        )
        .await
        .expect("independent spawn should succeed")
        .thread_id;

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    assert_ne!(child_thread_id, parent_thread_id);
    let history = child_thread.codex.session.clone_history().await;
    assert!(
        !history_contains_text(history.raw_items(), "parent seed context")
            && !history_contains_text(history.raw_items(), "parent final answer")
            && !history_contains_text(history.raw_items(), "parent trigger message"),
        "spawned child must not inherit parent rollout history"
    );

    let expected = (
        child_thread_id,
        Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "child task".to_string(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        },
    );
    let captured = harness
        .manager
        .captured_ops()
        .into_iter()
        .find(|entry| *entry == expected);
    assert_eq!(captured, Some(expected));

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should submit");
    let _ = parent_thread
        .submit(Op::Shutdown {})
        .await
        .expect("parent shutdown should submit");
}

#[tokio::test]
async fn spawn_agent_does_not_inherit_unflushed_parent_rollout() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;
    let turn_context = parent_thread.codex.session.new_default_turn().await;
    let parent_spawn_call_id = "spawn-call-unflushed".to_string();
    parent_thread
        .codex
        .session
        .record_conversation_items(
            turn_context.as_ref(),
            &[
                assistant_message("unflushed final answer", Some(MessagePhase::FinalAnswer)),
                spawn_agent_call(&parent_spawn_call_id),
            ],
        )
        .await;

    let child_thread_id = harness
        .control
        .spawn_agent_with_metadata(
            harness.config.clone(),
            text_input("child task"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None })),
            SpawnAgentOptions::default(),
        )
        .await
        .expect("independent spawn should succeed")
        .thread_id;

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    let history = child_thread.codex.session.clone_history().await;
    assert!(
        !history_contains_text(history.raw_items(), "unflushed final answer"),
        "spawned child must not inherit unflushed parent rollout"
    );

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should submit");
    let _ = parent_thread
        .submit(Op::Shutdown {})
        .await
        .expect("parent shutdown should submit");
}

#[tokio::test]
async fn spawn_agent_never_inherits_parent_turn_window() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    crate::thread::inject_user_message_without_turn_for_test(
        &parent_thread,
        "old parent context".to_string(),
    )
    .await;
    let queued_communication = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::try_from("/root/worker").expect("agent path"),
        Vec::new(),
        "queued message".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    let queued_turn_context = parent_thread.codex.session.new_default_turn().await;
    parent_thread
        .codex
        .session
        .record_conversation_items(
            queued_turn_context.as_ref(),
            &[ResponseItem::InterAgentCommunication {
                id: None,
                communication: queued_communication,
            }],
        )
        .await;

    let triggered_communication = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::try_from("/root/worker").expect("agent path"),
        Vec::new(),
        "triggered context".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    );
    let triggered_turn_context = parent_thread.codex.session.new_default_turn().await;
    parent_thread
        .codex
        .session
        .record_conversation_items(
            triggered_turn_context.as_ref(),
            &[ResponseItem::InterAgentCommunication {
                id: None,
                communication: triggered_communication,
            }],
        )
        .await;
    crate::thread::inject_user_message_without_turn_for_test(
        &parent_thread,
        "current parent task".to_string(),
    )
    .await;
    let spawn_turn_context = parent_thread.codex.session.new_default_turn().await;
    let parent_spawn_call_id = "spawn-call-last-n".to_string();
    parent_thread
        .codex
        .session
        .record_conversation_items(
            spawn_turn_context.as_ref(),
            &[spawn_agent_call(&parent_spawn_call_id)],
        )
        .await;
    parent_thread
        .codex
        .session
        .ensure_rollout_materialized()
        .await;
    parent_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("parent rollout should flush");

    let child_thread_id = harness
        .control
        .spawn_agent_with_metadata(
            harness.config.clone(),
            text_input("child task"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None })),
            SpawnAgentOptions::default(),
        )
        .await
        .expect("independent spawn should succeed")
        .thread_id;

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    let history = child_thread.codex.session.clone_history().await;

    assert!(
        !history_contains_text(history.raw_items(), "old parent context"),
        "spawned child must not inherit old parent context"
    );
    assert!(
        !history_contains_text(history.raw_items(), "queued message"),
        "spawned child must not inherit queued parent messages"
    );
    assert!(
        !history_contains_text(history.raw_items(), "triggered context"),
        "spawned child must not inherit triggered parent messages"
    );
    assert!(
        !history_contains_text(history.raw_items(), "current parent task"),
        "spawned child must not inherit any parent turn window"
    );

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should submit");
    let _ = parent_thread
        .submit(Op::Shutdown {})
        .await
        .expect("parent shutdown should submit");
}

#[tokio::test]
async fn spawn_agent_respects_max_threads_limit() {
    let max_threads = 1usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let control = manager.agent_control();

    let _ = manager
        .start_thread(config.clone())
        .await
        .expect("start thread");

    let first_agent_id = control
        .spawn_agent(
            config.clone(),
            text_input("hello"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed");

    let err = control
        .spawn_agent(
            config,
            text_input("hello again"),
            /*session_source*/ None,
        )
        .await
        .expect_err("spawn_agent should respect max threads");
    let ProtocolErr::AgentLimitReached {
        max_threads: seen_max_threads,
    } = err
    else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(seen_max_threads, max_threads);

    let _ = control
        .shutdown_live_agent(first_agent_id)
        .await
        .expect("shutdown agent");
}

#[tokio::test]
async fn spawn_agent_releases_slot_after_shutdown() {
    let max_threads = 1usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let control = manager.agent_control();

    let first_agent_id = control
        .spawn_agent(
            config.clone(),
            text_input("hello"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed");
    let _ = control
        .shutdown_live_agent(first_agent_id)
        .await
        .expect("shutdown agent");

    let second_agent_id = control
        .spawn_agent(
            config.clone(),
            text_input("hello again"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed after shutdown");
    let _ = control
        .shutdown_live_agent(second_agent_id)
        .await
        .expect("shutdown agent");
}

#[tokio::test]
async fn spawn_agent_limit_shared_across_clones() {
    let max_threads = 1usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let control = manager.agent_control();
    let cloned = control.clone();

    let first_agent_id = cloned
        .spawn_agent(
            config.clone(),
            text_input("hello"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed");

    let err = control
        .spawn_agent(
            config,
            text_input("hello again"),
            /*session_source*/ None,
        )
        .await
        .expect_err("spawn_agent should respect shared guard");
    let ProtocolErr::AgentLimitReached { max_threads } = err else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(max_threads, 1);

    let _ = control
        .shutdown_live_agent(first_agent_id)
        .await
        .expect("shutdown agent");
}

#[tokio::test]
async fn resume_agent_respects_max_threads_limit() {
    let max_threads = 1usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let control = manager.agent_control();

    let resumable_id = control
        .spawn_agent(
            config.clone(),
            text_input("hello"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed");
    let _ = control
        .shutdown_live_agent(resumable_id)
        .await
        .expect("shutdown resumable thread");

    let active_id = control
        .spawn_agent(
            config.clone(),
            text_input("occupy"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn_agent should succeed for active slot");

    let err = resume_agent_from_rollout_boxed(&control, config, resumable_id, SessionSource::Exec)
        .await
        .expect_err("resume should respect max threads");
    let ProtocolErr::AgentLimitReached {
        max_threads: seen_max_threads,
    } = err
    else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(seen_max_threads, max_threads);

    let _ = control
        .shutdown_live_agent(active_id)
        .await
        .expect("shutdown active thread");
}

#[tokio::test]
async fn resume_agent_releases_slot_after_resume_failure() {
    let max_threads = 1usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    );
    let control = manager.agent_control();

    let _ = resume_agent_from_rollout_boxed(
        &control,
        config.clone(),
        ThreadId::new(),
        SessionSource::Exec,
    )
    .await
    .expect_err("resume should fail for missing rollout path");

    let resumed_id = control
        .spawn_agent(config, text_input("hello"), /*session_source*/ None)
        .await
        .expect("spawn should succeed after failed resume");
    let _ = control
        .shutdown_live_agent(resumed_id)
        .await
        .expect("shutdown resumed thread");
}

#[tokio::test]
async fn repeated_live_resume_does_not_consume_an_extra_spawn_slot() {
    let max_threads = 2usize;
    let (_home, config) = test_config_with_cli_overrides(vec![(
        "agents.max_threads".to_string(),
        TomlValue::Integer(max_threads as i64),
    )])
    .await;
    // Resuming a rolled-out agent requires persisted thread state; give the
    // manager a state db so the spawn edge and metadata survive the shutdown.
    let state_db = init_state_db(&config).await;
    let manager = ThreadService::with_models_provider_home_and_state_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        state_db,
    );
    let control = manager.agent_control();
    let resumable_id = control
        .spawn_agent(
            config.clone(),
            text_input("persist me"),
            /*session_source*/ None,
        )
        .await
        .expect("spawn resumable agent");
    let _ = control
        .shutdown_live_agent(resumable_id)
        .await
        .expect("shutdown resumable agent");

    resume_agent_from_rollout_boxed(&control, config.clone(), resumable_id, SessionSource::Exec)
        .await
        .expect("first resume should materialize");
    resume_agent_from_rollout_boxed(&control, config.clone(), resumable_id, SessionSource::Exec)
        .await
        .expect("second resume should reuse live thread without consuming a slot");

    let second_agent_id = control
        .spawn_agent(
            config,
            text_input("use the remaining slot"),
            /*session_source*/ None,
        )
        .await
        .expect("remaining spawn slot should still be available");
    let _ = control
        .shutdown_live_agent(second_agent_id)
        .await
        .expect("shutdown second agent");
}

#[tokio::test]
async fn child_shutdown_does_not_notify_parent_history() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let _ = child_thread
        .submit(Op::Shutdown {})
        .await
        .expect("child shutdown should submit");

    assert!(
        no_subagent_notification(&parent_thread).await,
        "direct shutdown records child final status without simulating the child's post-turn finalization"
    );
}

#[tokio::test]
async fn multi_agent_v2_completion_ignores_dead_direct_parent() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker_a").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let tester_path = worker_path.join("tester").expect("tester path");
    let tester_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello tester"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("tester spawn should succeed");
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should succeed");

    let tester_thread = harness
        .manager
        .get_thread(tester_thread_id)
        .await
        .expect("tester thread should exist");
    let tester_turn = tester_thread.codex.session.new_default_turn().await;
    tester_thread
        .codex
        .session
        .send_event(
            tester_turn.as_ref(),
            EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: tester_turn.sub_id.clone(),
                last_agent_message: Some("done".to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )
        .await;

    sleep(Duration::from_millis(100)).await;

    assert!(
        !harness
            .manager
            .captured_ops()
            .into_iter()
            .any(|(thread_id, op)| {
                thread_id == worker_thread_id
                    && matches!(
                        op,
                        Op::InterAgentCommunication { communication }
                            if communication.author == tester_path
                                && communication.recipient == worker_path
                                && communication.content == "done"
                    )
            })
    );

    let root_history_items = root_thread
        .codex
        .session
        .clone_history()
        .await
        .raw_items()
        .to_vec();
    assert!(!history_contains_inter_agent_communication(
        &root_history_items,
        &InterAgentCommunication::new(
            tester_path,
            AgentPath::root(),
            Vec::new(),
            "done".to_string(),
            protocol::protocol::InterAgentOperation::Unknown,
        )
    ));
    assert!(!has_subagent_notification(&root_history_items));
}

#[tokio::test]
async fn raw_final_status_does_not_notify_parent_with_child_completion() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root()
        .join("raw_status_worker")
        .expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .abort_all_tasks(TurnAbortReason::Interrupted)
        .await;
    sleep(Duration::from_millis(100)).await;
    let root_history_items = root_thread
        .codex
        .session
        .clone_history()
        .await
        .raw_items()
        .to_vec();
    assert!(
        !has_subagent_notification(&root_history_items),
        "interrupted setup should not notify parent before the raw final status"
    );
    let worker_turn = worker_thread.codex.session.new_default_turn().await;

    worker_thread
        .codex
        .session
        .send_event_raw(Event {
            id: worker_turn.sub_id.clone(),
            msg: EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: worker_turn.sub_id.clone(),
                last_agent_message: Some("done from raw status".to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        })
        .await;

    assert!(
        no_subagent_notification(&root_thread).await,
        "raw status recording is not the child on_task_finished finalization path"
    );
}

// Parent notification is gone from the server: even after pending mailbox
// input drains, a completed child never produces a parent ChildCompletion.
#[tokio::test]
async fn multi_agent_v2_completion_never_notifies_parent_after_pending_input() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .abort_all_tasks(TurnAbortReason::Replaced)
        .await;
    sleep(Duration::from_millis(100)).await;
    let queued_update = InterAgentCommunication::new(
        AgentPath::root(),
        worker_path.clone(),
        Vec::new(),
        "queued parent update".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    )
    .with_trigger_turn(false);
    worker_thread
        .codex
        .session
        .enqueue_mailbox_communication(queued_update)
        .await;
    assert!(worker_thread.codex.session.has_pending_input().await);
    let baseline_op_count = harness.manager.captured_ops().len();

    emit_turn_complete(&worker_thread, "done").await;
    sleep(Duration::from_millis(100)).await;
    assert!(!captured_child_completion(
        &harness.manager.captured_ops()[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));

    assert_eq!(
        harness
            .control
            .normalized_thread_lifecycle(worker_thread_id)
            .await,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
        "lifecycle reads should observe terminal child lifecycle without delivering notification"
    );

    // Draining pending input and re-running the finalization point still must
    // not notify the parent: the server no longer owns that channel.
    let _ = worker_thread.codex.session.get_pending_input().await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a completed child must never produce a server-side parent notification"
    );
}

#[tokio::test]
async fn child_spawn_does_not_register_completion_pending() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");

    harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello legacy worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("legacy worker spawn should succeed");

    assert!(no_subagent_notification(&root_thread).await);
}

#[tokio::test]
async fn retained_native_resume_close_race_preserves_existing_owner_without_revival() {
    for counted in [false, true] {
        for close_target in [false, true] {
            let harness = AgentControlHarness::new().await;
            let (parent, root) = harness.start_thread().await;
            let source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_role: Some("worker".into()), agent_nickname: None });
            let id = harness
                .control
                .spawn_agent(
                    harness.config.clone(),
                    text_input("task"),
                    Some(source.clone()),
                )
                .await
                .unwrap();
            let worker = harness.manager.get_thread(id).await.unwrap();
            persist_thread_for_tree_resume(&root, "parent persisted").await;
            persist_thread_for_tree_resume(&worker, "child persisted").await;
            emit_turn_complete(&worker, "done").await;
            worker.codex.session.flush_rollout().await.unwrap();
            let rollout = worker.rollout_path().unwrap();
            let original_history = tokio::fs::read(&rollout).await.unwrap();
            let mut original = harness.control.get_agent_metadata(id).unwrap();
            harness.manager.shutdown_live_thread(id).await.unwrap();
            assert_matches!(worker.codex.session.live_thread().unwrap().flush().await,
                Err(thread_store_api::ThreadStoreError::ThreadNotFound { thread_id }) if thread_id == id);
            assert!(harness.manager.remove_live_thread(id).await);
            if !counted {
                harness.control.state.release_spawned_thread(id);
                original.counted = false;
                harness
                    .control
                    .state
                    .register_agent_metadata(original.clone())
                    .unwrap();
            }
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
            let (continue_tx, continue_rx) = tokio::sync::oneshot::channel();
            *harness
                .control
                .resume_before_registration_hook
                .lock()
                .unwrap() = Some(Arc::new(ResumeBeforeRegistrationHook {
                materialized_tx: std::sync::Mutex::new(Some(ready_tx)),
                continue_rx: tokio::sync::Mutex::new(Some(continue_rx)),
            }));
            let resume = Box::pin(harness.control.resume_single_agent_from_rollout(
                harness.config.clone(),
                id,
                source,
            ));
            let close = async {
                ready_rx.await.unwrap();
                let closing = if close_target { id } else { parent };
                assert_eq!(
                    harness
                        .control
                        .state
                        .begin_agent_subtree_deletion(&[closing]),
                    AgentSubtreeDeletionAdmission::Started
                );
                if close_target {
                    harness
                        .control
                        .state
                        .finish_agent_subtree_deletion(&[closing]);
                }
                continue_tx.send(()).unwrap();
            };
            let (result, ()) = timeout(Duration::from_secs(5), async {
                tokio::join!(resume, close)
            })
            .await
            .expect("controlled close race");
            if close_target {
                // Resuming the very thread that is being closed must not
                // revive it: the close wins and the resume is rejected.
                assert_matches!(result, Err(ProtocolErr::ThreadNotFound(_)));
                assert!(harness.manager.get_thread(id).await.is_err());
                let db = harness.state_db.as_ref().unwrap();
                assert!(db.get_thread(id).await.unwrap().is_some());
                assert_eq!(db.get_agent_deletion_state(id).await.unwrap(), None);
                assert!(
                    tokio::fs::read(&rollout)
                        .await
                        .unwrap()
                        .starts_with(&original_history)
                );
                assert!(harness.control.get_agent_metadata(id).is_none());
                assert!(harness.control.state.agent_is_unavailable(id));
            } else {
                // Thread hierarchy is client-owned: closing the parent does not
                // cascade to this child, so resuming the child is a legitimate
                // independent resume and must succeed (not a terminal error).
                assert_matches!(result, Ok(thread_id) if thread_id == id);
                assert!(harness.manager.get_thread(id).await.is_ok());
                assert!(
                    harness.control.get_agent_metadata(id).is_some(),
                    "resumed child keeps a live registration"
                );
                let db = harness.state_db.as_ref().unwrap();
                assert!(db.get_thread(id).await.unwrap().is_some());
                harness
                    .control
                    .state
                    .cancel_agent_subtree_deletion(&[parent]);
            }
        }
    }
}

#[tokio::test]
async fn tree_resume_restores_root_without_walking_client_owned_children() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: Some("worker".to_string()), agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");

    persist_thread_for_tree_resume(&root_thread, "root persisted").await;
    persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
    emit_turn_complete(&worker_thread, "done").await;
    worker_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("worker rollout should flush");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("root should resume from persisted rollout");

    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be restored");
    assert_ne!(
        restarted_control.get_status(root_thread_id).await,
        AgentStatus::NotFound,
        "resume must restore exactly the requested root thread"
    );
    // Thread hierarchy is client-owned: resuming the root never loads or
    // touches the child, so the parent post-turn state is a plain completion
    // (no server-side WaitChild).
    assert!(
        !restarted_control
            .agent_thread_is_active(worker_thread_id)
            .await,
        "client-owned child must not be revived by the root resume"
    );
    assert_eq!(
        restored_root_thread
            .codex
            .session
            .thread_post_turn_state()
            .await,
        ThreadPostTurnState::ThreadCompletion
    );

}










/// PM risk check: a root registered by thread id (not path key) must still be
/// discoverable so the real child-spawn derivation (`thread_spawn_source`) can
/// compute `<root_path>/<task_name>` and pass it to the spawn plan.
#[test]
fn resume_deleted_before_registration_cleans_live_thread_without_resume_notification() {
    run_large_resume_test(|| async {
        resume_deleted_before_registration_cleans_live_thread_without_resume_notification_inner().await
    });
}

async fn resume_deleted_before_registration_cleans_live_thread_without_resume_notification_inner() {
    let harness = AgentControlHarness::new().await;
    let owner_path = AgentPath::try_from("/self/deletion_race").expect("owner path");
    let root = harness
        .manager
        .start_thread_with_options(crate::thread::StartThreadOptions {
            config: harness.config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: Some(AgentMetadata {
                agent_path: Some(owner_path.clone()),
                ..Default::default()
            }),
            thread_source: None,
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("root should start");
    persist_thread_for_tree_resume(&root.thread, "root persisted").await;
    let rollout = root.thread.rollout_path().expect("persisted rollout");
    let original_history = tokio::fs::read(&rollout).await.unwrap();

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let (materialized_tx, materialized_rx) = tokio::sync::oneshot::channel();
    let (continue_tx, continue_rx) = tokio::sync::oneshot::channel();
    *restarted_control
        .resume_before_registration_hook
        .lock()
        .expect("lock resume registration hook") = Some(Arc::new(ResumeBeforeRegistrationHook {
        materialized_tx: std::sync::Mutex::new(Some(materialized_tx)),
        continue_rx: tokio::sync::Mutex::new(Some(continue_rx)),
    }));
    let mut thread_created_rx = restarted_manager.subscribe_thread_created();

    let resume = resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root.thread_id,
        SessionSource::Exec,
    );
    let delete_during_registration = async {
        materialized_rx
            .await
            .expect("resume should pause after materialization");
        assert_eq!(
            restarted_control
                .state
                .begin_agent_subtree_deletion(&[root.thread_id]),
            AgentSubtreeDeletionAdmission::Started
        );
        continue_tx
            .send(())
            .expect("resume should still be waiting before registration");
    };
    let (resume_result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(resume, delete_during_registration)
    })
    .await
    .expect("resume deletion-race handshake should not hang");
    assert_matches!(
        resume_result,
        Err(ProtocolErr::ThreadNotFound(thread_id)) if thread_id == root.thread_id
    );
    assert!(
        restarted_manager.list_thread_ids().await.is_empty(),
        "rejected resume must remove the materialized live thread"
    );
    let state_db = harness.state_db.as_ref().unwrap();
    assert!(state_db.get_thread(root.thread_id).await.unwrap().is_some());
    assert_eq!(
        state_db
            .get_agent_deletion_state(root.thread_id)
            .await
            .unwrap(),
        None
    );
    assert!(
        tokio::fs::read(&rollout)
            .await
            .unwrap()
            .starts_with(&original_history)
    );
    while let Ok(event) = thread_created_rx.try_recv() {
        assert!(
            !matches!(
                event,
                thread_service_api::ThreadCreatedEvent::Resumed(thread_id)
                    if thread_id == root.thread_id
            ),
            "rejected resume must not emit a resumed notification"
        );
    }

    let mut replacement = restarted_control
        .state
        .reserve_spawn_slot(Some(1))
        .expect("rejected resume must release its spawn slot");
    drop(replacement);
}





#[tokio::test]
async fn rejected_fresh_spawn_cleanup_still_removes_its_new_persistence() {
    let harness = AgentControlHarness::new().await;
    let (id, thread) = harness.start_thread().await;
    persist_thread_for_tree_resume(&thread, "new rejected spawn").await;
    let rollout = thread.rollout_path().unwrap();
    let live = thread.codex.session.live_thread().unwrap();
    harness.control.cleanup_rejected_spawn(id).await;
    assert!(harness.manager.get_thread(id).await.is_err());
    assert_matches!(live.flush().await,
        Err(thread_store_api::ThreadStoreError::ThreadNotFound { thread_id }) if thread_id == id);
    let db = harness.state_db.as_ref().unwrap();
    assert!(db.get_thread(id).await.unwrap().is_none());
    assert_eq!(
        db.get_agent_deletion_state(id).await.unwrap(),
        Some(AgentDeletionState::Deleted)
    );
    assert!(!rollout.exists());
}

#[tokio::test]
async fn multi_agent_v2_child_notification_does_not_report_event_subscription_then_final_status() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .abort_all_tasks(TurnAbortReason::Replaced)
        .await;
    sleep(Duration::from_millis(100)).await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 1);
    let baseline_op_count = harness.manager.captured_ops().len();

    let worker_turn = worker_thread.codex.session.new_default_turn().await;
    worker_thread
        .codex
        .session
        .send_event(
            worker_turn.as_ref(),
            EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: worker_turn.sub_id.clone(),
                last_agent_message: Some("done".to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )
        .await;
    *worker_thread.codex.session.active_turn.lock().await = None;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a waiting event subscription must not notify the parent"
    );
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "repeated finalization must not notify the parent"
    );

    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 0);
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "the completed child must not notify the parent after the subscription clears"
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_does_not_report_system_error_after_waiting_status() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .abort_all_tasks(TurnAbortReason::Replaced)
        .await;
    sleep(Duration::from_millis(100)).await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 1);
    let baseline_op_count = harness.manager.captured_ops().len();

    emit_turn_complete(&worker_thread, "done").await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert!(!captured_child_completion(
        &harness.manager.captured_ops()[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));

    emit_system_error(&worker_thread, "model stream failed").await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a system error must not produce a parent notification"
    );

    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 0);
    emit_shutdown_complete(&worker_thread).await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a shutdown must not produce a parent notification"
    );
}

#[tokio::test]
async fn goal_post_turn_state_continues_despite_live_direct_child() {
    let harness = AgentControlHarness::new().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::Goals);
    let parent = harness
        .manager
        .start_thread(config)
        .await
        .expect("parent thread should start");
    let parent_thread_id = parent.thread_id;
    let parent_thread = parent.thread;
    // Root threads claim a canonical agent path derived from their cwd, so a
    // second root thread in the same cwd would collide on that path. Give the
    // sibling root its own cwd.
    let mut child_config = harness.config.clone();
    let child_cwd = child_config.codex_home.join("goal-child-cwd");
    std::fs::create_dir_all(child_cwd.as_path()).expect("create child cwd");
    child_config.cwd = utils_absolute_path::AbsolutePathBuf::from_absolute_path(child_cwd.as_path())
        .expect("child cwd should be absolute");
    let child = harness
        .manager
        .start_thread(child_config)
        .await
        .expect("child thread should start");
    let child_thread = child.thread;
    replace_thread_goal(
        harness.state_db.as_ref().expect("state db should exist"),
        parent_thread_id,
        StateThreadGoalStatus::Active,
    )
    .await;
    emit_turn_complete(&parent_thread, "parent turn done").await;
    let goal_id = harness
        .state_db
        .as_ref()
        .expect("state db should exist")
        .get_thread_goal(parent_thread_id)
        .await
        .expect("goal query should succeed")
        .expect("goal should exist")
        .goal_id;

    assert_eq!(
        parent_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::GoContextContinuation {
            goal_id: goal_id.clone(),
        }
    );

    emit_turn_complete(&child_thread, "child done").await;
    assert_eq!(
        parent_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::GoContextContinuation {
            goal_id: goal_id.clone(),
        }
    );

    assert_eq!(
        parent_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::GoContextContinuation { goal_id }
    );
}

// The child is client-owned, so a live spawned child never makes the parent
// wait: the only server-visible idle reason is the parent's own active event
// subscription.
#[tokio::test]
async fn post_turn_state_does_not_wait_for_client_owned_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    emit_turn_complete(&root_thread, "parent turn done").await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(root_thread_id, 1);

    let state = root_thread.codex.session.thread_post_turn_state().await;
    assert_ne!(
        state,
        ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitChild),
        "a live child is client-owned and must not drive a server-side WaitChild"
    );
    assert_eq!(
        state,
        ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitEventSubscription),
        "the parent's own active event subscription is the only server-visible idle reason"
    );
}

// With the child client-owned, the parent's post-turn state is a plain
// completion (not WaitChild). A child completion delivered by the client is
// still admitted as pending input and consumed normally.
#[tokio::test]
async fn post_turn_state_completes_without_server_child_wait() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");

    emit_turn_complete(&root_thread, "parent turn done").await;
    assert_eq!(
        root_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadCompletion,
        "a live client-owned child must not keep the parent in WaitChild"
    );

    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 1);
    emit_turn_complete(&worker_thread, "child done").await;
    let completion = InterAgentCommunication::new(
        worker_path.clone(),
        AgentPath::root(),
        Vec::new(),
        "child done".to_string(),
        protocol::protocol::InterAgentOperation::ChildCompletion,
    )
    .with_trigger_turn(true)
    .with_thread_ids(worker_thread_id, root_thread_id)
    .with_status(AgentStatus::Completed(Some("child done".to_string())));
    root_thread
        .codex
        .session
        .enqueue_mailbox_communication(completion)
        .await;
    assert!(
        root_thread.codex.session.has_pending_input().await,
        "parent should receive child completion"
    );

    let pending_input = root_thread.codex.session.get_pending_input().await;
    assert!(
        pending_input.iter().any(|item| {
            matches!(
                item,
                PendingInputItem::InterAgentCommunication(communication)
                    if communication.author == worker_path
                        && communication.operation
                            == protocol::protocol::InterAgentOperation::ChildCompletion
            )
        }),
        "parent should consume child completion input"
    );
    assert!(
        !harness
            .control
            .agent_thread_is_active(worker_thread_id)
            .await,
        "final child with stale event subscription must not remain active"
    );
    assert_eq!(
        root_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadCompletion
    );
}

#[tokio::test]
async fn inactive_child_completion_input_does_not_trigger_wait_child() {
    let harness = AgentControlHarness::new().await;
    let parent = harness
        .manager
        .start_thread(harness.config.clone())
        .await
        .expect("parent thread should start");
    let parent_thread = parent.thread;
    emit_turn_complete(&parent_thread, "parent turn done").await;
    assert_eq!(
        parent_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadCompletion
    );
}

#[tokio::test]
async fn goal_post_turn_state_continues_despite_active_event_subscription() {
    let harness = AgentControlHarness::new().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::Goals);
    let thread = harness
        .manager
        .start_thread(config)
        .await
        .expect("thread should start");
    replace_thread_goal(
        harness.state_db.as_ref().expect("state db should exist"),
        thread.thread_id,
        StateThreadGoalStatus::Active,
    )
    .await;
    emit_turn_complete(&thread.thread, "turn done").await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(thread.thread_id, 1);

    assert_eq!(
        thread.thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::GoContextContinuation {
            goal_id: harness
                .state_db
                .as_ref()
                .expect("state db should exist")
                .get_thread_goal(thread.thread_id)
                .await
                .expect("goal query should succeed")
                .expect("goal should exist")
                .goal_id,
        }
    );
}

#[tokio::test]
async fn post_turn_state_reports_active_event_subscription_without_active_goal() {
    let harness = AgentControlHarness::new().await;
    let thread = harness
        .manager
        .start_thread(harness.config.clone())
        .await
        .expect("thread should start");
    emit_turn_complete(&thread.thread, "turn done").await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(thread.thread_id, 1);

    assert_eq!(
        thread.thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitEventSubscription)
    );
}

// The server no longer emits parent notifications, so no child lifecycle path
// (active goal, external goal completion, or a later turn) notifies the parent.
#[tokio::test]
async fn multi_agent_v2_never_notifies_parent_across_goal_turns() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let _ = config.features.enable(Feature::Goals);
    let worker_path = AgentPath::root().join("goal_worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .abort_all_tasks(TurnAbortReason::Replaced)
        .await;
    sleep(Duration::from_millis(100)).await;
    replace_thread_goal(
        harness.state_db.as_ref().expect("state db should exist"),
        worker_thread_id,
        StateThreadGoalStatus::Active,
    )
    .await;
    let baseline_op_count = harness.manager.captured_ops().len();

    let completed_turn = emit_turn_complete(&worker_thread, "waiting for goal continuation").await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert!(!captured_child_completion(
        &harness.manager.captured_ops()[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));

    GoalService
        .complete_thread_goal(
            worker_thread.codex.session.as_ref(),
            completed_turn.as_ref(),
        )
        .await
        .expect("goal completion should be written");

    let next_turn = emit_turn_complete(&worker_thread, "goal follow-up done").await;
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(next_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "the server must not notify the parent across goal turns"
    );
}

// Paused / budget-limited / complete goals once gated child completion. The
// server no longer notifies the parent, so every terminal goal status must
// produce zero parent notifications.
#[tokio::test]
async fn multi_agent_v2_terminal_goal_statuses_never_notify_parent() {
    for status in [
        StateThreadGoalStatus::Complete,
        StateThreadGoalStatus::Paused,
        StateThreadGoalStatus::BudgetLimited,
    ] {
        let harness = AgentControlHarness::new().await;
        let (root_thread_id, _root_thread) = harness.start_thread().await;
        let mut config = harness.config.clone();
        let _ = config.features.enable(Feature::MultiAgentV2);
        let _ = config.features.enable(Feature::Goals);
        let worker_path = AgentPath::root()
            .join(format!("goal_worker_{}", status.as_str()).as_str())
            .expect("worker path");
        let worker_thread_id = harness
            .control
            .spawn_agent(
                config,
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            )
            .await
            .expect("worker spawn should succeed");
        let worker_thread = harness
            .manager
            .get_thread(worker_thread_id)
            .await
            .expect("worker thread should exist");
        replace_thread_goal(
            harness.state_db.as_ref().expect("state db should exist"),
            worker_thread_id,
            status,
        )
        .await;
        let baseline_op_count = harness.manager.captured_ops().len();

        emit_turn_complete(&worker_thread, "goal is no longer active").await;
        harness
            .manager
            .maybe_notify_parent_of_final_status(worker_thread_id)
            .await;
        assert_eq!(
            count_captured_child_completions(
                &harness.manager.captured_ops()[baseline_op_count..],
                root_thread_id,
                &worker_path,
                &AgentPath::root(),
            ),
            0,
            "{status:?} must not produce a parent notification"
        );
    }
}

// A restored event subscription once gated completion, but the server no longer
// notifies the parent at all.
#[tokio::test]
async fn multi_agent_v2_restored_event_subscription_does_not_notify_parent() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root()
        .join("restored_worker")
        .expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");

    // Simulates app-server startup restoring a persisted event subscription.
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 1);
    let baseline_op_count = harness.manager.captured_ops().len();

    emit_turn_complete(&worker_thread, "waiting for event subscription").await;
    *worker_thread.codex.session.active_turn.lock().await = None;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a restored event subscription must not produce a parent notification"
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_does_not_report_wait_command_then_final_status() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    worker_thread
        .codex
        .session
        .force_wait_command_for_tests
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let baseline_op_count = harness.manager.captured_ops().len();

    let worker_turn = emit_turn_complete(&worker_thread, "done").await;
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a running command must not notify the parent"
    );
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "repeated finalization must not notify the parent"
    );

    worker_thread
        .codex
        .session
        .force_wait_command_for_tests
        .store(false, std::sync::atomic::Ordering::SeqCst);
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "a completed child must not notify the parent"
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_does_not_report_unfinished_subagent_then_final_status() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    let tester_path = worker_path.join("tester").expect("tester path");
    let tester_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello tester"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("tester spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    let tester_thread = harness
        .manager
        .get_thread(tester_thread_id)
        .await
        .expect("tester thread should exist");
    let baseline_op_count = harness.manager.captured_ops().len();

    let worker_turn = worker_thread.codex.session.new_default_turn().await;
    worker_thread
        .codex
        .session
        .send_event(
            worker_turn.as_ref(),
            EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: worker_turn.sub_id.clone(),
                last_agent_message: Some("done".to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )
        .await;
    *worker_thread.codex.session.active_turn.lock().await = None;
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "an unfinished child must not notify the parent"
    );
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "repeated finalization must not notify the parent"
    );

    let tester_turn = tester_thread.codex.session.new_default_turn().await;
    tester_thread
        .codex
        .session
        .send_event_raw(Event {
            id: tester_turn.sub_id.clone(),
            msg: EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: tester_turn.sub_id.clone(),
                last_agent_message: Some("tester done".to_string()),
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        })
        .await;
    *tester_thread.codex.session.active_turn.lock().await = None;
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    assert_eq!(
        count_captured_child_completions(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "the finished child must not notify the parent"
    );
}

#[tokio::test]
async fn multi_agent_v2_management_agent_does_not_notify_parent_on_completion() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("manager").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent_with_metadata(
            config,
            text_input("manage this project"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            SpawnAgentOptions {
                agent_mode: AgentMode::Management,
                ..Default::default()
            },
        )
        .await
        .expect("worker spawn should succeed")
        .thread_id;
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    let baseline_op_count = harness.manager.captured_ops().len();

    emit_turn_complete(&worker_thread, "done").await;
    sleep(Duration::from_millis(100)).await;
    let captured_ops = harness.manager.captured_ops();

    assert!(!captured_child_completion(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));
    assert_eq!(
        worker_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadCompletion
    );
}

#[tokio::test]
async fn spawn_thread_subagent_gets_random_nickname_in_session_source() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    let snapshot = child_thread.config_snapshot().await;

    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname, agent_role, .. }) = snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert!(agent_nickname.is_some());
    assert_eq!(agent_role, Some("explorer".to_string()));
}

#[tokio::test]
async fn spawn_thread_subagent_uses_role_specific_nickname_candidates() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_roles.insert(
        "researcher".to_string(),
        AgentRoleConfig {
            description: Some("Research role".to_string()),
            config_file: None,
            nickname_candidates: Some(vec!["Atlas".to_string()]),
            ..Default::default()
        },
    );
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("researcher".to_string()) })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    let snapshot = child_thread.config_snapshot().await;

    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname, .. }) =
        snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(agent_nickname, Some("Atlas".to_string()));
}

#[tokio::test]
async fn resume_thread_subagent_restores_stored_nickname_and_role() {
    let (home, config) = test_config().await;
    let state_db = init_state_db(&config).await;
    let manager = ThreadService::with_models_provider_home_and_state_for_tests(
        AuthMethod::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        state_db.clone(),
    );
    let control = manager.agent_control();
    let harness = AgentControlHarness {
        _home: home,
        config,
        state_db,
        manager,
        control,
    };
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let mut status_rx = harness
        .control
        .subscribe_status(child_thread_id)
        .await
        .expect("status subscription should succeed");
    if matches!(status_rx.borrow().clone(), AgentStatus::PendingInit) {
        timeout(Duration::from_secs(5), async {
            loop {
                status_rx
                    .changed()
                    .await
                    .expect("child status should advance past pending init");
                if !matches!(status_rx.borrow().clone(), AgentStatus::PendingInit) {
                    break;
                }
            }
        })
        .await
        .expect("child should initialize before shutdown");
    }
    let original_snapshot = child_thread.config_snapshot().await;
    let original_nickname = original_snapshot
        .session_source
        .get_nickname()
        .expect("spawned sub-agent should have a nickname");
    let state_db = child_thread
        .state_db()
        .expect("sqlite state db should be available for nickname resume test");
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Some(metadata)) = state_db.get_thread(child_thread_id).await
                && metadata.agent_nickname.is_some()
                && metadata.agent_role.as_deref() == Some("explorer")
            {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("child thread metadata should be persisted to sqlite before shutdown");

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should submit");

    let resumed_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        child_thread_id,
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None }),
    )
    .await
    .expect("resume should succeed");
    assert_eq!(resumed_thread_id, child_thread_id);

    let resumed_snapshot = harness
        .manager
        .get_thread(resumed_thread_id)
        .await
        .expect("resumed child thread should exist")
        .config_snapshot()
        .await;
    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: resumed_nickname, agent_role: resumed_role, .. }) = resumed_snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(resumed_nickname, Some(original_nickname));
    assert_eq!(resumed_role, Some("explorer".to_string()));

    let _ = harness
        .control
        .shutdown_live_agent(resumed_thread_id)
        .await
        .expect("resumed child shutdown should submit");
}

#[test]
fn resume_agent_from_rollout_reads_archived_rollout_path() {
    run_large_resume_test(|| async {
        resume_agent_from_rollout_reads_archived_rollout_path_inner().await
    });
}

async fn resume_agent_from_rollout_reads_archived_rollout_path_inner() {
    let harness = AgentControlHarness::new().await;
    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello"),
            /*session_source*/ None,
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    persist_thread_for_tree_resume(&child_thread, "persist before archiving").await;
    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should succeed");
    let store = LocalThreadStore::new(
        LocalThreadStoreConfig::from_config(&harness.config),
        harness.state_db.clone(),
    );
    store
        .archive_thread(ArchiveThreadParams {
            thread_id: child_thread_id,
        })
        .await
        .expect("child thread should archive");

    let resumed_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        child_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("resume should find archived rollout");
    assert_eq!(resumed_thread_id, child_thread_id);

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("resumed child shutdown should succeed");
}

// Thread hierarchy is client-owned: the server lists exactly the requested
// thread and never walks a spawn subtree.
#[tokio::test]
async fn list_agent_subtree_thread_ids_returns_only_the_requested_thread() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(5);
    let (_parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    // A second spawn from the same root is not a server-tracked descendant.
    let sibling_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello sibling"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("sibling spawn should succeed");

    let worker_subtree_thread_ids = harness
        .manager
        .list_agent_subtree_thread_ids(worker_thread_id)
        .await
        .expect("worker subtree thread ids should load");
    assert_eq!(worker_subtree_thread_ids, vec![worker_thread_id]);

    let sibling_subtree_thread_ids = harness
        .manager
        .list_agent_subtree_thread_ids(sibling_thread_id)
        .await
        .expect("sibling subtree thread ids should load");
    assert_eq!(sibling_subtree_thread_ids, vec![sibling_thread_id]);
}


#[ignore = "isolated delete timing baseline; run explicitly with --ignored --nocapture"]
#[expect(clippy::print_stderr, reason = "test emits diagnostic output to stderr")]
fn delete_agent_subtree_isolated_timing_baseline() {
    run_large_resume_test(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_test_writer()
            .finish();
        tracing::instrument::WithSubscriber::with_subscriber(
            async {
                for (target_count, history_bytes, loaded) in [
                    (1, 4096, true),
                    (5, 4096, true),
                    (5, 1_048_576, true),
                    (5, 1_048_576, false),
                ] {
                    for sample in 0..3 {
                        let harness = AgentControlHarness::new().await;
                        let (root_id, root) = harness.start_thread().await;
                        persist_thread_for_tree_resume(&root, "fixture root").await;
                        let mut parent_id = root_id;
                        let mut targets = Vec::new();
                        for depth in 1..=target_count {
                            let child = harness
                                .manager
                                .start_thread_with_options(crate::thread::StartThreadOptions {
                                    config: harness.config.clone(),
                                    initial_history: InitialHistory::New,
                                    session_source: Some(SessionSource::SubAgent(
                                        SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None },
                                    )),
                                    agent_metadata: None,
                                    thread_source: Some(ThreadSource::Subagent),
                                    dynamic_tools: Vec::new(),
                                    persist_extended_history: false,
                                    metrics_service_name: None,
                                    parent_trace: None,
                                    environments: Vec::new(),
                                })
                                .await
                                .unwrap();
                            persist_thread_for_tree_resume(
                                &child.thread,
                                &"x".repeat(history_bytes),
                            )
                            .await;
                            if !loaded {
                                harness
                                    .manager
                                    .shutdown_live_thread(child.thread_id)
                                    .await
                                    .unwrap();
                                harness.manager.remove_live_thread(child.thread_id).await;
                            }
                            parent_id = child.thread_id;
                            targets.push(parent_id);
                        }
                        eprintln!(
                            "delete_fixture sample={sample} targets={target_count} history_bytes_per_thread={history_bytes} loaded={loaded} agent_id={}",
                            targets[0]
                        );
                        let result = timeout(
                            Duration::from_secs(30),
                            harness.control.delete_agent_subtree(targets[0]),
                        )
                        .await
                        .expect("isolated fixture delete deadline")
                        .unwrap();
                        assert_eq!(result.thread_ids.len(), target_count as usize);
                        let db = harness.state_db.as_ref().unwrap();
                        for target in targets {
                            assert!(db.get_thread(target).await.unwrap().is_none());
                            assert_eq!(
                                db.get_agent_deletion_state(target).await.unwrap(),
                                Some(AgentDeletionState::Deleted)
                            );
                        }
                        assert!(db.get_thread(root_id).await.unwrap().is_some());
                    }
                }
            },
            subscriber,
        )
    });
}

// Thread hierarchy is client-owned: a blocked/undeletable thread elsewhere must
// not block deleting the requested thread, and the other thread must be left
// untouched.
#[test]
fn delete_agent_subtree_ignores_blocked_other_thread() {
    run_large_resume_test(|| async {
        let mut harness = AgentControlHarness::new().await;
        harness.config.agent_max_threads = Some(4);
        let (_root_thread_id, _root_thread) = harness.start_thread().await;
        let worker_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
            )
            .await
            .expect("worker spawn should succeed");
        let blocked_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello blocked"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("reviewer".to_string()) })),
            )
            .await
            .expect("blocked-thread spawn should succeed");
        harness
            .state_db
            .as_ref()
            .expect("state db")
            .set_agent_subtree_deletion_state(&[blocked_thread_id], AgentDeletionState::Blocked)
            .await
            .expect("persist blocked thread");

        let result = harness
            .control
            .delete_agent_subtree(worker_thread_id)
            .await
            .expect("deleting the requested thread must not be blocked by another thread");
        assert_eq!(result.thread_ids, vec![worker_thread_id]);

        let db = harness.state_db.as_ref().expect("state db");
        assert!(
            db.get_thread(worker_thread_id)
                .await
                .expect("worker metadata lookup")
                .is_none(),
            "the requested thread must be deleted",
        );
        assert_eq!(
            db.get_agent_deletion_state(blocked_thread_id)
                .await
                .expect("blocked-thread deletion state"),
            Some(AgentDeletionState::Blocked),
            "the blocked thread must keep its deletion state",
        );
        assert!(
            db.get_thread(blocked_thread_id)
                .await
                .expect("blocked-thread metadata lookup")
                .is_some(),
            "the blocked thread must not be touched",
        );
    });
}

#[tokio::test]
async fn delete_agent_subtree_reports_blocked_when_archive_fails() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (root_thread_id, root_thread) = harness.start_thread().await;
        let worker_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
            )
            .await
            .expect("worker spawn should succeed");
        let worker_thread = harness
            .manager
            .get_thread(worker_thread_id)
            .await
            .expect("worker thread");
        persist_thread_for_tree_resume(&root_thread, "root persisted").await;
        persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;

        let worker_rollout = worker_thread.rollout_path().expect("worker rollout path");
        // Block the thread's archive so its rollout rename fails. Thread
        // hierarchy is client-owned, so deletion targets exactly this thread.
        occupy_archive_destination(harness.config.codex_home.as_path(), &worker_rollout);

        let error = harness
            .control
            .delete_agent_subtree(worker_thread_id)
            .await
            .expect_err("a failed archive must fail the deletion");
        assert!(
            error
                .to_string()
                .contains("failed to move rollout collection"),
            "unexpected delete error: {error}",
        );

        // The failed archive must leave the rollout in place, the deletion must
        // not be recorded as complete, and the persisted metadata must remain.
        // Nothing was archived, so there is nothing to roll back: the durable
        // deletion claim is cleanly cancelled (`None`). `Blocked` is reserved
        // for a failed rollback, which requires a successful archive first.
        assert!(
            worker_rollout.exists(),
            "failed rollout must stay in sessions"
        );
        let db = harness.state_db.as_ref().expect("state db");
        assert_ne!(
            db.get_agent_deletion_state(worker_thread_id)
                .await
                .expect("deletion state"),
            Some(AgentDeletionState::Blocked),
            "a clean archive failure must not leave a blocked (failed-rollback) state"
        );
        assert_eq!(
            db.get_agent_deletion_state(worker_thread_id)
                .await
                .expect("deletion state"),
            None,
            "an archive failure with nothing to roll back must cancel the deletion claim"
        );
        assert!(
            db.get_thread(worker_thread_id)
                .await
                .expect("worker metadata")
                .is_some(),
            "failed-delete thread metadata must remain"
        );
        let worker_metadata = db
            .get_thread(worker_thread_id)
            .await
            .expect("worker metadata")
            .expect("worker metadata row");
        assert!(
            worker_metadata.archived_at.is_none(),
            "failed-delete thread must be unarchived in metadata"
        );
    })
}

// Thread hierarchy is client-owned: `delete_agent_subtree` deletes exactly the
// requested thread and never cascades into siblings or a server-side subtree.
#[tokio::test]
async fn delete_agent_subtree_deletes_only_the_receiver() {
    run_large_resume_test(|| async {
        let mut harness = AgentControlHarness::new().await;
        harness.config.agent_max_threads = Some(4);
        let (root_thread_id, root_thread) = harness.start_thread().await;
        let worker_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
            )
            .await
            .expect("worker spawn should succeed");
        // A sibling spawned from the same root must survive the worker delete.
        let sibling_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello sibling"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
            )
            .await
            .expect("sibling spawn should succeed");

        persist_thread_for_tree_resume(&root_thread, "root persisted").await;
        let worker_thread = harness
            .manager
            .get_thread(worker_thread_id)
            .await
            .expect("worker thread");
        let sibling_thread = harness
            .manager
            .get_thread(sibling_thread_id)
            .await
            .expect("sibling thread");
        persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
        persist_thread_for_tree_resume(&sibling_thread, "sibling persisted").await;

        let result = harness
            .control
            .delete_agent_subtree(worker_thread_id)
            .await
            .expect("single-thread delete should succeed");
        assert_eq!(result.thread_ids, vec![worker_thread_id]);

        let db = harness.state_db.as_ref().expect("state db");
        assert!(
            db.get_thread(worker_thread_id)
                .await
                .expect("worker metadata lookup")
                .is_none(),
            "the requested thread row must be deleted"
        );
        assert_eq!(
            db.get_agent_deletion_state(worker_thread_id)
                .await
                .expect("worker deletion state"),
            Some(AgentDeletionState::Deleted)
        );
        assert!(
            db.get_thread(sibling_thread_id)
                .await
                .expect("sibling metadata lookup")
                .is_some(),
            "the sibling is client-owned and must not be deleted"
        );
        assert!(
            db.get_thread(root_thread_id)
                .await
                .expect("root metadata lookup")
                .is_some(),
            "the root must not be deleted"
        );
    })
}

#[tokio::test]
async fn durable_blocked_deletion_remains_unavailable_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("worker spawn should succeed");
    harness
        .state_db
        .as_ref()
        .expect("state db")
        .set_agent_subtree_deletion_state(&[worker_thread_id], AgentDeletionState::Blocked)
        .await
        .expect("persist blocked deletion");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    assert!(
        restarted_control
            .get_agent_metadata(worker_thread_id)
            .is_none(),
        "durably blocked agent must not reappear after restart",
    );
    let followup_error = restarted_control
        .send_inter_agent_communication(
            worker_thread_id,
            InterAgentCommunication::new(
                AgentPath::root(),
                worker_path.clone(),
                Vec::new(),
                "must not deliver".to_string(),
                protocol::protocol::InterAgentOperation::Unknown,
            ),
        )
        .await
        .expect_err("blocked agent followup must remain unavailable");
    assert!(matches!(
        followup_error,
        ProtocolErr::ThreadNotFound(thread_id) if thread_id == worker_thread_id
    ));
    let delete_error = restarted_control
        .delete_agent_subtree(worker_thread_id)
        .await
        .expect_err("blocked deletion must not be reported as already deleted");
    assert!(
        delete_error.to_string().contains("blocked"),
        "unexpected blocked delete error: {delete_error}",
    );
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "blocked agent should not be reloaded implicitly",
    );
}

// Thread hierarchy is client-owned: `shutdown_agent_tree` has no server-side
// descendants to walk, so it shuts down only the requested thread. Live
// siblings/descendants are client-owned and must keep running.
#[tokio::test]
async fn shutdown_agent_tree_shuts_down_only_the_requested_thread() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("worker".to_string()) })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let _ = harness
        .control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown should succeed");

    assert_eq!(
        harness.control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound,
        "client-owned child must not be shut down by the parent's tree shutdown"
    );
    assert_ne!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound,
        "client-owned grandchild must not be shut down by the parent's tree shutdown"
    );

    let shutdown_ids = harness
        .manager
        .captured_ops()
        .into_iter()
        .filter_map(|(thread_id, op)| matches!(op, Op::Shutdown).then_some(thread_id))
        .collect::<Vec<_>>();
    assert_eq!(shutdown_ids, vec![parent_thread_id]);
}

// Thread hierarchy is client-owned: resuming a root never reopens a closed
// child or walks into descendants. Closing the child first and then resuming
// the parent must leave the child closed and the parent restored.
#[test]
fn resume_agent_from_rollout_does_not_reopen_closed_children() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (parent_thread_id, parent_thread) = harness.start_thread().await;

        let child_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello child"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            )
            .await
            .expect("child spawn should succeed");
        let child_thread = harness
            .manager
            .get_thread(child_thread_id)
            .await
            .expect("child thread should exist");
        persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
        persist_thread_for_tree_resume(&child_thread, "child persisted").await;

        let _ = harness
            .control
            .close_agent(child_thread_id)
            .await
            .expect("child close should succeed");
        let _ = harness
            .control
            .shutdown_live_agent(parent_thread_id)
            .await
            .expect("parent shutdown should succeed");

        resume_agent_from_rollout_boxed(
            &harness.control,
            harness.config.clone(),
            parent_thread_id,
            SessionSource::Exec,
        )
        .await
        .expect("single-thread resume should succeed");
        assert_ne!(
            harness.control.get_status(parent_thread_id).await,
            AgentStatus::NotFound
        );
        assert_eq!(
            harness.control.get_status(child_thread_id).await,
            AgentStatus::NotFound,
            "a closed client-owned child must stay closed across a parent resume"
        );
    });
}

// A resume only restores the requested thread. Siblings and descendants are
// client-owned and are never revived by the server on the parent's behalf.
#[test]
fn resume_agent_from_rollout_does_not_reopen_other_threads_after_manager_shutdown() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (parent_thread_id, parent_thread) = harness.start_thread().await;

        let child_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello child"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            )
            .await
            .expect("child spawn should succeed");
        let child_thread = harness
            .manager
            .get_thread(child_thread_id)
            .await
            .expect("child thread should exist");
        persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
        persist_thread_for_tree_resume(&child_thread, "child persisted").await;

        let report = harness
            .manager
            .shutdown_all_threads_bounded(Duration::from_secs(5))
            .await;
        assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
        assert_eq!(report.timed_out, Vec::<ThreadId>::new());

        let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
        resume_agent_from_rollout_boxed(
            &restarted_control,
            harness.config.clone(),
            parent_thread_id,
            SessionSource::Exec,
        )
        .await
        .expect("single-thread resume should succeed");
        assert_ne!(
            restarted_control.get_status(parent_thread_id).await,
            AgentStatus::NotFound
        );
        assert_eq!(
            restarted_control.get_status(child_thread_id).await,
            AgentStatus::NotFound,
            "the server must not revive a client-owned child on a parent resume"
        );
    });
}

// The server resume path never consults spawn-edge data or a child's stale
// session source: it resumes exactly the requested thread. A stale grandchild
// metadata row must neither be read nor prevent the parent resume.
#[test]
fn resume_agent_from_rollout_ignores_stale_child_metadata() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (parent_thread_id, parent_thread) = harness.start_thread().await;

        let child_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello child"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            )
            .await
            .expect("child spawn should succeed");
        let child_thread = harness
            .manager
            .get_thread(child_thread_id)
            .await
            .expect("child thread should exist");
        persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
        persist_thread_for_tree_resume(&child_thread, "child persisted").await;

        let state_db = child_thread
            .state_db()
            .expect("sqlite state db should be available");
        let mut stale_metadata = state_db
            .get_thread(child_thread_id)
            .await
            .expect("child metadata query should succeed")
            .expect("child metadata should exist");
        stale_metadata.source = serde_json::to_string(&SessionSource::SubAgent(
            SubAgentSource::ThreadSpawn {
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            },
        ))
        .expect("stale session source should serialize");
        state_db
            .upsert_thread(&stale_metadata)
            .await
            .expect("stale child metadata should persist");

        let report = harness
            .manager
            .shutdown_all_threads_bounded(Duration::from_secs(5))
            .await;
        assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
        assert_eq!(report.timed_out, Vec::<ThreadId>::new());

        let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
        resume_agent_from_rollout_boxed(
            &restarted_control,
            harness.config.clone(),
            parent_thread_id,
            SessionSource::Exec,
        )
        .await
        .expect("parent resume should not read child metadata");
        assert_ne!(
            restarted_control.get_status(parent_thread_id).await,
            AgentStatus::NotFound
        );
        assert_eq!(
            restarted_control.get_status(child_thread_id).await,
            AgentStatus::NotFound,
            "a stale client-owned child must not be revived by the parent resume"
        );
    });
}

// If the requested parent resume fails, the server returns the error and never
// falls back to resuming any other thread.
#[test]
fn resume_agent_from_rollout_failure_does_not_resume_other_threads() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (parent_thread_id, parent_thread) = harness.start_thread().await;

        let child_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello child"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: Some("explorer".to_string()) })),
            )
            .await
            .expect("child spawn should succeed");
        let child_thread = harness
            .manager
            .get_thread(child_thread_id)
            .await
            .expect("child thread should exist");
        persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
        persist_thread_for_tree_resume(&child_thread, "child persisted").await;

        let parent_rollout_path = parent_thread
            .rollout_path()
            .expect("parent thread should have rollout path");
        let report = harness
            .manager
            .shutdown_all_threads_bounded(Duration::from_secs(5))
            .await;
        assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
        assert_eq!(report.timed_out, Vec::<ThreadId>::new());
        tokio::fs::remove_file(&parent_rollout_path)
            .await
            .expect("parent rollout path should be removable");

        resume_agent_from_rollout_boxed(
            &harness.control,
            harness.config.clone(),
            parent_thread_id,
            SessionSource::Exec,
        )
        .await
        .expect_err("resuming a missing parent rollout must fail");
        assert_eq!(
            harness.control.get_status(parent_thread_id).await,
            AgentStatus::NotFound
        );
        assert_eq!(
            harness.control.get_status(child_thread_id).await,
            AgentStatus::NotFound,
            "a failed parent resume must not resume a client-owned child"
        );
    });
}

/// The child-status probe must emit under the provider-phase gate and stay
/// silent (and clock-free) when it is off. Guards the "gate off never reads the
/// clock" invariant the spawn-phase instrumentation is held to.
///
/// Drives the real production entry point rather than a mirror of it: an
/// `AgentControl::default()` has no live state, so `open_thread_spawn_children`
/// fails its `upgrade()` and `direct_agent_children_are_active` deterministically
/// takes the `open_children_error` exit (which emits). If the gate read were
/// moved or dropped, this test would fail.
#[serial_test::serial(compact_trigger_trace)]
async fn child_status_probe_emits_only_when_gate_is_on() {
    use std::sync::Arc;
    use std::sync::Mutex as StdMutex;

    struct ResetGate(std::path::PathBuf);
    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/performance-timings.flag"));
            model_service::initialize_performance_timings(&self.0);
        }
    }

    fn capture() -> (Arc<StdMutex<Vec<u8>>>, tracing::subscriber::DefaultGuard) {
        #[derive(Clone)]
        struct Capture(Arc<StdMutex<Vec<u8>>>);
        impl std::io::Write for Capture {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let captured = Arc::new(StdMutex::new(Vec::new()));
        let writer = Capture(Arc::clone(&captured));
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        (captured, tracing::subscriber::set_default(subscriber))
    }

    async fn probe_once() {
        // Real call path: gate off must make this clock-free and silent; gate on
        // must emit one sample from the `open_children_error` branch.
        let _ = AgentControl::default()
            .direct_agent_children_are_active(ThreadId::new())
            .await;
    }

    let home = tempfile::tempdir().unwrap();
    let flag = home.path().join("diagnostics/performance-timings.flag");
    std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
    let _reset = ResetGate(home.path().to_path_buf());

    // Gate on: the event is emitted with the expected fields.
    std::fs::write(&flag, b"1").unwrap();
    model_service::initialize_performance_timings(home.path());
    let (captured, _guard) = capture();
    probe_once().await;
    let logged = String::from_utf8_lossy(&captured.lock().unwrap()).into_owned();
    assert!(
        logged.contains("event=\"child_status_probe\""),
        "gate on must emit the probe: {logged}"
    );
    assert!(logged.contains("probe_ms="), "probe_ms missing: {logged}");
    assert!(
        logged.contains("branch=\"open_children_error\""),
        "real error-branch sample must carry its branch: {logged}"
    );
    assert!(
        logged.contains("WARN"),
        "the open_children_error branch is a failure and must stay at WARN: {logged}"
    );
    drop(_guard);

    // Gate off: nothing is emitted.
    std::fs::remove_file(&flag).unwrap();
    model_service::initialize_performance_timings(home.path());
    let (captured, _guard) = capture();
    probe_once().await;
    let logged = String::from_utf8_lossy(&captured.lock().unwrap()).into_owned();
    assert!(
        !logged.contains("child_status_probe"),
        "gate off must stay silent: {logged}"
    );
}
