pub(crate) mod compact;
mod lifecycle;
mod regular;

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use extension_api::ExtensionData;
use futures::future::BoxFuture;
use tokio::select;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;
use tracing::Instrument;
use tracing::Span;
use tracing::field;
use tracing::info_span;
use tracing::trace;
use tracing::warn;

use crate::PendingInputItem;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use crate::state::ActiveTurn;
use crate::state::RunningTask;
use crate::state::TaskKind;
use analytics_api::TurnTokenUsageFact;
use auth_types::SharedAuthRuntime;
use config_service::Config;
use hooks::PendingInputHookDisposition;
use hooks::inspect_pending_input;
use hooks::record_additional_contexts;
use hooks::record_pending_input;
use metrics_api::TURN_E2E_DURATION_METRIC;
use metrics_api::TURN_MEMORY_METRIC;
use metrics_api::TURN_NETWORK_PROXY_METRIC;
use metrics_api::TURN_TOKEN_USAGE_METRIC;
use metrics_api::TURN_TOOL_CALL_METRIC;
use model_service_api::SharedModelProviderAuthManager;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionSource;
use protocol::protocol::TokenUsage;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::WarningEvent;
use protocol::user_input::UserInput;
pub(crate) use rollout_api::InterruptedTurnHistoryMarker;
pub(crate) use rollout_api::interrupted_turn_history_marker;

use features::Feature;
pub(crate) use compact::CompactTask;
pub(crate) use regular::RegularTask;

const GRACEFULL_INTERRUPTION_TIMEOUT_MS: u64 = 100;

/// Upper bound on how long shutdown waits for a cancelled turn task to exit.
///
/// A turn can be parked in a wait that does not observe cancellation — an
/// `exec_command` yield deadline (clamped to 30s) or a transport retry backoff —
/// so an unbounded join here blocks the whole archive. The abort path already
/// uses the same 100ms grace before dropping the task, so shutdown keeps that
/// contract and then settles durability itself.
const SHUTDOWN_SETTLE_TIMEOUT_MS: u64 = 100;
/// Upper bound on how long shutdown waits for a cancelled turn task that is
/// parked on an external response (approval, permission, user input,
/// elicitation, dynamic tool).
///
/// Only that external party can settle such a wait, so shutdown gives it a
/// longer grace than an ordinary cancelled task. Waiting without any bound
/// wedges runtime teardown behind an unanswered approval/dynamic-tool request:
/// the runtime restart then never persists the active turn as `Interrupted`.
/// When the grace expires the task is aborted and the durable abort commit
/// below still records the turn as interrupted.
const SHUTDOWN_EXTERNAL_SETTLE_TIMEOUT_MS: u64 = 2_000;
/// Upper bound on waiting for the durable shutdown abort writer to finish.
///
/// Rollout append/flush and event delivery are I/O-backed. Once the turn is
/// already cancelled, a writer that never completes must surface a durable
/// checkpoint failure instead of holding runtime teardown open forever.
const SHUTDOWN_ABORT_COMMIT_TIMEOUT_MS: u64 = 2_000;

/// The task retains both real joins across cancellation of a shutdown waiter.
pub(crate) enum ShutdownTaskSettlement {
    Execution,
    AbortCommit(tokio::task::JoinHandle<protocol::error::ProtocolResult<()>>),
    Failed(String),
}

pub(crate) fn interrupted_turn_history_marker_from_config(
    config: &Config,
) -> InterruptedTurnHistoryMarker {
    if !config.agent_interrupt_message_enabled {
        return InterruptedTurnHistoryMarker::Disabled;
    }
    InterruptedTurnHistoryMarker::Developer
}

fn emit_turn_network_proxy_metric(
    metrics: &dyn session_telemetry_api::SessionTelemetry,
    network_proxy_active: bool,
    tmp_mem: (&str, &str),
) {
    let active = if network_proxy_active {
        "true"
    } else {
        "false"
    };
    metrics.counter(
        TURN_NETWORK_PROXY_METRIC,
        /*inc*/ 1,
        &[("active", active), tmp_mem],
    );
}

fn emit_turn_memory_metric(
    metrics: &dyn session_telemetry_api::SessionTelemetry,
    feature_enabled: bool,
    config_enabled: bool,
    has_citations: bool,
) {
    let read_allowed = feature_enabled && config_enabled;
    metrics.counter(
        TURN_MEMORY_METRIC,
        /*inc*/ 1,
        &[
            ("read_allowed", bool_tag(read_allowed)),
            ("feature_enabled", bool_tag(feature_enabled)),
            ("config_use_memories", bool_tag(config_enabled)),
            ("has_citations", bool_tag(has_citations)),
        ],
    );
}

fn bool_tag(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

enum FollowUpTurnStart {
    PendingWork,
    LeftoverPendingInput,
}

enum FinishedTurnAction {
    Noop,
    StartPendingWork,
    StartLeftoverPendingInput,
    ContinueGoal,
}

#[cfg(test)]
pub(crate) struct BeforeGoalContinuationHook {
    pub(crate) reached: tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub(crate) resume: tokio::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct CompletionClaimHook {
    pub(crate) entered: tokio::sync::Notify,
    pub(crate) resume: tokio::sync::Notify,
}

enum FinishedTurnPreparation {
    Ready {
        leftover_pending_input: Vec<PendingInputItem>,
    },
    Noop,
}

impl FinishedTurnPreparation {
    async fn record_leftover(self, sess: &Session, turn_context: &TurnContext) -> Option<bool> {
        match self {
            FinishedTurnPreparation::Noop => None,
            FinishedTurnPreparation::Ready {
                leftover_pending_input,
            } => {
                let mut restart_for_leftover_pending_input = false;
                let mut leftover_pending_input = leftover_pending_input.into_iter();
                while let Some(pending_input_item) = leftover_pending_input.next() {
                    let pending_input_item = match pending_input_item {
                        PendingInputItem::CodeModeNotification(notification) => {
                            if let Err(error) = sess.commit_code_mode_notification(notification).await {
                                let remaining = leftover_pending_input.collect::<Vec<_>>();
                                if !remaining.is_empty() {
                                    sess.requeue_code_mode_uninspected_input(remaining).await;
                                }
                                sess.send_event(
                                    turn_context,
                                    EventMsg::Error(error.to_error_event(None)),
                                ).await;
                                return Some(false);
                            }
                            restart_for_leftover_pending_input = true;
                            continue;
                        }
                        item => item,
                    };
                    let inspected_item = pending_input_item.clone();
                    match inspect_pending_input(sess, turn_context, pending_input_item).await {
                        PendingInputHookDisposition::Accepted(pending_input) => {
                            restart_for_leftover_pending_input = true;
                            record_pending_input(sess, turn_context, *pending_input).await;
                        }
                        PendingInputHookDisposition::Blocked {
                            additional_contexts,
                        } => {
                            sess.discard_observed_display_events_for_pending_input(
                                std::slice::from_ref(&inspected_item),
                            )
                            .await;
                            record_additional_contexts(sess, turn_context, additional_contexts)
                                .await;
                        }
                    }
                }
                Some(restart_for_leftover_pending_input)
            }
        }
    }
}

fn spawn_follow_up_turn_start(session: Arc<Session>, start: FollowUpTurnStart) {
    let fut: BoxFuture<'static, ()> = Box::pin(async move {
        match start {
            FollowUpTurnStart::PendingWork => {
                session.maybe_start_turn_for_pending_work().await;
            }
            FollowUpTurnStart::LeftoverPendingInput => {
                session
                    .start_regular_turn_if_idle_with_sub_id(uuid::Uuid::new_v4().to_string())
                    .await;
            }
        }
    });
    tokio::spawn(fut);
}

/// Thin wrapper that exposes the parts of [`Session`] task runners need.
#[derive(Clone)]
pub(crate) struct SessionTaskContext {
    session: Arc<Session>,
    turn_extension_data: Arc<ExtensionData>,
}

impl SessionTaskContext {
    pub(crate) fn new(session: Arc<Session>, turn_extension_data: Arc<ExtensionData>) -> Self {
        Self {
            session,
            turn_extension_data,
        }
    }

    pub(crate) fn clone_session(&self) -> Arc<Session> {
        Arc::clone(&self.session)
    }

    pub(crate) fn turn_extension_data(&self) -> Arc<ExtensionData> {
        Arc::clone(&self.turn_extension_data)
    }

    pub(crate) fn auth_runtime(&self) -> SharedAuthRuntime {
        Arc::clone(&self.session.services.auth_runtime)
    }

    pub(crate) fn provider_auth_manager(&self) -> Option<SharedModelProviderAuthManager> {
        self.session.services.provider_auth_manager.clone()
    }
}

/// Async task that drives a [`Session`] turn.
///
/// Implementations encapsulate a specific Codex workflow (regular chat,
/// reviews, ghost snapshots, etc.). Each task instance is owned by a
/// [`Session`] and executed on a background Tokio task. The trait is
/// intentionally small: implementers identify themselves via
/// [`SessionTask::kind`], perform their work in [`SessionTask::run`], and may
/// release resources in [`SessionTask::abort`].
pub(crate) trait SessionTask: Send + Sync + 'static {
    /// Describes the type of work the task performs so the session can
    /// surface it in telemetry and UI.
    fn kind(&self) -> TaskKind;

    /// Returns the tracing name for a spawned task span.
    fn span_name(&self) -> &'static str;

    /// Returns whether turn token usage should be recorded on this task's turn span.
    fn records_turn_token_usage_on_span(&self) -> bool {
        false
    }

    /// Executes the task until completion or cancellation.
    ///
    /// Implementations typically stream protocol events using `session` and
    /// `ctx`, returning an optional final agent message when finished. The
    /// provided `cancellation_token` is cancelled when the session requests an
    /// abort; implementers should watch for it and terminate quickly once it
    /// fires. Returning [`Some`] yields a final message that
    /// [`Session::on_task_finished`] will emit to the client.
    fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> impl std::future::Future<Output = Option<String>> + Send;

    /// Gives the task a chance to perform cleanup after an abort.
    ///
    /// The default implementation is a no-op; override this if additional
    /// teardown or notifications are required once
    /// [`Session::abort_all_tasks`] cancels the task.
    fn abort(
        &self,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
    ) -> impl std::future::Future<Output = ()> + Send {
        async move {
            let _ = (session, ctx);
        }
    }
}

pub(crate) trait AnySessionTask: Send + Sync + 'static {
    fn kind(&self) -> TaskKind;

    fn span_name(&self) -> &'static str;

    fn records_turn_token_usage_on_span(&self) -> bool;

    fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> BoxFuture<'static, Option<String>>;

    fn abort<'a>(
        &'a self,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
    ) -> BoxFuture<'a, ()>;
}

impl<T> AnySessionTask for T
where
    T: SessionTask,
{
    fn kind(&self) -> TaskKind {
        SessionTask::kind(self)
    }

    fn span_name(&self) -> &'static str {
        SessionTask::span_name(self)
    }

    fn records_turn_token_usage_on_span(&self) -> bool {
        SessionTask::records_turn_token_usage_on_span(self)
    }

    fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> BoxFuture<'static, Option<String>> {
        Box::pin(SessionTask::run(
            self,
            session,
            ctx,
            input,
            cancellation_token,
        ))
    }

    fn abort<'a>(
        &'a self,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(SessionTask::abort(self, session, ctx))
    }
}

impl Session {
    #[cfg(test)]
    pub(crate) async fn active_turn_id(&self) -> Option<String> {
        self.active_turn
            .lock()
            .await
            .as_ref()
            .and_then(|turn| turn.tasks.first().map(|(turn_id, _)| turn_id.clone()))
    }

    pub(crate) async fn spawn_task<T: SessionTask>(
        self: &Arc<Self>,
        turn_context: Arc<TurnContext>,
        input: Vec<UserInput>,
        task: T,
    ) {
        self.abort_all_tasks(TurnAbortReason::Replaced).await;
        self.clear_connector_selection().await;
        self.start_task(turn_context, input, task).await;
    }

    pub(crate) async fn start_task<T: SessionTask>(
        self: &Arc<Self>,
        turn_context: Arc<TurnContext>,
        input: Vec<UserInput>,
        task: T,
    ) {
        self.start_task_with_pending_input_policy(
            turn_context,
            input,
            task,
            /*consume_external_pending_input*/ true,
        )
        .await;
    }

    pub(crate) async fn start_task_without_external_pending_input<T: SessionTask>(
        self: &Arc<Self>,
        turn_context: Arc<TurnContext>,
        input: Vec<UserInput>,
        task: T,
    ) {
        self.start_task_with_pending_input_policy(
            turn_context,
            input,
            task,
            /*consume_external_pending_input*/ false,
        )
        .await;
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the scheduler and active-turn locks are held across pending-input admission and task installation so a concurrent abort cannot drop already-drained input"
    )]
    async fn start_task_with_pending_input_policy<T: SessionTask>(
        self: &Arc<Self>,
        turn_context: Arc<TurnContext>,
        input: Vec<UserInput>,
        task: T,
        consume_external_pending_input: bool,
    ) {
        let task: Arc<dyn AnySessionTask> = Arc::new(task);
        let task_kind = task.kind();
        let span_name = task.span_name();
        let started_at = Instant::now();
        let turn_started_at_unix_ms = turn_context
            .turn_timing_state
            .mark_turn_started(started_at)
            .await;
        turn_context
            .turn_metadata_state
            .set_turn_started_at_unix_ms(turn_started_at_unix_ms);
        let token_usage_at_turn_start = self.total_token_usage().await.unwrap_or_default();

        let cancellation_token = CancellationToken::new();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();

        self.services
            .guardian_rejection_circuit_breaker
            .lock()
            .await
            .clear_turn(&turn_context.sub_id);

        if let Err(err) = self
            .services
            .goal_service
            .begin_turn_goal_accounting(
                self.as_ref(),
                turn_context.as_ref(),
                token_usage_at_turn_start.clone(),
            )
            .await
        {
            warn!("failed to begin turn goal accounting: {err}");
        }
        // Hold the scheduler and active-turn locks across the whole install so a
        // concurrent abort (`abort_tasks` takes the same scheduler lock) cannot
        // replace the ActiveTurn between draining pending input and installing
        // the task, which would silently drop the drained input.
        // Extension contributors run synchronously and must not be called while
        // the scheduler lock is held.
        self.emit_turn_start_lifecycle(turn_context.extension_data.as_ref());
        let _scheduler = self.scheduler.lock().await;
        #[cfg(test)]
        self.start_task_after_lock_hook().await;
        let mut active = self.active_turn.lock().await;
        let turn = active.get_or_insert_with(ActiveTurn::default);
        debug_assert!(turn.tasks.is_empty());
        let turn_state = Arc::clone(&turn.turn_state);
        {
            let mut turn_state = turn_state.lock().await;
            turn_state.token_usage_at_turn_start = token_usage_at_turn_start;
            if consume_external_pending_input {
                // Same drain as `get_pending_input`, done in place because this
                // path already owns the scheduler and active-turn locks.
                let existing_pending = turn_state.take_pending_input();
                let accepts_async_input = turn_state.accepts_async_input_for_current_turn();
                let queued_response_items = self.take_queued_response_items_for_next_turn().await;
                let mut mailbox_items = existing_pending;
                if accepts_async_input {
                    mailbox_items.extend(self.drain_mailbox_pending_input().await);
                }
                for item in queued_response_items {
                    turn_state.push_pending_input(item);
                }
                for item in mailbox_items {
                    turn_state.push_pending_input(item);
                }
            }
            turn_state.accept_async_input_for_current_turn();
        }
        // Subagent turns are submitted straight into the session loop and never
        // cross the app-server RPC boundary, so they get no `turn/start` phase
        // event. This separate marker pairs with the session-layer
        // `response_first_visible_text_emit` on the same monotonic clock; the
        // RPC `turn_start_phases` field semantics stay untouched. Only regular
        // tasks are marked: compact never emits first visible text, so
        // marking them would look like a missing first text rather than a
        // latency signal. User shell commands also report `Regular`, so they
        // stay marked and simply have no paired first text.
        if task_kind == TaskKind::Regular
            && matches!(turn_context.session_source(), SessionSource::SubAgent(_))
        {
            model_service::trace_subagent_turn_start(&self.conversation_id, &turn_context.sub_id);
        }

        let turn_extension_data = Arc::clone(&turn_context.extension_data);
        // The sender is owned by the task body so dropping the task (abort,
        // panic) also resolves the completion signal. It is sent exactly once
        // on the normal path; a second send after the receiver is gone is a
        // harmless error.
        let mut done_tx = Some(done_tx);
        let session_ctx = Arc::new(SessionTaskContext::new(
            Arc::clone(self),
            Arc::clone(&turn_extension_data),
        ));
        let ctx = Arc::clone(&turn_context);
        let task_for_run = Arc::clone(&task);
        let task_cancellation_token = cancellation_token.child_token();
        let (start_tx, start_rx) = tokio::sync::oneshot::channel::<()>();
        // Task-owned turn spans keep a core-owned span open for the
        // full task lifecycle after the submission dispatch span ends.
        let reasoning_effort = turn_context.effective_reasoning_effort_for_tracing();
        let task_span = info_span!(
            "turn",
            otel.name = span_name,
            thread.id = %self.conversation_id,
            turn.id = %turn_context.sub_id,
            model = %turn_context.model_info.slug,
            codex.turn.reasoning_effort = %reasoning_effort,
            codex.turn.token_usage.input_tokens = field::Empty,
            codex.turn.token_usage.cached_input_tokens = field::Empty,
            codex.turn.token_usage.non_cached_input_tokens = field::Empty,
            codex.turn.token_usage.output_tokens = field::Empty,
            codex.turn.token_usage.reasoning_output_tokens = field::Empty,
            codex.turn.token_usage.total_tokens = field::Empty,
        );
        let handle = tokio::spawn(
            async move {
                let _ = start_rx.await;
                session_ctx.clone_session().begin_cache_turn(&ctx.sub_id).await;
                let ctx_for_finish = Arc::clone(&ctx);
                let last_agent_message = task_for_run
                    .run(
                        Arc::clone(&session_ctx),
                        ctx,
                        input,
                        task_cancellation_token.child_token(),
                    )
                    .await;
                let sess = session_ctx.clone_session();
                sess.seal_cache_turn(&ctx_for_finish.sub_id).await;
                if let Err(err) = sess.flush_rollout().await {
                    warn!("failed to flush rollout before completing turn: {err}");
                    sess.send_event(
                        ctx_for_finish.as_ref(),
                        EventMsg::Warning(WarningEvent {
                            message: format!(
                                "Failed to save the conversation transcript; Codex will continue retrying. Error: {err}"
                            ),
                        }),
                    )
                    .await;
                }
                if !task_cancellation_token.is_cancelled() {
                    // Emit completion uniformly from spawn site so all tasks share the same lifecycle.
                    sess.on_task_finished(Arc::clone(&ctx_for_finish), last_agent_message)
                        .await;
                }
                if let Some(done_tx) = done_tx.take() {
                    let _ = done_tx.send(());
                }
            }
            .instrument(task_span),
        );
        let timer = turn_context
            .session_telemetry
            .start_timer(TURN_E2E_DURATION_METRIC, &[]);
        let running_task = RunningTask {
            code_mode_admission: Arc::new(Default::default()),
            code_mode_tracker: None,
            done: done_rx,
            handle: AbortOnDropHandle::new(handle),
            shutdown_settlement: ShutdownTaskSettlement::Execution,
            kind: task_kind,
            records_turn_token_usage_on_span: task.records_turn_token_usage_on_span(),
            task,
            cancellation_token,
            turn_context: Arc::clone(&turn_context),
            turn_extension_data,
            _timer: timer,
        };
        turn.add_task(running_task);
        let _ = start_tx.send(());
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "turn teardown must atomically prepare pending-input state"
    )]
    async fn prepare_finished_turn_state(
        &self,
        turn_state: &Arc<tokio::sync::Mutex<crate::state::TurnState>>,
    ) -> FinishedTurnPreparation {
        let _scheduler = self.scheduler.lock().await;
        let active = self.active_turn.lock().await;
        let Some(active_turn) = active.as_ref() else {
            return FinishedTurnPreparation::Noop;
        };
        if !active_turn.tasks.is_empty() || !Arc::ptr_eq(&active_turn.turn_state, turn_state) {
            return FinishedTurnPreparation::Noop;
        }

        let leftover_pending_input = {
            let mut ts = turn_state.lock().await;
            let pending_input = ts.take_pending_input();
            ts.defer_async_input_to_next_turn();
            ts.clear_early_approval_decisions();
            pending_input
        };

        FinishedTurnPreparation::Ready {
            leftover_pending_input,
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "turn teardown must atomically clear active-turn and pending-input state"
    )]
    async fn finalize_finished_turn_state(
        &self,
        turn_state: &Arc<tokio::sync::Mutex<crate::state::TurnState>>,
    ) -> Option<bool> {
        let _scheduler = self.scheduler.lock().await;
        let has_code_mode_continuations = self.has_code_mode_continuations().await;
        let mut active = self.active_turn.lock().await;
        let active_turn = active.as_ref()?;
        if !active_turn.tasks.is_empty() || !Arc::ptr_eq(&active_turn.turn_state, turn_state) {
            return None;
        }

        self.sync_mailbox_pending_buffer().await;
        let has_thread_pending_work = self.has_thread_pending_work_locked().await
            || has_code_mode_continuations;
        *active = None;
        Some(has_thread_pending_work)
    }

    /// Starts a regular turn when the session is idle and pending work is waiting.
    ///
    /// Pending work currently includes queued next-turn items and mailbox mail marked with
    /// `trigger_turn`.
    ///
    /// This helper generates a fresh sub-id for the synthetic turn before delegating to the
    /// explicit-sub-id variant.
    pub(crate) async fn maybe_start_turn_for_pending_work(self: &Arc<Self>) {
        self.maybe_start_turn_for_pending_work_with_sub_id(uuid::Uuid::new_v4().to_string())
            .await;
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "regular turn reservation must atomically check and set active-turn state"
    )]
    pub(crate) fn start_regular_turn_if_idle_with_sub_id(
        self: &Arc<Self>,
        sub_id: String,
    ) -> BoxFuture<'static, bool> {
        let session = Arc::clone(self);
        Box::pin(async move {
            if session.code_mode_output_budget.is_closed() {
                return false;
            }
            {
                let _scheduler = session.scheduler.lock().await;
                if session.code_mode_output_budget.is_closed() { return false; }
                let mut active_turn = session.active_turn.lock().await;
                if active_turn.is_some() {
                    return false;
                }
                *active_turn = Some(ActiveTurn::default());
            }

            let turn_context = match session.new_default_turn_with_sub_id(sub_id).await {
                Ok(turn_context) => turn_context,
                Err(err) => {
                    warn!("failed to build follow-up turn context: {err}");
                    session.clear_reserved_active_turn().await;
                    return false;
                }
            };
            session
                .maybe_emit_unknown_model_warning_for_turn(turn_context.as_ref())
                .await;
            session
                .start_task(
                    turn_context,
                    Vec::new(),
                    RegularTask::allow_empty_follow_up(),
                )
                .await;
            true
        })
    }

    /// Starts a regular turn with the provided sub-id when pending work should wake an idle
    /// session.
    ///
    /// The turn is created only when there are queued next-turn items or mailbox mail marked with
    /// `trigger_turn`, and only if the session is currently idle.
    pub(crate) async fn maybe_start_turn_for_pending_work_with_sub_id(
        self: &Arc<Self>,
        sub_id: String,
    ) {
        if self.maybe_start_code_mode_continuation().await { return; }
        self.maybe_start_turn_for_pending_work_with_cancellable_admission(sub_id, None).await;
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "pending-work admission and active-turn reservation remain scheduler-atomic"
    )]
    pub(crate) async fn maybe_start_turn_for_pending_work_with_cancellable_admission(
        self: &Arc<Self>,
        sub_id: String,
        cancellation: Option<CancellationToken>,
    ) {
        if let Some(cancellation) = cancellation
            && cancellation.is_cancelled()
        {
            return;
        }
        {
            let _scheduler = self.scheduler.lock().await;
            self.sync_mailbox_pending_buffer().await;
            if self.code_mode_output_budget.is_closed() {
                return;
            }
            let mut active_turn = self.active_turn.lock().await;
            if active_turn.is_some() {
                return;
            }
            if !self.has_thread_pending_work_locked().await {
                return;
            }
            *active_turn = Some(ActiveTurn::default());
        }

        let turn_context = match self.new_default_turn_with_sub_id(sub_id).await {
            Ok(turn_context) => turn_context,
            Err(err) => {
                warn!("failed to build pending-work turn context: {err}");
                self.clear_reserved_active_turn().await;
                return;
            }
        };
        self.maybe_emit_unknown_model_warning_for_turn(turn_context.as_ref())
            .await;
        self.start_task(turn_context, Vec::new(), RegularTask::new())
            .await;
    }

    pub async fn abort_all_tasks(self: &Arc<Self>, reason: TurnAbortReason) {
        self.abort_tasks(reason, /*resume_pending_work*/ true).await;
    }

    /// Shutdown waits for real task exit, including any durable output commit.
    /// Handles remain session-owned if the caller's bounded wait is cancelled.
    #[expect(clippy::await_holding_invalid_type, reason = "shutdown-task, scheduler, and active_turn locks are held in fixed order so code-mode tasks settle atomically during shutdown")]
    pub(crate) async fn settle_all_tasks_for_code_mode_shutdown(
        self: &Arc<Self>,
        reason: TurnAbortReason,
    ) -> protocol::error::ProtocolResult<()> {
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            return Err(protocol::error::ProtocolErr::Fatal(error.clone()));
        }
        let mut tasks = self.code_mode_shutdown_tasks.lock().await;
        {
            let _scheduler = self.scheduler.lock().await;
            let mut active = self.active_turn.lock().await;
            if let Some(active) = active.as_mut() {
                for task in active.drain_tasks() {
                    task.cancellation_token.cancel();
                    task.turn_context.turn_metadata_state.cancel_git_enrichment_task();
                    tasks.push(task);
                }
                // Keep TurnState (including its owned notification envelopes).
                // The shutdown drain consumes it only after these joins.
            }
        }
        while let Some(task) = tasks.first_mut() {
            match &mut task.shutdown_settlement {
                ShutdownTaskSettlement::Execution => {
                    // A cancelled turn can be parked in a wait that never
                    // observes cancellation (an `exec_command` yield deadline
                    // clamped to 30s, or a transport retry backoff). Waiting
                    // for it unbounded here is what made archive take 5.4s
                    // while holding the thread's exclusive request queue, so
                    // the join is bounded. Normal completion keeps the exact
                    // previous behaviour; a timeout drops the task and lets
                    // the durable abort commit below settle the turn.
                    //
                    let awaiting_external = {
                        let active = self.active_turn.lock().await;
                        match active.as_ref() {
                            Some(active) => active
                                .turn_state
                                .lock()
                                .await
                                .has_pending_external_response(),
                            None => false,
                        }
                    };
                    // A turn waiting on an external response (approval,
                    // permission, user input, elicitation, dynamic tool) gets
                    // a longer grace, but never an unbounded one: an
                    // unanswered approval must not block runtime teardown and
                    // the durable `Interrupted` record.
                    let settle_timeout_ms = if awaiting_external {
                        SHUTDOWN_EXTERNAL_SETTLE_TIMEOUT_MS
                    } else {
                        SHUTDOWN_SETTLE_TIMEOUT_MS
                    };
                    match tokio::time::timeout(
                        Duration::from_millis(settle_timeout_ms),
                        &mut task.handle,
                    )
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            task.shutdown_settlement = ShutdownTaskSettlement::Failed(format!(
                                "session task failed while settling exec output: {error}"
                            ));
                            continue;
                        }
                        Err(_) => {
                            let sub_id = &task.turn_context.sub_id;
                            warn!(
                                "task {sub_id} did not observe cancellation within {settle_timeout_ms}ms during shutdown (awaiting_external={awaiting_external}); aborting it and committing the turn abort"
                            );
                            task.handle.abort();
                            // The abort path seals the cache turn too;
                            // skipping it here would leave an unsealed cache
                            // turn behind.
                            self.seal_cache_turn(sub_id).await;
                            // `session_task.abort(..)` (the task's own
                            // cleanup hook) is deliberately not called here.
                            // The unbounded path never called it either, so
                            // this is not a regression; recording it so it
                            // is not rediscovered as a bug.
                        }
                    }
                    let session = Arc::clone(self);
                    let turn = Arc::clone(&task.turn_context);
                    let reason = reason.clone();
                    task.shutdown_settlement =
                        ShutdownTaskSettlement::AbortCommit(tokio::spawn(async move {
                            session.commit_shutdown_turn_abort(turn, reason).await
                        }));
                    continue;
                }
                ShutdownTaskSettlement::AbortCommit(writer) => {
                    match tokio::time::timeout(
                        Duration::from_millis(SHUTDOWN_ABORT_COMMIT_TIMEOUT_MS),
                        &mut *writer,
                    )
                    .await
                    {
                        Ok(Ok(Ok(()))) => {}
                        Ok(result) => {
                            task.shutdown_settlement = ShutdownTaskSettlement::Failed(
                                format!("shutdown turn abort did not commit: {result:?}"),
                            );
                            continue;
                        }
                        Err(_) => {
                            let sub_id = &task.turn_context.sub_id;
                            warn!(
                                "task {sub_id} shutdown turn abort did not commit within {SHUTDOWN_ABORT_COMMIT_TIMEOUT_MS}ms; preserving failed settlement"
                            );
                            task.shutdown_settlement = ShutdownTaskSettlement::Failed(format!(
                                "shutdown turn abort did not commit within {SHUTDOWN_ABORT_COMMIT_TIMEOUT_MS}ms"
                            ));
                            continue;
                        }
                    }
                }
                ShutdownTaskSettlement::Failed(message) => {
                    return Err(protocol::error::ProtocolErr::DurableCheckpointFailed(message.clone()));
                }
            }
            self.emit_turn_abort_lifecycle(reason.clone(), task.turn_context.extension_data.as_ref());
            tasks.remove(0);
        }
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            return Err(protocol::error::ProtocolErr::Fatal(error.clone()));
        }
        Ok(())
    }

    async fn commit_shutdown_turn_abort(
        &self,
        turn: Arc<TurnContext>,
        reason: TurnAbortReason,
    ) -> protocol::error::ProtocolResult<()> {
        let (completed_at, duration_ms) = turn.turn_timing_state.completed_at_and_duration_ms().await;
        let event = EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some(turn.sub_id.clone()), reason, completed_at, duration_ms,
        });
        let items = [RolloutItem::EventMsg(event.clone())];
        if let Some(writer) = self.live_thread() {
            writer.append_items(&items).await.map_err(|error| protocol::error::ProtocolErr::DurableCheckpointFailed(
                format!("failed to append shutdown turn abort: {error}"),
            ))?;
            writer.flush().await.map_err(|error| protocol::error::ProtocolErr::DurableCheckpointFailed(
                format!("failed to flush shutdown turn abort: {error}"),
            ))?;
        } else if !turn.config.ephemeral {
            return Err(protocol::error::ProtocolErr::DurableCheckpointFailed(
                "shutdown turn abort requires thread persistence".into(),
            ));
        }
        self.append_display_rollout_items(&items).await;
        self.services.rollout_thread_trace.record_protocol_event(&event);
        self.deliver_event_raw(protocol::protocol::Event { id: turn.sub_id.clone(), msg: event }).await;
        Ok(())
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the scheduler lock is held while taking the active turn so an abort cannot interleave with a task install"
    )]
    async fn abort_tasks(self: &Arc<Self>, reason: TurnAbortReason, resume_pending_work: bool) {
        let mut aborted_turn = false;
        let mut active_turn_to_clear = None;
        let mut turn_context = None;
        // Take the active turn under the scheduler lock, matching the lock
        // order used by `start_task` and the pending-input paths, so an abort
        // cannot interleave with a task install in progress.
        let taken = {
            let _scheduler = self.scheduler.lock().await;
            self.take_active_turn().await
        };
        if let Some(mut active_turn) = taken {
            let tasks = active_turn.drain_tasks();
            aborted_turn = !tasks.is_empty();
            turn_context = tasks.first().map(|task| Arc::clone(&task.turn_context));
            for task in tasks {
                self.handle_task_abort(task, reason.clone()).await;
            }
            if aborted_turn {
                active_turn_to_clear = Some(active_turn);
            }
        }

        if let Some(turn_context) = turn_context.as_deref() {
            self.emit_turn_abort_lifecycle(reason.clone(), turn_context.extension_data.as_ref());
        }
        if (aborted_turn || reason == TurnAbortReason::Cancelled)
            && let Err(err) = self
                .services
                .goal_service
                .handle_goal_turn_abort(
                    self.as_ref(),
                    turn_context
                        .as_deref()
                        .map(|turn| turn as &dyn thread_service_api::ThreadTurnCapability),
                    reason.clone(),
                )
                .await
        {
            warn!("failed to handle goal turn abort: {err}");
        }
        if let Some(active_turn) = active_turn_to_clear {
            // Let interrupted tasks observe cancellation before dropping pending approvals, or an
            // in-flight approval wait can surface as a model-visible rejection before TurnAborted.
            let discarded = active_turn.clear_pending().await;
            // Pending input dropped by the abort will never be recorded, so its
            // deferred display events must not linger in the session map.
            self.discard_observed_display_events_for_pending_input(&discarded)
                .await;
        }
        // A user Stop may wake queued work; a shutdown (Interrupted) tears the
        // session down and must leave pending work queued.
        if resume_pending_work && reason == TurnAbortReason::Cancelled && aborted_turn {
            self.maybe_start_turn_for_pending_work().await;
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the scheduler lock is held while taking the active turn so a targeted abort cannot interleave with a task install"
    )]
    pub(crate) async fn abort_turn_if_active(
        self: &Arc<Self>,
        turn_id: &str,
        reason: TurnAbortReason,
    ) -> bool {
        let active_turn = {
            let _scheduler = self.scheduler.lock().await;
            let mut active = self.active_turn.lock().await;
            if active
                .as_ref()
                .is_some_and(|active_turn| active_turn.tasks.contains_key(turn_id))
            {
                active.take()
            } else {
                None
            }
        };
        let Some(mut active_turn) = active_turn else {
            return false;
        };

        let tasks = active_turn.drain_tasks();
        let turn_context = tasks.first().map(|task| Arc::clone(&task.turn_context));
        for task in tasks {
            self.handle_task_abort(task, reason.clone()).await;
        }
        if let Some(turn_context) = turn_context.as_deref() {
            self.emit_turn_abort_lifecycle(reason.clone(), turn_context.extension_data.as_ref());
        }
        if let Err(err) = self
            .services
            .goal_service
            .handle_goal_turn_abort(
                self.as_ref(),
                turn_context
                    .as_deref()
                    .map(|turn| turn as &dyn thread_service_api::ThreadTurnCapability),
                reason.clone(),
            )
            .await
        {
            warn!("failed to handle goal turn abort: {err}");
        }
        // Let interrupted tasks observe cancellation before dropping pending approvals, or an
        // in-flight approval wait can surface as a model-visible rejection before TurnAborted.
        let discarded = active_turn.clear_pending().await;
        self.discard_observed_display_events_for_pending_input(&discarded)
            .await;

        if reason == TurnAbortReason::Cancelled {
            self.maybe_start_turn_for_pending_work().await;
        }

        true
    }

    pub(crate) async fn mark_current_turn_terminal_handoff(&self) {
        let turn_state = {
            let active = self.active_turn.lock().await;
            active
                .as_ref()
                .map(|active_turn| Arc::clone(&active_turn.turn_state))
        };
        if let Some(turn_state) = turn_state {
            turn_state.lock().await.mark_terminal_handoff();
        }
    }

    /// Ends the current turn for a terminal request-size failure.
    ///
    /// A size failure can never succeed by replaying the same history, so the
    /// turn must not be restarted by `RegularTask`. The returned report is a
    /// defensive cap: if a size-failure path ever forgets to terminate, the
    /// same repeated error is still suppressed instead of flooding the
    /// transcript on every retry.
    pub(crate) async fn mark_current_turn_terminal_size_failure(
        &self,
        kind: crate::turn_state::TerminalSizeFailureKind,
    ) -> crate::turn_state::TerminalSizeFailureReport {
        let turn_state = {
            let active = self.active_turn.lock().await;
            active
                .as_ref()
                .map(|active_turn| Arc::clone(&active_turn.turn_state))
        };
        let Some(turn_state) = turn_state else {
            return crate::turn_state::TerminalSizeFailureReport::Report;
        };
        let mut turn_state = turn_state.lock().await;
        turn_state.mark_terminal_handoff();
        turn_state.record_terminal_size_failure(kind)
    }

    pub(crate) async fn current_turn_has_terminal_handoff(&self) -> bool {
        let turn_state = {
            let active = self.active_turn.lock().await;
            active
                .as_ref()
                .map(|active_turn| Arc::clone(&active_turn.turn_state))
        };
        match turn_state {
            Some(turn_state) => turn_state.lock().await.terminal_handoff(),
            None => false,
        }
    }

    pub fn on_task_finished<'a>(
        self: &'a Arc<Self>,
        turn_context: Arc<TurnContext>,
        last_agent_message: Option<String>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let cancellation = {
                let active = self.active_turn.lock().await;
                active
                    .as_ref()
                    .and_then(|turn| turn.tasks.get(&turn_context.sub_id))
                    .map(|task| task.cancellation_token.clone())
            };
            let Some(cancellation) = cancellation else { return };
            if cancellation.is_cancelled() {
                return;
            }
            turn_context
                .turn_metadata_state
                .cancel_git_enrichment_task();

            let mut should_clear_active_turn = false;
            let mut token_usage_at_turn_start = None;
            let mut turn_had_memory_citation = false;
            let mut turn_tool_calls = 0_u64;
            let records_turn_token_usage_on_span;
            let mut terminal_handoff = false;
            let admission = {
                let active = self.active_turn.lock().await;
                active.as_ref().and_then(|a| a.tasks.get(&turn_context.sub_id))
                    .map(|task| Arc::clone(&task.code_mode_admission))
            };
            if let Some(admission) = admission {
                admission.close_and_wait().await;
            }
            #[cfg(test)]
            if let Some(hook) = turn_context.extension_data.get::<CompletionClaimHook>() {
                hook.entered.notify_one();
                hook.resume.notified().await;
            }
            let turn_state = {
                let mut active = self.active_turn.lock().await;
                if let Some(at) = active.as_mut()
                    && let Some(removed_task) = at.remove_task(&turn_context.sub_id)
                {
                    records_turn_token_usage_on_span =
                        removed_task.records_turn_token_usage_on_span;
                    if removed_task.active_turn_is_empty {
                        should_clear_active_turn = true;
                        let turn_state = Arc::clone(&at.turn_state);
                        Some(turn_state)
                    } else {
                        None
                    }
                } else {
                    // Shutdown/abort has claimed this task while completion
                    // awaited its effects. Only that owner may publish a terminal.
                    return;
                }
            };
            if let Some(turn_state) = turn_state.as_ref() {
                let ts = turn_state.lock().await;
                turn_had_memory_citation = ts.has_memory_citation;
                turn_tool_calls = ts.tool_calls;
                token_usage_at_turn_start = Some(ts.token_usage_at_turn_start.clone());
                terminal_handoff = ts.terminal_handoff();
            }
            // Emit token usage metrics.
            if let Some(token_usage_at_turn_start) = token_usage_at_turn_start {
                // TODO(jif): drop this
                let tmp_mem = (
                    "tmp_mem_enabled",
                    if self.enabled(Feature::MemoryTool) {
                        "true"
                    } else {
                        "false"
                    },
                );
                let network_proxy_active = match self.services.network_proxy.as_ref() {
                    Some(started_network_proxy) => {
                        match started_network_proxy.proxy().current_config().await {
                            Ok(config) => config.network.enabled,
                            Err(err) => {
                                warn!(
                                    "failed to read managed network proxy state for turn metrics: {err:#}"
                                );
                                false
                            }
                        }
                    }
                    None => false,
                };
                emit_turn_network_proxy_metric(
                    self.services.session_telemetry.as_ref(),
                    network_proxy_active,
                    tmp_mem,
                );
                self.services.session_telemetry.histogram(
                    TURN_TOOL_CALL_METRIC,
                    i64::try_from(turn_tool_calls).unwrap_or(i64::MAX),
                    &[tmp_mem],
                );
                let total_token_usage = self.total_token_usage().await.unwrap_or_default();
                let turn_token_usage = TokenUsage {
                    input_tokens: (total_token_usage.input_tokens
                        - token_usage_at_turn_start.input_tokens)
                        .max(0),
                    cached_input_tokens: (total_token_usage.cached_input_tokens
                        - token_usage_at_turn_start.cached_input_tokens)
                        .max(0),
                    output_tokens: (total_token_usage.output_tokens
                        - token_usage_at_turn_start.output_tokens)
                        .max(0),
                    reasoning_output_tokens: (total_token_usage.reasoning_output_tokens
                        - token_usage_at_turn_start.reasoning_output_tokens)
                        .max(0),
                    total_tokens: (total_token_usage.total_tokens
                        - token_usage_at_turn_start.total_tokens)
                        .max(0),
                };
                if records_turn_token_usage_on_span {
                    let current_span = Span::current();
                    current_span.record(
                        "codex.turn.token_usage.input_tokens",
                        turn_token_usage.input_tokens,
                    );
                    current_span.record(
                        "codex.turn.token_usage.cached_input_tokens",
                        turn_token_usage.cached_input(),
                    );
                    current_span.record(
                        "codex.turn.token_usage.non_cached_input_tokens",
                        turn_token_usage.non_cached_input(),
                    );
                    current_span.record(
                        "codex.turn.token_usage.output_tokens",
                        turn_token_usage.output_tokens,
                    );
                    current_span.record(
                        "codex.turn.token_usage.reasoning_output_tokens",
                        turn_token_usage.reasoning_output_tokens,
                    );
                    current_span.record(
                        "codex.turn.token_usage.total_tokens",
                        turn_token_usage.total_tokens,
                    );
                }
                self.services
                    .analytics_events_client
                    .track_turn_token_usage(TurnTokenUsageFact {
                        turn_id: turn_context.sub_id.clone(),
                        thread_id: self.conversation_id.to_string(),
                        token_usage: turn_token_usage.clone(),
                    });
                self.services.session_telemetry.histogram(
                    TURN_TOKEN_USAGE_METRIC,
                    turn_token_usage.total_tokens,
                    &[("token_type", "total"), tmp_mem],
                );
                self.services.session_telemetry.histogram(
                    TURN_TOKEN_USAGE_METRIC,
                    turn_token_usage.input_tokens,
                    &[("token_type", "input"), tmp_mem],
                );
                self.services.session_telemetry.histogram(
                    TURN_TOKEN_USAGE_METRIC,
                    turn_token_usage.cached_input(),
                    &[("token_type", "cached_input"), tmp_mem],
                );
                self.services.session_telemetry.histogram(
                    TURN_TOKEN_USAGE_METRIC,
                    turn_token_usage.output_tokens,
                    &[("token_type", "output"), tmp_mem],
                );
                self.services.session_telemetry.histogram(
                    TURN_TOKEN_USAGE_METRIC,
                    turn_token_usage.reasoning_output_tokens,
                    &[("token_type", "reasoning_output"), tmp_mem],
                );
            }
            emit_turn_memory_metric(
                self.services.session_telemetry.as_ref(),
                turn_context.features.enabled(Feature::MemoryTool),
                turn_context.config.memories.use_memories,
                turn_had_memory_citation,
            );
            let (completed_at, duration_ms) = turn_context
                .turn_timing_state
                .completed_at_and_duration_ms()
                .await;
            let time_to_first_token_ms = turn_context
                .turn_timing_state
                .time_to_first_token_ms()
                .await;
            if should_clear_active_turn {
                self.emit_turn_stop_lifecycle(turn_context.extension_data.as_ref());
            }
            if let Err(err) = self
                .services
                .goal_service
                .finish_turn_goal_accounting(
                    self.as_ref(),
                    turn_context.as_ref(),
                    should_clear_active_turn,
                )
                .await
            {
                warn!("failed to finish turn goal accounting: {err}");
            }
            let restart_for_leftover_pending_input = if should_clear_active_turn {
                let preparation = if let Some(turn_state) = turn_state.as_ref() {
                    self.prepare_finished_turn_state(turn_state).await
                } else {
                    FinishedTurnPreparation::Noop
                };
                preparation
                    .record_leftover(self.as_ref(), turn_context.as_ref())
                    .await
            } else {
                None
            };

            let event = EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: turn_context.sub_id.clone(),
                last_agent_message,
                completed_at,
                duration_ms,
                time_to_first_token_ms,
            });
            self.send_event(turn_context.as_ref(), event).await;
            self.services
                .guardian_rejection_circuit_breaker
                .lock()
                .await
                .clear_turn(&turn_context.sub_id);

            let finished_turn_action = match restart_for_leftover_pending_input {
                Some(restart_for_leftover_pending_input) => {
                    let has_thread_pending_work = if let Some(turn_state) = turn_state.as_ref() {
                        self.finalize_finished_turn_state(turn_state)
                            .await
                            .unwrap_or(false)
                    } else {
                        false
                    };
                    if terminal_handoff {
                        FinishedTurnAction::Noop
                    } else if has_thread_pending_work {
                        FinishedTurnAction::StartPendingWork
                    } else if restart_for_leftover_pending_input {
                        FinishedTurnAction::StartLeftoverPendingInput
                    } else {
                        FinishedTurnAction::ContinueGoal
                    }
                }
                None => FinishedTurnAction::Noop,
            };

            match finished_turn_action {
                FinishedTurnAction::Noop => {}
                FinishedTurnAction::StartPendingWork => {
                    spawn_follow_up_turn_start(Arc::clone(self), FollowUpTurnStart::PendingWork);
                }
                FinishedTurnAction::StartLeftoverPendingInput => {
                    spawn_follow_up_turn_start(
                        Arc::clone(self),
                        FollowUpTurnStart::LeftoverPendingInput,
                    );
                }
                FinishedTurnAction::ContinueGoal => {
                    #[cfg(test)]
                    if let Some(hook) = turn_context
                        .extension_data
                        .get::<BeforeGoalContinuationHook>()
                    {
                        if let Some(reached) = hook.reached.lock().await.take() {
                            let _ = reached.send(());
                        }
                        let resume = { hook.resume.lock().await.take() };
                        if let Some(resume) = resume {
                            let _ = resume.await;
                        }
                    }
                    if let Err(err) = self
                        .services
                        .goal_service
                        .maybe_continue_active_goal(self.as_ref())
                        .await
                    {
                        warn!("failed to continue active goal while idle: {err}");
                    }
                }
            }
        })
    }

    async fn take_active_turn(&self) -> Option<ActiveTurn> {
        let mut active = self.active_turn.lock().await;
        active.take()
    }

    /// Drops an empty ActiveTurn reservation created by a turn-start path that
    /// then failed to build its turn context. Never removes a turn with tasks.
    pub(crate) async fn clear_reserved_active_turn(&self) {
        let mut active = self.active_turn.lock().await;
        if active.as_ref().is_some_and(|turn| turn.tasks.is_empty()) {
            active.take();
        }
    }

    /// Test-only rendezvous after the scheduler lock is taken, before the
    /// active-turn lock is acquired, so a test can prove a concurrent abort
    /// waits for the task install instead of dropping admitted pending input.
    #[cfg(test)]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the scheduler lock across the await to exercise concurrent behaviour")]
    async fn start_task_after_lock_hook(&self) {
        let hook = self.start_task_after_lock_hook.lock().await.clone();
        let Some(hook) = hook else {
            return;
        };
        hook.entered.add_permits(1);
        let _ = hook.release.acquire().await;
    }

    pub(crate) async fn close_unified_exec_processes(&self) {
        self.services
            .command_service_state
            .terminate_all_processes()
            .await;
    }

    pub(super) async fn handle_task_abort(
        self: &Arc<Self>,
        mut task: RunningTask,
        reason: TurnAbortReason,
    ) {
        let sub_id = task.turn_context.sub_id.clone();
        if task.cancellation_token.is_cancelled() {
            return;
        }

        trace!(task_kind = ?task.kind, sub_id, "aborting running task");
        task.cancellation_token.cancel();
        task.turn_context
            .turn_metadata_state
            .cancel_git_enrichment_task();
        let session_task = task.task;

        select! {
            _ = &mut task.done => {
            },
            _ = tokio::time::sleep(Duration::from_millis(GRACEFULL_INTERRUPTION_TIMEOUT_MS)) => {
                warn!("task {sub_id} didn't complete gracefully after {}ms", GRACEFULL_INTERRUPTION_TIMEOUT_MS);
            }
        }

        task.handle.abort();
        self.seal_cache_turn(&task.turn_context.sub_id).await;

        let session_ctx = Arc::new(SessionTaskContext::new(
            Arc::clone(self),
            Arc::clone(&task.turn_extension_data),
        ));
        session_task
            .abort(session_ctx, Arc::clone(&task.turn_context))
            .await;

        // The interrupted-turn history marker belongs to an explicit user
        // Stop/Cancel. A shutdown (Interrupted) is resumable and must not get a
        // "user interrupted" marker.
        if reason == TurnAbortReason::Cancelled
            && let Some(marker) = interrupted_turn_history_marker(
                interrupted_turn_history_marker_from_config(task.turn_context.config.as_ref()),
            )
        {
            self.record_into_history(std::slice::from_ref(&marker), task.turn_context.as_ref())
                .await;
            self.persist_rollout_items(&[RolloutItem::ResponseItem(marker)])
                .await;
            // Ensure the marker is durably visible before emitting TurnAborted: some clients
            // synchronously re-read the rollout on receipt of the abort event.
            if let Err(err) = self.flush_rollout().await {
                warn!("failed to flush interrupted-turn marker before emitting TurnAborted: {err}");
            }
        }

        let (completed_at, duration_ms) = task
            .turn_context
            .turn_timing_state
            .completed_at_and_duration_ms()
            .await;
        let event = EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some(task.turn_context.sub_id.clone()),
            reason,
            completed_at,
            duration_ms,
        });
        self.send_event(task.turn_context.as_ref(), event).await;
        self.services
            .guardian_rejection_circuit_breaker
            .lock()
            .await
            .clear_turn(&task.turn_context.sub_id);
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
