mod runtime;
mod service;
mod background;

// Production default is the fixed 10s. Tests may shrink the foreground handoff
// via a thread-local override (this crate's current-thread unit tests) or a
// process-wide override (downstream crates' multi-thread tests).
static EXEC_YIELD_TIME_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_EXEC_YIELD_TIME_MS);

thread_local! {
    static EXEC_YIELD_TIME_OVERRIDE: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}

/// Effective foreground-yield timeout for `exec`.
///
/// Production always uses the fixed [`DEFAULT_EXEC_YIELD_TIME_MS`]; the model
/// cannot influence it. A thread-local override (this crate's tests) or a
/// process-wide override (downstream tests) may shrink it so timing-sensitive
/// fixtures do not have to wait the full 10s to observe a background handoff.
pub(crate) fn effective_exec_yield_time_ms() -> u64 {
    if let Some(overridden) = EXEC_YIELD_TIME_OVERRIDE.with(std::cell::Cell::get) {
        return overridden;
    }
    EXEC_YIELD_TIME_MS.load(std::sync::atomic::Ordering::Relaxed)
}

/// RAII per-thread foreground-yield override (this crate's tests only).
///
/// Restores the previous thread-local value on drop so a reused test thread
/// cannot leak a short yield into a later fixture.
#[cfg(test)]
pub(crate) struct ExecYieldThreadGuard(Option<u64>);

#[cfg(test)]
impl Drop for ExecYieldThreadGuard {
    fn drop(&mut self) {
        EXEC_YIELD_TIME_OVERRIDE.with(|cell| cell.set(self.0));
    }
}

/// Set a per-thread foreground-yield override (this crate's tests only).
#[cfg(test)]
pub(crate) fn set_thread_exec_yield_time_ms_for_test(ms: u64) -> ExecYieldThreadGuard {
    let previous = EXEC_YIELD_TIME_OVERRIDE.with(|cell| cell.replace(Some(ms)));
    ExecYieldThreadGuard(previous)
}

/// RAII process-wide override of the foreground-yield timeout, for tests only.
///
/// Restores the previous value on drop. Because the timeout is process-wide,
/// tests that use this must serialize against each other (e.g. with
/// `serial_test` under a shared key) so two fixtures cannot observe each
/// other's value.
#[doc(hidden)]
pub struct ExecYieldTimeGuard(u64);

impl Drop for ExecYieldTimeGuard {
    fn drop(&mut self) {
        EXEC_YIELD_TIME_MS.store(self.0, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Process-wide override of the foreground-yield timeout, for tests only.
///
/// Defaults to [`DEFAULT_EXEC_YIELD_TIME_MS`] and is never changed in
/// production, so model-facing behavior is unaffected. Exposed as a
/// `#[doc(hidden)]` hook so downstream crates' tests (e.g. `thread-service`)
/// can shrink the yield without waiting the full 10s. Hold the returned guard
/// for the fixture's lifetime to restore the previous value on drop.
#[doc(hidden)]
pub fn set_exec_yield_time_ms_for_test(ms: u64) -> ExecYieldTimeGuard {
    let previous = EXEC_YIELD_TIME_MS.swap(ms, std::sync::atomic::Ordering::Relaxed);
    ExecYieldTimeGuard(previous)
}

pub use codex_code_mode_api::CODE_MODE_PRAGMA_PREFIX;
pub use codex_code_mode_api::CANCEL_TOOL_NAME;
pub use codex_code_mode_api::CodeModeBoxFuture;
pub use codex_code_mode_api::CodeModeExecutionError;
pub use codex_code_mode_api::CodeModeExecutionFuture;
pub use codex_code_mode_api::CodeModeBoxResultFuture;
pub use codex_code_mode_api::CodeModeNestedToolCall;
pub use codex_code_mode_api::CodeModeRuntimeFactory;
pub use codex_code_mode_api::CodeModeRuntimeService;
pub use codex_code_mode_api::CodeModeToolKind;
pub use codex_code_mode_api::CodeModeTurnHost;
pub use codex_code_mode_api::CodeModeTurnWorker;
pub use codex_code_mode_api::DEFAULT_EXEC_YIELD_TIME_MS;
pub use codex_code_mode_api::DEFAULT_IMAGE_DETAIL;
pub use codex_code_mode_api::DEFAULT_MAX_OUTPUT_TOKENS_PER_EXEC_CALL;
pub use codex_code_mode_api::DEFAULT_WAIT_YIELD_TIME_MS;
pub(crate) use codex_code_mode_api::EnabledToolMetadata;
pub use codex_code_mode_api::ExecuteRequest;
pub use codex_code_mode_api::FunctionCallOutputContentItem;
pub use codex_code_mode_api::ImageDetail;
pub use codex_code_mode_api::PUBLIC_TOOL_NAME;
pub use codex_code_mode_api::RuntimeResponse;
pub use codex_code_mode_api::ToolDefinition;
pub use codex_code_mode_api::ToolNamespaceDescription;
pub use codex_code_mode_api::augment_tool_definition;
pub use codex_code_mode_api::build_exec_tool_description;
pub use codex_code_mode_api::build_cancel_tool_description;
pub(crate) use codex_code_mode_api::enabled_tool_metadata;
pub use codex_code_mode_api::is_code_mode_nested_tool;
pub use codex_code_mode_api::normalize_code_mode_identifier;
pub use codex_code_mode_api::parse_exec_source;
pub use codex_code_mode_api::render_code_mode_sample;
pub use codex_code_mode_api::render_json_schema_to_typescript;
pub use runtime::ExecuteToPendingOutcome;
pub use runtime::WaitToPendingOutcome;
pub use runtime::WaitToPendingRequest;
pub use service::CodeModeService;
pub use service::V8CodeModeRuntimeFactory;
