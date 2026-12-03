use super::*;
use crate::outgoing_message::OutgoingEnvelope;
use crate::outgoing_message::OutgoingMessage;
use crate::thread_state::ThreadStateManager;
use crate::thread_status::ThreadWatchManager;
use analytics::AnalyticsEventsClient;
use app_server_protocol::ServerNotification;
use state::DirectionalThreadSpawnEdgeStatus;
use tempfile::TempDir;
use thread_service_api::LiveThreadInfo;
use thread_service_api::ThreadServiceFuture;
use thread_store::CreateThreadParams;
use thread_store::InMemoryThreadStore;
use thread_store::ThreadEventPersistenceMode;
use thread_store::ThreadPersistenceMetadata;
use tokio::sync::mpsc;

fn tid(raw: &str) -> ThreadId {
    ThreadId::from_string(raw).expect("valid thread id")
}

#[test]
fn merge_subtree_thread_ids_keeps_receiver_first_and_dedups() {
    let receiver = tid("00000000-0000-0000-0000-000000000001");
    let child = tid("00000000-0000-0000-0000-000000000002");
    let grandchild = tid("00000000-0000-0000-0000-000000000003");
    let merged = merge_subtree_thread_ids(receiver, vec![receiver, grandchild, child, child]);
    assert_eq!(merged, vec![receiver, grandchild, child]);
}

#[test]
fn merge_subtree_thread_ids_without_descendants_keeps_only_receiver() {
    let receiver = tid("00000000-0000-0000-0000-000000000001");
    assert_eq!(merge_subtree_thread_ids(receiver, Vec::new()), vec![receiver]);
}

struct FakeInspection {
    live: std::sync::Mutex<std::collections::HashSet<ThreadId>>,
}

impl FakeInspection {
    fn new(live: impl IntoIterator<Item = ThreadId>) -> Arc<Self> {
        Arc::new(Self {
            live: std::sync::Mutex::new(live.into_iter().collect()),
        })
    }
}

impl LiveThreadInspectionRuntime for FakeInspection {
    fn list_live_thread_ids<'a>(&'a self) -> ThreadServiceFuture<'a, Vec<ThreadId>> {
        let ids = self.live.lock().unwrap().iter().copied().collect();
        Box::pin(async move { ids })
    }
    fn is_live_thread_loaded<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, bool> {
        let loaded = self.live.lock().unwrap().contains(&thread_id);
        Box::pin(async move { loaded })
    }
    fn live_thread_info<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<LiveThreadInfo>> {
        Box::pin(async { panic!("not used") })
    }
    fn live_thread_snapshot<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::LiveThreadSnapshot>,
    > {
        Box::pin(async { panic!("not used") })
    }
    fn live_thread_config_snapshot<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::ThreadConfigSnapshot>,
    > {
        Box::pin(async { panic!("not used") })
    }
    fn live_thread_config_refresh_snapshot<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::LiveThreadConfigRefreshSnapshot>,
    > {
        Box::pin(async { panic!("not used") })
    }
    fn live_thread_feature_enabled<'a>(
        &'a self,
        _thread_id: ThreadId,
        _feature: features::Feature,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<bool>> {
        Box::pin(async { panic!("not used") })
    }
}

struct FakeLifecycle;

impl ThreadLifecycleRuntime for FakeLifecycle {
    fn shutdown_all_threads_bounded<'a>(
        &'a self,
        _timeout: Duration,
    ) -> ThreadServiceFuture<'a, thread_service_api::ThreadShutdownReport> {
        Box::pin(async { thread_service_api::ThreadShutdownReport::default() })
    }
    fn shutdown_all_threads_for_runtime_teardown_bounded<'a>(
        &'a self,
        _timeout: Duration,
    ) -> ThreadServiceFuture<'a, thread_service_api::ThreadShutdownReport> {
        Box::pin(async { thread_service_api::ThreadShutdownReport::default() })
    }
    fn shutdown_live_thread<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<String>> {
        Box::pin(async { Ok(String::new()) })
    }
    fn remove_live_thread<'a>(&'a self, _thread_id: ThreadId) -> ThreadServiceFuture<'a, bool> {
        Box::pin(async { true })
    }
    fn subscribe_thread_created(
        &self,
    ) -> tokio::sync::broadcast::Receiver<thread_service_api::ThreadCreatedEvent> {
        let (_tx, rx) = tokio::sync::broadcast::channel(1);
        rx
    }
    fn live_thread_agent_status<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<AgentStatus>> {
        Box::pin(async { Ok(AgentStatus::Shutdown) })
    }
    fn live_thread_runtime_status<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::ThreadRuntimeStatus>,
    > {
        Box::pin(async { Ok(thread_service_api::ThreadRuntimeStatus::Complete) })
    }
    fn subscribe_live_thread_status<'a>(
        &'a self,
        _thread_id: ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<tokio::sync::watch::Receiver<AgentStatus>>,
    > {
        Box::pin(async {
            let (_tx, rx) = tokio::sync::watch::channel(AgentStatus::Shutdown);
            Ok(rx)
        })
    }
    fn active_event_subscriptions(
        &self,
    ) -> Arc<thread_service_api::ActiveEventSubscriptionTracker> {
        Arc::new(thread_service_api::ActiveEventSubscriptionTracker::default())
    }
}

struct FakeDirectory {
    subtrees: std::sync::Mutex<std::collections::HashMap<ThreadId, Vec<ThreadId>>>,
}

impl FakeDirectory {
    fn new(subtrees: impl IntoIterator<Item = (ThreadId, Vec<ThreadId>)>) -> Arc<Self> {
        Arc::new(Self {
            subtrees: std::sync::Mutex::new(subtrees.into_iter().collect()),
        })
    }
}

impl ThreadAgentDirectoryRuntime for FakeDirectory {
    fn list_agent_directory<'a>(
        &'a self,
        _request: thread_service_api::AgentDirectoryListRequest,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::AgentDirectoryListResult>,
    > {
        Box::pin(async { panic!("not used") })
    }
    fn resolve_agent_reference_in_directory<'a>(
        &'a self,
        _request: thread_service_api::AgentReferenceResolutionRequest,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<thread_service_api::AgentReferenceResolution>,
    > {
        Box::pin(async { panic!("not used") })
    }
    fn list_agent_subtree_thread_ids<'a>(
        &'a self,
        thread_id: ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<Vec<ThreadId>>> {
        let ids = self
            .subtrees
            .lock()
            .unwrap()
            .get(&thread_id)
            .cloned()
            .unwrap_or_default();
        Box::pin(async move { Ok(ids) })
    }
    fn thread_directory_metadata<'a>(
        &'a self,
        _thread_ids: Vec<ThreadId>,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<Vec<thread_service_api::ThreadDirectoryMetadata>>,
    > {
        Box::pin(async { panic!("not used") })
    }
}

async fn create_thread(store: &InMemoryThreadStore, thread_id: ThreadId) {
    store
        .create_thread(CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: protocol::protocol::SessionSource::Exec,
            thread_source: None,
            base_instructions: protocol::models::BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: ThreadPersistenceMetadata {
                cwd: None,
                model_provider: "test-provider".to_string(),
                memory_mode: protocol::protocol::ThreadMemoryMode::Enabled,
                root_agent_role: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: ThreadEventPersistenceMode::Limited,
        })
        .await
        .expect("create thread");
}

struct Harness {
    deps: CloseAgentArchiveDeps,
    store: Arc<InMemoryThreadStore>,
    rx: mpsc::Receiver<OutgoingEnvelope>,
}

fn build_harness(
    store: Arc<InMemoryThreadStore>,
    inspection: Arc<FakeInspection>,
    directory: Arc<FakeDirectory>,
    state_db: Option<rollout::StateDbHandle>,
) -> Harness {
    let (tx, rx) = mpsc::channel(16);
    let outgoing = Arc::new(OutgoingMessageSender::new(
        tx,
        AnalyticsEventsClient::disabled(),
    ));
    let deps = CloseAgentArchiveDeps {
        archive: ThreadArchiveDeps {
            live_thread_inspection: inspection,
            thread_lifecycle_runtime: Arc::new(FakeLifecycle),
            outgoing,
            pending_thread_unloads: Arc::new(Mutex::new(HashSet::new())),
            thread_state_manager: ThreadStateManager::new(),
            thread_watch_manager: ThreadWatchManager::new(),
        },
        thread_store: store.clone(),
        thread_agent_directory_runtime: directory,
        thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks::new(),
        state_db,
    };
    Harness { deps, store, rx }
}

fn drain_archived(rx: &mut mpsc::Receiver<OutgoingEnvelope>) -> Vec<String> {
    let mut archived = Vec::new();
    while let Ok(envelope) = rx.try_recv() {
        let message = match envelope {
            OutgoingEnvelope::Broadcast { message } => message,
            OutgoingEnvelope::ToConnection { message, .. } => message,
        };
        if let OutgoingMessage::AppServerNotification(ServerNotification::ThreadArchived(
            notification,
        )) = message
        {
            archived.push(notification.thread_id);
        }
    }
    archived
}


async fn state_db(codex_home: &std::path::Path) -> Arc<state::StateRuntime> {
    let db = state::StateRuntime::init(codex_home.to_path_buf(), "test-provider".into())
        .await
        .expect("init state db");
    db.mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill complete");
    db
}

#[tokio::test]
async fn archives_receiver_and_subtree_once_and_notifies() {
    let home = TempDir::new().unwrap();
    let db = state_db(home.path()).await;
    let receiver = tid("00000000-0000-0000-0000-000000000001");
    let child = tid("00000000-0000-0000-0000-000000000002");
    let unrelated = tid("00000000-0000-0000-0000-000000000003");
    let parent = tid("00000000-0000-0000-0000-0000000000aa");
    db.upsert_thread_spawn_edge(parent, receiver, DirectionalThreadSpawnEdgeStatus::Closed)
        .await
        .unwrap();

    let store = Arc::new(InMemoryThreadStore::default());
    for id in [receiver, child, unrelated] {
        create_thread(&store, id).await;
    }
    let directory = FakeDirectory::new([(receiver, vec![child])]);
    let inspection = FakeInspection::new([]);
    let mut harness = build_harness(store.clone(), inspection, directory, Some(db as rollout::StateDbHandle));

    assert!(harness.deps.should_archive(receiver).await);
    let archived = harness
        .deps
        .archive_closed_agent_subtree(receiver)
        .await;
    assert_eq!(archived, vec![receiver, child]);

    let mut expected = vec![receiver.to_string(), child.to_string()];
    let mut got = drain_archived(&mut harness.rx);
    expected.sort();
    got.sort();
    assert_eq!(got, expected);

    let unrelated_thread = store
        .read_thread(ReadThreadParams {
            thread_id: unrelated,
            include_archived: true,
            include_history: false,
        })
        .await
        .unwrap();
    assert!(unrelated_thread.archived_at.is_none());

    // Re-archiving is a no-op: no new archive calls, no new notifications.
    let calls_before = store.calls().await.archive_thread;
    let again = harness
        .deps
        .archive_closed_agent_subtree(receiver)
        .await;
    assert!(again.is_empty());
    assert_eq!(store.calls().await.archive_thread, calls_before);
    assert!(drain_archived(&mut harness.rx).is_empty());
}

#[tokio::test]
async fn skips_archive_when_receiver_still_live() {
    let home = TempDir::new().unwrap();
    let db = state_db(home.path()).await;
    let receiver = tid("00000000-0000-0000-0000-000000000010");
    let parent = tid("00000000-0000-0000-0000-0000000000bb");
    // Even a Closed edge must not archive a still-live receiver: a running agent
    // is never torn down by the archive side effect.
    db.upsert_thread_spawn_edge(parent, receiver, DirectionalThreadSpawnEdgeStatus::Closed)
        .await
        .unwrap();
    let store = Arc::new(InMemoryThreadStore::default());
    create_thread(&store, receiver).await;
    let inspection = FakeInspection::new([receiver]);
    let directory = FakeDirectory::new([]);
    let harness = build_harness(store.clone(), inspection, directory, Some(db as rollout::StateDbHandle));

    assert!(!harness.deps.should_archive(receiver).await);
    assert_eq!(store.calls().await.archive_thread, 0);
}

#[tokio::test]
async fn archives_when_edge_closed_even_if_pre_close_status_was_errored() {
    // Regression for the pre-close status trap: an agent that errored but stayed
    // live can still be closed successfully. The authoritative signal is the
    // Closed spawn edge + non-live receiver, not the (stale) pre-close status.
    let home = TempDir::new().unwrap();
    let db = state_db(home.path()).await;
    let receiver = tid("00000000-0000-0000-0000-000000000020");
    let parent = tid("00000000-0000-0000-0000-0000000000cc");
    db.upsert_thread_spawn_edge(parent, receiver, DirectionalThreadSpawnEdgeStatus::Closed)
        .await
        .unwrap();
    let store = Arc::new(InMemoryThreadStore::default());
    create_thread(&store, receiver).await;
    let inspection = FakeInspection::new([]);
    let directory = FakeDirectory::new([]);
    let harness = build_harness(store.clone(), inspection, directory, Some(db as rollout::StateDbHandle));

    assert!(harness.deps.should_archive(receiver).await);
}

#[tokio::test]
async fn does_not_archive_when_edge_still_open() {
    // A failed close leaves the edge Open; archiving would remove a thread that
    // is still an active (if idle/cold) agent.
    let home = TempDir::new().unwrap();
    let db = state_db(home.path()).await;
    let receiver = tid("00000000-0000-0000-0000-000000000040");
    let parent = tid("00000000-0000-0000-0000-0000000000dd");
    db.upsert_thread_spawn_edge(parent, receiver, DirectionalThreadSpawnEdgeStatus::Open)
        .await
        .unwrap();
    let store = Arc::new(InMemoryThreadStore::default());
    create_thread(&store, receiver).await;
    let inspection = FakeInspection::new([]);
    let directory = FakeDirectory::new([]);
    let harness = build_harness(store.clone(), inspection, directory, Some(db as rollout::StateDbHandle));

    assert!(!harness.deps.should_archive(receiver).await);
    assert_eq!(store.calls().await.archive_thread, 0);
}

#[tokio::test]
async fn falls_back_to_liveness_without_state_db() {
    // No durable edge to consult: the liveness fact alone decides.
    let receiver = tid("00000000-0000-0000-0000-000000000050");
    let store = Arc::new(InMemoryThreadStore::default());
    create_thread(&store, receiver).await;
    let inspection = FakeInspection::new([]);
    let directory = FakeDirectory::new([]);
    let harness = build_harness(store.clone(), inspection, directory, None);

    assert!(harness.deps.should_archive(receiver).await);
}

#[tokio::test]
async fn archive_failure_does_not_propagate_and_still_notifies_successes() {
    let home = TempDir::new().unwrap();
    let db = state_db(home.path()).await;
    let receiver = tid("00000000-0000-0000-0000-000000000030");
    let child = tid("00000000-0000-0000-0000-000000000031");
    let parent = tid("00000000-0000-0000-0000-0000000000ee");
    db.upsert_thread_spawn_edge(parent, receiver, DirectionalThreadSpawnEdgeStatus::Closed)
        .await
        .unwrap();
    let store = Arc::new(InMemoryThreadStore::default());
    // Only the receiver exists; the child read fails, so it is skipped without
    // aborting the receiver's archive or notification.
    create_thread(&store, receiver).await;
    let directory = FakeDirectory::new([(receiver, vec![child])]);
    let inspection = FakeInspection::new([]);
    let mut harness = build_harness(store.clone(), inspection, directory, Some(db as rollout::StateDbHandle));

    let archived = harness
        .deps
        .archive_closed_agent_subtree(receiver)
        .await;
    assert_eq!(archived, vec![receiver]);
    assert_eq!(
        drain_archived(&mut harness.rx),
        vec![receiver.to_string()]
    );
}
