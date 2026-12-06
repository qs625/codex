use super::*;
use crate::thread_state::reconcile_thread_name_projection_serialized;
use app_server_protocol::ThreadStatusChangedNotification;
use app_server_protocol::Turn;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::TurnItemsView;
use app_server_protocol::TurnStartedNotification;
use app_server_protocol::TurnStatus;
use app_server_protocol::item_event_to_server_notification;
use app_server_protocol::item_event_to_server_notification_at;
use app_server_protocol::thread_item_from_legacy_agent_message;
use app_server_protocol::thread_item_from_legacy_user_message;
use protocol::protocol::EventMsg;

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
            .shutdown_all_threads_for_runtime_teardown_bounded(Duration::from_secs(10))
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
            let live_agent_status = self
                .thread_lifecycle_runtime
                .live_thread_agent_status(thread_id)
                .await
                .ok();
            let runtime_status = self
                .thread_lifecycle_runtime
                .live_thread_runtime_status(thread_id)
                .await
                .ok();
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
        let Ok(live_snapshot) = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
        else {
            return;
        };
        let mut loaded_thread = build_thread_from_live_snapshot(thread_id, &live_snapshot);
        let watch_status = self
            .thread_watch_manager
            .loaded_status_for_thread(&loaded_thread.id)
            .await;
        let agent_status = self
            .thread_lifecycle_runtime
            .live_thread_agent_status(thread_id)
            .await
            .ok();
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

    pub(crate) async fn emit_thread_live_event_notification_to_connections(
        &self,
        thread_id: ThreadId,
        turn_id: String,
        event: EventMsg,
        connection_ids: &[ConnectionId],
    ) {
        // The per-thread listener is the ordered owner for turn lifecycle,
        // terminal facts, and TurnStarted/TurnCompleted publication. Publishing
        // either event here would let a client begin the next turn before the
        // listener has durably committed the previous terminal transition.
        if matches!(&event, EventMsg::TurnStarted(_) | EventMsg::TurnComplete(_)) {
            return;
        }
        if connection_ids.is_empty() {
            return;
        }
        if matches!(
            &event,
            EventMsg::UserMessage(_) | EventMsg::TurnStarted(_) | EventMsg::TurnComplete(_)
        ) {
            self.reconcile_thread_name_projection_to_connections(thread_id, connection_ids)
                .await;
        }
        let thread_id_string = thread_id.to_string();
        let notification = match event {
            EventMsg::TurnStarted(payload) => {
                ServerNotification::TurnStarted(TurnStartedNotification {
                    thread_id: thread_id_string,
                    turn: Turn {
                        id: payload.turn_id,
                        items: Vec::new(),
                        items_view: TurnItemsView::NotLoaded,
                        status: TurnStatus::InProgress,
                        error: None,
                        started_at: payload.started_at,
                        completed_at: None,
                        duration_ms: None,
                    },
                })
            }
            EventMsg::TurnComplete(payload) => {
                ServerNotification::TurnCompleted(TurnCompletedNotification {
                    thread_id: thread_id_string,
                    turn: Turn {
                        id: payload.turn_id,
                        items: Vec::new(),
                        items_view: TurnItemsView::NotLoaded,
                        status: TurnStatus::Completed,
                        error: None,
                        started_at: None,
                        completed_at: payload.completed_at,
                        duration_ms: payload.duration_ms,
                    },
                })
            }
            EventMsg::TurnAborted(payload) => {
                let event_turn_id = payload.turn_id.unwrap_or(turn_id);
                ServerNotification::TurnCompleted(TurnCompletedNotification {
                    thread_id: thread_id_string,
                    turn: Turn {
                        id: event_turn_id,
                        items: Vec::new(),
                        items_view: TurnItemsView::NotLoaded,
                        status: TurnStatus::Interrupted,
                        error: None,
                        started_at: None,
                        completed_at: payload.completed_at,
                        duration_ms: payload.duration_ms,
                    },
                })
            }
            EventMsg::UserMessage(payload) => {
                let Some(item) = thread_item_from_legacy_user_message(&payload, || {
                    uuid::Uuid::new_v4().to_string()
                }) else {
                    return;
                };
                ServerNotification::ItemCompleted(ItemCompletedNotification {
                    thread_id: thread_id_string,
                    turn_id,
                    item,
                    completed_at_ms: chrono::Utc::now().timestamp_millis(),
                })
            }
            EventMsg::AgentMessage(payload) => {
                let Some(item) = thread_item_from_legacy_agent_message(&payload, || {
                    uuid::Uuid::new_v4().to_string()
                }) else {
                    return;
                };
                ServerNotification::ItemCompleted(ItemCompletedNotification {
                    thread_id: thread_id_string,
                    turn_id,
                    item,
                    completed_at_ms: chrono::Utc::now().timestamp_millis(),
                })
            }
            EventMsg::AgentReasoning(payload) => {
                ServerNotification::ItemCompleted(ItemCompletedNotification {
                    thread_id: thread_id_string,
                    turn_id,
                    item: ThreadItem::Reasoning {
                        id: uuid::Uuid::new_v4().to_string(),
                        summary: vec![payload.text],
                        content: Vec::new(),
                        created_at_ms: None,
                    },
                    completed_at_ms: chrono::Utc::now().timestamp_millis(),
                })
            }
            EventMsg::AgentReasoningRawContent(payload) => {
                ServerNotification::ItemCompleted(ItemCompletedNotification {
                    thread_id: thread_id_string,
                    turn_id,
                    item: ThreadItem::Reasoning {
                        id: uuid::Uuid::new_v4().to_string(),
                        summary: Vec::new(),
                        content: vec![payload.text],
                        created_at_ms: None,
                    },
                    completed_at_ms: chrono::Utc::now().timestamp_millis(),
                })
            }
            EventMsg::Error(_) => {
                return;
            }
            other => {
                let notification = if matches!(
                    other,
                    EventMsg::ImageGenerationBegin(_) | EventMsg::ImageGenerationEnd(_)
                ) {
                    item_event_to_server_notification_at(
                        other,
                        &thread_id_string,
                        &turn_id,
                        chrono::Utc::now().timestamp_millis(),
                    )
                } else {
                    item_event_to_server_notification(other, &thread_id_string, &turn_id)
                };
                let Some(notification) = notification else {
                    return;
                };
                notification
            }
        };
        self.outgoing
            .send_server_notification_to_connections(connection_ids, notification)
            .await;
    }

    async fn reconcile_thread_name_projection_to_connections(
        &self,
        thread_id: ThreadId,
        connection_ids: &[ConnectionId],
    ) {
        let thread_state = self.thread_state_manager.thread_state(thread_id).await;
        let result = reconcile_thread_name_projection_serialized(
            &thread_state,
            || async {
                self.live_thread_presentation
                    .live_thread_name(thread_id)
                    .await
            },
            |name| async move {
                self.outgoing
                    .send_server_notification_to_connections(
                        connection_ids,
                        ServerNotification::ThreadNameUpdated(ThreadNameUpdatedNotification {
                            thread_id: thread_id.to_string(),
                            thread_name: name,
                        }),
                    )
                    .await;
            },
        )
        .await;
        if let Err(err) = result {
            tracing::warn!(
                thread_id = %thread_id,
                "failed to reconcile thread name projection: {err}"
            );
        }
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
            self.thread_lifecycle_runtime
                .live_thread_agent_status(thread_id)
                .await
                .ok()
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
        let Some(lifecycle_status) =
            crate::thread_status::persistable_thread_lifecycle_status(&lifecycle_status).cloned()
        else {
            return;
        };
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
