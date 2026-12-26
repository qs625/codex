use super::*;
use app_server_protocol::ThreadStatusChangedNotification;

/// Overall budget for persisting runtime-teardown thread statuses.
///
/// A thread whose status-transition lock is wedged (or whose state write
/// never settles) must not keep runtime shutdown from finishing: the threads
/// still have to be shut down so active turns are durably aborted as
/// `Interrupted` before the payload exits.
const RUNTIME_TEARDOWN_STATUS_TOTAL_BUDGET: Duration = Duration::from_secs(3);
/// Per-thread slice of the runtime-teardown status budget.
const RUNTIME_TEARDOWN_STATUS_THREAD_TIMEOUT: Duration = Duration::from_secs(1);
/// Per-thread bound passed to `shutdown_all_threads_bounded` during runtime
/// teardown (threads are shut down concurrently).
const RUNTIME_TEARDOWN_PER_THREAD_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(6);
/// Upper bound for the whole thread-shutdown phase of runtime teardown,
/// including collecting the thread set.
const RUNTIME_TEARDOWN_THREADS_TIMEOUT: Duration = Duration::from_secs(8);
/// Upper bound for releasing thread listeners before teardown. A listener that
/// is parked on its thread-state lock must not stall runtime shutdown.
const RUNTIME_TEARDOWN_LISTENER_CLEAR_TIMEOUT: Duration = Duration::from_secs(1);
/// Upper bound for draining app-server background tasks during runtime
/// teardown. The tasks are thread-start bookkeeping; a stuck one must not hold
/// the shutdown open.
const RUNTIME_TEARDOWN_BACKGROUND_DRAIN_TIMEOUT: Duration = Duration::from_secs(3);

impl ThreadRequestProcessor {
    pub(crate) async fn drain_background_tasks(&self) {
        self.background_tasks.close();
        if tokio::time::timeout(
            RUNTIME_TEARDOWN_BACKGROUND_DRAIN_TIMEOUT,
            self.background_tasks.wait(),
        )
            .await
            .is_err()
        {
            warn!(
                "timed out waiting for background tasks to shut down after {}s; proceeding",
                RUNTIME_TEARDOWN_BACKGROUND_DRAIN_TIMEOUT.as_secs()
            );
        }
    }

    pub(crate) async fn clear_all_thread_listeners(&self) {
        if tokio::time::timeout(
            RUNTIME_TEARDOWN_LISTENER_CLEAR_TIMEOUT,
            self.thread_state_manager.clear_all_listeners(),
        )
        .await
        .is_err()
        {
            warn!(
                "timed out clearing thread listeners after {}s; proceeding with thread shutdown",
                RUNTIME_TEARDOWN_LISTENER_CLEAR_TIMEOUT.as_secs()
            );
        }
    }

    pub(crate) async fn shutdown_threads(&self) {
        if tokio::time::timeout(
            RUNTIME_TEARDOWN_STATUS_TOTAL_BUDGET,
            self.persist_runtime_teardown_thread_statuses(),
        )
        .await
        .is_err()
        {
            warn!(
                "timed out persisting runtime teardown thread statuses after {}s; proceeding with thread shutdown",
                RUNTIME_TEARDOWN_STATUS_TOTAL_BUDGET.as_secs()
            );
        }
        let report = match tokio::time::timeout(
            RUNTIME_TEARDOWN_THREADS_TIMEOUT,
            self.thread_lifecycle_runtime
                .shutdown_all_threads_bounded(RUNTIME_TEARDOWN_PER_THREAD_SHUTDOWN_TIMEOUT),
        )
        .await
        {
            Ok(report) => report,
            Err(_) => {
                warn!(
                    "timed out waiting for threads to shut down after {}s; proceeding",
                    RUNTIME_TEARDOWN_THREADS_TIMEOUT.as_secs()
                );
                return;
            }
        };
        for thread_id in report.submit_failed {
            warn!("failed to shut down thread {thread_id}");
        }
        for thread_id in report.timed_out {
            warn!("timed out waiting for thread {thread_id} to shut down");
        }
    }

    async fn persist_runtime_teardown_thread_statuses(&self) {
        for thread_id in self.live_thread_inspection.list_live_thread_ids().await {
            let thread_id_string = thread_id.to_string();
            let persisted = tokio::time::timeout(RUNTIME_TEARDOWN_STATUS_THREAD_TIMEOUT, async {
                let _transition_guard = self
                    .thread_watch_manager
                    .lock_status_transition(thread_id_string.clone())
                    .await;
                let watch_status = self
                    .thread_watch_manager
                    .loaded_status_for_thread(&thread_id_string)
                    .await;
                let live_agent_status = live_thread_agent_status_or_warn(
                    self.thread_lifecycle_runtime.as_ref(),
                    thread_id,
                    "runtime teardown status persist",
                )
                .await;
                let runtime_status = live_thread_runtime_status_or_warn(
                    self.thread_lifecycle_runtime.as_ref(),
                    thread_id,
                    "runtime teardown status persist",
                )
                .await;
                let lifecycle_status = runtime_teardown_thread_lifecycle_status(
                    live_agent_status.as_ref(),
                    watch_status,
                    runtime_status,
                );
                self.persist_thread_status(thread_id, &lifecycle_status)
                    .await;
            })
            .await;
            if persisted.is_err() {
                warn!(
                    "timed out persisting runtime teardown status for thread {thread_id} after {}s; skipping",
                    RUNTIME_TEARDOWN_STATUS_THREAD_TIMEOUT.as_secs()
                );
            }
        }
    }

    pub(crate) async fn emit_thread_started_notification_to_connections(
        &self,
        thread_id: ThreadId,
        connection_ids: &[ConnectionId],
    ) {
        if connection_ids.is_empty() {
            return;
        }
        let live_snapshot = match self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
        {
            Ok(snapshot) => snapshot,
            Err(ProtocolErr::ThreadNotFound(_)) => return,
            Err(err) => {
                tracing::warn!(
                    thread_id = %thread_id,
                    "live_thread_snapshot failed during thread/started notification: {err}"
                );
                return;
            }
        };
        let mut loaded_thread = build_thread_from_live_snapshot(thread_id, &live_snapshot);
        let watch_status = self
            .thread_watch_manager
            .loaded_status_for_thread(&loaded_thread.id)
            .await;
        let agent_status = live_thread_agent_status_or_warn(
            self.thread_lifecycle_runtime.as_ref(),
            thread_id,
            "thread/started notification",
        )
        .await;
        let has_in_progress_turn = matches!(agent_status, Some(AgentStatus::Running))
            || self
                .active_in_progress_turn_snapshot(thread_id)
                .await
                .is_some();
        loaded_thread.lifecycle_status = thread_status_changed_lifecycle_status(
            None,
            agent_status.as_ref(),
            watch_status,
            has_in_progress_turn,
        );
        let notif = thread_started_notification(loaded_thread);
        self.outgoing
            .send_server_notification_to_connections(
                connection_ids,
                ServerNotification::ThreadStarted(notif),
            )
            .await;
    }

    pub(crate) async fn emit_thread_status_changed_notification_to_connections(
        &self,
        thread_id: ThreadId,
        authoritative_status: Option<AgentStatus>,
        connection_ids: &[ConnectionId],
    ) {
        let thread_id_string = thread_id.to_string();
        let _transition_guard = self
            .thread_watch_manager
            .lock_status_transition(thread_id_string.clone())
            .await;
        let watch_status = self
            .thread_watch_manager
            .loaded_status_for_thread(&thread_id_string)
            .await;
        let live_agent_status = if authoritative_status
            .as_ref()
            .is_some_and(is_strong_terminal_status)
        {
            None
        } else {
            live_thread_agent_status_or_warn(
                self.thread_lifecycle_runtime.as_ref(),
                thread_id,
                "thread/status/changed",
            )
            .await
        };
        let has_in_progress_turn = self
            .active_in_progress_turn_snapshot(thread_id)
            .await
            .is_some()
            || matches!(live_agent_status, Some(AgentStatus::Running));
        let lifecycle_status = thread_status_changed_lifecycle_status(
            authoritative_status.as_ref(),
            live_agent_status.as_ref(),
            watch_status,
            has_in_progress_turn,
        );
        self.persist_thread_status(thread_id, &lifecycle_status)
            .await;
        if !crate::thread_status::broadcastable_thread_lifecycle_status(&lifecycle_status) {
            return;
        }
        if connection_ids.is_empty() {
            return;
        }
        self.outgoing
            .send_server_notification_to_connections(
                connection_ids,
                ServerNotification::ThreadStatusChanged(ThreadStatusChangedNotification {
                    thread_id: thread_id_string,
                    lifecycle_status,
                }),
            )
            .await;
    }
}
