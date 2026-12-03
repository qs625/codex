//! Best-effort archive of the agent subtree behind a successful `close_agent`.
//!
//! `close_agent` runs entirely inside thread-service: on success it already
//! shut down and removed the receiver (and its live descendants) from the live
//! set before the `CollabCloseEnd` event reaches app-server. To make the closed
//! threads disappear from clients' sidebars we archive the receiver's persisted
//! agent subtree and broadcast the existing `thread/archived` notification.
//!
//! This is strictly a side effect of an already-successful close. Any error is
//! logged and swallowed, and the work runs detached so it can never delay or
//! fail the `close_agent` tool result or its `ItemCompleted` notification.

use std::time::Duration;

use super::*;
use app_server_protocol::ServerNotification;
use app_server_protocol::ThreadArchivedNotification;
use state::DirectionalThreadSpawnEdgeStatus;
use state_api::StateDbRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::ThreadAgentDirectoryRuntime;
use thread_service_api::ThreadLifecycleRuntime;
use thread_store::ArchiveThreadParams;
use thread_store::ReadThreadParams;
use tracing::debug;

/// Runtimes needed to take one thread out of service before archiving it.
///
/// This is the subset of [`ThreadRequestProcessor`] fields that
/// `prepare_thread_for_archive` / `finalize_thread_teardown` depend on, lifted
/// into a cloneable handle so the same logic can run inside a detached archive
/// task.
#[derive(Clone)]
pub(crate) struct ThreadArchiveDeps {
    pub(crate) live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    pub(crate) thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    pub(crate) outgoing: Arc<OutgoingMessageSender>,
    pub(crate) pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    pub(crate) thread_state_manager: ThreadStateManager,
    pub(crate) thread_watch_manager: ThreadWatchManager,
}

impl ThreadArchiveDeps {
    /// See [`ThreadRequestProcessor::finalize_thread_teardown`].
    pub(crate) async fn finalize_thread_teardown(&self, thread_id: ThreadId) {
        self.pending_thread_unloads.lock().await.remove(&thread_id);
        self.outgoing
            .cancel_requests_for_thread(thread_id, /*error*/ None)
            .await;
        self.thread_state_manager
            .remove_thread_state(thread_id)
            .await;
        self.thread_watch_manager
            .remove_thread(&thread_id.to_string())
            .await;
    }

    /// See [`ThreadRequestProcessor::prepare_thread_for_archive`].
    pub(crate) async fn prepare_thread_for_archive(&self, thread_id: ThreadId) {
        let trace_enabled = model_service::performance_timings_enabled();
        let total_started = trace_enabled.then(std::time::Instant::now);
        let mut live = false;
        let mut shutdown = None;
        let mut shutdown_timed_out = None;
        let mut remove_live_thread = None;
        let inspect_started = trace_enabled.then(std::time::Instant::now);
        let is_live = self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await;
        let inspect_live = inspect_started.map(|started| started.elapsed());
        if is_live {
            live = true;
            info!("thread {thread_id} was active; shutting down");
            let started = trace_enabled.then(std::time::Instant::now);
            match tokio::time::timeout(
                Duration::from_secs(10),
                self.thread_lifecycle_runtime.shutdown_live_thread(thread_id),
            )
            .await
            {
                Ok(Ok(_)) => shutdown_timed_out = Some(false),
                Ok(Err(_)) => {
                    shutdown_timed_out = Some(false);
                    error!(
                        "failed to submit Shutdown to thread {thread_id}; proceeding with archive"
                    );
                }
                Err(_) => {
                    shutdown_timed_out = Some(true);
                    warn!("thread {thread_id} shutdown timed out; proceeding with archive");
                }
            }
            shutdown = started.map(|started| started.elapsed());
            let started = trace_enabled.then(std::time::Instant::now);
            self.thread_lifecycle_runtime
                .remove_live_thread(thread_id)
                .await;
            remove_live_thread = started.map(|started| started.elapsed());
        }
        let started = trace_enabled.then(std::time::Instant::now);
        self.finalize_thread_teardown(thread_id).await;
        let finalize_teardown = started.map(|started| started.elapsed());
        let total = total_started.map(|started| started.elapsed());
        if let Some(total) = total
            && total >= Duration::from_millis(200)
        {
            let ms = |value: Option<Duration>| value.map(|d| d.as_secs_f64() * 1000.0);
            tracing::warn!(
                target: "app_server.performance",
                event = "thread_archive_prepare_phases",
                rpc_method = "thread/archive",
                %thread_id,
                live,
                total_ms = ms(Some(total)),
                inspect_live_ms = ms(inspect_live),
                shutdown_live_thread_ms = ms(shutdown),
                shutdown_timed_out,
                remove_live_thread_ms = ms(remove_live_thread),
                finalize_thread_teardown_ms = ms(finalize_teardown),
                "thread archive prepare phase timing"
            );
        }
    }
}

/// Runtimes needed to archive a closed agent's subtree.
#[derive(Clone)]
pub(crate) struct CloseAgentArchiveDeps {
    pub(crate) archive: ThreadArchiveDeps,
    pub(crate) thread_store: Arc<dyn ThreadStore>,
    pub(crate) thread_agent_directory_runtime: Arc<dyn ThreadAgentDirectoryRuntime>,
    pub(crate) thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
    /// Persisted spawn-edge authority. Used to confirm a close actually
    /// transitioned the receiver's edge to `Closed` before archiving.
    pub(crate) state_db: Option<rollout::StateDbHandle>,
}

impl CloseAgentArchiveDeps {
    /// Decide whether a `CollabCloseEnd` event should trigger archiving.
    ///
    /// `CollabCloseEnd.status` is sampled *before* `close_agent` runs, so it is
    /// the pre-close agent status (e.g. `Running` for a working agent, or
    /// `NotFound` for a cold-but-open agent) and must not be used as a success
    /// flag: an errored or cold-but-open agent can still be closed successfully.
    ///
    /// The authoritative success fact is the durable spawn-edge transition.
    /// `close_agent` only moves the receiver's edge from `Open` to `Closed` when
    /// the close actually succeeds; on failure it either leaves the edge `Open`
    /// or never had an open edge to begin with. So we archive only when the
    /// persisted edge is `Closed`. As a secondary guard we also require the
    /// receiver to be non-live (a successful close shuts it down), which avoids
    /// tearing down a running agent if the edge state were ever stale.
    ///
    /// When no state DB is configured there is no durable edge to consult; we
    /// fall back to the liveness fact alone, which is the best signal available.
    pub(crate) async fn should_archive(&self, receiver_thread_id: ThreadId) -> bool {
        if self
            .archive
            .live_thread_inspection
            .is_live_thread_loaded(receiver_thread_id)
            .await
        {
            // A still-live receiver means the close did not shut it down; do not
            // archive a running agent.
            return false;
        }
        let Some(state_db) = self.state_db.as_ref() else {
            return true;
        };
        match self.receiver_edge_closed(state_db.as_ref(), receiver_thread_id).await {
            Some(closed) => closed,
            None => false,
        }
    }

    /// Returns `Some(true)` when the receiver's persisted spawn edge is
    /// `Closed`, `Some(false)` when it is still `Open`, and `None` when the
    /// edge cannot be resolved (no parent or a state error) — in which case we
    /// cannot prove a successful close and must not archive.
    async fn receiver_edge_closed(
        &self,
        state_db: &dyn StateDbRuntime,
        receiver_thread_id: ThreadId,
    ) -> Option<bool> {
        let parent = match state_db.find_thread_spawn_parent(receiver_thread_id).await {
            Ok(Some(parent)) => parent,
            Ok(None) => return None,
            Err(err) => {
                debug!(
                    "cannot resolve spawn parent for closed agent {receiver_thread_id}: {err}"
                );
                return None;
            }
        };
        match state_db
            .list_thread_spawn_children_with_status(
                parent,
                DirectionalThreadSpawnEdgeStatus::Closed,
            )
            .await
        {
            Ok(closed_children) => Some(closed_children.contains(&receiver_thread_id)),
            Err(err) => {
                debug!(
                    "cannot read spawn-edge status for closed agent {receiver_thread_id}: {err}"
                );
                None
            }
        }
    }

    /// Archive `receiver_thread_id` and its persisted agent subtree, emitting
    /// one `thread/archived` notification per thread actually archived.
    ///
    /// Idempotent and concurrency-safe: the whole subtree is locked with the
    /// shared lifecycle locks and every thread is read before archiving, so a
    /// repeated or concurrent close archives each thread at most once. All
    /// failures are logged and skipped.
    pub(crate) async fn archive_closed_agent_subtree(
        &self,
        receiver_thread_id: ThreadId,
    ) -> Vec<ThreadId> {
        let subtree_thread_ids = match self
            .thread_agent_directory_runtime
            .list_agent_subtree_thread_ids(receiver_thread_id)
            .await
        {
            Ok(subtree_thread_ids) => subtree_thread_ids,
            Err(err) => {
                warn!(
                    "failed to resolve agent subtree for closed agent {receiver_thread_id}; archiving receiver only: {err}"
                );
                Vec::new()
            }
        };
        let thread_ids = merge_subtree_thread_ids(receiver_thread_id, subtree_thread_ids);

        // Serialize the subtree teardown against concurrent establish/archive of
        // a child thread. Locks are acquired in ascending thread-id order, so
        // overlapping subtrees cannot deadlock.
        let _thread_lifecycle_guards = self
            .thread_lifecycle_locks
            .acquire_all(thread_ids.iter().copied())
            .await;

        let mut archived_thread_ids = Vec::new();
        for thread_id in thread_ids {
            if !self.thread_needs_archive(thread_id).await {
                continue;
            }
            self.archive.prepare_thread_for_archive(thread_id).await;
            match self
                .thread_store
                .archive_thread(ArchiveThreadParams { thread_id })
                .await
            {
                Ok(()) => {
                    self.archive
                        .outgoing
                        .send_server_notification(ServerNotification::ThreadArchived(
                            ThreadArchivedNotification {
                                thread_id: thread_id.to_string(),
                            },
                        ))
                        .await;
                    archived_thread_ids.push(thread_id);
                }
                Err(err) => warn!("failed to archive closed agent thread {thread_id}: {err}"),
            }
        }
        archived_thread_ids
    }

    /// `true` only when the thread still exists and is not already archived.
    /// A missing or already-archived thread needs no work, which makes repeated
    /// and concurrent closes no-ops.
    async fn thread_needs_archive(&self, thread_id: ThreadId) -> bool {
        match self
            .thread_store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
        {
            Ok(thread) => thread.archived_at.is_none(),
            Err(err) => {
                debug!(
                    "skipping archive of closed agent thread {thread_id}: cannot read thread: {err}"
                );
                false
            }
        }
    }
}

/// Deduplicate the receiver with its persisted subtree, receiver first.
pub(crate) fn merge_subtree_thread_ids(
    receiver_thread_id: ThreadId,
    subtree_thread_ids: Vec<ThreadId>,
) -> Vec<ThreadId> {
    let mut thread_ids = vec![receiver_thread_id];
    let mut seen = HashSet::from([receiver_thread_id]);
    for thread_id in subtree_thread_ids {
        if seen.insert(thread_id) {
            thread_ids.push(thread_id);
        }
    }
    thread_ids
}

/// Fire-and-forget archive of a closed agent's subtree.
///
/// Runs the success check and the archive on a detached task so the caller (the
/// per-thread listener) never waits on it. The success check happens inside the
/// task too: it needs an async live-set read, and deferring it keeps the event
/// loop responsive.
pub(crate) fn spawn_close_agent_archive(
    deps: CloseAgentArchiveDeps,
    receiver_thread_id: ThreadId,
) {
    // Best-effort and detached: the close result and its notification are
    // already published. The task only logs on failure and is safe to abandon
    // during shutdown.
    tokio::spawn(async move {
        if !deps.should_archive(receiver_thread_id).await {
            return;
        }
        deps.archive_closed_agent_subtree(receiver_thread_id).await;
    });
}

#[cfg(test)]
mod tests;
