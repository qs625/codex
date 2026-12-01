use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;

use crate::CodeModeBoxFuture;
use crate::CodeModeBoxResultFuture;
use crate::CodeModeNestedToolCall;
use crate::CodeModeRuntimeService;
use crate::CodeModeTurnHost;
use crate::CodeModeTurnWorker as CodeModeTurnWorkerTrait;
use crate::DEFAULT_EXEC_YIELD_TIME_MS;
use crate::ExecuteRequest;
use crate::FunctionCallOutputContentItem;
use crate::RuntimeResponse;
use crate::WaitOutcome;
use crate::WaitRequest;
use crate::runtime::ExecuteToPendingOutcome;
use crate::runtime::PendingRuntimeMode;
use crate::runtime::RuntimeCommand;
use crate::runtime::RuntimeControlCommand;
use crate::runtime::RuntimeEvent;
use crate::runtime::TurnMessage;
use crate::runtime::WaitToPendingOutcome;
use crate::runtime::WaitToPendingRequest;
use crate::runtime::spawn_legacy_runtime_joinable;

type LegacyTask = Arc<Mutex<Option<tokio::task::JoinHandle<Result<(), String>>>>>;

#[derive(Default)]
struct LegacyTasks {
    closed: bool,
    tasks: Vec<LegacyTask>,
    error: Option<String>,
}

impl LegacyTasks {
    fn reap(&mut self) {
        use std::future::Future;
        let mut error = None;
        self.tasks.retain(|task| {
            let Ok(mut task) = task.try_lock() else { return true };
            let Some(join) = task.as_mut() else { return false };
            if !join.is_finished() { return true }
            // Consume the actual JoinHandle result, rather than treating
            // is_finished as success. No live waiter can own this slot's lock.
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            match std::pin::Pin::new(join).poll(&mut context) {
                std::task::Poll::Pending => true,
                std::task::Poll::Ready(result) => {
                    if let Err(failure) = result
                        .map_err(|failure| crate::runtime::bound_error(format!("legacy exec task failed: {failure}")))
                        .and_then(|result| result)
                    {
                        error = Some(failure);
                    }
                    *task = None;
                    false
                }
            }
        });
        if error.is_some() { self.error = error; }
    }

    fn track(&mut self, task: tokio::task::JoinHandle<Result<(), String>>) {
        self.reap();
        self.tasks.push(Arc::new(Mutex::new(Some(task))));
    }
}

#[derive(Clone)]
struct SessionHandle {
    control_tx: mpsc::UnboundedSender<SessionControlCommand>,
    runtime_tx: std::sync::mpsc::Sender<RuntimeCommand>,
}

struct Inner {
    legacy_tasks: std::sync::Mutex<LegacyTasks>,
    legacy_shutdown: tokio_util::sync::CancellationToken,
    legacy_error: Mutex<Option<String>>,
    background: Arc<Mutex<crate::background::BackgroundCells>>,
    sessions: Mutex<HashMap<String, SessionHandle>>,
    turn_message_tx: async_channel::Sender<TurnMessage>,
    turn_message_rx: async_channel::Receiver<TurnMessage>,
}

pub struct CodeModeService {
    inner: Arc<Inner>,
}

impl CodeModeService {
    pub fn new() -> Self {
        let (turn_message_tx, turn_message_rx) = async_channel::unbounded();

        Self {
            inner: Arc::new(Inner {
                legacy_tasks: std::sync::Mutex::new(LegacyTasks::default()),
                legacy_shutdown: tokio_util::sync::CancellationToken::new(),
                legacy_error: Mutex::new(None),
                background: Arc::new(Mutex::new(crate::background::BackgroundCells::default())),
                sessions: Mutex::new(HashMap::new()),
                turn_message_tx,
                turn_message_rx,
            }),
        }
    }

    /// Reserves the runtime cell id for a future `execute` request.
    ///
    /// The runtime can issue nested tool calls before the first `execute`
    /// response is returned. Hosts that need a parent trace object for those
    /// nested calls should allocate the cell id up front and pass it back on the
    /// `ExecuteRequest`.
    pub fn allocate_cell_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    pub async fn execute(&self, request: ExecuteRequest) -> Result<RuntimeResponse, String> {
        self.execute_cancellable(request, Box::pin(std::future::pending()))
            .await
    }

    async fn execute_cancellable(
        &self,
        request: ExecuteRequest,
        cancellation: CodeModeBoxFuture<'static, ()>,
    ) -> Result<RuntimeResponse, String> {
        let initial_yield_time_ms = request.yield_time_ms.unwrap_or(DEFAULT_EXEC_YIELD_TIME_MS);
        let (response_tx, response_rx) = oneshot::channel();
        self.start_session(
            request,
            SessionResponseSender::Runtime(response_tx),
            Some(initial_yield_time_ms),
            PendingRuntimeMode::Continue,
            cancellation,
        )
        .await?;

        response_rx
            .await
            .map_err(|_| "exec runtime ended unexpectedly".to_string())
    }

    pub async fn execute_to_pending(
        &self,
        request: ExecuteRequest,
    ) -> Result<ExecuteToPendingOutcome, String> {
        let (response_tx, response_rx) = oneshot::channel();
        self.start_session(
            request,
            SessionResponseSender::ExecuteToPending(response_tx),
            /*initial_yield_time_ms*/ None,
            PendingRuntimeMode::PauseUntilResumed,
            Box::pin(std::future::pending()),
        )
        .await?;

        response_rx
            .await
            .map_err(|_| "exec runtime ended unexpectedly".to_string())
    }

    async fn start_session(
        &self,
        request: ExecuteRequest,
        initial_response_tx: SessionResponseSender,
        initial_yield_time_ms: Option<u64>,
        pending_mode: PendingRuntimeMode,
        cancellation: CodeModeBoxFuture<'static, ()>,
    ) -> Result<(), String> {
        let cell_id = request.cell_id.clone();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let cell_cancellation = tokio_util::sync::CancellationToken::new();
        {
            let mut sessions = self.inner.sessions.lock().await;
            let mut legacy = self.inner.legacy_tasks.lock()
                .map_err(|_| "exec legacy task ownership lock poisoned".to_string())?;
            if legacy.closed {
                return Err("exec admission is closed".to_string());
            }
            if sessions.contains_key(&cell_id) {
                return Err(format!("exec cell {cell_id} already exists"));
            }

            let (runtime_tx, runtime_control_tx, runtime_terminate_handle, runtime_join) =
                spawn_legacy_runtime_joinable(request, event_tx, pending_mode)?;

            // Keep the session registry locked through insertion so a
            // caller-owned cell id cannot race with another execute and replace
            // a live runtime.
            sessions.insert(
                cell_id.clone(),
                SessionHandle {
                    control_tx,
                    runtime_tx: runtime_tx.clone(),
                },
            );
            let shutdown = self.inner.legacy_shutdown.clone();
            let cancellation = Box::pin(async move {
                tokio::select! {
                    _ = cancellation => {}
                    _ = shutdown.cancelled() => {}
                }
            });
            let panic_runtime = runtime_tx.clone();
            let panic_control = runtime_control_tx.clone();
            let panic_isolate = runtime_terminate_handle.clone();
            let controller = tokio::spawn(run_session_control(
            Arc::clone(&self.inner),
            SessionControlContext {
                cell_id: cell_id.clone(),
                runtime_tx,
                runtime_control_tx,
                pending_mode,
                runtime_terminate_handle,
                cancellation,
                cell_cancellation,
            },
            event_rx,
            control_rx,
            initial_response_tx,
            initial_yield_time_ms,
            ));
            legacy.track(tokio::spawn(async move {
                let controller_result = controller.await;
                if controller_result.is_err() {
                    let _ = panic_runtime.send(RuntimeCommand::Terminate);
                    terminate_paused_runtime(&panic_control, pending_mode);
                    panic_isolate.terminate_execution();
                }
                let runtime_result = tokio::task::spawn_blocking(move || runtime_join.join())
                    .await.map_err(|error| format!("legacy exec runtime join failed: {error}"))?
                    .map_err(|_| "legacy exec runtime panicked".to_string());
                controller_result.map_err(|error| format!("legacy exec controller failed: {error}"))?;
                runtime_result
            }));
        }

        Ok(())
    }

    pub async fn wait(&self, request: WaitRequest) -> Result<WaitOutcome, String> {
        let cell_id = request.cell_id.clone();
        let handle = self
            .inner
            .sessions
            .lock()
            .await
            .get(&request.cell_id)
            .cloned();
        let Some(handle) = handle else {
            return Ok(WaitOutcome::MissingCell(missing_cell_response(cell_id)));
        };
        let (response_tx, response_rx) = oneshot::channel();
        let control_message = if request.terminate {
            SessionControlCommand::Terminate { response_tx }
        } else {
            SessionControlCommand::Poll {
                yield_time_ms: request.yield_time_ms,
                response_tx,
            }
        };
        if handle.control_tx.send(control_message).is_err() {
            return Ok(WaitOutcome::MissingCell(missing_cell_response(cell_id)));
        }
        match response_rx.await {
            Ok(response) => Ok(WaitOutcome::LiveCell(response)),
            Err(_) => Ok(WaitOutcome::MissingCell(missing_cell_response(
                request.cell_id,
            ))),
        }
    }

    pub async fn wait_to_pending(
        &self,
        request: WaitToPendingRequest,
    ) -> Result<WaitToPendingOutcome, String> {
        let cell_id = request.cell_id.clone();
        let handle = self
            .inner
            .sessions
            .lock()
            .await
            .get(&request.cell_id)
            .cloned();
        let Some(handle) = handle else {
            return Ok(WaitToPendingOutcome::MissingCell(missing_cell_response(
                cell_id,
            )));
        };
        let (response_tx, response_rx) = oneshot::channel();
        if handle
            .control_tx
            .send(SessionControlCommand::PollToPending { response_tx })
            .is_err()
        {
            return Ok(WaitToPendingOutcome::MissingCell(missing_cell_response(
                cell_id,
            )));
        }
        match response_rx.await {
            Ok(response) => Ok(WaitToPendingOutcome::LiveCell(response)),
            Err(_) => Ok(WaitToPendingOutcome::MissingCell(missing_cell_response(
                request.cell_id,
            ))),
        }
    }

    pub fn start_turn_worker(&self, host: Arc<dyn CodeModeTurnHost>) -> V8CodeModeTurnWorker {
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let inner = Arc::clone(&self.inner);
        let turn_message_rx = self.inner.turn_message_rx.clone();
        let shutdown = self.inner.legacy_shutdown.clone();
        let mut tasks = self.inner.legacy_tasks.lock().expect("legacy exec task ownership");
        if tasks.closed {
            return V8CodeModeTurnWorker { shutdown_tx: None };
        }
        let worker = tokio::spawn(async move {
            loop {
                let next_message = tokio::select! {
                    _ = &mut shutdown_rx => break,
                    _ = shutdown.cancelled() => break,
                    message = turn_message_rx.recv() => message.ok(),
                };
                let Some(next_message) = next_message else {
                    break;
                };
                match next_message {
                    TurnMessage::ToolCall(invocation, cancellation) => {
                        let host = Arc::clone(&host);
                        let inner = Arc::clone(&inner);
                        let owner = Arc::clone(&inner);
                        let mut tasks = owner.legacy_tasks.lock().expect("legacy exec task ownership");
                        if tasks.closed {
                            continue;
                        }
                        tasks.track(tokio::spawn(async move {
                            let cell_id = invocation.cell_id.clone();
                            let runtime_tool_call_id = invocation.runtime_tool_call_id.clone();
                            if !inner.sessions.lock().await.contains_key(&cell_id) {
                                return Ok(());
                            }
                            if cancellation.is_cancelled() {
                                return Ok(());
                            }
                            let response = host
                                .invoke_tool(invocation, Box::pin(cancellation.cancelled_owned()))
                                .await;
                            let runtime_tx = inner
                                .sessions
                                .lock()
                                .await
                                .get(&cell_id)
                                .map(|handle| handle.runtime_tx.clone());
                            let Some(runtime_tx) = runtime_tx else {
                                return Ok(());
                            };
                            let command = match response {
                                Ok(result) => RuntimeCommand::ToolResponse {
                                    id: runtime_tool_call_id,
                                    result,
                                },
                                Err(error_text) => RuntimeCommand::ToolError {
                                    id: runtime_tool_call_id,
                                    error_text,
                                },
                            };
                            let _ = runtime_tx.send(command);
                            Ok(())
                        }));
                    }
                }
            }
            Ok(())
        });
        tasks.track(worker);

        V8CodeModeTurnWorker {
            shutdown_tx: Some(shutdown_tx),
        }
    }
}

impl Default for CodeModeService {
    fn default() -> Self {
        Self::new()
    }
}

impl CodeModeRuntimeService for CodeModeService {
    fn publish_ready_for_origin<'a>(
        &'a self, turn_id: &'a str, call_id: &'a str,
    ) -> CodeModeBoxResultFuture<'a, ()> {
        Box::pin(async move { self.inner.background.lock().await.publish_ready_for_origin(turn_id, call_id) })
    }

    // The registry lock must stay held across the origin join so a concurrent
    // shutdown/reap cannot observe the cell mid-cancellation.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "cancelling an origin must hold the registry lock so shutdown cannot race the in-flight join"
    )]
    fn cancel_origin<'a>(
        &'a self, turn_id: &'a str, call_id: &'a str,
    ) -> CodeModeBoxResultFuture<'a, ()> {
        Box::pin(async move { self.inner.background.lock().await.cancel_origin(turn_id, call_id).await })
    }
    fn execute_background(
        &self, request: ExecuteRequest, cancellation: CodeModeBoxFuture<'static, ()>,
        host: Arc<dyn CodeModeTurnHost>,
    ) -> crate::CodeModeExecutionFuture<'_> {
        Box::pin(async move {
            // Destroy short-circuits: tear the named session down and report a
            // terminal result without running any source.
            if request.destroy {
                let Some(session_id) = request.v8_session.clone() else {
                    return Err(crate::CodeModeExecutionError::Admission(
                        "exec `destroy` requires a `v8_session` id".to_string(),
                    ));
                };
                if !request.source.trim().is_empty() {
                    return Err(crate::CodeModeExecutionError::Admission(
                        "exec `destroy` must not include code; omit `code` when destroying a session".to_string(),
                    ));
                }
                let cell_id = request.cell_id.clone();
                // Remove the session from the registry under the lock, then join
                // its thread with the lock released so destroy never freezes
                // other sessions or shutdown.
                let teardown = self
                    .inner
                    .background
                    .lock()
                    .await
                    .destroy_persistent_session(&session_id);
                let destroyed = teardown.is_some();
                if let Some(teardown) = teardown {
                    teardown.finish().await;
                }
                let message = if destroyed {
                    format!("v8 session `{session_id}` destroyed")
                } else {
                    format!("v8 session `{session_id}` not found")
                };
                return Ok(RuntimeResponse::Result {
                    cell_id,
                    content_items: Vec::new(),
                    error_text: Some(message),
                });
            }
            match request.v8_session.clone() {
                Some(session_id) => {
                    crate::background::execute_persistent(
                        &self.inner.background,
                        request,
                        session_id,
                        cancellation,
                        host,
                    )
                    .await
                }
                None => {
                    crate::background::execute(&self.inner.background, request, cancellation, host)
                        .await
                }
            }
        })
    }

    fn publish_ready<'a>(&'a self, cell_id: &'a str) -> CodeModeBoxResultFuture<'a, ()> {
        Box::pin(async move { self.inner.background.lock().await.publish_ready(cell_id) })
    }

    fn cancel<'a>(&'a self, cell_id: &'a str) -> CodeModeBoxResultFuture<'a, bool> {
        Box::pin(async move { Ok(self.inner.background.lock().await.cancel(cell_id)) })
    }

    // Shutdown must serialize legacy-task joins against the shared registry:
    // the registry lock is held across `background.shutdown()`, and each legacy
    // task slot is held across its join so a second shutdown cannot re-join the
    // same handle. The join closures use `try_lock` on the registry to avoid
    // deadlocking with this path.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "shutdown serializes registry and legacy-task joins; join closures use try_lock to avoid deadlock"
    )]
    fn shutdown(&self) -> CodeModeBoxResultFuture<'_, ()> {
        Box::pin(async move {
            let tasks = {
                let mut tasks = self.inner.legacy_tasks.lock()
                    .map_err(|_| "exec legacy task ownership lock poisoned".to_string())?;
                tasks.closed = true;
                self.inner.legacy_shutdown.cancel();
                tasks.reap();
                tasks.tasks.clone()
            };
            let background_result = self.inner.background.lock().await.shutdown().await;
            for task in tasks {
                let mut task = task.lock().await;
                if let Some(join) = task.as_mut() {
                    let result = join.await.map_err(|error| format!("legacy exec task failed: {error}"))
                        .and_then(|result| result);
                    *task = None;
                    if let Err(error) = result { *self.inner.legacy_error.lock().await = Some(error); }
                }
            }
            let reaped_error = {
                let mut tasks = self.inner.legacy_tasks.lock()
                    .map_err(|_| "exec legacy task ownership lock poisoned".to_string())?;
                tasks.reap();
                tasks.error.clone()
            };
            if let Some(error) = reaped_error { *self.inner.legacy_error.lock().await = Some(error); }
            background_result?;
            match self.inner.legacy_error.lock().await.as_ref() {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        })
    }
    fn allocate_cell_id(&self) -> String {
        CodeModeService::allocate_cell_id(self)
    }

    fn execute(
        &self,
        request: ExecuteRequest,
        cancellation: CodeModeBoxFuture<'static, ()>,
    ) -> CodeModeBoxResultFuture<'_, RuntimeResponse> {
        Box::pin(async move { self.execute_cancellable(request, cancellation).await })
    }

    fn wait(&self, request: WaitRequest) -> CodeModeBoxResultFuture<'_, WaitOutcome> {
        Box::pin(async move { CodeModeService::wait(self, request).await })
    }

    fn start_turn_worker(
        &self,
        host: Arc<dyn CodeModeTurnHost>,
    ) -> Box<dyn CodeModeTurnWorkerTrait> {
        Box::new(CodeModeService::start_turn_worker(self, host))
    }
}

#[derive(Default)]
pub struct V8CodeModeRuntimeFactory;

impl crate::CodeModeRuntimeFactory for V8CodeModeRuntimeFactory {
    fn create_service(&self) -> Arc<dyn CodeModeRuntimeService> {
        Arc::new(CodeModeService::new())
    }
}

pub struct V8CodeModeTurnWorker {
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl CodeModeTurnWorkerTrait for V8CodeModeTurnWorker {}

impl Drop for V8CodeModeTurnWorker {
    fn drop(&mut self) {
        if let Some(shutdown_tx) = self.shutdown_tx.take() {
            let _ = shutdown_tx.send(());
        }
    }
}

enum SessionControlCommand {
    Poll {
        yield_time_ms: u64,
        response_tx: oneshot::Sender<RuntimeResponse>,
    },
    PollToPending {
        response_tx: oneshot::Sender<ExecuteToPendingOutcome>,
    },
    Terminate {
        response_tx: oneshot::Sender<RuntimeResponse>,
    },
}

enum SessionResponseSender {
    Runtime(oneshot::Sender<RuntimeResponse>),
    ExecuteToPending(oneshot::Sender<ExecuteToPendingOutcome>),
}

struct PendingResult {
    content_items: Vec<FunctionCallOutputContentItem>,
    error_text: Option<String>,
}

struct SessionControlContext {
    cell_id: String,
    runtime_tx: std::sync::mpsc::Sender<RuntimeCommand>,
    runtime_control_tx: std::sync::mpsc::Sender<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
    runtime_terminate_handle: v8::IsolateHandle,
    cancellation: CodeModeBoxFuture<'static, ()>,
    cell_cancellation: tokio_util::sync::CancellationToken,
}

fn missing_cell_response(cell_id: String) -> RuntimeResponse {
    RuntimeResponse::Result {
        error_text: Some(format!("exec cell {cell_id} not found")),
        cell_id,
        content_items: Vec::new(),
    }
}

fn pending_result_response(cell_id: &str, result: PendingResult) -> RuntimeResponse {
    RuntimeResponse::Result {
        cell_id: cell_id.to_string(),
        content_items: result.content_items,
        error_text: result.error_text,
    }
}

fn send_terminal_response(response_tx: SessionResponseSender, response: RuntimeResponse) {
    match response_tx {
        SessionResponseSender::Runtime(response_tx) => {
            let _ = response_tx.send(response);
        }
        SessionResponseSender::ExecuteToPending(response_tx) => {
            let _ = response_tx.send(ExecuteToPendingOutcome::Completed(response));
        }
    }
}

fn send_or_buffer_result(
    cell_id: &str,
    result: PendingResult,
    response_tx: &mut Option<SessionResponseSender>,
    pending_result: &mut Option<PendingResult>,
) -> bool {
    if let Some(response_tx) = response_tx.take() {
        let response = pending_result_response(cell_id, result);
        send_terminal_response(response_tx, response);
        return true;
    }

    *pending_result = Some(result);
    false
}

fn send_yield_response(
    cell_id: &str,
    content_items: &mut Vec<FunctionCallOutputContentItem>,
    response_tx: &mut Option<SessionResponseSender>,
) {
    let Some(current_response_tx) = response_tx.take() else {
        return;
    };
    match current_response_tx {
        SessionResponseSender::Runtime(response_tx) => {
            let _ = response_tx.send(RuntimeResponse::Yielded {
                cell_id: cell_id.to_string(),
                content_items: std::mem::take(content_items),
            });
        }
        SessionResponseSender::ExecuteToPending(execute_to_pending_tx) => {
            *response_tx = Some(SessionResponseSender::ExecuteToPending(
                execute_to_pending_tx,
            ));
        }
    }
}

async fn run_session_control(
    inner: Arc<Inner>,
    context: SessionControlContext,
    mut event_rx: mpsc::UnboundedReceiver<RuntimeEvent>,
    mut control_rx: mpsc::UnboundedReceiver<SessionControlCommand>,
    initial_response_tx: SessionResponseSender,
    initial_yield_time_ms: Option<u64>,
) {
    let SessionControlContext {
        cell_id,
        runtime_tx,
        runtime_control_tx,
        pending_mode,
        runtime_terminate_handle,
        mut cancellation,
        cell_cancellation,
    } = context;
    let mut content_items = Vec::new();
    let mut pending_tool_call_ids = Vec::new();
    let mut pending_result: Option<PendingResult> = None;
    let mut response_tx = Some(initial_response_tx);
    let mut termination_requested = false;
    let mut runtime_closed = false;
    let mut yield_timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;

    loop {
        tokio::select! {
            _ = &mut cancellation, if !termination_requested => {
                cell_cancellation.cancel();
                termination_requested = true;
                yield_timer = None;
                let _ = runtime_tx.send(RuntimeCommand::Terminate);
                terminate_paused_runtime(&runtime_control_tx, pending_mode);
                let _ = runtime_terminate_handle.terminate_execution();
                if runtime_closed {
                    if let Some(response_tx) = response_tx.take() {
                        send_terminal_response(response_tx, RuntimeResponse::Terminated {
                            cell_id: cell_id.clone(),
                            content_items: std::mem::take(&mut content_items),
                        });
                    }
                    break;
                }
            }
            maybe_event = async {
                if runtime_closed {
                    std::future::pending::<Option<RuntimeEvent>>().await
                } else {
                    event_rx.recv().await
                }
            } => {
                let Some(event) = maybe_event else {
                    runtime_closed = true;
                    if termination_requested {
                        if let Some(response_tx) = response_tx.take() {
                            let response = RuntimeResponse::Terminated {
                                cell_id: cell_id.clone(),
                                content_items: std::mem::take(&mut content_items),
                            };
                            send_terminal_response(response_tx, response);
                        }
                        break;
                    }
                    if pending_result.is_none() {
                        let result = PendingResult {
                            content_items: std::mem::take(&mut content_items),
                            error_text: Some("exec runtime ended unexpectedly".to_string()),
                        };
                        if send_or_buffer_result(
                            &cell_id,
                            result,
                            &mut response_tx,
                            &mut pending_result,
                        ) {
                            break;
                        }
                    }
                    continue;
                };
                match event {
                    RuntimeEvent::Started => {
                        yield_timer = initial_yield_time_ms.filter(|_| !termination_requested).map(|initial_yield_time_ms| {
                            Box::pin(tokio::time::sleep(Duration::from_millis(initial_yield_time_ms)))
                        });
                    }
                    RuntimeEvent::Pending => {
                        if let Some(current_response_tx) = response_tx.take() {
                            match current_response_tx {
                                SessionResponseSender::Runtime(runtime_response_tx) => {
                                    response_tx =
                                        Some(SessionResponseSender::Runtime(runtime_response_tx));
                                }
                                SessionResponseSender::ExecuteToPending(response_tx) => {
                                    let _ = response_tx.send(ExecuteToPendingOutcome::Pending {
                                        cell_id: cell_id.clone(),
                                        content_items: std::mem::take(&mut content_items),
                                        pending_tool_call_ids: std::mem::take(
                                            &mut pending_tool_call_ids,
                                        ),
                                    });
                                }
                            }
                        }
                    }
                    RuntimeEvent::ContentItem(item) => {
                        content_items.push(item);
                    }
                    RuntimeEvent::YieldRequested => {
                        yield_timer = None;
                        if !termination_requested {
                            send_yield_response(&cell_id, &mut content_items, &mut response_tx);
                        }
                    }
                    RuntimeEvent::ToolCall {
                        id,
                        name,
                        kind,
                        input,
                    } => {
                        if pending_mode == PendingRuntimeMode::PauseUntilResumed {
                            pending_tool_call_ids.push(id.clone());
                        }
                        let tool_call = CodeModeNestedToolCall {
                            cell_id: cell_id.clone(),
                            runtime_tool_call_id: id,
                            tool_name: name,
                            tool_kind: kind,
                            input,
                        };
                        let _ = inner
                            .turn_message_tx
                            .send(TurnMessage::ToolCall(tool_call, cell_cancellation.clone()))
                            .await;
                    }
                    RuntimeEvent::Result { error_text } => {
                        yield_timer = None;
                        if termination_requested {
                            if let Some(response_tx) = response_tx.take() {
                                let response = RuntimeResponse::Terminated {
                                    cell_id: cell_id.clone(),
                                    content_items: std::mem::take(&mut content_items),
                                };
                                send_terminal_response(response_tx, response);
                            }
                            break;
                        }
                        let result = PendingResult {
                            content_items: std::mem::take(&mut content_items),
                            error_text,
                        };
                        if send_or_buffer_result(
                            &cell_id,
                            result,
                            &mut response_tx,
                            &mut pending_result,
                        ) {
                            break;
                        }
                    }
                }
            }
            maybe_command = control_rx.recv() => {
                let Some(command) = maybe_command else {
                    break;
                };
                match command {
                    SessionControlCommand::Poll {
                        yield_time_ms,
                        response_tx: next_response_tx,
                    } => {
                        if let Some(result) = pending_result.take() {
                            let _ = next_response_tx.send(pending_result_response(&cell_id, result));
                            break;
                        }
                        response_tx = Some(SessionResponseSender::Runtime(next_response_tx));
                        if !termination_requested {
                            yield_timer = Some(Box::pin(tokio::time::sleep(Duration::from_millis(yield_time_ms))));
                            resume_paused_runtime(&runtime_control_tx, pending_mode);
                        }
                    }
                    SessionControlCommand::PollToPending {
                        response_tx: next_response_tx,
                    } => {
                        if let Some(result) = pending_result.take() {
                            let response = pending_result_response(&cell_id, result);
                            let _ = next_response_tx
                                .send(ExecuteToPendingOutcome::Completed(response));
                            break;
                        }
                        response_tx =
                            Some(SessionResponseSender::ExecuteToPending(next_response_tx));
                        yield_timer = None;
                        if !termination_requested {
                            resume_paused_runtime(&runtime_control_tx, pending_mode);
                        }
                    }
                    SessionControlCommand::Terminate { response_tx: next_response_tx } => {
                        cell_cancellation.cancel();
                        if let Some(result) = pending_result.take() {
                            let _ = next_response_tx.send(pending_result_response(&cell_id, result));
                            break;
                        }

                        response_tx = Some(SessionResponseSender::Runtime(next_response_tx));
                        termination_requested = true;
                        yield_timer = None;
                        let _ = runtime_tx.send(RuntimeCommand::Terminate);
                        terminate_paused_runtime(&runtime_control_tx, pending_mode);
                        let _ = runtime_terminate_handle.terminate_execution();
                        if runtime_closed {
                            if let Some(response_tx) = response_tx.take() {
                                let response = RuntimeResponse::Terminated {
                                    cell_id: cell_id.clone(),
                                    content_items: std::mem::take(&mut content_items),
                                };
                                send_terminal_response(response_tx, response);
                            }
                            break;
                        } else {
                            continue;
                        }
                    }
                }
            }
            _ = async {
                if let Some(yield_timer) = yield_timer.as_mut() {
                    yield_timer.await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                yield_timer = None;
                send_yield_response(&cell_id, &mut content_items, &mut response_tx);
            }
        }
    }

    let _ = runtime_tx.send(RuntimeCommand::Terminate);
    if termination_requested {
        cell_cancellation.cancel();
    }
    terminate_paused_runtime(&runtime_control_tx, pending_mode);
    inner.sessions.lock().await.remove(&cell_id);
}

fn resume_paused_runtime(
    runtime_control_tx: &std::sync::mpsc::Sender<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
) {
    if pending_mode == PendingRuntimeMode::PauseUntilResumed {
        let _ = runtime_control_tx.send(RuntimeControlCommand::Resume);
    }
}

fn terminate_paused_runtime(
    runtime_control_tx: &std::sync::mpsc::Sender<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
) {
    if pending_mode == PendingRuntimeMode::PauseUntilResumed {
        let _ = runtime_control_tx.send(RuntimeControlCommand::Terminate);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use pretty_assertions::assert_eq;
    use protocol::ToolName;
    use tokio::sync::Mutex;
    use tokio::sync::mpsc;
    use tokio::sync::oneshot;

    use super::CodeModeService;
    use super::Inner;
    use super::PendingRuntimeMode;
    use super::RuntimeCommand;
    use super::SessionControlCommand;
    use super::SessionControlContext;
    use super::SessionResponseSender;
    use super::WaitToPendingOutcome;
    use super::WaitToPendingRequest;
    use super::run_session_control;
    use crate::CodeModeToolKind;
    use crate::ExecuteRequest;
    use crate::FunctionCallOutputContentItem;
    use crate::RuntimeResponse;
    use crate::ToolDefinition;
    use crate::WaitOutcome;
    use crate::WaitRequest;
    use crate::runtime::ExecuteToPendingOutcome;
    use crate::runtime::RuntimeEvent;
    use crate::runtime::spawn_runtime;

    #[tokio::test]
    async fn legacy_reap_consumes_success_and_failure_join_results() {
        let mut tasks = super::LegacyTasks::default();
        tasks.track(tokio::spawn(async { Ok(()) }));
        tasks.track(tokio::spawn(async { Err("legacy failure".to_string()) }));
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                tasks.reap();
                if tasks.tasks.is_empty() { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(tasks.error.as_deref(), Some("legacy failure"));
        tasks.reap();
        assert_eq!(tasks.error.as_deref(), Some("legacy failure"));
    }

    fn execute_request(source: &str) -> ExecuteRequest {
        ExecuteRequest {
            cell_id: "1".to_string(),
            tool_call_id: "call_1".to_string(),
            enabled_tools: Vec::new(),
            source: source.to_string(),
            v8_session: None,
            destroy: false,
            yield_time_ms: Some(1),
            max_output_tokens: None,
        }
    }

    fn test_inner() -> Arc<Inner> {
        let (turn_message_tx, turn_message_rx) = async_channel::unbounded();
        Arc::new(Inner {
            legacy_tasks: std::sync::Mutex::new(super::LegacyTasks::default()),
            legacy_shutdown: tokio_util::sync::CancellationToken::new(),
            legacy_error: Mutex::new(None),
            background: Arc::new(Mutex::new(crate::background::BackgroundCells::default())),
            sessions: Mutex::new(HashMap::new()),
            turn_message_tx,
            turn_message_rx,
        })
    }

    struct RecordingHost {
        calls: mpsc::UnboundedSender<String>,
    }

    impl crate::CodeModeTurnHost for RecordingHost {
        fn invoke_tool(
            &self,
            invocation: crate::CodeModeNestedToolCall,
            _cancellation: crate::CodeModeBoxFuture<'static, ()>,
        ) -> crate::CodeModeBoxResultFuture<'_, serde_json::Value> {
            Box::pin(async move {
                self.calls
                    .send(invocation.cell_id)
                    .expect("record invocation");
                Ok(serde_json::json!("fresh result"))
            })
        }

        fn notify(
            &self,
            _call_id: String,
            _cell_id: String,
            _text: String,
        ) -> crate::CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }

    fn echo_request(cell_id: &str) -> ExecuteRequest {
        ExecuteRequest {
            cell_id: cell_id.to_string(),
            enabled_tools: vec![ToolDefinition {
                name: "echo".to_string(),
                tool_name: ToolName::plain("echo"),
                description: String::new(),
                kind: CodeModeToolKind::Function,
                input_schema: None,
                output_schema: None,
            }],
            ..execute_request(r#"text(await tools.echo({}));"#)
        }
    }

    async fn await_no_sessions(service: &CodeModeService) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !service.inner.sessions.lock().await.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("cancelled or completed cell must be removed without a wait call");
    }

    #[tokio::test]
    async fn cancellation_after_yield_removes_session_without_wait() {
        let service = CodeModeService::new();
        let cancellation = tokio_util::sync::CancellationToken::new();
        let response = service
            .execute_cancellable(
                execute_request("await new Promise(() => {});"),
                Box::pin(cancellation.clone().cancelled_owned()),
            )
            .await
            .expect("execute");
        assert!(matches!(response, RuntimeResponse::Yielded { .. }));
        assert!(service.inner.sessions.lock().await.contains_key("1"));

        cancellation.cancel();
        await_no_sessions(&service).await;
    }

    #[tokio::test]
    async fn output_event_backlog_does_not_starve_short_yield_or_termination() {
        let service = CodeModeService::new();
        // Cap both time and event count so a failed fairness regression cannot
        // flood the test process indefinitely. The unresolved promise keeps
        // the cell live even when the output producer reaches its cap.
        let response = tokio::time::timeout(
            Duration::from_secs(2),
            service.execute(execute_request(
                r#"
const deadline = Date.now() + 3000;
for (let i = 0; i < 50000 && Date.now() < deadline; i++) {
  text("x");
}
await new Promise(() => {});
"#,
            )),
        )
        .await
        .expect("short yield must not starve behind output events")
        .expect("execute output producer");
        let RuntimeResponse::Yielded { content_items, .. } = response else {
            panic!("output producer must yield");
        };
        assert!(content_items.len() <= 50000);
        drop(content_items);

        let response = tokio::time::timeout(
            Duration::from_secs(2),
            service.wait(WaitRequest {
                cell_id: "1".to_string(),
                yield_time_ms: 1,
                terminate: true,
            }),
        )
        .await
        .expect("termination must not starve behind output events")
        .expect("terminate output producer");
        assert!(matches!(
            response,
            WaitOutcome::LiveCell(RuntimeResponse::Terminated { .. })
        ));
        await_no_sessions(&service).await;
    }

    #[tokio::test]
    async fn cancelled_queued_nested_call_does_not_reach_next_turn_host() {
        let service = CodeModeService::new();
        let cancellation = tokio_util::sync::CancellationToken::new();
        let response = service
            .execute_cancellable(
                echo_request("cancelled"),
                Box::pin(cancellation.clone().cancelled_owned()),
            )
            .await
            .expect("execute");
        assert!(matches!(response, RuntimeResponse::Yielded { .. }));
        // No worker exists yet: prove that a real V8 nested invocation is queued.
        tokio::time::timeout(Duration::from_secs(5), async {
            while service.inner.turn_message_rx.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("nested invocation must enter the queue");
        cancellation.cancel();
        await_no_sessions(&service).await;

        let (calls, mut received_calls) = mpsc::unbounded_channel();
        let _worker = service.start_turn_worker(Arc::new(RecordingHost { calls }));
        let response = tokio::time::timeout(
            Duration::from_secs(5),
            service.execute(ExecuteRequest {
                yield_time_ms: Some(4_000),
                ..echo_request("fresh")
            }),
        )
        .await
        .expect("fresh cell must complete")
        .expect("fresh execution");
        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "fresh".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "fresh result".to_string(),
                }],
                error_text: None,
            }
        );
        assert_eq!(received_calls.recv().await.as_deref(), Some("fresh"));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), received_calls.recv())
                .await
                .is_err(),
            "cancelled queued invocation must never reach the new host"
        );
        await_no_sessions(&service).await;
    }

    #[tokio::test]
    async fn cancellation_after_natural_completion_keeps_service_usable() {
        let service = CodeModeService::new();
        let cancellation = tokio_util::sync::CancellationToken::new();
        let response = service
            .execute_cancellable(
                ExecuteRequest {
                    yield_time_ms: Some(4_000),
                    ..execute_request(r#"text("done");"#)
                },
                Box::pin(cancellation.clone().cancelled_owned()),
            )
            .await
            .expect("natural completion");
        assert!(matches!(
            response,
            RuntimeResponse::Result {
                error_text: None,
                ..
            }
        ));
        cancellation.cancel();
        await_no_sessions(&service).await;
        let response = service
            .execute(ExecuteRequest {
                cell_id: "fresh".to_string(),
                yield_time_ms: Some(4_000),
                ..execute_request(r#"text("still usable");"#)
            })
            .await
            .expect("execute after late cancellation");
        assert!(matches!(
            response,
            RuntimeResponse::Result {
                error_text: None,
                ..
            }
        ));
        await_no_sessions(&service).await;
    }

    #[tokio::test]
    async fn cancellation_racing_nested_result_completion_cleans_up_session() {
        let service = CodeModeService::new();
        let cancellation = tokio_util::sync::CancellationToken::new();
        let (calls, mut received_calls) = mpsc::unbounded_channel();
        let _worker = service.start_turn_worker(Arc::new(RecordingHost { calls }));
        let execute = service.execute_cancellable(
            ExecuteRequest {
                yield_time_ms: Some(4_000),
                ..echo_request("racing")
            },
            Box::pin(cancellation.clone().cancelled_owned()),
        );
        // The host reports the call immediately before returning its result.
        // Cancellation and V8's completion can therefore become ready together.
        let cancel = async {
            assert_eq!(received_calls.recv().await.as_deref(), Some("racing"));
            cancellation.cancel();
        };
        let (response, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(execute, cancel)
        })
        .await
        .expect("completion/cancellation race must settle");
        assert!(matches!(
            response.expect("race response"),
            RuntimeResponse::Result {
                error_text: None,
                ..
            } | RuntimeResponse::Terminated { .. }
        ));
        await_no_sessions(&service).await;
        let response = service
            .execute(ExecuteRequest {
                cell_id: "after-race".to_string(),
                yield_time_ms: Some(4_000),
                ..execute_request(r#"text("alive");"#)
            })
            .await
            .expect("service remains usable after race");
        assert!(matches!(
            response,
            RuntimeResponse::Result {
                error_text: None,
                ..
            }
        ));
        await_no_sessions(&service).await;
    }

    #[tokio::test]
    async fn synchronous_exit_returns_successfully() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"text("before"); exit(); text("after");"#.to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "before".to_string(),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn execute_to_pending_returns_completed_for_synchronous_results() {
        let service = CodeModeService::new();

        let response = service
            .execute_to_pending(ExecuteRequest {
                source: r#"text("done");"#.to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            ExecuteToPendingOutcome::Completed(RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "done".to_string(),
                }],
                error_text: None,
            })
        );
    }

    #[tokio::test]
    async fn execute_to_pending_returns_once_the_runtime_is_quiescent() {
        let service = CodeModeService::new();

        let response = tokio::time::timeout(
            Duration::from_secs(1),
            service.execute_to_pending(ExecuteRequest {
                source: r#"text("before"); await new Promise(() => {});"#.to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            }),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(
            response,
            ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "before".to_string(),
                }],
                pending_tool_call_ids: Vec::new(),
            }
        );

        let termination = service
            .wait(WaitRequest {
                cell_id: "1".to_string(),
                yield_time_ms: 1,
                terminate: true,
            })
            .await
            .unwrap();

        assert_eq!(
            termination,
            WaitOutcome::LiveCell(RuntimeResponse::Terminated {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
            })
        );
    }

    #[tokio::test]
    async fn execute_to_pending_identifies_tool_calls_in_paused_frontier() {
        let service = CodeModeService::new();

        let response = service
            .execute_to_pending(ExecuteRequest {
                enabled_tools: vec![ToolDefinition {
                    name: "echo".to_string(),
                    tool_name: ToolName::plain("echo"),
                    description: String::new(),
                    kind: CodeModeToolKind::Function,
                    input_schema: None,
                    output_schema: None,
                }],
                source: r#"
await Promise.all([
  tools.echo({ value: "first" }),
  tools.echo({ value: "second" }),
]);
"#
                .to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                pending_tool_call_ids: vec!["tool-1".to_string(), "tool-2".to_string()],
            }
        );

        let termination = service
            .wait(WaitRequest {
                cell_id: "1".to_string(),
                yield_time_ms: 1,
                terminate: true,
            })
            .await
            .unwrap();

        assert_eq!(
            termination,
            WaitOutcome::LiveCell(RuntimeResponse::Terminated {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
            })
        );
    }

    #[tokio::test]
    async fn execute_to_pending_excludes_delayed_timeout_tool_calls_until_wait() {
        let service = CodeModeService::new();

        let initial_response = service
            .execute_to_pending(ExecuteRequest {
                enabled_tools: vec![ToolDefinition {
                    name: "echo".to_string(),
                    tool_name: ToolName::plain("echo"),
                    description: String::new(),
                    kind: CodeModeToolKind::Function,
                    input_schema: None,
                    output_schema: None,
                }],
                source: r#"
setTimeout(() => {
  tools.echo({ value: "delayed" });
}, 1000);
await Promise.all([
  tools.echo({ value: "second" }),
  tools.echo({ value: "third" }),
]);
"#
                .to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            initial_response,
            ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                pending_tool_call_ids: vec!["tool-1".to_string(), "tool-2".to_string()],
            }
        );

        let runtime_tx = service
            .inner
            .sessions
            .lock()
            .await
            .get("1")
            .unwrap()
            .runtime_tx
            .clone();
        runtime_tx
            .send(RuntimeCommand::TimeoutFired { id: 1 })
            .unwrap();

        let resumed_response = tokio::time::timeout(
            Duration::from_secs(1),
            service.wait_to_pending(WaitToPendingRequest {
                cell_id: "1".to_string(),
            }),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(
            resumed_response,
            WaitToPendingOutcome::LiveCell(ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                pending_tool_call_ids: vec!["tool-3".to_string()],
            })
        );

        let termination = service
            .wait(WaitRequest {
                cell_id: "1".to_string(),
                yield_time_ms: 1,
                terminate: true,
            })
            .await
            .unwrap();

        assert_eq!(
            termination,
            WaitOutcome::LiveCell(RuntimeResponse::Terminated {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
            })
        );
    }

    #[tokio::test]
    async fn wait_to_pending_returns_after_resumed_runtime_becomes_quiescent_again() {
        let service = CodeModeService::new();

        let initial_response = service
            .execute_to_pending(ExecuteRequest {
                source: r#"
await new Promise((resolve) => setTimeout(resolve, 60_000));
text("after");
await new Promise(() => {});
"#
                .to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            initial_response,
            ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                pending_tool_call_ids: Vec::new(),
            }
        );

        let runtime_tx = service
            .inner
            .sessions
            .lock()
            .await
            .get("1")
            .unwrap()
            .runtime_tx
            .clone();
        runtime_tx
            .send(RuntimeCommand::TimeoutFired { id: 1 })
            .unwrap();

        let resumed_response = tokio::time::timeout(
            Duration::from_secs(1),
            service.wait_to_pending(WaitToPendingRequest {
                cell_id: "1".to_string(),
            }),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(
            resumed_response,
            WaitToPendingOutcome::LiveCell(ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "after".to_string(),
                }],
                pending_tool_call_ids: Vec::new(),
            })
        );

        let termination = service
            .wait(WaitRequest {
                cell_id: "1".to_string(),
                yield_time_ms: 1,
                terminate: true,
            })
            .await
            .unwrap();

        assert_eq!(
            termination,
            WaitOutcome::LiveCell(RuntimeResponse::Terminated {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
            })
        );
    }

    #[tokio::test]
    async fn wait_to_pending_returns_completed_after_resumed_runtime_finishes() {
        let service = CodeModeService::new();

        let initial_response = service
            .execute_to_pending(ExecuteRequest {
                source: r#"
await new Promise((resolve) => setTimeout(resolve, 60_000));
text("done");
"#
                .to_string(),
                yield_time_ms: Some(60_000),
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            initial_response,
            ExecuteToPendingOutcome::Pending {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                pending_tool_call_ids: Vec::new(),
            }
        );

        let runtime_tx = service
            .inner
            .sessions
            .lock()
            .await
            .get("1")
            .unwrap()
            .runtime_tx
            .clone();
        runtime_tx
            .send(RuntimeCommand::TimeoutFired { id: 1 })
            .unwrap();

        let resumed_response = tokio::time::timeout(
            Duration::from_secs(1),
            service.wait_to_pending(WaitToPendingRequest {
                cell_id: "1".to_string(),
            }),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(
            resumed_response,
            WaitToPendingOutcome::LiveCell(ExecuteToPendingOutcome::Completed(
                RuntimeResponse::Result {
                    cell_id: "1".to_string(),
                    content_items: vec![FunctionCallOutputContentItem::InputText {
                        text: "done".to_string(),
                    }],
                    error_text: None,
                }
            ))
        );
    }

    #[tokio::test]
    async fn v8_console_is_not_exposed_on_global_this() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"text(String(Object.hasOwn(globalThis, "console")));"#.to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "false".to_string(),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn date_locale_string_formats_with_icu_data() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
const value = new Date("2025-01-02T03:04:05Z")
  .toLocaleString("fr-FR", {
    weekday: "long",
    month: "long",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
    timeZone: "UTC",
  });
text(value);
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "jeudi 2 janvier \u{e0} 03:04:05".to_string(),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn intl_date_time_format_formats_with_icu_data() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
const formatter = new Intl.DateTimeFormat("fr-FR", {
  weekday: "long",
  month: "long",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hour12: false,
  timeZone: "UTC",
});
text(formatter.format(new Date("2025-01-02T03:04:05Z")));
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputText {
                    text: "jeudi 2 janvier \u{e0} 03:04:05".to_string(),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn output_helpers_return_undefined() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
const returnsUndefined = [
  text("first"),
  image("https://example.com/image.jpg"),
  notify("ping"),
].map((value) => value === undefined);
text(JSON.stringify(returnsUndefined));
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![
                    FunctionCallOutputContentItem::InputText {
                        text: "first".to_string(),
                    },
                    FunctionCallOutputContentItem::InputImage {
                        image_url: "https://example.com/image.jpg".to_string(),
                        detail: Some(crate::DEFAULT_IMAGE_DETAIL),
                    },
                    FunctionCallOutputContentItem::InputText {
                        text: "ping".to_string(),
                    },
                    FunctionCallOutputContentItem::InputText {
                        text: "[true,true,true]".to_string(),
                    },
                ],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn image_helper_accepts_raw_mcp_image_block_with_original_detail() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
image({
  type: "image",
  data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
  mimeType: "image/png",
  _meta: { "codex/imageDetail": "original" },
});
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==".to_string(),
                    detail: Some(crate::ImageDetail::Original),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn image_helper_second_arg_overrides_explicit_object_detail() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
image(
  {
    image_url: "https://example.com/image.jpg",
    detail: "low",
  },
  "original",
);
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputImage {
                    image_url: "https://example.com/image.jpg".to_string(),
                    detail: Some(crate::ImageDetail::Original),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn image_helper_second_arg_overrides_raw_mcp_image_detail() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
image(
  {
    type: "image",
    data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
    mimeType: "image/png",
    _meta: { "codex/imageDetail": "original" },
  },
  "low",
);
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: vec![FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==".to_string(),
                    detail: Some(crate::ImageDetail::Low),
                }],
                error_text: None,
            }
        );
    }

    #[tokio::test]
    async fn image_helper_rejects_raw_mcp_result_container() {
        let service = CodeModeService::new();

        let response = service
            .execute(ExecuteRequest {
                source: r#"
image({
  content: [
    {
      type: "image",
      data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
      mimeType: "image/png",
      _meta: { "codex/imageDetail": "original" },
    },
  ],
  isError: false,
});
"#
                .to_string(),
                yield_time_ms: None,
                ..execute_request("")
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            RuntimeResponse::Result {
                cell_id: "1".to_string(),
                content_items: Vec::new(),
                error_text: Some(
                    "image expects a non-empty image URL string, an object with image_url and optional detail, or a raw MCP image block".to_string(),
                ),
            }
        );
    }

    #[tokio::test]
    async fn wait_reports_missing_cell_separately_from_runtime_results() {
        let service = CodeModeService::new();

        let response = service
            .wait(WaitRequest {
                cell_id: "missing".to_string(),
                yield_time_ms: 1,
                terminate: false,
            })
            .await
            .unwrap();

        assert_eq!(
            response,
            WaitOutcome::MissingCell(RuntimeResponse::Result {
                cell_id: "missing".to_string(),
                content_items: Vec::new(),
                error_text: Some("exec cell missing not found".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn terminate_waits_for_runtime_shutdown_before_responding() {
        let inner = test_inner();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (initial_response_tx, initial_response_rx) = oneshot::channel();
        let (runtime_event_tx, _runtime_event_rx) = mpsc::unbounded_channel();
        let (runtime_tx, runtime_control_tx, runtime_terminate_handle) = spawn_runtime(
            ExecuteRequest {
                source: "await new Promise(() => {})".to_string(),
                yield_time_ms: None,
                ..execute_request("")
            },
            runtime_event_tx,
            PendingRuntimeMode::Continue,
        )
        .unwrap();

        tokio::spawn(run_session_control(
            inner,
            SessionControlContext {
                cell_id: "cell-1".to_string(),
                runtime_tx: runtime_tx.clone(),
                runtime_control_tx,
                pending_mode: PendingRuntimeMode::Continue,
                runtime_terminate_handle,
                cancellation: Box::pin(std::future::pending()),
                cell_cancellation: tokio_util::sync::CancellationToken::new(),
            },
            event_rx,
            control_rx,
            SessionResponseSender::Runtime(initial_response_tx),
            Some(/*initial_yield_time_ms*/ 60_000),
        ));

        event_tx.send(RuntimeEvent::Started).unwrap();
        event_tx.send(RuntimeEvent::YieldRequested).unwrap();
        assert_eq!(
            initial_response_rx.await.unwrap(),
            RuntimeResponse::Yielded {
                cell_id: "cell-1".to_string(),
                content_items: Vec::new(),
            }
        );

        let (terminate_response_tx, terminate_response_rx) = oneshot::channel();
        control_tx
            .send(SessionControlCommand::Terminate {
                response_tx: terminate_response_tx,
            })
            .unwrap();
        let terminate_response = async { terminate_response_rx.await.unwrap() };
        tokio::pin!(terminate_response);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), terminate_response.as_mut())
                .await
                .is_err()
        );

        drop(event_tx);

        assert_eq!(
            terminate_response.await,
            RuntimeResponse::Terminated {
                cell_id: "cell-1".to_string(),
                content_items: Vec::new(),
            }
        );

        let _ = runtime_tx.send(RuntimeCommand::Terminate);
    }
}
