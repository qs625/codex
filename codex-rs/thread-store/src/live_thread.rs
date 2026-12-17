use std::path::PathBuf;
use std::sync::Arc;

use git_info::collect_git_info;
use git_info::get_git_repo_root;
use protocol::ThreadId;
use protocol::protocol::GitInfo;
use protocol::protocol::RolloutItem;
use protocol::protocol::ThreadMemoryMode;
use rollout::EventPersistenceMode;
use rollout::persisted_rollout_items;
use tokio::sync::Mutex;
use tracing::warn;

use crate::AppendThreadItemsParams;
use crate::CreateThreadParams;
use crate::LoadThreadHistoryParams;
use crate::LocalThreadStore;
use crate::ReadThreadParams;
use crate::ResumeThreadParams;
use crate::StoredThread;
use crate::StoredThreadHistory;
use crate::ThreadEventPersistenceMode;
use crate::ThreadMetadataPatch;
use crate::ThreadStore;
use crate::ThreadStoreResult;
use crate::ThreadTitleUpdate;
use crate::UpdateThreadMetadataParams;
use crate::thread_metadata_sync::ThreadMetadataSync;
use thread_store_api::LiveThreadFactory;
use thread_store_api::LiveThreadHandle;
use thread_store_api::SharedLiveThread;
use thread_store_api::ThreadStoreFuture;

/// Handle for an active thread's persistence lifecycle.
///
/// `LiveThread` keeps lifecycle decisions with the caller while delegating storage details to
/// [`ThreadStore`]. Local stores may use a rollout file internally and remote stores may use a
/// service, but session code should only need this handle for the active thread.
#[derive(Clone)]
pub struct LiveThread {
    thread_id: ThreadId,
    thread_store: Arc<dyn ThreadStore>,
    event_persistence_mode: EventPersistenceMode,
    metadata_sync: Arc<Mutex<ThreadMetadataSync>>,
}

/// Owns a live thread while session initialization is still fallible.
///
/// If initialization returns early after persistence has been opened, dropping this guard discards
/// the live writer without forcing lazy in-memory state to become durable. Call [`commit`] once the
/// session owns the live thread for normal operation.
pub struct LiveThreadInitGuard {
    live_thread: Option<LiveThread>,
}

#[derive(Debug, Default)]
pub struct DefaultLiveThreadFactory;

impl LiveThreadFactory for DefaultLiveThreadFactory {
    fn create(
        &self,
        thread_store: Arc<dyn ThreadStore>,
        params: CreateThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<SharedLiveThread>> {
        Box::pin(async move {
            let live_thread = LiveThread::create(thread_store, params).await?;
            let live_thread: SharedLiveThread = Arc::new(live_thread);
            Ok(live_thread)
        })
    }

    fn resume(
        &self,
        thread_store: Arc<dyn ThreadStore>,
        params: ResumeThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<SharedLiveThread>> {
        Box::pin(async move {
            let live_thread = LiveThread::resume(thread_store, params).await?;
            let live_thread: SharedLiveThread = Arc::new(live_thread);
            Ok(live_thread)
        })
    }
}

impl LiveThreadInitGuard {
    pub fn new(live_thread: Option<LiveThread>) -> Self {
        Self { live_thread }
    }

    pub fn as_ref(&self) -> Option<&LiveThread> {
        self.live_thread.as_ref()
    }

    pub fn commit(&mut self) {
        self.live_thread = None;
    }

    pub async fn discard(&mut self) {
        let Some(live_thread) = self.live_thread.take() else {
            return;
        };
        if let Err(err) = live_thread.discard().await {
            warn!("failed to discard thread persistence for failed session init: {err}");
        }
    }
}

impl Drop for LiveThreadInitGuard {
    fn drop(&mut self) {
        let Some(live_thread) = self.live_thread.take() else {
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            warn!("failed to discard thread persistence for failed session init: no Tokio runtime");
            return;
        };
        handle.spawn(async move {
            if let Err(err) = live_thread.discard().await {
                warn!("failed to discard thread persistence for failed session init: {err}");
            }
        });
    }
}

impl LiveThread {
    pub async fn create(
        thread_store: Arc<dyn ThreadStore>,
        params: CreateThreadParams,
    ) -> ThreadStoreResult<Self> {
        let thread_id = params.thread_id;
        let event_persistence_mode = event_persistence_mode(params.event_persistence_mode);
        // Collect git exactly once for the whole create path, then feed the same
        // snapshot to both the SQLite metadata patch and the JSONL `session_meta`
        // line. Without this, `for_create` and the recorder each ran their own
        // `collect_git_info` (~33ms each in a git repo, doubling the cost).
        let git_info = collect_git_info_for_create(&params).await;
        let metadata_sync = ThreadMetadataSync::for_create(&params, git_info.clone());
        thread_store.create_thread(params).await?;
        // Seed the recorder so the lazily written first `session_meta` reuses the
        // same snapshot instead of collecting git again. A failure here must not
        // fail create: the recorder would then fall back to its own collection.
        if let Err(err) = thread_store.set_initial_git(thread_id, git_info).await {
            warn!(
                "failed to seed rollout initial git for thread {thread_id}; \
                 the rollout writer will collect git on first write: {err}"
            );
        }
        Ok(Self {
            thread_id,
            thread_store,
            event_persistence_mode,
            metadata_sync: Arc::new(Mutex::new(metadata_sync)),
        })
    }

    pub async fn resume(
        thread_store: Arc<dyn ThreadStore>,
        mut params: ResumeThreadParams,
    ) -> ThreadStoreResult<Self> {
        let thread_id = params.thread_id;
        let event_persistence_mode = event_persistence_mode(params.event_persistence_mode);
        let should_load_history = params.history.is_none();
        let include_archived = params.include_archived;
        let metadata_sync = if should_load_history {
            thread_store.resume_thread(params.clone()).await?;
            match thread_store
                .load_history(LoadThreadHistoryParams {
                    thread_id,
                    include_archived,
                })
                .await
            {
                Ok(history) => params.history = Some(history.items),
                Err(err) => {
                    let _ = thread_store.discard_thread(thread_id).await;
                    return Err(err);
                }
            }
            ThreadMetadataSync::for_resume(&params)
        } else {
            let metadata_sync = ThreadMetadataSync::for_resume(&params);
            thread_store.resume_thread(params).await?;
            metadata_sync
        };
        Ok(Self {
            thread_id,
            thread_store,
            event_persistence_mode,
            metadata_sync: Arc::new(Mutex::new(metadata_sync)),
        })
    }

    pub async fn append_items(&self, items: &[RolloutItem]) -> ThreadStoreResult<()> {
        let canonical_items = persisted_rollout_items(items, self.event_persistence_mode);
        if canonical_items.is_empty() {
            return Ok(());
        }
        self.thread_store
            .append_items(AppendThreadItemsParams {
                thread_id: self.thread_id,
                items: canonical_items.clone(),
            })
            .await?;
        let update = self
            .metadata_sync
            .lock()
            .await
            .observe_appended_items(canonical_items.as_slice());
        if let Some(update) = update {
            match self
                .persist_derived_metadata(UpdateThreadMetadataParams {
                    thread_id: self.thread_id,
                    patch: update.patch.clone(),
                    include_archived: true,
                })
                .await
            {
                Ok(_) => {
                    self.metadata_sync
                        .lock()
                        .await
                        .mark_pending_update_applied(&update);
                }
                Err(err) => {
                    warn!(
                        "failed to persist derived metadata after appending thread items for {}: \
                         {err}; keeping metadata pending for retry",
                        self.thread_id
                    );
                }
            }
        }
        Ok(())
    }

    pub async fn persist(&self) -> ThreadStoreResult<()> {
        self.thread_store.persist_thread(self.thread_id).await?;
        self.flush_pending_metadata_update().await
    }

    pub async fn flush(&self) -> ThreadStoreResult<()> {
        self.thread_store.flush_thread(self.thread_id).await?;
        self.flush_pending_metadata_update_for_existing_history()
            .await
    }

    pub async fn shutdown(&self) -> ThreadStoreResult<()> {
        self.flush_pending_metadata_update_for_existing_history()
            .await?;
        self.thread_store.shutdown_thread(self.thread_id).await
    }

    pub async fn discard(&self) -> ThreadStoreResult<()> {
        self.thread_store.discard_thread(self.thread_id).await
    }

    pub async fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreResult<StoredThreadHistory> {
        self.thread_store
            .load_history(LoadThreadHistoryParams {
                thread_id: self.thread_id,
                include_archived,
            })
            .await
    }

    pub async fn read_thread(
        &self,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreResult<StoredThread> {
        self.thread_store
            .read_thread(ReadThreadParams {
                thread_id: self.thread_id,
                include_archived,
                include_history,
            })
            .await
    }

    pub async fn update_memory_mode(
        &self,
        mode: ThreadMemoryMode,
        include_archived: bool,
    ) -> ThreadStoreResult<()> {
        self.flush_pending_metadata_update().await?;
        self.thread_store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id: self.thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(mode),
                    ..Default::default()
                },
                include_archived,
            })
            .await?;
        Ok(())
    }

    pub async fn update_metadata(
        &self,
        patch: ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreResult<StoredThread> {
        self.flush_pending_metadata_update().await?;
        self.thread_store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id: self.thread_id,
                patch,
                include_archived,
            })
            .await
    }

    pub async fn set_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreResult<ThreadTitleUpdate> {
        self.flush_pending_metadata_update().await?;
        self.thread_store
            .set_thread_title_if_absent(self.thread_id, title, include_archived)
            .await
    }

    /// Returns the live local rollout path for legacy local-only callers.
    ///
    /// Remote stores do not expose rollout files, so they return `Ok(None)`.
    pub async fn local_rollout_path(&self) -> ThreadStoreResult<Option<PathBuf>> {
        let Some(local_store) = self
            .thread_store
            .as_any()
            .downcast_ref::<LocalThreadStore>()
        else {
            return Ok(None);
        };
        local_store
            .live_rollout_path(self.thread_id)
            .await
            .map(Some)
    }

    async fn flush_pending_metadata_update(&self) -> ThreadStoreResult<()> {
        let update = self.metadata_sync.lock().await.take_pending_update();
        self.apply_pending_metadata_update(update).await
    }

    async fn flush_pending_metadata_update_for_existing_history(&self) -> ThreadStoreResult<()> {
        let update = self
            .metadata_sync
            .lock()
            .await
            .take_pending_update_for_existing_history();
        self.apply_pending_metadata_update(update).await
    }

    async fn apply_pending_metadata_update(
        &self,
        update: Option<crate::thread_metadata_sync::PendingThreadMetadataPatch>,
    ) -> ThreadStoreResult<()> {
        let Some(update) = update else {
            return Ok(());
        };
        self.persist_derived_metadata(UpdateThreadMetadataParams {
                thread_id: self.thread_id,
                patch: update.patch.clone(),
                include_archived: true,
            })
            .await?;
        self.metadata_sync
            .lock()
            .await
            .mark_pending_update_applied(&update);
        Ok(())
    }

    async fn persist_derived_metadata(
        &self,
        params: UpdateThreadMetadataParams,
    ) -> ThreadStoreResult<()> {
        if let Some(local) = self.thread_store.as_any().downcast_ref::<LocalThreadStore>() {
            local.persist_derived_metadata(params).await
        } else {
            self.thread_store.update_thread_metadata(params).await.map(|_| ())
        }
    }
}

impl LiveThreadHandle for LiveThread {
    fn append_items<'a>(
        &'a self,
        items: &'a [RolloutItem],
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::append_items(self, items).await })
    }

    fn persist(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::persist(self).await })
    }

    fn flush(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::flush(self).await })
    }

    fn shutdown(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::shutdown(self).await })
    }

    fn discard(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::discard(self).await })
    }

    fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>> {
        Box::pin(async move { LiveThread::load_history(self, include_archived).await })
    }

    fn read_thread(
        &self,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(
            async move { LiveThread::read_thread(self, include_archived, include_history).await },
        )
    }

    fn update_memory_mode(
        &self,
        mode: ThreadMemoryMode,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { LiveThread::update_memory_mode(self, mode, include_archived).await })
    }

    fn update_metadata(
        &self,
        patch: ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move { LiveThread::update_metadata(self, patch, include_archived).await })
    }

    fn set_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadTitleUpdate>> {
        Box::pin(
            async move { LiveThread::set_title_if_absent(self, title, include_archived).await },
        )
    }

    fn local_rollout_path(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<PathBuf>>> {
        Box::pin(async move { LiveThread::local_rollout_path(self).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InMemoryThreadStore;
    use crate::ThreadPersistenceMetadata;
    use protocol::models::BaseInstructions;
    use protocol::protocol::EventMsg;
    use protocol::protocol::RootThreadMode;
    use protocol::protocol::SessionSource;
    use protocol::protocol::UserMessageEvent;

    #[tokio::test]
    async fn derived_ack_live_append_and_pending_generation() {
        let home = tempfile::tempdir().unwrap();
        let db = state::StateRuntime::init(home.path().into(), "test-provider".into()).await.unwrap();
        let store = Arc::new(LocalThreadStore::new(crate::LocalThreadStoreConfig {
            codex_home: home.path().into(), sqlite_home: home.path().into(),
            default_model_provider_id: "test-provider".into(),
        }, Some(db)));
        let live = LiveThread::create(store.clone(), CreateThreadParams {
            thread_id: ThreadId::new(), forked_from_id: None,
            source: SessionSource::Exec, thread_source: None,
            base_instructions: BaseInstructions::default(), dynamic_tools: vec![],
            metadata: ThreadPersistenceMetadata {
                cwd: Some(home.path().into()), model_provider: "test-provider".into(),
                memory_mode: ThreadMemoryMode::Enabled, root_agent_role: None,
                root_agent_role_description: None, root_agent_role_instructions: None,
                root_agent_path: None, root_thread_mode: None,
            },
            event_persistence_mode: ThreadEventPersistenceMode::Limited,
        }).await.unwrap();
        let event = RolloutItem::EventMsg(EventMsg::TokenCount(protocol::protocol::TokenCountEvent {
            info: None, rate_limits: None, cache_usage: None,
        }));
        // Initial create facts contain memory-mode and intentionally use fallback.
        live.append_items(std::slice::from_ref(&event)).await.unwrap();
        assert!(live.metadata_sync.lock().await.take_pending_update().is_none());
        store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
        live.append_items(std::slice::from_ref(&event)).await.unwrap();
        assert_eq!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 0);
        let old = live.metadata_sync.lock().await.observe_appended_items(std::slice::from_ref(&event)).unwrap();
        let new = live.metadata_sync.lock().await.observe_appended_items(std::slice::from_ref(&event)).unwrap();
        live.apply_pending_metadata_update(Some(old)).await.unwrap();
        assert!(live.metadata_sync.lock().await.take_pending_update().is_some());
        // Dropping an unpolled flush must not acknowledge anything.
        drop(live.apply_pending_metadata_update(Some(new)));
        let pending = live.metadata_sync.lock().await.take_pending_update().unwrap();
        live.apply_pending_metadata_update(Some(pending)).await.unwrap();
        assert!(live.metadata_sync.lock().await.take_pending_update().is_none());
        live.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn first_user_title_survives_metadata_failures_and_later_user_messages() {
        let thread_id = ThreadId::new();
        let store = Arc::new(InMemoryThreadStore::default());
        let live_thread = LiveThread::create(
            store.clone(),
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
            },
        )
        .await
        .expect("create live thread");
        store.fail_next_metadata_updates(2).await;

        let first_user_message = RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "First accepted external message".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }));
        live_thread
            .append_items(std::slice::from_ref(&first_user_message))
            .await
            .expect("canonical append must survive derived metadata failure");
        let second_user_message = RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "Later competing external message".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }));
        live_thread
            .append_items(std::slice::from_ref(&second_user_message))
            .await
            .expect("later append must not replace pending first-user metadata");

        let history = live_thread
            .load_history(/*include_archived*/ false)
            .await
            .expect("history remains readable");
        assert_eq!(history.items.len(), 2);
        assert!(matches!(
            history.items.first(),
            Some(RolloutItem::EventMsg(EventMsg::UserMessage(event)))
                if event.message == "First accepted external message"
        ));

        live_thread.flush().await.expect("pending metadata retries");
        let stored = live_thread
            .read_thread(
                /*include_archived*/ false, /*include_history*/ false,
            )
            .await
            .expect("read retried metadata");
        assert_eq!(
            stored.name.as_deref(),
            Some("First accepted external message")
        );
        assert_eq!(store.calls().await.update_thread_metadata, 3);
    }
}

fn event_persistence_mode(mode: ThreadEventPersistenceMode) -> EventPersistenceMode {
    match mode {
        ThreadEventPersistenceMode::Limited => EventPersistenceMode::Limited,
        ThreadEventPersistenceMode::Extended => EventPersistenceMode::Extended,
    }
}

/// Collect the git snapshot for a freshly created thread exactly once.
///
/// Returns `None` when the cwd is not inside a git repository (no git to
/// record) or when collection fails; both cases are non-fatal and simply write
/// an empty `git` field. The result is fed to both the SQLite metadata patch and
/// the JSONL `session_meta` line so the two sinks always agree and git is never
/// collected twice on the create path.
async fn collect_git_info_for_create(params: &CreateThreadParams) -> Option<GitInfo> {
    let cwd = params.metadata.cwd.as_ref()?;
    if get_git_repo_root(cwd.as_path()).is_none() {
        return None;
    }
    collect_git_info(cwd.as_path())
        .await
        .map(|info| GitInfo {
            commit_hash: info.commit_hash,
            branch: info.branch,
            repository_url: info.repository_url,
        })
}
