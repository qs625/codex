use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::ConnectionRequestId;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadGoal;
use thread_history::ThreadHistoryBuilder;
use app_server_protocol::Turn;
use app_server_protocol::TurnError;
use crate::skills_watcher::ThreadSkillWatchRegistration;
use utils_absolute_path::AbsolutePathBuf;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use rollout::state_db::StateDbHandle;
use std::collections::HashMap;
use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use std::sync::Weak;
use thread_service_api::ThreadConfigSnapshot;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tracing::error;

/// Pending `turn/interrupt` replies waiting for the turn's terminal event.
/// `ConnectionRequestId` is unique per client request, so a `Vec` is enough for
/// ordering; the queue is capped so a client that spams `turn/interrupt` for a
/// thread with no listener cannot grow it without bound.
const MAX_PENDING_INTERRUPTS: usize = 64;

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
    use pretty_assertions::assert_eq;
    use protocol::config_types::ModeKind;
    use protocol::protocol::TurnAbortReason;
    use protocol::protocol::TurnAbortedEvent;
    use protocol::protocol::TurnCompleteEvent;
    use protocol::protocol::TurnStartedEvent;

    #[test]
    fn interrupted_builtin_items_are_returned_once_with_strict_turn_identity() {
        use protocol::protocol::{BuiltinToolCallDisplayEvent, BuiltinToolCallStatus, TurnAbortedEvent, TurnAbortReason};
        for (abort_id, terminal, expected) in [
            (Some("turn"), false, 1), (Some("turn"), true, 0),
            (Some("other"), false, 0), (None, false, 0),
        ] {
            let mut state = ThreadState::default();
            state.track_current_turn_event("turn", &EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn".into(), started_at: Some(1), model_context_window: None,
                collaboration_mode_kind: Default::default(),
            }));
            let display = BuiltinToolCallDisplayEvent {
                thread_id: ThreadId::new(), turn_id: "turn".into(), id: "call".into(),
                tool: "create_goal".into(), arguments: serde_json::Value::Null, output: None,
                status: BuiltinToolCallStatus::InProgress, lifecycle_at_ms: 1,
            };
            state.track_current_turn_event("turn", &EventMsg::BuiltinToolCallStarted(display.clone()));
            if terminal {
                state.track_current_turn_event("turn", &EventMsg::BuiltinToolCallCompleted(BuiltinToolCallDisplayEvent {
                    status: BuiltinToolCallStatus::Completed, ..display
                }));
            }
            let abort = EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: abort_id.map(str::to_string), reason: TurnAbortReason::Interrupted,
                completed_at: Some(2), duration_ms: Some(1),
            });
            let projected = state.track_current_turn_event_with_interrupted_items("turn", &abort);
            assert_eq!(projected.len(), expected);
            assert!(state.track_current_turn_event_with_interrupted_items("turn", &abort).is_empty());
        }
        let mut empty = ThreadState::default();
        let abort = EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some("missing".into()), reason: TurnAbortReason::Interrupted,
            completed_at: None, duration_ms: None,
        });
        assert!(empty.track_current_turn_event_with_interrupted_items("missing", &abort).is_empty());
    }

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
        assert!(!state.has_active_in_progress_turn());
    }

    #[test]
    fn has_active_in_progress_turn_matches_snapshot_some_in_every_state() {
        let mut state = ThreadState::default();
        assert_eq!(
            state.has_active_in_progress_turn(),
            state.active_in_progress_turn_snapshot().is_some()
        );
        assert!(!state.has_active_in_progress_turn());

        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: ModeKind::default(),
            }),
        );
        assert_eq!(
            state.has_active_in_progress_turn(),
            state.active_in_progress_turn_snapshot().is_some()
        );
        assert!(state.has_active_in_progress_turn());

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
        assert_eq!(
            state.has_active_in_progress_turn(),
            state.active_in_progress_turn_snapshot().is_some()
        );
        assert!(!state.has_active_in_progress_turn());

        // An aborted turn keeps its current-turn entry until it is finished.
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
            &EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: Some("turn-1".to_string()),
                reason: TurnAbortReason::Interrupted,
                completed_at: Some(2),
                duration_ms: Some(1),
            }),
        );
        assert_eq!(
            state.has_active_in_progress_turn(),
            state.active_in_progress_turn_snapshot().is_some()
        );
        assert!(state.has_active_in_progress_turn());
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

    #[test]
    fn pending_interrupts_are_deduplicated_and_bounded() {
        let mut state = ThreadState::default();
        let request_id = |id: i64| ConnectionRequestId {
            connection_id: ConnectionId(1),
            request_id: RequestId::Integer(id),
        };
        state.push_pending_interrupt(request_id(1));
        state.push_pending_interrupt(request_id(1));
        state.push_pending_interrupt(request_id(1));
        assert_eq!(state.pending_interrupts.len(), 1, "same request id is idempotent");

        for id in 2..=(MAX_PENDING_INTERRUPTS as i64 + 10) {
            state.push_pending_interrupt(request_id(id));
        }
        assert_eq!(state.pending_interrupts.len(), MAX_PENDING_INTERRUPTS);
        // Oldest entries are dropped first, newest kept.
        assert_eq!(
            state.pending_interrupts.last().unwrap().request_id,
            RequestId::Integer(MAX_PENDING_INTERRUPTS as i64 + 10)
        );
        assert_eq!(
            state.pending_interrupts.first().unwrap().request_id,
            RequestId::Integer(11)
        );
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
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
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
    listener_session_id: Option<SessionId>,
    projected_thread_name: Option<Option<String>>,
    watch_registration: Option<ThreadSkillWatchRegistration>,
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
        watch_registration: Option<ThreadSkillWatchRegistration>,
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
        self.listener_session_id = None;
        self.projected_thread_name = None;
        self.watch_registration = None;
    }

    pub(crate) fn listener_command_tx(
        &self,
    ) -> Option<mpsc::UnboundedSender<ThreadListenerCommand>> {
        self.listener_command_tx.clone()
    }

    pub(crate) fn active_turn_snapshot(&self) -> Option<Turn> {
        self.current_turn_history.active_turn_snapshot()
    }

    pub(crate) fn active_in_progress_turn_snapshot(&self) -> Option<Turn> {
        self.current_turn_history
            .has_active_turn()
            .then(|| self.current_turn_history.active_turn_snapshot())
            .flatten()
    }

    /// Equivalent to `active_in_progress_turn_snapshot().is_some()` without
    /// cloning the active turn payload.
    ///
    /// "In progress" here means `current_turn.is_some()`, not
    /// `TurnStatus::InProgress`: an aborted turn keeps its current-turn entry
    /// (status `Interrupted`) and still counts as present until it is finished.
    pub(crate) fn has_active_in_progress_turn(&self) -> bool {
        self.current_turn_history.has_active_turn()
    }

    /// Park `request_id` until the turn's terminal event replies to it. Repeats
    /// of the same request id are ignored (idempotent) and the queue is capped
    /// at [`MAX_PENDING_INTERRUPTS`]; when full the oldest entry is dropped
    /// (its client request has already been superseded by newer ones).
    pub(crate) fn push_pending_interrupt(&mut self, request_id: ConnectionRequestId) {
        if self
            .pending_interrupts
            .iter()
            .any(|pending| pending == &request_id)
        {
            return;
        }
        if self.pending_interrupts.len() >= MAX_PENDING_INTERRUPTS {
            self.pending_interrupts.remove(0);
        }
        self.pending_interrupts.push(request_id);
    }

    #[cfg(test)]
    pub(crate) fn track_current_turn_event(&mut self, event_turn_id: &str, event: &EventMsg) {
        let _ = self.track_current_turn_event_with_interrupted_items(event_turn_id, event);
    }

    pub(crate) fn track_current_turn_event_with_interrupted_items(
        &mut self, event_turn_id: &str, event: &EventMsg,
    ) -> Vec<(String, app_server_protocol::ThreadItem)> {
        let pending = match event {
            EventMsg::TurnAborted(abort) => self.active_turn_snapshot()
                .filter(|turn| abort.turn_id.as_deref() == Some(turn.id.as_str()))
                .map(|turn| turn.items.into_iter().filter_map(|item| match item {
                    app_server_protocol::ThreadItem::BuiltinToolCall {
                        id, status: app_server_protocol::DynamicToolCallStatus::InProgress, ..
                    } => Some(id),
                    _ => None,
                }).collect::<Vec<_>>()).unwrap_or_default(),
            _ => Vec::new(),
        };
        if let EventMsg::TurnStarted(payload) = event {
            self.turn_summary.started_at = payload.started_at;
        }
        self.current_turn_history.handle_event(event);
        let interrupted = if pending.is_empty() {
            Vec::new()
        } else {
            self.active_turn_snapshot().map(|turn| {
                let turn_id = turn.id;
                turn.items.into_iter()
                    .filter(|item| pending.iter().any(|id| id == item.id()))
                    .map(|item| (turn_id.clone(), item))
                    .collect::<Vec<_>>()
            }).unwrap_or_default()
        };
        if matches!(event, EventMsg::TurnAborted(_) | EventMsg::TurnComplete(_))
            && !self.current_turn_history.has_active_turn()
        {
            self.last_terminal_turn_id = Some(event_turn_id.to_string());
            self.current_turn_history.reset();
        }
        interrupted
    }
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "the thread-state lock is held across read_name().await and notify().await so name reconciliation and its notification are atomic per thread"
)]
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
    startup_resume_locks: Arc<Mutex<HashMap<ThreadId, Weak<Mutex<bool>>>>>,
}

impl ThreadStateManager {
    /// Per-thread resume mutex shared by every cold-start path
    /// (`thread/read`, `turn/start`, startup subscription restore).
    ///
    /// Stored as `Weak` so the map never keeps a resume lock alive: the entry
    /// is only a rendezvous point, and callers that drop their `Arc` release
    /// the memory without leaving a per-thread entry behind. A stale `Weak`
    /// upgrade failure simply allocates a fresh lock, so the map is a hint
    /// rather than authoritative state. The 1024-entry sweep reclaims the dead
    /// slots only once the map grows past the cap, keeping the steady-state
    /// cost off the hot path.
    pub(crate) async fn startup_resume_lock(&self, thread_id: ThreadId) -> Arc<Mutex<bool>> {
        let mut locks = self.startup_resume_locks.lock().await;
        if locks.len() >= 1024 {
            locks.retain(|_, lock| lock.strong_count() != 0);
        }
        if let Some(lock) = locks.get(&thread_id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(false));
        locks.insert(thread_id, Arc::downgrade(&lock));
        lock
    }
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

    /// Whether a listener task is currently attached to this thread.
    ///
    /// An unsubscribed thread keeps its listener until idle unload, so this is
    /// the "already has a listener" signal a `thread_created` lag resync uses to
    /// avoid re-attaching threads the client no longer subscribes to.
    pub(crate) async fn has_listener(&self, thread_id: ThreadId) -> bool {
        let thread_state = {
            let state = self.state.lock().await;
            state
                .threads
                .get(&thread_id)
                .map(|entry| Arc::clone(&entry.state))
        };
        let Some(thread_state) = thread_state else {
            return false;
        };
        thread_state.lock().await.cancel_tx.is_some()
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

        self.try_reclaim_thread_entry(thread_id).await;

        true
    }

    /// Drop a thread entry once nobody can observe it any more: no subscribed
    /// connections, no listener (which also owns the `has_connections` watcher),
    /// and no remaining watcher receivers. Entries are created lazily by
    /// subscriptions and listeners; read-only paths must not leave one behind.
    pub(crate) async fn try_reclaim_thread_entry(&self, thread_id: ThreadId) {
        let thread_state = {
            let state = self.state.lock().await;
            let Some(entry) = state.threads.get(&thread_id) else {
                return;
            };
            if !entry.connection_ids.is_empty()
                || entry.has_connections_watcher.receiver_count() != 0
            {
                return;
            }
            Arc::clone(&entry.state)
        };
        if thread_state.lock().await.cancel_tx.is_some() {
            return;
        }
        let mut state = self.state.lock().await;
        let should_remove = state.threads.get(&thread_id).is_some_and(|entry| {
            entry.connection_ids.is_empty()
                && entry.has_connections_watcher.receiver_count() == 0
                && Arc::ptr_eq(&entry.state, &thread_state)
        });
        if should_remove {
            state.threads.remove(&thread_id);
            state.thread_ids_by_connection.retain(|_, thread_ids| {
                thread_ids.remove(&thread_id);
                !thread_ids.is_empty()
            });
        }
    }

    #[cfg(test)]
    pub(crate) async fn thread_entry_count(&self) -> usize {
        self.state.lock().await.threads.len()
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
        let thread_ids = {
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
        };

        for thread_id in &thread_ids {
            self.try_reclaim_thread_entry(*thread_id).await;
        }

        thread_ids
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

    /// `thread/read` and `turn/start` must serialize a cold resume on the same
    /// thread, otherwise each concurrent request spawns its own Session and its
    /// own MCP children, and only the last one is ever shut down.
    #[tokio::test]
    async fn startup_resume_lock_is_shared_per_thread_and_serializes_holders() {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::new();
        let other_thread_id = ThreadId::new();

        // Repeated lookups for one thread hand out the same lock.
        let first = manager.startup_resume_lock(thread_id).await;
        let second = manager.startup_resume_lock(thread_id).await;
        assert!(Arc::ptr_eq(&first, &second));

        // Different threads never contend with each other.
        let other = manager.startup_resume_lock(other_thread_id).await;
        assert!(!Arc::ptr_eq(&first, &other));

        // Holding the lock blocks another acquire for the same thread.
        let held = first.lock().await;
        assert!(second.try_lock().is_err());
        assert!(other.try_lock().is_ok());
        drop(held);
        assert!(second.try_lock().is_ok());
    }
}
