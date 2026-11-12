//! Opt-in, payload-free diagnostics for a single provider wait boundary.
use std::time::Instant;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Called once by the app-server with its resolved home, before accepting requests.
#[doc(hidden)]
pub fn initialize_provider_phase_trace(home: &Path) -> bool {
    let enabled = marker_enabled(home);
    ENABLED.store(enabled, Ordering::Relaxed);
    enabled
}

fn marker_enabled(home: &Path) -> bool {
    std::fs::read(home.join("diagnostics/provider-phase-trace.flag"))
        .is_ok_and(|contents| contents == b"1")
}

/// A diagnostic scope, not a deadline. Dropping a pending future closes its scope.
#[doc(hidden)]
pub struct ProviderPhase {
    phase: &'static str,
    started: Instant,
    outcome: &'static str,
    enabled: bool,
    span: tracing::Span,
    attempt: Option<model_service_api::ProviderAttemptContext>,
    connection_reused: Option<bool>,
}

impl ProviderPhase {
    pub(crate) fn task_span() -> tracing::Span {
        if ENABLED.load(Ordering::Relaxed) {
            // The SQLite layer filters out INFO/TRACE spans. A spawned task
            // entering only such a span has no enabled span on its stack,
            // even when that span has a WARN request ancestor.
            tracing::warn_span!(
                target: "codex_otel.trace_safe.phase",
                "provider_phase_task",
            )
        } else {
            tracing::Span::current()
        }
    }

    pub(crate) fn attempt_event(
        phase: &'static str,
        outcome: &'static str,
        context: model_service_api::ProviderAttemptContext,
    ) {
        if ENABLED.load(Ordering::Relaxed) {
            tracing::warn!(
                target: "codex_otel.trace_safe.phase",
                event = "provider_phase",
                phase,
                boundary = outcome,
                logical_request_id = context.logical_request_id,
                send_ordinal = context.send_ordinal,
            );
        }
    }

    pub fn request_span(thread_id: &str, turn_id: &str) -> tracing::Span {
        if ENABLED.load(Ordering::Relaxed) {
            tracing::warn_span!(
                target: "codex_otel.trace_safe.phase",
                "provider_request_phase",
                thread_id,
                turn_id,
            )
        } else {
            tracing::Span::none()
        }
    }

    pub fn start(phase: &'static str) -> Self {
        let scope = Self {
            phase,
            started: Instant::now(),
            outcome: "dropped",
            enabled: ENABLED.load(Ordering::Relaxed),
            span: tracing::Span::current(),
            attempt: None,
            connection_reused: None,
        };
        scope.emit("start");
        scope
    }

    pub(crate) fn start_attempt(
        phase: &'static str,
        context: model_service_api::ProviderAttemptContext,
        connection_reused: bool,
    ) -> Self {
        let scope = Self {
            phase,
            started: Instant::now(),
            outcome: "dropped",
            enabled: ENABLED.load(Ordering::Relaxed),
            span: tracing::Span::current(),
            attempt: Some(context),
            connection_reused: Some(connection_reused),
        };
        scope.emit("start");
        scope
    }

    pub fn finish(mut self, outcome: &'static str) {
        self.outcome = outcome;
    }

    fn emit(&self, boundary: &'static str) {
        if self.enabled {
            self.span.in_scope(|| {
                tracing::warn!(
                    target: "codex_otel.trace_safe.phase",
                    event = "provider_phase",
                    phase = self.phase,
                    boundary,
                    elapsed_ms = self.started.elapsed().as_millis() as u64,
                    logical_request_id = self.attempt.map(|context| context.logical_request_id),
                    send_ordinal = self.attempt.map(|context| context.send_ordinal),
                    connection_reused = self.connection_reused,
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_marker_is_exact_and_fail_closed() {
        let home = tempfile::tempdir().unwrap();
        assert!(!marker_enabled(home.path()));
        std::fs::create_dir(home.path().join("diagnostics")).unwrap();
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        for content in [b"".as_slice(), b"true", b"1\n", b" 1", b"0", b"11"] {
            std::fs::write(&flag, content).unwrap();
            assert!(!marker_enabled(home.path()));
        }
        std::fs::write(&flag, b"1").unwrap();
        assert!(marker_enabled(home.path()));
        std::fs::remove_file(&flag).unwrap();
        std::fs::create_dir(&flag).unwrap();
        assert!(!marker_enabled(home.path()));
    }
}

impl Drop for ProviderPhase {
    fn drop(&mut self) {
        self.emit(self.outcome);
    }
}
