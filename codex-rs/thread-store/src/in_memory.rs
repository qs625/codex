use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;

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

    #[tokio::test]
    async fn mismatched_title_check_does_not_consume_registered_handoff() {
        let store = InMemoryThreadStore::default();
        let thread_id = ThreadId::default();
        store
            .create_thread(chat_thread_params(thread_id))
            .await
            .expect("create Chat thread");
        store
            .register_thread_title_initialization(
                thread_id,
                "First accepted message".to_string(),
                1,
            )
            .await;
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    title: Some("First accepted message".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("metadata sync applies title");

        let mismatched = store
            .set_thread_title_if_absent(
                thread_id,
                "Stale competing title".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("mismatched title check");
        assert_eq!(mismatched.outcome, ThreadTitleUpdateOutcome::AlreadyNamed);

        let matching = store
            .set_thread_title_if_absent(
                thread_id,
                "First accepted message".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("matching consumer should retain the handoff");
        assert_eq!(matching.outcome, ThreadTitleUpdateOutcome::Applied);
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
    calls: InMemoryThreadStoreCalls,
    fail_next_metadata_updates: usize,
    created_threads: HashMap<ThreadId, CreateThreadParams>,
    histories: HashMap<ThreadId, Vec<RolloutItem>>,
    metadata_updates: HashMap<ThreadId, ThreadMetadataPatch>,
    names: HashMap<ThreadId, Option<String>>,
    pending_title_notifications: HashMap<ThreadId, (String, u64, bool)>,
    rollout_paths: HashMap<PathBuf, ThreadId>,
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
    pub fn remove_id(id: &str) -> Option<Arc<Self>> {
        stores_guard().remove(id)
    }

    /// Returns the calls observed by this store.
    pub async fn calls(&self) -> InMemoryThreadStoreCalls {
        self.state.lock().await.calls.clone()
    }

    #[cfg(test)]
    pub(crate) async fn fail_next_metadata_updates(&self, count: usize) {
        self.state.lock().await.fail_next_metadata_updates = count;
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
            let mut state = self.state.lock().await;
            state.calls.create_thread += 1;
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
            let mut state = self.state.lock().await;
            state.calls.resume_thread += 1;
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
            let mut state = self.state.lock().await;
            state.calls.append_items += 1;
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
            self.state.lock().await.calls.persist_thread += 1;
            Ok(())
        })
    }

    fn flush_thread(&self, _thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            self.state.lock().await.calls.flush_thread += 1;
            Ok(())
        })
    }

    fn shutdown_thread(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.shutdown_thread += 1;
            Ok(())
        })
    }

    fn discard_thread(&self, _thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.discard_thread += 1;
            Ok(())
        })
    }

    fn load_history(
        &self,
        params: LoadThreadHistoryParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.load_history += 1;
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

    fn read_thread(
        &self,
        params: ReadThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.read_thread += 1;
            stored_thread_from_state(&state, params.thread_id, params.include_history)
        })
    }

    fn read_thread_by_rollout_path(
        &self,
        params: ReadThreadByRolloutPathParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.read_thread_by_rollout_path += 1;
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
            let mut state = self.state.lock().await;
            state.calls.list_threads += 1;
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
            let mut state = self.state.lock().await;
            state.calls.update_thread_metadata += 1;
            if state.fail_next_metadata_updates > 0 {
                state.fail_next_metadata_updates -= 1;
                return Err(ThreadStoreError::Internal {
                    message: "injected metadata update failure".to_string(),
                });
            }
            let mut patch = params.patch;
            if let Some(name) = patch.name.clone() {
                state.pending_title_notifications.remove(&params.thread_id);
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
                    state.names.insert(params.thread_id, Some(title.clone()));
                    if let Some((pending_title, _, applied)) =
                        state.pending_title_notifications.get_mut(&params.thread_id)
                        && pending_title == &title
                    {
                        *applied = true;
                    }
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
            let mut state = self.state.lock().await;
            state.calls.update_thread_metadata += 1;
            if state.fail_next_metadata_updates > 0 {
                state.fail_next_metadata_updates -= 1;
                return Err(ThreadStoreError::Internal {
                    message: "injected metadata update failure".to_string(),
                });
            }
            let has_name = state
                .names
                .get(&thread_id)
                .and_then(Option::as_deref)
                .is_some_and(|name| !name.trim().is_empty());
            let outcome = if has_name {
                if state
                    .pending_title_notifications
                    .get(&thread_id)
                    .is_some_and(|(pending_title, _, _)| pending_title == &title)
                {
                    if state
                        .pending_title_notifications
                        .remove(&thread_id)
                        .is_some_and(|(_, _, applied)| applied)
                    {
                        ThreadTitleUpdateOutcome::Applied
                    } else {
                        ThreadTitleUpdateOutcome::AlreadyNamed
                    }
                } else {
                    ThreadTitleUpdateOutcome::AlreadyNamed
                }
            } else {
                state.names.insert(thread_id, Some(title.clone()));
                state.pending_title_notifications.remove(&thread_id);
                state.metadata_updates.entry(thread_id).or_default().title = Some(title);
                ThreadTitleUpdateOutcome::Applied
            };
            let thread =
                stored_thread_from_state(&state, thread_id, /*include_history*/ false)?;
            Ok(ThreadTitleUpdate { thread, outcome })
        })
    }

    fn register_thread_title_initialization(
        &self,
        thread_id: ThreadId,
        title: String,
        initialization_id: u64,
    ) -> ThreadStoreFuture<'_, ()> {
        Box::pin(async move {
            self.state
                .lock()
                .await
                .pending_title_notifications
                .insert(thread_id, (title, initialization_id, false));
        })
    }

    fn clear_thread_title_initialization(
        &self,
        thread_id: ThreadId,
        title: String,
        initialization_id: u64,
    ) -> ThreadStoreFuture<'_, ()> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            if state
                .pending_title_notifications
                .get(&thread_id)
                .is_some_and(|(pending_title, pending_initialization_id, _)| {
                    pending_title == &title && *pending_initialization_id == initialization_id
                })
            {
                state.pending_title_notifications.remove(&thread_id);
            }
        })
    }

    fn read_thread_subscriptions(
        &self,
        thread_id: ThreadId,
        _include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        Box::pin(async move {
            let state = self.state.lock().await;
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
            thread_ids.sort_by_key(|thread_id| thread_id.to_string());
            Ok(thread_ids)
        })
    }

    fn archive_thread(
        &self,
        _params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.archive_thread += 1;
            Ok(())
        })
    }

    fn unarchive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.calls.unarchive_thread += 1;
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
        reasoning_effort: metadata.and_then(|metadata| metadata.reasoning_effort),
        created_at: metadata
            .and_then(|metadata| metadata.created_at)
            .unwrap_or_else(Utc::now),
        updated_at: metadata
            .and_then(|metadata| metadata.updated_at)
            .unwrap_or_else(Utc::now),
        archived_at: None,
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
        agent_nickname: metadata.and_then(|metadata| metadata.agent_nickname.clone().flatten()),
        agent_role: metadata.and_then(|metadata| metadata.agent_role.clone().flatten()),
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
        commit_hash: sha.as_deref().map(codex_git_info::GitSha::new),
        branch,
        repository_url: origin_url,
    })
}
