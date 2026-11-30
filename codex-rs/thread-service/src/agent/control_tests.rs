use super::*;
use crate::CodexThread;
use crate::PendingInputItem;
use crate::StateDbHandle;
use crate::ThreadService;
use crate::TurnContext;
use crate::agent::AgentMode;
use crate::agent::agent_status_from_event;
use crate::agent::external::opencode_reconnect_descriptor;
use crate::config::AgentRoleConfig;
use crate::config::Config;
use crate::config::ConfigBuilder;
use crate::state_db_bridge::init_state_db;
use assert_matches::assert_matches;
use codex_agent_runtime::ThreadIdleReason;
use codex_agent_runtime::ThreadPostTurnState;
use codex_context_manager::ContextualUserFragment;
use codex_context_manager::SubagentNotification;
use codex_features::Feature;
use codex_login::CodexAuth;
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
use protocol::protocol::InterAgentContentPart;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadLifecycleFinalStatus;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadLifecycleWaitReason;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::user_input::UserInput;
use state_api::DirectionalThreadSpawnEdgeStatus;
use state_api::ThreadGoalStatus as StateThreadGoalStatus;
use std::future::Future;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use tempfile::TempDir;
use thread_service_api::AgentDirectoryEntrySource;
use thread_service_api::AgentDirectoryListRequest;
use thread_service_api::AgentReferenceResolution;
use thread_service_api::AgentReferenceResolutionRequest;
use thread_service_api::AgentSubtreeDeleteOutcome;
use thread_service_api::ExternalThreadRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::ThreadRuntimeStatus;
use thread_store::LocalThreadStore;
use thread_store::LocalThreadStoreConfig;
use thread_store_api::ArchiveThreadParams;
use thread_store_api::CreateThreadParams;
use thread_store_api::LiveThreadFactory;
use thread_store_api::LiveThreadHandle;
use thread_store_api::ReadThreadParams;
use thread_store_api::ResumeThreadParams;
use thread_store_api::SharedLiveThread;
use thread_store_api::StoredThread;
use thread_store_api::StoredThreadHistory;
use thread_store_api::ThreadMetadataPatch;
use thread_store_api::ThreadStore;
use thread_store_api::ThreadStoreFuture;
use thread_store_api::ThreadStoreResult;
use tokio::time::Duration;
use tokio::time::sleep;
use tokio::time::timeout;
use toml::Value as TomlValue;

#[test]
fn external_reactivation_history_context_keeps_only_completed_model_facts() {
    let thread_id = ThreadId::new();
    let turn_id = "turn-before-restart".to_string();
    let history = vec![
        RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "old wrapped provider init must not replay".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.clone(),
            item: TurnItem::UserMessage(UserMessageItem::new(&[UserInput::Text {
                text: "durable user input".to_string(),
                text_elements: Vec::new(),
            }])),
            completed_at_ms: 1,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.clone(),
            item: TurnItem::InjectedContext(InjectedContextItem {
                id: "old-init".to_string(),
                injection_reason: None,
                kind: None,
                title: "Init Context".to_string(),
                preview: "must not replay".to_string(),
                sections: vec![InjectedContextSection {
                    id: None,
                    kind: "other".to_string(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Provider input".to_string(),
                    text: "old provider protocol must not replay".to_string(),
                    structured: None,
                }],
            }),
            completed_at_ms: 2,
        })),
        RolloutItem::EventMsg(EventMsg::ItemStarted(ItemStartedEvent {
            thread_id,
            turn_id: turn_id.clone(),
            item: TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                id: "in-flight-assistant".to_string(),
                content: vec![protocol::items::AgentMessageContent::Text {
                    text: "in-flight assistant output must not replay".to_string(),
                }],
                phase: None,
                memory_citation: None,
            }),
            started_at_ms: 3,
        })),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: turn_id.clone(),
            item: TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                id: "completed-assistant".to_string(),
                content: vec![
                    protocol::items::AgentMessageContent::Text {
                        text: "durable assistant ".to_string(),
                    },
                    protocol::items::AgentMessageContent::Text {
                        text: "output".to_string(),
                    },
                ],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 4,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "terminal error must not replay".to_string(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::ExternalToolCallCompleted(
            ExternalToolCallDisplayEvent {
                thread_id,
                turn_id,
                id: "tool-1".to_string(),
                tool: "list_external_agents".to_string(),
                arguments: serde_json::json!({}),
                status: ExternalToolCallStatus::Completed,
                output: Some(serde_json::json!({"agents": []})),
                lifecycle_at_ms: 3,
            },
        )),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-before-restart".to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ];

    let context = external_reactivation_history_context(&history);

    assert!(context.contains("durable user input"));
    assert!(context.contains("durable assistant output"));
    assert!(context.contains("list_external_agents"));
    assert!(!context.contains("old wrapped provider init must not replay"));
    assert!(!context.contains("old provider protocol must not replay"));
    assert!(!context.contains("in-flight assistant output must not replay"));
    assert!(!context.contains("terminal error must not replay"));
    assert!(!context.contains("turn_complete"));
}

#[test]
fn external_followup_message_content_rejects_image_ref_placeholder_in_message() {
    let parts = vec![InterAgentContentPart::Text {
        text: "please inspect [image: image-1]".to_string(),
    }];
    let err = external_followup_message_content(&parts)
        .expect_err("external text image placeholder should fail");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
            if message.contains("content: [{\"type\":\"image_ref\",\"attachment_id\":\"image-1\"}]")));
}

#[test]
fn external_followup_message_content_rejects_image_attachment_tag_in_text_part() {
    let parts = vec![InterAgentContentPart::Text {
        text: "look at <image attachment_id=\"image-1\">".to_string(),
    }];
    let err =
        external_followup_message_content(&parts).expect_err("external text image tag should fail");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
            if message.contains("content: [{\"type\":\"image_ref\",\"attachment_id\":\"image-1\"}]")));
}

#[test]
fn external_followup_message_content_rejects_structured_image_ref() {
    let parts = vec![InterAgentContentPart::ImageRef {
        attachment_id: "image-1".to_string(),
        image_url: None,
    }];
    let err = external_followup_message_content(&parts)
        .expect_err("external image_ref should fail closed");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
        if message.contains("does not support image_ref")));
}

#[test]
fn external_followup_message_content_rejects_mixed_text_and_image() {
    let parts = vec![
        InterAgentContentPart::Text {
            text: "please review".to_string(),
        },
        InterAgentContentPart::ImageRef {
            attachment_id: "image-1".to_string(),
            image_url: None,
        },
    ];
    let err = external_followup_message_content(&parts)
        .expect_err("mixed external image_ref should fail closed");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
        if message.contains("does not support image_ref")));
}

#[test]
fn external_followup_message_content_rejects_empty_content() {
    let err =
        external_followup_message_content(&[]).expect_err("empty structured content should fail");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
            if message.contains("requires non-empty structured content")));
}

#[test]
fn external_followup_task_args_reject_legacy_message_field() {
    let err: FunctionCallError =
        parse_external_arguments::<ExternalFollowupTaskArgs>(&serde_json::json!({
            "target": "worker",
            "message": "legacy text",
            "content": [{"type": "text", "text": "structured text"}],
        }))
        .expect_err("legacy message field should be rejected");

    assert!(matches!(err, FunctionCallError::RespondToModel(message)
            if message.contains("unknown field `message`")));
}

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

#[derive(Default)]
struct FailPersistLiveThreadFactory {
    inner: thread_store::DefaultLiveThreadFactory,
    discard_calls: Arc<AtomicUsize>,
    created_thread_ids: Arc<StdMutex<Vec<ThreadId>>>,
    rollout_path: Arc<StdMutex<Option<PathBuf>>>,
}

impl LiveThreadFactory for FailPersistLiveThreadFactory {
    fn create(
        &self,
        thread_store: Arc<dyn ThreadStore>,
        params: CreateThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<SharedLiveThread>> {
        self.created_thread_ids
            .lock()
            .expect("created thread ids lock")
            .push(params.thread_id);
        let discard_calls = Arc::clone(&self.discard_calls);
        let rollout_path = Arc::clone(&self.rollout_path);
        Box::pin(async move {
            let inner = thread_store::DefaultLiveThreadFactory
                .create(thread_store, params)
                .await?;
            Ok(Arc::new(FailPersistLiveThread {
                inner,
                discard_calls,
                rollout_path,
            }) as SharedLiveThread)
        })
    }

    fn resume(
        &self,
        thread_store: Arc<dyn ThreadStore>,
        params: ResumeThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<SharedLiveThread>> {
        self.inner.resume(thread_store, params)
    }
}

struct FailPersistLiveThread {
    inner: SharedLiveThread,
    discard_calls: Arc<AtomicUsize>,
    rollout_path: Arc<StdMutex<Option<PathBuf>>>,
}

impl LiveThreadHandle for FailPersistLiveThread {
    fn append_items<'a>(
        &'a self,
        items: &'a [RolloutItem],
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<()>> {
        self.inner.append_items(items)
    }

    fn persist(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            self.inner.persist().await?;
            Err(thread_store_api::ThreadStoreError::Internal {
                message: "injected external root persist failure".to_string(),
            })
        })
    }

    fn flush(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.flush()
    }

    fn shutdown(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.shutdown()
    }

    fn discard(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.discard_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.discard()
    }

    fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>> {
        self.inner.load_history(include_archived)
    }

    fn read_thread(
        &self,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        self.inner.read_thread(include_archived, include_history)
    }

    fn update_memory_mode(
        &self,
        mode: protocol::protocol::ThreadMemoryMode,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.update_memory_mode(mode, include_archived)
    }

    fn update_metadata(
        &self,
        patch: ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        self.inner.update_metadata(patch, include_archived)
    }

    fn set_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::ThreadTitleUpdate>> {
        self.inner.set_title_if_absent(title, include_archived)
    }

    fn local_rollout_path(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<PathBuf>>> {
        Box::pin(async {
            let path = self.inner.local_rollout_path().await?;
            *self.rollout_path.lock().expect("rollout path lock") = path.clone();
            Ok(path)
        })
    }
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
                CodexAuth::from_api_key("dummy"),
                config.model_provider.clone(),
                crate::test_support::model_provider_factory_for_tests(),
                config.codex_home.to_path_buf(),
                std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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

    async fn start_thread(&self) -> (ThreadId, Arc<CodexThread>) {
        let new_thread = self
            .manager
            .start_thread(self.config.clone())
            .await
            .expect("start thread");
        (new_thread.thread_id, new_thread.thread)
    }

    fn restarted_manager_and_control(&self) -> (ThreadService, AgentControl) {
        let manager = ThreadService::with_models_provider_home_and_state_for_tests(
            CodexAuth::from_api_key("dummy"),
            self.config.model_provider.clone(),
            crate::test_support::model_provider_factory_for_tests(),
            self.config.codex_home.to_path_buf(),
            std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
            self.state_db.clone(),
        );
        let control = manager.agent_control();
        (manager, control)
    }
}

#[tokio::test]
async fn external_root_persist_failure_discards_writer_and_leaves_no_ghost_thread() {
    let (home, config) = test_config().await;
    let factory = Arc::new(FailPersistLiveThreadFactory::default());
    let harness = AgentControlHarness::from_home_config_and_live_thread_factory(
        home,
        config,
        factory.clone(),
    )
    .await;
    let agent_path = AgentPath::try_from("/external_start_failure").expect("agent path");
    let result = harness
        .control
        .start_external_root_thread(
            ExternalSpawnConfig::from_config(&harness.config),
            SpawnAgentProvider::CodexCli,
            SessionSource::Exec,
            Some(AgentMetadata {
                agent_path: Some(agent_path.clone()),
                ..Default::default()
            }),
            Some(protocol::protocol::RootThreadMode::Chat),
        )
        .await;
    let err = match result {
        Ok(_) => panic!("injected persistence failure should abort root start"),
        Err(err) => err,
    };
    assert!(
        err.to_string()
            .contains("failed to persist external root thread")
    );

    let thread_id = factory
        .created_thread_ids
        .lock()
        .expect("created thread ids lock")
        .first()
        .copied()
        .expect("external root persistence should have been created");
    assert_eq!(factory.discard_calls.load(Ordering::SeqCst), 1);
    let rollout_path = factory
        .rollout_path
        .lock()
        .expect("rollout path lock")
        .clone()
        .expect("inner persist should materialize a local rollout path");
    assert!(
        !rollout_path.exists(),
        "failed external start must remove its materialized rollout file"
    );
    assert!(
        harness.control.external_agents.get(thread_id).is_none(),
        "failed external start must not register a live external run"
    );
    assert!(
        harness
            .state_db
            .as_ref()
            .expect("state db")
            .get_thread(thread_id)
            .await
            .expect("state lookup")
            .is_none(),
        "failed external start must not leave a SQLite thread row"
    );
    let replacement_reservation = harness
        .control
        .reserve_root_scope_agent_path(&agent_path)
        .expect("failed start must release its path reservation");
    drop(replacement_reservation);
}

async fn register_external_live_thread(
    harness: &AgentControlHarness,
    thread_id: ThreadId,
    agent_path: &str,
    status: AgentStatus,
) {
    let child_agent_path = AgentPath::try_from(agent_path).expect("agent path");
    let session_source = external_session_source_for(
        ThreadId::new(),
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(child_agent_path),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            thread_id,
            external_live_thread_snapshot(
                &external_config,
                thread_id,
                session_source,
                &agent_metadata,
            ),
            status,
        )
        .await;
}

async fn resume_agent_from_rollout_boxed(
    control: &AgentControl,
    config: Config,
    thread_id: ThreadId,
    session_source: SessionSource,
) -> CodexResult<ThreadId> {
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

fn external_root_run(
    config: &Config,
    thread_id: ThreadId,
    provider: SpawnAgentProvider,
) -> ExternalAgentRun {
    let mut spawn_config = ExternalSpawnConfig::from_config(config);
    spawn_config.model_provider_id = provider_label(provider).to_string();
    ExternalAgentRun {
        thread_id,
        parent_thread_id: thread_id,
        agent_path: AgentPath::root(),
        provider,
        depth: 0,
        spawn_config: Some(spawn_config),
        input_sink: None,
        live_thread: None,
        status: AgentStatus::Running,
        active_turn_id: None,
        last_task_message: None,
        abort_handle: None,
    }
}

fn named_external_root_run(
    config: &Config,
    thread_id: ThreadId,
    provider: SpawnAgentProvider,
    agent_path: &str,
) -> ExternalAgentRun {
    let mut run = external_root_run(config, thread_id, provider);
    run.agent_path = AgentPath::try_from(agent_path).expect("valid root agent path");
    run
}

async fn persist_external_child_for_restart(
    harness: &AgentControlHarness,
    root_thread_id: ThreadId,
    agent_path: &str,
    status: AgentStatus,
) -> (ThreadId, AgentPath) {
    persist_external_child_for_restart_with_provider(
        harness,
        root_thread_id,
        agent_path,
        SpawnAgentProvider::ClaudeCli,
        status,
    )
    .await
}

async fn persist_external_child_for_restart_with_provider(
    harness: &AgentControlHarness,
    root_thread_id: ThreadId,
    agent_path: &str,
    provider: SpawnAgentProvider,
    status: AgentStatus,
) -> (ThreadId, AgentPath) {
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from(agent_path).expect("agent path");
    let provider_id = provider_label(provider).to_string();
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_id.clone()),
    });
    let mut external_config = ExternalSpawnConfig::from_config(&harness.config);
    external_config.model_provider_id = provider_id.clone();
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_id),
        last_task_message: Some("persist me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &external_config,
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(live_thread.clone()),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("persist me".to_string()),
            abort_handle: None,
        });
    live_thread
        .persist()
        .await
        .expect("persist external thread metadata");
    harness
        .control
        .persist_external_terminal_status(external_thread_id, &status)
        .await;
    (external_thread_id, external_agent_path)
}

#[tokio::test]
async fn opencode_reconnect_descriptor_persists_to_session_meta_history() {
    let harness = AgentControlHarness::new().await;
    let thread_id = ThreadId::new();
    let mut external_config = ExternalSpawnConfig::from_config(&harness.config);
    external_config.model_provider_id = provider_label(SpawnAgentProvider::Opencode).to_string();
    let agent_metadata = AgentMetadata::default();
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &external_config,
            thread_id,
            SessionSource::Cli,
            ThreadSource::User,
            &agent_metadata,
        )
        .await
        .expect("create persisted external root");
    live_thread.persist().await.expect("persist session meta");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id,
            parent_thread_id: thread_id,
            agent_path: AgentPath::root(),
            provider: SpawnAgentProvider::Opencode,
            depth: 0,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: None,
            abort_handle: None,
        });

    let descriptor = opencode_reconnect_descriptor("opencode-session-123");
    harness
        .control
        .persist_external_reconnect_descriptor(thread_id, descriptor.clone())
        .await
        .expect("persist reconnect descriptor");

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read stored external thread");
    let history = stored.history.expect("history");
    let descriptors = history
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::SessionMeta(meta_line) => meta_line.meta.external_reconnect.clone(),
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(descriptors, vec![descriptor]);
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
                SubagentNotification::matches_text(text)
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

async fn no_subagent_notification(parent_thread: &Arc<CodexThread>) -> bool {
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

async fn persist_thread_for_tree_resume(thread: &Arc<CodexThread>, message: &str) {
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

async fn archive_thread_for_test(harness: &AgentControlHarness, thread_id: ThreadId) {
    let store = LocalThreadStore::new(
        LocalThreadStoreConfig::from_config(&harness.config),
        harness.state_db.clone(),
    );
    store
        .archive_thread(ArchiveThreadParams { thread_id })
        .await
        .expect("test thread should archive");
}

async fn delete_thread_metadata_for_test(harness: &AgentControlHarness, thread_id: ThreadId) {
    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    assert_eq!(
        state_db
            .delete_thread(thread_id)
            .await
            .expect("test thread metadata should delete"),
        1,
        "test should delete exactly one thread metadata row",
    );
}

async fn wait_for_live_thread_spawn_children(
    control: &AgentControl,
    parent_thread_id: ThreadId,
    expected_children: &[ThreadId],
) {
    let mut expected_children = expected_children.to_vec();
    expected_children.sort_by_key(std::string::ToString::to_string);

    timeout(Duration::from_secs(5), async {
        loop {
            let mut child_ids = control
                .open_thread_spawn_children(parent_thread_id)
                .await
                .expect("live child list should load")
                .into_iter()
                .map(|(thread_id, _)| thread_id)
                .collect::<Vec<_>>();
            child_ids.sort_by_key(std::string::ToString::to_string);
            if child_ids == expected_children {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("expected persisted child tree");
}

async fn emit_turn_complete(
    thread: &Arc<CodexThread>,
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

async fn emit_system_error(thread: &Arc<CodexThread>, message: &str) -> Arc<TurnContext> {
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

async fn emit_shutdown_complete(thread: &Arc<CodexThread>) -> Arc<TurnContext> {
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
async fn get_status_returns_external_agent_status_without_manager() {
    let control = AgentControl::default();
    let thread_id = ThreadId::new();
    control.external_agents.insert_running(ExternalAgentRun {
        thread_id,
        parent_thread_id: ThreadId::new(),
        agent_path: AgentPath::try_from("/root/external").expect("agent path"),
        provider: SpawnAgentProvider::CodexCli,
        depth: 1,
        spawn_config: None,
        input_sink: None,
        live_thread: None,
        status: AgentStatus::Running,
        active_turn_id: None,
        last_task_message: Some("do work".to_string()),
        abort_handle: None,
    });

    let got = control.get_status(thread_id).await;
    assert_eq!(got, AgentStatus::Running);
}

#[tokio::test]
async fn direct_agent_children_are_active_includes_external_runs() {
    let control = AgentControl::default();
    let parent_thread_id = ThreadId::new();
    control.external_agents.insert_running(ExternalAgentRun {
        thread_id: ThreadId::new(),
        parent_thread_id,
        agent_path: AgentPath::try_from("/root/external").expect("agent path"),
        provider: SpawnAgentProvider::ClaudeCli,
        depth: 1,
        spawn_config: None,
        input_sink: None,
        live_thread: None,
        status: AgentStatus::Running,
        active_turn_id: None,
        last_task_message: Some("do work".to_string()),
        abort_handle: None,
    });

    assert!(
        control
            .direct_agent_children_are_active(parent_thread_id)
            .await
    );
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
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id,
                    depth: 1,
                    agent_path: Some(path),
                    agent_nickname: None,
                    agent_role: Some("worker".to_string()),
                })),
            )
            .await
            .expect("child spawn should succeed");
        children.push(child_id);
    }
    children
}

/// Serial reference for the probe: resolve every open child in order and OR the
/// answers, exactly as the previous implementation did.
async fn serial_direct_children_active(control: &AgentControl, parent_thread_id: ThreadId) -> bool {
    let children = control
        .open_thread_spawn_children(parent_thread_id)
        .await
        .expect("open children");
    let mut any = false;
    for (thread_id, _) in children {
        if control.agent_thread_is_active(thread_id).await {
            any = true;
        }
    }
    any
}

#[tokio::test]
async fn direct_agent_children_are_active_matches_serial_when_all_children_are_final() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["a", "b", "c"]).await;
    for child_id in &child_ids {
        let child = harness
            .manager
            .get_thread(*child_id)
            .await
            .expect("child thread");
        emit_turn_complete(&child, "child done").await;
    }
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &child_ids).await;

    assert_eq!(
        serial_direct_children_active(&harness.control, root_thread_id).await,
        false,
        "all-finished children must not be active"
    );
    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        false,
        "bounded probe must agree with the serial scan"
    );
}

#[tokio::test]
async fn direct_agent_children_are_active_matches_serial_when_the_kth_child_is_active() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(8);
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["a", "b", "c", "d"]).await;
    // Finish all but the third child so the probe has to walk past two finished
    // children before it can short-circuit.
    for (index, child_id) in child_ids.iter().enumerate() {
        if index == 2 {
            continue;
        }
        let child = harness
            .manager
            .get_thread(*child_id)
            .await
            .expect("child thread");
        emit_turn_complete(&child, "child done").await;
    }
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &child_ids).await;

    assert_eq!(
        serial_direct_children_active(&harness.control, root_thread_id).await,
        true,
        "the running child keeps the parent waiting"
    );
    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        true,
        "bounded probe must agree with the serial scan"
    );
}

// The active-child probe must only consult live facts. A truly cold child —
// finished AND unloaded (not in the live threads map) with an unreadable
// rollout — must be treated as inactive, while a live-running sibling must keep
// the parent waiting. This proves the probe does not read a cold child's rollout.
#[tokio::test]
async fn direct_agent_children_are_active_ignores_cold_child_rollouts() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(8);
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["a", "b", "c"]).await;

    // Finish the first two children, persist their spawn edges, delete their
    // rollouts, then unload them so they are genuinely cold (get_thread fails).
    // The third child keeps running live.
    for child_id in child_ids.iter().take(2) {
        let child = harness
            .manager
            .get_thread(*child_id)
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
        if let Some(rollout_path) = child.rollout_path() {
            let _ = std::fs::remove_file(rollout_path);
        }
        // Unload so the probe sees status=None / thread_found=false (cold).
        assert!(
            harness.manager.remove_live_thread(*child_id).await,
            "finished child should unload"
        );
        assert!(
            !harness
                .manager
                .is_live_thread_loaded(*child_id)
                .await,
            "child must be cold (not live-loaded) for this test"
        );
    }
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &child_ids).await;

    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        true,
        "a live-running child must keep the parent waiting regardless of cold siblings' rollouts"
    );

    // Unload the last child too; now nothing is live-active, and the unreadable
    // cold rollouts must not flip the answer.
    let last_child = harness
        .manager
        .get_thread(child_ids[2])
        .await
        .expect("child thread");
    emit_turn_complete(&last_child, "child done").await;
    assert!(
        harness.manager.remove_live_thread(child_ids[2]).await,
        "last child should unload"
    );
    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        false,
        "cold finished children with unreadable rollouts must not be reported active"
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
async fn direct_agent_children_are_active_matches_serial_when_a_child_read_fails() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let child_ids = spawn_native_children(&harness, root_thread_id, &["a", "b"]).await;
    let mut rollouts = Vec::new();
    for child_id in &child_ids {
        let child = harness
            .manager
            .get_thread(*child_id)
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
        rollouts.push(child.rollout_path().expect("rollout path"));
    }
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &child_ids).await;
    // Make one child's rollout unreadable. A failed child read must not flip the
    // answer: it is treated as inactive, exactly as the serial scan does.
    std::fs::remove_file(&rollouts[0]).expect("remove child rollout");

    assert_eq!(
        serial_direct_children_active(&harness.control, root_thread_id).await,
        false
    );
    assert_eq!(
        harness
            .control
            .direct_agent_children_are_active(root_thread_id)
            .await,
        false,
        "bounded probe must agree with the serial scan"
    );
}

#[tokio::test]
async fn external_child_status_matches_full_read_for_completed_and_running() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (completed_id, _) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/done",
        AgentStatus::Completed(Some("finished".to_string())),
    )
    .await;
    let (running_id, _) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/running",
        AgentStatus::Running,
    )
    .await;

    // A fresh control has an empty external-run registry, so both children are
    // resolved from persistence: the finished one must come back from the tail
    // scan as Completed, and the running one keeps the pre-existing
    // "running external thread is interrupted" behavior.
    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    assert_eq!(
        restarted_control
            .persisted_final_agent_status(completed_id)
            .await,
        Some(AgentStatus::Completed(Some("finished".to_string()))),
    );
    assert_eq!(
        restarted_control
            .persisted_final_agent_status(running_id)
            .await,
        Some(AgentStatus::Interrupted),
    );
}

#[tokio::test]
async fn finished_external_child_status_does_not_read_the_whole_rollout() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (completed_id, _) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/done",
        AgentStatus::Completed(Some("finished".to_string())),
    )
    .await;
    let rollout_path = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: completed_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read external thread")
        .rollout_path
        .expect("external thread rollout path");

    // Corrupt the rollout well past the head with bytes that are not valid
    // UTF-8, and keep the decisive status event inside the last 256KiB. A full
    // history read fails on invalid UTF-8; the backward tail scan never reaches
    // the corrupt region because its first block already holds the status. The
    // padding also keeps the corrupt bytes out of the head that the ownership
    // check reads, so this exercises "no full read" rather than "head unreadable".
    let text = std::fs::read_to_string(&rollout_path).expect("read rollout text");
    let (head, rest) = text.split_once('\n').expect("rollout has a head line");
    // The backward tail scan's first block is 256KiB. Keep the decisive status
    // inside it so the scan stops before reaching the corrupt region.
    assert!(
        rest.len() < 256 * 1024,
        "the decisive status event must sit within the first tail block"
    );
    // Filler lines are valid UTF-8 but not valid rollout items; both readers
    // count them as parse errors and keep going, so they are inert padding.
    let filler: String = "not-a-rollout-item\n".repeat(40_000); // ~760KiB
    let mut corrupted = Vec::with_capacity(head.len() + filler.len() * 2 + rest.len() + 8);
    corrupted.extend_from_slice(head.as_bytes());
    corrupted.push(b'\n');
    corrupted.extend_from_slice(filler.as_bytes());
    corrupted.extend_from_slice(&[0xff, 0xfe, 0xff]);
    corrupted.extend_from_slice(filler.as_bytes());
    corrupted.extend_from_slice(rest.as_bytes());
    std::fs::write(&rollout_path, &corrupted).expect("write corrupted rollout");
    assert!(
        corrupted.len() > 512 * 1024,
        "fixture must be large enough that the corrupt region sits outside the tail block"
    );
    assert!(
        rollout::RolloutRecorder::load_rollout_snapshot(&rollout_path)
            .await
            .is_err(),
        "a full read must fail on the corrupted region"
    );

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    assert_eq!(
        restarted_control
            .persisted_final_agent_status(completed_id)
            .await,
        Some(AgentStatus::Completed(Some("finished".to_string()))),
        "finished external child must be read from the tail, not the full rollout"
    );
}

#[tokio::test]
async fn tail_status_is_rejected_when_the_rollout_head_belongs_to_another_thread() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (completed_id, _) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/done",
        AgentStatus::Completed(Some("finished".to_string())),
    )
    .await;
    let rollout_path = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: completed_id,
            include_archived: true,
            include_history: false,
        })
        .await
        .expect("read external thread")
        .rollout_path
        .expect("external thread rollout path");

    // Rewrite the head's `session_meta.id` to a foreign thread while keeping the
    // file name (and the trailing decisive Completed event) intact. This models
    // the compaction-write defect where SQLite still points at a rollout whose
    // head carries another thread's id: the file name matches, the contents do
    // not. The old full read rejected this via `load_verified_sqlite_history`;
    // the tail fast path must reject it too.
    let foreign_id = ThreadId::new();
    let text = std::fs::read_to_string(&rollout_path).expect("read rollout text");
    let mut lines = text.lines();
    let head = lines.next().expect("rollout head line");
    assert!(
        head.contains(&completed_id.to_string()),
        "head should carry the original thread id"
    );
    let foreign_head = head.replace(&completed_id.to_string(), &foreign_id.to_string());
    let mut rewritten = String::new();
    rewritten.push_str(&foreign_head);
    rewritten.push('\n');
    for line in lines {
        rewritten.push_str(line);
        rewritten.push('\n');
    }
    std::fs::write(&rollout_path, rewritten).expect("rewrite rollout head");

    // The tail scan still finds the trailing Completed event; ownership is what
    // must reject it.
    assert!(
        rollout::RolloutRecorder::load_last_agent_status_event(&rollout_path)
            .await
            .expect("tail scan")
            .is_some(),
        "the decisive status event must still be present at the tail"
    );

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let status = restarted_control
        .persisted_final_agent_status(completed_id)
        .await;
    // The fallback full read re-verifies ownership and finds a foreign head, so
    // it yields None rather than this child's (or the foreign) status.
    assert_eq!(
        status, None,
        "a rollout whose head belongs to another thread must not supply any status"
    );
}

#[tokio::test]
async fn list_agents_includes_external_runs_with_prefix_filter() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    let external_thread_id = ThreadId::new();
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Completed(Some("done".to_string())),
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });

    let agents = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, Some("external"))
        .await
        .expect("list agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].agent_name, "/root/external");
    assert_eq!(agents[0].agent_nickname.as_deref(), Some("codex_cli"));
    assert_eq!(agents[0].agent_role.as_deref(), Some("codex_cli"));
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string()))
    );
    let details = harness
        .control
        .read_agent(root_thread_id, &SessionSource::Exec, external_thread_id)
        .await
        .expect("read agent");
    assert_eq!(details.last_task_message.as_deref(), Some("do work"));
    assert_eq!(
        details.lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string()))
    );
}

#[tokio::test]
async fn root_external_list_agents_is_scoped_to_sender_root() {
    let harness = AgentControlHarness::new().await;
    let root_a = ThreadId::new();
    let root_b = ThreadId::new();
    let worker_a = ThreadId::new();
    let worker_b = ThreadId::new();
    for (thread_id, parent_thread_id, path, task) in [
        (root_a, root_a, "/root", "root A"),
        (root_b, root_b, "/root", "root B"),
        (worker_a, root_a, "/root/worker", "worker A"),
        (worker_b, root_b, "/root/worker", "worker B"),
    ] {
        harness
            .control
            .external_agents
            .insert_running(ExternalAgentRun {
                thread_id,
                parent_thread_id,
                agent_path: AgentPath::try_from(path).expect("agent path"),
                provider: SpawnAgentProvider::ClaudeCli,
                depth: if thread_id == parent_thread_id { 0 } else { 1 },
                spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
                input_sink: None,
                live_thread: None,
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: Some(task.to_string()),
                abort_handle: None,
            });
    }

    let agents = harness
        .control
        .list_agents(root_a, &SessionSource::Unknown, Some("worker"))
        .await
        .expect("list root scoped agents");

    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].agent_name, "/root/worker");
    let details = harness
        .control
        .read_agent(root_a, &SessionSource::Unknown, worker_a)
        .await
        .expect("read root scoped agent");
    assert_eq!(details.last_task_message.as_deref(), Some("worker A"));
    harness
        .control
        .read_agent(root_a, &SessionSource::Unknown, worker_b)
        .await
        .expect_err("thread id read should not cross root-scoped directories");
    let details = harness
        .control
        .read_agent(root_b, &SessionSource::Unknown, worker_b)
        .await
        .expect("read duplicate root scoped agent by thread id");
    assert_eq!(details.last_task_message.as_deref(), Some("worker B"));
}

#[tokio::test]
async fn root_external_followup_resolves_target_within_sender_scope() {
    let harness = AgentControlHarness::new().await;
    let root_a = ThreadId::new();
    let root_b = ThreadId::new();
    let worker_a = ThreadId::new();
    let worker_b = ThreadId::new();
    let (input_tx_a, mut input_rx_a) = tokio::sync::mpsc::unbounded_channel();
    let (input_tx_b, mut input_rx_b) = tokio::sync::mpsc::unbounded_channel();
    let worker_a_path = AgentPath::try_from("/root/worker").expect("agent path");
    let worker_a_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_a,
        depth: 1,
        agent_path: Some(worker_a_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_label(SpawnAgentProvider::ClaudeCli).to_string()),
    });
    let worker_a_config = ExternalSpawnConfig::from_config(&harness.config);
    let worker_a_metadata = AgentMetadata {
        agent_id: Some(worker_a),
        agent_path: Some(worker_a_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_label(SpawnAgentProvider::ClaudeCli).to_string()),
        counted: true,
        ..Default::default()
    };
    let worker_a_live_thread = harness
        .control
        .create_external_thread_persistence(
            &worker_a_config,
            worker_a,
            worker_a_source.clone(),
            ThreadSource::Subagent,
            &worker_a_metadata,
        )
        .await
        .expect("create worker A persisted thread");

    for (thread_id, parent_thread_id, path, input_sink) in [
        (root_a, root_a, "/root", None),
        (root_b, root_b, "/root", None),
        (
            worker_a,
            root_a,
            "/root/worker",
            Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx_a,
            )),
        ),
        (
            worker_b,
            root_b,
            "/root/worker",
            Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx_b,
            )),
        ),
    ] {
        harness
            .control
            .external_agents
            .insert_running(ExternalAgentRun {
                thread_id,
                parent_thread_id,
                agent_path: AgentPath::try_from(path).expect("agent path"),
                provider: SpawnAgentProvider::ClaudeCli,
                depth: if thread_id == parent_thread_id { 0 } else { 1 },
                spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
                input_sink,
                live_thread: (thread_id == worker_a).then(|| worker_a_live_thread.clone()),
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: None,
                abort_handle: None,
            });
    }

    let result = harness
        .control
        .dispatch_external_tool_call(
            root_a,
            ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": "worker",
                    "content": [{"type": "text", "text": "scoped hello"}]
                }),
            },
        )
        .await;

    assert!(result.ok, "followup failed: {:?}", result.error);
    assert!(
        input_rx_b.try_recv().is_err(),
        "worker B received the followup; relative target leaked across root scope"
    );
    let queued = input_rx_a.recv().await.expect("worker A input");
    assert_eq!(queued.content, "scoped hello");
    assert!(
        !queued
            .content
            .contains("Inter-agent communication received.")
    );

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: worker_a,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read worker A stored thread");
    let history = stored.history.expect("worker A history");
    assert!(
        history.items.iter().any(|item| matches!(
            item,
            RolloutItem::EventMsg(EventMsg::InterAgentCommunicationCompleted(event))
                if event.thread_id == worker_a
                    && event.communication.content == "scoped hello"
                    && event.communication.operation == InterAgentOperation::FollowupTask
        )),
        "external followup should persist a typed inter-agent display event"
    );
    assert!(
        !history.items.iter().any(|item| match item {
            RolloutItem::EventMsg(EventMsg::UserMessage(event)) => event
                .message
                .contains("Inter-agent communication received."),
            RolloutItem::EventMsg(EventMsg::AgentMessage(event)) => event
                .message
                .contains("Inter-agent communication received."),
            _ => false,
        }),
        "external followup must not persist provider-visible raw envelopes as ordinary messages"
    );
}

#[tokio::test]
async fn external_followup_and_list_use_global_absolute_agent_paths() {
    let harness = AgentControlHarness::new().await;
    let root_a = ThreadId::new();
    let root_b = ThreadId::new();
    let worker_a = ThreadId::new();
    let worker_b = ThreadId::new();
    let (input_tx_a, mut input_rx_a) = tokio::sync::mpsc::unbounded_channel();
    let (input_tx_b, mut input_rx_b) = tokio::sync::mpsc::unbounded_channel();

    for (thread_id, parent_thread_id, path, depth, input_sink, task) in [
        (root_a, root_a, "/project_a", 0, None, "project A"),
        (root_b, root_b, "/project_b", 0, None, "project B"),
        (
            worker_a,
            root_a,
            "/project_a/worker",
            1,
            Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx_a,
            )),
            "worker A",
        ),
        (
            worker_b,
            root_b,
            "/project_b/worker",
            1,
            Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx_b,
            )),
            "worker B",
        ),
    ] {
        let agent_path = AgentPath::try_from(path).expect("agent path");
        harness
            .control
            .state
            .register_agent_metadata(AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(agent_path.clone()),
                agent_nickname: Some(task.to_string()),
                agent_role: Some(provider_label(SpawnAgentProvider::ClaudeCli).to_string()),
                counted: true,
                ..Default::default()
            })
            .expect("register agent metadata");
        harness
            .control
            .external_agents
            .insert_running(ExternalAgentRun {
                thread_id,
                parent_thread_id,
                agent_path,
                provider: SpawnAgentProvider::ClaudeCli,
                depth,
                spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
                input_sink,
                live_thread: None,
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: Some(task.to_string()),
                abort_handle: None,
            });
    }

    let resolution = harness
        .control
        .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
            current_thread_id: worker_a,
            current_session_source: SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_a,
                depth: 1,
                agent_path: Some(AgentPath::try_from("/project_a/worker").unwrap()),
                agent_nickname: None,
                agent_role: None,
            }),
            agent_reference: "/project_b/worker".to_string(),
        })
        .await
        .expect("absolute path should resolve globally");
    assert_matches!(resolution, AgentReferenceResolution::Live { thread_id } if thread_id == worker_b);

    let relative_resolution = harness
        .control
        .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
            current_thread_id: root_a,
            current_session_source: SessionSource::Unknown,
            agent_reference: "worker".to_string(),
        })
        .await
        .expect("relative path should remain scoped to the current agent path");
    assert_matches!(
        relative_resolution,
        AgentReferenceResolution::Live { thread_id } if thread_id == worker_a
    );

    let agents = harness
        .control
        .list_agents(root_a, &SessionSource::Unknown, Some("/project_b"))
        .await
        .expect("absolute prefix should list the project B subtree");
    let agent_names = agents
        .iter()
        .map(|agent| agent.agent_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(agent_names, vec!["/project_b", "/project_b/worker"]);

    let result = harness
        .control
        .dispatch_external_tool_call(
            worker_a,
            ExternalToolCall {
                id: "global_followup".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": "/project_b/worker",
                    "content": [{"type": "text", "text": "global hello"}]
                }),
            },
        )
        .await;

    assert!(result.ok, "global followup failed: {:?}", result.error);
    let queued = input_rx_b.recv().await.expect("worker B input");
    assert_eq!(queued.content, "global hello");
    assert!(input_rx_a.try_recv().is_err());

    let err = harness
        .control
        .read_agent(
            worker_a,
            &SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_a,
                depth: 1,
                agent_path: Some(AgentPath::try_from("/project_a/worker").unwrap()),
                agent_nickname: None,
                agent_role: None,
            }),
            worker_b,
        )
        .await
        .expect_err("raw thread id read should not bypass reference visibility");
    assert_matches!(
        err,
        CodexErr::UnsupportedOperation(message)
            if message.contains("not visible from the current agent directory")
    );
}

#[tokio::test]
async fn persisted_root_level_native_agent_restores_as_root_thread() {
    let harness = AgentControlHarness::new().await;
    let project_a_path = AgentPath::try_from("/project_a").expect("project A path");
    let project_b_path = AgentPath::try_from("/project_b").expect("project B path");
    let start_root = |agent_path: AgentPath| crate::thread::StartThreadOptions {
        config: harness.config.clone(),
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

    let project_a = harness
        .manager
        .start_thread_with_options(start_root(project_a_path.clone()))
        .await
        .expect("project A root should start");
    let project_b = harness
        .manager
        .start_thread_with_options(start_root(project_b_path.clone()))
        .await
        .expect("project B root should start");

    persist_thread_for_tree_resume(&project_a.thread, "project A persisted").await;
    persist_thread_for_tree_resume(&project_b.thread, "project B persisted").await;
    emit_turn_complete(&project_b.thread, "project B done").await;
    project_b
        .thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("project B rollout should flush");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let read_thread_id = restarted_control
        .resolve_agent_reference_for_read(project_a.thread_id, &SessionSource::Exec, "/project_b")
        .await
        .expect("root-level persisted agent should resolve for read");
    assert_eq!(read_thread_id, project_b.thread_id);

    let listed_agents = restarted_control
        .list_agents(
            project_a.thread_id,
            &SessionSource::Exec,
            Some("/project_b"),
        )
        .await
        .expect("root-level persisted agent should be listed");
    assert_eq!(
        listed_agents
            .into_iter()
            .map(|agent| agent.agent_name)
            .collect::<Vec<_>>(),
        vec![project_b_path.to_string()]
    );

    let external_worker = ThreadId::new();
    restarted_control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_worker,
            parent_thread_id: project_a.thread_id,
            agent_path: AgentPath::try_from("/project_a/worker").expect("external worker path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("external worker".to_string()),
            abort_handle: None,
        });
    let read_result = restarted_control
        .dispatch_external_tool_call(
            external_worker,
            ExternalToolCall {
                id: "external_read_root".to_string(),
                tool: ExternalToolName::ReadExternalAgent,
                arguments: serde_json::json!({
                    "target": "/project_b"
                }),
            },
        )
        .await;
    assert!(
        read_result.ok,
        "external read failed: {:?}",
        read_result.error
    );
    assert_eq!(
        read_result
            .result
            .as_ref()
            .and_then(|result| result.get("agent"))
            .and_then(|agent| agent.get("agentName"))
            .and_then(serde_json::Value::as_str),
        Some(project_b_path.as_str()),
    );

    let resolved_thread_id = restarted_control
        .resolve_agent_reference(
            project_a.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            "/project_b",
        )
        .await
        .expect("root-level persisted agent should restore as a root thread");
    assert_eq!(resolved_thread_id, project_b.thread_id);
    assert_eq!(
        restarted_control
            .get_agent_metadata(project_b.thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(project_b_path.clone()),
        "root restore should register canonical metadata for followup_task"
    );

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    let child_ids = state_db
        .list_thread_spawn_children_with_status(
            project_b.thread_id,
            DirectionalThreadSpawnEdgeStatus::Open,
        )
        .await
        .expect("project B root should not gain spawn children");
    assert!(
        !child_ids.contains(&project_b.thread_id),
        "root restore must not persist a parent==child spawn edge",
    );

    let restored_project_b = restarted_manager
        .get_thread(project_b.thread_id)
        .await
        .expect("project B should be restored");
    let communication = InterAgentCommunication::new(
        project_a_path,
        project_b_path.clone(),
        Vec::new(),
        "hello restored project".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_trigger_turn(false);
    restarted_control
        .send_inter_agent_communication(project_b.thread_id, communication.clone())
        .await
        .expect("followup should route to restored root");
    timeout(Duration::from_secs(5), async {
        loop {
            if restored_project_b.codex.session.has_pending_input().await {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("restored root should receive followup pending input");
    assert_eq!(
        restored_project_b.codex.session.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[tokio::test]
async fn persisted_cwd_derived_root_resumes_by_thread_id_and_claims_its_live_path() {
    let harness = AgentControlHarness::new_with_cwd_name("Shared Project").await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let derived_path = AgentPath::try_from("/shared_project").expect("derived path");
    persist_thread_for_tree_resume(&root_thread, "cwd-derived root persisted").await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let fresh_error = match restarted_manager.start_thread(harness.config.clone()).await {
        Ok(_) => panic!("persisted cwd-derived owner should reject a replacement root"),
        Err(error) => error,
    };
    assert!(
        fresh_error
            .to_string()
            .contains("already belongs to persisted thread"),
        "unexpected error: {fresh_error}"
    );
    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("explicit thread-id resume should restore the cwd-derived owner");

    assert_eq!(
        restarted_control.state.agent_id_for_path(&derived_path),
        Some(root_thread_id)
    );
    assert_eq!(
        restarted_control
            .resolve_agent_reference(
                root_thread_id,
                &SessionSource::Exec,
                Some(harness.config.clone()),
                derived_path.as_str(),
            )
            .await
            .expect("derived path should resolve to the resumed owner"),
        root_thread_id
    );
}

#[tokio::test]
async fn ordinary_project_root_without_agent_path_is_listed_by_cwd_basename() {
    Box::pin(ordinary_project_root_without_agent_path_is_listed_by_cwd_basename_inner()).await;
}

async fn ordinary_project_root_without_agent_path_is_listed_by_cwd_basename_inner() {
    let harness = AgentControlHarness::new_with_cwd_name("MyCV").await;
    let expected_project_path = AgentPath::try_from("/mycv").expect("project path");
    let (project_thread_id, project_thread) = Box::pin(harness.start_thread()).await;

    let other_cwd = harness._home.path().join("Other Project");
    std::fs::create_dir_all(&other_cwd).expect("create other cwd");
    let mut other_config = harness.config.clone();
    other_config.cwd = other_cwd.try_into().expect("absolute cwd");
    let other_project = Box::pin(harness.manager.start_thread(other_config))
        .await
        .expect("other root should start");
    let other_project_cwd = other_project
        .thread
        .codex
        .session
        .get_config()
        .await
        .cwd
        .clone();

    persist_thread_for_tree_resume(&project_thread, "mycv persisted").await;
    emit_turn_complete(&project_thread, "mycv done").await;
    project_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("mycv rollout should flush");
    persist_thread_for_tree_resume(&other_project.thread, "other persisted").await;
    let sender_config = other_project
        .thread
        .codex
        .session
        .get_config()
        .await
        .as_ref()
        .clone();
    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    let expected_target_cwd = state_db
        .get_thread(project_thread_id)
        .await
        .expect("target thread metadata should load")
        .expect("target thread metadata should exist")
        .cwd;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let listed_agents = restarted_control
        .list_agents(other_project.thread_id, &SessionSource::Exec, Some("/mycv"))
        .await
        .expect("cwd-derived project root should be listed globally");
    assert_eq!(
        listed_agents
            .iter()
            .map(|agent| agent.agent_name.as_str())
            .collect::<Vec<_>>(),
        vec![expected_project_path.as_str()],
    );

    let read_thread_id = restarted_control
        .resolve_agent_reference_for_read(other_project.thread_id, &SessionSource::Exec, "/mycv")
        .await
        .expect("cwd-derived project root should resolve for read");
    assert_eq!(read_thread_id, project_thread_id);

    let resolved_thread_id = restarted_control
        .resolve_agent_reference(
            other_project.thread_id,
            &SessionSource::Exec,
            Some(sender_config),
            "/mycv",
        )
        .await
        .expect("cwd-derived project root should restore");
    assert_eq!(resolved_thread_id, project_thread_id);
    assert_eq!(
        restarted_control
            .get_agent_metadata(project_thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(expected_project_path.clone()),
        "root restore should register cwd-derived metadata",
    );

    let child_ids = state_db
        .list_thread_spawn_children_with_status(
            project_thread_id,
            DirectionalThreadSpawnEdgeStatus::Open,
        )
        .await
        .expect("project root should not gain spawn children");
    assert!(
        !child_ids.contains(&project_thread_id),
        "root restore must not persist a parent==child spawn edge",
    );

    let restored_project = restarted_manager
        .get_thread(project_thread_id)
        .await
        .expect("project should be restored");
    let restored_config = restored_project.codex.session.get_config().await;
    assert_eq!(
        restored_config.cwd.to_path_buf(),
        expected_target_cwd.clone(),
        "root restore should use the target project cwd, not the sender cwd",
    );
    assert!(
        restored_config
            .workspace_roots
            .iter()
            .any(|root| root.to_path_buf() == expected_target_cwd),
        "root restore should rebuild workspace roots for the target cwd",
    );
    assert!(
        !restored_config.workspace_roots.contains(&other_project_cwd),
        "root restore should not keep sender workspace roots",
    );
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/other_project").expect("other project path"),
        expected_project_path.clone(),
        Vec::new(),
        "hello cwd project".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_trigger_turn(false);
    restarted_control
        .send_inter_agent_communication(project_thread_id, communication.clone())
        .await
        .expect("followup should route to restored cwd-derived root");
    timeout(Duration::from_secs(5), async {
        loop {
            if restored_project.codex.session.has_pending_input().await {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("restored cwd-derived root should receive followup pending input");
    assert_eq!(
        restored_project.codex.session.get_pending_input().await,
        vec![PendingInputItem::from(communication)],
    );
}

#[test]
fn typed_chat_roots_with_shared_cwd_receive_distinct_persisted_chat_paths() {
    run_large_resume_test(legacy_user_roots_with_shared_cwd_test_body);
}

async fn legacy_user_roots_with_shared_cwd_test_body() {
    let harness = AgentControlHarness::new().await;
    let start_legacy_root = |path: &str| crate::thread::StartThreadOptions {
        config: harness.config.clone(),
        initial_history: InitialHistory::New,
        session_source: None,
        agent_metadata: Some(AgentMetadata {
            agent_path: Some(AgentPath::try_from(path).expect("legacy setup path")),
            ..Default::default()
        }),
        thread_source: Some(ThreadSource::User),
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        parent_trace: None,
        environments: Vec::new(),
    };
    let first = harness
        .manager
        .start_thread_with_options(start_legacy_root("/legacy_chat_first"))
        .await
        .expect("first legacy chat should start");
    let second = harness
        .manager
        .start_thread_with_options(start_legacy_root("/legacy_chat_second"))
        .await
        .expect("second legacy chat should start");
    for thread in [&first.thread, &second.thread] {
        persist_thread_for_tree_resume(thread, "legacy chat persisted").await;
        emit_turn_complete(thread, "legacy chat done").await;
        thread
            .update_thread_metadata(
                ThreadMetadataPatch {
                    agent_path: Some(None),
                    thread_source: Some(Some(ThreadSource::User)),
                    root_thread_mode: Some(protocol::protocol::RootThreadMode::Chat),
                    ..Default::default()
                },
                /*include_archived*/ false,
            )
            .await
            .expect("test should simulate a legacy chat without an agent path");
        thread
            .codex
            .session
            .flush_rollout()
            .await
            .expect("legacy chat rollout should flush");
    }

    let first_path = thread_service_api::chat_root_agent_path(first.thread_id);
    let second_path = thread_service_api::chat_root_agent_path(second.thread_id);
    assert_ne!(first_path, second_path);

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resolved_first = restarted_control
        .resolve_agent_reference(
            first.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            first_path.as_str(),
        )
        .await
        .expect("first legacy chat should resolve by its deterministic identity");
    let resolved_second = restarted_control
        .resolve_agent_reference(
            first.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            second_path.as_str(),
        )
        .await
        .expect("second legacy chat should resolve by its deterministic identity");
    assert_eq!(resolved_first, first.thread_id);
    assert_eq!(resolved_second, second.thread_id);

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    for (thread_id, expected_path) in [
        (first.thread_id, first_path.as_str()),
        (second.thread_id, second_path.as_str()),
    ] {
        assert_eq!(
            state_db
                .get_thread(thread_id)
                .await
                .expect("metadata should load")
                .expect("metadata should exist")
                .agent_path
                .as_deref(),
            Some(expected_path),
            "cold directory discovery should persist the deterministic identity"
        );
    }
}

/// The global agent-path scan must skip rows that already persisted a different
/// path. Those rows can never match `agent_path`
/// (`persisted_target_matches_agent_path` rejects any non-equal persisted path,
/// and the legacy-chat materialization only writes rows with no path), so
/// visiting them only pays the per-row availability and spawn-root queries.
///
/// The assertion is on the exact-path metadata reads the scan performs: with
/// the pre-filter, resolving one chat path out of three persisted threads reads
/// metadata for at most that one thread. Without it, every row is read.
#[test]
fn agent_path_scan_skips_rows_with_a_different_persisted_path() {
    run_large_resume_test(agent_path_scan_skips_rows_with_a_different_persisted_path_body);
}

async fn agent_path_scan_skips_rows_with_a_different_persisted_path_body() {
    let harness = AgentControlHarness::new().await;
    let mut threads = Vec::new();
    for name in ["/scan_skip_a", "/scan_skip_b", "/scan_skip_c"] {
        let started = harness
            .manager
            .start_thread_with_options(crate::thread::StartThreadOptions {
                config: harness.config.clone(),
                initial_history: InitialHistory::New,
                session_source: None,
                agent_metadata: Some(AgentMetadata {
                    agent_path: Some(AgentPath::try_from(name).expect("agent path")),
                    ..Default::default()
                }),
                thread_source: Some(ThreadSource::User),
                dynamic_tools: Vec::new(),
                persist_extended_history: false,
                metrics_service_name: None,
                parent_trace: None,
                environments: Vec::new(),
            })
            .await
            .expect("root should start");
        persist_thread_for_tree_resume(&started.thread, "scan target persisted").await;
        emit_turn_complete(&started.thread, "scan target done").await;
        started
            .thread
            .codex
            .session
            .flush_rollout()
            .await
            .expect("rollout should flush");
        threads.push((started.thread_id, name));
    }

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let target_path = AgentPath::try_from(threads[0].1).expect("target path");
    let visited_before = restarted_control.agent_path_scan_rows_visited();
    restarted_control
        .ensure_persisted_agent_path_materialization(&target_path, Some(threads[0].0))
        .await
        .expect("the owning thread must still pass the uniqueness check");
    let visited_after = restarted_control.agent_path_scan_rows_visited();
    let visited = visited_after - visited_before;
    // Exactly one row owns this path, so the pre-filter leaves at least that
    // row and fewer than all three (a future harness fixture may add a
    // path-less row). Both bounds matter: `>= 1` catches a pre-filter that also
    // skips the owner (which would silently make the uniqueness check a no-op),
    // and `< threads.len()` catches removal of the pre-filter.
    assert!(
        visited >= 1 && visited < threads.len(),
        "the owning row must be visited while rows with a different persisted path are skipped; \
         visited {visited} of {} rows",
        threads.len()
    );

    let conflicting_path = AgentPath::try_from(threads[1].1).expect("conflicting path");
    let error = restarted_control
        .ensure_persisted_agent_path_materialization(&conflicting_path, None)
        .await
        .expect_err("a different owner must still be reported");
    assert!(
        error
            .to_string()
            .contains("already belongs to persisted thread"),
        "unexpected error: {error}"
    );
}

#[test]
fn untyped_legacy_user_root_does_not_gain_a_generated_chat_path() {
    run_large_resume_test(untyped_legacy_user_root_does_not_gain_a_generated_chat_path_body);
}

async fn untyped_legacy_user_root_does_not_gain_a_generated_chat_path_body() {
    let harness = AgentControlHarness::new().await;
    let started = harness
        .manager
        .start_thread_with_options(crate::thread::StartThreadOptions {
            config: harness.config.clone(),
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: Some(AgentMetadata {
                agent_path: Some(
                    AgentPath::try_from("/legacy_untyped_root").expect("legacy setup path"),
                ),
                ..Default::default()
            }),
            thread_source: Some(ThreadSource::User),
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("legacy root should start");
    persist_thread_for_tree_resume(&started.thread, "legacy root persisted").await;
    emit_turn_complete(&started.thread, "legacy root done").await;
    started
        .thread
        .update_thread_metadata(
            ThreadMetadataPatch {
                agent_path: Some(None),
                thread_source: Some(Some(ThreadSource::User)),
                ..Default::default()
            },
            /*include_archived*/ false,
        )
        .await
        .expect("test should remove typed Chat facts");
    started
        .thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("legacy rollout should flush");

    let generated_path = thread_service_api::chat_root_agent_path(started.thread_id);
    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    restarted_control
        .resolve_agent_reference(
            started.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            generated_path.as_str(),
        )
        .await
        .expect_err("untyped legacy roots must not acquire generated Chat identity");

    let metadata = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available")
        .get_thread(started.thread_id)
        .await
        .expect("metadata should load")
        .expect("metadata should exist");
    assert_eq!(metadata.root_thread_mode, None);
    assert_eq!(metadata.agent_path, None);
}

#[tokio::test]
async fn root_external_close_resolves_live_target_through_directory() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let worker_thread_id = ThreadId::new();

    for (thread_id, parent_thread_id, path) in [
        (root_thread_id, root_thread_id, "/root"),
        (worker_thread_id, root_thread_id, "/root/worker"),
    ] {
        harness
            .control
            .external_agents
            .insert_running(ExternalAgentRun {
                thread_id,
                parent_thread_id,
                agent_path: AgentPath::try_from(path).expect("agent path"),
                provider: SpawnAgentProvider::ClaudeCli,
                depth: if thread_id == parent_thread_id { 0 } else { 1 },
                spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
                input_sink: None,
                live_thread: None,
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: None,
                abort_handle: None,
            });
    }

    let result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "close_worker".to_string(),
                tool: ExternalToolName::CloseExternalAgent,
                arguments: serde_json::json!({ "target": "worker" }),
            },
        )
        .await;

    assert!(result.ok, "close failed: {:?}", result.error);
    assert!(
        harness
            .control
            .external_agents
            .get(worker_thread_id)
            .is_none(),
        "closed external live target should be removed from live registry",
    );
}

#[tokio::test]
async fn root_external_tools_spawn_child_and_reject_invalid_targets() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    harness
        .control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            root_thread_id,
            SpawnAgentProvider::ClaudeCli,
        ));

    let native_spawn_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "spawn_native".to_string(),
                tool: ExternalToolName::SpawnExternalAgent,
                arguments: serde_json::json!({
                    "task_name": "native_worker",
                    "provider": "native",
                    "cwd": harness.config.cwd.display().to_string(),
                    "message": "work"
                }),
            },
        )
        .await;
    assert!(!native_spawn_result.ok);
    assert!(native_spawn_result.error.as_ref().is_some_and(|error| {
        error.code == "tool_error"
            && error
                .message
                .contains("spawn_external_agent requires an external provider")
    }));

    let spawn_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "spawn_1".to_string(),
                tool: ExternalToolName::SpawnExternalAgent,
                arguments: serde_json::json!({
                    "task_name": "worker",
                    "provider": "claude_cli",
                    "cwd": harness.config.cwd.display().to_string(),
                    "message": "work"
                }),
            },
        )
        .await;
    assert!(spawn_result.ok, "spawn failed: {:?}", spawn_result.error);
    let spawn_result_json = spawn_result.result.expect("spawn tool result");
    assert_eq!(spawn_result_json["task_name"], "/root/worker");
    assert_eq!(spawn_result_json["provider"], "claude_cli");

    let child_run = harness
        .control
        .external_agents
        .list()
        .into_iter()
        .find(|run| run.agent_path.to_string() == "/root/worker")
        .expect("spawned external child should be registered");
    assert_eq!(child_run.parent_thread_id, root_thread_id);
    assert_eq!(child_run.depth, 1);
    assert_eq!(child_run.provider, SpawnAgentProvider::ClaudeCli);
    assert_eq!(child_run.last_task_message.as_deref(), Some("work"));
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[child_run.thread_id])
        .await;

    let list_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "list_1".to_string(),
                tool: ExternalToolName::ListExternalAgents,
                arguments: serde_json::json!({ "path_prefix": "/root/worker" }),
            },
        )
        .await;
    assert!(list_result.ok, "list failed: {:?}", list_result.error);
    let agents = list_result.result.expect("list tool result")["agents"]
        .as_array()
        .expect("agents array")
        .clone();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0]["agentName"], "/root/worker");
    assert_eq!(agents[0]["agentNickname"], "claude_cli");
    assert_eq!(agents[0]["agentRole"], "claude_cli");

    let duplicate_spawn_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "spawn_duplicate".to_string(),
                tool: ExternalToolName::SpawnExternalAgent,
                arguments: serde_json::json!({
                    "task_name": "worker",
                    "provider": "claude_cli",
                    "cwd": harness.config.cwd.display().to_string(),
                    "message": "duplicate"
                }),
            },
        )
        .await;
    assert!(!duplicate_spawn_result.ok);
    assert!(duplicate_spawn_result.error.as_ref().is_some_and(|error| {
        error.code == "tool_error"
            && error
                .message
                .contains("agent path `/root/worker` already exists in external root scope")
    }));

    let _previous_status = harness
        .control
        .close_agent(child_run.thread_id)
        .await
        .expect("spawned external child should close");

    let followup_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "follow_1".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": "/root",
                    "content": [{"type": "text", "text": "again"}]
                }),
            },
        )
        .await;
    assert!(!followup_result.ok);
    assert!(
        followup_result
            .error
            .as_ref()
            .is_some_and(|error| error.code == "tool_error"
                && error.message.contains("cannot follow up to themselves"))
    );

    let close_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "close_1".to_string(),
                tool: ExternalToolName::CloseExternalAgent,
                arguments: serde_json::json!({ "target": "/root" }),
            },
        )
        .await;
    assert!(!close_result.ok);
    assert!(close_result.error.as_ref().is_some_and(
        |error| error.code == "tool_error" && error.message.contains("cannot close themselves")
    ));
}

#[tokio::test]
async fn named_root_external_tools_keep_root_sender_semantics() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    harness
        .control
        .external_agents
        .insert_running(named_external_root_run(
            &harness.config,
            root_thread_id,
            SpawnAgentProvider::ClaudeCli,
            "/foo_project",
        ));

    let spawn_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "spawn_named_root_child".to_string(),
                tool: ExternalToolName::SpawnExternalAgent,
                arguments: serde_json::json!({
                    "task_name": "worker",
                    "provider": "claude_cli",
                    "cwd": harness.config.cwd.display().to_string(),
                    "message": "work"
                }),
            },
        )
        .await;
    assert!(spawn_result.ok, "spawn failed: {:?}", spawn_result.error);
    let spawn_json = spawn_result.result.expect("spawn tool result");
    assert_eq!(spawn_json["task_name"], "/foo_project/worker");

    let list_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "list_named_root_child".to_string(),
                tool: ExternalToolName::ListExternalAgents,
                arguments: serde_json::json!({ "path_prefix": "/foo_project/worker" }),
            },
        )
        .await;
    assert!(list_result.ok, "list failed: {:?}", list_result.error);
    let agents = list_result.result.expect("list result")["agents"]
        .as_array()
        .expect("agents array")
        .clone();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0]["agentName"], "/foo_project/worker");

    let followup_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "follow_named_root_self".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": "/foo_project",
                    "content": [{"type": "text", "text": "again"}]
                }),
            },
        )
        .await;
    assert!(!followup_result.ok);
    assert!(
        followup_result
            .error
            .as_ref()
            .is_some_and(|error| error.code == "tool_error"
                && error.message.contains("cannot follow up to themselves"))
    );

    let close_result = harness
        .control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "close_named_root_self".to_string(),
                tool: ExternalToolName::CloseExternalAgent,
                arguments: serde_json::json!({ "target": "/foo_project" }),
            },
        )
        .await;
    assert!(!close_result.ok);
    assert!(close_result.error.as_ref().is_some_and(
        |error| error.code == "tool_error" && error.message.contains("cannot close themselves")
    ));
}

#[tokio::test]
async fn root_external_child_spawn_paths_are_scoped_per_root_thread() {
    let harness = AgentControlHarness::new().await;
    let root_a = ThreadId::new();
    let root_b = ThreadId::new();
    harness
        .control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            root_a,
            SpawnAgentProvider::ClaudeCli,
        ));
    harness
        .control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            root_b,
            SpawnAgentProvider::ClaudeCli,
        ));

    let spawn_worker = |root_thread_id| {
        harness.control.dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: format!("spawn_{root_thread_id}"),
                tool: ExternalToolName::SpawnExternalAgent,
                arguments: serde_json::json!({
                    "task_name": "worker",
                    "provider": "claude_cli",
                    "cwd": harness.config.cwd.display().to_string(),
                    "message": "work"
                }),
            },
        )
    };
    let spawn_a = spawn_worker(root_a).await;
    assert!(spawn_a.ok, "root A spawn failed: {:?}", spawn_a.error);
    let spawn_b = spawn_worker(root_b).await;
    assert!(spawn_b.ok, "root B spawn failed: {:?}", spawn_b.error);

    let child_a = harness
        .control
        .external_agents
        .list()
        .into_iter()
        .find(|run| run.parent_thread_id == root_a && run.agent_path.to_string() == "/root/worker")
        .expect("root A child should be registered");
    let child_b = harness
        .control
        .external_agents
        .list()
        .into_iter()
        .find(|run| run.parent_thread_id == root_b && run.agent_path.to_string() == "/root/worker")
        .expect("root B child should be registered");
    assert_ne!(child_a.thread_id, child_b.thread_id);
    wait_for_live_thread_spawn_children(&harness.control, root_a, &[child_a.thread_id]).await;
    wait_for_live_thread_spawn_children(&harness.control, root_b, &[child_b.thread_id]).await;

    for root_thread_id in [root_a, root_b] {
        let list_result = harness
            .control
            .dispatch_external_tool_call(
                root_thread_id,
                ExternalToolCall {
                    id: format!("list_{root_thread_id}"),
                    tool: ExternalToolName::ListExternalAgents,
                    arguments: serde_json::json!({ "path_prefix": "/root/worker" }),
                },
            )
            .await;
        assert!(
            list_result.ok,
            "root {root_thread_id} list failed: {:?}",
            list_result.error
        );
        let agents = list_result.result.expect("list tool result")["agents"]
            .as_array()
            .expect("agents array")
            .clone();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0]["agentName"], "/root/worker");
        assert_eq!(agents[0]["agentNickname"], "claude_cli");
    }

    harness
        .control
        .close_agent(child_a.thread_id)
        .await
        .expect("root A child should close");
    harness
        .control
        .close_agent(child_b.thread_id)
        .await
        .expect("root B child should close");
}

#[tokio::test]
async fn spawn_external_agent_rejects_native_provider_before_registration() {
    let harness = AgentControlHarness::new().await;
    let err = harness
        .control
        .spawn_external_agent_with_metadata(
            harness.config.clone(),
            SpawnAgentProvider::Native,
            "do work".to_string(),
            SessionSource::Exec,
            SpawnAgentOptions {
                environments: None,
                agent_mode: AgentMode::default(),
            },
        )
        .await
        .expect_err("native provider should fail before registration");

    assert!(
        err.to_string()
            .contains("native is not an external CLI provider")
    );
    assert!(harness.control.external_agents.list().is_empty());
}

#[tokio::test]
async fn spawn_external_agent_accepts_codex_provider_before_session_source_check() {
    let harness = AgentControlHarness::new().await;
    let err = harness
        .control
        .spawn_external_agent_with_metadata(
            harness.config.clone(),
            SpawnAgentProvider::CodexCli,
            "do work".to_string(),
            SessionSource::Exec,
            SpawnAgentOptions {
                environments: None,
                agent_mode: AgentMode::default(),
            },
        )
        .await
        .expect_err("invalid session source should still fail before registration");

    assert!(
        err.to_string()
            .contains("external agents must be spawned as thread-spawn subagents")
    );
    assert!(harness.control.external_agents.list().is_empty());
}

#[tokio::test]
async fn inspection_runtime_includes_external_live_records() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = external_session_source_for(
        root_thread_id,
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(child_agent_path),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let external_snapshot = external_live_thread_snapshot(
        &external_config,
        external_thread_id,
        session_source,
        &agent_metadata,
    );
    let expected_external_info = external_snapshot.info.clone();
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_snapshot,
            AgentStatus::Running,
        )
        .await;

    let (native_thread_id, _native_thread) = harness.start_thread().await;

    let live_thread_ids = harness.manager.list_live_thread_ids().await;
    assert!(live_thread_ids.contains(&external_thread_id));
    assert!(live_thread_ids.contains(&native_thread_id));
    let external_id_count = live_thread_ids
        .iter()
        .filter(|thread_id| **thread_id == external_thread_id)
        .count();
    assert_eq!(external_id_count, 1);

    assert!(
        harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert!(
        harness
            .manager
            .is_live_thread_loaded(native_thread_id)
            .await
    );
    assert!(!harness.manager.is_live_thread_loaded(ThreadId::new()).await);

    let external_info = harness
        .manager
        .live_thread_info(external_thread_id)
        .await
        .expect("external live info");
    assert_eq!(external_info, expected_external_info);
    harness
        .manager
        .live_thread_info(native_thread_id)
        .await
        .expect("native live info");
    assert!(matches!(
        harness.manager.live_thread_info(ThreadId::new()).await,
        Err(CodexErr::ThreadNotFound(_))
    ));
}

#[tokio::test]
async fn remove_live_thread_removes_external_live_record_visibility() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    register_external_live_thread(
        &harness,
        external_thread_id,
        "/root/external_remove",
        AgentStatus::Running,
    )
    .await;

    assert!(
        harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert!(harness.manager.remove_live_thread(external_thread_id).await);
    assert!(!harness.manager.remove_live_thread(external_thread_id).await);

    let live_thread_ids = harness.manager.list_live_thread_ids().await;
    assert!(!live_thread_ids.contains(&external_thread_id));
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert_matches!(
        harness.manager.live_thread_info(external_thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_matches!(
        harness
            .manager
            .live_thread_agent_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_matches!(
        harness
            .manager
            .live_thread_runtime_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_matches!(
        harness
            .manager
            .subscribe_live_thread_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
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
        Err(CodexErr::ThreadNotFound(id)) if id == native_thread_id
    );

    assert!(!harness.manager.remove_live_thread(ThreadId::new()).await);
}

#[tokio::test]
async fn remove_live_thread_removes_same_id_external_fallback() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, _native_thread) = harness.start_thread().await;
    register_external_live_thread(
        &harness,
        thread_id,
        "/root/external_remove_same_id",
        AgentStatus::Shutdown,
    )
    .await;

    assert!(harness.manager.remove_live_thread(thread_id).await);

    let live_thread_ids = harness.manager.list_live_thread_ids().await;
    assert!(!live_thread_ids.contains(&thread_id));
    assert!(!harness.manager.is_live_thread_loaded(thread_id).await);
    assert_matches!(
        harness.manager.live_thread_info(thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == thread_id
    );
    assert_matches!(
        harness.manager.live_thread_agent_status(thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == thread_id
    );
    assert_matches!(
        harness.manager.live_thread_runtime_status(thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == thread_id
    );
    assert_matches!(
        harness.manager.subscribe_live_thread_status(thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == thread_id
    );
}

#[tokio::test]
async fn runtime_status_maps_external_live_records_to_coarse_status() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let manager = harness
        .control
        .upgrade()
        .expect("manager should be available");

    let statuses = [
        (AgentStatus::PendingInit, ThreadRuntimeStatus::Active),
        (AgentStatus::Running, ThreadRuntimeStatus::Active),
        (AgentStatus::Interrupted, ThreadRuntimeStatus::Complete),
        (
            AgentStatus::Completed(Some("done".to_string())),
            ThreadRuntimeStatus::Complete,
        ),
        (
            AgentStatus::Errored("failed".to_string()),
            ThreadRuntimeStatus::Complete,
        ),
        (AgentStatus::Shutdown, ThreadRuntimeStatus::Complete),
        (AgentStatus::NotFound, ThreadRuntimeStatus::Complete),
    ];

    for (index, (agent_status, expected_runtime_status)) in statuses.into_iter().enumerate() {
        let external_thread_id = ThreadId::new();
        let child_agent_path =
            AgentPath::try_from(format!("/root/external_{index}")).expect("agent path");
        let session_source = external_session_source_for(
            root_thread_id,
            1,
            child_agent_path.clone(),
            SpawnAgentProvider::CodexCli,
        );
        let agent_metadata = AgentMetadata {
            agent_id: Some(external_thread_id),
            agent_path: Some(child_agent_path),
            agent_nickname: Some("codex_cli".to_string()),
            agent_role: Some("codex_cli".to_string()),
            counted: false,
            ..Default::default()
        };
        manager
            .register_external_live_thread_snapshot(
                external_thread_id,
                external_live_thread_snapshot(
                    &external_config,
                    external_thread_id,
                    session_source,
                    &agent_metadata,
                ),
                agent_status,
            )
            .await;

        let runtime_status = harness
            .manager
            .live_thread_runtime_status(external_thread_id)
            .await
            .expect("external runtime status");
        assert_eq!(runtime_status, expected_runtime_status);
    }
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
        Err(CodexErr::ThreadNotFound(_))
    ));
}

#[tokio::test]
async fn runtime_status_prefers_native_when_external_record_has_same_id() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, native_thread) = harness.start_thread().await;
    let expected_native_status = native_thread.runtime_thread_status().await;
    let child_agent_path = AgentPath::try_from("/root/external_same_id").expect("agent path");
    let session_source = external_session_source_for(
        ThreadId::new(),
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(child_agent_path),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            thread_id,
            external_live_thread_snapshot(
                &external_config,
                thread_id,
                session_source,
                &agent_metadata,
            ),
            AgentStatus::Shutdown,
        )
        .await;

    let runtime_status = harness
        .manager
        .live_thread_runtime_status(thread_id)
        .await
        .expect("native runtime status");
    assert_eq!(runtime_status, expected_native_status);
}

#[tokio::test]
async fn external_completion_after_close_does_not_notify_parent() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = external_session_source_for(
        root_thread_id,
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(child_agent_path.clone()),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .state
        .register_agent_metadata(agent_metadata.clone())
        .expect("register external agent metadata");
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_thread_id,
                session_source,
                &agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: child_agent_path.clone(),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });
    harness
        .control
        .close_agent(external_thread_id)
        .await
        .expect("close external agent");

    harness
        .control
        .complete_external_agent(
            external_thread_id,
            AgentStatus::Completed(Some("late".to_string())),
        )
        .await;

    assert!(!captured_child_completion(
        &harness.manager.captured_ops(),
        root_thread_id,
        &child_agent_path,
        &AgentPath::root()
    ));
    assert_eq!(
        harness.control.get_status(external_thread_id).await,
        AgentStatus::Shutdown
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert_matches!(
        harness
            .manager
            .live_thread_agent_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_matches!(
        harness
            .manager
            .live_thread_runtime_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_matches!(
        harness
            .manager
            .subscribe_live_thread_status(external_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
}

#[tokio::test]
async fn external_close_status_changed_event_carries_shutdown_payload() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/external_close_status").expect("agent path");
    let session_source = external_session_source_for(
        root_thread_id,
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(child_agent_path.clone()),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .state
        .register_agent_metadata(agent_metadata.clone())
        .expect("register external agent metadata");
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_thread_id,
                session_source.clone(),
                &agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: child_agent_path,
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });
    let mut thread_created_rx = harness.manager.subscribe_thread_created();

    harness
        .control
        .close_agent(external_thread_id)
        .await
        .expect("close external agent");

    let event = timeout(Duration::from_secs(1), thread_created_rx.recv())
        .await
        .expect("status changed event should arrive")
        .expect("status changed event");
    assert_eq!(event.thread_id(), external_thread_id);
    assert_matches!(
        event,
        thread_service_api::ThreadCreatedEvent::StatusChanged {
            thread_id,
            agent_status: Some(AgentStatus::Shutdown),
        } if thread_id == external_thread_id
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert_matches!(
        harness.manager.live_thread_info(external_thread_id).await,
        Err(CodexErr::ThreadNotFound(id)) if id == external_thread_id
    );
    assert_eq!(
        harness.control.get_status(external_thread_id).await,
        AgentStatus::NotFound
    );
    assert!(!harness.manager.remove_live_thread(external_thread_id).await);
}

#[tokio::test]
async fn external_completion_status_changed_event_carries_terminal_payload() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let child_agent_path =
        AgentPath::try_from("/root/external_complete_status").expect("agent path");
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: child_agent_path,
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });
    let mut thread_created_rx = harness.manager.subscribe_thread_created();
    let completed_status = AgentStatus::Completed(Some("done".to_string()));

    harness
        .control
        .complete_external_agent(external_thread_id, completed_status.clone())
        .await;

    let event = timeout(Duration::from_secs(1), thread_created_rx.recv())
        .await
        .expect("status changed event should arrive")
        .expect("status changed event");
    assert_eq!(event.thread_id(), external_thread_id);
    assert_matches!(
        event,
        thread_service_api::ThreadCreatedEvent::StatusChanged {
            thread_id,
            agent_status: Some(status),
        } if thread_id == external_thread_id && status == completed_status
    );
}

#[tokio::test]
async fn external_tool_call_lists_visible_agents() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });

    let result = harness
        .control
        .dispatch_external_tool_call(
            external_thread_id,
            ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::ListExternalAgents,
                arguments: serde_json::json!({ "path_prefix": "/root/external" }),
            },
        )
        .await;

    assert!(result.ok);
    let agents = result.result.expect("tool result")["agents"]
        .as_array()
        .expect("agents array")
        .clone();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0]["agentName"], "/root/external");
    assert_eq!(agents[0]["agentNickname"], "codex_cli");

    let read_result = harness
        .control
        .dispatch_external_tool_call(
            external_thread_id,
            ExternalToolCall {
                id: "read_1".to_string(),
                tool: ExternalToolName::ReadExternalAgent,
                arguments: serde_json::json!({ "target": "/root/external" }),
            },
        )
        .await;
    assert!(read_result.ok, "read failed: {:?}", read_result.error);
    let agent = &read_result.result.expect("read result")["agent"];
    assert_eq!(agent["agentName"], "/root/external");
    assert_eq!(agent["lastTaskMessage"], "do work");
}

#[tokio::test]
async fn external_tool_call_reads_persisted_external_agent_details() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    let persisted_thread_id = ThreadId::new();
    let persisted_path = AgentPath::try_from("/root/external").expect("agent path");
    let provider_id = provider_label(SpawnAgentProvider::CodexCli).to_string();
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(persisted_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_id.clone()),
    });
    let mut external_config = ExternalSpawnConfig::from_config(&harness.config);
    external_config.model_provider_id = provider_id.clone();
    let agent_metadata = AgentMetadata {
        agent_id: Some(persisted_thread_id),
        agent_path: Some(persisted_path),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some(provider_id),
        last_task_message: Some("persist me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &external_config,
            persisted_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(persisted_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    live_thread
        .persist()
        .await
        .expect("persist external thread metadata");
    harness
        .control
        .persist_external_terminal_status_to_live_thread(
            persisted_thread_id,
            None,
            &AgentStatus::Completed(Some("done".to_string())),
            Some(live_thread),
        )
        .await;

    let sender_thread_id = ThreadId::new();
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: sender_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/sender").expect("agent path"),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("inspect persisted".to_string()),
            abort_handle: None,
        });

    let result = harness
        .control
        .dispatch_external_tool_call(
            sender_thread_id,
            ExternalToolCall {
                id: "read_1".to_string(),
                tool: ExternalToolName::ReadExternalAgent,
                arguments: serde_json::json!({ "target": "/root/external" }),
            },
        )
        .await;

    assert!(result.ok, "read failed: {:?}", result.error);
    let agent = &result.result.expect("tool result")["agent"];
    assert_eq!(agent["agentName"], "/root/external");
    assert_eq!(agent["agentNickname"], "worker");
    assert_eq!(agent["agentRole"], "codex_cli");
    assert_eq!(agent["lastTaskMessage"], serde_json::Value::Null);
    assert_eq!(
        agent["lifecycleStatus"]["result"]["last_agent_message"],
        "done"
    );
}

#[tokio::test]
async fn external_tool_call_poll_external_event_wakes_for_inter_agent_input() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    harness.control.state.register_root_thread(root_thread_id);
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut run = ExternalAgentRun {
        thread_id: external_thread_id,
        parent_thread_id: root_thread_id,
        agent_path: external_agent_path.clone(),
        provider: SpawnAgentProvider::CodexCli,
        depth: 1,
        spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
        input_sink: Some(crate::agent::external::ExternalAgentInputSink::new(
            input_tx,
        )),
        live_thread: None,
        status: AgentStatus::Running,
        active_turn_id: None,
        last_task_message: Some("do work".to_string()),
        abort_handle: None,
    };
    let spawn_config = run.spawn_config.as_mut().expect("spawn config");
    spawn_config.default_wait_timeout_ms = 200;
    spawn_config.max_wait_timeout_ms = 200;
    harness.control.external_agents.insert_running(run);

    let control = harness.control.clone();
    let poll_task = tokio::spawn(async move {
        control
            .dispatch_external_tool_call(
                external_thread_id,
                ExternalToolCall {
                    id: "poll_1".to_string(),
                    tool: ExternalToolName::PollExternalEvent,
                    arguments: serde_json::json!({}),
                },
            )
            .await
    });
    sleep(Duration::from_millis(10)).await;

    harness
        .control
        .send_inter_agent_communication(
            external_thread_id,
            InterAgentCommunication::new(
                AgentPath::root(),
                external_agent_path,
                Vec::new(),
                "please continue".to_string(),
                InterAgentOperation::FollowupTask,
            )
            .with_thread_ids(root_thread_id, external_thread_id)
            .with_trigger_turn(true),
        )
        .await
        .expect("deliver external followup");

    let queued = input_rx.recv().await.expect("external input");
    assert_eq!(queued.content, "please continue");
    let result = poll_task.await.expect("poll task");
    assert!(result.ok, "poll failed: {:?}", result.error);
    let result_json = result.result.expect("poll result");
    assert_eq!(result_json["timedOut"], false);
    assert_eq!(result_json["sourceHint"], "inter_agent");
    assert_eq!(result_json["sourceCategory"], "subagent");
    assert!(result_json.get("event").is_none());
    assert!(result_json.get("events").is_none());
    assert_eq!(result_json["initialTimeoutMs"], 200);
    assert_eq!(result_json["currentTimeoutMs"], 200);
    assert_eq!(result_json["hardCapTimeoutMs"], 200);
}

#[tokio::test]
async fn external_tool_call_poll_external_event_wakes_for_root_user_input() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut run = external_root_run(
        &harness.config,
        external_thread_id,
        SpawnAgentProvider::CodexCli,
    );
    run.input_sink = Some(crate::agent::external::ExternalAgentInputSink::new(
        input_tx,
    ));
    let spawn_config = run.spawn_config.as_mut().expect("spawn config");
    spawn_config.default_wait_timeout_ms = 200;
    spawn_config.max_wait_timeout_ms = 200;
    harness.control.external_agents.insert_running(run);

    let control = harness.control.clone();
    let poll_task = tokio::spawn(async move {
        control
            .dispatch_external_tool_call(
                external_thread_id,
                ExternalToolCall {
                    id: "poll_1".to_string(),
                    tool: ExternalToolName::PollExternalEvent,
                    arguments: serde_json::json!({}),
                },
            )
            .await
    });
    sleep(Duration::from_millis(10)).await;

    let turn_id = harness
        .control
        .send_external_input(
            external_thread_id,
            thread_service_api::ExternalThreadInput {
                message: "continue root".to_string(),
                user_inputs: vec![],
            },
        )
        .await
        .expect("send external root input");

    let queued = input_rx.recv().await.expect("external input");
    assert_eq!(queued.turn_id.as_deref(), Some(turn_id.as_str()));
    assert_eq!(queued.content, "continue root");
    let result = poll_task.await.expect("poll task");
    assert!(result.ok, "poll failed: {:?}", result.error);
    let result_json = result.result.expect("poll result");
    assert_eq!(result_json["timedOut"], false);
    assert_eq!(result_json["sourceHint"], "user_input");
    assert_eq!(result_json["sourceCategory"], "user_input");
    assert!(result_json.get("event").is_none());
    assert!(result_json.get("events").is_none());
}

#[tokio::test]
async fn external_tool_call_poll_external_event_wakes_for_child_completion() {
    let harness = AgentControlHarness::new().await;
    let parent_thread_id = ThreadId::new();
    let child_thread_id = ThreadId::new();
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut parent_run = external_root_run(
        &harness.config,
        parent_thread_id,
        SpawnAgentProvider::CodexCli,
    );
    parent_run.input_sink = Some(crate::agent::external::ExternalAgentInputSink::new(
        input_tx,
    ));
    let spawn_config = parent_run.spawn_config.as_mut().expect("spawn config");
    spawn_config.default_wait_timeout_ms = 200;
    spawn_config.max_wait_timeout_ms = 200;
    harness.control.external_agents.insert_running(parent_run);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: child_thread_id,
            parent_thread_id,
            agent_path: AgentPath::try_from("/root/child").expect("agent path"),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("child work".to_string()),
            abort_handle: None,
        });

    let control = harness.control.clone();
    let poll_task = tokio::spawn(async move {
        control
            .dispatch_external_tool_call(
                parent_thread_id,
                ExternalToolCall {
                    id: "poll_1".to_string(),
                    tool: ExternalToolName::PollExternalEvent,
                    arguments: serde_json::json!({}),
                },
            )
            .await
    });
    sleep(Duration::from_millis(10)).await;

    harness
        .control
        .complete_external_agent(
            child_thread_id,
            AgentStatus::Completed(Some("done".to_string())),
        )
        .await;

    let queued = input_rx.recv().await.expect("external input");
    assert_eq!(queued.content, "done");
    let result = poll_task.await.expect("poll task");
    assert!(result.ok, "poll failed: {:?}", result.error);
    let result_json = result.result.expect("poll result");
    assert_eq!(result_json["timedOut"], false);
    assert_eq!(result_json["sourceHint"], "child_completion");
    assert_eq!(result_json["sourceCategory"], "subagent");
    assert!(result_json.get("event").is_none());
    assert!(result_json.get("events").is_none());
}

#[tokio::test]
async fn external_root_runtime_close_removes_live_root_and_persists_shutdown() {
    let harness = AgentControlHarness::new().await;
    let (native_thread_id, _native_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let root_external_control = harness.manager.root_external_agent_control_for_tests();
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(AgentPath::root()),
        agent_nickname: Some("claude_cli".to_string()),
        agent_role: Some("claude_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let live_thread = root_external_control
        .create_external_thread_persistence(
            &external_config,
            external_thread_id,
            SessionSource::Cli,
            ThreadSource::User,
            &agent_metadata,
        )
        .await
        .expect("create persisted external root");
    root_external_control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_thread_id,
                SessionSource::Cli,
                &agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    root_external_control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: external_thread_id,
            agent_path: AgentPath::root(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 0,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("root work".to_string()),
            abort_handle: None,
        });
    assert!(
        harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );

    let closed = ExternalThreadRuntime::close_external_thread(&harness.manager, external_thread_id)
        .await
        .expect("external root close should succeed");
    assert_eq!(closed, "");
    assert!(!harness.manager.has_external_root_thread(external_thread_id));
    assert_eq!(
        harness.control.get_status(external_thread_id).await,
        AgentStatus::NotFound
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_thread_id)
            .await
    );
    assert_ne!(
        harness.control.get_status(native_thread_id).await,
        AgentStatus::NotFound,
        "external root runtime close should not close native threads",
    );

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external root");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.thread_id == external_thread_id
                && event.status == protocol::protocol::ExternalTerminalStatus::Shutdown
    )));

    let missing_err =
        ExternalThreadRuntime::close_external_thread(&harness.manager, native_thread_id)
            .await
            .expect_err("native thread is not an external root");
    assert!(
        matches!(missing_err, CodexErr::ThreadNotFound(thread_id) if thread_id == native_thread_id)
    );
}

#[tokio::test]
async fn external_root_path_can_be_reused_after_close_removes_live_thread() {
    let harness = AgentControlHarness::new().await;
    let root_external_control = harness.manager.root_external_agent_control_for_tests();
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_path = AgentPath::try_from("/prac").expect("agent path");
    let other_agent_path = AgentPath::try_from("/other").expect("agent path");
    let agent_metadata = |thread_id, agent_path: AgentPath| AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(agent_path),
        agent_nickname: Some("prac".to_string()),
        agent_role: Some("claude_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let first_thread_id = ThreadId::new();
    let other_thread_id = ThreadId::new();

    root_external_control
        .reserve_root_scope_agent_path(&agent_path)
        .expect("first external root path reservation")
        .commit(agent_metadata(first_thread_id, agent_path.clone()))
        .expect("commit first external root path");
    root_external_control
        .reserve_root_scope_agent_path(&other_agent_path)
        .expect("other external root path reservation")
        .commit(agent_metadata(other_thread_id, other_agent_path.clone()))
        .expect("commit other external root path");
    root_external_control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            first_thread_id,
            external_live_thread_snapshot(
                &external_config,
                first_thread_id,
                SessionSource::Cli,
                &agent_metadata(first_thread_id, agent_path.clone()),
            ),
            AgentStatus::Running,
        )
        .await;
    root_external_control
        .external_agents
        .insert_running(named_external_root_run(
            &harness.config,
            first_thread_id,
            SpawnAgentProvider::ClaudeCli,
            "/prac",
        ));

    let duplicate = root_external_control.reserve_root_scope_agent_path(&agent_path);
    assert!(duplicate.is_err());

    ExternalThreadRuntime::close_external_thread(&harness.manager, first_thread_id)
        .await
        .expect("external root close should succeed");
    assert!(!harness.manager.is_live_thread_loaded(first_thread_id).await);

    root_external_control
        .reserve_root_scope_agent_path(&agent_path)
        .expect("external root path should be reusable after close")
        .commit(agent_metadata(ThreadId::new(), agent_path))
        .expect("commit reused external root path");

    let other_duplicate = root_external_control.reserve_root_scope_agent_path(&other_agent_path);
    assert!(other_duplicate.is_err());
}

#[tokio::test]
async fn named_live_external_root_accepts_root_input() {
    let harness = AgentControlHarness::new().await;
    let external_root_thread_id = ThreadId::new();
    let root_external_control = harness.manager.root_external_agent_control_for_tests();
    let (tx_input, mut rx_input) = tokio::sync::mpsc::unbounded_channel();
    let mut run = named_external_root_run(
        &harness.config,
        external_root_thread_id,
        SpawnAgentProvider::ClaudeCli,
        "/foo_project",
    );
    run.input_sink = Some(ExternalAgentInputSink::new(tx_input));
    root_external_control.external_agents.insert_running(run);

    let turn_id = root_external_control
        .send_external_input(
            external_root_thread_id,
            thread_service_api::ExternalThreadInput {
                message: "continue work".to_string(),
                user_inputs: vec![],
            },
        )
        .await
        .expect("named external root should accept root input");

    let received = rx_input.recv().await.expect("input should be delivered");
    assert_eq!(received.turn_id.as_deref(), Some(turn_id.as_str()));
    assert_eq!(received.content, "continue work");
    assert_eq!(
        root_external_control
            .external_agents
            .get(external_root_thread_id)
            .expect("run should remain registered")
            .active_turn_id
            .as_deref(),
        Some(turn_id.as_str())
    );
}

#[tokio::test]
async fn live_external_thread_facts_classifies_root_and_subagent_providers() {
    let harness = AgentControlHarness::new().await;
    let (native_thread_id, _) = harness.start_thread().await;
    let external_root_thread_id = ThreadId::new();
    let external_child_thread_id = ThreadId::new();
    let root_external_control = harness.manager.root_external_agent_control_for_tests();

    root_external_control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            external_root_thread_id,
            SpawnAgentProvider::Opencode,
        ));

    let mut child_run = external_root_run(
        &harness.config,
        external_child_thread_id,
        SpawnAgentProvider::ClaudeCli,
    );
    child_run.parent_thread_id = native_thread_id;
    child_run.agent_path = AgentPath::derive(None, "worker").expect("agent path");
    child_run.depth = 1;
    root_external_control
        .external_agents
        .insert_running(child_run);

    assert_eq!(
        ExternalThreadRuntime::live_external_thread_facts(
            &harness.manager,
            external_root_thread_id
        ),
        Some(thread_service_api::LiveExternalThreadFacts {
            thread_id: external_root_thread_id,
            provider: thread_service_api::ExternalRootThreadProvider::Opencode,
        })
    );
    assert_eq!(
        ExternalThreadRuntime::live_external_thread_facts(
            &harness.manager,
            external_child_thread_id
        ),
        Some(thread_service_api::LiveExternalThreadFacts {
            thread_id: external_child_thread_id,
            provider: thread_service_api::ExternalRootThreadProvider::ClaudeCli,
        })
    );
    assert_eq!(
        ExternalThreadRuntime::live_external_thread_facts(&harness.manager, native_thread_id),
        None
    );
    assert_eq!(
        harness
            .manager
            .external_thread_input_route(external_root_thread_id)
            .await
            .expect("live external root route should load"),
        thread_service_api::ExternalThreadInputRoute::LiveExternal {
            thread_id: external_root_thread_id,
            provider: thread_service_api::ExternalRootThreadProvider::Opencode,
        }
    );
    assert_eq!(
        harness
            .manager
            .external_thread_input_route(external_child_thread_id)
            .await
            .expect("external child route should load"),
        thread_service_api::ExternalThreadInputRoute::LiveExternal {
            thread_id: external_child_thread_id,
            provider: thread_service_api::ExternalRootThreadProvider::ClaudeCli,
        }
    );
    assert_eq!(
        harness
            .manager
            .external_thread_input_route(native_thread_id)
            .await
            .expect("native route should load"),
        thread_service_api::ExternalThreadInputRoute::NativeRequired
    );
}

#[tokio::test]
async fn shutdown_all_threads_bounded_closes_native_and_external_roots() {
    let harness = AgentControlHarness::new().await;
    let (native_thread_id, native_thread) = harness.start_thread().await;
    let external_root_thread_id = ThreadId::new();
    let external_child_thread_id = ThreadId::new();
    let root_external_control = harness.manager.root_external_agent_control_for_tests();
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let root_agent_metadata = AgentMetadata {
        agent_id: Some(external_root_thread_id),
        agent_path: Some(AgentPath::root()),
        agent_nickname: Some("claude_cli".to_string()),
        agent_role: Some("claude_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let live_thread = root_external_control
        .create_external_thread_persistence(
            &external_config,
            external_root_thread_id,
            SessionSource::Cli,
            ThreadSource::User,
            &root_agent_metadata,
        )
        .await
        .expect("create persisted external root");
    root_external_control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_root_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_root_thread_id,
                SessionSource::Cli,
                &root_agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    root_external_control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_root_thread_id,
            parent_thread_id: external_root_thread_id,
            agent_path: AgentPath::root(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 0,
            spawn_config: Some(external_config.clone()),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("root work".to_string()),
            abort_handle: None,
        });
    let child_agent_control = native_thread.codex.session.services.agent_control.clone();
    let child_agent_path = AgentPath::try_from("/root/external_child").expect("agent path");
    let child_session_source = external_session_source_for(
        native_thread_id,
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::ClaudeCli,
    );
    let child_agent_metadata = AgentMetadata {
        agent_id: Some(external_child_thread_id),
        agent_path: Some(child_agent_path.clone()),
        agent_nickname: Some("claude_cli".to_string()),
        agent_role: Some("claude_cli".to_string()),
        counted: true,
        ..Default::default()
    };
    let child_live_thread = child_agent_control
        .create_external_thread_persistence(
            &external_config,
            external_child_thread_id,
            child_session_source.clone(),
            ThreadSource::Subagent,
            &child_agent_metadata,
        )
        .await
        .expect("create persisted external child");
    child_agent_control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_child_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_child_thread_id,
                child_session_source.clone(),
                &child_agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    child_agent_control
        .persist_thread_spawn_edge_for_source(external_child_thread_id, Some(&child_session_source))
        .await
        .expect("persist external child thread spawn edge");
    child_agent_control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_child_thread_id,
            parent_thread_id: native_thread_id,
            agent_path: child_agent_path,
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(child_live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("child work".to_string()),
            abort_handle: None,
        });

    let report = harness
        .manager
        .shutdown_all_threads_bounded(Duration::from_secs(10))
        .await;
    let mut expected_completed = vec![
        native_thread_id,
        external_child_thread_id,
        external_root_thread_id,
    ];
    expected_completed.sort_by_key(std::string::ToString::to_string);
    assert_eq!(report.completed, expected_completed);
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    assert!(harness.manager.list_thread_ids().await.is_empty());
    assert!(
        !harness
            .manager
            .has_external_root_thread(external_root_thread_id)
    );
    assert!(
        child_agent_control
            .external_agents
            .get(external_child_thread_id)
            .is_none()
    );
    assert_eq!(
        harness.control.get_status(external_root_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(external_child_thread_id).await,
        AgentStatus::NotFound
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_root_thread_id)
            .await
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_child_thread_id)
            .await
    );
    let state_db = harness.state_db.as_ref().expect("state db");
    let open_descendants = state_db
        .list_thread_spawn_descendants_with_status(
            native_thread_id,
            DirectionalThreadSpawnEdgeStatus::Open,
        )
        .await
        .expect("list open descendants");
    assert!(
        open_descendants.contains(&external_child_thread_id),
        "shutdown-all should not convert external child edge to explicit Closed",
    );
    let closed_descendants = state_db
        .list_thread_spawn_descendants_with_status(
            native_thread_id,
            DirectionalThreadSpawnEdgeStatus::Closed,
        )
        .await
        .expect("list closed descendants");
    assert!(!closed_descendants.contains(&external_child_thread_id));

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_root_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external root");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.thread_id == external_root_thread_id
                && event.status == protocol::protocol::ExternalTerminalStatus::Shutdown
    )));
    let stored_child = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_child_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external child");
    let child_items = stored_child.history.expect("history").items;
    assert!(child_items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.thread_id == external_child_thread_id
                && event.status == protocol::protocol::ExternalTerminalStatus::Shutdown
    )));
}

#[tokio::test]
async fn runtime_teardown_of_external_root_does_not_persist_shutdown() {
    let harness = AgentControlHarness::new().await;
    let external_root_thread_id = ThreadId::new();
    let root_external_control = harness.manager.root_external_agent_control_for_tests();
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let root_agent_metadata = AgentMetadata {
        agent_id: Some(external_root_thread_id),
        agent_path: Some(AgentPath::root()),
        agent_nickname: Some("claude_cli".to_string()),
        agent_role: Some("claude_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let live_thread = root_external_control
        .create_external_thread_persistence(
            &external_config,
            external_root_thread_id,
            SessionSource::Cli,
            ThreadSource::User,
            &root_agent_metadata,
        )
        .await
        .expect("create persisted external root");
    live_thread.persist().await.expect("persist external root");
    root_external_control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_root_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_root_thread_id,
                SessionSource::Cli,
                &root_agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    root_external_control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_root_thread_id,
            parent_thread_id: external_root_thread_id,
            agent_path: AgentPath::root(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 0,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("root work".to_string()),
            abort_handle: None,
        });

    let report = harness
        .manager
        .shutdown_all_threads_for_runtime_teardown_bounded(Duration::from_secs(10))
        .await;
    assert_eq!(report.completed, vec![external_root_thread_id]);
    assert!(report.submit_failed.is_empty());
    assert!(report.timed_out.is_empty());
    assert!(
        !harness
            .manager
            .has_external_root_thread(external_root_thread_id)
    );
    assert!(
        !harness
            .manager
            .is_live_thread_loaded(external_root_thread_id)
            .await
    );

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_root_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external root");
    let items = stored.history.expect("history").items;
    assert!(!items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.thread_id == external_root_thread_id
                && event.status == protocol::protocol::ExternalTerminalStatus::Shutdown
    )));
}

#[tokio::test]
async fn external_tool_call_poll_external_event_times_out_without_event() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut run = external_root_run(
        &harness.config,
        external_thread_id,
        SpawnAgentProvider::CodexCli,
    );
    let spawn_config = run.spawn_config.as_mut().expect("spawn config");
    spawn_config.default_wait_timeout_ms = 5;
    spawn_config.max_wait_timeout_ms = 5;
    harness.control.external_agents.insert_running(run);

    let result = harness
        .control
        .dispatch_external_tool_call(
            external_thread_id,
            ExternalToolCall {
                id: "poll_1".to_string(),
                tool: ExternalToolName::PollExternalEvent,
                arguments: serde_json::json!({}),
            },
        )
        .await;

    assert!(result.ok, "poll failed: {:?}", result.error);
    let result_json = result.result.expect("poll result");
    assert_eq!(result_json["timedOut"], true);
    assert_eq!(result_json["sourceHint"], serde_json::Value::Null);
    assert_eq!(result_json["sourceCategory"], serde_json::Value::Null);
    assert!(result_json.get("event").is_none());
    assert!(result_json.get("events").is_none());
    assert_eq!(result_json["initialTimeoutMs"], 5);
    assert_eq!(result_json["currentTimeoutMs"], 5);
    assert_eq!(result_json["hardCapTimeoutMs"], 5);
}

#[tokio::test]
async fn external_tool_call_malformed_arguments_returns_bounded_error() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });

    let result = harness
        .control
        .dispatch_external_tool_call(
            external_thread_id,
            ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({ "target": "/root/native" }),
            },
        )
        .await;

    assert!(!result.ok);
    let error = result.error.expect("tool error");
    assert_eq!(error.code, "tool_error");
    assert!(
        error
            .message
            .contains("failed to parse external tool arguments")
    );
}

#[tokio::test]
async fn external_tool_call_followup_image_ref_fails_without_marker_delivery() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    let (native_thread_id, _native_thread) = harness.start_thread().await;
    let native_agent_path = AgentPath::try_from("/root/native").expect("agent path");
    harness
        .control
        .state
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(native_thread_id),
            agent_path: Some(native_agent_path.clone()),
            counted: false,
            ..Default::default()
        })
        .expect("register native agent metadata");
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("do work".to_string()),
            abort_handle: None,
        });

    let result = harness
        .control
        .dispatch_external_tool_call(
            external_thread_id,
            ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": "/root/native",
                    "content": [
                        {"type": "text", "text": "please review"},
                        {"type": "image_ref", "attachment_id": "image-1"}
                    ]
                }),
            },
        )
        .await;

    assert!(!result.ok);
    assert!(
        result
            .error
            .as_ref()
            .is_some_and(|error| error.message.contains("does not support image_ref"))
    );
    let captured = harness.manager.captured_ops();
    assert!(!captured.iter().any(|(thread_id, op)| {
        *thread_id == native_thread_id
            && matches!(
                op,
                Op::InterAgentCommunication { communication }
                    if communication.content.contains("[image:image-1]")
            )
    }));
}

#[tokio::test]
async fn followup_to_external_agent_enters_external_input_queue() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    harness.control.state.register_root_thread(root_thread_id);
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx,
            )),
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("initial".to_string()),
            abort_handle: None,
        });

    harness
        .control
        .send_inter_agent_communication(
            external_thread_id,
            InterAgentCommunication::new(
                AgentPath::root(),
                external_agent_path,
                Vec::new(),
                "please continue".to_string(),
                InterAgentOperation::FollowupTask,
            )
            .with_thread_ids(root_thread_id, external_thread_id)
            .with_trigger_turn(true),
        )
        .await
        .expect("deliver external followup");

    let queued = input_rx.recv().await.expect("external input");
    assert_eq!(queued.turn_id, None);
    assert_eq!(queued.content, "please continue");
    assert_eq!(
        harness
            .control
            .external_agents
            .get(external_thread_id)
            .expect("external run")
            .last_task_message
            .as_deref(),
        Some("please continue")
    );
}

#[tokio::test]
async fn root_external_input_records_turn_id_and_rejects_parallel_turn() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: external_thread_id,
            agent_path: AgentPath::root(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 0,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: Some(crate::agent::external::ExternalAgentInputSink::new(
                input_tx,
            )),
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: None,
            abort_handle: None,
        });

    let turn_id = harness
        .control
        .send_external_input(
            external_thread_id,
            thread_service_api::ExternalThreadInput {
                message: "first".to_string(),
                user_inputs: vec![],
            },
        )
        .await
        .expect("send first root input");
    let queued = input_rx.recv().await.expect("root external input");
    assert_eq!(queued.turn_id.as_deref(), Some(turn_id.as_str()));
    assert_eq!(queued.content, "first");

    let error = harness
        .control
        .send_external_input(
            external_thread_id,
            thread_service_api::ExternalThreadInput {
                message: "second".to_string(),
                user_inputs: vec![],
            },
        )
        .await
        .expect_err("parallel root turn rejected");
    assert!(matches!(
        error,
        CodexErr::UnsupportedOperation(message)
            if message == "external thread already has an active turn"
    ));
}

struct FakeExternalStream {
    input_sink: crate::agent::external::ExternalInputSink,
    input_rx: async_channel::Receiver<String>,
    events: VecDeque<crate::agent::external::ExternalProcessEvent>,
}

impl FakeExternalStream {
    fn new(events: Vec<crate::agent::external::ExternalProcessEvent>) -> Self {
        let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
        let (record_tx, record_rx) = async_channel::unbounded();
        tokio::spawn(async move {
            while let Some(input) = input_rx.recv().await {
                let _ = record_tx.send(input).await;
            }
        });
        Self {
            input_sink: crate::agent::external::ExternalInputSink::new(input_tx),
            input_rx: record_rx,
            events: events.into(),
        }
    }

    async fn next_input(&self) -> String {
        self.input_rx.recv().await.expect("provider input")
    }
}

impl crate::agent::external::ExternalProviderSession for FakeExternalStream {
    fn input_sink(&self) -> crate::agent::external::ExternalInputSink {
        self.input_sink.clone()
    }

    fn next_event<'a>(
        &'a mut self,
    ) -> futures::future::BoxFuture<'a, Result<crate::agent::external::ExternalProcessEvent, String>>
    {
        Box::pin(async move {
            self.events
                .pop_front()
                .ok_or_else(|| "fake stream exhausted".to_string())
        })
    }
}

struct ClosedInputExternalStream {
    input_sink: crate::agent::external::ExternalInputSink,
}

impl ClosedInputExternalStream {
    fn new() -> Self {
        let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
        drop(input_rx);
        Self {
            input_sink: crate::agent::external::ExternalInputSink::new(input_tx),
        }
    }
}

impl crate::agent::external::ExternalProviderSession for ClosedInputExternalStream {
    fn input_sink(&self) -> crate::agent::external::ExternalInputSink {
        self.input_sink.clone()
    }

    fn next_event<'a>(
        &'a mut self,
    ) -> futures::future::BoxFuture<'a, Result<crate::agent::external::ExternalProcessEvent, String>>
    {
        Box::pin(std::future::pending())
    }
}

#[tokio::test]
async fn external_stream_loop_writes_tool_result_to_same_process() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("inspect agents".to_string()),
            abort_handle: None,
        });
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::ToolCall(ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::ListExternalAgents,
                arguments: serde_json::json!({ "path_prefix": "/root/external" }),
            }),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("done after result".to_string()),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("inspect agents".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Completed(Some("done after result".to_string()))
    );
    let initial = stream.next_input().await;
    assert!(initial.contains("external-agent JSON protocol"));
    let result = stream.next_input().await;
    assert!(result.contains("external_tool_result"));
    assert!(result.contains("\"agents\""));
    assert!(result.contains("/root/external"));
}

#[tokio::test]
async fn external_stream_loop_without_initial_message_does_not_prompt_provider() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut stream =
        FakeExternalStream::new(vec![crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("idle complete".to_string()),
        )]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(external_thread_id, None, input_rx, &mut stream)
        .await;

    assert_eq!(
        status,
        AgentStatus::Completed(Some("idle complete".to_string()))
    );
    assert!(stream.input_rx.try_recv().is_err());
}

#[tokio::test]
async fn external_persistence_can_store_root_metadata_without_agent_path() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut external_config = ExternalSpawnConfig::from_config(&harness.config);
    external_config.model_provider_id = "claude_cli".to_string();

    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &external_config,
            external_thread_id,
            SessionSource::Unknown,
            ThreadSource::User,
            &AgentMetadata::default(),
        )
        .await
        .expect("create persisted root external thread");
    live_thread
        .append_items(&[RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "metadata probe".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))])
        .await
        .expect("append root external rollout item");
    live_thread
        .persist()
        .await
        .expect("persist root external thread");
    let stored = live_thread
        .read_thread(
            /*include_archived*/ true, /*include_history*/ false,
        )
        .await
        .expect("read stored root external thread");

    assert_eq!(stored.model_provider, "claude_cli");
    assert_eq!(stored.agent_path, None);
    assert_eq!(stored.agent_role, None);
}

#[tokio::test]
async fn external_stream_loop_persists_and_broadcasts_raw_initial_task() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let initial_task = "inspect the workspace";
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some(initial_task.to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    let run = ExternalAgentRun {
        thread_id: external_thread_id,
        parent_thread_id: root_thread_id,
        agent_path: external_agent_path,
        provider: SpawnAgentProvider::ClaudeCli,
        depth: 1,
        spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
        input_sink: None,
        live_thread: Some(live_thread),
        status: AgentStatus::Running,
        active_turn_id: None,
        last_task_message: Some(initial_task.to_string()),
        abort_handle: None,
    };
    let expected_context_prompt =
        crate::agent::external::external_agent_context_prompt_for_run(initial_task, &run);
    harness.control.external_agents.insert_running(run);
    let mut thread_created_rx = harness.manager.subscribe_thread_created();
    let mut stream =
        FakeExternalStream::new(vec![crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("finished".to_string()),
        )]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some(initial_task.to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(status, AgentStatus::Completed(Some("finished".to_string())));
    let provider_input = stream.next_input().await;
    assert_eq!(provider_input, expected_context_prompt);

    let mut broadcast_user_message = None;
    for _ in 0..6 {
        let event = timeout(Duration::from_secs(1), thread_created_rx.recv())
            .await
            .expect("live event should arrive")
            .expect("live event");
        if let thread_service_api::ThreadCreatedEvent::LiveEvent {
            thread_id, event, ..
        } = event
            && thread_id == external_thread_id
            && let EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::UserMessage(user_message),
                ..
            }) = event
        {
            broadcast_user_message = user_message.content.iter().find_map(|content| {
                if let UserInput::Text { text, .. } = content {
                    Some(text.clone())
                } else {
                    None
                }
            });
            if broadcast_user_message.is_some() {
                break;
            }
        }
    }
    assert_eq!(broadcast_user_message.as_deref(), Some(initial_task));

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::UserMessage(user_message),
            ..
        })) if user_message.content.iter().any(|content| matches!(
            content,
            UserInput::Text { text, .. } if text == initial_task
        ))
    )));
    assert!(!items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::UserMessage(user_message),
            ..
        })) if user_message.content.iter().any(|content| matches!(
            content,
            UserInput::Text { text, .. } if text == &expected_context_prompt
        ))
    )));
}

#[tokio::test]
async fn external_stream_loop_persists_tool_calls_as_typed_events() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("inspect agents".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path,
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("inspect agents".to_string()),
            abort_handle: None,
        });
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::ToolCall(ExternalToolCall {
                id: "call_1".to_string(),
                tool: ExternalToolName::ListExternalAgents,
                arguments: serde_json::json!({ "path_prefix": "/root/external" }),
            }),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("done after result".to_string()),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("inspect agents".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Completed(Some("done after result".to_string()))
    );
    let _initial = stream.next_input().await;
    let result = stream.next_input().await;
    assert!(result.contains("external_tool_result"));
    assert!(result.contains("\"agents\""));

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalToolCallStarted(event))
            if event.id == "call_1"
                && event.tool == "list_external_agents"
                && event.arguments == serde_json::json!({ "path_prefix": "/root/external" })
                && event.status == protocol::protocol::ExternalToolCallStatus::InProgress
                && event.output.is_none()
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalToolCallCompleted(event))
            if event.id == "call_1"
                && event.tool == "list_external_agents"
                && event.status == protocol::protocol::ExternalToolCallStatus::Completed
                && event.output.as_ref().is_some_and(|output| output["agents"].is_array())
    )));
    assert!(!items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::AgentMessage(event))
            if event.message.contains("external_tool_call")
    )));
    assert!(!items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::UserMessage(event))
            if event.message.contains("external_tool_result")
    )));
}

#[tokio::test]
async fn external_stream_loop_persists_tool_call_errors_as_failed_typed_events() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("recover malformed call".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path,
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("recover malformed call".to_string()),
            abort_handle: None,
        });
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::ToolCallError(ExternalToolResult::error(
                "call_bad",
                "invalid_tool_call",
                "failed to parse external tool call",
            )),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("recovered".to_string()),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("recover malformed call".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Completed(Some("recovered".to_string()))
    );
    let _initial = stream.next_input().await;
    let error = stream.next_input().await;
    assert!(error.contains("external_tool_result"));
    assert!(error.contains("invalid_tool_call"));

    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalToolCallCompleted(event))
            if event.id == "call_bad"
                && event.tool == "external_tool"
                && event.arguments.is_null()
                && event.status == protocol::protocol::ExternalToolCallStatus::Failed
                && event.output.as_ref().is_some_and(|output| {
                    output["error"]["code"] == "invalid_tool_call"
                        && output["error"]["message"]
                            .as_str()
                            .is_some_and(|message| {
                                message.contains("failed to parse external tool call")
                            })
                })
    )));
    assert!(!items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::UserMessage(event))
            if event.message.contains("external_tool_result")
    )));
}

#[tokio::test]
async fn external_stream_loop_persists_closed_stdin_as_terminal_error() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path =
        AgentPath::try_from("/root/external_stdin_closed").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("stdin will close".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external_stdin_closed").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("stdin will close".to_string()),
            abort_handle: None,
        });
    let mut stream = ClosedInputExternalStream::new();
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("stdin will close".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Errored("external provider stdin is closed".to_string())
    );
    let stored = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.status == protocol::protocol::ExternalTerminalStatus::Errored
                && event.message.as_deref() == Some("external provider stdin is closed")
    )));

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(
            root_thread_id,
            &SessionSource::Exec,
            Some("external_stdin_closed"),
        )
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::errored(Some("external provider stdin is closed".to_string()))
    );
}

#[tokio::test]
async fn external_stream_loop_handles_multiple_tool_calls_without_iteration_cap() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("inspect agents".to_string()),
            abort_handle: None,
        });
    let events = (0..10)
        .map(|index| {
            crate::agent::external::ExternalProcessEvent::Cli(
                crate::agent::external::ExternalCliEvent::ToolCall(ExternalToolCall {
                    id: format!("call_{index}"),
                    tool: ExternalToolName::ListExternalAgents,
                    arguments: serde_json::json!({}),
                }),
            )
        })
        .chain(std::iter::once(
            crate::agent::external::ExternalProcessEvent::Cli(
                crate::agent::external::ExternalCliEvent::Message("finished".to_string()),
            ),
        ))
        .collect::<Vec<_>>();
    let mut stream = FakeExternalStream::new(events);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("inspect agents".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(status, AgentStatus::Completed(Some("finished".to_string())));
    let _initial = stream.next_input().await;
    for index in 0..10 {
        let result = stream.next_input().await;
        assert!(result.contains(&format!("\"id\":\"call_{index}\"")));
        assert!(result.contains("external_tool_result"));
    }
}

#[tokio::test]
async fn external_stream_loop_writes_malformed_tool_error_and_finishes() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let external_thread_id = ThreadId::new();
    harness.control.state.register_root_thread(root_thread_id);
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("recover malformed call".to_string()),
            abort_handle: None,
        });
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::ToolCallError(ExternalToolResult::error(
                "call_bad",
                "invalid_tool_call",
                "failed to parse external tool call",
            )),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("recovered".to_string()),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("recover malformed call".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Completed(Some("recovered".to_string()))
    );
    let _initial = stream.next_input().await;
    let error = stream.next_input().await;
    assert_eq!(error.matches("\"id\":\"call_bad\"").count(), 1);
    assert!(error.contains("invalid_tool_call"));
}

#[tokio::test]
async fn external_stream_loop_delivers_followup_input_to_same_process() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut stream =
        FakeExternalStream::new(vec![crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("done".to_string()),
        )]);
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
    input_tx
        .send(crate::agent::external::ExternalAgentInput {
            turn_id: None,
            content: "follow up while running".to_string(),
            user_inputs: None,
        })
        .expect("send followup");

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("initial task".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(status, AgentStatus::Completed(Some("done".to_string())));
    let initial = stream.next_input().await;
    let followup = stream.next_input().await;
    assert!(initial.contains("initial task"));
    assert_eq!(followup, "follow up while running");
}

#[tokio::test]
async fn external_root_first_input_sends_context_prompt_to_provider() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut stream =
        FakeExternalStream::new(vec![crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("done".to_string()),
        )]);
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
    input_tx
        .send(crate::agent::external::ExternalAgentInput {
            turn_id: Some("turn-1".to_string()),
            content: "explain this project".to_string(),
            user_inputs: None,
        })
        .expect("send root input");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: external_thread_id,
            agent_path: AgentPath::try_from("/cp_http_api").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 0,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: None,
            status: AgentStatus::Running,
            active_turn_id: Some("turn-1".to_string()),
            last_task_message: None,
            abort_handle: None,
        });

    let status = harness
        .control
        .run_external_agent_stream_loop(external_thread_id, None, input_rx, &mut stream)
        .await;

    assert_eq!(status, AgentStatus::Completed(Some("done".to_string())));
    let provider_input = stream.next_input().await;
    assert!(provider_input.contains("explain this project"));
    assert!(provider_input.contains("spawn_external_agent"));
    assert!(provider_input.contains("external_tool_call"));
    assert!(provider_input.contains("Current external agent metadata"));
    assert!(provider_input.contains("agent_path: /cp_http_api"));
    assert!(provider_input.contains("agent_role: claude_cli"));
}

#[tokio::test]
async fn external_stream_loop_returns_stdin_error() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::StdinError("broken pipe".to_string()),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("initial task".to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(status, AgentStatus::Errored("broken pipe".to_string()));
}

#[tokio::test]
async fn external_stream_loop_treats_success_exit_during_active_turn_as_error() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::ProcessExited {
            success: true,
            status: "exit status: 0".to_string(),
        },
    ]);
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
    input_tx
        .send(crate::agent::external::ExternalAgentInput {
            turn_id: Some("turn-1".to_string()),
            content: "initial question".to_string(),
            user_inputs: None,
        })
        .expect("send external root input");
    drop(input_tx);

    let status = harness
        .control
        .run_external_agent_stream_loop(external_thread_id, None, input_rx, &mut stream)
        .await;

    assert_eq!(
        status,
        AgentStatus::Errored(
            "external provider exited with status exit status: 0 before producing an agent message"
                .to_string()
        )
    );
}

#[tokio::test]
async fn external_stream_loop_broadcasts_stdin_error_as_turn_agent_message() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("codex_cli".to_string()),
    });
    let initial_task = "inspect the workspace";
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("codex_cli".to_string()),
        last_task_message: Some(initial_task.to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path,
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some(initial_task.to_string()),
            abort_handle: None,
        });
    let mut thread_created_rx = harness.manager.subscribe_thread_created();
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::StdinError(
            "codex_cli app-server turn completed with status failed".to_string(),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some(initial_task.to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(
        status,
        AgentStatus::Errored("codex_cli app-server turn completed with status failed".to_string())
    );
    let mut broadcast_agent_message = None;
    for _ in 0..8 {
        let event = timeout(Duration::from_secs(1), thread_created_rx.recv())
            .await
            .expect("live event should arrive")
            .expect("live event");
        if let thread_service_api::ThreadCreatedEvent::LiveEvent {
            thread_id,
            event: EventMsg::AgentMessage(agent_message),
            ..
        } = event
        {
            if thread_id == external_thread_id {
                broadcast_agent_message = Some(agent_message.message);
                break;
            }
        }
    }
    assert_eq!(
        broadcast_agent_message.as_deref(),
        Some("codex_cli app-server turn completed with status failed")
    );
}

#[tokio::test]
async fn external_stream_loop_broadcasts_provider_display_items_before_final_message() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("codex_cli".to_string()),
    });
    let initial_task = "inspect the workspace";
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("codex_cli".to_string()),
        last_task_message: Some(initial_task.to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path,
            provider: SpawnAgentProvider::CodexCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some(initial_task.to_string()),
            abort_handle: None,
        });
    let mut thread_created_rx = harness.manager.subscribe_thread_created();
    let mut stream = FakeExternalStream::new(vec![
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Display(
                crate::agent::external::ExternalProviderDisplayEvent::ReasoningSummary(
                    "checking project shape".to_string(),
                ),
            ),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Display(
                crate::agent::external::ExternalProviderDisplayEvent::ToolCall(
                    crate::agent::external::ExternalProviderToolDisplayEvent {
                        id: "tool_1".to_string(),
                        tool: "read_file".to_string(),
                        arguments: serde_json::json!({"path": "Cargo.toml"}),
                        status: protocol::protocol::ExternalToolCallStatus::Completed,
                        output: Some(serde_json::json!({"ok": true})),
                    },
                ),
            ),
        ),
        crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Completion("done".to_string()),
        ),
    ]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some(initial_task.to_string()),
            input_rx,
            &mut stream,
        )
        .await;

    assert_eq!(status, AgentStatus::Completed(Some("done".to_string())));
    let mut saw_reasoning = false;
    let mut saw_tool = false;
    let mut saw_final = false;
    for _ in 0..12 {
        let event = timeout(Duration::from_secs(1), thread_created_rx.recv())
            .await
            .expect("live event should arrive")
            .expect("live event");
        let thread_service_api::ThreadCreatedEvent::LiveEvent {
            thread_id, event, ..
        } = event
        else {
            continue;
        };
        if thread_id != external_thread_id {
            continue;
        }
        match event {
            EventMsg::AgentReasoning(reasoning) => {
                saw_reasoning |= reasoning.text == "checking project shape";
            }
            EventMsg::ExternalToolCallCompleted(tool) => {
                saw_tool |= tool.id == "tool_1"
                    && tool.tool == "read_file"
                    && tool.status == protocol::protocol::ExternalToolCallStatus::Completed;
            }
            EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::AgentMessage(message),
                ..
            }) => {
                saw_final |= message.content.iter().any(|content| {
                    matches!(
                        content,
                        protocol::items::AgentMessageContent::Text { text } if text == "done"
                    )
                });
            }
            _ => {}
        }
        if saw_reasoning && saw_tool && saw_final {
            break;
        }
    }
    assert!(saw_reasoning, "reasoning display event should be broadcast");
    assert!(saw_tool, "tool display event should be broadcast");
    assert!(saw_final, "final agent message should still be broadcast");
}

#[tokio::test]
async fn external_completed_agent_is_listed_from_persisted_thread_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("persist me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("persist me".to_string()),
            abort_handle: None,
        });
    let mut stream =
        FakeExternalStream::new(vec![crate::agent::external::ExternalProcessEvent::Cli(
            crate::agent::external::ExternalCliEvent::Message("persisted done".to_string()),
        )]);
    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();

    let status = harness
        .control
        .run_external_agent_stream_loop(
            external_thread_id,
            Some("persist me".to_string()),
            input_rx,
            &mut stream,
        )
        .await;
    assert_eq!(
        status,
        AgentStatus::Completed(Some("persisted done".to_string()))
    );

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, Some("external"))
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].agent_name, "/root/external");
    assert_eq!(agents[0].agent_nickname.as_deref(), Some("worker"));
    assert_eq!(agents[0].agent_role.as_deref(), Some("claude_cli"));
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::completed(Some("persisted done".to_string()))
    );

    let directory = restarted_control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: root_thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: Some("external".to_string()),
        })
        .await
        .expect("list persisted external directory");
    assert_eq!(directory.entries.len(), 1);
    assert_eq!(directory.entries[0].thread_id, external_thread_id);
    assert_eq!(directory.entries[0].parent_thread_id, Some(root_thread_id));
    assert_eq!(directory.entries[0].depth, Some(1));
    assert_eq!(
        directory.entries[0].source,
        AgentDirectoryEntrySource::Persisted
    );

    let stored = restarted_manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::UserMessage(message),
            ..
        })) if message.content.iter().any(|content| matches!(
            content,
            UserInput::Text { text, .. } if text == "persist me"
        ))
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            item: TurnItem::AgentMessage(message),
            ..
        })) if message.content.iter().any(|content| matches!(
            content,
            protocol::items::AgentMessageContent::Text { text } if text == "persisted done"
        ))
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::TurnComplete(event))
            if event.last_agent_message.as_deref() == Some("persisted done")
    )));
}

#[tokio::test]
async fn external_running_agent_without_live_process_is_interrupted_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("unfinished".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("unfinished".to_string()),
            abort_handle: None,
        });

    harness
        .control
        .persist_external_terminal_status(external_thread_id, &AgentStatus::Running)
        .await;
    harness
        .control
        .persist_external_user_message(external_thread_id, None, "unfinished")
        .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, Some("external"))
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
        }
    );
}

#[tokio::test]
async fn external_errored_agent_is_listed_from_persisted_thread_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external_errored").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("fail me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path,
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("fail me".to_string()),
            abort_handle: None,
        });

    let large_error = "provider failed ".repeat(2000);
    harness
        .control
        .persist_external_terminal_status(
            external_thread_id,
            &AgentStatus::Errored(large_error.clone()),
        )
        .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(
            root_thread_id,
            &SessionSource::Exec,
            Some("external_errored"),
        )
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    let ThreadLifecycleStatus::Final {
        result: protocol::protocol::ThreadLifecycleFinalStatus::Errored { message },
    } = &agents[0].lifecycle_status
    else {
        panic!(
            "expected errored lifecycle, got {:?}",
            agents[0].lifecycle_status
        );
    };
    let message = message.as_ref().expect("bounded error message");
    assert!(message.contains("provider failed"));
    assert!(message.len() < large_error.len());

    let stored = restarted_manager
        .read_thread(ReadThreadParams {
            thread_id: external_thread_id,
            include_archived: true,
            include_history: true,
        })
        .await
        .expect("read persisted external thread");
    let items = stored.history.expect("history").items;
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ExternalTerminalStatus(event))
            if event.status == protocol::protocol::ExternalTerminalStatus::Errored
                && event.message.as_ref().is_some_and(|message| message.len() < large_error.len())
    )));
}

#[tokio::test]
async fn external_shutdown_agent_is_listed_from_open_persisted_thread_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external_shutdown").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("shutdown me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &ExternalSpawnConfig::from_config(&harness.config),
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: AgentPath::try_from("/root/external_shutdown").expect("agent path"),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("shutdown me".to_string()),
            abort_handle: None,
        });

    harness
        .control
        .persist_external_terminal_status(external_thread_id, &AgentStatus::Shutdown)
        .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(
            root_thread_id,
            &SessionSource::Exec,
            Some("external_shutdown"),
        )
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Shutdown,
        }
    );
}

#[tokio::test]
async fn external_completed_agent_path_resolves_from_persisted_thread_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (external_thread_id, external_agent_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/external_reference",
        AgentStatus::Completed(Some("persisted done".to_string())),
    )
    .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resolved_thread_id = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect("terminal persisted external agent path should resolve after restart");

    assert_eq!(resolved_thread_id, external_thread_id);
    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "external path resolution should not create a native live thread",
    );
    assert_eq!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(external_agent_path.clone()),
        "external path resolution should register persisted metadata for later references",
    );

    let resolution = restarted_control
        .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
            current_thread_id: root_thread_id,
            current_session_source: SessionSource::Exec,
            agent_reference: external_agent_path.to_string(),
        })
        .await
        .expect("directory resolution should load persisted external facts");
    assert_matches!(
        resolution,
        AgentReferenceResolution::PersistedExternalReadOnly {
            thread_id,
            agent_path,
        } if thread_id == external_thread_id && agent_path == external_agent_path.to_string()
    );
}

#[tokio::test]
async fn resolved_persisted_external_child_reactivation_enforces_and_rolls_back_quota() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (external_thread_id, external_agent_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/external_reactivation_quota",
        AgentStatus::Errored("retry after restart".to_string()),
    )
    .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resolved_thread_id = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect("persisted external child should resolve read-only before reactivation");
    assert_eq!(resolved_thread_id, external_thread_id);
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_some_and(|metadata| !metadata.counted),
        "native reference resolution must pre-register the persisted child as uncounted",
    );

    let mut failed_start_config = ExternalSpawnConfig::from_config(&harness.config);
    failed_start_config.agent_max_threads = Some(1);
    failed_start_config.cwd = failed_start_config
        .cwd
        .join("missing-external-provider-cwd");
    restarted_control
        .reactivate_external_thread(
            failed_start_config,
            external_thread_id,
            SpawnAgentProvider::ClaudeCli,
        )
        .await
        .expect_err("provider start from a missing cwd must fail");
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_some_and(|metadata| !metadata.counted),
        "failed materialization must roll the pre-registered child back to uncounted",
    );
    let available = restarted_control
        .state
        .reserve_spawn_slot(Some(1))
        .expect("failed materialization must release its quota slot");
    drop(available);

    let mut exhausted_config = ExternalSpawnConfig::from_config(&harness.config);
    exhausted_config.agent_max_threads = Some(0);
    let err = restarted_control
        .reactivate_external_thread(
            exhausted_config,
            external_thread_id,
            SpawnAgentProvider::ClaudeCli,
        )
        .await
        .expect_err("ordinary retry must enforce quota after rollback");
    assert_matches!(err, CodexErr::AgentLimitReached { max_threads: 0 });
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_some_and(|metadata| !metadata.counted),
        "quota rejection must leave the persisted child available for a later retry",
    );
}

#[tokio::test]
async fn external_tool_followup_and_close_reject_persisted_completed_external_as_read_only() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let (external_thread_id, external_agent_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/external_completed_tool_reference",
        AgentStatus::Completed(Some("persisted done".to_string())),
    )
    .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    restarted_control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            root_thread_id,
            SpawnAgentProvider::ClaudeCli,
        ));

    for (call_id, tool, arguments) in [
        (
            "follow_persisted_completed",
            ExternalToolName::FollowupExternalTask,
            serde_json::json!({
                "target": external_agent_path.to_string(),
                "content": [{"type": "text", "text": "should not deliver"}]
            }),
        ),
        (
            "close_persisted_completed",
            ExternalToolName::CloseExternalAgent,
            serde_json::json!({ "target": external_agent_path.to_string() }),
        ),
    ] {
        let result = restarted_control
            .dispatch_external_tool_call(
                root_thread_id,
                ExternalToolCall {
                    id: call_id.to_string(),
                    tool,
                    arguments,
                },
            )
            .await;
        assert!(!result.ok, "persisted target should reject {call_id}");
        assert!(result.error.as_ref().is_some_and(|error| {
            error.code == "tool_error"
                && error.message.contains("persisted and read-only")
                && error.message.contains(external_agent_path.as_str())
        }));
    }

    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "external tool target resolution should not create a native live thread",
    );
}

#[tokio::test]
async fn external_running_agent_path_rejects_after_restart_without_live_process() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (external_thread_id, external_agent_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/external_running_reference",
        AgentStatus::Running,
    )
    .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let err = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect_err("running external agent without live process should not reconnect");

    let message = err.to_string();
    assert!(
        message.contains("interrupted") && message.contains("cannot reconnect"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "failed external path resolution should not create a native live thread",
    );
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_none(),
        "non-reconnectable external agent should not be registered as live metadata",
    );
}

#[tokio::test]
async fn external_interrupted_agent_is_listed_as_interrupted_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (external_thread_id, external_agent_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        "/root/external_interrupted_reference",
        AgentStatus::Interrupted,
    )
    .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(
            root_thread_id,
            &SessionSource::Exec,
            Some("external_interrupted_reference"),
        )
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].agent_name, external_agent_path.to_string());
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
        }
    );

    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "interrupted external path should stay read-only after restart",
    );

    let err = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect_err("interrupted external agent should not resolve as terminal read-only");
    let message = err.to_string();
    assert!(
        message.contains("interrupted") && message.contains("cannot reconnect"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "failed interrupted path resolution should not create a native live thread",
    );
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_none(),
        "non-reconnectable interrupted external agent should not register metadata",
    );
}

#[tokio::test]
async fn external_running_agent_path_with_descriptor_rejects_as_restore_disabled_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let (external_thread_id, external_agent_path) =
        persist_external_child_for_restart_with_provider(
            &harness,
            root_thread_id,
            "/root/external_running_opencode_reference",
            SpawnAgentProvider::Opencode,
            AgentStatus::Running,
        )
        .await;
    harness
        .control
        .persist_external_reconnect_descriptor(
            external_thread_id,
            opencode_reconnect_descriptor("opencode-session-456"),
        )
        .await
        .expect("persist reconnect descriptor");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(
            root_thread_id,
            &SessionSource::Exec,
            Some(external_agent_path.as_str()),
        )
        .await
        .expect("list persisted external agents");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0].lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
        }
    );

    let err = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect_err("descriptor-present external agent should still not reconnect");

    let message = err.to_string();
    assert!(
        message.contains("reconnect descriptor is present")
            && message.contains("external live restore is disabled")
            && message.contains("transient opencode serve")
            && message.contains("no durable endpoint")
            && message.contains("status/watch ownership")
            && message.contains("wait cursor"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "failed external path resolution should not create a native live thread",
    );
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_none(),
        "restore-disabled external agent should not be registered as live metadata",
    );
}

#[tokio::test]
async fn external_tool_followup_rejects_restore_disabled_external_after_restart() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let (external_thread_id, external_agent_path) =
        persist_external_child_for_restart_with_provider(
            &harness,
            root_thread_id,
            "/root/external_restore_disabled_tool_reference",
            SpawnAgentProvider::Opencode,
            AgentStatus::Running,
        )
        .await;
    harness
        .control
        .persist_external_reconnect_descriptor(
            external_thread_id,
            opencode_reconnect_descriptor("opencode-session-tool"),
        )
        .await
        .expect("persist reconnect descriptor");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    restarted_control
        .external_agents
        .insert_running(external_root_run(
            &harness.config,
            root_thread_id,
            SpawnAgentProvider::ClaudeCli,
        ));

    let result = restarted_control
        .dispatch_external_tool_call(
            root_thread_id,
            ExternalToolCall {
                id: "follow_restore_disabled".to_string(),
                tool: ExternalToolName::FollowupExternalTask,
                arguments: serde_json::json!({
                    "target": external_agent_path.to_string(),
                    "content": [{"type": "text", "text": "should not reconnect"}]
                }),
            },
        )
        .await;

    assert!(!result.ok);
    assert!(result.error.as_ref().is_some_and(|error| {
        error.code == "tool_error"
            && error.message.contains("reconnect descriptor is present")
            && error.message.contains("external live restore is disabled")
            && error.message.contains("transient opencode serve")
    }));
    assert!(
        restarted_manager
            .get_thread(external_thread_id)
            .await
            .is_err(),
        "restore-disabled external tool resolution should not create a native live thread",
    );
    assert!(
        restarted_control
            .get_agent_metadata(external_thread_id)
            .is_none(),
        "restore-disabled external tool target should not register live metadata",
    );
}

#[tokio::test]
async fn external_closed_agent_is_not_restored_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let external_thread_id = ThreadId::new();
    let external_agent_path = AgentPath::try_from("/root/external_closed").expect("agent path");
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
    });
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(external_agent_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("claude_cli".to_string()),
        last_task_message: Some("close me".to_string()),
        counted: true,
        ..Default::default()
    };
    let live_thread = harness
        .control
        .create_external_thread_persistence(
            &external_config,
            external_thread_id,
            session_source.clone(),
            ThreadSource::Subagent,
            &agent_metadata,
        )
        .await
        .expect("create persisted external thread");
    harness
        .control
        .persist_thread_spawn_edge_for_source(external_thread_id, Some(&session_source))
        .await
        .expect("persist external thread spawn edge");
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_thread_id,
                session_source,
                &agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    harness
        .control
        .external_agents
        .insert_running(ExternalAgentRun {
            thread_id: external_thread_id,
            parent_thread_id: root_thread_id,
            agent_path: external_agent_path.clone(),
            provider: SpawnAgentProvider::ClaudeCli,
            depth: 1,
            spawn_config: Some(external_config),
            input_sink: None,
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: Some("close me".to_string()),
            abort_handle: None,
        });

    harness
        .control
        .close_agent(external_thread_id)
        .await
        .expect("close external agent");

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let agents = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents after restart");
    assert!(
        agents
            .iter()
            .all(|agent| agent.agent_name != external_agent_path.as_str()),
        "closed external agent should not be restored into default list: {agents:?}",
    );

    let err = restarted_control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            external_agent_path.as_str(),
        )
        .await
        .expect_err("closed external agent path should not resolve after restart");
    assert!(
        err.to_string().contains("not found"),
        "unexpected error: {err}",
    );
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
async fn on_event_updates_status_from_external_terminal_status() {
    let thread_id = ThreadId::new();
    let errored = agent_status_from_event(&EventMsg::ExternalTerminalStatus(
        protocol::protocol::ExternalTerminalStatusEvent {
            thread_id,
            turn_id: "turn-1".to_string(),
            status: protocol::protocol::ExternalTerminalStatus::Errored,
            message: Some("provider failed".to_string()),
            terminal_at_ms: 1,
        },
    ));
    assert_eq!(
        errored,
        Some(AgentStatus::Errored("provider failed".to_string()))
    );

    let shutdown = agent_status_from_event(&EventMsg::ExternalTerminalStatus(
        protocol::protocol::ExternalTerminalStatusEvent {
            thread_id,
            turn_id: "turn-1".to_string(),
            status: protocol::protocol::ExternalTerminalStatus::Shutdown,
            message: None,
            terminal_at_ms: 2,
        },
    ));
    assert_eq!(shutdown, Some(AgentStatus::Shutdown));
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
    let err =
        resume_agent_from_rollout_boxed(&control, config, ThreadId::new(), SessionSource::Exec)
            .await
            .expect_err("resume_agent should fail without a manager");
    assert_eq!(
        err.to_string(),
        "unsupported operation: thread manager dropped"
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
    assert_matches!(err, CodexErr::ThreadNotFound(id) if id == thread_id);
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
    assert_matches!(err, CodexErr::ThreadNotFound(id) if id == thread_id);
}

#[tokio::test]
async fn subscribe_status_observes_external_live_record_updates() {
    let harness = AgentControlHarness::new().await;
    let external_thread_id = ThreadId::new();
    let child_agent_path = AgentPath::try_from("/root/external_subscribe").expect("agent path");
    let session_source = external_session_source_for(
        ThreadId::new(),
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(external_thread_id),
        agent_path: Some(child_agent_path),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    let manager = harness
        .control
        .upgrade()
        .expect("manager should be available");
    manager
        .register_external_live_thread_snapshot(
            external_thread_id,
            external_live_thread_snapshot(
                &external_config,
                external_thread_id,
                session_source,
                &agent_metadata,
            ),
            AgentStatus::Running,
        )
        .await;

    let mut status_rx = harness
        .control
        .subscribe_status(external_thread_id)
        .await
        .expect("subscribe_status should succeed for external live record");
    assert_eq!(status_rx.borrow().clone(), AgentStatus::Running);

    manager
        .update_external_live_thread_status(
            external_thread_id,
            AgentStatus::Completed(Some("done".to_string())),
        )
        .await;

    status_rx
        .changed()
        .await
        .expect("external status update should notify receiver");
    assert_eq!(
        status_rx.borrow().clone(),
        AgentStatus::Completed(Some("done".to_string()))
    );
}

#[tokio::test]
async fn subscribe_status_prefers_native_when_external_record_has_same_id() {
    let harness = AgentControlHarness::new().await;
    let (thread_id, _thread) = harness.start_thread().await;
    let child_agent_path =
        AgentPath::try_from("/root/external_subscribe_same_id").expect("agent path");
    let session_source = external_session_source_for(
        ThreadId::new(),
        1,
        child_agent_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let agent_metadata = AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(child_agent_path),
        agent_nickname: Some("codex_cli".to_string()),
        agent_role: Some("codex_cli".to_string()),
        counted: false,
        ..Default::default()
    };
    harness
        .control
        .upgrade()
        .expect("manager should be available")
        .register_external_live_thread_snapshot(
            thread_id,
            external_live_thread_snapshot(
                &external_config,
                thread_id,
                session_source,
                &agent_metadata,
            ),
            AgentStatus::Shutdown,
        )
        .await;

    let status_rx = harness
        .control
        .subscribe_status(thread_id)
        .await
        .expect("subscribe_status should use native thread");
    assert_eq!(status_rx.borrow().clone(), AgentStatus::PendingInit);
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            })),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            })),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            })),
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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let CodexErr::AgentLimitReached {
        max_threads: seen_max_threads,
    } = err
    else {
        panic!("expected CodexErr::AgentLimitReached");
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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let CodexErr::AgentLimitReached { max_threads } = err else {
        panic!("expected CodexErr::AgentLimitReached");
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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let CodexErr::AgentLimitReached {
        max_threads: seen_max_threads,
    } = err
    else {
        panic!("expected CodexErr::AgentLimitReached");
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
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let manager = ThreadService::with_models_provider_and_home_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let tester_path = worker_path.join("tester").expect("tester path");
    let tester_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello tester"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(tester_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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

#[tokio::test]
async fn multi_agent_v2_completion_waits_for_pending_mailbox_input() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();

    assert!(!captured_child_completion(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));

    let listed_agents = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await;
    assert!(
        matches!(
            listed_agents
                .expect("list agents should succeed")
                .into_iter()
                .find(|agent| agent.agent_name == worker_path.to_string())
                .expect("worker should be listed")
                .lifecycle_status,
            ThreadLifecycleStatus::Final { .. }
        ),
        "status/list reads should observe terminal child lifecycle without delivering notification"
    );
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "status/list reads should not deliver child completion"
    );

    let _ = worker_thread.codex.session.get_pending_input().await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    let captured_ops = harness.manager.captured_ops();
    let notification = captured_child_completion_communication(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    )
    .expect("child should notify parent after pending input drains");
    assert_eq!(
        notification.lifecycle_status,
        Some(ThreadLifecycleStatus::completed(Some("done".to_string())))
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("legacy worker spawn should succeed");

    assert!(no_subagent_notification(&root_thread).await);
}

#[tokio::test]
async fn list_agents_restores_completed_child_from_persisted_history_when_live_thread_is_gone() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");

    persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
    emit_turn_complete(&worker_thread, "done").await;
    worker_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("worker rollout should flush");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    timeout(Duration::from_secs(5), async {
        loop {
            let metadata_ready = state_db
                .get_thread(worker_thread_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|metadata| {
                    metadata.agent_path.as_deref() == Some(worker_path.as_str())
                });
            let edge_ready = state_db
                .list_thread_spawn_descendants_with_status(
                    root_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
                .ok()
                .is_some_and(|descendants| descendants.contains(&worker_thread_id));
            if metadata_ready && edge_ready {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("worker metadata and history should persist before shutdown");

    let _ = harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should succeed");
    assert_eq!(
        harness.control.get_status(worker_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness
            .control
            .persisted_final_agent_status(worker_thread_id)
            .await,
        Some(AgentStatus::Completed(Some("done".to_string()))),
    );

    let listed_agents = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents should succeed");
    assert_eq!(
        listed_agents
            .into_iter()
            .find(|agent| agent.agent_name == worker_path.to_string())
            .expect("persisted worker should be listed")
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
    );
}

#[tokio::test]
async fn list_agents_restores_completed_child_from_persisted_root_when_registry_is_empty() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(worker_path.clone()),
        agent_nickname: Some("worker".to_string()),
        agent_role: Some("worker".to_string()),
    });
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(worker_source.clone()),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");

    persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
    emit_turn_complete(&worker_thread, "done").await;
    worker_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("worker rollout should flush");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let restored_worker_source_without_path =
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_thread_id,
            depth: 1,
            agent_path: None,
            agent_nickname: None,
            agent_role: None,
        });
    let listed_agents = restarted_control
        .list_agents(worker_thread_id, &restored_worker_source_without_path, None)
        .await
        .expect("list agents should succeed from restored subagent source without path");

    assert_eq!(
        listed_agents
            .into_iter()
            .find(|agent| agent.agent_name == worker_path.to_string())
            .expect("persisted worker should be listed after registry loss")
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
    );
}

#[tokio::test]
async fn completed_native_cold_followup_reuses_retained_registration() {
    let harness = AgentControlHarness::new().await;
    let (root_id, root) = harness.start_thread().await;
    let path = AgentPath::root().join("cold_worker").expect("worker path");
    let id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("original task"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_id,
                depth: 1,
                agent_path: Some(path.clone()),
                agent_nickname: Some("retained-worker".into()),
                agent_role: Some("worker".into()),
            })),
        )
        .await
        .expect("spawn fixture");
    let worker = harness.manager.get_thread(id).await.expect("live worker");
    persist_thread_for_tree_resume(&root, "root persisted").await;
    persist_thread_for_tree_resume(&worker, "worker persisted").await;
    let old_turn = emit_turn_complete(&worker, "old completed result").await;
    worker
        .codex
        .session
        .flush_rollout()
        .await
        .expect("flush completed history");
    wait_for_live_thread_spawn_children(&harness.control, root_id, &[id]).await;
    let persisted = worker
        .state_db()
        .expect("state db")
        .get_thread(id)
        .await
        .expect("read durable identity")
        .expect("persisted worker");
    assert_eq!(persisted.agent_path.as_deref(), Some(path.as_str()));
    assert_eq!(
        harness.control.get_status(id).await,
        AgentStatus::Completed(Some("old completed result".into()))
    );
    let original = harness
        .control
        .get_agent_metadata(id)
        .expect("registered identity");
    assert_eq!(original.agent_id, Some(id));
    assert_eq!(original.agent_path.as_ref(), Some(&path));
    assert!(original.counted);
    assert!(
        original
            .agent_nickname
            .as_ref()
            .is_some_and(|nickname| !nickname.is_empty())
    );
    assert_eq!(original.agent_role.as_deref(), Some("worker"));
    assert!(worker.codex.session.active_turn.lock().await.is_none());
    let original_count = harness.control.state.registered_agents().len();
    harness
        .manager
        .shutdown_live_thread(id)
        .await
        .expect("close original local writer");
    assert_matches!(worker.codex.session.live_thread().unwrap().flush().await,
        Err(thread_store_api::ThreadStoreError::ThreadNotFound { thread_id }) if thread_id == id);
    assert!(harness.manager.remove_live_thread(id).await);
    assert!(
        harness.manager.get_thread(id).await.is_err(),
        "cold runtime"
    );
    assert_eq!(
        harness.control.state.agent_id_for_path(&path),
        Some(id),
        "retain directory owner"
    );
    let listed = harness
        .control
        .list_agents(root_id, &SessionSource::Exec, None)
        .await
        .unwrap();
    assert_eq!(
        listed
            .iter()
            .find(|agent| agent.agent_name == path.to_string())
            .unwrap()
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("old completed result".into()))
    );

    let resolved = Box::pin(harness.control.resolve_agent_reference(
        root_id,
        &SessionSource::Exec,
        Some(harness.config.clone()),
        path.as_str(),
    ))
    .await
    .expect("cold followup must reuse the registered thread");
    assert_eq!(resolved, id);
    let restored = harness
        .manager
        .get_thread(id)
        .await
        .expect("same worker restored");
    let resumed_metadata = harness
        .control
        .get_agent_metadata(id)
        .expect("same directory identity");
    assert_eq!(resumed_metadata.agent_id, original.agent_id);
    assert_eq!(resumed_metadata.agent_path, original.agent_path);
    assert_eq!(resumed_metadata.counted, original.counted);
    assert_eq!(resumed_metadata.agent_nickname, original.agent_nickname);
    assert_eq!(resumed_metadata.agent_role, original.agent_role);
    assert_eq!(resumed_metadata.agent_mode, original.agent_mode);
    assert_eq!(
        resumed_metadata.last_task_message,
        original.last_task_message
    );
    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        path.clone(),
        Vec::new(),
        "new isolated followup".into(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_trigger_turn(true);
    restored
        .codex
        .session
        .flush_rollout()
        .await
        .expect("pre-followup barrier");
    let boundary = harness
        .manager
        .read_thread(ReadThreadParams {
            thread_id: id,
            include_archived: true,
            include_history: true,
        })
        .await
        .unwrap()
        .history
        .unwrap()
        .items
        .len();
    let submission_id = harness
        .control
        .send_inter_agent_communication(id, communication.clone())
        .await
        .expect("ordinary followup submission");
    assert_ne!(submission_id, old_turn.sub_id);
    timeout(Duration::from_secs(5), async {
        loop {
            let history = restored.codex.session.clone_history().await;
            if history_contains_inter_agent_communication(history.raw_items(), &communication) {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("same authoritative thread consumes new followup");
    assert_eq!(harness.control.state.agent_id_for_path(&path), Some(id));
    let metadata = harness
        .control
        .get_agent_metadata(id)
        .expect("retained metadata");
    assert_eq!(metadata.agent_nickname, original.agent_nickname);
    assert_eq!(metadata.agent_role, original.agent_role);
    assert_eq!(
        harness.control.state.registered_agents().len(),
        original_count
    );
    timeout(Duration::from_secs(5), async {
        loop {
            restored
                .codex
                .session
                .flush_rollout()
                .await
                .expect("durable followup barrier");
            let stored = harness
                .manager
                .read_thread(ReadThreadParams {
                    thread_id: id,
                    include_archived: true,
                    include_history: true,
                })
                .await
                .expect("read same durable thread");
            let items = stored.history.expect("durable history").items;
            let suffix = &items[boundary..];
            let has_new_turn = suffix.iter().any(|item| {
                matches!(
                    item, RolloutItem::EventMsg(EventMsg::TurnStarted(started))
                        if started.turn_id == submission_id
                )
            });
            let has_followup = suffix.iter().any(|item| {
                matches!(
                    item, RolloutItem::EventMsg(EventMsg::InterAgentCommunicationCompleted(event))
                        if event.thread_id == id && event.turn_id == submission_id
                            && event.communication == communication
                )
            });
            if has_new_turn && has_followup {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("same durable thread records new typed turn and followup");
}

#[tokio::test]
async fn retained_native_resume_close_race_preserves_existing_owner_without_revival() {
    for counted in [false, true] {
        for close_target in [false, true] {
            let harness = AgentControlHarness::new().await;
            let (parent, root) = harness.start_thread().await;
            let path = AgentPath::root().join("retained_race").unwrap();
            let source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: parent,
                depth: 1,
                agent_path: Some(path.clone()),
                agent_role: Some("worker".into()),
                agent_nickname: None,
            });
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
            assert_eq!(harness.control.state.agent_id_for_path(&path), Some(id));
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
            assert_matches!(result, Err(CodexErr::ThreadNotFound(_)));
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
            if close_target {
                assert!(harness.control.get_agent_metadata(id).is_none());
                assert!(harness.control.state.agent_is_unavailable(id));
            } else {
                let retained = harness
                    .control
                    .get_agent_metadata(id)
                    .expect("ordinary rollback preserves owner");
                assert_eq!(retained.counted, counted);
                assert_eq!(retained.agent_nickname, original.agent_nickname);
                assert_eq!(retained.last_task_message, original.last_task_message);
                harness
                    .control
                    .state
                    .cancel_agent_subtree_deletion(&[parent]);
                drop(
                    harness
                        .control
                        .state
                        .reserve_registered_agent_count(retained, None)
                        .expect("retry has no leaked token"),
                );
            }
        }
    }
}

#[tokio::test]
async fn restored_completed_child_path_resolves_and_receives_followup_after_registry_loss() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should release the live path");
    assert!(
        harness.manager.get_thread(worker_thread_id).await.is_err(),
        "worker should be absent from the live registry"
    );
    let listed_agents = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents should succeed from persisted tree");
    assert_eq!(
        listed_agents
            .iter()
            .find(|agent| agent.agent_name == worker_path.to_string())
            .expect("persisted worker should be listed")
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
    );

    let resolved_thread_id = harness
        .control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            worker_path.as_str(),
        )
        .await
        .expect("persisted worker path should resolve after registry loss");
    assert_eq!(resolved_thread_id, worker_thread_id);
    assert_eq!(
        harness
            .control
            .get_agent_metadata(worker_thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(worker_path.clone()),
        "resolver should re-register metadata needed by followup_task events",
    );

    let restored_worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("resolver should restore the original worker thread");
    let baseline_op_count = harness.manager.captured_ops().len();
    let listed_agents = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents should succeed from live restored tree");
    assert!(
        listed_agents
            .iter()
            .any(|agent| agent.agent_name == worker_path.to_string()
                && agent.lifecycle_status
                    == ThreadLifecycleStatus::completed(Some("done".to_string())))
    );
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "status/list inspection must not deliver an old completion envelope",
    );

    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        worker_path.clone(),
        Vec::new(),
        "followup after restart".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_trigger_turn(false);
    let submission_id = harness
        .control
        .send_inter_agent_communication(resolved_thread_id, communication.clone())
        .await
        .expect("followup should route to restored worker");
    assert!(!submission_id.is_empty());

    let expected = (
        worker_thread_id,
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
            if restored_worker_thread
                .codex
                .session
                .has_pending_input()
                .await
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("restored child should receive followup pending input");
    assert_eq!(
        restored_worker_thread
            .codex
            .session
            .get_pending_input()
            .await,
        vec![PendingInputItem::from(communication)],
        "restored child should receive and consume the followup before its next completion",
    );
    emit_turn_complete(&restored_worker_thread, "new done").await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        1,
        "a real post-followup completion should still be delivered once",
    );
}

#[tokio::test]
async fn tree_resume_restores_completed_child_status_for_parent_wait_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("root tree should resume from persisted rollout");

    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be restored");
    assert_eq!(
        restarted_control
            .normalized_thread_lifecycle(worker_thread_id)
            .await,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
        "restored completed child must not stay at placeholder PendingInit",
    );
    assert!(
        !restarted_control
            .agent_thread_is_active(worker_thread_id)
            .await,
        "restored completed child should not keep the parent waiting",
    );
    assert_eq!(
        restored_root_thread
            .codex
            .session
            .thread_post_turn_state()
            .await,
        ThreadPostTurnState::ThreadCompletion
    );

    let listed_agents = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents should succeed from restored live tree");
    assert_eq!(
        listed_agents
            .into_iter()
            .find(|agent| agent.agent_name == worker_path.to_string())
            .expect("restored worker should be listed")
            .lifecycle_status,
        ThreadLifecycleStatus::completed(Some("done".to_string())),
    );
}

#[tokio::test]
async fn followup_task_current_tool_image_delivers_to_child_without_cross_thread_lookup() {
    let harness = Box::pin(AgentControlHarness::new()).await;
    let (root_id, root) = Box::pin(harness.start_thread()).await;
    let child_id = Box::pin(harness.control.spawn_agent(
        harness.config.clone(),
        text_input("inspect images"),
        Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_id,
            depth: 1,
            agent_path: Some(AgentPath::root().join("image_reviewer").unwrap()),
            agent_nickname: None,
            agent_role: None,
        })),
    )).await.unwrap();
    let turn = root.codex.session.new_default_turn().await;
    assert!(turn.supports_image_input());
    let image_url = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let items: Vec<ResponseItem> = serde_json::from_value(serde_json::json!([
        {"type":"function_call","name":"imagegen","arguments":"{}","call_id":"source-image"},
        {"type":"function_call_output","call_id":"source-image","output":[
            {"type":"input_text","text":"<image attachment_id=img-parent-visible>"},
            {"type":"input_image","image_url":image_url},
            {"type":"input_text","text":"Generated image."}
        ]}
    ])).unwrap();
    root.codex.session.record_conversation_items(&turn, &items).await;
    Box::pin(crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&root.codex.session), Arc::clone(&turn),
        "forward-image".to_string(), child_id.to_string(), String::new(),
        vec![protocol::protocol::InterAgentContentPart::ImageRef {
            attachment_id: "img-parent-visible".to_string(), image_url: None,
        }],
    )).await.expect("current parent model-visible tool image must reach child");
    assert!(harness.manager.captured_ops().iter().any(|(id, op)| {
        *id == child_id && matches!(op, Op::InterAgentCommunication { communication }
            if communication.content_parts == vec![protocol::protocol::InterAgentContentPart::ImageRef {
                attachment_id: "img-parent-visible".to_string(),
                image_url: Some(image_url.to_string()),
            }])
    }));
    let unrelated_id = Box::pin(harness.control.spawn_agent(
        harness.config.clone(),
        text_input("unrelated thread"),
        Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_id,
            depth: 1,
            agent_path: Some(AgentPath::root().join("unrelated").unwrap()),
            agent_nickname: None,
            agent_role: None,
        })),
    )).await.unwrap();
    let unrelated = harness.manager.get_thread(unrelated_id).await.unwrap();
    let unrelated_turn = unrelated.codex.session.new_default_turn().await;
    let error = Box::pin(crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&unrelated.codex.session), unrelated_turn,
        "unrelated-image".to_string(), child_id.to_string(), String::new(),
        vec![protocol::protocol::InterAgentContentPart::ImageRef {
            attachment_id: "img-parent-visible".to_string(), image_url: None,
        }],
    )).await.expect_err("another thread must not resolve parent's attachment");
    assert!(error.to_string().contains("not visible in the parent thread"));
    let child = harness.manager.get_thread(child_id).await.unwrap();
    // New turns retain their own Weak reference, so Arc::get_mut cannot apply.
    let mut child_turn = Arc::try_unwrap(child.codex.session.new_default_turn().await)
        .expect("new turn has no other strong owners");
    child_turn.model_info.input_modalities = vec![protocol::openai_models::InputModality::Text];
    child_turn.self_weak = std::sync::OnceLock::new();
    let child_turn = Arc::new(child_turn);
    child_turn.self_weak.set(Arc::downgrade(&child_turn)).unwrap();
    let communication = harness.manager.captured_ops().into_iter().find_map(|(id, op)| {
        match op {
            Op::InterAgentCommunication { communication } if id == child_id => Some(communication),
            _ => None,
        }
    }).expect("forwarded image communication");
    child.codex.session.record_conversation_items(&child_turn, &[
        ResponseItem::InterAgentCommunication { id: None, communication },
    ]).await;
    let error = Box::pin(crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&child.codex.session), child_turn,
        "text-only-forward".to_string(), child_id.to_string(), String::new(),
        vec![protocol::protocol::InterAgentContentPart::ImageRef {
            attachment_id: "img-parent-visible".to_string(), image_url: None,
        }],
    )).await.expect_err("forwarded images cannot be reauthorized by a text-only sender");
    assert!(error.to_string().contains("not visible in the parent thread"));
}

/// Reproduces the in-flight window seen in production: a code-mode `exec`
/// call is already recorded in the sender's history but its output has not
/// arrived yet, and a nested `followup_task` runs inside that same cell. The
/// followup's auxiliary image-attachment scan must not treat the pending `exec`
/// call as a missing output (which would synthesize `aborted` and trip
/// `error_or_panic`, panicking in debug builds).
#[tokio::test]
async fn followup_task_while_own_exec_call_is_in_flight_does_not_require_output() {
    let harness = Box::pin(AgentControlHarness::new()).await;
    let (root_id, root) = Box::pin(harness.start_thread()).await;
    let child_id = Box::pin(harness.control.spawn_agent(
        harness.config.clone(),
        text_input("inspect"),
        Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_id,
            depth: 1,
            agent_path: Some(AgentPath::root().join("worker").unwrap()),
            agent_nickname: None,
            agent_role: None,
        })),
    ))
    .await
    .unwrap();
    let turn = root.codex.session.new_default_turn().await;
    assert!(turn.supports_image_input());
    // The in-flight `exec` custom-tool call: recorded, no output yet.
    let in_flight_exec: ResponseItem = serde_json::from_value(serde_json::json!({
        "type": "custom_tool_call",
        "status": "completed",
        "call_id": "call-exec-in-flight",
        "name": "exec",
        "input": "await tools.followup_task({target: \"worker\"})"
    }))
    .unwrap();
    root.codex
        .session
        .record_conversation_items(&turn, std::slice::from_ref(&in_flight_exec))
        .await;
    // Pre-fix this projection saw the pending call with no output and
    // synthesized an `aborted` output via `error_or_panic`.
    Box::pin(crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&root.codex.session),
        Arc::clone(&turn),
        "nested-followup".to_string(),
        child_id.to_string(),
        "hello from inside exec".to_string(),
        Vec::new(),
    ))
    .await
    .expect("nested followup must not fail because the exec call is still in flight");
    // The pending call must remain output-less in the source history; no
    // synthetic `aborted` output was inserted.
    let stored = root.codex.session.clone_history().await;
    assert!(
        stored.raw_items().iter().any(|item| matches!(
            item,
            ResponseItem::CustomToolCall { call_id, .. } if call_id == "call-exec-in-flight"
        )),
        "in-flight exec call should still be in history"
    );
    assert!(
        !stored.raw_items().iter().any(|item| matches!(
            item,
            ResponseItem::CustomToolCallOutput { call_id, output, .. }
                if call_id == "call-exec-in-flight"
                    && output == &protocol::models::FunctionCallOutputPayload::from_text("aborted".to_string())
        )),
        "no synthetic aborted output should be inserted for the in-flight call"
    );
}

#[tokio::test]
async fn followup_task_by_thread_id_restores_persisted_child_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume without manually resuming the child");
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "worker should not be live before followup_task resolves it",
    );

    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_thread_id.to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect("followup_task should restore and deliver to persisted child thread id");

    let restored_worker_thread = restarted_manager
        .get_thread(worker_thread_id)
        .await
        .expect("followup_task should restore the worker thread");
    let restored_root_path = restarted_control
        .get_agent_metadata(root_thread_id)
        .and_then(|metadata| metadata.agent_path)
        .expect("restored root should have a canonical path");
    let expected_communication = InterAgentCommunication::new(
        restored_root_path,
        worker_path.clone(),
        Vec::new(),
        "followup after restart".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_thread_ids(root_thread_id, worker_thread_id)
    .with_trigger_turn(true);
    let expected = (
        worker_thread_id,
        Op::InterAgentCommunication {
            communication: expected_communication.clone(),
        },
    );
    assert!(
        restarted_manager
            .captured_ops()
            .into_iter()
            .any(|entry| entry == expected),
        "followup_task should submit the restored child through the normal inter-agent path",
    );

    timeout(Duration::from_secs(5), async {
        loop {
            if restored_worker_thread
                .codex
                .session
                .has_pending_input()
                .await
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("restored child should receive followup pending input");
    assert_eq!(
        restored_worker_thread
            .codex
            .session
            .get_pending_input()
            .await,
        vec![PendingInputItem::from(expected_communication)],
    );
}

#[tokio::test]
async fn followup_task_by_path_does_not_restore_archived_persisted_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should release the live path");
    archive_thread_for_test(&harness, worker_thread_id).await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume without restoring the archived child");
    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    let err = crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_path.as_str().to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect_err("followup_task should not restore an archived persisted child by path");

    assert!(
        err.to_string().contains("not found") || err.to_string().contains("unsupported"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "archived child should remain non-live after failed path followup",
    );
}

#[tokio::test]
async fn followup_task_by_thread_id_does_not_restore_archived_persisted_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should release the live path");
    archive_thread_for_test(&harness, worker_thread_id).await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume without restoring the archived child");
    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    let err = crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_thread_id.to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect_err("followup_task should not restore an archived persisted child by thread id");

    assert!(
        err.to_string().contains("archived"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "archived child should remain non-live after failed thread-id followup",
    );
}

#[tokio::test]
async fn followup_task_by_path_does_not_restore_deleted_metadata_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should release the live path");
    delete_thread_metadata_for_test(&harness, worker_thread_id).await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume without restoring the deleted child");
    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    let err = crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_path.as_str().to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect_err("followup_task should not restore a deleted metadata child by path");

    assert!(
        err.to_string().contains("not found") || err.to_string().contains("unsupported"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "deleted child should remain non-live after failed path followup",
    );
}

#[tokio::test]
async fn followup_task_by_thread_id_does_not_restore_deleted_metadata_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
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
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(worker_thread_id)
        .await
        .expect("worker shutdown should release the live path");
    delete_thread_metadata_for_test(&harness, worker_thread_id).await;

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume without restoring the deleted child");
    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    let err = crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_thread_id.to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect_err("followup_task should not restore a deleted metadata child by thread id");

    assert!(
        err.to_string().contains("missing persisted agent metadata"),
        "unexpected error: {err}",
    );
    assert!(
        restarted_manager
            .get_thread(worker_thread_id)
            .await
            .is_err(),
        "deleted child should remain non-live after failed thread-id followup",
    );
}

#[tokio::test]
async fn duplicate_generations_require_explicit_thread_id_reconciliation_before_path_followup() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let other_worker_path = AgentPath::root()
        .join("other_worker")
        .expect("other worker path");
    let first_worker_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello first worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("first worker spawn should succeed");
    let first_worker = harness
        .manager
        .get_thread(first_worker_id)
        .await
        .expect("first worker thread should exist");
    persist_thread_for_tree_resume(&root_thread, "root persisted").await;
    persist_thread_for_tree_resume(&first_worker, "first worker persisted").await;
    emit_turn_complete(&first_worker, "old done").await;
    first_worker
        .codex
        .session
        .flush_rollout()
        .await
        .expect("first worker rollout should flush");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[first_worker_id]).await;
    let second_worker_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello second worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(other_worker_path),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("second worker spawn should succeed");
    let second_worker = harness
        .manager
        .get_thread(second_worker_id)
        .await
        .expect("second worker thread should exist");
    persist_thread_for_tree_resume(&second_worker, "second worker persisted").await;
    emit_turn_complete(&second_worker, "new done").await;
    second_worker
        .codex
        .session
        .flush_rollout()
        .await
        .expect("second worker rollout should flush");
    second_worker
        .update_thread_metadata(
            ThreadMetadataPatch {
                agent_path: Some(Some(worker_path.to_string())),
                ..Default::default()
            },
            /*include_archived*/ false,
        )
        .await
        .expect("test should simulate duplicate persisted generations");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("root should resume while ambiguous children stay cold");

    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    assert!(
        restarted_manager.get_thread(first_worker_id).await.is_err(),
        "automatic restore must not choose the first duplicate generation",
    );
    assert!(
        restarted_manager
            .get_thread(second_worker_id)
            .await
            .is_err(),
        "automatic restore must not choose the second duplicate generation",
    );
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        second_worker_id,
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_thread_id,
            depth: 1,
            agent_path: Some(worker_path.clone()),
            agent_nickname: Some("worker".to_string()),
            agent_role: Some("worker".to_string()),
        }),
    ))
    .await
    .expect("explicit thread-id resume should establish the live owner");
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_path.as_str().to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect("followup_task should select the explicitly reconciled live owner");

    let restored_second_worker = restarted_manager
        .get_thread(second_worker_id)
        .await
        .expect("explicitly reconciled generation should remain live for followup_task");
    let restored_root_path = restarted_control
        .get_agent_metadata(root_thread_id)
        .and_then(|metadata| metadata.agent_path)
        .expect("restored root should have a canonical path");
    let expected_communication = InterAgentCommunication::new(
        restored_root_path,
        worker_path.clone(),
        Vec::new(),
        "followup after restart".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_thread_ids(root_thread_id, second_worker_id)
    .with_trigger_turn(true);
    let expected = (
        second_worker_id,
        Op::InterAgentCommunication {
            communication: expected_communication.clone(),
        },
    );
    assert!(
        restarted_manager
            .captured_ops()
            .into_iter()
            .any(|entry| entry == expected),
        "followup_task should submit to the explicitly reconciled generation",
    );
    assert_eq!(
        restored_second_worker
            .codex
            .session
            .get_pending_input()
            .await,
        vec![PendingInputItem::from(expected_communication)],
    );
}

#[tokio::test]
async fn followup_task_by_path_ignores_archived_old_generation() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let archived_worker_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello archived worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("archived worker spawn should succeed");
    let archived_worker = harness
        .manager
        .get_thread(archived_worker_id)
        .await
        .expect("archived worker thread should exist");
    persist_thread_for_tree_resume(&root_thread, "root persisted").await;
    persist_thread_for_tree_resume(&archived_worker, "archived worker persisted").await;
    emit_turn_complete(&archived_worker, "old done").await;
    archived_worker
        .codex
        .session
        .flush_rollout()
        .await
        .expect("archived worker rollout should flush");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[archived_worker_id])
        .await;
    harness
        .control
        .shutdown_live_agent(archived_worker_id)
        .await
        .expect("archived worker shutdown should release the live path");
    archive_thread_for_test(&harness, archived_worker_id).await;

    let current_worker_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello current worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("current worker spawn should succeed");
    let current_worker = harness
        .manager
        .get_thread(current_worker_id)
        .await
        .expect("current worker thread should exist");
    persist_thread_for_tree_resume(&current_worker, "current worker persisted").await;
    emit_turn_complete(&current_worker, "new done").await;
    current_worker
        .codex
        .session
        .flush_rollout()
        .await
        .expect("current worker rollout should flush");

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    state_db
        .set_thread_spawn_edge_status(archived_worker_id, DirectionalThreadSpawnEdgeStatus::Open)
        .await
        .expect("test should simulate a stale open edge for archived generation");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("full tree resume should skip archived old generation");

    let restored_root_thread = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("root thread should be live after restart");
    assert!(
        restarted_manager
            .get_thread(archived_worker_id)
            .await
            .is_err(),
        "full tree resume should not restore archived generation",
    );
    assert!(
        restarted_manager
            .get_thread(current_worker_id)
            .await
            .is_ok(),
        "full tree resume should restore current non-archived generation",
    );
    let root_turn = restored_root_thread.codex.session.new_default_turn().await;
    crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root_thread.codex.session),
        root_turn,
        "call-followup".to_string(),
        worker_path.as_str().to_string(),
        "followup after restart".to_string(),
        Vec::new(),
    )
    .await
    .expect("followup_task should select the current non-archived generation");

    let restored_root_path = restarted_control
        .get_agent_metadata(root_thread_id)
        .and_then(|metadata| metadata.agent_path)
        .expect("restored root should have a canonical path");
    let expected_communication = InterAgentCommunication::new(
        restored_root_path,
        worker_path.clone(),
        Vec::new(),
        "followup after restart".to_string(),
        protocol::protocol::InterAgentOperation::FollowupTask,
    )
    .with_thread_ids(root_thread_id, current_worker_id)
    .with_trigger_turn(true);
    let expected = (
        current_worker_id,
        Op::InterAgentCommunication {
            communication: expected_communication,
        },
    );
    assert!(
        restarted_manager
            .captured_ops()
            .into_iter()
            .any(|entry| entry == expected),
        "followup_task should submit to the current generation",
    );
}

#[tokio::test]
async fn restored_agent_path_resolution_rejects_ambiguous_persisted_duplicates() {
    let harness = AgentControlHarness::new().await;
    let root_thread_id = ThreadId::new();
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let (first_worker_id, first_worker_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        worker_path.as_str(),
        AgentStatus::Completed(Some("first worker persisted".to_string())),
    )
    .await;
    let (second_worker_id, second_worker_path) = persist_external_child_for_restart(
        &harness,
        root_thread_id,
        worker_path.as_str(),
        AgentStatus::Completed(Some("second worker persisted".to_string())),
    )
    .await;
    assert_eq!(first_worker_path, worker_path);
    assert_eq!(second_worker_path, worker_path);

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    let descendants = state_db
        .list_thread_spawn_descendants_with_status(
            root_thread_id,
            DirectionalThreadSpawnEdgeStatus::Open,
        )
        .await
        .expect("persisted descendants should load");
    assert!(
        descendants.contains(&first_worker_id) && descendants.contains(&second_worker_id),
        "both duplicate worker edges should persist",
    );

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let err = Box::pin(restarted_control.resolve_agent_reference(
        root_thread_id,
        &SessionSource::Exec,
        Some(harness.config.clone()),
        worker_path.as_str(),
    ))
    .await
    .expect_err("duplicate persisted path should be rejected");
    assert_matches!(
        err,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == worker_path.as_str()
            && thread_ids.contains(&first_worker_id)
            && thread_ids.contains(&second_worker_id)
    );

    let list_error = Box::pin(
        restarted_control.list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: root_thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: Some(worker_path.to_string()),
        }),
    )
    .await
    .expect_err("directory listing must not choose an arbitrary duplicate");
    assert_matches!(
        list_error,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == worker_path.as_str()
            && thread_ids.contains(&first_worker_id)
            && thread_ids.contains(&second_worker_id)
    );

    let spawn_error = Box::pin(restarted_control.spawn_agent(
        harness.config.clone(),
        text_input("do not materialize a third owner"),
        Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: root_thread_id,
            depth: 1,
            agent_path: Some(worker_path.clone()),
            agent_nickname: None,
            agent_role: Some("worker".to_string()),
        })),
    ))
    .await
    .expect_err("duplicate history must block a new materialization");
    assert_matches!(
        spawn_error,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == worker_path.as_str()
            && thread_ids.contains(&first_worker_id)
            && thread_ids.contains(&second_worker_id)
    );
}

#[test]
fn duplicated_persisted_root_paths_block_restore_list_and_new_materialization() {
    run_large_resume_test(duplicated_persisted_root_paths_test_body);
}

async fn duplicated_persisted_root_paths_test_body() {
    let harness = AgentControlHarness::new().await;
    let owner_path = AgentPath::try_from("/self/owner_dev").expect("owner path");
    let legacy_path = AgentPath::try_from("/self/legacy_owner").expect("legacy path");
    let start_root = |agent_path: AgentPath| crate::thread::StartThreadOptions {
        config: harness.config.clone(),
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
    let first = harness
        .manager
        .start_thread_with_options(start_root(owner_path.clone()))
        .await
        .expect("first root should start");
    let second = harness
        .manager
        .start_thread_with_options(start_root(legacy_path))
        .await
        .expect("second root should start");
    persist_thread_for_tree_resume(&first.thread, "first root persisted").await;
    persist_thread_for_tree_resume(&second.thread, "second root persisted").await;
    second
        .thread
        .update_thread_metadata(
            ThreadMetadataPatch {
                agent_path: Some(Some(owner_path.to_string())),
                ..Default::default()
            },
            /*include_archived*/ false,
        )
        .await
        .expect("test should simulate duplicate persisted root paths");

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resolve_error = restarted_control
        .resolve_agent_reference(
            first.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            owner_path.as_str(),
        )
        .await
        .expect_err("duplicate roots must not restore an arbitrary owner");
    assert_matches!(
        resolve_error,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == owner_path.as_str()
            && thread_ids.contains(&first.thread_id)
            && thread_ids.contains(&second.thread_id)
    );

    let list_error = restarted_control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: first.thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: Some(owner_path.to_string()),
        })
        .await
        .expect_err("duplicate roots must be reported as directory ambiguity");
    assert_matches!(
        list_error,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == owner_path.as_str()
            && thread_ids.contains(&first.thread_id)
            && thread_ids.contains(&second.thread_id)
    );

    let spawn_error = match restarted_manager
        .start_thread_with_options(start_root(owner_path.clone()))
        .await
    {
        Ok(_) => panic!("duplicate roots must block a third thread before materialization"),
        Err(error) => error,
    };
    assert_matches!(
        spawn_error,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == owner_path.as_str()
            && thread_ids.contains(&first.thread_id)
            && thread_ids.contains(&second.thread_id)
    );
    assert!(
        restarted_manager.list_thread_ids().await.is_empty(),
        "rejected materialization must not create a live thread"
    );

    resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        first.thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("an explicit thread-id resume should reconcile the live path owner");
    assert_eq!(
        restarted_control.state.agent_id_for_path(&owner_path),
        Some(first.thread_id)
    );
    let resolved = restarted_control
        .resolve_agent_reference(
            first.thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            owner_path.as_str(),
        )
        .await
        .expect("path lookup should use the explicitly resumed live owner");
    assert_eq!(resolved, first.thread_id);

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    assert!(
        state_db
            .get_thread(first.thread_id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        state_db
            .get_thread(second.thread_id)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn global_list_omits_ambiguous_cwd_root_without_poisoning_other_prefixes() {
    let harness = AgentControlHarness::new().await;
    let first_legacy_path = AgentPath::try_from("/legacy_first").expect("legacy path");
    let second_legacy_path = AgentPath::try_from("/legacy_second").expect("legacy path");
    let self_path = AgentPath::try_from("/self").expect("self path");
    let normal_path = AgentPath::try_from("/normal_project").expect("normal path");
    let duplicate_cwd = harness.config.codex_home.join("duplicated-project");
    let duplicate_path = root_agent_path_from_cwd(duplicate_cwd.as_path())
        .expect("cwd should derive a root agent path");
    let start_root = |agent_path: AgentPath| crate::thread::StartThreadOptions {
        config: harness.config.clone(),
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
    let first = harness
        .manager
        .start_thread_with_options(start_root(first_legacy_path))
        .await
        .expect("first legacy root should start");
    let second = harness
        .manager
        .start_thread_with_options(start_root(second_legacy_path))
        .await
        .expect("second legacy root should start");
    let self_thread = harness
        .manager
        .start_thread_with_options(start_root(self_path.clone()))
        .await
        .expect("self root should start");
    let normal_thread = harness
        .manager
        .start_thread_with_options(start_root(normal_path.clone()))
        .await
        .expect("normal root should start");
    for thread in [
        &first.thread,
        &second.thread,
        &self_thread.thread,
        &normal_thread.thread,
    ] {
        persist_thread_for_tree_resume(thread, "persist root for directory listing").await;
        emit_turn_complete(thread, "root done").await;
        thread
            .codex
            .session
            .flush_rollout()
            .await
            .expect("completed root rollout should flush");
    }
    for thread in [&first.thread, &second.thread] {
        thread
            .update_thread_metadata(
                ThreadMetadataPatch {
                    agent_path: Some(None),
                    cwd: Some(duplicate_cwd.to_path_buf()),
                    ..Default::default()
                },
                /*include_archived*/ false,
            )
            .await
            .expect("test should simulate duplicate cwd-derived persisted roots");
    }

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let all_agents = restarted_control
        .list_agents(first.thread_id, &SessionSource::Exec, None)
        .await
        .expect("unfiltered list should keep non-ambiguous directory entries available");
    assert!(
        all_agents
            .iter()
            .any(|agent| agent.agent_name == self_path.as_str()),
        "normal roots must remain visible"
    );
    assert!(
        all_agents
            .iter()
            .any(|agent| agent.agent_name == normal_path.as_str()),
        "multiple normal roots must remain visible"
    );
    assert!(
        all_agents
            .iter()
            .all(|agent| agent.agent_name != duplicate_path.as_str()),
        "an unfiltered list must not choose an arbitrary duplicate"
    );

    let self_agents = restarted_control
        .list_agents(
            first.thread_id,
            &SessionSource::Exec,
            Some(self_path.as_str()),
        )
        .await
        .expect("an unrelated prefix must be filtered before ambiguity aggregation");
    assert_eq!(
        self_agents
            .iter()
            .map(|agent| agent.agent_name.as_str())
            .collect::<Vec<_>>(),
        vec![self_path.as_str()]
    );

    let ambiguity = restarted_control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: first.thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: Some(duplicate_path.to_string()),
        })
        .await
        .expect_err("an exact duplicate prefix must retain typed ambiguity");
    assert_matches!(
        ambiguity,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == duplicate_path.as_str()
            && thread_ids.contains(&first.thread_id)
            && thread_ids.contains(&second.thread_id)
    );
}

#[test]
fn typed_projects_with_duplicate_cwd_basenames_remain_ambiguous_after_restart() {
    run_large_resume_test(typed_projects_with_duplicate_cwd_basenames_test_body);
}

async fn typed_projects_with_duplicate_cwd_basenames_test_body() {
    let harness = AgentControlHarness::new().await;
    let first_parent = TempDir::new().expect("first parent");
    let second_parent = TempDir::new().expect("second parent");
    let first_cwd = first_parent.path().join("Shared Project");
    let second_cwd = second_parent.path().join("Shared Project");
    std::fs::create_dir_all(&first_cwd).expect("first project cwd");
    std::fs::create_dir_all(&second_cwd).expect("second project cwd");
    let start_project = |cwd: &std::path::Path| {
        let mut config = harness.config.clone();
        config.cwd = cwd.to_path_buf().try_into().expect("absolute cwd");
        crate::thread::StartThreadOptions {
            config,
            initial_history: InitialHistory::New,
            session_source: None,
            agent_metadata: None,
            thread_source: Some(ThreadSource::User),
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        }
    };
    let first = harness
        .manager
        .start_thread_with_options_and_root_mode(
            start_project(&first_cwd),
            Some(protocol::protocol::RootThreadMode::Project),
        )
        .await
        .expect("first typed project should start");
    let second = harness
        .manager
        .start_thread_with_options_and_root_mode(
            start_project(&second_cwd),
            Some(protocol::protocol::RootThreadMode::Project),
        )
        .await
        .expect("second typed project should start");
    for thread in [&first.thread, &second.thread] {
        persist_thread_for_tree_resume(thread, "typed project persisted").await;
        emit_turn_complete(thread, "typed project done").await;
        thread
            .codex
            .session
            .flush_rollout()
            .await
            .expect("typed project rollout should flush");
    }

    let duplicate_path = thread_service_api::project_root_agent_path_from_cwd(first_cwd.as_path());
    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let ambiguity = restarted_control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: first.thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: Some(duplicate_path.to_string()),
        })
        .await
        .expect_err("cold exact-prefix lookup must retain typed Project ambiguity");
    assert_matches!(
        ambiguity,
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } if agent_path == duplicate_path.as_str()
            && thread_ids.contains(&first.thread_id)
            && thread_ids.contains(&second.thread_id)
    );
}

#[tokio::test]
async fn explicit_root_resume_cannot_take_an_active_path_reservation() {
    let harness = AgentControlHarness::new().await;
    let owner_path = AgentPath::try_from("/self/reserved_owner").expect("owner path");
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

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let competing_materialization = restarted_control
        .reserve_root_scope_agent_path(&owner_path)
        .expect("reserve root path before explicit resume");

    let error = resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        root.thread_id,
        SessionSource::Exec,
    )
    .await
    .expect_err("explicit resume must not bypass an active path reservation");
    assert!(error.to_string().contains("already exists"));
    assert!(
        restarted_manager.list_thread_ids().await.is_empty(),
        "path admission must fail before the resumed thread is materialized"
    );

    competing_materialization
        .commit(AgentMetadata {
            agent_id: Some(root.thread_id),
            agent_path: Some(owner_path.clone()),
            ..Default::default()
        })
        .expect("original path reservation should remain committable");
    assert_eq!(
        restarted_control.state.agent_id_for_path(&owner_path),
        Some(root.thread_id)
    );
}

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
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == root.thread_id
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
    replacement
        .reserve_agent_path(&owner_path)
        .expect("rejected resume must release its path reservation");
}

#[test]
fn subagent_resume_rejected_when_parent_starts_closing_before_registration() {
    run_large_resume_test(|| async {
        subagent_resume_rejected_when_parent_starts_closing_before_registration_inner().await
    });
}

async fn subagent_resume_rejected_when_parent_starts_closing_before_registration_inner() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    let child_path = AgentPath::root()
        .join("edge_deletion_race")
        .expect("child path");
    let child_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id,
        depth: 1,
        agent_path: Some(child_path.clone()),
        agent_nickname: None,
        agent_role: Some("worker".to_string()),
    });
    let child = harness
        .manager
        .start_thread_with_options(crate::thread::StartThreadOptions {
            config: harness.config.clone(),
            initial_history: InitialHistory::New,
            session_source: Some(child_source.clone()),
            agent_metadata: Some(AgentMetadata {
                agent_path: Some(child_path.clone()),
                agent_role: Some("worker".to_string()),
                ..Default::default()
            }),
            thread_source: Some(ThreadSource::Subagent),
            dynamic_tools: Vec::new(),
            persist_extended_history: false,
            metrics_service_name: None,
            parent_trace: None,
            environments: Vec::new(),
        })
        .await
        .expect("child should start without using the spawn edge path");
    persist_thread_for_tree_resume(&child.thread, "child persisted").await;
    let rollout = child.thread.rollout_path().expect("persisted rollout");
    let original_history = tokio::fs::read(&rollout).await.unwrap();
    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    state_db
        .set_thread_spawn_edge_status(child.thread_id, DirectionalThreadSpawnEdgeStatus::Closed)
        .await
        .expect("test setup should close the edge created by direct thread start");
    assert!(
        !state_db
            .list_thread_spawn_descendants_with_status(
                parent_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
            )
            .await
            .expect("open descendants should load")
            .contains(&child.thread_id),
        "test setup must not pre-create the edge under review"
    );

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
    let edge_persist_attempts_before = restarted_control
        .thread_spawn_edge_persist_attempts
        .load(std::sync::atomic::Ordering::SeqCst);

    let resume = resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        child.thread_id,
        child_source,
    );
    let close_parent_during_registration = async {
        materialized_rx
            .await
            .expect("resume should pause after materialization");
        assert_eq!(
            restarted_control
                .state
                .begin_agent_subtree_deletion(&[parent_thread_id]),
            AgentSubtreeDeletionAdmission::Started
        );
        continue_tx
            .send(())
            .expect("resume should still be waiting before registration");
    };
    let (resume_result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(resume, close_parent_during_registration)
    })
    .await
    .expect("subagent resume deletion-race handshake should not hang");

    assert_matches!(
        resume_result,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == child.thread_id
    );
    assert!(
        restarted_manager.list_thread_ids().await.is_empty(),
        "rejected subagent resume must remove the materialized live thread"
    );
    assert!(
        state_db
            .get_thread(child.thread_id)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        state_db
            .get_agent_deletion_state(child.thread_id)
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
    assert_eq!(
        restarted_control
            .thread_spawn_edge_persist_attempts
            .load(std::sync::atomic::Ordering::SeqCst),
        edge_persist_attempts_before,
        "commit=false must not attempt to persist a spawn edge"
    );
    assert!(
        !state_db
            .list_thread_spawn_descendants_with_status(
                parent_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
            )
            .await
            .expect("open descendants should load")
            .contains(&child.thread_id),
        "commit=false must not persist a spawn edge"
    );
    while let Ok(event) = thread_created_rx.try_recv() {
        assert!(
            !matches!(
                event,
                thread_service_api::ThreadCreatedEvent::Resumed(thread_id)
                    if thread_id == child.thread_id
            ),
            "commit=false must not emit a resumed notification"
        );
    }

    let mut replacement = restarted_control
        .state
        .reserve_spawn_slot(Some(1))
        .expect("rejected subagent resume must release its spawn slot");
    replacement
        .reserve_agent_path(&child_path)
        .expect("rejected subagent resume must release its path reservation");
}

#[test]
fn native_resume_edge_failure_preserves_history_and_duplicate_cannot_clean_winner() {
    run_large_resume_test(|| async {
        native_resume_edge_failure_preserves_history_and_duplicate_cannot_clean_winner_inner().await
    });
}

async fn native_resume_edge_failure_preserves_history_and_duplicate_cannot_clean_winner_inner() {
    for fail_edge in [false, true] {
        let harness = AgentControlHarness::new().await;
        let (parent_id, parent) = harness.start_thread().await;
        persist_thread_for_tree_resume(&parent, "parent persisted").await;
        let path = AgentPath::root().join("resume_edge").unwrap();
        let source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: parent_id,
            depth: 1,
            agent_path: Some(path.clone()),
            agent_nickname: None,
            agent_role: None,
        });
        let child = harness
            .manager
            .start_thread_with_options(crate::thread::StartThreadOptions {
                config: harness.config.clone(),
                initial_history: InitialHistory::New,
                session_source: Some(source.clone()),
                agent_metadata: Some(AgentMetadata {
                    agent_path: Some(path.clone()),
                    ..Default::default()
                }),
                thread_source: Some(ThreadSource::Subagent),
                dynamic_tools: Vec::new(),
                persist_extended_history: false,
                metrics_service_name: None,
                parent_trace: None,
                environments: Vec::new(),
            })
            .await
            .unwrap();
        persist_thread_for_tree_resume(&child.thread, "existing child history").await;
        let id = child.thread_id;
        let rollout = child.thread.rollout_path().unwrap();
        let original_history = tokio::fs::read(&rollout).await.unwrap();
        let db = harness.state_db.as_ref().unwrap();
        let (manager, control) = harness.restarted_manager_and_control();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (continue_tx, continue_rx) = tokio::sync::oneshot::channel();
        *control.resume_before_registration_hook.lock().unwrap() =
            Some(Arc::new(ResumeBeforeRegistrationHook {
                materialized_tx: StdMutex::new(Some(ready_tx)),
                continue_rx: tokio::sync::Mutex::new(Some(continue_rx)),
            }));
        let resume =
            control.resume_single_agent_from_rollout(harness.config.clone(), id, source.clone());
        let compete = async {
            ready_rx.await.unwrap();
            let materialized = manager.get_thread(id).await.unwrap();
            let live = materialized.codex.session.live_thread().unwrap();
            assert!(
                control
                    .resume_single_agent_from_rollout(harness.config.clone(), id, source)
                    .await
                    .is_err()
            );
            assert!(Arc::ptr_eq(
                &materialized,
                &manager.get_thread(id).await.unwrap()
            ));
            live.flush()
                .await
                .expect("duplicate must not shut down the winner");
            if fail_edge {
                // Fail at the real persisted edge admission boundary after the
                // resumed session exists, without closing the in-memory parent.
                db.set_agent_subtree_deletion_state(&[parent_id], AgentDeletionState::Blocked)
                    .await
                    .unwrap();
            }
            continue_tx.send(()).unwrap();
            materialized
        };
        let (result, materialized) = timeout(Duration::from_secs(5), async {
            tokio::join!(resume, compete)
        })
        .await
        .unwrap();
        let live = materialized.codex.session.live_thread().unwrap();
        if fail_edge {
            assert_matches!(result, Err(CodexErr::ThreadNotFound(target)) if target == parent_id);
            assert!(manager.get_thread(id).await.is_err());
            assert_matches!(live.flush().await,
                Err(thread_store_api::ThreadStoreError::ThreadNotFound { thread_id }) if thread_id == id);
            assert!(control.get_agent_metadata(id).is_none());
            let mut slot = control.state.reserve_spawn_slot(Some(1)).unwrap();
            slot.reserve_agent_path(&path)
                .expect("failed resume releases its path");
        } else {
            assert_eq!(result.unwrap(), id);
            live.flush().await.expect("winning resume stays live");
            assert_eq!(control.state.agent_id_for_path(&path), Some(id));
            manager.shutdown_live_thread(id).await.unwrap();
        }
        assert!(db.get_thread(id).await.unwrap().is_some());
        // Edge admission durably blocks a child of an unavailable parent.
        // Resume cleanup must preserve that fact rather than delete or clear it.
        assert_eq!(
            db.get_agent_deletion_state(id).await.unwrap(),
            if fail_edge {
                Some(AgentDeletionState::Blocked)
            } else {
                None
            }
        );
        assert_eq!(
            db.find_thread_spawn_parent(id).await.unwrap(),
            Some(parent_id)
        );
        assert!(
            db.list_thread_spawn_descendants_with_status(
                parent_id,
                DirectionalThreadSpawnEdgeStatus::Open
            )
            .await
            .unwrap()
            .contains(&id)
        );
        assert!(
            tokio::fs::read(&rollout)
                .await
                .unwrap()
                .starts_with(&original_history)
        );
    }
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
async fn completed_agent_path_can_still_receive_followup_while_registered() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");

    emit_turn_complete(&worker_thread, "done").await;
    sleep(Duration::from_millis(100)).await;

    let resolved_thread_id = harness
        .control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            worker_path.as_str(),
        )
        .await
        .expect("completed worker path should still resolve");
    assert_eq!(resolved_thread_id, worker_thread_id);

    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        worker_path.clone(),
        Vec::new(),
        "followup after completion".to_string(),
        protocol::protocol::InterAgentOperation::Unknown,
    );
    let submission_id = harness
        .control
        .send_inter_agent_communication(resolved_thread_id, communication.clone())
        .await
        .expect("followup should succeed for completed worker");
    assert!(!submission_id.is_empty());

    let expected = (
        worker_thread_id,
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
            let history_items = worker_thread
                .codex
                .session
                .clone_history()
                .await
                .raw_items()
                .to_vec();
            if history_contains_inter_agent_communication(&history_items, &communication) {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed worker should consume the followup in its authoritative session");
}

#[tokio::test]
async fn followup_task_to_completed_child_does_not_emit_old_completion() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    emit_turn_complete(&worker_thread, "done").await;
    let baseline_op_count = harness.manager.captured_ops().len();

    let turn = root_thread.codex.session.new_default_turn().await;
    crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&root_thread.codex.session),
        turn,
        "followup-call".to_string(),
        worker_path.to_string(),
        "please continue".to_string(),
        Vec::new(),
    )
    .await
    .expect("followup_task should enqueue input for completed child");

    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "followup_task and its status read must not deliver an old completion",
    );
    assert!(
        worker_thread.codex.session.has_pending_input().await,
        "followup_task should still enqueue pending input for the child"
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_reports_event_subscription_then_final_status() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();

    let waiting_notification = captured_child_completion_communication(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    )
    .expect("event subscription should notify parent with waiting-event-subscription lifecycle");
    assert_eq!(
        waiting_notification.content,
        "waiting on event subscription"
    );
    assert!(
        !SubagentNotification::matches_text(&waiting_notification.content),
        "new child notification content must not use the legacy raw marker"
    );
    assert_eq!(
        waiting_notification.status,
        Some(AgentStatus::Completed(Some("done".to_string())))
    );
    assert_eq!(
        waiting_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        })
    );
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        1,
        "same waiting-event-subscription lifecycle should not be sent repeatedly"
    );

    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(worker_thread_id, 0);
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        2,
        "waiting-event-subscription followed by final completed should produce one updated notification"
    );
    let final_notification = captured_ops[baseline_op_count..]
        .iter()
        .rev()
        .find_map(|(thread_id, op)| {
            if *thread_id != root_thread_id {
                return None;
            }
            let Op::InterAgentCommunication { communication } = op else {
                return None;
            };
            (communication.author == worker_path
                && communication.recipient == AgentPath::root()
                && communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion)
                .then(|| communication.clone())
        })
        .expect("final child notification should be captured");
    assert_eq!(
        final_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::completed(Some("done".to_string())))
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_reports_system_error_after_waiting_status() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    assert_eq!(
        captured_child_completion_communication(
            &harness.manager.captured_ops()[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        )
        .expect("waiting notification should be captured")
        .lifecycle_status,
        Some(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        })
    );

    emit_system_error(&worker_thread, "model stream failed").await;
    harness
        .manager
        .maybe_notify_parent_of_final_status(worker_thread_id)
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        2,
        "system error should update the existing waiting child notification"
    );
    let system_error_notification = captured_ops[baseline_op_count..]
        .iter()
        .rev()
        .find_map(|(thread_id, op)| {
            if *thread_id != root_thread_id {
                return None;
            }
            let Op::InterAgentCommunication { communication } = op else {
                return None;
            };
            (communication.author == worker_path
                && communication.recipient == AgentPath::root()
                && communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion)
                .then(|| communication.clone())
        })
        .expect("system error child notification should be captured");
    assert_eq!(
        system_error_notification.status,
        Some(AgentStatus::Errored("model stream failed".to_string()))
    );
    assert_eq!(
        system_error_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::system_error(Some(
            "model stream failed".to_string()
        )))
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
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        3,
        "shutdown should clear stale system error and notify parent"
    );
    let shutdown_notification = captured_ops[baseline_op_count..]
        .iter()
        .rev()
        .find_map(|(thread_id, op)| {
            if *thread_id != root_thread_id {
                return None;
            }
            let Op::InterAgentCommunication { communication } = op else {
                return None;
            };
            (communication.author == worker_path
                && communication.recipient == AgentPath::root()
                && communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion)
                .then(|| communication.clone())
        })
        .expect("shutdown child notification should be captured");
    assert_eq!(shutdown_notification.status, Some(AgentStatus::Shutdown));
    assert_eq!(
        shutdown_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Shutdown,
        })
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
    let (_child_thread_id, child_thread) = harness.start_thread().await;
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

#[tokio::test]
async fn post_turn_state_waits_for_active_direct_child_without_active_goal() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let mut config = harness.config.clone();
    let _ = config.features.enable(Feature::MultiAgentV2);
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    harness
        .control
        .spawn_agent(
            config,
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    emit_turn_complete(&root_thread, "parent turn done").await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(root_thread_id, 1);

    assert_eq!(
        root_thread.codex.session.thread_post_turn_state().await,
        ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitChild)
    );
}

#[tokio::test]
async fn post_turn_state_stops_waiting_after_child_completion_is_consumed() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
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
        ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitChild)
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

#[tokio::test]
async fn multi_agent_v2_completion_waits_for_next_turn_after_active_goal_continuation() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();
    assert!(!captured_child_completion(
        &captured_ops[baseline_op_count..],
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
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        0,
        "external goal completion is not a child on_task_finished completion point"
    );

    let next_turn = emit_turn_complete(&worker_thread, "goal follow-up done").await;
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(next_turn.as_ref())
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        1
    );
}

#[tokio::test]
async fn multi_agent_v2_completion_allows_paused_and_budget_limited_goals() {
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
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id: root_thread_id,
                    depth: 1,
                    agent_path: Some(worker_path.clone()),
                    agent_nickname: None,
                    agent_role: Some("explorer".to_string()),
                })),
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
        let captured_ops = harness.manager.captured_ops();
        assert_eq!(
            count_captured_child_completions(
                &captured_ops[baseline_op_count..],
                root_thread_id,
                &worker_path,
                &AgentPath::root(),
            ),
            1,
            "{status:?} should allow child completion"
        );
    }
}

#[tokio::test]
async fn multi_agent_v2_restored_event_subscription_allows_completion() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();
    assert!(captured_child_completion(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));
}

#[tokio::test]
async fn multi_agent_v2_child_notification_reports_wait_command_then_final_status() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();
    let waiting_notification = captured_child_completion_communication(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    )
    .expect("running command should notify parent with waiting-command lifecycle");
    assert_eq!(
        waiting_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Command,
        })
    );
    assert_eq!(waiting_notification.content, "waiting on command");
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        1,
        "same waiting-command lifecycle should not be sent repeatedly"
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
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        2,
        "waiting-command followed by final completed should produce one updated notification"
    );
    let final_notification = captured_ops[baseline_op_count..]
        .iter()
        .rev()
        .find_map(|(thread_id, op)| {
            if *thread_id != root_thread_id {
                return None;
            }
            let Op::InterAgentCommunication { communication } = op else {
                return None;
            };
            (communication.author == worker_path
                && communication.recipient == AgentPath::root()
                && communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion)
                .then(|| communication.clone())
        })
        .expect("final child notification should be captured");
    assert_eq!(
        final_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::completed(Some("done".to_string())))
    );
}

#[tokio::test]
async fn multi_agent_v2_child_notification_reports_unfinished_subagent_then_final_status() {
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let tester_path = worker_path.join("tester").expect("tester path");
    let tester_thread_id = harness
        .control
        .spawn_agent(
            config,
            text_input("hello tester"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(tester_path),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
    let captured_ops = harness.manager.captured_ops();

    let waiting_notification = captured_child_completion_communication(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    )
    .expect("unfinished child should notify parent with waiting-child lifecycle");
    assert_eq!(
        waiting_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Child,
        })
    );
    assert_eq!(waiting_notification.content, "waiting on child");
    worker_thread
        .codex
        .session
        .maybe_notify_parent_of_final_status(worker_turn.as_ref())
        .await;
    let captured_ops = harness.manager.captured_ops();
    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        1,
        "same waiting-child lifecycle should not be sent repeatedly"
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
    let captured_ops = harness.manager.captured_ops();

    assert_eq!(
        count_captured_child_completions(
            &captured_ops[baseline_op_count..],
            root_thread_id,
            &worker_path,
            &AgentPath::root(),
        ),
        2,
        "waiting-child followed by final completed should produce one updated notification"
    );
    let final_notification = captured_ops[baseline_op_count..]
        .iter()
        .rev()
        .find_map(|(thread_id, op)| {
            if *thread_id != root_thread_id {
                return None;
            }
            let Op::InterAgentCommunication { communication } = op else {
                return None;
            };
            (communication.author == worker_path
                && communication.recipient == AgentPath::root()
                && communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion)
                .then(|| communication.clone())
        })
        .expect("final child notification should be captured");
    assert_eq!(
        final_notification.lifecycle_status,
        Some(ThreadLifecycleStatus::completed(Some("done".to_string())))
    );
    assert!(captured_child_completion(
        &captured_ops[baseline_op_count..],
        root_thread_id,
        &worker_path,
        &AgentPath::root(),
    ));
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should be registered");
    let snapshot = child_thread.config_snapshot().await;

    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: seen_parent_thread_id,
        depth,
        agent_nickname,
        agent_role,
        ..
    }) = snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(seen_parent_thread_id, parent_thread_id);
    assert_eq!(depth, 1);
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("researcher".to_string()),
            })),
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
    let (home, mut config) = test_config().await;
    config
        .features
        .enable(Feature::Sqlite)
        .expect("test config should allow sqlite");
    let state_db = init_state_db(&config).await;
    let manager = ThreadService::with_models_provider_home_and_state_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let agent_path = AgentPath::from_string("/root/explorer".to_string())
        .expect("test agent path should be valid");

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(agent_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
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
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: Some(agent_path.clone()),
            agent_nickname: None,
            agent_role: None,
        }),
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
    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: resumed_parent_thread_id,
        depth: resumed_depth,
        agent_path: resumed_agent_path,
        agent_nickname: resumed_nickname,
        agent_role: resumed_role,
        ..
    }) = resumed_snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_eq!(resumed_depth, 1);
    assert_eq!(resumed_agent_path, Some(agent_path));
    assert_eq!(resumed_nickname, Some(original_nickname));
    assert_eq!(resumed_role, Some("explorer".to_string()));

    let _ = harness
        .control
        .shutdown_live_agent(resumed_thread_id)
        .await
        .expect("resumed child shutdown should submit");
}

#[tokio::test]
async fn resume_thread_subagent_restores_stored_agent_path_when_resume_source_omits_it() {
    let (home, mut config) = test_config().await;
    config
        .features
        .enable(Feature::Sqlite)
        .expect("test config should allow sqlite");
    let state_db = init_state_db(&config).await;
    let manager = ThreadService::with_models_provider_home_and_state_for_tests(
        CodexAuth::from_api_key("dummy"),
        config.model_provider.clone(),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        std::sync::Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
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
    let agent_path = AgentPath::from_string("/root/explorer".to_string())
        .expect("test agent path should be valid");

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(agent_path.clone()),
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    persist_thread_for_tree_resume(&child_thread, "persist before resume path test").await;

    let _ = harness
        .control
        .shutdown_live_agent(child_thread_id)
        .await
        .expect("child shutdown should submit");

    let resumed_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        child_thread_id,
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: None,
            agent_nickname: None,
            agent_role: None,
        }),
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
    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: resumed_parent_thread_id,
        depth: resumed_depth,
        agent_path: resumed_agent_path,
        ..
    }) = resumed_snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_eq!(resumed_depth, 1);
    assert_eq!(resumed_agent_path, Some(agent_path));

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

#[tokio::test]
async fn list_agent_subtree_thread_ids_includes_anonymous_and_closed_descendants() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(5);
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let reviewer_path = AgentPath::root().join("reviewer").expect("reviewer path");

    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(
                    worker_path
                        .join("child")
                        .expect("worker child path should be valid"),
                ),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker child spawn should succeed");
    let no_path_child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello anonymous child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("no-path child spawn should succeed");
    let no_path_grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello anonymous grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: no_path_child_thread_id,
                depth: 3,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("no-path grandchild spawn should succeed");
    let _reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello reviewer"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(reviewer_path),
                agent_nickname: None,
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("reviewer spawn should succeed");
    wait_for_live_thread_spawn_children(
        &harness.control,
        worker_thread_id,
        &[worker_child_thread_id, no_path_child_thread_id],
    )
    .await;
    wait_for_live_thread_spawn_children(
        &harness.control,
        no_path_child_thread_id,
        &[no_path_grandchild_thread_id],
    )
    .await;

    let _ = harness
        .control
        .shutdown_live_agent(no_path_grandchild_thread_id)
        .await
        .expect("no-path grandchild shutdown should succeed");

    let mut worker_subtree_thread_ids = harness
        .manager
        .list_agent_subtree_thread_ids(worker_thread_id)
        .await
        .expect("worker subtree thread ids should load");
    worker_subtree_thread_ids.sort_by_key(ToString::to_string);
    let mut expected_worker_subtree_thread_ids = vec![
        worker_thread_id,
        worker_child_thread_id,
        no_path_child_thread_id,
        no_path_grandchild_thread_id,
    ];
    expected_worker_subtree_thread_ids.sort_by_key(ToString::to_string);
    assert_eq!(
        worker_subtree_thread_ids,
        expected_worker_subtree_thread_ids
    );

    let mut no_path_child_subtree_thread_ids = harness
        .manager
        .list_agent_subtree_thread_ids(no_path_child_thread_id)
        .await
        .expect("no-path subtree thread ids should load");
    no_path_child_subtree_thread_ids.sort_by_key(ToString::to_string);
    let mut expected_no_path_child_subtree_thread_ids =
        vec![no_path_child_thread_id, no_path_grandchild_thread_id];
    expected_no_path_child_subtree_thread_ids.sort_by_key(ToString::to_string);
    assert_eq!(
        no_path_child_subtree_thread_ids,
        expected_no_path_child_subtree_thread_ids
    );
}

#[tokio::test]
async fn list_agent_subtree_thread_ids_traverses_mixed_persisted_edge_statuses() {
    let harness = AgentControlHarness::new().await;
    let state_db = harness.state_db.as_ref().expect("state db");
    let parent_thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000801").expect("parent thread id");
    let child_thread_id =
        ThreadId::from_string("00000000-0000-0000-0000-000000000802").expect("child thread id");
    let grandchild_thread_id = ThreadId::from_string("00000000-0000-0000-0000-000000000803")
        .expect("grandchild thread id");

    state_db
        .upsert_thread_spawn_edge(
            parent_thread_id,
            child_thread_id,
            DirectionalThreadSpawnEdgeStatus::Closed,
        )
        .await
        .expect("closed child edge should persist");
    state_db
        .upsert_thread_spawn_edge(
            child_thread_id,
            grandchild_thread_id,
            DirectionalThreadSpawnEdgeStatus::Open,
        )
        .await
        .expect("open grandchild edge should persist");

    let subtree_thread_ids = harness
        .manager
        .list_agent_subtree_thread_ids(parent_thread_id)
        .await
        .expect("subtree thread ids should load");

    assert_eq!(
        subtree_thread_ids,
        vec![parent_thread_id, child_thread_id, grandchild_thread_id]
    );
}

#[tokio::test]
async fn list_agent_directory_includes_source_parent_and_depth_facts() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(4);
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_child_path = worker_path.join("child").expect("worker child path");

    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(worker_child_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker child spawn should succeed");

    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[worker_thread_id])
        .await;
    wait_for_live_thread_spawn_children(
        &harness.control,
        worker_thread_id,
        &[worker_child_thread_id],
    )
    .await;

    let directory = harness
        .control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: parent_thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: None,
        })
        .await
        .expect("directory should list live tree facts");

    let worker = directory
        .entries
        .iter()
        .find(|entry| entry.agent_path.as_deref() == Some(worker_path.as_str()))
        .expect("worker directory entry should exist");
    assert_eq!(worker.thread_id, worker_thread_id);
    assert_eq!(worker.parent_thread_id, Some(parent_thread_id));
    assert_eq!(worker.depth, Some(1));
    assert_eq!(worker.source, AgentDirectoryEntrySource::NativeLive);

    let worker_child = directory
        .entries
        .iter()
        .find(|entry| entry.agent_path.as_deref() == Some(worker_child_path.as_str()))
        .expect("worker child directory entry should exist");
    assert_eq!(worker_child.thread_id, worker_child_thread_id);
    assert_eq!(worker_child.parent_thread_id, Some(worker_thread_id));
    assert_eq!(worker_child.depth, Some(2));
    assert_eq!(worker_child.source, AgentDirectoryEntrySource::NativeLive);
}

#[tokio::test]
async fn exact_thread_directory_metadata_avoids_global_scan_and_preserves_input_order() {
    let harness = AgentControlHarness::new().await;
    let first_thread_id = ThreadId::new();
    let second_thread_id = ThreadId::new();
    let unavailable_thread_id = ThreadId::new();
    for (thread_id, path, message) in [
        (first_thread_id, "/first", "first task"),
        (second_thread_id, "/second", "second task"),
        (unavailable_thread_id, "/unavailable", "hidden task"),
    ] {
        harness
            .control
            .state
            .register_agent_metadata(AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(AgentPath::from_string(path.to_string()).expect("agent path")),
                last_task_message: Some(message.to_string()),
                ..Default::default()
            })
            .expect("agent metadata should register");
    }
    assert_eq!(
        harness
            .control
            .state
            .begin_agent_subtree_deletion(&[unavailable_thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );

    let missing_thread_ids = (0..20).map(|_| ThreadId::new()).collect::<Vec<_>>();
    let mut requested_thread_ids = vec![second_thread_id];
    requested_thread_ids.extend(missing_thread_ids.iter().copied());
    requested_thread_ids.extend([unavailable_thread_id, first_thread_id]);

    let metadata = harness
        .control
        .thread_directory_metadata(requested_thread_ids)
        .await
        .expect("exact directory metadata should load");

    assert_eq!(
        metadata,
        vec![
            ThreadDirectoryMetadata {
                thread_id: second_thread_id,
                last_task_message: Some("second task".to_string()),
            },
            ThreadDirectoryMetadata {
                thread_id: first_thread_id,
                last_task_message: Some("first task".to_string()),
            },
        ]
    );
    assert_eq!(harness.control.global_directory_scan_attempts(), 0);
    assert_eq!(
        harness.control.exact_directory_metadata_reads(),
        missing_thread_ids.len()
    );
}

#[tokio::test]
async fn exact_thread_directory_metadata_prefers_fresh_external_metadata() {
    let harness = AgentControlHarness::new().await;
    let thread_id = ThreadId::new();
    harness
        .control
        .state
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(AgentPath::root()),
            last_task_message: Some("stale native task".to_string()),
            ..Default::default()
        })
        .expect("native agent metadata should register");

    let mut external_run =
        external_root_run(&harness.config, thread_id, SpawnAgentProvider::ClaudeCli);
    external_run.last_task_message = Some("fresh external task".to_string());
    harness.control.external_agents.insert_running(external_run);

    let metadata = harness
        .control
        .thread_directory_metadata(vec![thread_id])
        .await
        .expect("exact directory metadata should load");

    assert_eq!(
        metadata,
        vec![ThreadDirectoryMetadata {
            thread_id,
            last_task_message: Some("fresh external task".to_string()),
        }]
    );
    assert_eq!(harness.control.global_directory_scan_attempts(), 0);
    assert_eq!(harness.control.exact_directory_metadata_reads(), 0);
}

#[test]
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
                                        SubAgentSource::ThreadSpawn {
                                            parent_thread_id: parent_id,
                                            depth,
                                            agent_path: None,
                                            agent_nickname: None,
                                            agent_role: None,
                                        },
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

#[test]
fn delete_agent_subtree_removes_live_and_persisted_directory_facts() {
    run_large_resume_test(|| async {
        delete_agent_subtree_removes_live_and_persisted_directory_facts_inner().await
    });
}

async fn delete_agent_subtree_removes_live_and_persisted_directory_facts_inner() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(4);
    let (root_thread_id, root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let reviewer_path = worker_path.join("reviewer").expect("reviewer path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello reviewer"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(reviewer_path.clone()),
                agent_nickname: None,
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("reviewer spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    let reviewer_thread = harness
        .manager
        .get_thread(reviewer_thread_id)
        .await
        .expect("reviewer thread should exist");
    persist_thread_for_tree_resume(&root_thread, "root persisted").await;
    persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
    persist_thread_for_tree_resume(&reviewer_thread, "reviewer persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, worker_thread_id, &[reviewer_thread_id])
        .await;
    harness
        .manager
        .active_event_subscriptions()
        .set_active_count(reviewer_thread_id, 1);

    assert_eq!(
        harness
            .control
            .state
            .begin_agent_subtree_deletion(&[worker_thread_id, reviewer_thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );
    let in_flight = harness
        .control
        .delete_agent_subtree(worker_thread_id)
        .await
        .expect_err("duplicate in-flight deletion should be blocked");
    assert!(
        in_flight.to_string().contains("already in progress"),
        "unexpected in-flight delete error: {in_flight}",
    );
    assert!(matches!(
        harness
            .control
            .read_agent(root_thread_id, &SessionSource::Exec, worker_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
    assert!(matches!(
        harness
            .control
            .resolve_agent_reference_for_read(
                root_thread_id,
                &SessionSource::Exec,
                worker_path.as_str(),
            )
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
    harness
        .control
        .state
        .cancel_agent_subtree_deletion(&[worker_thread_id, reviewer_thread_id]);

    let deleted = harness
        .control
        .delete_agent_subtree(worker_thread_id)
        .await
        .expect("agent subtree deletion should succeed");
    assert_eq!(deleted.outcome, AgentSubtreeDeleteOutcome::Deleted);
    let mut deleted_ids = deleted.thread_ids;
    deleted_ids.sort_by_key(ToString::to_string);
    let mut expected_ids = vec![worker_thread_id, reviewer_thread_id];
    expected_ids.sort_by_key(ToString::to_string);
    assert_eq!(deleted_ids, expected_ids);

    for thread_id in [worker_thread_id, reviewer_thread_id] {
        assert_eq!(
            harness.control.get_status(thread_id).await,
            AgentStatus::NotFound
        );
        assert!(
            harness.control.get_agent_metadata(thread_id).is_none(),
            "deleted agent metadata should not remain registered",
        );
        assert!(
            harness
                .state_db
                .as_ref()
                .expect("state db")
                .get_thread(thread_id)
                .await
                .expect("thread metadata lookup should succeed")
                .is_none(),
            "deleted thread metadata should be removed",
        );
    }
    assert_eq!(
        harness
            .manager
            .active_event_subscriptions()
            .active_count(reviewer_thread_id),
        0,
    );

    let directory = harness
        .control
        .list_agent_directory(AgentDirectoryListRequest {
            current_thread_id: root_thread_id,
            current_session_source: SessionSource::Exec,
            path_prefix: None,
        })
        .await
        .expect("directory listing should succeed");
    assert!(
        directory.entries.iter().all(|entry| {
            entry.agent_path.as_deref() != Some(worker_path.as_str())
                && entry.agent_path.as_deref() != Some(reviewer_path.as_str())
        }),
        "deleted subtree should not remain listable",
    );
    let resolution = harness
        .control
        .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
            current_thread_id: root_thread_id,
            current_session_source: SessionSource::Exec,
            agent_reference: worker_path.to_string(),
        })
        .await
        .expect("deleted path resolution should complete");
    assert!(matches!(
        resolution,
        AgentReferenceResolution::NotFound { .. }
    ));

    let duplicate = harness
        .control
        .delete_agent_subtree(worker_thread_id)
        .await
        .expect("repeated deletion should be idempotent");
    assert_eq!(duplicate.outcome, AgentSubtreeDeleteOutcome::AlreadyDeleted);

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    Box::pin(restarted_control.resume_single_agent_from_rollout(
        harness.config.clone(),
        root_thread_id,
        SessionSource::Exec,
    ))
    .await
    .expect("root should resume after agent deletion");
    assert!(matches!(
        restarted_control
            .read_agent(root_thread_id, &SessionSource::Exec, worker_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
    assert!(matches!(
        restarted_control
            .resolve_agent_thread_id(
                root_thread_id,
                &SessionSource::Exec,
                Some(harness.config.clone()),
                worker_thread_id,
            )
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
    let restored_root = restarted_manager
        .get_thread(root_thread_id)
        .await
        .expect("restored root should remain live");
    let restored_turn = restored_root.codex.session.new_default_turn().await;
    let followup_error = crate::agent::multi_agent::followup_task_tool(
        Arc::clone(&restored_root.codex.session),
        restored_turn,
        "call-followup-deleted".to_string(),
        worker_thread_id.to_string(),
        "should not deliver".to_string(),
        Vec::new(),
    )
    .await
    .expect_err("deleted thread id should remain not found after restart");
    assert_matches!(
        followup_error,
        FunctionCallError::RespondToModel(message)
            if message == CodexErr::ThreadNotFound(worker_thread_id).to_string()
    );
}

#[test]
fn delete_agent_subtree_rejects_blocked_descendant_without_removing_ancestor() {
    run_large_resume_test(|| async {
        delete_agent_subtree_rejects_blocked_descendant_without_removing_ancestor_inner().await
    });
}

async fn delete_agent_subtree_rejects_blocked_descendant_without_removing_ancestor_inner() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(4);
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let reviewer_path = worker_path.join("reviewer").expect("reviewer path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello reviewer"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(reviewer_path),
                agent_nickname: None,
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("reviewer spawn should succeed");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, worker_thread_id, &[reviewer_thread_id])
        .await;
    harness
        .state_db
        .as_ref()
        .expect("state db")
        .set_agent_subtree_deletion_state(&[reviewer_thread_id], AgentDeletionState::Blocked)
        .await
        .expect("persist blocked descendant");

    let error = harness
        .control
        .delete_agent_subtree(worker_thread_id)
        .await
        .expect_err("blocked descendant should reject ancestor deletion");
    assert!(
        error.to_string().contains("conflicts"),
        "unexpected ancestor delete error: {error}",
    );
    assert!(
        harness
            .control
            .get_agent_metadata(worker_thread_id)
            .is_some(),
        "ancestor registry metadata must remain after rejected deletion",
    );
    assert!(
        harness
            .state_db
            .as_ref()
            .expect("state db")
            .get_thread(worker_thread_id)
            .await
            .expect("worker metadata lookup")
            .is_some(),
        "ancestor persisted metadata must remain after rejected deletion",
    );
    let listed = harness
        .control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list should remain available");
    assert!(
        listed
            .iter()
            .any(|agent| agent.agent_name == worker_path.as_str()),
        "ancestor should remain visible after rejected deletion",
    );
}

#[tokio::test]
async fn delete_agent_subtree_rolls_back_archived_children_when_one_archive_fails() {
    run_large_resume_test(|| async {
        let harness = AgentControlHarness::new().await;
        let (root_thread_id, root_thread) = harness.start_thread().await;
        let worker_path = AgentPath::root().join("worker").expect("worker path");
        let reviewer_path = worker_path.join("reviewer").expect("reviewer path");
        let worker_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id: root_thread_id,
                    depth: 1,
                    agent_path: Some(worker_path),
                    agent_nickname: None,
                    agent_role: Some("worker".to_string()),
                })),
            )
            .await
            .expect("worker spawn should succeed");
        let reviewer_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello reviewer"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id: worker_thread_id,
                    depth: 2,
                    agent_path: Some(reviewer_path),
                    agent_nickname: None,
                    agent_role: Some("reviewer".to_string()),
                })),
            )
            .await
            .expect("reviewer spawn should succeed");
        let worker_thread = harness
            .manager
            .get_thread(worker_thread_id)
            .await
            .expect("worker thread");
        let reviewer_thread = harness
            .manager
            .get_thread(reviewer_thread_id)
            .await
            .expect("reviewer thread");
        persist_thread_for_tree_resume(&root_thread, "root persisted").await;
        persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
        persist_thread_for_tree_resume(&reviewer_thread, "reviewer persisted").await;
        wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
            .await;
        wait_for_live_thread_spawn_children(
            &harness.control,
            worker_thread_id,
            &[reviewer_thread_id],
        )
        .await;

        let worker_rollout = worker_thread.rollout_path().expect("worker rollout path");
        let reviewer_rollout = reviewer_thread
            .rollout_path()
            .expect("reviewer rollout path");
        // Block exactly one child's archive so that child's rename fails while
        // the other child archives successfully.
        occupy_archive_destination(harness.config.codex_home.as_path(), &reviewer_rollout);

        let error = harness
            .control
            .delete_agent_subtree(worker_thread_id)
            .await
            .expect_err("one failed child archive must fail the whole deletion");
        assert!(
            error
                .to_string()
                .contains("failed to move rollout collection"),
            "unexpected delete error: {error}",
        );

        // The successfully archived child must be restored, and the deletion
        // must not be recorded as complete.
        assert!(
            worker_rollout.exists(),
            "archived child must be rolled back after a sibling archive failure"
        );
        assert!(
            reviewer_rollout.exists(),
            "failed child rollout must stay in sessions"
        );
        let db = harness.state_db.as_ref().expect("state db");
        assert_eq!(
            db.get_agent_deletion_state(worker_thread_id)
                .await
                .expect("deletion state"),
            Some(AgentDeletionState::Blocked),
            "an archive failure must leave the subtree unavailable, not deleted"
        );
        assert!(
            db.get_thread(worker_thread_id)
                .await
                .expect("worker metadata")
                .is_some(),
            "rolled-back child metadata must remain"
        );
        let worker_metadata = db
            .get_thread(worker_thread_id)
            .await
            .expect("worker metadata")
            .expect("worker metadata row");
        assert!(
            worker_metadata.archived_at.is_none(),
            "rolled-back child must be unarchived in metadata"
        );
    })
}

#[tokio::test]
async fn delete_agent_subtree_rolls_back_every_archived_child_at_full_concurrency() {
    run_large_resume_test(|| async {
        let mut harness = AgentControlHarness::new().await;
        harness.config.agent_max_threads = Some(4);
        let (root_thread_id, root_thread) = harness.start_thread().await;
        let worker_path = AgentPath::root().join("worker").expect("worker path");
        let worker_thread_id = harness
            .control
            .spawn_agent(
                harness.config.clone(),
                text_input("hello worker"),
                Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id: root_thread_id,
                    depth: 1,
                    agent_path: Some(worker_path.clone()),
                    agent_nickname: None,
                    agent_role: Some("worker".to_string()),
                })),
            )
            .await
            .expect("worker spawn should succeed");

        // Three children plus the worker give exactly four subtree threads,
        // matching AGENT_DELETE_ARCHIVE_CONCURRENCY so every child archives in
        // the same wave. One of them fails, and all successes must roll back.
        let child_ids = ["alpha", "beta", "gamma"];
        let mut spawned = vec![worker_thread_id];
        for name in child_ids {
            let path = worker_path.join(name).expect("child path");
            let child_id = harness
                .control
                .spawn_agent(
                    harness.config.clone(),
                    text_input("hello child"),
                    Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                        parent_thread_id: worker_thread_id,
                        depth: 2,
                        agent_path: Some(path),
                        agent_nickname: None,
                        agent_role: Some("worker".to_string()),
                    })),
                )
                .await
                .expect("child spawn should succeed");
            spawned.push(child_id);
        }

        persist_thread_for_tree_resume(&root_thread, "root persisted").await;
        let mut rollouts = Vec::new();
        for thread_id in &spawned {
            let thread = harness
                .manager
                .get_thread(*thread_id)
                .await
                .expect("subtree thread");
            persist_thread_for_tree_resume(&thread, "subtree persisted").await;
            rollouts.push((*thread_id, thread.rollout_path().expect("rollout path")));
        }
        wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[worker_thread_id])
            .await;
        wait_for_live_thread_spawn_children(&harness.control, worker_thread_id, &spawned[1..])
            .await;

        let (failed_id, failed_rollout) = rollouts
            .iter()
            .find(|(thread_id, _)| *thread_id != worker_thread_id)
            .expect("a non-worker child");
        occupy_archive_destination(harness.config.codex_home.as_path(), failed_rollout);

        let error = harness
            .control
            .delete_agent_subtree(worker_thread_id)
            .await
            .expect_err("one failed child archive must fail the whole deletion");
        assert!(
            error
                .to_string()
                .contains("failed to move rollout collection"),
            "unexpected delete error: {error}",
        );

        let db = harness.state_db.as_ref().expect("state db");
        for (thread_id, rollout) in &rollouts {
            if thread_id == failed_id {
                assert!(
                    rollout.exists(),
                    "failed child rollout must stay in sessions"
                );
                continue;
            }
            assert!(
                rollout.exists(),
                "every successfully archived child must be rolled back to sessions"
            );
            let metadata = db
                .get_thread(*thread_id)
                .await
                .expect("metadata lookup")
                .expect("rolled-back child metadata must remain");
            assert!(
                metadata.archived_at.is_none(),
                "rolled-back child {thread_id} must be unarchived in metadata"
            );
        }
        for thread_id in &spawned {
            assert!(
                db.get_thread(*thread_id)
                    .await
                    .expect("metadata lookup")
                    .is_some(),
                "failed deletion must not remove thread row {thread_id}"
            );
        }
        assert_eq!(
            db.get_agent_deletion_state(worker_thread_id)
                .await
                .expect("deletion state"),
            Some(AgentDeletionState::Blocked),
            "an archive failure must leave the subtree unavailable, not deleted"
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
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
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
    let listed = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list should succeed");
    assert!(
        listed
            .iter()
            .all(|agent| agent.agent_name != worker_path.as_str()),
        "durably blocked agent must not reappear after restart",
    );
    assert!(matches!(
        restarted_control
            .read_agent(root_thread_id, &SessionSource::Exec, worker_thread_id)
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
    assert!(matches!(
        restarted_control
            .resolve_agent_thread_id(
                root_thread_id,
                &SessionSource::Exec,
                Some(harness.config.clone()),
                worker_thread_id,
            )
            .await,
        Err(CodexErr::ThreadNotFound(thread_id)) if thread_id == worker_thread_id
    ));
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
        CodexErr::ThreadNotFound(thread_id) if thread_id == worker_thread_id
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

#[tokio::test]
async fn direct_subagent_paths_returns_only_immediate_canonical_paths() {
    let mut harness = AgentControlHarness::new().await;
    harness.config.agent_max_threads = Some(4);
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let reviewer_path = AgentPath::root().join("reviewer").expect("reviewer path");

    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: worker_thread_id,
                depth: 2,
                agent_path: Some(
                    worker_path
                        .join("child")
                        .expect("worker child path should be valid"),
                ),
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker child spawn should succeed");
    let reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello reviewer"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(reviewer_path.clone()),
                agent_nickname: None,
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("reviewer spawn should succeed");
    let anonymous_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello anonymous"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("anonymous spawn should succeed");
    wait_for_live_thread_spawn_children(
        &harness.control,
        parent_thread_id,
        &[worker_thread_id, reviewer_thread_id, anonymous_thread_id],
    )
    .await;
    wait_for_live_thread_spawn_children(
        &harness.control,
        worker_thread_id,
        &[worker_child_thread_id],
    )
    .await;

    let direct_paths = harness
        .control
        .direct_subagent_paths(parent_thread_id)
        .await;

    assert_eq!(direct_paths, vec![reviewer_path, worker_path]);
}

#[tokio::test]
async fn direct_subagent_paths_include_persisted_children_when_registry_is_empty() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    let worker_thread = harness
        .manager
        .get_thread(worker_thread_id)
        .await
        .expect("worker thread should exist");
    persist_thread_for_tree_resume(&worker_thread, "worker persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[worker_thread_id])
        .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let direct_paths = restarted_control
        .direct_subagent_paths(parent_thread_id)
        .await;

    assert_eq!(direct_paths, vec![worker_path]);
}

#[tokio::test]
async fn direct_subagent_paths_use_live_source_when_registry_metadata_is_missing() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("worker spawn should succeed");
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[worker_thread_id])
        .await;

    harness
        .control
        .state
        .release_spawned_thread(worker_thread_id);

    let direct_paths = harness
        .control
        .direct_subagent_paths(parent_thread_id)
        .await;
    assert_eq!(direct_paths, vec![worker_path]);
}

#[tokio::test]
async fn resolving_loaded_agent_rehydrates_missing_path_registration() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let reviewer_path = AgentPath::root().join("reviewer").expect("reviewer path");
    let reviewer_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: root_thread_id,
        depth: 1,
        agent_path: Some(reviewer_path.clone()),
        agent_nickname: Some("reviewer".to_string()),
        agent_role: Some("reviewer".to_string()),
    });
    let reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("review"),
            Some(reviewer_source),
        )
        .await
        .expect("reviewer spawn");
    let reviewer_thread = harness
        .manager
        .get_thread(reviewer_thread_id)
        .await
        .expect("reviewer is loaded");
    persist_thread_for_tree_resume(&reviewer_thread, "reviewer persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[reviewer_thread_id])
        .await;
    harness
        .control
        .state
        .release_spawned_thread(reviewer_thread_id);
    assert_eq!(
        harness.control.state.agent_id_for_path(&reviewer_path),
        None
    );

    let resolved = harness
        .control
        .resolve_agent_reference(
            root_thread_id,
            &SessionSource::Exec,
            Some(harness.config.clone()),
            reviewer_path.as_str(),
        )
        .await
        .expect("loaded reviewer should rehydrate its exact path registration");
    assert_eq!(resolved, reviewer_thread_id);
    assert_eq!(
        harness.control.state.agent_id_for_path(&reviewer_path),
        Some(reviewer_thread_id)
    );
    harness
        .manager
        .get_thread(reviewer_thread_id)
        .await
        .expect("rehydration must reuse the loaded thread");
}

#[tokio::test]
async fn durable_close_of_unloaded_agent_releases_path_for_exact_respawn() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, root_thread) = harness.start_thread().await;
    assert!(
        harness
            .control
            .resolve_open_agent_target_for_close(
                root_thread_id,
                &SessionSource::Exec,
                &root_thread_id.to_string(),
            )
            .await
            .is_err(),
        "root threads do not have a closeable incoming spawn edge"
    );
    let reviewer_path = AgentPath::root().join("reviewer").expect("reviewer path");
    let reviewer_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("old review"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(reviewer_path.clone()),
                agent_nickname: Some("reviewer".to_string()),
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("old reviewer spawn");
    let reviewer_thread = harness
        .manager
        .get_thread(reviewer_thread_id)
        .await
        .expect("old reviewer is loaded");
    persist_thread_for_tree_resume(&reviewer_thread, "old reviewer persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[reviewer_thread_id])
        .await;
    harness
        .control
        .shutdown_live_agent(reviewer_thread_id)
        .await
        .expect("simulate an unloaded persisted reviewer");

    let (close_target, close_metadata) = harness
        .control
        .resolve_open_agent_target_for_close(
            root_thread_id,
            &SessionSource::Exec,
            reviewer_path.as_str(),
        )
        .await
        .expect("open persisted reviewer remains closeable without restore");
    assert_eq!(close_target, reviewer_thread_id);
    assert_eq!(
        close_metadata.agent_path.as_ref(),
        Some(&reviewer_path),
        "cold close resolution must retain persisted event metadata"
    );
    let close_turn = root_thread.codex.session.new_default_turn().await;
    crate::agent::multi_agent::close_agent_tool(
        Arc::clone(&root_thread.codex.session),
        close_turn,
        "cold-close-call".to_string(),
        reviewer_path.to_string(),
    )
    .await
    .expect("tool entry durably closes an unloaded persisted reviewer");

    let replacement_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("new review"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(reviewer_path.clone()),
                agent_nickname: Some("reviewer".to_string()),
                agent_role: Some("reviewer".to_string()),
            })),
        )
        .await
        .expect("closed path should be reusable");
    assert_ne!(replacement_thread_id, reviewer_thread_id);
    assert_eq!(
        harness.control.state.agent_id_for_path(&reviewer_path),
        Some(replacement_thread_id)
    );
    assert!(
        harness
            .control
            .resolve_open_agent_target_for_close(
                root_thread_id,
                &SessionSource::Exec,
                &reviewer_thread_id.to_string(),
            )
            .await
            .is_err(),
        "closed old reviewer is no longer an open close target"
    );
}

#[tokio::test]
async fn persisted_open_ancestry_rejects_a_child_below_a_closed_parent_edge() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let parent_path = AgentPath::root().join("parent").expect("parent path");
    let parent_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("parent"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(parent_path.clone()),
                agent_nickname: Some("parent".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("parent spawn");
    let child_path = parent_path.join("child").expect("child path");
    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 2,
                agent_path: Some(child_path),
                agent_nickname: Some("child".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("child spawn");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[parent_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    assert!(
        harness
            .control
            .persisted_agent_has_open_ancestry(child_thread_id)
            .await
            .expect("open ancestry lookup"),
        "root -> parent -> child is initially fully open"
    );

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    assert!(
        state_db
            .transition_thread_spawn_edge_status(
                parent_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
                DirectionalThreadSpawnEdgeStatus::Closed,
            )
            .await
            .expect("close parent incoming edge")
    );
    assert!(
        !harness
            .control
            .persisted_agent_has_open_ancestry(child_thread_id)
            .await
            .expect("closed ancestry lookup"),
        "child direct edge stays open but its closed ancestor makes it unreachable"
    );
}

#[tokio::test]
async fn post_transition_stabilization_claims_a_late_published_live_child() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let parent_path = AgentPath::root().join("parent").expect("parent path");
    let parent_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("parent"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(parent_path.clone()),
                agent_nickname: Some("parent".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("parent spawn");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[parent_thread_id])
        .await;
    let external_config = ExternalSpawnConfig::from_config(&harness.config);
    let old_child_id = ThreadId::new();
    let old_child_path = parent_path.join("old").expect("old child path");
    let old_child_metadata = AgentMetadata {
        agent_id: Some(old_child_id),
        agent_path: Some(old_child_path.clone()),
        ..Default::default()
    };
    let runtime = harness
        .control
        .upgrade()
        .expect("manager should be available");
    runtime
        .register_external_live_thread_snapshot(
            old_child_id,
            external_live_thread_snapshot(
                &external_config,
                old_child_id,
                external_session_source_for(
                    parent_thread_id,
                    2,
                    old_child_path,
                    SpawnAgentProvider::CodexCli,
                ),
                &old_child_metadata,
            ),
            AgentStatus::Running,
        )
        .await;
    let mut claimed_thread_ids = vec![parent_thread_id, old_child_id];
    assert_eq!(
        harness
            .control
            .state
            .begin_agent_subtree_deletion(&claimed_thread_ids),
        AgentSubtreeDeletionAdmission::Started
    );
    harness
        .control
        .stabilize_closing_agent_subtree(parent_thread_id, &mut claimed_thread_ids)
        .await
        .expect("pre-transition stabilization");
    assert!(
        ThreadLifecycleRuntime::remove_live_thread(runtime.as_ref(), old_child_id).await,
        "remove old child snapshot"
    );

    let late_child_id = ThreadId::new();
    let late_child_path = parent_path.join("late").expect("late child path");
    let late_child_source = external_session_source_for(
        parent_thread_id,
        2,
        late_child_path.clone(),
        SpawnAgentProvider::CodexCli,
    );
    let late_child_metadata = AgentMetadata {
        agent_id: Some(late_child_id),
        agent_path: Some(late_child_path),
        ..Default::default()
    };
    runtime
        .register_external_live_thread_snapshot(
            late_child_id,
            external_live_thread_snapshot(
                &external_config,
                late_child_id,
                late_child_source,
                &late_child_metadata,
            ),
            AgentStatus::Running,
        )
        .await;

    let state_db = harness
        .state_db
        .as_ref()
        .expect("sqlite state db should be available");
    assert!(
        state_db
            .transition_thread_spawn_edge_status(
                parent_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
                DirectionalThreadSpawnEdgeStatus::Closed,
            )
            .await
            .expect("close parent incoming edge")
    );
    harness
        .control
        .stabilize_closing_agent_subtree(parent_thread_id, &mut claimed_thread_ids)
        .await
        .expect("post-transition stabilization");
    assert!(
        claimed_thread_ids.contains(&old_child_id),
        "gate ownership must retain children that leave the live snapshot"
    );
    assert!(
        claimed_thread_ids.contains(&late_child_id),
        "snapshot published after the first stabilization must join the shutdown claim"
    );
    harness
        .control
        .state
        .cancel_agent_subtree_deletion(&claimed_thread_ids);
    assert!(!harness.control.state.agent_is_deleting(old_child_id));
    assert!(!harness.control.state.agent_is_deleting(late_child_id));
}

#[tokio::test]
async fn persisted_final_agent_path_rejects_sequential_spawn_after_restart() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let worker_path = AgentPath::root().join("worker").expect("worker path");
    let old_worker_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello old worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("old worker spawn should succeed");
    let old_worker_thread = harness
        .manager
        .get_thread(old_worker_thread_id)
        .await
        .expect("old worker thread should exist");
    persist_thread_for_tree_resume(&old_worker_thread, "old worker persisted").await;
    emit_turn_complete(&old_worker_thread, "old done").await;
    old_worker_thread
        .codex
        .session
        .flush_rollout()
        .await
        .expect("old worker rollout should flush");
    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[old_worker_thread_id])
        .await;

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let error = restarted_control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello new worker"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: root_thread_id,
                depth: 1,
                agent_path: Some(worker_path.clone()),
                agent_nickname: Some("worker".to_string()),
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect_err("persisted final path owner should reject a replacement spawn");
    assert!(
        error
            .to_string()
            .contains("already belongs to persisted thread"),
        "unexpected error: {error}"
    );

    let listed_agents = restarted_control
        .list_agents(root_thread_id, &SessionSource::Exec, None)
        .await
        .expect("list agents should succeed");
    let matching_agents = listed_agents
        .iter()
        .filter(|agent| agent.agent_name == worker_path.to_string())
        .collect::<Vec<_>>();
    assert_eq!(matching_agents.len(), 1);
    assert_eq!(
        matching_agents[0].lifecycle_status,
        ThreadLifecycleStatus::completed(Some("old done".to_string())),
        "the persisted final owner should remain authoritative in the listing",
    );

    let direct_paths = restarted_control
        .direct_subagent_paths(root_thread_id)
        .await;
    assert_eq!(direct_paths, vec![worker_path]);
}

#[tokio::test]
async fn shutdown_agent_tree_closes_live_descendants() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let _ = harness
        .control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown should succeed");

    assert_eq!(
        harness.control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let shutdown_ids = harness
        .manager
        .captured_ops()
        .into_iter()
        .filter_map(|(thread_id, op)| matches!(op, Op::Shutdown).then_some(thread_id))
        .collect::<Vec<_>>();
    let mut expected_shutdown_ids = vec![parent_thread_id, child_thread_id, grandchild_thread_id];
    expected_shutdown_ids.sort_by_key(std::string::ToString::to_string);
    let mut shutdown_ids = shutdown_ids;
    shutdown_ids.sort_by_key(std::string::ToString::to_string);
    assert_eq!(shutdown_ids, expected_shutdown_ids);
}

#[tokio::test]
async fn external_close_parent_removes_live_external_descendants() {
    let harness = AgentControlHarness::new().await;
    let (root_thread_id, _root_thread) = harness.start_thread().await;
    let parent_thread_id = ThreadId::new();
    let child_thread_id = ThreadId::new();
    let grandchild_thread_id = ThreadId::new();

    for (thread_id, parent_id, depth, path) in [
        (parent_thread_id, root_thread_id, 1, "/root/external_parent"),
        (
            child_thread_id,
            parent_thread_id,
            2,
            "/root/external_parent/child",
        ),
        (
            grandchild_thread_id,
            child_thread_id,
            3,
            "/root/external_parent/child/grandchild",
        ),
    ] {
        let agent_path = AgentPath::try_from(path).expect("agent path");
        let session_source = external_session_source_for(
            parent_id,
            depth,
            agent_path.clone(),
            SpawnAgentProvider::ClaudeCli,
        );
        let external_config = ExternalSpawnConfig::from_config(&harness.config);
        let agent_metadata = AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(agent_path.clone()),
            agent_nickname: Some("claude_cli".to_string()),
            agent_role: Some("claude_cli".to_string()),
            counted: true,
            ..Default::default()
        };
        harness
            .control
            .upgrade()
            .expect("manager should be available")
            .register_external_live_thread_snapshot(
                thread_id,
                external_live_thread_snapshot(
                    &external_config,
                    thread_id,
                    session_source.clone(),
                    &agent_metadata,
                ),
                AgentStatus::Running,
            )
            .await;
        harness
            .control
            .persist_thread_spawn_edge_for_source(thread_id, Some(&session_source))
            .await
            .expect("persist external thread spawn edge");
        harness
            .control
            .external_agents
            .insert_running(ExternalAgentRun {
                thread_id,
                parent_thread_id: parent_id,
                agent_path,
                provider: SpawnAgentProvider::ClaudeCli,
                depth,
                spawn_config: Some(ExternalSpawnConfig::from_config(&harness.config)),
                input_sink: None,
                live_thread: None,
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: None,
                abort_handle: None,
            });
    }

    wait_for_live_thread_spawn_children(&harness.control, root_thread_id, &[parent_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let _ = harness
        .control
        .close_agent(parent_thread_id)
        .await
        .expect("external parent close should succeed");

    for thread_id in [parent_thread_id, child_thread_id, grandchild_thread_id] {
        assert!(
            harness.control.external_agents.get(thread_id).is_none(),
            "external live run should be removed for {thread_id}",
        );
        assert_eq!(
            harness.control.get_status(thread_id).await,
            AgentStatus::NotFound
        );
    }
}

#[tokio::test]
async fn shutdown_agent_tree_closes_descendants_when_started_at_child() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, _parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let _ = harness
        .control
        .close_agent(child_thread_id)
        .await
        .expect("child close should succeed");

    let _ = harness
        .control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown should succeed");

    assert_eq!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );

    let shutdown_ids = harness
        .manager
        .captured_ops()
        .into_iter()
        .filter_map(|(thread_id, op)| matches!(op, Op::Shutdown).then_some(thread_id))
        .collect::<Vec<_>>();
    let mut expected_shutdown_ids = vec![parent_thread_id, child_thread_id, grandchild_thread_id];
    expected_shutdown_ids.sort_by_key(std::string::ToString::to_string);
    let mut shutdown_ids = shutdown_ids;
    shutdown_ids.sort_by_key(std::string::ToString::to_string);
    assert_eq!(shutdown_ids, expected_shutdown_ids);
}

#[test]
fn resume_agent_from_rollout_does_not_reopen_closed_descendants() {
    run_large_resume_test(|| async {
        resume_agent_from_rollout_does_not_reopen_closed_descendants_inner().await
    });
}

async fn resume_agent_from_rollout_does_not_reopen_closed_descendants_inner() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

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

    let resumed_parent_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        parent_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("single-thread resume should succeed");
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_ne!(
        harness.control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let _ = harness
        .control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown after resume should succeed");
}

#[tokio::test]
async fn resume_closed_child_reopens_open_descendants() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let _ = harness
        .control
        .close_agent(child_thread_id)
        .await
        .expect("child close should succeed");

    let resumed_child_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        child_thread_id,
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth: 1,
            agent_path: None,
            agent_nickname: None,
            agent_role: None,
        }),
    )
    .await
    .expect("child resume should succeed");
    assert_eq!(resumed_child_thread_id, child_thread_id);
    assert_ne!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let _ = harness
        .control
        .close_agent(child_thread_id)
        .await
        .expect("child close after resume should succeed");
    let _ = harness
        .control
        .shutdown_live_agent(parent_thread_id)
        .await
        .expect("parent shutdown should succeed");
}

#[test]
fn resume_agent_from_rollout_reopens_open_descendants_after_manager_shutdown() {
    run_large_resume_test(|| async {
        resume_agent_from_rollout_reopens_open_descendants_after_manager_shutdown_inner().await
    });
}

async fn resume_agent_from_rollout_reopens_open_descendants_after_manager_shutdown_inner() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let report = harness
        .manager
        .shutdown_all_threads_bounded(Duration::from_secs(5))
        .await;
    assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
    assert_eq!(report.timed_out, Vec::<ThreadId>::new());

    let (_restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resumed_parent_thread_id = resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        parent_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("tree resume should succeed");
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_ne!(
        restarted_control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        restarted_control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        restarted_control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let _ = restarted_control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown after subtree resume should succeed");
}

#[test]
fn resume_agent_from_rollout_uses_edge_data_when_descendant_metadata_source_is_stale() {
    run_large_resume_test(|| async {
        resume_agent_from_rollout_uses_edge_data_when_descendant_metadata_source_is_stale_inner()
            .await
    });
}

async fn resume_agent_from_rollout_uses_edge_data_when_descendant_metadata_source_is_stale_inner() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let state_db = grandchild_thread
        .state_db()
        .expect("sqlite state db should be available");
    let mut stale_metadata = state_db
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild metadata query should succeed")
        .expect("grandchild metadata should exist");
    stale_metadata.source =
        serde_json::to_string(&SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id: ThreadId::new(),
            depth: 99,
            agent_path: None,
            agent_nickname: None,
            agent_role: Some("worker".to_string()),
        }))
        .expect("stale session source should serialize");
    state_db
        .upsert_thread(&stale_metadata)
        .await
        .expect("stale grandchild metadata should persist");

    let report = harness
        .manager
        .shutdown_all_threads_bounded(Duration::from_secs(5))
        .await;
    assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
    assert_eq!(report.timed_out, Vec::<ThreadId>::new());

    let (restarted_manager, restarted_control) = harness.restarted_manager_and_control();
    let resumed_parent_thread_id = resume_agent_from_rollout_boxed(
        &restarted_control,
        harness.config.clone(),
        parent_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("tree resume should succeed");
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_ne!(
        restarted_control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        restarted_control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_ne!(
        restarted_control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let resumed_grandchild_snapshot = restarted_manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("resumed grandchild thread should exist")
        .config_snapshot()
        .await;
    let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: resumed_parent_thread_id,
        depth: resumed_depth,
        ..
    }) = resumed_grandchild_snapshot.session_source
    else {
        panic!("expected thread-spawn sub-agent source");
    };
    assert_eq!(resumed_parent_thread_id, child_thread_id);
    assert_eq!(resumed_depth, 2);

    let _ = restarted_control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown after subtree resume should succeed");
}

#[test]
fn resume_agent_from_rollout_skips_descendants_when_parent_resume_fails() {
    run_large_resume_test(|| async {
        resume_agent_from_rollout_skips_descendants_when_parent_resume_fails_inner().await
    });
}

async fn resume_agent_from_rollout_skips_descendants_when_parent_resume_fails_inner() {
    let harness = AgentControlHarness::new().await;
    let (parent_thread_id, parent_thread) = harness.start_thread().await;

    let child_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello child"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("explorer".to_string()),
            })),
        )
        .await
        .expect("child spawn should succeed");
    let grandchild_thread_id = harness
        .control
        .spawn_agent(
            harness.config.clone(),
            text_input("hello grandchild"),
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id: child_thread_id,
                depth: 2,
                agent_path: None,
                agent_nickname: None,
                agent_role: Some("worker".to_string()),
            })),
        )
        .await
        .expect("grandchild spawn should succeed");

    let child_thread = harness
        .manager
        .get_thread(child_thread_id)
        .await
        .expect("child thread should exist");
    let grandchild_thread = harness
        .manager
        .get_thread(grandchild_thread_id)
        .await
        .expect("grandchild thread should exist");
    persist_thread_for_tree_resume(&parent_thread, "parent persisted").await;
    persist_thread_for_tree_resume(&child_thread, "child persisted").await;
    persist_thread_for_tree_resume(&grandchild_thread, "grandchild persisted").await;
    wait_for_live_thread_spawn_children(&harness.control, parent_thread_id, &[child_thread_id])
        .await;
    wait_for_live_thread_spawn_children(&harness.control, child_thread_id, &[grandchild_thread_id])
        .await;

    let child_rollout_path = child_thread
        .rollout_path()
        .expect("child thread should have rollout path");
    let report = harness
        .manager
        .shutdown_all_threads_bounded(Duration::from_secs(5))
        .await;
    assert_eq!(report.submit_failed, Vec::<ThreadId>::new());
    assert_eq!(report.timed_out, Vec::<ThreadId>::new());
    tokio::fs::remove_file(&child_rollout_path)
        .await
        .expect("child rollout path should be removable");

    let resumed_parent_thread_id = resume_agent_from_rollout_boxed(
        &harness.control,
        harness.config.clone(),
        parent_thread_id,
        SessionSource::Exec,
    )
    .await
    .expect("root resume should succeed");
    assert_eq!(resumed_parent_thread_id, parent_thread_id);
    assert_ne!(
        harness.control.get_status(parent_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(child_thread_id).await,
        AgentStatus::NotFound
    );
    assert_eq!(
        harness.control.get_status(grandchild_thread_id).await,
        AgentStatus::NotFound
    );

    let _ = harness
        .control
        .shutdown_agent_tree(parent_thread_id)
        .await
        .expect("tree shutdown after partial subtree resume should succeed");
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
#[tokio::test]
#[serial_test::serial(compact_trigger_trace)]
async fn child_status_probe_emits_only_when_gate_is_on() {
    use std::sync::Arc;
    use std::sync::Mutex as StdMutex;

    struct ResetGate(std::path::PathBuf);
    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
            model_service::initialize_provider_phase_trace(&self.0);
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
    let flag = home.path().join("diagnostics/provider-phase-trace.flag");
    std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
    let _reset = ResetGate(home.path().to_path_buf());

    // Gate on: the event is emitted with the expected fields.
    std::fs::write(&flag, b"1").unwrap();
    model_service::initialize_provider_phase_trace(home.path());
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
    model_service::initialize_provider_phase_trace(home.path());
    let (captured, _guard) = capture();
    probe_once().await;
    let logged = String::from_utf8_lossy(&captured.lock().unwrap()).into_owned();
    assert!(
        !logged.contains("child_status_probe"),
        "gate off must stay silent: {logged}"
    );
}
