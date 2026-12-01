use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;

use crate::{CodeModeBoxFuture, CodeModeNestedToolCall, CodeModeTurnHost, ExecuteRequest,
    RuntimeResponse, DEFAULT_EXEC_YIELD_TIME_MS};
#[cfg(test)]
use crate::FunctionCallOutputContentItem;
use crate::CodeModeExecutionError;
use crate::runtime::{PendingRuntimeMode, PersistentCommand, RuntimeCommand, RuntimeEvent,
    spawn_persistent_session, spawn_runtime_joinable};
use crate::runtime::bound_error;

/// One persistent `v8_session` bound to a live isolate thread.
struct PersistentSession {
    command_tx: std::sync::mpsc::Sender<PersistentCommand>,
    isolate_handle: v8::IsolateHandle,
    /// Serializes exec units on this session: only one runs at a time.
    exec_lock: tokio::sync::Mutex<()>,
    /// Guards the join handle so `destroy`/shutdown join exactly once.
    join: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    /// Shared slot the runtime thread fills with the current unit's command
    /// sender so a destroy can send `Terminate` and unblock a unit parked in
    /// `next_runtime_command`.
    current_command: Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<RuntimeCommand>>>>,
    /// Set once `destroy` removes the session, so a concurrent execute that
    /// already cloned the handle rejects admission instead of starting a unit.
    /// Shared with the runtime thread so an already-queued `Execute` also bails.
    destroyed: Arc<AtomicBool>,
}

/// A persistent session removed from the registry but not yet torn down.
///
/// The join is deferred so callers can drop the registry lock before waiting on
/// the runtime thread to exit, keeping the registry responsive during destroy.
pub(crate) struct PersistentTeardown {
    session: Arc<PersistentSession>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl PersistentTeardown {
    pub(crate) async fn finish(self) {
        // `destroyed` was already set to true when this session was removed. Do
        // not take `exec_lock` here: a queued execute can hold it while waiting
        // for a previous parked unit to finish, so acquiring it would deadlock
        // destroy behind the very unit it needs to interrupt.
        //
        // `terminate_execution` cannot stop a thread parked in
        // `next_runtime_command` (it is not running JS), so unblock it via the
        // per-unit command channel first. The runtime thread publishes that
        // sender before it runs a unit and re-checks `destroyed` right after, so
        // either the slot below is populated (Terminate is delivered) or the
        // thread bails before running.
        if let Ok(slot) = self.session.current_command.lock() {
            if let Some(tx) = slot.as_ref() {
                let _ = tx.send(RuntimeCommand::Terminate);
            }
        }
        self.session.isolate_handle.terminate_execution();
        let _ = self.session.command_tx.send(PersistentCommand::Destroy);
        if let Some(join) = self.join {
            let join = tokio::task::spawn_blocking(move || join.join());
            // Bound the wait so a thread that never reaches the command loop
            // cannot hang shutdown; the thread is still told to stop above.
            let _ = tokio::time::timeout(Duration::from_secs(5), join).await;
        }
    }
}

struct Cell {
    host: Arc<dyn CodeModeTurnHost>,
    ready: CancellationToken,
    cancel: CancellationToken,
    finished: Arc<AtomicBool>,
    join: Option<JoinHandle<Result<(), String>>>,
    _failed_delivery: Arc<Mutex<Vec<RuntimeResponse>>>,
}

#[derive(Default)]
pub(crate) struct BackgroundCells {
    closed: bool,
    cells: HashMap<String, Cell>,
    persistent_sessions: HashMap<String, Arc<PersistentSession>>,
    shutdown_error: Option<String>,
}

impl BackgroundCells {
    fn origin_id(&self, turn_id: &str, call_id: &str) -> Result<Option<String>, String> {
        let mut matches = self.cells.iter().filter(|(_, cell)| cell.host.matches_origin(turn_id, call_id));
        let id = matches.next().map(|(id, _)| id.clone());
        if matches.next().is_some() { return Err("ambiguous exec origin".to_string()) }
        Ok(id)
    }

    pub(crate) fn publish_ready_for_origin(&self, turn_id: &str, call_id: &str) -> Result<(), String> {
        if let Some(id) = self.origin_id(turn_id, call_id)? { self.publish_ready(&id)?; }
        Ok(())
    }

    pub(crate) async fn cancel_origin(&mut self, turn_id: &str, call_id: &str) -> Result<(), String> {
        let Some(id) = self.origin_id(turn_id, call_id)? else { return Ok(()) };
        let cell = self.cells.get_mut(&id).expect("matched origin");
        cell.cancel.cancel();
        if let Some(join) = cell.join.as_mut() {
            let result = join.await.map_err(|error| format!("exec controller join failed: {error}")).and_then(|result| result);
            cell.join = None;
            if let Err(error) = result { self.shutdown_error = Some(error); }
        }
        // A rejected/ambiguous initial commit cannot be turned into a successful
        // shutdown merely because the JavaScript and effects have now settled.
        let error = match &self.shutdown_error {
            Some(error) => format!("{error}; exec initial output was not durably committed; script must not be retried"),
            None => "exec initial output was not durably committed; script must not be retried".to_string(),
        };
        let error = bound_error(error);
        self.shutdown_error = Some(error.clone());
        Err(error)
    }

    pub(crate) async fn reap(&mut self) {
        let ids = self.cells.iter().filter(|(_, cell)| cell.finished.load(Ordering::Acquire))
            .map(|(id, _)| id.clone()).collect::<Vec<_>>();
        for id in ids {
            let Some(cell) = self.cells.get_mut(&id) else { continue };
            if let Some(join) = cell.join.as_mut() {
                let result = join.await.map_err(|error| format!("exec controller join failed: {error}")).and_then(|result| result);
                cell.join = None;
                match result {
                    Ok(()) => { self.cells.remove(&id); }
                    Err(error) => self.shutdown_error = Some(error),
                }
            }
        }
    }

    pub(crate) fn publish_ready(&self, id: &str) -> Result<(), String> {
        let cell = self.cells.get(id).ok_or_else(|| format!("exec cell {id} not found"))?;
        cell.ready.cancel();
        Ok(())
    }

    pub(crate) fn cancel(&self, id: &str) -> bool {
        let Some(cell) = self.cells.get(id) else { return false };
        if cell.finished.load(Ordering::Acquire) { return false }
        cell.cancel.cancel();
        true
    }

    /// Remove a persistent session from the registry and hand back a teardown.
    ///
    /// The session is removed (and later reused sessions start fresh) while the
    /// join is deferred to [`PersistentTeardown::finish`], so the caller can
    /// drop the registry lock before waiting on the runtime thread to exit. That
    /// keeps the registry responsive during destroy.
    pub(crate) fn destroy_persistent_session(&mut self, id: &str) -> Option<PersistentTeardown> {
        let session = self.persistent_sessions.remove(id)?;
        session.destroyed.store(true, Ordering::Release);
        let join = session.join.lock().ok().and_then(|mut join| join.take());
        Some(PersistentTeardown { session, join })
    }

    pub(crate) async fn shutdown(&mut self) -> Result<(), String> {
        self.closed = true;
        for cell in self.cells.values() {
            cell.cancel.cancel();
        }
        let persistent_ids = self.persistent_sessions.keys().cloned().collect::<Vec<_>>();
        let mut teardowns = Vec::new();
        for id in persistent_ids {
            if let Some(teardown) = self.destroy_persistent_session(&id) {
                teardowns.push(teardown);
            }
        }
        for teardown in teardowns {
            teardown.finish().await;
        }
        let mut completed = Vec::new();
        for (id, cell) in &mut self.cells {
            if let Some(join) = cell.join.as_mut() {
                let result = join.await
                    .map_err(|error| format!("exec controller join failed: {error}"))
                    .and_then(|result| result);
                cell.join = None;
                match result {
                    Err(error) => self.shutdown_error = Some(error),
                    Ok(()) => completed.push(id.clone()),
                }
            }
        }
        for id in completed { self.cells.remove(&id); }
        match &self.shutdown_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

/// Execute one unit on a persistent `v8_session`, creating the session thread on
/// first use. Units on the same session serialize through `exec_lock`.
#[expect(
    clippy::await_holding_invalid_type,
    reason = "the per-session exec lock must stay held until the unit is admitted so concurrent executes serialize"
)]
pub(crate) async fn execute_persistent(
    registry: &Arc<Mutex<BackgroundCells>>,
    request: ExecuteRequest,
    session_id: String,
    cancellation: CodeModeBoxFuture<'static, ()>,
    host: Arc<dyn CodeModeTurnHost>,
) -> Result<RuntimeResponse, CodeModeExecutionError> {
    let session = {
        let mut cells = registry.lock().await;
        if cells.closed {
            return Err(CodeModeExecutionError::Admission(
                "exec admission is closed".to_string(),
            ));
        }
        if let Some(existing) = cells.persistent_sessions.get(&session_id) {
            Arc::clone(existing)
        } else {
            let handle = spawn_persistent_session().map_err(CodeModeExecutionError::Admission)?;
            let session = Arc::new(PersistentSession {
                command_tx: handle.command_tx,
                isolate_handle: handle.isolate_handle,
                exec_lock: tokio::sync::Mutex::new(()),
                join: std::sync::Mutex::new(handle.join),
                current_command: Arc::new(std::sync::Mutex::new(None)),
                destroyed: Arc::new(AtomicBool::new(false)),
            });
            cells
                .persistent_sessions
                .insert(session_id.clone(), Arc::clone(&session));
            session
        }
    };

    let exec_guard = session.exec_lock.lock().await;
    // A destroy that removed this session before we admitted must reject this
    // unit rather than start it on a thread that is being torn down.
    if session.destroyed.load(Ordering::Acquire) {
        return Err(CodeModeExecutionError::Admission(
            "v8 session was destroyed".to_string(),
        ));
    }
    let id = request.cell_id.clone();
    let yield_ms = request.yield_time_ms.unwrap_or(DEFAULT_EXEC_YIELD_TIME_MS);
    if std::time::Instant::now()
        .checked_add(Duration::from_millis(yield_ms))
        .is_none()
    {
        return Err(CodeModeExecutionError::Admission(
            "exec yield_time_ms is outside the runtime timer range".to_string(),
        ));
    }
    let enabled_tools = request
        .enabled_tools
        .iter()
        .map(crate::enabled_tool_metadata)
        .collect::<Vec<_>>();

    let (events, receiver) = mpsc::unbounded_channel();
    let (command_tx_out, command_rx) = std::sync::mpsc::channel();
    let (initial, response) = oneshot::channel();
    let ready = CancellationToken::new();
    let cancel = CancellationToken::new();
    let finished = Arc::new(AtomicBool::new(false));
    let failed_terminal = Arc::new(Mutex::new(Vec::new()));

    session
        .command_tx
        .send(PersistentCommand::Execute {
            source: request.source,
            event_tx: events,
            enabled_tools,
            command_tx_out,
            current_command: Arc::clone(&session.current_command),
            destroyed: Arc::clone(&session.destroyed),
        })
        .map_err(|_| {
            CodeModeExecutionError::Admission("v8 session thread is not running".to_string())
        })?;
    // The persistent thread only hands back its command sender once it starts
    // this unit (it may still be finishing a previous one), so wait off the
    // async runtime rather than blocking a worker thread.
    let runtime = tokio::task::spawn_blocking(move || command_rx.recv())
        .await
        .map_err(|error| {
            CodeModeExecutionError::Admission(format!("v8 session start task failed: {error}"))
        })?
        .map_err(|_| {
            CodeModeExecutionError::Admission("v8 session did not start the exec unit".to_string())
        })?;

    // The unit is admitted to the persistent thread; release the per-session
    // lock so the next same-session execute can queue (the thread itself
    // serializes them) and so destroy can interrupt this unit.
    drop(exec_guard);

    let cell_host = Arc::clone(&host);
    let isolate_handle = session.isolate_handle.clone();
    let controller = tokio::spawn(control(
        id.clone(),
        receiver,
        runtime,
        isolate_handle,
        None,
        initial,
        yield_ms,
        ready.clone(),
        cancel.clone(),
        cancellation,
        Arc::clone(&host),
        Some(Arc::clone(&session.destroyed)),
        Arc::clone(&failed_terminal),
    ));
    let completed_id = id.clone();
    let finished_flag = Arc::clone(&finished);
    let registry_ref = Arc::downgrade(registry);
    let join = tokio::spawn(async move {
        let result = controller
            .await
            .map_err(|error| bound_error(format!("exec controller failed: {error}")))
            .and_then(|result| result);
        finished_flag.store(true, Ordering::Release);
        if result.is_ok() {
            if let Some(registry) = registry_ref.upgrade() {
                if let Ok(mut cells) = registry.try_lock() {
                    cells.cells.remove(&completed_id);
                }
            }
        }
        result
    });
    {
        let mut cells = registry.lock().await;
        if cells.closed {
            let _ = session.command_tx.send(PersistentCommand::Destroy);
            drop(cells);
            return Err(CodeModeExecutionError::Admission(
                "exec admission is closed".to_string(),
            ));
        }
        cells.cells.insert(
            id,
            Cell {
                host: cell_host,
                ready,
                cancel,
                finished,
                join: Some(join),
                _failed_delivery: failed_terminal,
            },
        );
    }

    response.await.map_err(|_| {
        CodeModeExecutionError::StartedAmbiguous("exec initial response failed".to_string())
    })?
}

// Admission must be atomic with reaping and cell insertion: the registry lock
// is held across `cells.reap()` and the admission checks so a concurrent
// shutdown/reap cannot observe a half-registered cell. The spawned join closure
// uses `try_lock` on the registry so it never blocks on this held lock.
#[expect(
    clippy::await_holding_invalid_type,
    reason = "exec admission holds the registry lock across reap + insert to stay atomic; join closures use try_lock"
)]
pub(crate) async fn execute(
    registry: &Arc<Mutex<BackgroundCells>>,
    request: ExecuteRequest,
    cancellation: CodeModeBoxFuture<'static, ()>,
    host: Arc<dyn CodeModeTurnHost>,
) -> Result<RuntimeResponse, CodeModeExecutionError> {
    let mut cells = registry.lock().await;
    cells.reap().await;
    if cells.closed { return Err(CodeModeExecutionError::Admission("exec admission is closed".to_string())) }
    let id = request.cell_id.clone();
    if cells.cells.contains_key(&id) { return Err(CodeModeExecutionError::Admission(format!("exec cell {id} already exists"))) }
    let yield_ms = request.yield_time_ms.unwrap_or(DEFAULT_EXEC_YIELD_TIME_MS);
    if std::time::Instant::now().checked_add(Duration::from_millis(yield_ms)).is_none() {
        return Err(CodeModeExecutionError::Admission("exec yield_time_ms is outside the runtime timer range".to_string()));
    }
    let (events, receiver) = mpsc::unbounded_channel();
    let (runtime, _, isolate, runtime_join) =
        spawn_runtime_joinable(request, events, PendingRuntimeMode::Continue)
            .map_err(CodeModeExecutionError::Admission)?;
    let (initial, response) = oneshot::channel();
    let ready = CancellationToken::new();
    let cancel = CancellationToken::new();
    let finished = Arc::new(AtomicBool::new(false));
    let task_ready = ready.clone();
    let task_cancel = cancel.clone();
    let task_finished = Arc::clone(&finished);
    let task_id = id.clone();
    let failed_terminal = Arc::new(Mutex::new(Vec::new()));
    let task_terminal = Arc::clone(&failed_terminal);
    let cell_host = Arc::clone(&host);
    let controller = tokio::spawn(async move {
        control(task_id, receiver, runtime, isolate, Some(runtime_join), initial,
            yield_ms, task_ready, task_cancel, cancellation, host, None, task_terminal).await
    });
    let registry_ref = Arc::downgrade(registry);
    let completed_id = id.clone();
    let join = tokio::spawn(async move {
        let result = controller.await.map_err(|error| bound_error(format!("exec controller failed: {error}")))
            .and_then(|result| result);
        task_finished.store(true, Ordering::Release);
        if result.is_ok() {
            if let Some(registry) = registry_ref.upgrade() {
                // A concurrent shutdown/reap already owns and joins this monitor.
                // Never wait for its registry lock while it waits for us.
                if let Ok(mut cells) = registry.try_lock() {
                    cells.cells.remove(&completed_id);
                };
            }
        }
        result
    });
    cells.cells.insert(id, Cell { host: cell_host, ready, cancel, finished, join: Some(join), _failed_delivery: failed_terminal });
    drop(cells);
    response.await.map_err(|_| CodeModeExecutionError::StartedAmbiguous("exec initial response failed".to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use crate::{CodeModeBoxResultFuture, CodeModeRuntimeService, CodeModeService};
    use crate::{CodeModeToolKind, ToolDefinition};

    struct BlockingHost {
        publications: mpsc::UnboundedSender<RuntimeResponse>,
        calls: mpsc::UnboundedSender<()>,
        cancelled: mpsc::UnboundedSender<()>,
        publish_release: tokio::sync::Semaphore,
        nested_release: tokio::sync::Semaphore,
        panic_nested: bool,
    }

    struct ReleaseHostOnDrop(Arc<BlockingHost>);
    impl Drop for ReleaseHostOnDrop {
        fn drop(&mut self) {
            self.0.publish_release.add_permits(512);
            self.0.nested_release.add_permits(128);
        }
    }

    impl CodeModeTurnHost for BlockingHost {
        fn invoke_tool(&self, _: CodeModeNestedToolCall, cancellation: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            Box::pin(async move {
                let _ = self.calls.send(());
                assert!(!self.panic_nested, "synthetic nested panic");
                cancellation.await;
                let _ = self.cancelled.send(());
                self.nested_release.acquire().await.map_err(|error| error.to_string())?.forget();
                Ok(Value::Null)
            })
        }
        fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Err("legacy notify".to_string()) })
        }
        fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async move {
                let _ = self.publications.send(response);
                self.publish_release.acquire().await.map_err(|error| error.to_string())?.forget();
                Ok(())
            })
        }
    }

    fn blocking_host() -> (Arc<BlockingHost>, mpsc::UnboundedReceiver<RuntimeResponse>, mpsc::UnboundedReceiver<()>, mpsc::UnboundedReceiver<()>) {
        let (publications, updates) = mpsc::unbounded_channel();
        let (calls, invocations) = mpsc::unbounded_channel();
        let (cancelled, cancellations) = mpsc::unbounded_channel();
        (Arc::new(BlockingHost {
            publications, calls, cancelled, publish_release: tokio::sync::Semaphore::new(0),
            nested_release: tokio::sync::Semaphore::new(0), panic_nested: false,
        }), updates, invocations, cancellations)
    }

    fn nested_request(source: &str) -> ExecuteRequest {
        let mut request = request(source);
        request.yield_time_ms = Some(20);
        request.enabled_tools.push(ToolDefinition {
            name: "echo".to_string(), tool_name: protocol::ToolName::plain("echo"),
            description: String::new(), kind: CodeModeToolKind::Function,
            input_schema: None, output_schema: None,
        });
        request
    }

    struct Host(mpsc::UnboundedSender<RuntimeResponse>, bool);
    impl CodeModeTurnHost for Host {
        fn invoke_tool(&self, _: CodeModeNestedToolCall, _: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            Box::pin(async { Err("unexpected nested call".to_string()) })
        }
        fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Err("legacy notify must not be used".to_string()) })
        }
        fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async move {
                self.0.send(response).map_err(|error| error.to_string())?;
                if self.1 { Err("delivery failed".to_string()) } else { Ok(()) }
            })
        }
    }

    struct OriginHost(Host);
    impl CodeModeTurnHost for OriginHost {
        fn matches_origin(&self, turn_id: &str, call_id: &str) -> bool {
            turn_id == "origin-turn" && call_id == "origin-call"
        }
        fn invoke_tool(&self, invocation: CodeModeNestedToolCall, cancellation: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            self.0.invoke_tool(invocation, cancellation)
        }
        fn notify(&self, call_id: String, cell_id: String, text: String) -> CodeModeBoxResultFuture<'_, ()> {
            self.0.notify(call_id, cell_id, text)
        }
        fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            self.0.publish(response)
        }
    }

    struct LargeFailureHost;
    impl CodeModeTurnHost for LargeFailureHost {
        fn invoke_tool(&self, _: CodeModeNestedToolCall, _: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            Box::pin(async { Err("unexpected invocation".to_string()) })
        }
        fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Err("unexpected legacy notify".to_string()) })
        }
        fn publish(&self, _: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Err("🦀".repeat(20_000)) })
        }
    }

    struct BudgetHost {
        output: Host,
        call_id: String,
        _permit: tokio::sync::OwnedSemaphorePermit,
    }
    impl CodeModeTurnHost for BudgetHost {
        fn matches_origin(&self, turn_id: &str, call_id: &str) -> bool {
            turn_id == "budget-turn" && call_id == self.call_id
        }
        fn invoke_tool(&self, invocation: CodeModeNestedToolCall, cancellation: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            self.output.invoke_tool(invocation, cancellation)
        }
        fn notify(&self, call_id: String, cell_id: String, text: String) -> CodeModeBoxResultFuture<'_, ()> {
            self.output.notify(call_id, cell_id, text)
        }
        fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            self.output.publish(response)
        }
    }

    fn request(source: &str) -> ExecuteRequest {
        ExecuteRequest {
            cell_id: uuid::Uuid::new_v4().to_string(), tool_call_id: "origin".to_string(),
            enabled_tools: Vec::new(), source: source.to_string(), v8_session: None, destroy: false,
            yield_time_ms: Some(60_000), max_output_tokens: None,
        }
    }

    #[tokio::test]
    async fn terminal_waits_for_ready_and_commits_without_wait() {
        let service = CodeModeService::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let request = request("text('before'); yield_control(); notify('after'); store('key', 42);");
        let id = request.cell_id.clone();
        let initial = service.execute_background(request, Box::pin(std::future::pending()), Arc::new(Host(tx, false))).await.unwrap();
        assert!(matches!(initial, RuntimeResponse::Yielded { .. }));
        assert!(tokio::time::timeout(Duration::from_millis(50), rx.recv()).await.is_err());
        service.publish_ready(&id).await.unwrap();
        let mut collected = Vec::new();
        loop {
            let update = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
            match update {
                RuntimeResponse::Yielded { content_items, .. } => collected.extend(content_items),
                RuntimeResponse::Result { content_items, .. } => {
                    collected.extend(content_items);
                    break;
                }
                other => panic!("unexpected terminal: {other:?}"),
            }
        }
        assert_eq!(collected, vec![FunctionCallOutputContentItem::InputText { text: "after".to_string() }]);
        service.shutdown().await.unwrap();
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn terminal_delivery_failure_blocks_repeated_shutdown() {
        let service = CodeModeService::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let request = request("yield_control(); text('done');");
        let id = request.cell_id.clone();
        service.execute_background(request, Box::pin(std::future::pending()), Arc::new(Host(tx, true))).await.unwrap();
        service.publish_ready(&id).await.unwrap();
        rx.recv().await.unwrap();
        assert!(service.shutdown().await.is_err());
        assert!(service.shutdown().await.is_err());
    }

    #[tokio::test]
    async fn lifetime_output_limit_includes_notify_and_reserves_one_marker() {
        let service = CodeModeService::new();
        let request = request("for (let i = 0; i < 10000; i++) notify('x');");
        let response = service.execute(request).await.unwrap();
        let RuntimeResponse::Result { content_items, .. } = response else { panic!("expected result") };
        assert_eq!(content_items.len(), 128);
        assert!(matches!(content_items.last(), Some(FunctionCallOutputContentItem::InputText { text }) if text.contains("truncated")));
    }

    #[tokio::test]
    async fn dropped_initial_receiver_cancels_and_joins_before_shutdown_returns_error() {
        let service = CodeModeService::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let execution = service.execute_background(
            request("await new Promise(() => {});"),
            Box::pin(std::future::pending()),
            Arc::new(Host(tx, false)),
        );
        assert!(tokio::time::timeout(Duration::from_millis(100), execution).await.is_err());
        let shutdown = tokio::time::timeout(Duration::from_secs(5), service.shutdown())
            .await.expect("runtime and controller must actually join");
        assert!(shutdown.is_err());
    }

    #[tokio::test]
    async fn pending_publication_keeps_cancellation_live_and_shutdown_can_resume() {
        let service = CodeModeService::new();
        let (host, mut updates, mut calls, mut cancellations) = blocking_host();
        let cancellation = CancellationToken::new();
        let _cancel_on_drop = cancellation.clone().drop_guard();
        let _release_on_drop = ReleaseHostOnDrop(host.clone());
        let request = nested_request("tools.echo({}); yield_control(); await new Promise(r => setTimeout(r, 100)); text('later'); await new Promise(() => {});");
        let id = request.cell_id.clone();
        let body: Result<(), String> = async {
            tokio::time::timeout(Duration::from_secs(5),
                service.execute_background(request, Box::pin(cancellation.clone().cancelled_owned()), host.clone()),
            ).await.map_err(|error| format!("initial response: {error}"))?.map_err(|error| error.to_string())?;
            tokio::time::timeout(Duration::from_secs(5), service.publish_ready(&id))
                .await.map_err(|error| error.to_string())??;
            tokio::time::timeout(Duration::from_secs(5), calls.recv())
                .await.map_err(|error| error.to_string())?.ok_or("no nested invocation")?;
            let update = tokio::time::timeout(Duration::from_secs(5), updates.recv())
                .await.map_err(|error| format!("post-initial publication: {error}"))?;
            if !matches!(update, Some(RuntimeResponse::Yielded { .. })) {
                return Err(format!("expected incremental publication, got {update:?}"));
            }
            if !tokio::time::timeout(Duration::from_secs(5), service.cancel(&id))
                .await.map_err(|error| error.to_string())??
            { return Err("targeted cancellation was not accepted".into()); }
            tokio::time::timeout(Duration::from_secs(5), cancellations.recv())
                .await.map_err(|error| error.to_string())?.ok_or("effect did not observe cancellation")?;
            if tokio::time::timeout(Duration::from_millis(50), service.shutdown()).await.is_ok() {
                return Err("shutdown completed before the effect/publication settled".into());
            }
            host.nested_release.add_permits(1);
            host.publish_release.add_permits(1);
            let update = tokio::time::timeout(Duration::from_secs(5), updates.recv())
                .await.map_err(|error| error.to_string())?;
            if !matches!(update, Some(RuntimeResponse::Terminated { .. })) {
                return Err(format!("expected terminated publication, got {update:?}"));
            }
            host.publish_release.add_permits(1);
            tokio::time::timeout(Duration::from_secs(5), service.shutdown())
                .await.map_err(|error| error.to_string())??;
            Ok(())
        }.await;
        // Do not panic while V8 or an effect still needs this test executor.
        cancellation.cancel();
        host.nested_release.add_permits(128);
        host.publish_release.add_permits(512);
        let cleanup = tokio::time::timeout(Duration::from_secs(5), service.shutdown()).await;
        assert!(cleanup.is_ok(), "actual runtime/effect cleanup timed out");
        assert!(body.is_ok(), "{body:?}");
    }

    #[tokio::test]
    async fn result_with_unawaited_effect_still_yields_at_deadline_and_polls_external_cancel() {
        let service = CodeModeService::new();
        let (host, mut updates, mut calls, mut cancellations) = blocking_host();
        let cancellation = CancellationToken::new();
        let request = nested_request("tools.echo({}); text('returned');");
        let id = request.cell_id.clone();
        let response = tokio::time::timeout(Duration::from_secs(5), service.execute_background(
            request, Box::pin(cancellation.clone().cancelled_owned()), host.clone(),
        )).await.unwrap().unwrap();
        assert!(matches!(response, RuntimeResponse::Yielded { .. }));
        calls.recv().await.unwrap();
        service.publish_ready(&id).await.unwrap();
        cancellation.cancel();
        tokio::time::timeout(Duration::from_secs(5), cancellations.recv()).await.unwrap().unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(50), service.shutdown()).await.is_err());
        host.nested_release.add_permits(1);
        assert!(matches!(tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.unwrap(), Some(RuntimeResponse::Terminated { .. })));
        host.publish_release.add_permits(1);
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn nested_flood_rejects_before_issuing_the_129th_effect() {
        let service = CodeModeService::new();
        let (host, mut updates, mut calls, mut cancellations) = blocking_host();
        let request = nested_request("for (let i=0; i<129; i++) tools.echo({i});");
        let id = request.cell_id.clone();
        service.execute_background(request, Box::pin(std::future::pending()), host.clone()).await.unwrap();
        service.publish_ready(&id).await.unwrap();
        // Every admitted effect must remain owned until it actually settles.
        for _ in 0..128 { tokio::time::timeout(Duration::from_secs(5), calls.recv()).await.unwrap().unwrap(); }
        assert!(calls.try_recv().is_err());
        service.cancel(&id).await.unwrap();
        for _ in 0..128 { tokio::time::timeout(Duration::from_secs(5), cancellations.recv()).await.unwrap().unwrap(); }
        host.nested_release.add_permits(128);
        tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.unwrap().unwrap();
        host.publish_release.add_permits(1);
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test asserts registry state under the same lock the production path holds across reap"
    )]
    async fn oversized_nested_input_is_rejected_and_fast_cell_retains_handoff_until_ready() {
        let registry = Arc::new(Mutex::new(BackgroundCells::default()));
        let (host, _updates, mut calls, _cancellations) = blocking_host();
        let mut request = nested_request("await tools.echo({value:'x'.repeat(65536)});");
        request.yield_time_ms = Some(60_000);
        let id = request.cell_id.clone();
        let response = execute(&registry, request,
            Box::pin(std::future::pending()), host).await.unwrap();
        assert!(matches!(response, RuntimeResponse::Result { error_text: Some(error), .. } if error.contains("65536")));
        assert!(calls.try_recv().is_err());
        assert!(registry.lock().await.cells.contains_key(&id));
        registry.lock().await.publish_ready(&id).unwrap();
        registry.lock().await.shutdown().await.unwrap();
        assert!(registry.lock().await.cells.is_empty());
    }

    #[tokio::test]
    async fn yield_flood_coalesces_without_losing_terminal() {
        let service = CodeModeService::new();
        let (tx, mut updates) = mpsc::unbounded_channel();
        let request = request("for (let i=0;i<100000;i++) yield_control(); text('done');");
        let id = request.cell_id.clone();
        service.execute_background(request, Box::pin(std::future::pending()), Arc::new(Host(tx, false))).await.unwrap();
        service.publish_ready(&id).await.unwrap();
        loop {
            if matches!(tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.unwrap(), Some(RuntimeResponse::Result { .. })) { break; }
        }
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn text_image_notify_share_lifetime_byte_budget_without_splitting_image() {
        let service = CodeModeService::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let response = service.execute_background(
            request("text('🦀'.repeat(175000)); image('https://example.com/'+'x'.repeat(400000)); notify('not admitted');"),
            Box::pin(std::future::pending()), Arc::new(Host(tx, false)),
        ).await.unwrap();
        let RuntimeResponse::Result { cell_id, content_items, .. } = response else { panic!("expected complete result") };
        assert_eq!(content_items.len(), 2);
        let total = content_items.iter().map(|item| match item {
            FunctionCallOutputContentItem::InputText { text } => text.len(),
            FunctionCallOutputContentItem::InputImage { image_url, .. } => image_url.len(),
        }).sum::<usize>();
        assert!(total <= 1_048_576);
        assert!(matches!(&content_items[1], FunctionCallOutputContentItem::InputText { text } if text.contains("truncated")));
        service.publish_ready(&cell_id).await.unwrap();
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn nested_panic_is_joined_and_failure_survives_shutdown() {
        let service = CodeModeService::new();
        let (mut host, mut updates, mut calls, _cancellations) = blocking_host();
        Arc::get_mut(&mut host).unwrap().panic_nested = true;
        host.publish_release.add_permits(10);
        let request = nested_request("yield_control(); await tools.echo({});");
        let id = request.cell_id.clone();
        service.execute_background(request, Box::pin(std::future::pending()), host).await.unwrap();
        service.publish_ready(&id).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), calls.recv()).await.unwrap().unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), service.shutdown()).await.unwrap().is_err());
        assert!(service.shutdown().await.is_err());
        // Failure is retained for diagnosis, never replaced by fake success.
        while let Ok(update) = updates.try_recv() {
            assert!(!matches!(update, RuntimeResponse::Result { error_text: None, .. }));
        }
    }

    #[tokio::test]
    async fn legacy_shutdown_joins_issued_effect_and_survives_timeout() {
        let service = CodeModeService::new();
        let (host, _updates, mut calls, mut cancellations) = blocking_host();
        let _worker = service.start_turn_worker(host.clone());
        assert!(matches!(service.execute(nested_request("await tools.echo({});")).await.unwrap(), RuntimeResponse::Yielded { .. }));
        tokio::time::timeout(Duration::from_secs(5), calls.recv()).await.unwrap().unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(50), service.shutdown()).await.is_err());
        tokio::time::timeout(Duration::from_secs(5), cancellations.recv()).await.unwrap().unwrap();
        host.nested_release.add_permits(1);
        tokio::time::timeout(Duration::from_secs(5), service.shutdown()).await.unwrap().unwrap();
        assert!(service.execute(request("text('late');")).await.is_err());
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test drives shutdown/reap while observing registry state, matching the production lock discipline"
    )]
    async fn cancellation_before_durable_ready_retains_terminal_and_blocks_shutdown() {
        let registry = Arc::new(Mutex::new(BackgroundCells::default()));
        let (tx, mut updates) = mpsc::unbounded_channel();
        let request = request("yield_control(); await new Promise(() => {});");
        let id = request.cell_id.clone();
        execute(&registry, request, Box::pin(std::future::pending()), Arc::new(Host(tx, false))).await.unwrap();
        assert!(registry.lock().await.cancel(&id));
        assert!(tokio::time::timeout(Duration::from_secs(5), async {
            registry.lock().await.shutdown().await
        }).await.unwrap().is_err());
        assert!(updates.try_recv().is_err());
        let registry = registry.lock().await;
        let retained = registry.cells[&id]._failed_delivery.lock().await;
        assert!(matches!(retained.last(), Some(RuntimeResponse::Terminated { .. })));
    }

    #[tokio::test]
    async fn runtime_join_panic_is_observed_after_actual_v8_thread_settles() {
        let (events, receiver) = mpsc::unbounded_channel();
        let (runtime, _, isolate, actual_join) = spawn_runtime_joinable(
            request("text('done');"), events, PendingRuntimeMode::Continue,
        ).unwrap();
        let panicking_join = std::thread::spawn(move || {
            actual_join.join().unwrap();
            panic!("synthetic runtime join panic");
        });
        let (initial, response) = oneshot::channel();
        let (tx, _updates) = mpsc::unbounded_channel();
        let task = tokio::spawn(control(
            "panic-cell".to_string(), receiver, runtime, isolate, Some(panicking_join), initial, 60_000,
            CancellationToken::new(), CancellationToken::new(), Box::pin(std::future::pending()),
            Arc::new(Host(tx, false)), None, Arc::new(Mutex::new(Vec::new())),
        ));
        let initial = response.await.unwrap();
        assert!(matches!(initial, Err(CodeModeExecutionError::StartedAmbiguous(_))));
        assert!(tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().is_err());
    }

    #[tokio::test]
    async fn origin_ready_uses_same_registry_and_never_matches_another_turn_or_call() {
        let service = CodeModeService::new();
        let (tx, mut updates) = mpsc::unbounded_channel();
        service.execute_background(
            request("yield_control(); text('completed');"),
            Box::pin(std::future::pending()), Arc::new(OriginHost(Host(tx, false))),
        ).await.unwrap();
        service.publish_ready_for_origin("other-turn", "origin-call").await.unwrap();
        service.publish_ready_for_origin("origin-turn", "other-call").await.unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(50), updates.recv()).await.is_err());
        service.publish_ready_for_origin("origin-turn", "origin-call").await.unwrap();
        loop {
            if matches!(tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.unwrap(), Some(RuntimeResponse::Result { .. })) { break; }
        }
        service.publish_ready_for_origin("origin-turn", "origin-call").await.unwrap();
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn failed_initial_commit_cancels_exact_origin_and_keeps_shutdown_failed() {
        let service = CodeModeService::new();
        let (tx, mut updates) = mpsc::unbounded_channel();
        service.execute_background(
            request("yield_control(); await new Promise(() => {});"),
            Box::pin(std::future::pending()), Arc::new(OriginHost(Host(tx, false))),
        ).await.unwrap();
        service.cancel_origin("other-turn", "origin-call").await.unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), service.cancel_origin("origin-turn", "origin-call")).await.unwrap();
        assert!(result.is_err());
        assert!(service.shutdown().await.is_err());
        assert!(service.shutdown().await.is_err());
        assert!(updates.try_recv().is_err());
    }

    #[tokio::test]
    async fn before_spawn_rejection_and_after_spawn_settle_failure_have_distinct_types() {
        let service = CodeModeService::new();
        let (tx, mut updates) = mpsc::unbounded_channel();
        let request = request("yield_control(); await new Promise(() => {});");
        let id = request.cell_id.clone();
        let duplicate = request.clone();
        service.execute_background(request, Box::pin(std::future::pending()), Arc::new(Host(tx.clone(), false))).await.unwrap();
        assert!(matches!(service.execute_background(duplicate, Box::pin(std::future::pending()), Arc::new(Host(tx, false))).await,
            Err(CodeModeExecutionError::Admission(_))));
        service.publish_ready(&id).await.unwrap();
        service.cancel(&id).await.unwrap();
        assert!(matches!(tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.unwrap(), Some(RuntimeResponse::Terminated { .. })));
        service.shutdown().await.unwrap();

        let service = CodeModeService::new();
        let (mut host, _updates, _calls, _cancellations) = blocking_host();
        Arc::get_mut(&mut host).unwrap().panic_nested = true;
        let mut request = nested_request("await tools.echo({});");
        request.yield_time_ms = Some(60_000);
        assert!(matches!(tokio::time::timeout(Duration::from_secs(5), service.execute_background(
            request, Box::pin(std::future::pending()), host,
        )).await.unwrap(), Err(CodeModeExecutionError::StartedAmbiguous(_))));
        assert!(service.shutdown().await.is_err());
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test polls reap() under the registry lock, matching the production admission/shutdown discipline"
    )]
    async fn synchronous_initial_keeps_host_until_origin_ready_without_second_terminal() {
        let registry = Arc::new(Mutex::new(BackgroundCells::default()));
        let (tx, mut updates) = mpsc::unbounded_channel();
        let host = Arc::new(OriginHost(Host(tx, false)));
        let retained_host = Arc::downgrade(&host);
        let response = execute(&registry, request("text('fast');"),
            Box::pin(std::future::pending()), host).await.unwrap();
        assert!(matches!(response, RuntimeResponse::Result { .. }));
        assert!(retained_host.upgrade().is_some());
        assert_eq!(registry.lock().await.cells.len(), 1);
        assert!(updates.try_recv().is_err());
        registry.lock().await.publish_ready_for_origin("origin-turn", "origin-call").unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                registry.lock().await.reap().await;
                if registry.lock().await.cells.is_empty() { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert!(retained_host.upgrade().is_none());
        assert!(updates.try_recv().is_err());
    }

    #[tokio::test]
    async fn publication_failure_diagnostic_is_bounded_before_task_result_is_retained() {
        let retained = Arc::new(Mutex::new(Vec::new()));
        let task = publish(Arc::new(LargeFailureHost), RuntimeResponse::Terminated {
            cell_id: "failed-publication".to_string(), content_items: Vec::new(),
        }, Arc::clone(&retained)).await;
        let error = task.await.unwrap().unwrap_err();
        assert!(error.len() <= 4096);
        assert!(error.ends_with("[exec error truncated]"));
        assert_eq!(error.matches("[exec error truncated]").count(), 1);
        assert_eq!(retained.lock().await.len(), 1);
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test polls reap() under the registry lock to observe permit accounting, matching production"
    )]
    async fn eight_synchronous_initial_results_hold_all_host_permits_until_durable_ready() {
        let registry = Arc::new(Mutex::new(BackgroundCells::default()));
        let permits = Arc::new(tokio::sync::Semaphore::new(8));
        let (tx, mut updates) = mpsc::unbounded_channel();
        let mut initial_payloads = Vec::new();
        for index in 0..8 {
            let call_id = format!("call-{index}");
            let host = Arc::new(BudgetHost {
                output: Host(tx.clone(), false), call_id,
                _permit: Arc::clone(&permits).try_acquire_owned().unwrap(),
            });
            initial_payloads.push(execute(&registry, request("text('initial');"),
                Box::pin(std::future::pending()), host).await.unwrap());
        }
        assert_eq!(permits.available_permits(), 0);
        assert!(Arc::clone(&permits).try_acquire_owned().is_err());
        assert_eq!(registry.lock().await.cells.len(), 8);
        assert!(updates.try_recv().is_err());
        // Merely moving/dropping an initial result is not a durable commit.
        initial_payloads.clear();
        assert_eq!(permits.available_permits(), 0);
        registry.lock().await.publish_ready_for_origin("budget-turn", "call-0").unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while permits.available_permits() != 1 {
                registry.lock().await.reap().await;
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        for index in 1..8 {
            registry.lock().await.publish_ready_for_origin("budget-turn", &format!("call-{index}")).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while permits.available_permits() != 8 {
                registry.lock().await.reap().await;
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert!(registry.lock().await.cells.is_empty());
        assert!(updates.try_recv().is_err(), "synchronous initials must not publish a duplicate terminal");
    }

    struct CollectHost(mpsc::UnboundedSender<RuntimeResponse>);
    impl CodeModeTurnHost for CollectHost {
        fn invoke_tool(&self, _: CodeModeNestedToolCall, _: CodeModeBoxFuture<'static, ()>) -> CodeModeBoxResultFuture<'_, Value> {
            Box::pin(async { Err("unexpected nested call".to_string()) })
        }
        fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async { Err("legacy notify must not be used".to_string()) })
        }
        fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
            Box::pin(async move {
                let _ = self.0.send(response);
                Ok(())
            })
        }
    }

    fn text_of(response: &RuntimeResponse) -> String {
        let items = match response {
            RuntimeResponse::Result { content_items, .. }
            | RuntimeResponse::Yielded { content_items, .. }
            | RuntimeResponse::Terminated { content_items, .. } => content_items,
        };
        items
            .iter()
            .map(|item| match item {
                FunctionCallOutputContentItem::InputText { text } => text.clone(),
                FunctionCallOutputContentItem::InputImage { .. } => "<image>".to_string(),
            })
            .collect::<Vec<_>>()
            .join("")
    }

    async fn run_unit(
        service: &CodeModeService,
        source: &str,
        v8_session: Option<&str>,
    ) -> String {
        let mut request = request(source);
        request.v8_session = v8_session.map(str::to_string);
        let cell_id = request.cell_id.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let initial = service
            .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
            .await
            .unwrap();
        // Mark the initial output durable so the controller can settle.
        service.publish_ready(&cell_id).await.unwrap();
        match initial {
            RuntimeResponse::Result { .. } => text_of(&initial),
            _ => {
                let terminal = tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        match rx.recv().await {
                            Some(response) if matches!(response, RuntimeResponse::Result { .. }) => return response,
                            Some(_) => {}
                            None => panic!("host channel closed before terminal"),
                        }
                    }
                })
                .await
                .expect("terminal within timeout");
                text_of(&terminal)
            }
        }
    }

    #[tokio::test]
    async fn v8_session_shares_global_this_across_execs() {
        let service = CodeModeService::new();
        run_unit(&service, "globalThis.x = 1; text('set');", Some("a")).await;
        let read = run_unit(&service, "text(String(globalThis.x));", Some("a")).await;
        assert!(read.contains('1'), "second exec must read the first write: {read}");
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn one_shot_execs_do_not_share_global_this() {
        let service = CodeModeService::new();
        run_unit(&service, "globalThis.y = 7; text('set');", None).await;
        let read = run_unit(&service, "text(String(globalThis.y));", None).await;
        assert!(read.contains("undefined"), "one-shot execs must be isolated: {read}");
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn destroy_then_reuse_starts_a_fresh_isolate() {
        let service = CodeModeService::new();
        run_unit(&service, "globalThis.z = 9; text('set');", Some("d")).await;
        let mut request = request("");
        request.v8_session = Some("d".to_string());
        request.destroy = true;
        let (tx, _rx) = mpsc::unbounded_channel();
        let _ = service
            .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
            .await
            .unwrap();
        let read = run_unit(&service, "text(String(globalThis.z));", Some("d")).await;
        assert!(read.contains("undefined"), "a destroyed session must restart empty: {read}");
        service.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn same_session_concurrent_execs_serialize() {
        let service = Arc::new(CodeModeService::new());
        let first = {
            let service = Arc::clone(&service);
            tokio::spawn(async move {
                run_unit(
                    &service,
                    "globalThis.order = ['a-start']; await new Promise((r) => setTimeout(r, 100)); globalThis.order.push('a-end'); text('a');",
                    Some("s"),
                )
                .await
            })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        let second = {
            let service = Arc::clone(&service);
            tokio::spawn(async move {
                run_unit(
                    &service,
                    "globalThis.order.push('b'); text(JSON.stringify(globalThis.order));",
                    Some("s"),
                )
                .await
            })
        };
        first.await.unwrap();
        let second_text = second.await.unwrap();
        assert!(
            second_text.contains("a-start") && second_text.contains("a-end"),
            "second unit must run after the first completes: {second_text}"
        );
        service.shutdown().await.unwrap();
    }

    /// A persistent unit must expose `tools`/`ALL_TOOLS` for its enabled tools,
    /// even though `install_globals` runs once at session creation.
    #[tokio::test]
    async fn persistent_session_exposes_tools_and_all_tools() {
        let service = CodeModeService::new();
        let mut request = request(
            "text(JSON.stringify({ hasEcho: typeof tools.echo, count: ALL_TOOLS.length }));",
        );
        request.v8_session = Some("tools".to_string());
        request.enabled_tools.push(ToolDefinition {
            name: "echo".to_string(),
            tool_name: protocol::ToolName::plain("echo"),
            description: String::new(),
            kind: CodeModeToolKind::Function,
            input_schema: None,
            output_schema: None,
        });
        let cell_id = request.cell_id.clone();
        let (tx, _rx) = mpsc::unbounded_channel();
        let initial = service
            .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
            .await
            .unwrap();
        service.publish_ready(&cell_id).await.unwrap();
        let text = text_of(&initial);
        assert!(text.contains("function"), "tools.echo must be installed: {text}");
        assert!(!text.contains("count\":0"), "ALL_TOOLS must list the enabled tool: {text}");
        service.shutdown().await.unwrap();
    }

    /// A persistent session must apply the background nested-input limit (64KB),
    /// so an oversized nested tool call is rejected before it is issued.
    #[tokio::test]
    async fn persistent_session_rejects_oversized_nested_input() {
        let service = CodeModeService::new();
        let mut request = request(
            "try { tools.echo('x'.repeat(70000)); } catch (e) { text(String(e)); }",
        );
        request.v8_session = Some("limit".to_string());
        request.enabled_tools.push(ToolDefinition {
            name: "echo".to_string(),
            tool_name: protocol::ToolName::plain("echo"),
            description: String::new(),
            kind: CodeModeToolKind::Function,
            input_schema: None,
            output_schema: None,
        });
        let cell_id = request.cell_id.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let initial = service
            .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
            .await
            .unwrap();
        service.publish_ready(&cell_id).await.unwrap();
        let mut text = text_of(&initial);
        if !text.contains("65536") {
            let terminal = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    match rx.recv().await {
                        Some(response @ RuntimeResponse::Result { .. }) => return response,
                        Some(_) => {}
                        None => panic!("closed before terminal"),
                    }
                }
            })
            .await
            .expect("terminal within timeout");
            text = text_of(&terminal);
        }
        assert!(
            text.contains("65536"),
            "oversized nested input must be rejected by the background limit: {text}"
        );
        service.shutdown().await.unwrap();
    }

    /// Destroying a session while a unit is parked on a never-resolving promise
    /// must actually terminate that unit and return promptly, rather than merely
    /// returning after the bounded join timeout.
    #[tokio::test]
    async fn destroy_interrupts_an_in_flight_unit() {
        let service = Arc::new(CodeModeService::new());
        let mut request = request("await new Promise(() => {});");
        request.v8_session = Some("busy".to_string());
        request.yield_time_ms = Some(60_000);
        let cell_id = request.cell_id.clone();
        let (tx, _rx) = mpsc::unbounded_channel();
        let service_for_exec = Arc::clone(&service);
        let exec = tokio::spawn(async move {
            service_for_exec
                .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
                .await
        });
        // Let the unit start and park on the never-resolving promise.
        tokio::time::sleep(Duration::from_millis(50)).await;
        service.publish_ready(&cell_id).await.unwrap();

        let mut destroy = request_empty("busy");
        destroy.destroy = true;
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            service.execute_background(
                destroy,
                Box::pin(std::future::pending()),
                Arc::new(CollectHost(mpsc::unbounded_channel().0)),
            ),
        )
        .await
        .expect("destroy must not hang");
        assert!(result.is_ok(), "destroy must complete: {result:?}");
        // Interrupting a parked unit must be near-instant; the 5s join timeout
        // in teardown must not be what makes this pass.
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "destroy of a parked unit must be prompt, took {:?}",
            started.elapsed()
        );

        // The parked unit must actually be interrupted, not left running: it was
        // awaiting a promise that never resolves, so the exec future can only
        // settle because the runtime thread stopped. The 60s yield timer would
        // otherwise keep it pending. It must report `Terminated`, not a spurious
        // "runtime ended unexpectedly" failure.
        let interrupted = tokio::time::timeout(Duration::from_secs(1), exec)
            .await
            .expect("in-flight unit must be interrupted by destroy, not run to the yield timer")
            .expect("exec task must not panic")
            .expect("interrupted unit must not surface an admission error");
        match interrupted {
            RuntimeResponse::Terminated { .. } => {}
            other => panic!("destroyed in-flight unit must be Terminated, got {other:?}"),
        }

        // After destroy the registry must still be usable (no leaked lock).
        let read = run_unit(&service, "text('alive');", Some("busy")).await;
        assert!(read.contains("alive"), "registry must remain usable after destroy: {read}");
        service.shutdown().await.unwrap();
    }

    /// A destroy must not freeze the registry: another session must be able to
    /// execute while a different session is being torn down.
    #[tokio::test]
    async fn destroy_does_not_block_other_sessions() {
        let service = Arc::new(CodeModeService::new());
        let mut busy = request("await new Promise(() => {});");
        busy.v8_session = Some("busy".to_string());
        busy.yield_time_ms = Some(60_000);
        let busy_cell = busy.cell_id.clone();
        let (busy_tx, _busy_rx) = mpsc::unbounded_channel();
        let busy_service = Arc::clone(&service);
        let busy_exec = tokio::spawn(async move {
            busy_service
                .execute_background(busy, Box::pin(std::future::pending()), Arc::new(CollectHost(busy_tx)))
                .await
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        service.publish_ready(&busy_cell).await.unwrap();

        let mut destroy = request_empty("busy");
        destroy.destroy = true;
        let destroy_service = Arc::clone(&service);
        let destroy_task = tokio::spawn(async move {
            destroy_service
                .execute_background(
                    destroy,
                    Box::pin(std::future::pending()),
                    Arc::new(CollectHost(mpsc::unbounded_channel().0)),
                )
                .await
        });
        // While the destroy is in progress, another session must still run.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let read = run_unit(&service, "text('other');", Some("other")).await;
        assert!(read.contains("other"), "other sessions must run during destroy: {read}");
        destroy_task.await.unwrap().expect("destroy must complete");
        let _ = busy_exec.await;
        service.shutdown().await.unwrap();
    }

    /// A destroy that races an execute admitting a unit must not start a unit on
    /// the destroyed thread; the racing execute is rejected or terminated.
    #[tokio::test]
    async fn destroy_racing_execute_does_not_start_on_destroyed_thread() {
        let service = Arc::new(CodeModeService::new());
        run_unit(&service, "globalThis.r = 1; text('seed');", Some("race")).await;

        let mut destroy = request_empty("race");
        destroy.destroy = true;
        let exec_service = Arc::clone(&service);
        let destroy_service = Arc::clone(&service);
        let exec_task = tokio::spawn(async move {
            let mut request = request("globalThis.r = 2; text('ran');");
            request.v8_session = Some("race".to_string());
            let cell_id = request.cell_id.clone();
            let (tx, _rx) = mpsc::unbounded_channel();
            let result = exec_service
                .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
                .await;
            if result.is_ok() {
                let _ = exec_service.publish_ready(&cell_id).await;
            }
            result
        });
        let destroy_task = tokio::spawn(async move {
            destroy_service
                .execute_background(
                    destroy,
                    Box::pin(std::future::pending()),
                    Arc::new(CollectHost(mpsc::unbounded_channel().0)),
                )
                .await
        });
        let _ = destroy_task.await.unwrap();
        // The racing execute settles either rejected (session destroyed) or
        // admitted-then-terminated; either is acceptable, only a panic is not.
        let _ = exec_task.await.unwrap();

        // The registry must remain consistent after the race: a fresh session id
        // still runs. (The raced id itself is intentionally not asserted on: a
        // concurrent execute that loses to the destroy may legitimately recreate
        // the id as a brand-new session, which is valid post-destroy behavior.)
        let fresh = run_unit(&service, "text('fresh');", Some("fresh-after-race")).await;
        assert!(fresh.contains("fresh"), "registry must serve a new session: {fresh}");
        service.shutdown().await.unwrap();
    }

    fn request_empty(session: &str) -> ExecuteRequest {
        let mut request = request("");
        request.v8_session = Some(session.to_string());
        request
    }

    #[tokio::test]
    async fn shutdown_reaps_persistent_sessions() {
        let service = CodeModeService::new();
        run_unit(&service, "globalThis.q = 1; text('set');", Some("live")).await;
        service.shutdown().await.unwrap();
        let mut request = request("text('x');");
        request.v8_session = Some("live".to_string());
        let (tx, _rx) = mpsc::unbounded_channel();
        let result = service
            .execute_background(request, Box::pin(std::future::pending()), Arc::new(CollectHost(tx)))
            .await;
        assert!(result.is_err(), "shutdown must close admission for persistent sessions");
    }
}

#[allow(clippy::too_many_arguments)]
async fn control(
    id: String,
    mut events: mpsc::UnboundedReceiver<RuntimeEvent>,
    runtime: std::sync::mpsc::Sender<RuntimeCommand>,
    isolate: v8::IsolateHandle,
    runtime_join: Option<std::thread::JoinHandle<()>>,
    initial: oneshot::Sender<Result<RuntimeResponse, CodeModeExecutionError>>,
    yield_ms: u64,
    ready: CancellationToken,
    cancel: CancellationToken,
    mut cancellation: CodeModeBoxFuture<'static, ()>,
    host: Arc<dyn CodeModeTurnHost>,
    session_destroyed: Option<Arc<AtomicBool>>,
    failed_delivery: Arc<Mutex<Vec<RuntimeResponse>>>,
) -> Result<(), String> {
    let mut initial = Some(initial);
    let mut content = Vec::new();
    let mut nested = JoinSet::new();
    let mut terminal = None;
    let mut runtime_join =
        runtime_join.map(|join| tokio::task::spawn_blocking(move || join.join()));
    let mut publication: Option<JoinHandle<Result<(), String>>> = None;
    let mut terminal_publication = false;
    let mut initial_terminal_sent = false;
    let mut initial_audit_pending = false;
    let mut cancelled = false;
    let mut explicit_cancel_seen = false;
    let effects_cancel = CancellationToken::new();
    let mut failure = None;
    let timer = tokio::time::sleep(Duration::from_millis(yield_ms));
    tokio::pin!(timer);
    let mut flush = tokio::time::interval(Duration::from_millis(50));
    loop {
        if initial_audit_pending && ready.is_cancelled() {
            failed_delivery.lock().await.remove(0);
            initial_audit_pending = false;
        }
        if initial_terminal_sent && (ready.is_cancelled() || cancel.is_cancelled()) {
            if cancel.is_cancelled() && !ready.is_cancelled() {
                failure = Some("exec initial output was cancelled without a durable checkpoint".into());
            }
            break;
        }
        tokio::select! {
            _ = async {
                if let Some(sender) = initial.as_mut() {
                    sender.closed().await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if !cancelled => {
                failure = Some("exec initial receiver disappeared".to_string());
                cancel.cancel();
            }
            _ = &mut cancellation, if !cancelled => {
                // The initial checkpoint may already have a Session-owned
                // writer. Stop effects, but let that writer resolve ready.
                cancelled = true;
                effects_cancel.cancel();
                let _ = runtime.send(RuntimeCommand::Terminate);
                isolate.terminate_execution();
            }
            _ = cancel.cancelled(), if !explicit_cancel_seen => {
                explicit_cancel_seen = true;
                cancelled = true;
                effects_cancel.cancel();
                let _ = runtime.send(RuntimeCommand::Terminate);
                isolate.terminate_execution();
            }
            _ = &mut timer, if initial.is_some() => {
                let response = RuntimeResponse::Yielded { cell_id: id.clone(), content_items: std::mem::take(&mut content) };
                failed_delivery.lock().await.push(response.clone());
                initial_audit_pending = true;
                if initial.take().expect("initial response").send(Ok(response)).is_err() {
                    failure = Some("exec initial receiver disappeared".to_string());
                    cancel.cancel();
                }
            }
            event = events.recv(), if terminal.is_none() && !terminal_publication && !initial_terminal_sent => {
                match event {
                    Some(RuntimeEvent::ContentItem(item)) => content.push(item),
                    Some(RuntimeEvent::YieldRequested) => {
                        if let Some(initial) = initial.take() {
                            let response = RuntimeResponse::Yielded {
                                cell_id: id.clone(), content_items: std::mem::take(&mut content),
                            };
                            failed_delivery.lock().await.push(response.clone());
                            initial_audit_pending = true;
                            if initial.send(Ok(response)).is_err() {
                                failure = Some("exec initial receiver disappeared".to_string());
                                cancel.cancel();
                            }
                        }
                    }
                    Some(RuntimeEvent::ToolCall { id: call, name, kind, input }) => {
                        if cancelled || nested.len() >= 128 {
                            let _ = runtime.send(RuntimeCommand::ToolError {
                                id: call,
                                error_text: "exec nested invocation was not admitted (cancelled or 128 tasks in flight)".to_string(),
                            });
                        } else {
                            let host = Arc::clone(&host);
                            let runtime = runtime.clone();
                            let cancellation = effects_cancel.clone();
                            let cell_id = id.clone();
                            nested.spawn(async move {
                                if cancellation.is_cancelled() {
                                    let _ = runtime.send(RuntimeCommand::ToolError {
                                        id: call, error_text: "exec nested invocation cancelled before dispatch".to_string(),
                                    });
                                    return;
                                }
                                let invocation = CodeModeNestedToolCall { cell_id, runtime_tool_call_id: call.clone(), tool_name: name, tool_kind: kind, input };
                                let result = host.invoke_tool(invocation, Box::pin(cancellation.cancelled_owned())).await;
                                let command = match result {
                                    Ok(result) => RuntimeCommand::ToolResponse { id: call, result },
                                    Err(error_text) => RuntimeCommand::ToolError { id: call, error_text },
                                };
                                let _ = runtime.send(command);
                            });
                        }
                    }
                    Some(RuntimeEvent::Result { error_text }) => {
                        let error_text = error_text.map(bound_error);
                        if !cancelled {
                            terminal = Some(RuntimeResponse::Result {
                                cell_id: id.clone(), content_items: Vec::new(),
                                error_text,
                            });
                        } else {
                            terminal = Some(RuntimeResponse::Terminated { cell_id: id.clone(), content_items: Vec::new() });
                        }
                    }
                    None => {
                        // A persistent session that was destroyed tears down the
                        // runtime thread and closes the event channel; that is a
                        // deliberate termination, not an unexpected crash.
                        let destroyed = session_destroyed
                            .as_ref()
                            .is_some_and(|flag| flag.load(Ordering::Acquire));
                        terminal = Some(if cancelled || destroyed {
                            RuntimeResponse::Terminated { cell_id: id.clone(), content_items: Vec::new() }
                        } else {
                            RuntimeResponse::Result { cell_id: id.clone(), content_items: Vec::new(), error_text: Some("exec runtime ended unexpectedly".to_string()) }
                        });
                    }
                    _ => {}
                }
            }
            _ = flush.tick(), if initial.is_none() && ready.is_cancelled() && !content.is_empty() && failure.is_none() && publication.is_none() && !terminal_publication => {
                publication = Some(publish(
                    Arc::clone(&host),
                    RuntimeResponse::Yielded { cell_id: id.clone(), content_items: std::mem::take(&mut content) },
                    Arc::clone(&failed_delivery),
                ).await);
            }
            result = async { publication.as_mut().expect("publication").await }, if publication.is_some() => {
                publication = None;
                if let Err(error) = result.map_err(|error| format!("exec publication task failed: {error}")).and_then(|result| result) {
                    failure = Some(bound_error(error));
                    cancel.cancel();
                }
            }
            result = async { runtime_join.as_mut().expect("runtime join").await }, if runtime_join.is_some() => {
                runtime_join = None;
                if let Err(error) = result
                    .map_err(|error| format!("exec runtime join failed: {error}"))
                    .and_then(|result| result.map_err(|_| "exec runtime panicked".to_string()))
                {
                    failure = Some(bound_error(error));
                    cancel.cancel();
                }
            }
            result = nested.join_next(), if !nested.is_empty() => {
                if let Some(Err(error)) = result {
                    failure = Some(bound_error(format!("exec nested task failed: {error}")));
                    cancel.cancel();
                }
            }
            _ = ready.cancelled(), if (terminal.is_some() || initial_terminal_sent) && !ready.is_cancelled() => {}
        }
        if initial_terminal_sent && (ready.is_cancelled() || cancel.is_cancelled()) {
            if cancel.is_cancelled() && !ready.is_cancelled() {
                failure = Some("exec initial output was cancelled without a durable checkpoint".into());
            }
            break;
        }
        if cancel.is_cancelled() && terminal.is_some() && initial.is_none() && !ready.is_cancelled() && failure.is_none() {
            failure = Some("exec cancelled before initial output became durable".to_string());
        }
        if terminal_publication && publication.is_none() {
            break;
        }
        if terminal.is_some() && runtime_join.is_none() && nested.is_empty() && publication.is_none()
            && (initial.is_some() || ready.is_cancelled() || failure.is_some())
        {
            let mut response = terminal.take().expect("terminal response");
            if cancelled {
                response = RuntimeResponse::Terminated { cell_id: id.clone(), content_items: Vec::new() };
            } else if let Some(error) = &failure {
                response = RuntimeResponse::Result {
                    cell_id: id.clone(), content_items: Vec::new(), error_text: Some(bound_error(error.clone())),
                };
            }
            match &mut response {
                RuntimeResponse::Yielded { content_items, .. }
                | RuntimeResponse::Result { content_items, .. }
                | RuntimeResponse::Terminated { content_items, .. } => {
                    *content_items = std::mem::take(&mut content);
                }
            }
            if let Some(initial) = initial.take() {
                if let Some(error) = &failure {
                    failed_delivery.lock().await.push(response);
                    let _ = initial.send(Err(CodeModeExecutionError::StartedAmbiguous(error.clone())));
                    break;
                }
                failed_delivery.lock().await.push(response.clone());
                initial_audit_pending = true;
                if let Err(Ok(response)) = initial.send(Ok(response)) {
                    drop(response); // the same bounded initial is retained above
                    failure = Some("exec initial receiver disappeared".to_string());
                    break;
                }
                // Even a synchronously completed cell owns its original host
                // and budget permit until the initial result is durably handed off.
                initial_terminal_sent = true;
            } else if failure.is_some() {
                failed_delivery.lock().await.push(response);
                break;
            } else {
                terminal_publication = true;
                publication = Some(publish(Arc::clone(&host), response, Arc::clone(&failed_delivery)).await);
            }
        }
    }
    match failure { Some(error) => Err(error), None => Ok(()) }
}

async fn publish(
    host: Arc<dyn CodeModeTurnHost>,
    response: RuntimeResponse,
    failed_delivery: Arc<Mutex<Vec<RuntimeResponse>>>,
) -> JoinHandle<Result<(), String>> {
    failed_delivery.lock().await.push(response.clone());
    tokio::spawn(async move {
        // Keep an audit copy while the host may already be appending. Cancellation
        // never drops or retries this submission; only its actual result settles it.
        let result = host.publish(response).await.map_err(bound_error);
        if result.is_ok() { failed_delivery.lock().await.pop(); }
        result
    })
}
