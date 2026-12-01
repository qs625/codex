//! Opt-in gate for thread-store read phase diagnostics.
//!
//! `thread-store` must not depend on `model-service` (that would pull the
//! provider stack into every storage consumer), so the host injects the
//! cheap performance-timings gate once at startup. Until then, and in every
//! non-diagnostic run, this is a single relaxed atomic load returning `false`,
//! so callers can guard clock reads behind it and pay nothing extra.

use std::sync::OnceLock;

static HOOK: OnceLock<fn() -> bool> = OnceLock::new();

/// Installs the host gate. Later calls are ignored; the first host wins.
pub fn install_phase_trace_hook(hook: fn() -> bool) {
    let _ = HOOK.set(hook);
}

/// Whether opt-in phase diagnostics are enabled for this process.
pub(crate) fn phase_trace_enabled() -> bool {
    HOOK.get().is_some_and(|hook| hook())
}
