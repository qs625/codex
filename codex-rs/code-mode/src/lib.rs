mod runtime;
mod service;
mod background;

/// Effective foreground-yield timeout for `exec`.
///
/// Production always uses the fixed [`DEFAULT_EXEC_YIELD_TIME_MS`]; the model
/// cannot influence it and there is no runtime override in production. Test
/// builds may shrink it (via `set_exec_yield_time_ms_for_test` /
/// `set_thread_exec_yield_time_ms_for_test`) so timing-sensitive fixtures do
/// not wait the full 10s.
pub(crate) fn effective_exec_yield_time_ms() -> u64 {
    #[cfg(any(test, feature = "test-support"))]
    {
        #[cfg(test)]
        {
            if let Some(overridden) = exec_yield_override::thread_override() {
                return overridden;
            }
        }
        exec_yield_override::process_override().unwrap_or(DEFAULT_EXEC_YIELD_TIME_MS)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        DEFAULT_EXEC_YIELD_TIME_MS
    }
}

/// Test-only override machinery, compiled out of production builds.
#[cfg(any(test, feature = "test-support"))]
mod exec_yield_override {
    /// Sentinel meaning "no process override"; `u64::MAX` is never a real yield.
    const UNSET: u64 = u64::MAX;

    static PROCESS_OVERRIDE: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(UNSET);

    pub(super) fn process_override() -> Option<u64> {
        match PROCESS_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) {
            UNSET => None,
            value => Some(value),
        }
    }

    /// RAII process-wide override; restores the previous value on drop. Tests
    /// using this must serialize against each other (shared `serial_test` key).
    pub struct ExecYieldTimeGuard(u64);

    impl Drop for ExecYieldTimeGuard {
        fn drop(&mut self) {
            PROCESS_OVERRIDE.store(self.0, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub(crate) fn set_process(ms: u64) -> ExecYieldTimeGuard {
        let previous = PROCESS_OVERRIDE.swap(ms, std::sync::atomic::Ordering::Relaxed);
        ExecYieldTimeGuard(previous)
    }

    // The per-thread override is only used by this crate's own unit tests, so it
    // is `cfg(test)`-only. (It cannot be `pub(crate)`: in a downstream
    // `test-support` build it would be unused and trip `-D dead_code`.)
    #[cfg(test)]
    thread_local! {
        static THREAD_OVERRIDE: std::cell::Cell<Option<u64>> =
            const { std::cell::Cell::new(None) };
    }

    #[cfg(test)]
    pub(super) fn thread_override() -> Option<u64> {
        THREAD_OVERRIDE.with(std::cell::Cell::get)
    }

    /// RAII per-thread override; restores the previous thread-local on drop.
    #[cfg(test)]
    pub(crate) struct ExecYieldThreadGuard(Option<u64>);

    #[cfg(test)]
    impl Drop for ExecYieldThreadGuard {
        fn drop(&mut self) {
            THREAD_OVERRIDE.with(|cell| cell.set(self.0));
        }
    }

    #[cfg(test)]
    pub(crate) fn set_thread(ms: u64) -> ExecYieldThreadGuard {
        let previous = THREAD_OVERRIDE.with(|cell| cell.replace(Some(ms)));
        ExecYieldThreadGuard(previous)
    }
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use exec_yield_override::ExecYieldTimeGuard;
#[cfg(test)]
pub(crate) use exec_yield_override::ExecYieldThreadGuard;

/// Set a per-thread foreground-yield override (this crate's unit tests only).
#[cfg(test)]
pub(crate) fn set_thread_exec_yield_time_ms_for_test(ms: u64) -> ExecYieldThreadGuard {
    exec_yield_override::set_thread(ms)
}

/// Set a process-wide foreground-yield override (tests only).
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn set_exec_yield_time_ms_for_test(ms: u64) -> ExecYieldTimeGuard {
    exec_yield_override::set_process(ms)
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
