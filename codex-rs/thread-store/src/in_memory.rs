use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;

use chrono::DateTime;
use chrono::Utc;
use protocol::ThreadId;
use protocol::protocol::AskForApproval;
use protocol::protocol::RolloutItem;
use protocol::protocol::SandboxPolicy;
use protocol::subscriptions::PersistedSubscription;

use crate::AppendThreadItemsParams;
use crate::ArchiveThreadParams;
use crate::CreateThreadParams;
use crate::ListThreadsParams;
use crate::LoadThreadHistoryParams;
use crate::ReadThreadByRolloutPathParams;
use crate::ReadThreadParams;
use crate::ReadThreadProviderFactsParams;
use crate::ResumeThreadParams;
use crate::StoredThread;
use crate::StoredThreadHistory;
use crate::ThreadMetadataPatch;
use crate::ThreadPage;
use crate::ThreadStore;
use crate::ThreadStoreError;
use crate::ThreadStoreFuture;
use crate::ThreadStoreResult;
use crate::ThreadTitleUpdate;
use crate::ThreadTitleUpdateOutcome;
use crate::UpdateThreadMetadataParams;

static IN_MEMORY_THREAD_STORES: OnceLock<Mutex<HashMap<String, Arc<InMemoryThreadStore>>>> =
    OnceLock::new();

fn stores() -> &'static Mutex<HashMap<String, Arc<InMemoryThreadStore>>> {
    IN_MEMORY_THREAD_STORES.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ListItemsParams;
    use crate::ListTurnsParams;
    use crate::SortDirection;
    use crate::StoredTurnItemsView;
    use crate::ThreadEventPersistenceMode;
    use crate::ThreadPersistenceMetadata;
    use protocol::models::BaseInstructions;
    use protocol::protocol::RootThreadMode;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadMemoryMode;

    fn chat_thread_params(thread_id: ThreadId) -> CreateThreadParams {
        CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: SessionSource::Exec,
            thread_source: None,
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: ThreadPersistenceMetadata {
                cwd: None,
                model_provider: "test-provider".to_string(),
                memory_mode: ThreadMemoryMode::Enabled,
                root_agent_role: None,
                root_agent_role_description: None,
                root_agent_role_instructions: None,
                root_agent_path: None,
                root_thread_mode: Some(RootThreadMode::Chat),
            },
            event_persistence_mode: ThreadEventPersistenceMode::Limited,
        }
    }

    #[tokio::test]
    async fn default_turn_pagination_methods_return_unsupported() {
        let store = InMemoryThreadStore::default();
        let thread_id = ThreadId::default();

        let turns_err = store
            .list_turns(ListTurnsParams {
                thread_id,
                include_archived: true,
                cursor: None,
                page_size: 10,
                sort_direction: SortDirection::Asc,
                items_view: StoredTurnItemsView::Summary,
            })
            .await
            .expect_err("default list_turns should be unsupported");
        assert!(matches!(
            turns_err,
            ThreadStoreError::Unsupported {
                operation: "list_turns"
            }
        ));

        let items_err = store
            .list_items(ListItemsParams {
                thread_id,
                turn_id: "turn_1".to_string(),
                include_archived: true,
                cursor: None,
                page_size: 10,
                sort_direction: SortDirection::Asc,
            })
            .await
            .expect_err("default list_items should be unsupported");
        assert!(matches!(
            items_err,
            ThreadStoreError::Unsupported {
                operation: "list_items"
            }
        ));
    }

    #[tokio::test]
    async fn read_new_thread_preserves_create_time_root_thread_mode() {
        let store = InMemoryThreadStore::default();
        let thread_id = ThreadId::default();
        store
            .create_thread(chat_thread_params(thread_id))
            .await
            .expect("create Chat thread");

        let stored = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread before first append");
        assert_eq!(stored.root_thread_mode, Some(RootThreadMode::Chat));
    }

    /// Forwards the trait methods `read_thread_provider_facts` depends on, so the trait default is
    /// exercised. Optional trait methods keep their default behavior.
    struct DefaultFactsStore(InMemoryThreadStore);

    macro_rules! forward {
        ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
            $(
                fn $name(&self, $($arg: $ty),*) -> ThreadStoreFuture<'_, ThreadStoreResult<$ret>> {
                    self.0.$name($($arg),*)
                }
            )*
        };
    }

    impl ThreadStore for DefaultFactsStore {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        forward! {
            create_thread(params: CreateThreadParams) -> ();
            resume_thread(params: ResumeThreadParams) -> ();
            append_items(params: AppendThreadItemsParams) -> ();
            persist_thread(thread_id: ThreadId) -> ();
            flush_thread(thread_id: ThreadId) -> ();
            shutdown_thread(thread_id: ThreadId) -> ();
            discard_thread(thread_id: ThreadId) -> ();
            load_history(params: LoadThreadHistoryParams) -> StoredThreadHistory;
            read_thread(params: ReadThreadParams) -> StoredThread;
            read_thread_by_rollout_path(params: ReadThreadByRolloutPathParams) -> StoredThread;
            list_threads(params: ListThreadsParams) -> ThreadPage;
            update_thread_metadata(params: UpdateThreadMetadataParams) -> StoredThread;
            archive_thread(params: ArchiveThreadParams) -> ();
            unarchive_thread(params: ArchiveThreadParams) -> StoredThread;
        }

        fn set_thread_title_if_absent(
            &self,
            thread_id: ThreadId,
            title: String,
            include_archived: bool,
        ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadTitleUpdate>> {
            self.0
                .set_thread_title_if_absent(thread_id, title, include_archived)
        }
    }

    #[tokio::test]
    async fn default_provider_facts_read_keeps_metadata_but_never_returns_history() {
        let inner = InMemoryThreadStore::default();
        let thread_id = ThreadId::default();
        inner
            .create_thread(chat_thread_params(thread_id))
            .await
            .expect("create thread");
        inner
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![protocol::protocol::RolloutItem::EventMsg(
                    protocol::protocol::EventMsg::UserMessage(
                        protocol::protocol::UserMessageEvent {
                            message: "hello".to_string(),
                            images: None,
                            local_images: Vec::new(),
                            skills: Vec::new(),
                            text_elements: Vec::new(),
                        },
                    ),
                )],
            })
            .await
            .expect("append item");
        let store = DefaultFactsStore(inner);

        let with_history = store
            .0
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("history read");
        assert!(
            with_history.history.is_some(),
            "precondition: history must be non-empty before the default impl drops it"
        );

        let facts = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: false,
            })
            .await
            .expect("default provider facts read");
        assert!(facts.history.is_none(), "default impl must drop history");
        assert_eq!(facts.thread_id, thread_id);
        assert_eq!(facts.model_provider, "test");
    }
}

fn stores_guard() -> MutexGuard<'static, HashMap<String, Arc<InMemoryThreadStore>>> {
    match stores().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Recorded call counts for [`InMemoryThreadStore`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub struct InMemoryThreadStoreCalls {
    pub create_thread: usize,
    pub resume_thread: usize,
    pub append_items: usize,
    pub persist_thread: usize,
    pub flush_thread: usize,
    pub shutdown_thread: usize,
    pub discard_thread: usize,
    pub load_history: usize,
    pub read_thread: usize,
    pub read_thread_provider_facts: usize,
    pub read_thread_by_rollout_path: usize,
    pub list_threads: usize,
    pub update_thread_metadata: usize,
    pub archive_thread: usize,
    pub unarchive_thread: usize,
}

/// In-memory [`ThreadStore`] implementation for tests and debug configs.
///
/// Test and debug configs can select this store by id, letting tests exercise
/// config-driven non-local persistence without requiring the real remote gRPC
/// service.
#[derive(Default)]
pub struct InMemoryThreadStore {
    state: tokio::sync::Mutex<InMemoryThreadStoreState>,
}

#[derive(Default)]
struct InMemoryThreadStoreState {
    #[cfg(any(test, feature = "test-support"))]
    calls: InMemoryThreadStoreCalls,
    fail_next_metadata_updates: usize,
    #[cfg(any(test, feature = "test-support"))]
    fail_next_thread_subscription_reads: usize,
    created_threads: HashMap<ThreadId, CreateThreadParams>,
    histories: HashMap<ThreadId, Vec<RolloutItem>>,
    metadata_updates: HashMap<ThreadId, ThreadMetadataPatch>,
    names: HashMap<ThreadId, Option<String>>,
    rollout_paths: HashMap<PathBuf, ThreadId>,
    /// Threads that have been archived through [`ThreadStore::archive_thread`].
    ///
    /// Read paths surface this as `StoredThread::archived_at`, mirroring the
    /// local store so archive/idempotency logic behaves identically against the
    /// in-memory store in tests.
    archived_threads: HashMap<ThreadId, DateTime<Utc>>,
}

impl InMemoryThreadStore {
    /// Returns the store associated with `id`, creating it if needed.
    pub fn for_id(id: impl Into<String>) -> Arc<Self> {
        let id = id.into();
        let mut stores = stores_guard();
        stores
            .entry(id)
            .or_insert_with(|| Arc::new(Self::default()))
            .clone()
    }

    /// Removes a shared in-memory store for `id`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn remove_id(id: &str) -> Option<Arc<Self>> {
        stores_guard().remove(id)
    }

    /// Returns the calls observed by this store.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn calls(&self) -> InMemoryThreadStoreCalls {
        self.state.lock().await.calls.clone()
    }

    #[cfg(test)]
    pub(crate) async fn fail_next_metadata_updates(&self, count: usize) {
        self.state.lock().await.fail_next_metadata_updates = count;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn fail_next_thread_subscription_reads(&self, count: usize) {
        self.state.lock().await.fail_next_thread_subscription_reads = count;
    }
}

impl ThreadStore for InMemoryThreadStore {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn create_thread(
        &self,
        params: CreateThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.create_thread += 1;
            }
            state.histories.entry(params.thread_id).or_default();
            state.created_threads.insert(params.thread_id, params);
            Ok(())
        })
    }

    fn resume_thread(
        &self,
        params: ResumeThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.resume_thread += 1;
            }
            state.histories.entry(params.thread_id).or_default();
            if let Some(rollout_path) = params.rollout_path {
                state.rollout_paths.insert(rollout_path, params.thread_id);
            }
            Ok(())
        })
    }

    fn append_items(
        &self,
        params: AppendThreadItemsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.append_items += 1;
            }
            state
                .histories
                .entry(params.thread_id)
                .or_default()
                .extend(params.items);
            Ok(())
        })
    }

    fn persist_thread(&self, _thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg(any(test, feature = "test-support"))]
            {
                let mut state = self.state.lock().await;
                state.calls.persist_thread += 1;
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _state = self.state.lock().await;
            Ok(())
        })
    }

    fn flush_thread(&self, _thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg(any(test, feature = "test-support"))]
            {
                let mut state = self.state.lock().await;
                state.calls.flush_thread += 1;
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _state = self.state.lock().await;
            Ok(())
        })
    }

    fn shutdown_thread(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg(any(test, feature = "test-support"))]
            {
                let mut state = self.state.lock().await;
                state.calls.shutdown_thread += 1;
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _state = self.state.lock().await;
            Ok(())
        })
    }

    fn discard_thread(&self, _thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg(any(test, feature = "test-support"))]
            {
                let mut state = self.state.lock().await;
                state.calls.discard_thread += 1;
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _state = self.state.lock().await;
            Ok(())
        })
    }

    fn load_history(
        &self,
        params: LoadThreadHistoryParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.load_history += 1;
            }
            let items = state.histories.get(&params.thread_id).cloned().ok_or(
                ThreadStoreError::ThreadNotFound {
                    thread_id: params.thread_id,
                },
            )?;
            Ok(StoredThreadHistory {
                thread_id: params.thread_id,
                items,
            })
        })
    }

    fn read_restart_history_items(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<RolloutItem>>> {
        Box::pin(async move {
            let state = self.state.lock().await;
            let items = state
                .histories
                .get(&thread_id)
                .ok_or(ThreadStoreError::ThreadNotFound { thread_id })?;
            Ok(items
                .iter()
                .filter(|item| rollout::is_restart_history_item(item))
                .cloned()
                .collect())
        })
    }

    fn read_thread(
        &self,
        params: ReadThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.read_thread += 1;
            }
            stored_thread_from_state(&state, params.thread_id, params.include_history)
        })
    }

    fn read_thread_provider_facts(
        &self,
        params: ReadThreadProviderFactsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.read_thread_provider_facts += 1;
            }
            stored_thread_from_state(&state, params.thread_id, /*include_history*/ false)
        })
    }

    fn read_thread_by_rollout_path(
        &self,
        params: ReadThreadByRolloutPathParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.read_thread_by_rollout_path += 1;
            }
            let Some(thread_id) = state.rollout_paths.get(&params.rollout_path).copied() else {
                return Err(ThreadStoreError::InvalidRequest {
                    message: format!(
                        "in-memory thread store does not know rollout path {}",
                        params.rollout_path.display()
                    ),
                });
            };
            stored_thread_from_state(&state, thread_id, params.include_history)
        })
    }

    fn list_threads(
        &self,
        _params: ListThreadsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadPage>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.list_threads += 1;
            }
            let mut items = state
                .created_threads
                .keys()
                .map(|thread_id| {
                    stored_thread_from_state(&state, *thread_id, /*include_history*/ false)
                })
                .collect::<ThreadStoreResult<Vec<_>>>()?;
            items.sort_by_key(|item| item.thread_id.to_string());
            Ok(ThreadPage {
                items,
                next_cursor: None,
            })
        })
    }

    fn update_thread_metadata(
        &self,
        params: UpdateThreadMetadataParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.update_thread_metadata += 1;
            }
            if state.fail_next_metadata_updates > 0 {
                state.fail_next_metadata_updates -= 1;
                return Err(ThreadStoreError::Internal {
                    message: "injected metadata update failure".to_string(),
                });
            }
            let mut patch = params.patch;
            if let Some(name) = patch.name.clone() {
                state.names.insert(params.thread_id, name);
            }
            if let Some(title) = patch.title.clone() {
                let has_name = state
                    .names
                    .get(&params.thread_id)
                    .and_then(Option::as_deref)
                    .is_some_and(|name| !name.trim().is_empty());
                if has_name {
                    patch.title = None;
                } else {
                    state.names.insert(params.thread_id, Some(title));
                }
            }
            state
                .metadata_updates
                .entry(params.thread_id)
                .or_default()
                .merge(patch);
            stored_thread_from_state(&state, params.thread_id, /*include_history*/ false)
        })
    }

    fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: String,
        _include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadTitleUpdate>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.update_thread_metadata += 1;
            }
            if state.fail_next_metadata_updates > 0 {
                state.fail_next_metadata_updates -= 1;
                return Err(ThreadStoreError::Internal {
                    message: "injected metadata update failure".to_string(),
                });
            }
            let stored = stored_thread_from_state(&state, thread_id, /*include_history*/ false)?;
            if stored.root_thread_mode != Some(protocol::protocol::RootThreadMode::Chat) {
                return Ok(ThreadTitleUpdate {
                    thread: stored,
                    outcome: ThreadTitleUpdateOutcome::AlreadyNamed,
                });
            }
            let has_name = state
                .names
                .get(&thread_id)
                .and_then(Option::as_deref)
                .is_some_and(|name| !name.trim().is_empty());
            let outcome = if has_name {
                ThreadTitleUpdateOutcome::AlreadyNamed
            } else {
                state.names.insert(thread_id, Some(title.clone()));
                state.metadata_updates.entry(thread_id).or_default().title = Some(title);
                ThreadTitleUpdateOutcome::Applied
            };
            let thread =
                stored_thread_from_state(&state, thread_id, /*include_history*/ false)?;
            Ok(ThreadTitleUpdate { thread, outcome })
        })
    }

    fn read_thread_subscriptions(
        &self,
        thread_id: ThreadId,
        _include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            if state.fail_next_thread_subscription_reads > 0 {
                state.fail_next_thread_subscription_reads -= 1;
                return Err(ThreadStoreError::Internal {
                    message: "injected thread subscription read failure".to_string(),
                });
            }
            Ok(state
                .metadata_updates
                .get(&thread_id)
                .and_then(|metadata| metadata.subscriptions.clone()))
        })
    }

    fn list_thread_ids_with_active_subscriptions(
        &self,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<ThreadId>>> {
        Box::pin(async move {
            let state = self.state.lock().await;
            let mut thread_ids = state
                .metadata_updates
                .iter()
                .filter_map(|(thread_id, metadata)| {
                    metadata
                        .subscriptions
                        .as_ref()
                        .is_some_and(|subscriptions| !subscriptions.is_empty())
                        .then_some(*thread_id)
                })
                .collect::<Vec<_>>();
            thread_ids.sort_by_key(std::string::ToString::to_string);
            Ok(thread_ids)
        })
    }

    fn archive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.archive_thread += 1;
            }
            if state.created_threads.contains_key(&params.thread_id) {
                state
                    .archived_threads
                    .entry(params.thread_id)
                    .or_insert_with(Utc::now);
            }
            Ok(())
        })
    }

    fn unarchive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
            let mut state = self.state.lock().await;
            #[cfg(any(test, feature = "test-support"))]
            {
                state.calls.unarchive_thread += 1;
            }
            state.archived_threads.remove(&params.thread_id);
            stored_thread_from_state(&state, params.thread_id, /*include_history*/ false)
        })
    }
}

fn stored_thread_from_state(
    state: &InMemoryThreadStoreState,
    thread_id: ThreadId,
    include_history: bool,
) -> ThreadStoreResult<StoredThread> {
    let created = state
        .created_threads
        .get(&thread_id)
        .ok_or(ThreadStoreError::ThreadNotFound { thread_id })?;
    let history_items = state.histories.get(&thread_id).cloned().unwrap_or_default();
    let history = include_history.then(|| StoredThreadHistory {
        thread_id,
        items: history_items.clone(),
    });
    let name = state.names.get(&thread_id).cloned().flatten();
    let metadata = state.metadata_updates.get(&thread_id);
    let rollout_path = state
        .rollout_paths
        .iter()
        .find_map(|(path, mapped_thread_id)| {
            (*mapped_thread_id == thread_id).then(|| path.clone())
        });

    Ok(StoredThread {
        thread_id,
        rollout_path: metadata
            .and_then(|metadata| metadata.rollout_path.clone())
            .or(rollout_path),
        forked_from_id: created.forked_from_id,
        preview: metadata
            .and_then(|metadata| metadata.preview.clone())
            .unwrap_or_default(),
        name,
        model_provider: metadata
            .and_then(|metadata| metadata.model_provider.clone())
            .unwrap_or_else(|| "test".to_string()),
        model: metadata.and_then(|metadata| metadata.model.clone()),
        reasoning_effort: metadata.and_then(|metadata| metadata.reasoning_effort.clone()),
        created_at: metadata
            .and_then(|metadata| metadata.created_at)
            .unwrap_or_else(Utc::now),
        updated_at: metadata
            .and_then(|metadata| metadata.updated_at)
            .unwrap_or_else(Utc::now),
        archived_at: state.archived_threads.get(&thread_id).copied(),
        cwd: metadata
            .and_then(|metadata| metadata.cwd.clone())
            .unwrap_or_default(),
        cli_version: metadata
            .and_then(|metadata| metadata.cli_version.clone())
            .unwrap_or_else(|| "test".to_string()),
        source: metadata
            .and_then(|metadata| metadata.source.clone())
            .unwrap_or_else(|| created.source.clone()),
        thread_source: metadata
            .and_then(|metadata| metadata.thread_source)
            .unwrap_or(created.thread_source),
        root_thread_mode: metadata
            .and_then(|metadata| metadata.root_thread_mode)
            .or(created.metadata.root_thread_mode),
        system_thread: metadata.and_then(|metadata| metadata.system_thread),
        agent_nickname: metadata.and_then(|metadata| metadata.agent_nickname.clone().flatten()),
        agent_role: metadata.and_then(|metadata| metadata.agent_role.clone().flatten()),
        agent_role_description: metadata
            .and_then(|metadata| metadata.agent_role_description.clone().flatten()),
        agent_role_instructions: metadata
            .and_then(|metadata| metadata.agent_role_instructions.clone().flatten()),
        applied_base_instructions: metadata
            .and_then(|metadata| metadata.applied_base_instructions.clone().flatten()),
        agent_path: metadata.and_then(|metadata| metadata.agent_path.clone().flatten()),
        git_info: metadata.and_then(git_info_from_patch),
        approval_mode: metadata
            .and_then(|metadata| metadata.approval_mode)
            .unwrap_or(AskForApproval::Never),
        sandbox_policy: metadata
            .and_then(|metadata| metadata.sandbox_policy.clone())
            .unwrap_or_else(SandboxPolicy::new_read_only_policy),
        token_usage: metadata.and_then(|metadata| metadata.token_usage.clone()),
        first_user_message: metadata.and_then(|metadata| metadata.first_user_message.clone()),
        thread_status: None,
        skills: metadata
            .and_then(|metadata| metadata.skills.clone())
            .unwrap_or_default(),
        history,
    })
}

fn git_info_from_patch(patch: &ThreadMetadataPatch) -> Option<protocol::protocol::GitInfo> {
    let git_info = patch.git_info.as_ref()?;
    let sha = git_info.sha.clone().flatten();
    let branch = git_info.branch.clone().flatten();
    let origin_url = git_info.origin_url.clone().flatten();
    if sha.is_none() && branch.is_none() && origin_url.is_none() {
        return None;
    }
    Some(protocol::protocol::GitInfo {
        commit_hash: sha.as_deref().map(git_info::GitSha::new),
        branch,
        repository_url: origin_url,
    })
}
