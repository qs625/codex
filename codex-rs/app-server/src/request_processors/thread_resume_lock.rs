use super::*;

/// T69-61: every cold-start path that takes the per-thread resume lock is
/// bounded. `turn/start` already waited at most 10s; `thread/read` and
/// `thread/input` waited forever, so one stuck resume holder could wedge both
/// for good (and with them the thread's whole MCP connection).
pub(crate) const THREAD_RESUME_LOCK_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(10);
/// A wait at or above this is logged as a WARN so contention shows up before
/// it turns into a timeout.
pub(crate) const THREAD_RESUME_LOCK_SLOW_WARN: std::time::Duration =
    std::time::Duration::from_secs(2);

/// Wait for the per-thread resume lock with the shared budget. On timeout the
/// caller gets a typed, phase-tagged error instead of hanging; a slow (but
/// successful) wait is reported at WARN for diagnosis.
pub(super) async fn acquire_thread_resume_lock<'a>(
    lock: &'a tokio::sync::Mutex<bool>,
    thread_id: &str,
    phase: &str,
) -> Result<tokio::sync::MutexGuard<'a, bool>, JSONRPCErrorError> {
    acquire_thread_resume_lock_with_timeout(
        lock,
        thread_id,
        phase,
        THREAD_RESUME_LOCK_TIMEOUT,
        THREAD_RESUME_LOCK_SLOW_WARN,
    )
    .await
}

async fn acquire_thread_resume_lock_with_timeout<'a>(
    lock: &'a tokio::sync::Mutex<bool>,
    thread_id: &str,
    phase: &str,
    timeout: std::time::Duration,
    slow_warn: std::time::Duration,
) -> Result<tokio::sync::MutexGuard<'a, bool>, JSONRPCErrorError> {
    let started = std::time::Instant::now();
    match tokio::time::timeout(timeout, lock.lock()).await {
        Ok(guard) => {
            let waited = started.elapsed();
            if waited >= slow_warn {
                tracing::warn!(
                    target: "app_server.performance",
                    event = "thread_resume_lock_slow",
                    thread_id,
                    phase,
                    wait_ms = waited.as_secs_f64() * 1000.0,
                    "waited for thread resume lock"
                );
            }
            Ok(guard)
        }
        Err(_) => {
            tracing::warn!(
                target: "app_server.performance",
                event = "thread_resume_lock_timeout",
                thread_id,
                phase,
                timeout_ms = timeout.as_secs_f64() * 1000.0,
                "timed out waiting for thread resume lock"
            );
            Err(thread_resume_lock_timeout_error(thread_id, phase, timeout))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn resume_lock_wait_times_out_with_a_phase_tagged_error() {
        let lock = tokio::sync::Mutex::new(false);
        let _held = lock.lock().await;
        let error = acquire_thread_resume_lock_with_timeout(
            &lock,
            "thread-1",
            "thread/read",
            Duration::from_millis(10),
            Duration::from_secs(60),
        )
        .await
        .expect_err("a held resume lock must time out");
        assert!(
            error
                .message
                .contains("timed out after 10ms waiting for thread resume lock (thread/read) for thread thread-1"),
            "unexpected error message: {}",
            error.message
        );
    }

    #[tokio::test]
    async fn resume_lock_wait_returns_the_guard_when_it_frees_in_time() {
        let lock = tokio::sync::Mutex::new(false);
        let guard = acquire_thread_resume_lock_with_timeout(
            &lock,
            "thread-1",
            "thread/input",
            Duration::from_secs(1),
            Duration::from_secs(60),
        )
        .await
        .expect("an unlocked resume lock must be acquired");
        drop(guard);
    }
}
