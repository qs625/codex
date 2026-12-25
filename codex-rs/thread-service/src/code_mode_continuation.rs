//! Live scheduler ownership for nested operations. No script or operation is replayed.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use futures::future::BoxFuture;
use tokio::sync::{Notify, oneshot};
use tokio_util::sync::CancellationToken;
use crate::session::session::Session;
use crate::session::turn::TurnToolInputs;
use crate::session::turn_context::TurnContext;
use crate::tool_parallel::ToolParallelGate;
use crate::SharedTurnDiffTracker;
use crate::tasks::{SessionTask, SessionTaskContext};
use tool_service_api::{FunctionCallError, ToolCall, ToolCallOutcome, ToolCallSource};

const MAX_PENDING: usize = 128;

#[derive(Default)]
pub(crate) struct CodeModeExecutionAdmission {
    state: Mutex<(bool, usize)>,
    settled: Notify,
}

impl CodeModeExecutionAdmission {
    fn admit(self: &Arc<Self>) -> Option<Admission> {
        let mut state = self.state.lock().expect("nested admission");
        if state.0 || state.1 >= MAX_PENDING { return None; }
        state.1 += 1;
        Some(Admission(Arc::clone(self)))
    }
    pub(crate) async fn close_and_wait(&self) {
        loop {
            let notified = self.settled.notified();
            {
                let mut state = self.state.lock().expect("nested admission");
                state.0 = true;
                if state.1 == 0 { return; }
            }
            notified.await;
        }
    }
}

struct Admission(Arc<CodeModeExecutionAdmission>);
impl Drop for Admission {
    fn drop(&mut self) {
        self.0.state.lock().expect("nested admission").1 -= 1;
        self.0.settled.notify_one();
    }
}

struct NestedOperation {
    authority: Arc<TurnContext>,
    tool_inputs: Arc<TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    call: ToolCall,
    display_item_id: String,
    source: ToolCallSource,
    attempt: model_service_api::SharedModelAttemptInvocationContext,
    cancel: CancellationToken,
    result: oneshot::Sender<Result<ToolCallOutcome, FunctionCallError>>,
}

struct RunningExecution {
    cancel: CancellationToken,
    handle: Arc<tokio::sync::Mutex<tokio::task::JoinHandle<()>>>,
}

#[derive(Debug)]
enum NestedExecutionFailure {
    Join(String),
    Ambiguous {
        call_id: String,
        origin_turn_id: String,
        execution_turn_id: String,
        message: String,
    },
}

impl std::fmt::Display for NestedExecutionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Join(message) => write!(f, "{message}"),
            Self::Ambiguous { call_id, origin_turn_id, execution_turn_id, message } => {
                write!(f, "ambiguous exec nested operation {call_id} (origin {origin_turn_id}, owner {execution_turn_id}): {message}")
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct CodeModeContinuationQueue {
    closed: bool,
    error: Option<NestedExecutionFailure>,
    pending: VecDeque<NestedOperation>,
    // Only this owner holds actual effect handles. Invoke callers own receivers.
    running: Vec<RunningExecution>,
    joining: Arc<tokio::sync::Mutex<()>>,
    tool_parallel_gate: Arc<ToolParallelGate>,
    wake_cancel: CancellationToken,
    wake: Option<Arc<tokio::sync::Mutex<tokio::task::JoinHandle<()>>>>,
}

impl CodeModeContinuationQueue {
    fn tool_parallel_gate(&self) -> Arc<ToolParallelGate> {
        Arc::clone(&self.tool_parallel_gate)
    }
}

impl Session {
    #[cfg(test)]
    pub(crate) async fn code_mode_pending_count_for_test(&self) -> usize {
        self.code_mode_continuations.lock().await.pending.len()
    }

    #[allow(clippy::too_many_arguments)]
    #[expect(clippy::await_holding_invalid_type, reason = "the scheduler and continuation-queue locks serialize nested dispatch so a concurrent shutdown cannot interleave between queueing and running")]
    pub(crate) async fn dispatch_code_mode_nested(
        self: &Arc<Self>,
        authority: Arc<TurnContext>,
        tool_inputs: Arc<TurnToolInputs>,
        tracker: SharedTurnDiffTracker,
        call: ToolCall,
        display_item_id: String,
        source: ToolCallSource,
        attempt: model_service_api::SharedModelAttemptInvocationContext,
        cancellation: CancellationToken,
    ) -> Result<ToolCallOutcome, FunctionCallError> {
        // Cancellation on receiver drop signals the real operation without
        // dropping its future. The scheduler keeps the JoinHandle.
        let cancel = cancellation.child_token();
        let _cancel_on_drop = cancel.clone().drop_guard();
        let pending_call_id = call.call_id.clone();
        let waiting_cancel = cancel.clone();
        let (result, receiver) = oneshot::channel();
        let operation = NestedOperation { authority, tool_inputs, tracker, call, display_item_id, source, attempt, cancel, result };
        {
            let _scheduler = self.scheduler.lock().await;
            let mut queue = self.code_mode_continuations.lock().await;
            if queue.closed {
                return Err(FunctionCallError::RespondToModel("exec nested admission is closed".to_string()));
            }
            let mut index = 0;
            while index < queue.running.len() {
                let handle = Arc::clone(&queue.running[index].handle);
                let finished = handle.try_lock().ok().is_some_and(|task| task.is_finished());
                if finished {
                    let execution = queue.running.swap_remove(index);
                    if let Err(error) = (&mut *execution.handle.lock().await).await {
                        queue.error = Some(NestedExecutionFailure::Join(format!("exec nested operation did not settle: {error}")));
                    }
                } else { index += 1; }
            }
            if let Some(error) = &queue.error {
                return Err(FunctionCallError::Fatal(error.to_string()));
            }
            if queue.closed || queue.pending.len() + queue.running.len() >= MAX_PENDING {
                return Err(FunctionCallError::RespondToModel("exec nested admission is closed or full".to_string()));
            }
            let active = self.active_turn.lock().await;
            let admission = active.as_ref()
                .and_then(|a| a.tasks.get(&operation.authority.sub_id))
                .filter(|task| Arc::ptr_eq(&task.turn_context, &operation.authority) && !task.cancellation_token.is_cancelled())
                .and_then(|task| task.code_mode_admission.admit().map(|admission| (Arc::clone(&task.turn_context), admission)));
            if let Some((owner, admission)) = admission {
                self.spawn_nested_operation(&mut queue, operation, owner, Some(admission));
            } else {
                queue.pending.push_back(operation);
            }
        }
        self.wake_code_mode_continuation().await;
        tokio::pin!(receiver);
        let result = tokio::select! {
            result = &mut receiver => result,
            _ = waiting_cancel.cancelled() => {
                let removed = {
                    let mut queue = self.code_mode_continuations.lock().await;
                    queue.pending.iter().position(|operation| operation.call.call_id == pending_call_id)
                        .and_then(|index| queue.pending.remove(index))
                };
                if removed.is_some() {
                    // No effect was issued. An unrelated active turn must not
                    // prevent targeted cancellation of this queued invocation.
                    return Err(FunctionCallError::RespondToModel(
                        "exec nested operation cancelled before dispatch".to_string(),
                    ));
                }
                // Already admitted (or owned by a continuation being started):
                // only its real execution owner may settle the effect.
                receiver.await
            }
        };
        result.unwrap_or_else(|_| Err(FunctionCallError::Fatal("exec nested operation failed before settling".to_string())))
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the continuation-queue lock is held while awaiting the wake future so a concurrent join cannot observe a half-woken continuation")]
    async fn wake_code_mode_continuation(self: &Arc<Self>) {
        let mut queue = self.code_mode_continuations.lock().await;
        if queue.closed || queue.pending.is_empty() { return; }
        if queue.wake.as_ref().is_some_and(|handle| handle.try_lock().ok().is_none_or(|task| !task.is_finished())) {
            return;
        }
        if let Some(wake) = queue.wake.take() {
            if let Err(error) = (&mut *wake.lock().await).await {
                queue.error.get_or_insert_with(|| NestedExecutionFailure::Join(format!("exec scheduler wake failed: {error}")));
                return;
            }
        }
        let session = Arc::clone(self);
        let handle = tokio::spawn(async move {
            // This waiter never owns a side effect. Closing admission releases
            // it even while restart holds its exclusive permit.
            session.maybe_start_code_mode_continuation().await;
        });
        queue.wake = Some(Arc::new(tokio::sync::Mutex::new(handle)));
    }

    fn spawn_nested_operation(
        self: &Arc<Self>,
        queue: &mut CodeModeContinuationQueue,
        operation: NestedOperation,
        owner: Arc<TurnContext>,
        admission: Option<Admission>,
    ) {
        let session = Arc::clone(self);
        let cancel = operation.cancel.clone();
        let gate = queue.tool_parallel_gate();
        let handle = tokio::spawn(async move {
            let _admission = admission;
            let call_id = operation.call.call_id.clone();
            let origin_turn_id = operation.authority.sub_id.clone();
            let execution_turn_id = owner.sub_id.clone();
            let bound = crate::bound_tool_execution::BoundTurnCapabilities::new(
                Arc::clone(&operation.authority), owner, operation.cancel.clone(),
            );
            let outcome = if operation.cancel.is_cancelled() {
                Err(FunctionCallError::RespondToModel("exec nested operation cancelled before dispatch".to_string()))
            } else {
                let supports_parallel = {
                    let mut tool_request = crate::session::turn::tool_service_request(
                        &session,
                        &operation.authority,
                        &operation.tool_inputs,
                    );
                    tool_request.turn = std::sync::Arc::clone(&bound)
                        as std::sync::Arc<dyn thread_service_api::ThreadRuntimeCapability>;
                    session.services.tool_service.tool_supports_parallel(
                        tool_service_api::ToolParallelRequest {
                            tool: tool_request,
                            call: &operation.call,
                        },
                    )
                };
                let guard = tokio::select! {
                    guard = gate.acquire(supports_parallel) => Some(guard),
                    _ = operation.cancel.cancelled() => None,
                };
                if let Some(_guard) = guard {
                    crate::session::turn::dispatch_bound_tool_call(
                        Arc::clone(&session.services.tool_service), Arc::clone(&session),
                        operation.authority, operation.tool_inputs, operation.tracker,
                        operation.call, operation.display_item_id, operation.source,
                        operation.attempt, operation.cancel, bound,
                    )
                    .await
                } else {
                    Err(FunctionCallError::RespondToModel(
                        "exec nested operation cancelled".to_string(),
                    ))
                }
            };
            if let Err(FunctionCallError::AmbiguousToolExecution(message)) = &outcome {
                let mut queue = session.code_mode_continuations.lock().await;
                if queue.error.is_none() {
                    queue.error = Some(NestedExecutionFailure::Ambiguous {
                        call_id, origin_turn_id, execution_turn_id, message: message.clone(),
                    });
                }
            }
            let _ = operation.result.send(outcome);
        });
        queue.running.push(RunningExecution { cancel, handle: Arc::new(tokio::sync::Mutex::new(handle)) });
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the scheduler and continuation-queue locks are held across the spawn so admission starts the continuation exactly once")]
    pub(crate) fn maybe_start_code_mode_continuation(self: &Arc<Self>) -> BoxFuture<'static, bool> {
        let session = Arc::clone(self);
        Box::pin(async move {
            let cancel = session.code_mode_continuations.lock().await.wake_cancel.clone();
            if cancel.is_cancelled() {
                return false;
            }
            let operation = {
                let _scheduler = session.scheduler.lock().await;
                if session.code_mode_output_budget.is_closed() { return false; }
                let mut queue = session.code_mode_continuations.lock().await;
                if queue.closed { return false; }
                let mut active = session.active_turn.lock().await;
                if active.is_some() { return false; }
                let Some(operation) = queue.pending.pop_front() else { return false };
                *active = Some(crate::state::ActiveTurn::default());
                operation
            };
            let owner = match session
                .new_default_turn_with_sub_id(uuid::Uuid::new_v4().to_string())
                .await
            {
                Ok(owner) => owner,
                Err(err) => {
                    let message = format!("failed to build exec continuation turn: {err}");
                    tracing::warn!("{message}");
                    let _ = operation
                        .result
                        .send(Err(FunctionCallError::Fatal(message)));
                    session.clear_reserved_active_turn().await;
                    return false;
                }
            };
            session.start_task_without_external_pending_input(
                owner, Vec::new(),
                ContinuationTask { operation: Mutex::new(Some(operation)) },
            ).await;
            true
        })
    }

    pub(crate) async fn has_code_mode_continuations(&self) -> bool {
        let queue = self.code_mode_continuations.lock().await;
        !queue.closed && !queue.pending.is_empty()
    }

    /// Call before runtime cancellation. Timeout/failure must block restart.
    #[expect(clippy::await_holding_invalid_type, reason = "the scheduler lock serializes closing continuations against concurrent admission so no new continuation starts during close")]
    pub(crate) async fn close_code_mode_continuations(&self) {
        let _scheduler = self.scheduler.lock().await;
        let mut queue = self.code_mode_continuations.lock().await;
        queue.closed = true;
        queue.wake_cancel.cancel();
        for operation in queue.pending.drain(..) {
            operation.cancel.cancel();
            let _ = operation.result.send(Err(FunctionCallError::RespondToModel("exec nested operation cancelled before dispatch".to_string())));
        }
        for execution in &queue.running { execution.cancel.cancel(); }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the joining guard plus the wake/handle locks are held across the joins so a continuation is joined exactly once")]
    pub(crate) async fn join_code_mode_continuations(&self) -> protocol::error::ProtocolResult<()> {
        let joining = Arc::clone(&self.code_mode_continuations.lock().await.joining);
        let _joining = joining.lock().await;
        let wake = self.code_mode_continuations.lock().await.wake.clone();
        if let Some(wake) = wake {
            let result = (&mut *wake.lock().await).await;
            let mut queue = self.code_mode_continuations.lock().await;
            queue.wake = None;
            if let Err(error) = result {
                queue.error.get_or_insert_with(|| NestedExecutionFailure::Join(format!("exec scheduler wake failed: {error}")));
            }
        }
        // Keep each handle in the queue across cancellation/timeouts of this
        // waiter. Taking the whole Vec would detach effects on a timeout.
        loop {
            let handle = {
                let queue = self.code_mode_continuations.lock().await;
                let Some(execution) = queue.running.first() else {
                    return match &queue.error {
                        Some(error) => Err(protocol::error::ProtocolErr::Fatal(error.to_string())),
                        None => Ok(()),
                    };
                };
                Arc::clone(&execution.handle)
            };
            let result = (&mut *handle.lock().await).await;
            let mut queue = self.code_mode_continuations.lock().await;
            queue.running.retain(|execution| !Arc::ptr_eq(&execution.handle, &handle));
            if let Err(error) = result {
                let error = format!("exec nested operation did not settle: {error}");
                queue.error.get_or_insert(NestedExecutionFailure::Join(error));
            }
        }
    }
}

struct ContinuationTask { operation: Mutex<Option<NestedOperation>> }
impl SessionTask for ContinuationTask {
    fn kind(&self) -> crate::state::TaskKind { crate::state::TaskKind::Regular }
    fn span_name(&self) -> &'static str { "session_task.exec_continuation" }
    #[expect(clippy::await_holding_invalid_type, reason = "the continuation-queue lock is held while driving the continuation so its state transitions are atomic")]
    async fn run(
        self: Arc<Self>, context: Arc<SessionTaskContext>, owner: Arc<TurnContext>,
        _input: Vec<protocol::user_input::UserInput>, cancellation: CancellationToken,
    ) -> Option<String> {
        let session = context.clone_session();
        session.send_event(&owner, protocol::protocol::EventMsg::TurnStarted(owner.turn_started_event().await)).await;
        let operation = self.operation.lock().expect("continuation operation").take();
        let Some(mut operation) = operation else { return None };
        let cancelled = operation.cancel.clone();
        let completion = {
            let mut queue = session.code_mode_continuations.lock().await;
            if queue.closed || session.code_mode_output_budget.is_closed() {
                let _ = operation.result.send(Err(FunctionCallError::RespondToModel("exec nested admission is closed".to_string())));
                return None;
            }
            let admission = {
                let mut active = session.active_turn.lock().await;
                active.as_mut().and_then(|a| a.tasks.get_mut(&owner.sub_id))
                    .and_then(|task| {
                        #[allow(deprecated)]
                        let root = git_info::get_git_repo_root(owner.cwd.as_path())
                            .unwrap_or_else(|| owner.cwd.clone().into_path_buf());
                        let tracker = task.code_mode_tracker.get_or_insert_with(|| Arc::new(tokio::sync::Mutex::new(
                            thread_service_api::TurnDiffTracker::with_display_root(root),
                        )));
                        operation.tracker = Arc::clone(tracker);
                        task.code_mode_admission.admit()
                    })
            };
            // Completion notification is independent of the caller's receiver.
            let admission_state = admission.as_ref().map(|a| Arc::clone(&a.0));
            if admission.is_none() {
                let _ = operation.result.send(Err(FunctionCallError::Fatal("exec continuation lost its execution owner".to_string())));
                return None;
            }
            session.spawn_nested_operation(&mut queue, operation, Arc::clone(&owner), admission);
            admission_state
        };
        if let Some(completion) = completion {
            let wait = completion.close_and_wait();
            tokio::pin!(wait);
            tokio::select! {
                _ = &mut wait => {},
                _ = cancellation.cancelled() => {
                    cancelled.cancel();
                    wait.await;
                }
            }
        }
        let tracker = {
            let active = session.active_turn.lock().await;
            active.as_ref().and_then(|a| a.tasks.get(&owner.sub_id))
                .and_then(|task| task.code_mode_tracker.clone())
        };
        if let Some(tracker) = tracker {
            let diff = tracker.lock().await.get_unified_diff();
            if let Some(unified_diff) = diff {
                session.send_event(&owner, protocol::protocol::EventMsg::TurnDiff(protocol::protocol::TurnDiffEvent { unified_diff })).await;
            }
        }
        None
    }
}
