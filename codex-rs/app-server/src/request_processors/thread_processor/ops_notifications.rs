use super::*;
use app_server_protocol::ThreadStatusChangedNotification;

impl ThreadRequestProcessor {
    pub(crate) async fn drain_background_tasks(&self) {
        self.background_tasks.close();
        if tokio::time::timeout(Duration::from_secs(10), self.background_tasks.wait())
            .await
            .is_err()
        {
            warn!("timed out waiting for background tasks to shut down; proceeding");
        }
    }

    pub(crate) async fn clear_all_thread_listeners(&self) {
        self.thread_state_manager.clear_all_listeners().await;
    }

    pub(crate) async fn shutdown_threads(&self) {
        self.persist_runtime_teardown_thread_statuses().await;
        let report = self
            .thread_lifecycle_runtime
            .shutdown_all_threads_bounded(Duration::from_secs(10))
            .await;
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
