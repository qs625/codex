use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::ConnectionRequestId;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadGoal;
use thread_history::ThreadHistoryBuilder;
use app_server_protocol::Turn;
use app_server_protocol::TurnError;
use codex_file_watcher::WatchRegistration;
use codex_utils_absolute_path::AbsolutePathBuf;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use rollout::state_db::StateDbHandle;
use std::collections::HashMap;
use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use thread_service_api::ThreadConfigSnapshot;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tracing::error;

type PendingInterruptQueue = Vec<ConnectionRequestId>;

pub(crate) struct PendingThreadResumeRequest {
    pub(crate) request_id: ConnectionRequestId,
    pub(crate) session_id: SessionId,
    pub(crate) history_items: Vec<RolloutItem>,
    pub(crate) config_snapshot: ThreadConfigSnapshot,
    pub(crate) instruction_sources: Vec<AbsolutePathBuf>,
    pub(crate) thread_summary: app_server_protocol::Thread,
    pub(crate) emit_thread_goal_update: bool,
    pub(crate) thread_goal_state_db: Option<StateDbHandle>,
    pub(crate) include_turns: bool,
    pub(crate) redact_resume_payloads: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::TurnStatus;
    use app_server_protocol::ThreadItem;
    use pretty_assertions::assert_eq;
    use protocol::config_types::ModeKind;
    use protocol::parse_command::ParsedCommand;
    use protocol::protocol::ExecCommandBeginEvent;
    use protocol::protocol::ExecCommandSource;
    use protocol::protocol::TurnCompleteEvent;
    use protocol::protocol::TurnStartedEvent;

    #[test]
    fn active_in_progress_turn_snapshot_ignores_finished_fallback() {
        let mut state = ThreadState::default();

        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: ModeKind::default(),
            }),
        );
        let active = state
            .active_in_progress_turn_snapshot()
            .expect("turn should be active");
        assert_eq!(active.id, "turn-1");
        assert_eq!(active.status, TurnStatus::InProgress);

        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: None,
                completed_at: Some(2),
                duration_ms: Some(1_000),
                time_to_first_token_ms: None,
            }),
        );

        assert_eq!(state.active_in_progress_turn_snapshot(), None);
    }

    #[test]
    fn thread_name_projection_only_reports_authoritative_changes() {
        let mut state = ThreadState::default();

        assert!(!state.reconcile_thread_name_projection(None));
        assert!(state.reconcile_thread_name_projection(Some("First title".to_string())));
        assert!(!state.reconcile_thread_name_projection(Some("First title".to_string())));

        let mut state = ThreadState::default();
        state.initialize_thread_name_projection(None);

        assert!(!state.reconcile_thread_name_projection(None));
        assert!(state.reconcile_thread_name_projection(Some("First title".to_string())));
        assert!(!state.reconcile_thread_name_projection(Some("First title".to_string())));
        assert!(state.reconcile_thread_name_projection(Some("Explicit rename".to_string())));
    }

    #[tokio::test]
    async fn native_projection_serialization_prevents_stale_read_after_rename() {
        let thread_state = Arc::new(Mutex::new(ThreadState::default()));
        thread_state
            .lock()
            .await
            .initialize_thread_name_projection(Some("Old name".to_string()));
        let notifications = Arc::new(Mutex::new(Vec::new()));
        let read_started = Arc::new(tokio::sync::Notify::new());
        let release_read = Arc::new(tokio::sync::Notify::new());

        let reconcile = {
            let thread_state = Arc::clone(&thread_state);
            let notifications = Arc::clone(&notifications);
            let read_started = Arc::clone(&read_started);
            let release_read = Arc::clone(&release_read);
            tokio::spawn(async move {
                let _: Result<bool, std::convert::Infallible> =
                    reconcile_thread_name_projection_serialized(
                        &thread_state,
                        || async move {
                            read_started.notify_one();
                            release_read.notified().await;
                            Ok(Some("Old name".to_string()))
                        },
                        |name| async move {
                            notifications.lock().await.push(name);
                        },
                    )
                    .await;
            })
        };
        read_started.notified().await;
        let rename = {
            let thread_state = Arc::clone(&thread_state);
            let notifications = Arc::clone(&notifications);
            tokio::spawn(async move {
                let _: Result<bool, std::convert::Infallible> =
                    reconcile_thread_name_projection_serialized(
                        &thread_state,
                        || async { Ok(Some("Explicit rename".to_string())) },
                        |name| async move {
                            notifications.lock().await.push(name);
                        },
                    )
                    .await;
            })
        };
        release_read.notify_one();
        reconcile.await.expect("reconciliation task");
        rename.await.expect("rename task");

        assert_eq!(
            *notifications.lock().await,
            vec![Some("Explicit rename".to_string())]
        );
        assert_eq!(
            thread_state.lock().await.projected_thread_name,
            Some(Some("Explicit rename".to_string()))
        );
    }

    #[tokio::test]
    async fn external_projection_serialization_keeps_delayed_old_name_before_rename() {
        let thread_state = Arc::new(Mutex::new(ThreadState::default()));
        thread_state
            .lock()
            .await
            .initialize_thread_name_projection(None);
        let notifications = Arc::new(Mutex::new(Vec::new()));
        let old_notification_started = Arc::new(tokio::sync::Notify::new());
        let release_old_notification = Arc::new(tokio::sync::Notify::new());

        let reconcile = {
            let thread_state = Arc::clone(&thread_state);
            let notifications = Arc::clone(&notifications);
            let old_notification_started = Arc::clone(&old_notification_started);
            let release_old_notification = Arc::clone(&release_old_notification);
            tokio::spawn(async move {
                let _: Result<bool, std::convert::Infallible> =
                    reconcile_thread_name_projection_serialized(
                        &thread_state,
                        || async { Ok(Some("Old name".to_string())) },
                        |name| async move {
                            old_notification_started.notify_one();
                            release_old_notification.notified().await;
                            notifications.lock().await.push(name);
                        },
                    )
                    .await;
            })
        };
        old_notification_started.notified().await;
        let rename = {
            let thread_state = Arc::clone(&thread_state);
            let notifications = Arc::clone(&notifications);
            tokio::spawn(async move {
                let _: Result<bool, std::convert::Infallible> =
                    reconcile_thread_name_projection_serialized(
                        &thread_state,
                        || async { Ok(Some("Explicit rename".to_string())) },
                        |name| async move {
                            notifications.lock().await.push(name);
                        },
                    )
                    .await;
            })
        };
        release_old_notification.notify_one();
        reconcile.await.expect("reconciliation task");
        rename.await.expect("rename task");

        assert_eq!(
            *notifications.lock().await,
            vec![
                Some("Old name".to_string()),
                Some("Explicit rename".to_string())
            ]
        );
        assert_eq!(
            thread_state.lock().await.projected_thread_name,
            Some(Some("Explicit rename".to_string()))
        );
    }

    #[tokio::test]
    async fn listener_baseline_cannot_consume_an_unnotified_rename() {
        let thread_state = Arc::new(Mutex::new(ThreadState::default()));
        let notifications = Arc::new(Mutex::new(Vec::new()));
        let backend_persisted = Arc::new(tokio::sync::Notify::new());
        let release_rename = Arc::new(tokio::sync::Notify::new());

        let rename = {
            let thread_state = Arc::clone(&thread_state);
            let notifications = Arc::clone(&notifications);
            let backend_persisted = Arc::clone(&backend_persisted);
            let release_rename = Arc::clone(&release_rename);
            tokio::spawn(async move {
                let mut state = thread_state.lock().await;
                backend_persisted.notify_one();
                release_rename.notified().await;
                if state.reconcile_thread_name_projection(Some("Explicit rename".to_string())) {
                    notifications
                        .lock()
                        .await
                        .push(Some("Explicit rename".to_string()));
                }
            })
        };
        backend_persisted.notified().await;
        let attach = {
            let thread_state = Arc::clone(&thread_state);
            tokio::spawn(async move {
                let backend_name = Some("Explicit rename".to_string());
                thread_state
                    .lock()
                    .await
                    .initialize_thread_name_projection(backend_name);
            })
        };
        release_rename.notify_one();
        rename.await.expect("rename task");
        attach.await.expect("listener attach task");

        {
            let mut state = thread_state.lock().await;
            if state.reconcile_thread_name_projection(Some("Explicit rename".to_string())) {
                notifications
                    .lock()
                    .await
                    .push(Some("Explicit rename".to_string()));
            }
        }

        assert_eq!(
            *notifications.lock().await,
            vec![Some("Explicit rename".to_string())]
        );
        assert_eq!(
            thread_state.lock().await.projected_thread_name,
            Some(Some("Explicit rename".to_string()))
        );
    }

    #[test]
    fn terminal_turn_snapshot_retains_live_command_for_wait_command_projection() {
        let mut state = ThreadState::default();

        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: ModeKind::default(),
            }),
        );
        state.track_current_turn_event(
            "turn-1",
            &EventMsg::ExecCommandBegin(ExecCommandBeginEvent {
                call_id: "exec-1".to_string(),
                started_at_ms: 1_000,
                process_id: Some("pid-1".to_string()),
                turn_id: "turn-1".to_string(),
                command: vec!["pnpm".to_string(), "test".to_string()],
                cwd: AbsolutePathBuf::try_from(std::path::PathBuf::from("/tmp"))
                    .expect("absolute cwd"),
                parsed_cmd: vec![ParsedCommand::Unknown {
                    cmd: "pnpm test".to_string(),
                }],
                source: ExecCommandSource::Agent,
                interaction_input: None,
                initial_wait_ms: Some(1_000),
                notify_on: None,
            }),
        );
        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: None,
                completed_at: Some(2),
                duration_ms: Some(1_000),
                time_to_first_token_ms: None,
            }),
        );

        assert_eq!(state.active_in_progress_turn_snapshot(), None);
        let terminal_snapshot = state
            .last_terminal_turn_snapshot()
            .expect("terminal snapshot should be retained");
        assert_eq!(terminal_snapshot.id, "turn-1");
        assert_eq!(terminal_snapshot.status, TurnStatus::Completed);
        assert!(matches!(
            terminal_snapshot.items.as_slice(),
            [ThreadItem::CommandExecution { id, .. }] if id == "exec-1"
        ));

        state.track_current_turn_event(
            "turn-2",
            &EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-2".to_string(),
                started_at: Some(3),
                model_context_window: None,
                collaboration_mode_kind: ModeKind::default(),
            }),
        );
        assert_eq!(state.last_terminal_turn_snapshot(), None);
    }
}

// ThreadListenerCommand is used to perform operations in the context of the thread listener, for serialization purposes.
pub(crate) enum ThreadListenerCommand {
    // SendThreadResumeResponse is used to resume an already running thread by sending the thread's history to the client and atomically subscribing for new updates.
    SendThreadResumeResponse(Box<PendingThreadResumeRequest>),
    // EmitThreadGoalUpdated is used to order app-server goal updates with running-thread resume responses.
    EmitThreadGoalUpdated {
        goal: ThreadGoal,
    },
    // EmitThreadGoalCleared is used to order app-server goal clears with running-thread resume responses.
    EmitThreadGoalCleared,
    // EmitThreadGoalSnapshot is used to read and emit the latest goal state in the listener order.
    EmitThreadGoalSnapshot {
        state_db: StateDbHandle,
    },
    // ResolveServerRequest is used to notify the client that the request has been resolved.
    // It is executed in the thread listener's context to ensure that the resolved notification is ordered with regard to the request itself.
    ResolveServerRequest {
        request_id: RequestId,
        completion_tx: oneshot::Sender<()>,
    },
}

/// Per-conversation accumulation of the latest states e.g. error message while a turn runs.
#[derive(Default, Clone)]
pub(crate) struct TurnSummary {
    pub(crate) started_at: Option<i64>,
    pub(crate) command_execution_started: HashSet<String>,
    pub(crate) provisional_command_execution_started: HashSet<String>,
    pub(crate) last_error: Option<TurnError>,
}

#[derive(Default)]
pub(crate) struct ThreadState {
    pub(crate) pending_interrupts: PendingInterruptQueue,
    pub(crate) pending_rollbacks: Option<ConnectionRequestId>,
    pub(crate) turn_summary: TurnSummary,
    pub(crate) last_terminal_turn_id: Option<String>,
    pub(crate) cancel_tx: Option<oneshot::Sender<()>>,
    pub(crate) listener_generation: u64,
    listener_command_tx: Option<mpsc::UnboundedSender<ThreadListenerCommand>>,
    current_turn_history: ThreadHistoryBuilder,
    last_terminal_turn_snapshot: Option<Turn>,
    listener_session_id: Option<SessionId>,
    projected_thread_name: Option<Option<String>>,
    watch_registration: WatchRegistration,
}

impl ThreadState {
    pub(crate) fn initialize_thread_name_projection(&mut self, name: Option<String>) {
        if self.projected_thread_name.is_none() {
            self.projected_thread_name = Some(name);
        }
    }

    pub(crate) fn reconcile_thread_name_projection(&mut self, name: Option<String>) -> bool {
        if self.projected_thread_name.is_none() {
            let should_notify = name.is_some();
            self.projected_thread_name = Some(name);
            return should_notify;
        }
        if self.projected_thread_name.as_ref() == Some(&name) {
            return false;
        }
        self.projected_thread_name = Some(name);
        true
    }

    pub(crate) fn listener_matches(&self, session_id: SessionId) -> bool {
        self.listener_session_id == Some(session_id)
    }

    pub(crate) fn set_listener(
        &mut self,
        cancel_tx: oneshot::Sender<()>,
        session_id: SessionId,
        watch_registration: WatchRegistration,
    ) -> (mpsc::UnboundedReceiver<ThreadListenerCommand>, u64) {
        if let Some(previous) = self.cancel_tx.replace(cancel_tx) {
            let _ = previous.send(());
        }
        self.listener_generation = self.listener_generation.wrapping_add(1);
        let (listener_command_tx, listener_command_rx) = mpsc::unbounded_channel();
        self.listener_command_tx = Some(listener_command_tx);
        self.listener_session_id = Some(session_id);
        self.watch_registration = watch_registration;
        (listener_command_rx, self.listener_generation)
    }

    pub(crate) fn clear_listener(&mut self) {
        if let Some(cancel_tx) = self.cancel_tx.take() {
            let _ = cancel_tx.send(());
        }
        self.listener_command_tx = None;
        self.current_turn_history.reset();
        self.last_terminal_turn_snapshot = None;
        self.listener_session_id = None;
        self.projected_thread_name = None;
        self.watch_registration = WatchRegistration::default();
    }

    pub(crate) fn listener_command_tx(
        &self,
    ) -> Option<mpsc::UnboundedSender<ThreadListenerCommand>> {
        self.listener_command_tx.clone()
    }

    pub(crate) fn active_turn_snapshot(&self) -> Option<Turn> {
        self.current_turn_history.active_turn_snapshot()
    }

    pub(crate) fn last_terminal_turn_snapshot(&self) -> Option<Turn> {
        self.last_terminal_turn_snapshot.clone()
    }

    pub(crate) fn active_in_progress_turn_snapshot(&self) -> Option<Turn> {
        self.current_turn_history
            .has_active_turn()
            .then(|| self.current_turn_history.active_turn_snapshot())
            .flatten()
    }

    pub(crate) fn track_current_turn_event(&mut self, event_turn_id: &str, event: &EventMsg) {
        if let EventMsg::TurnStarted(payload) = event {
            self.turn_summary.started_at = payload.started_at;
            self.last_terminal_turn_snapshot = None;
        }
        self.current_turn_history.handle_event(event);
        if matches!(event, EventMsg::TurnAborted(_) | EventMsg::TurnComplete(_))
            && !self.current_turn_history.has_active_turn()
        {
            self.last_terminal_turn_id = Some(event_turn_id.to_string());
            self.last_terminal_turn_snapshot = self.current_turn_history.active_turn_snapshot();
            self.current_turn_history.reset();
        }
    }
}

pub(crate) async fn reconcile_thread_name_projection_serialized<
    E,
    ReadName,
    ReadNameFuture,
    Notify,
    NotifyFuture,
>(
    thread_state: &Arc<Mutex<ThreadState>>,
    read_name: ReadName,
    notify: Notify,
) -> Result<bool, E>
where
    ReadName: FnOnce() -> ReadNameFuture,
    ReadNameFuture: Future<Output = Result<Option<String>, E>>,
    Notify: FnOnce(Option<String>) -> NotifyFuture,
    NotifyFuture: Future<Output = ()>,
{
    let mut thread_state = thread_state.lock().await;
    let name = read_name().await?;
    if !thread_state.reconcile_thread_name_projection(name.clone()) {
        return Ok(false);
    }
    notify(name).await;
    Ok(true)
}

pub(crate) async fn resolve_server_request_on_thread_listener(
    thread_state: &Arc<Mutex<ThreadState>>,
    request_id: RequestId,
) {
    let (completion_tx, completion_rx) = oneshot::channel();
    let listener_command_tx = {
        let state = thread_state.lock().await;
        state.listener_command_tx()
    };
    let Some(listener_command_tx) = listener_command_tx else {
        error!("failed to remove pending client request: thread listener is not running");
        return;
    };

    if listener_command_tx
        .send(ThreadListenerCommand::ResolveServerRequest {
            request_id,
            completion_tx,
        })
        .is_err()
    {
        error!(
            "failed to remove pending client request: thread listener command channel is closed"
        );
        return;
    }

    if let Err(err) = completion_rx.await {
        error!("failed to remove pending client request: {err}");
    }
}

struct ThreadEntry {
    state: Arc<Mutex<ThreadState>>,
    connection_ids: HashSet<ConnectionId>,
    has_connections_watcher: watch::Sender<bool>,
}

impl Default for ThreadEntry {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(ThreadState::default())),
            connection_ids: HashSet::new(),
            has_connections_watcher: watch::channel(false).0,
        }
    }
}

impl ThreadEntry {
    fn update_has_connections(&self) {
        let _ = self.has_connections_watcher.send_if_modified(|current| {
            let prev = *current;
            *current = !self.connection_ids.is_empty();
            prev != *current
        });
    }
}

#[derive(Default)]
struct ThreadStateManagerInner {
    live_connections: HashMap<ConnectionId, ConnectionCapabilities>,
    threads: HashMap<ThreadId, ThreadEntry>,
    thread_ids_by_connection: HashMap<ConnectionId, HashSet<ThreadId>>,
    system_self_thread: Option<(ConnectionId, ThreadId)>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ConnectionCapabilities {
    pub(crate) host_lifecycle: bool,
    pub(crate) host_lifecycle_eligible: bool,
    pub(crate) request_attestation: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HostLifecycleRegistrationError {
    AlreadyRegistered(ConnectionId),
    Ineligible,
    UnknownConnection,
}

#[derive(Clone, Default)]
pub(crate) struct ThreadStateManager {
    state: Arc<Mutex<ThreadStateManagerInner>>,
}

impl ThreadStateManager {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) async fn connection_initialized(
        &self,
        connection_id: ConnectionId,
        capabilities: ConnectionCapabilities,
    ) {
        self.state
            .lock()
            .await
            .live_connections
            .insert(connection_id, capabilities);
    }

    pub(crate) async fn first_attestation_capable_connection_for_thread(
        &self,
        thread_id: ThreadId,
    ) -> Option<ConnectionId> {
        let state = self.state.lock().await;
        let subscribed_connection = state.threads.get(&thread_id).and_then(|thread_entry| {
            thread_entry
                .connection_ids
                .iter()
                .filter_map(|connection_id| {
                    state
                        .live_connections
                        .get(connection_id)?
                        .request_attestation
                        .then_some(*connection_id)
                })
                .min_by_key(|connection_id| connection_id.0)
        });
        if subscribed_connection.is_some() {
            return subscribed_connection;
        }

        state
            .live_connections
            .iter()
            .filter_map(|(connection_id, capabilities)| {
                capabilities.request_attestation.then_some(*connection_id)
            })
            .min_by_key(|connection_id| connection_id.0)
    }

    pub(crate) async fn register_host_lifecycle_connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<(), HostLifecycleRegistrationError> {
        let mut state = self.state.lock().await;
        let Some(capabilities) = state.live_connections.get(&connection_id) else {
            return Err(HostLifecycleRegistrationError::UnknownConnection);
        };
        if !capabilities.host_lifecycle_eligible {
            return Err(HostLifecycleRegistrationError::Ineligible);
        }
        if capabilities.host_lifecycle {
            return Ok(());
        }
        if let Some(existing_connection_id) = state.live_connections.iter().find_map(
            |(candidate_connection_id, capabilities)| {
                capabilities
                    .host_lifecycle
                    .then_some(*candidate_connection_id)
            },
        ) {
            return Err(HostLifecycleRegistrationError::AlreadyRegistered(
                existing_connection_id,
            ));
        }
        if let Some(capabilities) = state.live_connections.get_mut(&connection_id) {
            capabilities.host_lifecycle = true;
        }
        Ok(())
    }

    pub(crate) async fn host_lifecycle_connection(&self) -> Option<ConnectionId> {
        let state = self.state.lock().await;
        state
            .live_connections
            .iter()
            .filter_map(|(connection_id, capabilities)| {
                capabilities.host_lifecycle.then_some(*connection_id)
            })
            .min_by_key(|connection_id| connection_id.0)
    }

    pub(crate) async fn bind_system_self_thread(
        &self,
        connection_id: ConnectionId,
        thread_id: ThreadId,
    ) -> bool {
        let mut state = self.state.lock().await;
        if !state
            .live_connections
            .get(&connection_id)
            .is_some_and(|capabilities| capabilities.host_lifecycle)
        {
            return false;
        }
        match state.system_self_thread {
            Some(existing) => existing == (connection_id, thread_id),
            None => {
                state.system_self_thread = Some((connection_id, thread_id));
                true
            }
        }
    }

    pub(crate) async fn subscribed_connection_ids(&self, thread_id: ThreadId) -> Vec<ConnectionId> {
        let state = self.state.lock().await;
        state
            .threads
            .get(&thread_id)
            .map(|thread_entry| thread_entry.connection_ids.iter().copied().collect())
            .unwrap_or_default()
    }

    pub(crate) async fn thread_state(&self, thread_id: ThreadId) -> Arc<Mutex<ThreadState>> {
        let mut state = self.state.lock().await;
        state.threads.entry(thread_id).or_default().state.clone()
    }

    pub(crate) async fn existing_thread_state(
        &self,
        thread_id: ThreadId,
    ) -> Option<Arc<Mutex<ThreadState>>> {
        self.state
            .lock()
            .await
            .threads
            .get(&thread_id)
            .map(|entry| Arc::clone(&entry.state))
    }

    pub(crate) async fn remove_thread_state(&self, thread_id: ThreadId) {
        let thread_state = {
            let mut state = self.state.lock().await;
            let thread_state = state
                .threads
                .remove(&thread_id)
                .map(|thread_entry| thread_entry.state);
            state.thread_ids_by_connection.retain(|_, thread_ids| {
                thread_ids.remove(&thread_id);
                !thread_ids.is_empty()
            });
            thread_state
        };

        if let Some(thread_state) = thread_state {
            let mut thread_state = thread_state.lock().await;
            tracing::debug!(
                thread_id = %thread_id,
                listener_generation = thread_state.listener_generation,
                had_listener = thread_state.cancel_tx.is_some(),
                had_active_turn = thread_state.active_turn_snapshot().is_some(),
                "clearing thread listener during thread-state teardown"
            );
            thread_state.clear_listener();
        }
    }

    pub(crate) async fn clear_all_listeners(&self) {
        let thread_states = {
            let state = self.state.lock().await;
            state
                .threads
                .iter()
                .map(|(thread_id, thread_entry)| (*thread_id, thread_entry.state.clone()))
                .collect::<Vec<_>>()
        };

        for (thread_id, thread_state) in thread_states {
            let mut thread_state = thread_state.lock().await;
            tracing::debug!(
                thread_id = %thread_id,
                listener_generation = thread_state.listener_generation,
                had_listener = thread_state.cancel_tx.is_some(),
                had_active_turn = thread_state.active_turn_snapshot().is_some(),
                "clearing thread listener during app-server shutdown"
            );
            thread_state.clear_listener();
        }
    }

    pub(crate) async fn unsubscribe_connection_from_thread(
        &self,
        thread_id: ThreadId,
        connection_id: ConnectionId,
    ) -> bool {
        {
            let mut state = self.state.lock().await;
            if !state.threads.contains_key(&thread_id) {
                return false;
            }

            if !state
                .thread_ids_by_connection
                .get(&connection_id)
                .is_some_and(|thread_ids| thread_ids.contains(&thread_id))
            {
                return false;
            }

            if let Some(thread_ids) = state.thread_ids_by_connection.get_mut(&connection_id) {
                thread_ids.remove(&thread_id);
                if thread_ids.is_empty() {
                    state.thread_ids_by_connection.remove(&connection_id);
                }
            }
            if let Some(thread_entry) = state.threads.get_mut(&thread_id) {
                thread_entry.connection_ids.remove(&connection_id);
                thread_entry.update_has_connections();
            }
        };

        true
    }

    #[cfg(test)]
    pub(crate) async fn has_subscribers(&self, thread_id: ThreadId) -> bool {
        self.state
            .lock()
            .await
            .threads
            .get(&thread_id)
            .is_some_and(|thread_entry| !thread_entry.connection_ids.is_empty())
    }

    pub(crate) async fn try_ensure_connection_subscribed(
        &self,
        thread_id: ThreadId,
        connection_id: ConnectionId,
    ) -> Option<Arc<Mutex<ThreadState>>> {
        self.try_ensure_connection_subscribed_with_outcome(thread_id, connection_id)
            .await
            .map(|(thread_state, _inserted)| thread_state)
    }

    pub(crate) async fn try_ensure_connection_subscribed_with_outcome(
        &self,
        thread_id: ThreadId,
        connection_id: ConnectionId,
    ) -> Option<(Arc<Mutex<ThreadState>>, bool)> {
        {
            let mut state = self.state.lock().await;
            if !state.live_connections.contains_key(&connection_id) {
                return None;
            }
            state
                .thread_ids_by_connection
                .entry(connection_id)
                .or_default()
                .insert(thread_id);
            let thread_entry = state.threads.entry(thread_id).or_default();
            let inserted = thread_entry.connection_ids.insert(connection_id);
            thread_entry.update_has_connections();
            Some((thread_entry.state.clone(), inserted))
        }
    }

    pub(crate) async fn try_add_connection_to_thread(
        &self,
        thread_id: ThreadId,
        connection_id: ConnectionId,
    ) -> bool {
        let mut state = self.state.lock().await;
        if !state.live_connections.contains_key(&connection_id) {
            return false;
        }
        state
            .thread_ids_by_connection
            .entry(connection_id)
            .or_default()
            .insert(thread_id);
        let thread_entry = state.threads.entry(thread_id).or_default();
        thread_entry.connection_ids.insert(connection_id);
        thread_entry.update_has_connections();
        true
    }

    pub(crate) async fn remove_connection(&self, connection_id: ConnectionId) -> Vec<ThreadId> {
        {
            let mut state = self.state.lock().await;
            state.live_connections.remove(&connection_id);
            if state
                .system_self_thread
                .is_some_and(|(owner, _)| owner == connection_id)
            {
                state.system_self_thread = None;
            }
            let thread_ids = state
                .thread_ids_by_connection
                .remove(&connection_id)
                .unwrap_or_default();
            for thread_id in &thread_ids {
                if let Some(thread_entry) = state.threads.get_mut(thread_id) {
                    thread_entry.connection_ids.remove(&connection_id);
                    thread_entry.update_has_connections();
                }
            }
            thread_ids
                .into_iter()
                .filter(|thread_id| {
                    state
                        .threads
                        .get(thread_id)
                        .is_some_and(|thread_entry| thread_entry.connection_ids.is_empty())
                })
                .collect::<Vec<_>>()
        }
    }

    pub(crate) async fn subscribe_to_has_connections(
        &self,
        thread_id: ThreadId,
    ) -> Option<watch::Receiver<bool>> {
        let state = self.state.lock().await;
        state
            .threads
            .get(&thread_id)
            .map(|thread_entry| thread_entry.has_connections_watcher.subscribe())
    }
}

#[cfg(test)]
mod host_lifecycle_tests {
    use super::*;

    #[tokio::test]
    async fn host_lifecycle_registration_is_unique_and_idempotent() {
        let manager = ThreadStateManager::new();
        let first = ConnectionId(1);
        let second = ConnectionId(2);
        manager
            .connection_initialized(
                first,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(
                second,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;

        assert_eq!(manager.register_host_lifecycle_connection(first).await, Ok(()));
        assert_eq!(manager.register_host_lifecycle_connection(first).await, Ok(()));
        assert_eq!(
            manager.register_host_lifecycle_connection(second).await,
            Err(HostLifecycleRegistrationError::AlreadyRegistered(first))
        );
        assert_eq!(manager.host_lifecycle_connection().await, Some(first));
    }

    #[tokio::test]
    async fn host_lifecycle_registration_is_released_on_disconnect() {
        let manager = ThreadStateManager::new();
        let first = ConnectionId(1);
        let second = ConnectionId(2);
        manager
            .connection_initialized(
                first,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(
                second,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .register_host_lifecycle_connection(first)
            .await
            .expect("register first host");

        manager.remove_connection(first).await;

        assert_eq!(manager.host_lifecycle_connection().await, None);
        assert_eq!(manager.register_host_lifecycle_connection(second).await, Ok(()));
        assert_eq!(manager.host_lifecycle_connection().await, Some(second));
    }

    #[tokio::test]
    async fn host_lifecycle_registration_rejects_ineligible_connection() {
        let manager = ThreadStateManager::new();
        let connection_id = ConnectionId(1);
        manager
            .connection_initialized(connection_id, ConnectionCapabilities::default())
            .await;

        assert_eq!(
            manager
                .register_host_lifecycle_connection(connection_id)
                .await,
            Err(HostLifecycleRegistrationError::Ineligible)
        );
        assert_eq!(manager.host_lifecycle_connection().await, None);
    }
}
