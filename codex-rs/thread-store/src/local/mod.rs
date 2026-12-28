mod archive_thread;
mod create_thread;
mod helpers;
mod list_threads;
mod live_writer;
mod metadata;
mod read_thread;
mod unarchive_thread;
mod update_thread_metadata;

#[cfg(test)]
mod test_support;

use protocol::ThreadId;
use protocol::protocol::RolloutItem;
use protocol::subscriptions::PersistedSubscription;
use rollout::RolloutRecorder;
use rollout::StateDbHandle;
use rollout::resolve_current_segment_path;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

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
use crate::ThreadPage;
use crate::ThreadStore;
use crate::ThreadStoreError;
use crate::ThreadStoreFuture;
use crate::ThreadStoreResult;
use crate::UpdateThreadMetadataParams;

use helpers::matching_rollout_file_name;
use helpers::rollout_path_is_archived;
use metadata::read_sqlite_metadata;
use metadata::stored_thread_from_sqlite_metadata_with_forked_from_id;

/// Local filesystem/SQLite-backed implementation of [`ThreadStore`].
///
/// Local storage has two compatibility surfaces. Rollout JSONL files are the
/// durable replay format and remain readable without SQLite, including older
/// files that encode metadata in `SessionMeta` items and name-index entries.
/// The SQLite state DB, when available, is the queryable metadata index used by
/// list/read paths for fast lookup.
///
/// Live appends still write canonical JSONL history, but append-derived
/// metadata is observed above the store and applied through
/// [`ThreadStore::update_thread_metadata`]. This implementation applies that
/// patch literally to SQLite while keeping the JSONL/name-index compatibility
/// behavior needed for SQLite-less reads, repair, and old local rollout files.
#[derive(Clone)]
pub struct LocalThreadStore {
    pub(super) config: LocalThreadStoreConfig,
    live_recorders: Arc<Mutex<HashMap<ThreadId, RolloutRecorder>>>,
    thread_name_locks: Arc<Mutex<HashMap<ThreadId, Arc<Mutex<()>>>>>,
    #[cfg(test)]
    pub(crate) metadata_projection_reads: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    live_writer_history_reads: Arc<std::sync::atomic::AtomicUsize>,
    /// Per-store count of active-sessions-tree `file_search` fallbacks taken by
    /// `resolve_rollout_path`. A new-session head read for a live thread whose
    /// rollout is not on disk yet must leave this at zero: the file cannot be
    /// under the active sessions root, so that tree-wide scan is a guaranteed
    /// miss and must not run. The archived lookup is separate and still runs.
    #[cfg(test)]
    pub(crate) rollout_path_active_searches: Arc<std::sync::atomic::AtomicUsize>,
    /// Per-store count of SQLite metadata reads on the projected-resume path.
    ///
    /// A store-scoped counter, not a process global, so a test that asserts on
    /// it cannot be perturbed by another test's projected read.
    #[cfg(test)]
    projected_resume_sqlite_reads: Arc<std::sync::atomic::AtomicUsize>,
    /// Per-store count of projected-resume reads that had to scan the rollout
    /// tail for a run config because the state DB had no persisted one.
    #[cfg(test)]
    pub(crate) projected_run_config_tail_scans: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    pub(crate) subscription_rollout_scans: Arc<std::sync::atomic::AtomicUsize>,
    /// Per-store count of head `SessionMetaLine` scans performed by the
    /// metadata-only projection; zero means it reused the rollout read's scan.
    #[cfg(test)]
    pub(crate) session_meta_line_scans: Arc<std::sync::atomic::AtomicUsize>,
    /// Per-store count of full rollout head reads (`read_thread_from_rollout_path`)
    /// performed by `build_metadata_only_thread`. A modern rollout with no
    /// preview marker must leave this at zero: the preview-free fast path skips
    /// the ~60ms scan entirely.
    #[cfg(test)]
    pub(crate) metadata_only_full_head_reads: Arc<std::sync::atomic::AtomicUsize>,
    /// Test-only kill switch that makes `build_metadata_only_thread` treat the
    /// preview probe as a negative. Lets a test prove the fast path is
    /// load-bearing: with the switch on, a rollout that *does* carry a preview
    /// must lose it (the guard that catches a silently under-reporting probe).
    #[cfg(test)]
    pub(crate) force_preview_probe_negative: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(test)]
    pub(crate) provider_facts_bytes_read: Arc<std::sync::atomic::AtomicUsize>,
    /// Process-local memo of restart-recovery verdicts, keyed by the rollout
    /// head's identity `(path, mtime, len)`. Bounded; see
    /// [`RESTART_RECOVERY_CACHE_CAPACITY`]. Serves the repeated `thread/list`
    /// calls in one process without re-reading rollout tails that have not
    /// changed since the last verdict.
    restart_recovery_cache: Arc<Mutex<RestartRecoveryCache>>,
    state_db: Option<StateDbHandle>,
}

/// Upper bound on cached restart-recovery verdicts per store. Each entry is
/// tiny (a path + two scalars + a bool), so this only exists to keep a
/// long-lived process from growing the map without limit.
const RESTART_RECOVERY_CACHE_CAPACITY: usize = 512;

/// Identity of a rollout head file that determines a cached verdict's validity.
///
/// Rollouts are append-only: a growing rollout always changes `len` (and
/// usually `mtime`), so a grown head is re-scanned and an unchanged head is a
/// stable hit. This identity would *not* detect an in-place same-length
/// rewrite; production has no such write path, but if one is ever introduced it
/// must invalidate this cache explicitly. This matches the existing
/// `head_summary_cache` convention.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RestartRecoveryKey {
    pub(crate) path: PathBuf,
    pub(crate) modified: Option<std::time::SystemTime>,
    pub(crate) len: u64,
}

#[derive(Default)]
struct RestartRecoveryCache {
    entries: HashMap<RestartRecoveryKey, bool>,
}

impl RestartRecoveryCache {
    fn get(&self, key: &RestartRecoveryKey) -> Option<bool> {
        self.entries.get(key).copied()
    }

    fn insert(&mut self, key: RestartRecoveryKey, interrupted: bool) {
        if self.entries.len() >= RESTART_RECOVERY_CACHE_CAPACITY
            && !self.entries.contains_key(&key)
        {
            // Simple bound: drop the whole map rather than track recency. The
            // cache only saves repeated tail scans within a short window, so a
            // cold restart on overflow is acceptable and keeps the code simple.
            self.entries.clear();
        }
        self.entries.insert(key, interrupted);
    }
}

/// Process-scoped configuration for local thread storage.
///
/// This describes where local storage lives. New-thread rollout metadata such
/// as cwd, provider, and memory mode is supplied when live persistence is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalThreadStoreConfig {
    pub codex_home: PathBuf,
    pub sqlite_home: PathBuf,
    /// Provider used only when older local metadata does not contain one.
    pub default_model_provider_id: String,
}

impl LocalThreadStoreConfig {
    pub fn from_config(config: &impl rollout_api::RolloutConfigView) -> Self {
        Self {
            codex_home: config.codex_home().to_path_buf(),
            sqlite_home: config.sqlite_home().to_path_buf(),
            default_model_provider_id: config.model_provider_id().to_string(),
        }
    }
}

impl std::fmt::Debug for LocalThreadStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalThreadStore")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl LocalThreadStore {
    /// Create a local store using an already initialized state DB handle.
    pub fn new(config: LocalThreadStoreConfig, state_db: Option<StateDbHandle>) -> Self {
        Self {
            config,
            live_recorders: Arc::new(Mutex::new(HashMap::new())),
            thread_name_locks: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            metadata_projection_reads: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            live_writer_history_reads: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            rollout_path_active_searches: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            projected_resume_sqlite_reads: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            projected_run_config_tail_scans: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            subscription_rollout_scans: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            session_meta_line_scans: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            metadata_only_full_head_reads: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            force_preview_probe_negative: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            #[cfg(test)]
            provider_facts_bytes_read: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            restart_recovery_cache: Arc::new(Mutex::new(RestartRecoveryCache::default())),
            state_db,
        }
    }

    /// Return the state DB handle used by local rollout writers.
    pub async fn state_db(&self) -> Option<StateDbHandle> {
        self.state_db.clone()
    }

    pub(crate) async fn persist_derived_metadata(
        &self,
        params: UpdateThreadMetadataParams,
    ) -> ThreadStoreResult<()> {
        update_thread_metadata::persist_derived_metadata(self, params).await
    }

    /// Read a local rollout-backed thread by path.
    pub async fn read_thread_by_rollout_path(
        &self,
        rollout_path: PathBuf,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreResult<StoredThread> {
        read_thread::read_thread_by_rollout_path(
            self,
            rollout_path,
            include_archived,
            include_history,
        )
        .await
    }

    /// Return the live local rollout path for legacy local-only code paths.
    pub async fn live_rollout_path(&self, thread_id: ThreadId) -> ThreadStoreResult<PathBuf> {
        live_writer::rollout_path(self, thread_id).await
    }

    /// Return the live writer's open-segment generation when the local store
    /// owns a healthy recorder for this thread. Callers that cache parsed
    /// rollout prefixes can compare this token to distinguish append-only
    /// growth from a reopen or segment switch.
    pub async fn live_writer_generation(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreResult<Option<u64>> {
        let recorder = self.live_recorder(thread_id).await?;
        Ok(recorder.writer_generation())
    }

    pub(super) async fn live_recorder(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreResult<RolloutRecorder> {
        self.live_recorders
            .lock()
            .await
            .get(&thread_id)
            .cloned()
            .ok_or(ThreadStoreError::ThreadNotFound { thread_id })
    }

    pub(super) async fn ensure_live_recorder_absent(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreResult<()> {
        if self.live_recorders.lock().await.contains_key(&thread_id) {
            return Err(ThreadStoreError::InvalidRequest {
                message: format!("thread {thread_id} already has a live local writer"),
            });
        }
        Ok(())
    }

    pub(super) async fn lock_thread_name_update(
        &self,
        thread_id: ThreadId,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.thread_name_locks.lock().await;
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
            locks
                .entry(thread_id)
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        lock.lock_owned().await
    }

    pub(super) async fn insert_live_recorder(
        &self,
        thread_id: ThreadId,
        recorder: RolloutRecorder,
    ) -> ThreadStoreResult<()> {
        match self.live_recorders.lock().await.entry(thread_id) {
            Entry::Occupied(entry) => Err(ThreadStoreError::InvalidRequest {
                message: format!("thread {} already has a live local writer", entry.key()),
            }),
            Entry::Vacant(entry) => {
                entry.insert(recorder);
                Ok(())
            }
        }
    }
}

/// Reads provider-facts metadata without materializing rollout history.
///
/// The history-bearing read projects SQLite current-state metadata and only then overlays the
/// rollout; provider classification reads the same metadata fields. Answering from the metadata
/// row alone therefore keeps classification identical while avoiding a full replay parse.
async fn read_thread_provider_facts(
    store: &LocalThreadStore,
    params: ReadThreadProviderFactsParams,
) -> ThreadStoreResult<StoredThread> {
    let thread_id = params.thread_id;
    if live_writer::rollout_path(store, thread_id).await.is_ok() {
        // A writer can appear after the caller's liveness check. Its in-memory state may be ahead
        // of current-state metadata, so fall back to the history read that already handles it.
        return read_thread_with_history(store, params).await;
    }
    let Some(metadata) = read_sqlite_metadata(store, thread_id).await else {
        return read_thread_without_history(store, params).await;
    };
    let Some(head_path) = resolve_provider_facts_head_path(&metadata).await else {
        return read_thread_with_history(store, params).await;
    };
    let archived = metadata.archived_at.is_some()
        || rollout_path_is_archived(
            store.config.codex_home.as_path(),
            metadata.rollout_path.as_path(),
        );
    if !params.include_archived && archived {
        return read_thread_with_history(store, params).await;
    }
    // The history path rejects a head that no longer starts with this thread's metadata. Keep the
    // same gate so a moved or recreated rollout cannot be classified from stale SQLite facts. Only
    // the first record is needed, and canonical rollouts always start with `session_meta`.
    let Ok((meta_line, bytes_read)) = read_leading_session_meta_line(head_path.as_path()).await
    else {
        return read_thread_with_history(store, params).await;
    };
    if meta_line.meta.id != thread_id {
        return read_thread_with_history(store, params).await;
    }
    let forked_from_id = meta_line.meta.forked_from_id;
    #[cfg(test)]
    store
        .provider_facts_bytes_read
        .fetch_add(bytes_read, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(test))]
    let _ = bytes_read;
    let mut metadata = metadata;
    metadata.rollout_path = head_path;
    Ok(
        stored_thread_from_sqlite_metadata_with_forked_from_id(store, metadata, forked_from_id)
            .await,
    )
}

/// Returns the leading `session_meta` record and the number of bytes consumed to read it.
///
/// The byte count is the logical length of the consumed lines, not the underlying buffered I/O, so
/// it is only used by tests to prove the full rollout is never parsed.
async fn read_leading_session_meta_line(
    path: &std::path::Path,
) -> std::io::Result<(protocol::protocol::SessionMetaLine, usize)> {
    use tokio::io::AsyncBufReadExt;

    let file = tokio::fs::File::open(path).await?;
    let mut lines = tokio::io::BufReader::new(file).lines();
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let bytes_read = line.len() + 1;
        return serde_json::from_str::<protocol::protocol::RolloutLine>(trimmed)
            .map_err(std::io::Error::other)
            .and_then(|line| match line.item {
                protocol::protocol::RolloutItem::SessionMeta(meta_line) => {
                    Ok((meta_line, bytes_read))
                }
                _ => Err(std::io::Error::other(
                    "rollout does not start with session metadata",
                )),
            });
    }
    Err(std::io::Error::other("empty rollout"))
}

async fn read_thread_without_history(
    store: &LocalThreadStore,
    params: ReadThreadProviderFactsParams,
) -> ThreadStoreResult<StoredThread> {
    let mut thread = read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id: params.thread_id,
            include_archived: params.include_archived,
            include_history: false,
        },
    )
    .await?;
    thread.history = None;
    Ok(thread)
}

/// Preserves the history read's error semantics for metadata rows whose rollout cannot be trusted.
///
/// The rare fallbacks still pay for the history read, but they never leak it to the caller: the
/// provider-facts contract is metadata-only.
async fn read_thread_with_history(
    store: &LocalThreadStore,
    params: ReadThreadProviderFactsParams,
) -> ThreadStoreResult<StoredThread> {
    let mut thread = read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id: params.thread_id,
            include_archived: params.include_archived,
            include_history: true,
        },
    )
    .await?;
    thread.history = None;
    Ok(thread)
}

async fn resolve_provider_facts_head_path(metadata: &state::ThreadMetadata) -> Option<PathBuf> {
    let rollout_path = metadata.rollout_path.as_path();
    if !tokio::fs::try_exists(rollout_path).await.unwrap_or(false) {
        return None;
    }
    if matching_rollout_file_name(rollout_path, metadata.id, rollout_path).is_err() {
        return None;
    }
    // The history read requires the current segment to resolve; when it cannot, that read falls
    // through to the rollout lookup instead of trusting the metadata path.
    resolve_current_segment_path(rollout_path).await.ok()
}

impl ThreadStore for LocalThreadStore {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn create_thread(
        &self,
        params: CreateThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::create_thread(self, params).await })
    }

    fn set_initial_git(
        &self,
        thread_id: ThreadId,
        git: Option<protocol::protocol::GitInfo>,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move {
            let recorder = self.live_recorder(thread_id).await?;
            recorder
                .set_initial_git(git)
                .await
                .map_err(|err| ThreadStoreError::Internal {
                    message: format!("failed to set initial git snapshot: {err}"),
                })
        })
    }

    fn resume_thread(
        &self,
        params: ResumeThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::resume_thread(self, params).await })
    }

    fn append_items(
        &self,
        params: AppendThreadItemsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::append_items(self, params).await })
    }

    fn persist_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::persist_thread(self, thread_id).await })
    }

    fn flush_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::flush_thread(self, thread_id).await })
    }

    fn shutdown_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::shutdown_thread(self, thread_id).await })
    }

    fn discard_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { live_writer::discard_thread(self, thread_id).await })
    }

    fn load_history(
        &self,
        params: LoadThreadHistoryParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>> {
        Box::pin(async move {
            if let Ok(rollout_path) = live_writer::rollout_path(self, params.thread_id).await {
                if !params.include_archived
                    && helpers::rollout_path_is_archived(
                        self.config.codex_home.as_path(),
                        rollout_path.as_path(),
                    )
                {
                    return Err(ThreadStoreError::InvalidRequest {
                        message: format!("thread {} is archived", params.thread_id),
                    });
                }
                return read_thread::read_thread_by_rollout_path(
                    self,
                    rollout_path,
                    /*include_archived*/ true,
                    /*include_history*/ true,
                )
                .await?
                .history
                .ok_or_else(|| ThreadStoreError::Internal {
                    message: format!("failed to load history for thread {}", params.thread_id),
                });
            }

            read_thread::read_thread(
                self,
                ReadThreadParams {
                    thread_id: params.thread_id,
                    include_archived: params.include_archived,
                    include_history: true,
                },
            )
            .await?
            .history
            .ok_or_else(|| ThreadStoreError::Internal {
                message: format!("failed to load history for thread {}", params.thread_id),
            })
        })
    }

    fn latest_turn_was_interrupted(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, bool> {
        Box::pin(read_thread::latest_turn_interrupted(self, thread_id))
    }

    fn interrupted_turn_probe(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, thread_store_api::InterruptedTurnProbe> {
        Box::pin(read_thread::interrupted_turn_probe(self, thread_id))
    }

    fn read_restart_history_items(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<protocol::protocol::RolloutItem>>> {
        Box::pin(read_thread::read_restart_history_items(self, thread_id))
    }

    fn read_thread(
        &self,
        params: ReadThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move { read_thread::read_thread(self, params).await })
    }

    fn read_thread_archive_status(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<crate::ThreadArchiveStatus>>> {
        Box::pin(read_thread::read_thread_archive_status(self, thread_id))
    }

    fn read_thread_provider_facts(
        &self,
        params: ReadThreadProviderFactsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(read_thread_provider_facts(self, params))
    }

    #[cfg(any(test, feature = "test-support"))]
    fn read_for_known_live_lifecycle(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ()> {
        Box::pin(read_thread::read_for_known_live_lifecycle(self, thread_id))
    }

    fn read_loaded_resume_thread(
        &self,
        thread_id: ThreadId,
        include_latest_run_config: bool,
    ) -> ThreadStoreFuture<'_, Option<StoredThread>> {
        Box::pin(read_thread::read_loaded_resume_thread(
            self,
            thread_id,
            include_latest_run_config,
        ))
    }

    fn read_thread_by_rollout_path(
        &self,
        params: ReadThreadByRolloutPathParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            read_thread::read_thread_by_rollout_path(
                self,
                params.rollout_path,
                params.include_archived,
                params.include_history,
            )
            .await
        })
    }

    fn list_threads(
        &self,
        params: ListThreadsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadPage>> {
        Box::pin(async move { list_threads::list_threads(self, params).await })
    }

    fn update_thread_metadata(
        &self,
        params: UpdateThreadMetadataParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move { update_thread_metadata::update_thread_metadata(self, params).await })
    }

    fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::ThreadTitleUpdate>> {
        Box::pin(async move {
            update_thread_metadata::set_thread_title_if_absent(
                self,
                thread_id,
                title,
                include_archived,
            )
            .await
        })
    }

    fn read_thread_subscriptions(
        &self,
        thread_id: ThreadId,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        Box::pin(async move {
            read_thread::read_thread_subscriptions(self, thread_id, include_archived).await
        })
    }

    fn read_thread_subscriptions_with_history<'a>(
        &'a self,
        thread_id: ThreadId,
        include_archived: bool,
        history_items: Option<&'a [RolloutItem]>,
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        Box::pin(async move {
            read_thread::read_thread_subscriptions_with_history(
                self,
                thread_id,
                include_archived,
                history_items,
            )
            .await
        })
    }

    fn list_thread_ids_with_active_subscriptions(
        &self,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<ThreadId>>> {
        Box::pin(async move { list_threads::list_thread_ids_with_active_subscriptions(self).await })
    }

    fn archive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async move { archive_thread::archive_thread(self, params).await })
    }

    fn unarchive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move { unarchive_thread::unarchive_thread(self, params).await })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::ThreadId;
    use protocol::models::BaseInstructions;
    use protocol::models::ContentItem;
    use protocol::models::ResponseItem;
    use protocol::parse_command::ParsedCommand;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ExecCommandBeginEvent;
    use protocol::protocol::ExecCommandNotifyOn;
    use protocol::protocol::ExecCommandSource;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadMemoryMode;
    use protocol::protocol::UserMessageEvent;
    use tempfile::TempDir;

    use super::*;
    use crate::LiveThread;
    use crate::ThreadEventPersistenceMode;
    use crate::ThreadPersistenceMetadata;
    use crate::local::test_support::test_config;
    use crate::local::test_support::write_archived_session_file;
    use crate::local::test_support::write_session_file;

    #[tokio::test]
    async fn provider_facts_read_matches_history_read_metadata_without_materializing_history() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(911);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.thread_source = Some(protocol::protocol::ThreadSource::User);
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let metadata = builder.build("claude_cli");
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        // Grow the rollout well past its first line so a full parse is observable in byte counts.
        for _ in 0..2_000 {
            rollout::append_rollout_item_to_path(
                &rollout_path,
                &user_message_item(&"x".repeat(200)),
            )
            .await
            .expect("append rollout item");
        }
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .provider_facts_bytes_read
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let first_line_bytes = std::fs::read(&rollout_path)
            .expect("read rollout")
            .split(|byte| *byte == b'\n')
            .next()
            .map(|line| line.len() + 1)
            .expect("leading line");

        let with_history = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect("history read");
        let facts = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect("provider facts read");

        assert!(with_history.history.is_some());
        assert!(
            facts.history.is_none(),
            "provider facts must not load history"
        );
        assert_eq!(facts.thread_id, with_history.thread_id);
        assert_eq!(facts.model_provider, with_history.model_provider);
        assert_eq!(facts.source, with_history.source);
        assert_eq!(facts.thread_source, with_history.thread_source);
        assert_eq!(facts.agent_role, with_history.agent_role);
        assert_eq!(facts.agent_nickname, with_history.agent_nickname);
        assert_eq!(facts.rollout_path, with_history.rollout_path);
        assert_eq!(
            store
                .provider_facts_bytes_read
                .load(std::sync::atomic::Ordering::Relaxed),
            first_line_bytes,
            "provider facts must read only the leading session_meta line, not the whole rollout"
        );
        let rollout_len = std::fs::metadata(&rollout_path).expect("metadata").len() as usize;
        assert!(
            first_line_bytes * 100 < rollout_len,
            "test rollout should be much larger than its leading line"
        );
    }

    #[tokio::test]
    async fn provider_facts_read_keeps_missing_rollout_semantics() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(912);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let missing_rollout = home.path().join(format!(
            "sessions/2025/01/03/rollout-2025-01-03T12-00-00-{thread_id}.jsonl"
        ));
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            missing_rollout,
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.cwd = home.path().to_path_buf();
        runtime
            .upsert_thread(&builder.build("claude_cli"))
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));

        let history_error = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect_err("history read should fail without a rollout");
        let facts_error = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect_err("provider facts read should fail without a rollout");
        assert_eq!(history_error.to_string(), facts_error.to_string());

        // Unknown thread ids take the metadata-less summary branch; keep that error identical too.
        let unknown_id = ThreadId::from_string("00000000-0000-4000-8000-0000000009cc")
            .expect("valid thread id");
        let history_error = store
            .read_thread(ReadThreadParams {
                thread_id: unknown_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect_err("history read should fail for an unknown thread");
        let facts_error = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id: unknown_id,
                include_archived: true,
            })
            .await
            .expect_err("provider facts read should fail for an unknown thread");
        assert_eq!(history_error.to_string(), facts_error.to_string());
    }

    #[tokio::test]
    async fn provider_facts_read_falls_back_to_history_semantics_but_drops_history() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(913);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        // Deliberately misnamed so the fast path's thread-id gate rejects it.
        let day = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).expect("create day dir");
        let rollout_path = day.join("rollout-2025-01-03T12-00-00-mismatched.jsonl");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": "2025-01-03T12:00:00Z",
                "cwd": home.path(),
                "originator": "test",
                "cli_version": "test",
                "source": "cli",
                "model_provider": "claude_cli"
            }
        });
        let user = serde_json::json!({
            "timestamp": "2025-01-03T12:01:00Z",
            "type": "event_msg",
            "payload": {"type": "user_message", "message": "hi"}
        });
        std::fs::write(&rollout_path, format!("{meta}\n{user}\n")).expect("write rollout");
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.cwd = home.path().to_path_buf();
        runtime
            .upsert_thread(&builder.build("claude_cli"))
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));

        let facts = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect("provider facts read should succeed through the fallback");
        assert!(
            facts.history.is_none(),
            "provider facts must not expose history even on fallback"
        );
        assert_eq!(facts.model_provider, "claude_cli");
    }

    /// Seeds a thread whose SQLite row points at a well-named rollout with the given leading line.
    async fn provider_facts_thread_with_leading_line(
        leading_line: serde_json::Value,
        uuid_seed: u128,
    ) -> (TempDir, LocalThreadStore, ThreadId, PathBuf) {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(uuid_seed);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).expect("create day dir");
        let rollout_path = day.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let session_meta = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": "2025-01-03T12:00:00Z",
                "cwd": home.path(),
                "originator": "test",
                "cli_version": "test",
                "source": "cli",
                "model_provider": "claude_cli"
            }
        });
        let user = serde_json::json!({
            "timestamp": "2025-01-03T12:01:00Z",
            "type": "event_msg",
            "payload": {"type": "user_message", "message": "hi"}
        });
        std::fs::write(&rollout_path, format!("{leading_line}\n{session_meta}\n{user}\n"))
            .expect("write rollout");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.cwd = home.path().to_path_buf();
        runtime
            .upsert_thread(&builder.build("claude_cli"))
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));
        (home, store, thread_id, rollout_path)
    }

    #[tokio::test]
    async fn provider_facts_read_falls_back_when_leading_line_is_not_session_meta() {
        let leading_event = serde_json::json!({
            "timestamp": "2025-01-03T11:59:00Z",
            "type": "event_msg",
            "payload": {"type": "user_message", "message": "not session meta"}
        });
        let (_home, store, thread_id, _path) =
            provider_facts_thread_with_leading_line(leading_event, 915).await;

        let facts = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect("provider facts read should fall back to the history read");
        assert!(facts.history.is_none());
        assert_eq!(facts.model_provider, "claude_cli");
    }

    #[tokio::test]
    async fn provider_facts_read_falls_back_when_leading_session_meta_id_mismatches() {
        let other_id = ThreadId::from_string("00000000-0000-4000-8000-0000000009bb")
            .expect("valid thread id");
        let foreign_meta = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": other_id,
                "timestamp": "2025-01-03T12:00:00Z",
                "cwd": "/tmp",
                "originator": "test",
                "cli_version": "test",
                "source": "cli",
                "model_provider": "claude_cli"
            }
        });
        let (_home, store, thread_id, _path) =
            provider_facts_thread_with_leading_line(foreign_meta, 916).await;

        let facts = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect("provider facts read should fall back to the history read");
        assert!(facts.history.is_none());
        // The history read trusts the leading record, so the fallback reports the foreign id.
        assert_eq!(facts.thread_id, other_id);
        assert_eq!(facts.model_provider, "claude_cli");
    }

    #[tokio::test]
    async fn provider_facts_read_matches_history_read_for_a_registered_live_writer() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();
        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");

        // A registered writer can be ahead of current-state metadata, so the fast path must defer
        // to the history read. Whatever that read does, provider facts must do the same.
        let history_result = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await;
        let facts_result = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await;
        match (history_result, facts_result) {
            (Ok(history), Ok(facts)) => {
                assert!(facts.history.is_none());
                assert_eq!(facts.thread_id, history.thread_id);
                assert_eq!(facts.model_provider, history.model_provider);
            }
            (Err(history_error), Err(facts_error)) => {
                assert_eq!(history_error.to_string(), facts_error.to_string());
            }
            (history, facts) => panic!(
                "live writer read diverged: history ok={} facts ok={}",
                history.is_ok(),
                facts.is_ok()
            ),
        }
    }

    #[tokio::test]
    async fn provider_facts_read_keeps_archived_error_semantics() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(914);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("archived session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            archived_path,
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.cwd = home.path().to_path_buf();
        let mut metadata = builder.build("claude_cli");
        metadata.archived_at = Some(chrono::Utc::now());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));

        let history_error = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect_err("history read should reject archived threads");
        let facts_error = store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: false,
            })
            .await
            .expect_err("provider facts read should reject archived threads");
        assert_eq!(history_error.to_string(), facts_error.to_string());
    }

    #[tokio::test]
    async fn live_writer_lifecycle_writes_and_closes() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");

        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("first live write")],
            })
            .await
            .expect("append live item");
        store
            .persist_thread(thread_id)
            .await
            .expect("persist live thread");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush live thread");

        assert_rollout_contains_message(rollout_path.as_path(), "first live write").await;

        store
            .shutdown_thread(thread_id)
            .await
            .expect("shutdown live thread");
        let err = store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("write after shutdown")],
            })
            .await
            .expect_err("shutdown should remove the live thread writer");
        assert!(
            matches!(err, ThreadStoreError::ThreadNotFound { thread_id: missing } if missing == thread_id)
        );
    }

    #[tokio::test]
    async fn read_thread_with_history_accepts_session_meta_only_live_writer() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config.clone(), Some(runtime.clone())));
        let uuid = uuid::Uuid::from_u128(407);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");

        let live_thread = LiveThread::create(store.clone(), create_thread_params(thread_id))
            .await
            .expect("create live thread");
        live_thread
            .persist()
            .await
            .expect("persist session meta only live thread");
        live_thread.shutdown().await.expect("shutdown live thread");
        drop(live_thread);
        drop(store);

        let store = LocalThreadStore::new(config, Some(runtime));
        let metadata = store
            .state_db()
            .await
            .expect("state db")
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata should exist");
        assert_eq!(metadata.id, thread_id);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read session meta only thread with history");

        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert!(matches!(
            history.items.as_slice(),
            [RolloutItem::SessionMeta(_)]
        ));
    }

    #[tokio::test]
    async fn raw_append_items_does_not_update_sqlite_metadata() {
        // This pins the ThreadStore contract: raw appends are history-only. Callers that need
        // metadata updates must use LiveThread or call update_thread_metadata explicitly.
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("raw append")],
            })
            .await
            .expect("append raw item");
        store.flush_thread(thread_id).await.expect("flush thread");

        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("sqlite metadata read"),
            None
        );
    }

    #[tokio::test]
    async fn live_thread_observes_appended_items_into_sqlite_metadata() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let thread_id = ThreadId::default();
        // Derived titles are a chat-thread concept: `observe_items_with_update`
        // only promotes the first user message to `title` when
        // `root_thread_mode == Chat`. This test asserts that title derivation, so
        // it must create a chat thread rather than relying on the default
        // (mode-less) fixture.
        let mut params = create_thread_params(thread_id);
        params.metadata.root_thread_mode = Some(protocol::protocol::RootThreadMode::Chat);
        let live_thread = LiveThread::create(store.clone(), params)
            .await
            .expect("create live thread");

        live_thread
            .append_items(&[user_message_item("observed append")])
            .await
            .expect("append observed item");
        live_thread.flush().await.expect("flush thread");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(
            metadata.first_user_message.as_deref(),
            Some("observed append")
        );
        assert_eq!(metadata.preview.as_deref(), Some("observed append"));
        assert_eq!(metadata.title, "observed append");
    }

    #[tokio::test]
    async fn live_thread_shutdown_does_not_materialize_empty_thread_metadata() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let thread_id = ThreadId::default();
        let live_thread = LiveThread::create(store.clone(), create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("live rollout path");

        live_thread.shutdown().await.expect("shutdown thread");

        assert!(
            !tokio::fs::try_exists(rollout_path.as_path())
                .await
                .expect("rollout path should be checkable")
        );
        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("sqlite metadata read"),
            None
        );
    }

    #[tokio::test]
    async fn live_thread_shutdown_with_buffered_items_materializes_before_metadata_read() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let thread_id = ThreadId::default();
        let live_thread = LiveThread::create(store.clone(), create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("live rollout path");

        live_thread
            .append_items(&[RolloutItem::EventMsg(EventMsg::TokenCount(
                protocol::protocol::TokenCountEvent {
                    cache_usage: None,
                    info: None,
                    rate_limits: None,
                },
            ))])
            .await
            .expect("append metadata-only item");
        live_thread.shutdown().await.expect("shutdown thread");

        assert!(
            tokio::fs::try_exists(rollout_path.as_path())
                .await
                .expect("rollout path should be checkable")
        );
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(metadata.rollout_path, rollout_path);
    }

    #[tokio::test]
    async fn live_thread_resume_loads_history_before_observing_metadata() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let uuid = uuid::Uuid::from_u128(401);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T17-00-00", uuid).expect("session file");
        let live_thread = LiveThread::resume(
            store,
            ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: false,
                metadata: ThreadPersistenceMetadata {
                    cwd: Some(home.path().to_path_buf()),
                    model_provider: "different-provider".to_string(),
                    memory_mode: ThreadMemoryMode::Enabled,
                    root_agent_role: None,
                    root_agent_role_description: None,
                    root_agent_role_instructions: None,
                    root_agent_path: None,
                    root_thread_mode: None,
                },
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            },
        )
        .await
        .expect("resume live thread");

        live_thread
            .append_items(&[user_message_item("new live append")])
            .await
            .expect("append after resume");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(
            metadata.created_at.to_rfc3339(),
            "2025-01-03T17:00:00+00:00"
        );
        assert_eq!(metadata.model_provider, "test-provider");
        assert_eq!(
            metadata.first_user_message.as_deref(),
            Some("Hello from user")
        );
    }

    #[tokio::test]
    async fn live_thread_resume_uses_supplied_history_for_metadata() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let uuid = uuid::Uuid::from_u128(403);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T18-00-00", uuid).expect("session file");
        let supplied_message = "Supplied resume history";
        let live_thread = LiveThread::resume(
            store,
            ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: Some(vec![user_message_item(supplied_message)]),
                include_archived: false,
                metadata: ThreadPersistenceMetadata {
                    cwd: Some(home.path().to_path_buf()),
                    model_provider: "different-provider".to_string(),
                    memory_mode: ThreadMemoryMode::Enabled,
                    root_agent_role: None,
                    root_agent_role_description: None,
                    root_agent_role_instructions: None,
                    root_agent_path: None,
                    root_thread_mode: None,
                },
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            },
        )
        .await
        .expect("resume live thread with supplied history");

        live_thread
            .append_items(&[RolloutItem::EventMsg(EventMsg::TokenCount(
                protocol::protocol::TokenCountEvent {
                    cache_usage: None,
                    info: None,
                    rate_limits: None,
                },
            ))])
            .await
            .expect("append after resume");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(
            metadata.first_user_message.as_deref(),
            Some(supplied_message)
        );
    }

    #[tokio::test]
    async fn live_thread_resume_loads_history_from_explicit_external_rollout_path() {
        let home = TempDir::new().expect("temp dir");
        let external_home = TempDir::new().expect("external temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let uuid = uuid::Uuid::from_u128(402);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = write_session_file(external_home.path(), "2025-01-03T17-30-00", uuid)
            .expect("external session file");
        let live_thread = LiveThread::resume(
            store,
            ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: false,
                metadata: ThreadPersistenceMetadata {
                    cwd: Some(home.path().to_path_buf()),
                    model_provider: "different-provider".to_string(),
                    memory_mode: ThreadMemoryMode::Enabled,
                    root_agent_role: None,
                    root_agent_role_description: None,
                    root_agent_role_instructions: None,
                    root_agent_path: None,
                    root_thread_mode: None,
                },
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            },
        )
        .await
        .expect("resume external live thread");

        live_thread
            .append_items(&[user_message_item("new external append")])
            .await
            .expect("append after external resume");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(
            metadata.created_at.to_rfc3339(),
            "2025-01-03T17:30:00+00:00"
        );
        assert_eq!(metadata.model_provider, "test-provider");
        assert_eq!(
            metadata.first_user_message.as_deref(),
            Some("Hello from user")
        );
    }

    #[tokio::test]
    async fn create_thread_rejects_missing_cwd() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();
        let mut params = create_thread_params(thread_id);
        params.metadata.cwd = None;

        let err = store
            .create_thread(params)
            .await
            .expect_err("local thread store should require cwd");

        assert!(matches!(
            err,
            ThreadStoreError::InvalidRequest { message }
                if message == "local thread store requires a cwd"
        ));
    }

    #[tokio::test]
    async fn discard_thread_drops_unmaterialized_live_writer() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");
        store
            .discard_thread(thread_id)
            .await
            .expect("discard live thread");

        assert!(
            !tokio::fs::try_exists(rollout_path.as_path())
                .await
                .expect("check rollout path")
        );
        let err = store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("write after discard")],
            })
            .await
            .expect_err("discard should remove the live thread writer");
        assert!(
            matches!(err, ThreadStoreError::ThreadNotFound { thread_id: missing } if missing == thread_id)
        );
    }

    #[tokio::test]
    async fn resume_thread_reopens_live_writer_and_appends() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let thread_id = ThreadId::default();

        let first_store = LocalThreadStore::new(config.clone(), /*state_db*/ None);
        first_store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create initial thread");
        first_store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("before resume")],
            })
            .await
            .expect("append initial item");
        first_store
            .persist_thread(thread_id)
            .await
            .expect("persist initial thread");
        first_store
            .flush_thread(thread_id)
            .await
            .expect("flush initial thread");
        let rollout_path = first_store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");
        first_store
            .shutdown_thread(thread_id)
            .await
            .expect("shutdown initial writer");

        let resumed_store = LocalThreadStore::new(config, /*state_db*/ None);
        resumed_store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: None,
                history: None,
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");
        resumed_store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("after resume")],
            })
            .await
            .expect("append resumed item");
        resumed_store
            .flush_thread(thread_id)
            .await
            .expect("flush resumed thread");

        assert_rollout_contains_message(rollout_path.as_path(), "before resume").await;
        assert_rollout_contains_message(rollout_path.as_path(), "after resume").await;
    }

    #[tokio::test]
    async fn live_writer_generation_changes_after_shutdown_and_resume() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let thread_id = ThreadId::default();

        let store = LocalThreadStore::new(config, /*state_db*/ None);
        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("before shutdown")],
            })
            .await
            .expect("append initial item");
        store
            .persist_thread(thread_id)
            .await
            .expect("persist initial thread");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush initial thread");

        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");
        let before = store
            .live_writer_generation(thread_id)
            .await
            .expect("read live writer generation")
            .expect("healthy live writer has a generation");

        store
            .shutdown_thread(thread_id)
            .await
            .expect("shutdown initial writer");
        assert!(
            store.live_writer_generation(thread_id).await.is_err(),
            "shutdown must remove the live writer generation"
        );

        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");
        let after = store
            .live_writer_generation(thread_id)
            .await
            .expect("read resumed live writer generation")
            .expect("resumed live writer has a generation");

        assert_ne!(before, after, "resume must allocate a new writer generation");
    }

    #[tokio::test]
    async fn resume_thread_with_known_path_does_not_need_history_contents() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let thread_id = ThreadId::default();

        let first_store = LocalThreadStore::new(config.clone(), /*state_db*/ None);
        first_store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create initial thread");
        first_store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("before resume")],
            })
            .await
            .expect("append initial item");
        first_store
            .persist_thread(thread_id)
            .await
            .expect("persist initial thread");
        first_store
            .flush_thread(thread_id)
            .await
            .expect("flush initial thread");
        let rollout_path = first_store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");
        first_store
            .shutdown_thread(thread_id)
            .await
            .expect("shutdown initial writer");

        let resumed_store = LocalThreadStore::new(config, /*state_db*/ None);
        resumed_store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path.clone()),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread from known path");
        resumed_store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("after resume")],
            })
            .await
            .expect("append resumed item");
        resumed_store
            .flush_thread(thread_id)
            .await
            .expect("flush resumed thread");

        assert_rollout_contains_message(rollout_path.as_path(), "before resume").await;
        assert_rollout_contains_message(rollout_path.as_path(), "after resume").await;
    }

    #[tokio::test]
    async fn create_thread_rejects_duplicate_live_writer() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");

        let err = store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect_err("duplicate live writer should fail");

        assert!(matches!(err, ThreadStoreError::InvalidRequest { .. }));
        assert!(err.to_string().contains("already has a live local writer"));
    }

    #[tokio::test]
    async fn resume_thread_rejects_duplicate_live_writer() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("live rollout path");
        let err = store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect_err("duplicate live resume should fail");
        assert!(matches!(err, ThreadStoreError::InvalidRequest { .. }));
        assert!(err.to_string().contains("already has a live local writer"));
    }

    #[tokio::test]
    async fn resume_thread_rejects_missing_cwd() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = uuid::Uuid::from_u128(407);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-04T11-30-00", uuid).expect("session file");
        let err = store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: true,
                metadata: ThreadPersistenceMetadata {
                    cwd: None,
                    model_provider: "test-provider".to_string(),
                    memory_mode: ThreadMemoryMode::Enabled,
                    root_agent_role: None,
                    root_agent_role_description: None,
                    root_agent_role_instructions: None,
                    root_agent_path: None,
                    root_thread_mode: None,
                },
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect_err("missing cwd should fail");

        assert!(matches!(err, ThreadStoreError::InvalidRequest { .. }));
        assert!(err.to_string().contains("requires a cwd"));
    }

    #[tokio::test]
    async fn load_history_uses_live_writer_rollout_path() {
        let home = TempDir::new().expect("temp dir");
        let external_home = TempDir::new().expect("external temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = uuid::Uuid::from_u128(404);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = write_session_file(external_home.path(), "2025-01-04T10-00-00", uuid)
            .expect("external session file");

        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("external history item")],
            })
            .await
            .expect("append live item");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush live thread");

        let history = store
            .load_history(LoadThreadHistoryParams {
                thread_id,
                include_archived: false,
            })
            .await
            .expect("load external live history");

        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == "external history item"
            )
        }));
        let reads = &store.live_writer_history_reads;
        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.read_for_known_live_lifecycle(thread_id).await;
        assert_eq!(reads.load(ordering), 0);
        let explicit = store.read_thread(ReadThreadParams {
            thread_id,
            include_archived: true,
            include_history: true,
        }).await.expect("explicit read");
        assert_eq!(reads.load(ordering), 1);
        assert!(explicit.history.expect("history").items.iter().any(|item| {
            matches!(item, RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if event.message == "external history item")
        }));
    }

    #[tokio::test]
    async fn load_history_uses_live_writer_head_segment_after_compaction() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::new();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        let initial_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("initial rollout path");

        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("before compact")],
            })
            .await
            .expect("append pre-compact item");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![RolloutItem::Compacted(CompactedItem {
                    message: "compact checkpoint".to_string(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                })],
            })
            .await
            .expect("append compact item");

        let head_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("head rollout path");
        assert_ne!(head_path, initial_path);

        let mut meta = rollout::read_session_meta_line(&head_path)
            .await
            .expect("head metadata");
        meta.meta.subscriptions = Some(Vec::new());
        rollout::append_rollout_item_to_path(&head_path, &RolloutItem::SessionMeta(meta))
            .await
            .expect("append head subscriptions");
        assert_eq!(
            store.read_thread_subscriptions(thread_id, false).await.unwrap(),
            Some(Vec::new())
        );

        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("after compact")],
            })
            .await
            .expect("append post-compact item");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush live thread");

        let history = store
            .load_history(LoadThreadHistoryParams {
                thread_id,
                include_archived: false,
            })
            .await
            .expect("load head history");

        assert_eq!(history.thread_id, thread_id);
        assert!(history.items.iter().any(|item| {
            matches!(item, RolloutItem::Compacted(CompactedItem { message, .. }) if message == "compact checkpoint")
        }));
        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::ResponseItem(ResponseItem::Message {
                    role,
                    content,
                    ..
                }) if role == "assistant"
                    && content.iter().any(|content| matches!(
                        content,
                        ContentItem::OutputText { text } if text == "compact checkpoint"
                    ))
            )
        }));
        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == "after compact"
            )
        }));
        assert!(!history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == "before compact"
            )
        }));

        let read_thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read head thread");
        assert!(
            read_thread
                .history
                .expect("read history")
                .items
                .iter()
                .any(|item| matches!(
                    item,
                    RolloutItem::ResponseItem(ResponseItem::Message {
                        role,
                        content,
                        ..
                    }) if role == "assistant"
                        && content.iter().any(|content| matches!(
                            content,
                            ContentItem::OutputText { text } if text == "compact checkpoint"
                        ))
                )),
            "read_thread should restore the compact summary from the head segment"
        );

        let read_by_path = store
            .read_thread_by_rollout_path(
                initial_path,
                /*include_archived*/ false,
                /*include_history*/ true,
            )
            .await
            .expect("read head thread by base rollout path");
        assert!(
            read_by_path
                .history
                .expect("path history")
                .items
                .iter()
                .any(|item| matches!(
                    item,
                    RolloutItem::ResponseItem(ResponseItem::Message {
                        role,
                        content,
                        ..
                    }) if role == "assistant"
                        && content.iter().any(|content| matches!(
                            content,
                            ContentItem::OutputText { text } if text == "compact checkpoint"
                        ))
                )),
            "read_thread_by_rollout_path should resolve the head segment and restore the compact summary"
        );
    }

    #[tokio::test]
    async fn read_thread_with_history_prefers_live_writer_head_over_stale_sqlite_path() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = Arc::new(LocalThreadStore::new(config, Some(runtime.clone())));
        let thread_id = ThreadId::new();
        let live_thread = LiveThread::create(store.clone(), create_thread_params(thread_id))
            .await
            .expect("create live thread");

        live_thread
            .append_items(&[user_message_item("before compact")])
            .await
            .expect("append pre-compact item");
        live_thread.flush().await.expect("flush initial segment");
        let initial_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("initial rollout path");
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata should exist");
        assert_eq!(metadata.rollout_path, initial_path);
        let stale_path = home.path().join(format!("stale-before-{thread_id}.jsonl"));
        tokio::fs::copy(initial_path.as_path(), stale_path.as_path())
            .await
            .expect("copy stale rollout path");
        let mut stale_metadata = metadata.clone();
        stale_metadata.rollout_path = stale_path;
        stale_metadata.title = "Pinned sqlite title".to_string();
        stale_metadata.preview = Some("SQLite preview".to_string());
        runtime
            .upsert_thread(&stale_metadata)
            .await
            .expect("upsert stale sqlite metadata");

        live_thread
            .append_items(&[RolloutItem::Compacted(CompactedItem {
                message: "compact checkpoint".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            })])
            .await
            .expect("append compact item");
        let head_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("head rollout path");
        assert_ne!(head_path, initial_path);
        live_thread
            .append_items(&[RolloutItem::EventMsg(EventMsg::ExecCommandBegin(
                exec_command_begin_item("exec-after-compact", "turn-after-compact"),
            ))])
            .await
            .expect("append live command");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read live thread with history");

        assert_eq!(
            thread
                .rollout_path
                .as_deref()
                .map(std::fs::canonicalize)
                .transpose()
                .expect("canonical thread rollout path"),
            Some(std::fs::canonicalize(head_path.as_path()).expect("canonical head path"))
        );
        assert_eq!(thread.name.as_deref(), Some("Pinned sqlite title"));
        assert_eq!(thread.preview, "SQLite preview");
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(event))
                    if event.call_id == "exec-after-compact"
            )
        }));
    }

    #[tokio::test]
    async fn read_thread_uses_live_writer_rollout_path_for_external_resume() {
        let home = TempDir::new().expect("temp dir");
        let external_home = TempDir::new().expect("external temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = uuid::Uuid::from_u128(406);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = write_session_file(external_home.path(), "2025-01-04T11-00-00", uuid)
            .expect("external session file");

        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path.clone()),
                history: None,
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read external live thread");

        assert_eq!(
            thread
                .rollout_path
                .as_deref()
                .map(std::fs::canonicalize)
                .transpose()
                .expect("canonical thread rollout path"),
            Some(std::fs::canonicalize(rollout_path.as_path()).expect("canonical rollout path"))
        );
        assert!(thread.history.expect("history").items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == "Hello from user"
            )
        }));
    }

    #[tokio::test]
    async fn load_history_uses_live_writer_rollout_path_for_archived_source() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = uuid::Uuid::from_u128(405);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = write_archived_session_file(home.path(), "2025-01-04T10-30-00", uuid)
            .expect("archived session file");

        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: None,
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live archived thread");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("archived live history item")],
            })
            .await
            .expect("append live item");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush live thread");

        let err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect_err("active-only read should reject archived live thread");
        assert!(matches!(
            err,
            ThreadStoreError::RolloutNotFound { .. }
        ));

        let err = store
            .load_history(LoadThreadHistoryParams {
                thread_id,
                include_archived: false,
            })
            .await
            .expect_err("active-only history should reject archived live thread");
        assert!(matches!(err, ThreadStoreError::InvalidRequest { .. }));
        assert!(err.to_string().contains("archived"));

        let history = store
            .load_history(LoadThreadHistoryParams {
                thread_id,
                include_archived: true,
            })
            .await
            .expect("load archived live history");

        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == "archived live history item"
            )
        }));
    }

    #[tokio::test]
    async fn read_thread_by_rollout_path_includes_history() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();

        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create thread");
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("path read")],
            })
            .await
            .expect("append item");
        store.flush_thread(thread_id).await.expect("flush thread");
        let rollout_path = store
            .live_rollout_path(thread_id)
            .await
            .expect("load rollout path");

        let thread = store
            .read_thread_by_rollout_path(
                rollout_path,
                /*include_archived*/ true,
                /*include_history*/ true,
            )
            .await
            .expect("read thread by rollout path");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(
            thread
                .history
                .expect("history")
                .items
                .into_iter()
                .filter(|item| matches!(item, RolloutItem::EventMsg(EventMsg::UserMessage(_))))
                .count(),
            1
        );
    }

    fn create_thread_params(thread_id: ThreadId) -> CreateThreadParams {
        CreateThreadParams {
            thread_id,
            forked_from_id: None,
            source: SessionSource::Exec,
            thread_source: None,
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: thread_metadata(),
            event_persistence_mode: ThreadEventPersistenceMode::Limited,
        }
    }

    fn thread_metadata() -> ThreadPersistenceMetadata {
        ThreadPersistenceMetadata {
            cwd: Some(std::env::current_dir().expect("cwd")),
            model_provider: "test-provider".to_string(),
            memory_mode: ThreadMemoryMode::Enabled,
            root_agent_role: None,
            root_agent_role_description: None,
            root_agent_role_instructions: None,
            root_agent_path: None,
            root_thread_mode: None,
        }
    }

    fn user_message_item(message: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: message.to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }))
    }

    fn exec_command_begin_item(call_id: &str, turn_id: &str) -> ExecCommandBeginEvent {
        let cwd = std::env::current_dir()
            .expect("cwd")
            .try_into()
            .expect("cwd should be absolute");
        ExecCommandBeginEvent {
            call_id: call_id.to_string(),
            process_id: Some(format!("process-{call_id}")),
            turn_id: turn_id.to_string(),
            started_at_ms: 123,
            command: vec!["printf".to_string(), "hi".to_string()],
            cwd,
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "printf hi".to_string(),
            }],
            source: ExecCommandSource::Agent,
            interaction_input: None,
            notify_on: Some(ExecCommandNotifyOn::Exit),
        }
    }

    async fn assert_rollout_contains_message(path: &std::path::Path, expected: &str) {
        let (items, _, _) = RolloutRecorder::load_rollout_items(path)
            .await
            .expect("load rollout items");
        assert!(items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event)) if event.message == expected
            )
        }));
    }

    /// The flag must reach the rollout parser, not be swallowed by the store.
    ///
    /// `include_latest_run_config=true` is the `thread/read` contract: the
    /// result carries the newest run config even when it sits past the head.
    /// `false` is the warm `turn/start` contract: no tail scan, so that same
    /// run config is absent while the head's own facts still arrive. A store
    /// that ignored the argument and always scanned (or always skipped) would
    /// make these two assertions equal.
    #[tokio::test]
    async fn read_loaded_resume_thread_forwards_the_run_config_flag_to_the_parser() {
        use protocol::protocol::ThreadRunConfig;
        use protocol::protocol::ThreadRunConfigUpdatedEvent;

        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::default();
        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");

        // Head: session meta plus a first user message, so the summary is
        // satisfied and the run config below falls past the head.
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![user_message_item("head message")],
            })
            .await
            .expect("append head message");
        let run_config = ThreadRunConfig {
            model: "tail-config-latest".to_string(),
            model_provider: "test-provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        };
        store
            .append_items(AppendThreadItemsParams {
                thread_id,
                items: vec![RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
                    ThreadRunConfigUpdatedEvent {
                        run_config: run_config.clone(),
                    },
                ))],
            })
            .await
            .expect("append run config");
        store
            .flush_thread(thread_id)
            .await
            .expect("flush rollout");

        let latest = |thread: &StoredThread| {
            thread
                .history
                .as_ref()?
                .items
                .iter()
                .rev()
                .find_map(|item| match item {
                    RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
                        Some(event.run_config.clone())
                    }
                    _ => None,
                })
        };

        let with_config = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
            .await
            .expect("projected read with the tail scan");
        assert_eq!(
            latest(&with_config),
            Some(run_config.clone()),
            "thread/read needs the newest run config, so true must scan the tail"
        );

        let head_only = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("projected read without the tail scan");
        assert_eq!(
            latest(&head_only),
            None,
            "the warm path passes false, so the post-head run config must be absent"
        );
        assert_eq!(
            head_only.thread_id, with_config.thread_id,
            "skipping the tail must not change the head-derived identity"
        );
        assert_eq!(
            head_only.cwd, with_config.cwd,
            "skipping the tail must not change the head-derived session cwd"
        );
    }

    /// Two consecutive projected reads must agree field by field.
    ///
    /// The warm `turn/start` path reads this projection on every send, so a
    /// change that only shows up on the second call (or that drops a field the
    /// first call had) would silently corrupt repair input.
    #[tokio::test]
    async fn read_loaded_resume_thread_is_stable_across_calls() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(4242);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        );
        builder.model_provider = Some("claude_cli".to_string());
        builder.cwd = home.path().to_path_buf();
        builder.agent_nickname = Some("steady-nickname".to_string());
        builder.agent_role = Some("steady-role".to_string());
        let metadata = builder.build("claude_cli");
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        let first = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("first projected read");
        let second = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("second projected read");

        assert_eq!(first.thread_id, second.thread_id);
        assert_eq!(first.rollout_path, second.rollout_path);
        assert_eq!(first.archived_at, second.archived_at);
        assert_eq!(first.forked_from_id, second.forked_from_id);
        assert_eq!(first.agent_nickname, second.agent_nickname);
        assert_eq!(first.agent_role, second.agent_role);
        assert_eq!(first.agent_path, second.agent_path);
        assert_eq!(first.model_provider, second.model_provider);
        assert_eq!(first.cwd, second.cwd);
        assert_eq!(first.preview, second.preview);
        assert_eq!(
            serde_json::to_value(&first.git_info).expect("first git info"),
            serde_json::to_value(&second.git_info).expect("second git info"),
            "git info must match across repeated projected reads"
        );
        assert_eq!(first.thread_status, second.thread_status);
        let first_history = first.history.expect("first history").items;
        let second_history = second.history.expect("second history").items;
        assert_eq!(
            first_history.len(),
            second_history.len(),
            "repeated projected reads must not change history length"
        );
        assert_eq!(
            serde_json::to_value(&first_history).expect("first history json"),
            serde_json::to_value(&second_history).expect("second history json"),
            "repeated projected reads must return identical history"
        );
    }

    /// The projection must never serve a stale snapshot after the rollout changes.
    ///
    /// Appending past the head is intentionally invisible to this projection,
    /// so the test rewrites the file's head instead: the second call must see
    /// the new `forked_from_id` rather than the first call's snapshot.
    #[tokio::test]
    async fn read_loaded_resume_thread_sees_rollout_changes() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(5151);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let metadata = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        )
        .build("test-provider");
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        let before = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("projected read before rewrite");

        let fork_source = uuid::Uuid::from_u128(5152);
        crate::local::test_support::write_session_file_with_fork(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            uuid,
            "rewritten head message",
            Some("test-provider"),
            Some(fork_source),
        )
        .expect("rewrite session file");

        let after = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("projected read after rewrite");

        assert_eq!(
            before.forked_from_id, None,
            "the first read must reflect the original head"
        );
        assert_eq!(
            after.forked_from_id,
            Some(ThreadId::from_string(&fork_source.to_string()).expect("fork id")),
            "the projection must see the rewritten head, not a stale snapshot"
        );
    }

    /// The projected read must not pay a second SQLite round trip for a row it
    /// has already read in the same call.
    #[tokio::test]
    async fn read_loaded_resume_thread_reads_sqlite_metadata_once() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = uuid::Uuid::from_u128(6262);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let metadata = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            chrono::Utc::now(),
            SessionSource::VSCode,
        )
        .build("test-provider");
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        store
            .projected_resume_sqlite_reads
            .store(0, std::sync::atomic::Ordering::Relaxed);
        store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
            .await
            .expect("projected read");
        assert_eq!(
            store
                .projected_resume_sqlite_reads
                .load(std::sync::atomic::Ordering::Relaxed),
            1,
            "the same row must be read once and reused for both overlays"
        );
    }

    /// A brand-new live thread's rollout file is not on disk until the first
    /// flush. The new-session head read (`include_history = false`) must report
    /// "no rollout yet" without scanning the active sessions tree, which would
    /// only be a guaranteed miss on every new session.
    #[tokio::test]
    async fn new_session_head_read_skips_active_tree_search() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let thread_id = ThreadId::new();
        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        // No append/persist/flush: the rollout file does not exist yet, exactly
        // as it does when session init awaits the head read right after create.
        let err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect_err("an unmaterialized new thread has no rollout to read");
        assert!(
            matches!(
                &err,
                ThreadStoreError::RolloutNotFound {
                    thread_id: missing_thread_id,
                } if *missing_thread_id == thread_id
            ),
            "the read must report a missing rollout for this thread; got {err:?}"
        );
        assert_eq!(
            store
                .rollout_path_active_searches
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "the head read must not scan the active sessions tree for a live thread"
        );
    }

    /// When a live recorder still holds a path but the file has been moved to
    /// the archived collection (for example an archive whose live shutdown
    /// timed out, a cross-process archive, or an external move), the archived
    /// lookup must still find it. Skipping only the active-tree search must not
    /// lose the archived rollout.
    #[tokio::test]
    async fn archived_rollout_is_still_found_when_live_path_is_gone() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = uuid::Uuid::from_u128(918_273);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        // Register the live recorder so `live_writer::rollout_path` resolves to a
        // path under the active sessions tree...
        store
            .create_thread(create_thread_params(thread_id))
            .await
            .expect("create live thread");
        // ...then place the rollout only under the archived collection, leaving
        // the recorder's active path dangling. No SQLite row exists, so the read
        // must fall through to the archived file search.
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("archived session file");
        assert!(archived_path.exists(), "archived rollout should be on disk");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect("archived rollout must still be readable");
        assert_eq!(thread.thread_id, thread_id);
        assert!(thread.archived_at.is_some(), "the rollout is archived");

        // `include_archived = false` keeps the old "no rollout found" behavior.
        let err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect_err("archived rollouts are not eligible without include_archived");
        assert!(
            matches!(
                &err,
                ThreadStoreError::RolloutNotFound {
                    thread_id: missing_thread_id,
                } if *missing_thread_id == thread_id
            ),
            "got {err:?}"
        );
    }

    // ------------------------------------------------------------------
    // git de-duplication on the create path (task e63b0c26)
    // ------------------------------------------------------------------

    /// Build a throwaway git repo so `collect_git_info` has real work to do and
    /// the per-cwd counter is deterministic.
    fn init_git_repo(dir: &std::path::Path) {
        let run = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .expect("spawn git");
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        run(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "init"]);
    }

    fn create_params_with_cwd(thread_id: ThreadId, cwd: std::path::PathBuf) -> CreateThreadParams {
        let mut params = create_thread_params(thread_id);
        params.metadata.cwd = Some(cwd);
        params
    }

    /// Read the git snapshot written into the rollout's first `session_meta` line.
    async fn rollout_git(rollout_path: &std::path::Path) -> Option<protocol::protocol::GitInfo> {
        let (items, _, _) = rollout::RolloutRecorder::load_rollout_items(rollout_path)
            .await
            .expect("load rollout items");
        items.into_iter().find_map(|item| match item {
            RolloutItem::SessionMeta(line) => Some(line.git),
            _ => None,
        }).flatten()
    }

    /// One new-thread create in a git repo must collect git exactly once, and
    /// both the SQLite metadata and the JSONL session_meta must carry the same
    /// non-empty git snapshot.
    #[tokio::test]
    async fn create_collects_git_once_and_both_sinks_agree() {
        let repo = TempDir::new().expect("repo dir");
        init_git_repo(repo.path());
        let home = TempDir::new().expect("home");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db init");
        let store = Arc::new(LocalThreadStore::new(config.clone(), Some(runtime.clone())));
        let thread_id = ThreadId::new();

        git_info::counter::reset_collect_git_info_call_count(repo.path());
        let live = LiveThread::create(
            store.clone(),
            create_params_with_cwd(thread_id, repo.path().to_path_buf()),
        )
        .await
        .expect("create live thread");
        // Path A (JSONL) is written lazily on first persist.
        live.persist().await.expect("persist");
        let rollout_path = live
            .local_rollout_path()
            .await
            .expect("rollout path")
            .expect("materialized rollout path");

        let calls = git_info::counter::collect_git_info_call_count(repo.path());
        assert_eq!(calls, 1, "git must be collected exactly once per create, got {calls}");

        // SQLite metadata git columns.
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("get thread")
            .expect("thread metadata row");
        assert!(metadata.git_sha.is_some(), "sqlite git_sha should be set");
        assert!(metadata.git_branch.is_some(), "sqlite git_branch should be set");

        // JSONL session_meta git.
        let jsonl_git = rollout_git(rollout_path.as_path())
            .await
            .expect("jsonl session_meta should carry git");

        // Both sinks carry the same commit sha and branch.
        assert_eq!(
            metadata.git_sha.clone(),
            jsonl_git.commit_hash.as_ref().map(|sha| sha.0.clone()),
            "sqlite and jsonl commit sha must agree"
        );
        assert_eq!(
            metadata.git_branch.clone(),
            jsonl_git.branch,
            "sqlite and jsonl branch must agree"
        );
    }

    /// A non-git cwd must not invoke git at all and must write `git: None` to
    /// both sinks, while create still succeeds.
    #[tokio::test]
    async fn create_in_non_git_cwd_skips_git_and_succeeds() {
        let non_git = TempDir::new().expect("non-git dir");
        let home = TempDir::new().expect("home");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db init");
        let store = Arc::new(LocalThreadStore::new(config.clone(), Some(runtime.clone())));
        let thread_id = ThreadId::new();

        git_info::counter::reset_collect_git_info_call_count(non_git.path());
        let live = LiveThread::create(
            store.clone(),
            create_params_with_cwd(thread_id, non_git.path().to_path_buf()),
        )
        .await
        .expect("create live thread in non-git cwd");
        live.persist().await.expect("persist");
        let rollout_path = live
            .local_rollout_path()
            .await
            .expect("rollout path")
            .expect("materialized rollout path");

        let calls = git_info::counter::collect_git_info_call_count(non_git.path());
        assert_eq!(calls, 0, "non-git cwd must not collect git, got {calls}");
        assert!(
            rollout_git(rollout_path.as_path()).await.is_none(),
            "non-git cwd jsonl git must be None"
        );
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("get thread")
            .expect("thread metadata row");
        assert!(metadata.git_sha.is_none() && metadata.git_branch.is_none());
    }

    /// If a caller never seeds the recorder, the recorder must still collect git
    /// itself on first write (legacy default preserved). This guards against the
    /// new interface silently turning the default path into "no git".
    #[tokio::test]
    async fn recorder_without_seed_still_collects_git() {
        use rollout::RolloutConfig;
        use rollout::RolloutRecorder;
        use rollout::RolloutRecorderParams;

        let repo = TempDir::new().expect("repo dir");
        init_git_repo(repo.path());
        let home = TempDir::new().expect("home");
        let config = RolloutConfig {
            codex_home: home.path().to_path_buf(),
            sqlite_home: home.path().to_path_buf(),
            cwd: repo.path().to_path_buf(),
            model_provider_id: "test-provider".to_string(),
            generate_memories: false,
        };
        let thread_id = ThreadId::new();
        let recorder = RolloutRecorder::new(
            &config,
            RolloutRecorderParams::new(
                thread_id,
                None,
                SessionSource::Exec,
                None,
                None,
                None,
                None,
                BaseInstructions::default(),
                Vec::new(),
            ),
        )
        .await
        .expect("recorder");

        git_info::counter::reset_collect_git_info_call_count(repo.path());
        // No `set_initial_git`: the recorder must collect on first write.
        recorder
            .record_canonical_items(vec![user_message_item("hello")])
            .await
            .expect("record");
        recorder.persist().await.expect("persist");

        let calls = git_info::counter::collect_git_info_call_count(repo.path());
        assert_eq!(calls, 1, "unseeded recorder must collect git once, got {calls}");
        assert!(
            rollout_git(recorder.rollout_path().as_path()).await.is_some(),
            "unseeded recorder must still write git"
        );
        recorder.shutdown().await.expect("shutdown");
    }
}
