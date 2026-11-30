use protocol::ThreadId;
use protocol::protocol::RolloutItem;
use protocol::subscriptions::PersistedSubscription;
use std::any::Any;

use crate::AppendThreadItemsParams;
use crate::ArchiveThreadParams;
use crate::CreateThreadParams;
use crate::ItemPage;
use crate::ListItemsParams;
use crate::ListThreadsParams;
use crate::ListTurnsParams;
use crate::LoadThreadHistoryParams;
use crate::ReadThreadByRolloutPathParams;
use crate::ReadThreadParams;
use crate::ReadThreadProviderFactsParams;
use crate::ResumeThreadParams;
use crate::StoredThread;
use crate::StoredThreadHistory;
use crate::ThreadArchiveStatus;
use crate::ThreadPage;
use crate::ThreadStoreError;
use crate::ThreadStoreFuture;
use crate::ThreadStoreResult;
use crate::ThreadTitleUpdate;
use crate::TurnPage;
use crate::UpdateThreadMetadataParams;

/// Outcome of one restart-recovery durable-boundary probe.
///
/// `interrupted` is the verdict the caller must act on (identical whether or
/// not the probe was served from a cache). `cache_hit` is purely observational:
/// it lets the caller report how many probes avoided re-reading the rollout tail
/// — either by hitting the process-local result cache or by being merged with a
/// concurrent in-flight probe of the same thread (single-flight). A merged
/// follower reports `cache_hit = true` even when the leader returned a negative
/// (no path / manifest / session_meta mismatch) that never touched the result
/// cache, so `cache_hit` means "did not scan here", not "served from the result
/// cache specifically".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartRecoveryProbe {
    pub interrupted: bool,
    pub cache_hit: bool,
}

/// Storage-neutral thread persistence boundary.
pub trait ThreadStore: Any + Send + Sync {
    /// Return this store as [`Any`] for implementation-owned escape hatches.
    fn as_any(&self) -> &dyn Any;

    /// Creates a new live thread.
    fn create_thread(
        &self,
        params: CreateThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Seed the first `session_meta` write with a pre-collected git snapshot.
    ///
    /// `git` is `Some` when the caller collected git and `None` when the caller
    /// already determined the cwd is not a git repository. The default
    /// implementation is a no-op so stores that do not persist a JSONL
    /// `session_meta` line (e.g. the in-memory store) need no change; such
    /// stores must still call `create_thread` normally.
    ///
    /// This never materializes the rollout on its own; it only affects the
    /// lazily written first `session_meta` line.
    fn set_initial_git(
        &self,
        _thread_id: ThreadId,
        _git: Option<protocol::protocol::GitInfo>,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        Box::pin(async { Ok(()) })
    }

    /// Reopens an existing thread for live appends.
    fn resume_thread(
        &self,
        params: ResumeThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Appends canonical rollout items to a live thread.
    ///
    /// This is the raw history API. It does not infer metadata from item contents. Callers that
    /// need metadata updates should call [`ThreadStore::update_thread_metadata`] with explicit
    /// metadata facts prepared above the store.
    fn append_items(
        &self,
        params: AppendThreadItemsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Materializes the thread if persistence is lazy, then persists all queued items.
    fn persist_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Flushes all queued items and returns once they are durable/readable.
    fn flush_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Flushes pending items and closes the live thread writer.
    fn shutdown_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Discards the live thread writer without forcing pending in-memory items to become durable.
    ///
    /// Core calls this when session initialization fails after a live writer has been created.
    /// Implementations should release any live writer resources for the thread while preserving
    /// already-durable thread data.
    fn discard_thread(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Loads persisted history for resume, fork, rollback, and memory jobs.
    fn load_history(
        &self,
        params: LoadThreadHistoryParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThreadHistory>>;

    /// Reads a thread summary and optionally its persisted history.
    fn read_thread(
        &self,
        params: ReadThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>>;

    /// Reads only the durable archived/active fact for a thread.
    ///
    /// This exists for lifecycle paths that must decide whether a thread still
    /// needs archiving without paying for rollout parsing. Implementations with
    /// a metadata index answer from it; `Ok(None)` means the store cannot
    /// answer without a rollout read, so the caller must fall back to
    /// [`ThreadStore::read_thread`].
    fn read_thread_archive_status(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<ThreadArchiveStatus>>> {
        Box::pin(async { Ok(None) })
    }

    /// Reads only the thread metadata needed to classify persisted provider facts.
    ///
    /// Callers that only need `StoredThread`'s metadata fields should not pay for rollout history
    /// materialization. Implementations may answer from current-state metadata; the returned
    /// thread must still carry the same metadata and error semantics as
    /// [`ThreadStore::read_thread`] with `include_history: true`, and must never populate
    /// `StoredThread::history`.
    ///
    /// The default implementation keeps the history read's error semantics, so a store that does
    /// not override this method stays correct even though it loses the optimization. It drops the
    /// materialized history before returning, so the "never populate history" contract holds for
    /// every implementation.
    ///
    /// Stores without a metadata index may answer from a rollout head summary instead. That keeps
    /// the classification facts identical; only the wording of an `Internal` read failure can
    /// differ, because the summary read and the history read report a broken rollout separately.
    fn read_thread_provider_facts(
        &self,
        params: ReadThreadProviderFactsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>> {
        Box::pin(async move {
            let params = ReadThreadParams {
                thread_id: params.thread_id,
                include_archived: params.include_archived,
                include_history: true,
            };
            let mut thread = self.read_thread(params).await?;
            thread.history = None;
            Ok(thread)
        })
    }

    /// Preserve read effects when lifecycle already has a live status.
    /// Only stores that can rule out repair and backend side effects may skip the read.
    fn read_for_known_live_lifecycle(&self, thread_id: ThreadId) -> ThreadStoreFuture<'_, ()> {
        Box::pin(async move {
            let _ = self
                .read_thread(ReadThreadParams {
                    thread_id,
                    include_archived: true,
                    include_history: true,
                })
                .await;
        })
    }

    /// Optional live-writer read for configuration repair only. History in
    /// the result contains only the session cwd, plus the latest run-config
    /// event when `include_latest_run_config` is set.
    ///
    /// `include_latest_run_config` controls the backward tail scan. With it
    /// set, the result also carries the latest run-config event in the file.
    /// Without it the tail scan is skipped, so a run config that appears after
    /// the head is not returned. A run config the head happened to collect
    /// before the summary was satisfied may still be retained, depending on
    /// where the head loop stopped. Either way the history must never be used
    /// to materialize a session.
    fn read_loaded_resume_thread(
        &self,
        _thread_id: ThreadId,
        _include_latest_run_config: bool,
    ) -> ThreadStoreFuture<'_, Option<StoredThread>> {
        Box::pin(async { None })
    }

    /// Reads only the persisted events needed to rebuild runtime-restart
    /// history and the latest durable run config, in file order.
    ///
    /// Stores that cannot scan a rollout without materializing full history
    /// should decline; callers fall back to [`ThreadStore::read_thread`].
    fn read_restart_history_items(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<RolloutItem>>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "read_restart_history_items",
            })
        })
    }

    /// Reads only the last status-bearing event of a thread's rollout at a
    /// known path, without materializing full history or scanning the session
    /// directory.
    ///
    /// Stores that cannot scan a rollout cheaply should decline; callers fall
    /// back to [`ThreadStore::read_thread`].
    fn read_last_agent_status_item_at_path(
        &self,
        _path: std::path::PathBuf,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<RolloutItem>>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "read_last_agent_status_item_at_path",
            })
        })
    }

    /// Whether the most recent durable turn ended in a runtime restart abort.
    /// Stores without verified local provenance decline eligibility.
    fn latest_turn_was_interrupted_for_runtime_restart(
        &self,
        _thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, bool> {
        Box::pin(async { false })
    }

    /// Whether the most recent durable turn ended in a runtime restart abort,
    /// additionally reporting whether the answer came from a process-local
    /// result cache. Stores that do not cache return `cache_hit = false`.
    ///
    /// The default forwards to
    /// [`ThreadStore::latest_turn_was_interrupted_for_runtime_restart`] so
    /// implementors that never cache need not override it; the verdict is
    /// identical by construction.
    fn restart_recovery_probe(
        &self,
        thread_id: ThreadId,
    ) -> ThreadStoreFuture<'_, RestartRecoveryProbe> {
        Box::pin(async move {
            let interrupted = self
                .latest_turn_was_interrupted_for_runtime_restart(thread_id)
                .await;
            RestartRecoveryProbe {
                interrupted,
                cache_hit: false,
            }
        })
    }

    /// Reads a rollout-backed thread by path when the store supports path-addressed lookups.
    ///
    /// Deprecated: new callers should use [`ThreadStore::read_thread`] instead.
    fn read_thread_by_rollout_path(
        &self,
        params: ReadThreadByRolloutPathParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>>;

    /// Lists stored threads matching the supplied filters.
    fn list_threads(
        &self,
        params: ListThreadsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadPage>>;

    /// Lists turns within a stored thread.
    fn list_turns(
        &self,
        _params: ListTurnsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<TurnPage>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "list_turns",
            })
        })
    }

    /// Lists persisted items within a stored turn.
    fn list_items(
        &self,
        _params: ListItemsParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ItemPage>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "list_items",
            })
        })
    }

    /// Applies a metadata patch and returns the updated thread.
    ///
    /// Implementations apply ordinary fields directly; `title` retains its documented
    /// set-if-absent semantics. Policy such as deciding whether an append-derived preview should be
    /// emitted belongs above the store.
    fn update_thread_metadata(
        &self,
        params: UpdateThreadMetadataParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>>;

    /// Atomically establishes a derived Chat display title only when no name exists.
    ///
    /// Non-Chat roots are returned unchanged.
    fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<ThreadTitleUpdate>>;

    /// Reads the latest persisted subscription snapshot for a thread.
    ///
    /// `Some(vec)` means a current-state snapshot exists, including `Some(Vec::new())`
    /// for an explicitly cleared subscription set. `None` means the store has no
    /// current-state snapshot and callers may choose a legacy fallback.
    fn read_thread_subscriptions(
        &self,
        _thread_id: ThreadId,
        _include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "read_thread_subscriptions",
            })
        })
    }

    /// Reads the latest persisted subscription snapshot, reusing already-loaded history items.
    ///
    /// Callers that already paid for the thread's replay history can pass its items
    /// so the store does not rescan the rollout file just for subscriptions. The
    /// items must be the thread's own replay history; implementations verify that
    /// from the leading `SessionMeta`. The default implementation ignores them and
    /// delegates to
    /// [`ThreadStore::read_thread_subscriptions`], which stays the authoritative
    /// fallback for callers without history.
    fn read_thread_subscriptions_with_history<'a>(
        &'a self,
        thread_id: ThreadId,
        include_archived: bool,
        _history_items: Option<&'a [RolloutItem]>,
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<Option<Vec<PersistedSubscription>>>> {
        self.read_thread_subscriptions(thread_id, include_archived)
    }

    /// Lists active threads whose current-state subscription snapshot is non-empty.
    fn list_thread_ids_with_active_subscriptions(
        &self,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<Vec<ThreadId>>> {
        Box::pin(async move {
            Err(ThreadStoreError::Unsupported {
                operation: "list_thread_ids_with_active_subscriptions",
            })
        })
    }

    /// Archives a thread.
    fn archive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>>;

    /// Unarchives a thread and returns its updated metadata.
    fn unarchive_thread(
        &self,
        params: ArchiveThreadParams,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<StoredThread>>;
}
