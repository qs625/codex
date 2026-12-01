mod callbacks;
mod globals;
mod module_loader;
mod timers;
mod value;

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::mpsc as std_mpsc;
use std::thread;

use protocol::ToolName;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use crate::CodeModeNestedToolCall;
use crate::CodeModeToolKind;
use crate::EnabledToolMetadata;
use crate::ExecuteRequest;
use crate::FunctionCallOutputContentItem;
use crate::RuntimeResponse;
use crate::enabled_tool_metadata;

const EXIT_SENTINEL: &str = "__codex_code_mode_exit__";

#[derive(Clone, Debug)]
pub struct WaitToPendingRequest {
    pub cell_id: String,
}

/// Result of executing a code-mode cell until it either completes or reaches a
/// quiescent pending state.
#[derive(Debug, PartialEq)]
pub enum ExecuteToPendingOutcome {
    /// The cell is waiting for more runtime input after draining the runtime
    /// input queue that was ready at the pending boundary.
    Pending {
        cell_id: String,
        content_items: Vec<FunctionCallOutputContentItem>,
        /// Runtime tool-call ids emitted before this paused execution frontier
        /// sealed. Hosts can use these ids to drain their tool-call transport
        /// before surfacing the pending boundary to callers.
        pending_tool_call_ids: Vec<String>,
    },
    /// The cell reached a terminal runtime response before going pending.
    Completed(RuntimeResponse),
}

/// Result of resuming a live code-mode cell until it completes or becomes
/// quiescent again.
#[derive(Debug, PartialEq)]
pub enum WaitToPendingOutcome {
    /// The requested code cell was live when the wait command was accepted.
    LiveCell(ExecuteToPendingOutcome),
    /// The requested code cell was not live.
    MissingCell(RuntimeResponse),
}

#[derive(Debug)]
pub(crate) enum TurnMessage {
    ToolCall(CodeModeNestedToolCall, tokio_util::sync::CancellationToken),
}

#[derive(Debug)]
pub(crate) enum RuntimeCommand {
    ToolResponse { id: String, result: JsonValue },
    ToolError { id: String, error_text: String },
    TimeoutFired { id: u64 },
    Terminate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PendingRuntimeMode {
    Continue,
    PauseUntilResumed,
}

#[derive(Debug)]
pub(crate) enum RuntimeControlCommand {
    Resume,
    Terminate,
}

#[derive(Debug)]
pub(crate) enum RuntimeEvent {
    Started,
    Pending,
    ContentItem(FunctionCallOutputContentItem),
    YieldRequested,
    ToolCall {
        id: String,
        name: ToolName,
        kind: CodeModeToolKind,
        input: Option<JsonValue>,
    },
    Result {
        error_text: Option<String>,
    },
}

#[cfg(test)]
pub(crate) fn spawn_runtime(
    request: ExecuteRequest,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    pending_mode: PendingRuntimeMode,
) -> Result<
    (
        std_mpsc::Sender<RuntimeCommand>,
        std_mpsc::Sender<RuntimeControlCommand>,
        v8::IsolateHandle,
    ),
    String,
> {
    let (command, control, isolate, _join) =
        spawn_runtime_with_options(request, event_tx, pending_mode, false)?;
    Ok((command, control, isolate))
}

pub(crate) fn spawn_runtime_joinable(
    request: ExecuteRequest,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    pending_mode: PendingRuntimeMode,
) -> Result<(std_mpsc::Sender<RuntimeCommand>, std_mpsc::Sender<RuntimeControlCommand>, v8::IsolateHandle, thread::JoinHandle<()>), String> {
    spawn_runtime_with_options(request, event_tx, pending_mode, true)
}

/// A command sent to a persistent-session runtime thread.
pub(crate) enum PersistentCommand {
    /// Run one exec unit to completion (or termination).
    ///
    /// The thread creates the per-unit runtime-command channel and returns its
    /// sender through `command_tx_out` so the caller can feed tool responses and
    /// timeouts back while this unit runs.
    Execute {
        source: String,
        event_tx: mpsc::UnboundedSender<RuntimeEvent>,
        enabled_tools: Vec<EnabledToolMetadata>,
        command_tx_out: std_mpsc::Sender<std_mpsc::Sender<RuntimeCommand>>,
        /// Shared slot the thread fills with the current unit's command sender
        /// so a destroy can send `Terminate` and unblock a unit parked in
        /// `next_runtime_command`.
        current_command: std::sync::Arc<std::sync::Mutex<Option<std_mpsc::Sender<RuntimeCommand>>>>,
        /// Set by a concurrent destroy before it queues `Destroy`; the thread
        /// checks it at unit start so an already-queued `Execute` does not run
        /// on a session that is being torn down.
        destroyed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    },
    /// Tear down the thread and drop the isolate.
    Destroy,
}

/// Handle to a live persistent-session runtime thread.
pub(crate) struct PersistentSessionHandle {
    pub(crate) command_tx: std_mpsc::Sender<PersistentCommand>,
    pub(crate) isolate_handle: v8::IsolateHandle,
    pub(crate) join: Option<thread::JoinHandle<()>>,
}

/// Spawn a runtime thread that keeps one isolate/context alive and runs one exec
/// unit per `PersistentCommand::Execute`.
///
/// The isolate and context are created once, so `globalThis` survives between
/// commands. Each command resets per-execution bookkeeping (`output_bytes`,
/// `output_items`, pending tool calls/timeouts, `exit_requested`, ...).
pub(crate) fn spawn_persistent_session() -> Result<PersistentSessionHandle, String> {
    initialize_v8()?;

    let (command_tx, command_rx) = std_mpsc::channel::<PersistentCommand>();
    let (isolate_handle_tx, isolate_handle_rx) = std_mpsc::sync_channel(1);

    let join = thread::spawn(move || run_persistent_session(command_rx, isolate_handle_tx));

    let isolate_handle = match isolate_handle_rx.recv() {
        Ok(handle) => handle,
        Err(_) => {
            return match join.join() {
                Ok(()) => Err("failed to initialize persistent code mode runtime".to_string()),
                Err(_) => {
                    Err("persistent code mode runtime panicked during initialization".to_string())
                }
            };
        }
    };
    Ok(PersistentSessionHandle {
        command_tx,
        isolate_handle,
        join: Some(join),
    })
}

fn run_persistent_session(
    command_rx: std_mpsc::Receiver<PersistentCommand>,
    isolate_handle_tx: std_mpsc::SyncSender<v8::IsolateHandle>,
) {
    let isolate = &mut v8::Isolate::new(v8::CreateParams::default());
    let isolate_handle = isolate.thread_safe_handle();
    if isolate_handle_tx.send(isolate_handle).is_err() {
        return;
    }
    isolate.set_host_import_module_dynamically_callback(module_loader::dynamic_import_callback);

    v8::scope!(let scope, isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);

    // Placeholder state so `install_globals` (which reads `enabled_tools`) can
    // run once; every execute command replaces it in place.
    let (placeholder_events, _placeholder_events_rx) = mpsc::unbounded_channel();
    let (placeholder_commands, _placeholder_commands_rx) = std_mpsc::channel();
    scope.set_slot(RuntimeState {
        background: true,
        yield_sent: std::cell::Cell::new(false),
        output_bytes: std::cell::Cell::new(0),
        output_items: std::cell::Cell::new(0),
        output_truncated: std::cell::Cell::new(false),
        event_tx: placeholder_events,
        pending_tool_calls: HashMap::new(),
        pending_timeouts: HashMap::new(),
        enabled_tools: Vec::new(),
        next_tool_call_id: 1,
        next_timeout_id: 1,
        runtime_command_tx: placeholder_commands,
        exit_requested: false,
    });
    if globals::install_globals(scope).is_err() {
        return;
    }

    while let Ok(command) = command_rx.recv() {
        let PersistentCommand::Execute {
            source,
            event_tx,
            enabled_tools,
            command_tx_out,
            current_command,
            destroyed,
        } = command
        else {
            break;
        };

        // A destroy that raced this `Execute` already removed the session; do
        // not start a unit on a thread that is being torn down.
        if destroyed.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }

        let (runtime_command_tx, runtime_command_rx) = std_mpsc::channel::<RuntimeCommand>();
        let (_control_tx, control_rx) = std_mpsc::channel::<RuntimeControlCommand>();
        // Publish the current unit's command sender before handing the unit to
        // the caller, so any admitted unit is interruptible by a destroy. A
        // leftover sender on the caller-gone path is harmless: the next unit
        // overwrites it and a destroy's `Terminate` to a dropped channel is a
        // no-op.
        if let Ok(mut slot) = current_command.lock() {
            *slot = Some(runtime_command_tx.clone());
        }
        // Re-check after publishing: a destroy may have set `destroyed` between
        // our first check and the publish, in which case it could not have seen
        // this unit's sender. Bail before running so it is not orphaned.
        if destroyed.load(std::sync::atomic::Ordering::Acquire) {
            if let Ok(mut slot) = current_command.lock() {
                *slot = None;
            }
            break;
        }
        if command_tx_out.send(runtime_command_tx.clone()).is_err() {
            // The caller went away; clear the published sender and skip this
            // unit but keep the session alive.
            if let Ok(mut slot) = current_command.lock() {
                *slot = None;
            }
            continue;
        }
        if let Some(state) = scope.get_slot_mut::<RuntimeState>() {
            state.reset_for_execution(true, event_tx.clone(), enabled_tools, runtime_command_tx);
        }
        // Drain microtasks left by the previous unit before starting the next.
        scope.perform_microtask_checkpoint();
        // A previous unit may have terminated execution; allow this one to run.
        scope.cancel_terminate_execution();
        // Reinstall the helper globals so `tools`/`ALL_TOOLS` reflect this
        // unit's enabled tools. This preserves `globalThis` user properties while
        // refreshing the built-in helpers.
        if let Err(error_text) = globals::install_globals(scope) {
            send_result(&event_tx, Some(error_text));
            continue;
        }

        evaluate_until_complete(
            scope,
            &source,
            &event_tx,
            &runtime_command_rx,
            &control_rx,
            PendingRuntimeMode::Continue,
            true,
        );
        if let Ok(mut slot) = current_command.lock() {
            *slot = None;
        }
    }
}

pub(crate) fn spawn_legacy_runtime_joinable(
    request: ExecuteRequest,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    pending_mode: PendingRuntimeMode,
) -> Result<(std_mpsc::Sender<RuntimeCommand>, std_mpsc::Sender<RuntimeControlCommand>, v8::IsolateHandle, thread::JoinHandle<()>), String> {
    spawn_runtime_with_options(request, event_tx, pending_mode, false)
}

fn spawn_runtime_with_options(
    request: ExecuteRequest,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    pending_mode: PendingRuntimeMode,
    background: bool,
) -> Result<(std_mpsc::Sender<RuntimeCommand>, std_mpsc::Sender<RuntimeControlCommand>, v8::IsolateHandle, thread::JoinHandle<()>), String> {
    initialize_v8()?;

    let (command_tx, command_rx) = std_mpsc::channel();
    let (control_tx, control_rx) = std_mpsc::channel();
    let runtime_command_tx = command_tx.clone();
    let (isolate_handle_tx, isolate_handle_rx) = std_mpsc::sync_channel(1);
    let enabled_tools = request
        .enabled_tools
        .iter()
        .map(enabled_tool_metadata)
        .collect::<Vec<_>>();
    let config = RuntimeConfig {
        background,
        enabled_tools,
        source: request.source,
    };

    let join = thread::spawn(move || {
        run_runtime(
            config,
            event_tx,
            command_rx,
            control_rx,
            pending_mode,
            isolate_handle_tx,
            runtime_command_tx,
        );
    });

    let isolate_handle = match isolate_handle_rx.recv() {
        Ok(handle) => handle,
        Err(_) => {
            return match join.join() {
                Ok(()) => Err("failed to initialize code mode runtime".to_string()),
                Err(_) => Err("code mode runtime panicked during initialization".to_string()),
            };
        }
    };
    Ok((command_tx, control_tx, isolate_handle, join))
}

#[derive(Clone)]
struct RuntimeConfig {
    background: bool,
    enabled_tools: Vec<EnabledToolMetadata>,
    source: String,
}

pub(super) struct RuntimeState {
    background: bool,
    yield_sent: std::cell::Cell<bool>,
    output_bytes: std::cell::Cell<usize>,
    output_items: std::cell::Cell<usize>,
    output_truncated: std::cell::Cell<bool>,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    pending_tool_calls: HashMap<String, v8::Global<v8::PromiseResolver>>,
    pending_timeouts: HashMap<u64, timers::ScheduledTimeout>,
    enabled_tools: Vec<EnabledToolMetadata>,
    next_tool_call_id: u64,
    next_timeout_id: u64,
    runtime_command_tx: std_mpsc::Sender<RuntimeCommand>,
    exit_requested: bool,
}

impl RuntimeState {
    fn emit_content(&self, item: FunctionCallOutputContentItem) {
        let bytes = match &item {
            FunctionCallOutputContentItem::InputText { text } => text.len(),
            FunctionCallOutputContentItem::InputImage { image_url, .. } => image_url.len(),
        };
        if self.output_truncated.get() {
            return;
        }
        if bytes > 1_048_512usize.saturating_sub(self.output_bytes.get())
            || self.output_items.get() >= 127
        {
            self.output_truncated.set(true);
            let _ = self.event_tx.send(RuntimeEvent::ContentItem(
                FunctionCallOutputContentItem::InputText {
                    text: "[exec output truncated: lifetime output limit reached]".to_string(),
                },
            ));
            return;
        }
        self.output_bytes.set(self.output_bytes.get() + bytes);
        self.output_items.set(self.output_items.get() + 1);
        let _ = self.event_tx.send(RuntimeEvent::ContentItem(item));
    }

    /// Reset the per-execution bookkeeping while keeping the isolate/context
    /// (and therefore `globalThis`) intact for a reused session.
    fn reset_for_execution(
        &mut self,
        background: bool,
        event_tx: mpsc::UnboundedSender<RuntimeEvent>,
        enabled_tools: Vec<EnabledToolMetadata>,
        runtime_command_tx: std_mpsc::Sender<RuntimeCommand>,
    ) {
        self.background = background;
        self.yield_sent.set(false);
        self.output_bytes.set(0);
        self.output_items.set(0);
        self.output_truncated.set(false);
        self.event_tx = event_tx;
        self.pending_tool_calls.clear();
        self.pending_timeouts.clear();
        self.enabled_tools = enabled_tools;
        self.next_tool_call_id = 1;
        self.next_timeout_id = 1;
        self.runtime_command_tx = runtime_command_tx;
        self.exit_requested = false;
    }
}

pub(super) enum CompletionState {
    Pending,
    Completed {
        error_text: Option<String>,
    },
}

fn initialize_v8() -> Result<(), String> {
    static PLATFORM: OnceLock<Result<v8::SharedRef<v8::Platform>, String>> = OnceLock::new();

    match PLATFORM.get_or_init(|| {
        v8::icu::set_common_data_77(deno_core_icudata::ICU_DATA)
            .map_err(|error_code| format!("failed to initialize ICU data: {error_code}"))?;
        let platform = v8::new_default_platform(0, false).make_shared();
        v8::V8::initialize_platform(platform.clone());
        v8::V8::initialize();
        Ok(platform)
    }) {
        Ok(_) => Ok(()),
        Err(error_text) => Err(error_text.clone()),
    }
}

fn run_runtime(
    config: RuntimeConfig,
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    command_rx: std_mpsc::Receiver<RuntimeCommand>,
    control_rx: std_mpsc::Receiver<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
    isolate_handle_tx: std_mpsc::SyncSender<v8::IsolateHandle>,
    runtime_command_tx: std_mpsc::Sender<RuntimeCommand>,
) {
    let isolate = &mut v8::Isolate::new(v8::CreateParams::default());
    let isolate_handle = isolate.thread_safe_handle();
    if isolate_handle_tx.send(isolate_handle).is_err() {
        return;
    }
    isolate.set_host_import_module_dynamically_callback(module_loader::dynamic_import_callback);

    v8::scope!(let scope, isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);

    scope.set_slot(RuntimeState {
        background: config.background,
        yield_sent: std::cell::Cell::new(false),
        output_bytes: std::cell::Cell::new(0),
        output_items: std::cell::Cell::new(0),
        output_truncated: std::cell::Cell::new(false),
        event_tx: event_tx.clone(),
        pending_tool_calls: HashMap::new(),
        pending_timeouts: HashMap::new(),
        enabled_tools: config.enabled_tools,
        next_tool_call_id: 1,
        next_timeout_id: 1,
        runtime_command_tx,
        exit_requested: false,
    });

    if let Err(error_text) = globals::install_globals(scope) {
        send_result(&event_tx, Some(error_text));
        return;
    }

    evaluate_until_complete(
        scope,
        &config.source,
        &event_tx,
        &command_rx,
        &control_rx,
        pending_mode,
        config.background,
    );
}

/// Run one exec unit to completion (or termination) on an already-initialized
/// scope, emitting `Started`/`ContentItem`/`ToolCall`/`Result` events.
///
/// Shared by the one-shot runtime and the persistent-session thread so a reused
/// isolate can run many exec units without rebuilding the context.
fn evaluate_until_complete(
    scope: &mut v8::PinScope<'_, '_>,
    source: &str,
    event_tx: &mpsc::UnboundedSender<RuntimeEvent>,
    command_rx: &std_mpsc::Receiver<RuntimeCommand>,
    control_rx: &std_mpsc::Receiver<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
    background: bool,
) {
    let _ = event_tx.send(RuntimeEvent::Started);

    let pending_promise = match module_loader::evaluate_main_module(scope, source) {
        Ok(pending_promise) => pending_promise,
        Err(error_text) => {
            capture_scope_send_error(event_tx, Some(error_text));
            return;
        }
    };

    match module_loader::completion_state(scope, pending_promise.as_ref()) {
        CompletionState::Completed { error_text } => {
            send_result(event_tx, error_text);
            return;
        }
        CompletionState::Pending => {}
    }

    let mut pending_promise = pending_promise;
    while let Some(command) =
        next_runtime_command(event_tx, command_rx, control_rx, pending_mode, background)
    {
        match command {
            RuntimeCommand::Terminate => break,
            RuntimeCommand::ToolResponse { id, result } => {
                if let Err(error_text) =
                    module_loader::resolve_tool_response(scope, &id, Ok(result))
                {
                    capture_scope_send_error(event_tx, Some(error_text));
                    return;
                }
            }
            RuntimeCommand::ToolError { id, error_text } => {
                if let Err(runtime_error) =
                    module_loader::resolve_tool_response(scope, &id, Err(error_text))
                {
                    capture_scope_send_error(event_tx, Some(runtime_error));
                    return;
                }
            }
            RuntimeCommand::TimeoutFired { id } => {
                if let Err(runtime_error) = timers::invoke_timeout_callback(scope, id) {
                    capture_scope_send_error(event_tx, Some(runtime_error));
                    return;
                }
            }
        }

        scope.perform_microtask_checkpoint();
        match module_loader::completion_state(scope, pending_promise.as_ref()) {
            CompletionState::Completed { error_text } => {
                send_result(event_tx, error_text);
                return;
            }
            CompletionState::Pending => {}
        }

        if let Some(promise) = pending_promise.as_ref() {
            let promise = v8::Local::new(scope, promise);
            if promise.state() != v8::PromiseState::Pending {
                pending_promise = None;
            }
        }
    }
}

fn next_runtime_command(
    event_tx: &mpsc::UnboundedSender<RuntimeEvent>,
    command_rx: &std_mpsc::Receiver<RuntimeCommand>,
    control_rx: &std_mpsc::Receiver<RuntimeControlCommand>,
    pending_mode: PendingRuntimeMode,
    background: bool,
) -> Option<RuntimeCommand> {
    loop {
        match command_rx.try_recv() {
            Ok(command) => return Some(command),
            Err(std_mpsc::TryRecvError::Disconnected) => return None,
            Err(std_mpsc::TryRecvError::Empty) => {}
        }

        if !background {
            let _ = event_tx.send(RuntimeEvent::Pending);
        }
        match pending_mode {
            PendingRuntimeMode::Continue => return command_rx.recv().ok(),
            PendingRuntimeMode::PauseUntilResumed => match control_rx.recv().ok()? {
                RuntimeControlCommand::Resume => continue,
                RuntimeControlCommand::Terminate => return Some(RuntimeCommand::Terminate),
            },
        }
    }
}

fn capture_scope_send_error(
    event_tx: &mpsc::UnboundedSender<RuntimeEvent>,
    error_text: Option<String>,
) {
    send_result(event_tx, error_text);
}

fn send_result(
    event_tx: &mpsc::UnboundedSender<RuntimeEvent>,
    error_text: Option<String>,
) {
    let _ = event_tx.send(RuntimeEvent::Result {
        error_text: error_text.map(bound_error),
    });
}

pub(crate) fn bound_error(mut error: String) -> String {
    const MAX_ERROR_BYTES: usize = 4096;
    const MARKER: &str = "\n[exec error truncated]";
    if error.len() > MAX_ERROR_BYTES {
        let mut end = MAX_ERROR_BYTES - MARKER.len();
        while !error.is_char_boundary(end) { end -= 1; }
        error.truncate(end);
        error.push_str(MARKER);
    }
    error
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use pretty_assertions::assert_eq;
    use tokio::sync::mpsc;

    use super::PendingRuntimeMode;
    use super::RuntimeCommand;
    use super::RuntimeControlCommand;
    use super::RuntimeEvent;
    use super::spawn_runtime;

    #[tokio::test]
    async fn terminal_error_is_bounded_before_event_channel_admission() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        super::send_result(&tx, Some("🦀".repeat(20_000)));
        let RuntimeEvent::Result { error_text: Some(error), .. } = rx.recv().await.unwrap() else {
            panic!("expected terminal error");
        };
        assert!(error.len() <= 4096);
        assert!(error.starts_with("🦀"));
        assert!(error.ends_with("\n[exec error truncated]"));
        assert_eq!(error.matches("[exec error truncated]").count(), 1);
        assert!(rx.try_recv().is_err());
    }
    use crate::ExecuteRequest;
    use crate::FunctionCallOutputContentItem;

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

    #[tokio::test]
    async fn terminate_execution_stops_cpu_bound_module() {
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let (_runtime_tx, _runtime_control_tx, runtime_terminate_handle) = spawn_runtime(
            execute_request("while (true) {}"),
            event_tx,
            PendingRuntimeMode::Continue,
        )
        .unwrap();

        let started_event = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(started_event, RuntimeEvent::Started));

        assert!(runtime_terminate_handle.terminate_execution());

        let result_event = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let RuntimeEvent::Result { error_text } = result_event else {
            panic!("expected runtime result after termination");
        };
        assert!(error_text.is_some());

        assert!(
            tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn pending_mode_freezes_runtime_commands_until_resume() {
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let (runtime_tx, runtime_control_tx, _runtime_terminate_handle) = spawn_runtime(
            execute_request(
                r#"
await new Promise((resolve) => setTimeout(resolve, 60_000));
text("after");
await new Promise(() => {});
"#,
            ),
            event_tx,
            PendingRuntimeMode::PauseUntilResumed,
        )
        .unwrap();

        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
                .await
                .unwrap()
                .unwrap(),
            RuntimeEvent::Started
        ));
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
                .await
                .unwrap()
                .unwrap(),
            RuntimeEvent::Pending
        ));

        runtime_tx
            .send(RuntimeCommand::TimeoutFired { id: 1 })
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), event_rx.recv())
                .await
                .is_err()
        );

        runtime_control_tx
            .send(RuntimeControlCommand::Resume)
            .unwrap();

        let content_event = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let RuntimeEvent::ContentItem(FunctionCallOutputContentItem::InputText { text }) =
            content_event
        else {
            panic!("expected resumed runtime output");
        };
        assert_eq!(text, "after");
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
                .await
                .unwrap()
                .unwrap(),
            RuntimeEvent::Pending
        ));

        runtime_control_tx
            .send(RuntimeControlCommand::Terminate)
            .unwrap();
    }
}
