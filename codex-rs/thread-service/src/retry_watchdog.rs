//! Per-turn watchdog that bounds how long one turn may keep retrying a
//! failing model request.
//!
//! A provider may be configured with unlimited retries (`request_max_retries =
//! 0` / `stream_max_retries = 0`). Without a bound, a gateway that keeps
//! failing parks the turn — and every input queued behind it — forever. The
//! watchdog starts a single deadline on the first retryable failure of a
//! sampling attempt, shares it across every retry layer for that attempt
//! (transport request retries, sampling retries, staged compact retries), and
//! clears it again as soon as a sampling request completes successfully.
//!
//! While a response stream is open and making progress, the timer is disarmed
//! so a legitimately long generation is never interrupted; the deadline still
//! applies if that stream later fails retryably. A completed sampling request
//! clears the streak, so the next unrelated failure gets a fresh budget.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use model_service_api::RequestRetryObserver;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use transport_client_types::TransportError;

/// Total time one sampling attempt may spend retrying failed model requests
/// before the turn fails with a typed `RetryLimit` error.
///
/// The shared backoff schedule starts at 30s and doubles up to a 10-minute
/// ceiling, so 15 minutes covers one full capped wait plus several shorter
/// retries — enough for an ordinary gateway blip, while still guaranteeing the
/// turn and any queued input converge in bounded time.
pub(crate) const TURN_RETRY_TOTAL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Default)]
struct WatchdogState {
    deadline: Option<Instant>,
    /// Cancellation handle for the task sleeping toward `deadline`, if armed.
    timer: Option<CancellationToken>,
    /// Bumped whenever a pending timer must become a no-op.
    generation: u64,
    attempt: Option<AttemptState>,
}

#[derive(Debug)]
struct AttemptState {
    id: u64,
    token: CancellationToken,
}

/// Shared, non-resetting retry deadline for one sampling attempt.
#[derive(Debug, Default)]
pub(crate) struct RetryWatchdog {
    state: Mutex<WatchdogState>,
    next_attempt_id: AtomicU64,
    tripped: AtomicBool,
}

/// Registers an in-flight attempt's cancellation token with the watchdog for
/// as long as the guard lives.
pub(crate) struct AttemptGuard {
    watchdog: Arc<RetryWatchdog>,
    id: u64,
}

impl Drop for AttemptGuard {
    fn drop(&mut self) {
        self.watchdog.end_attempt(self.id);
    }
}

impl RetryWatchdog {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, WatchdogState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Register the cancellation token of the attempt that is about to run.
    ///
    /// If the shared deadline already elapsed, the attempt is cancelled right
    /// away so the caller observes a watchdog trip instead of starting another
    /// request.
    pub(crate) fn begin_attempt(self: &Arc<Self>, token: CancellationToken) -> AttemptGuard {
        let id = self.next_attempt_id.fetch_add(1, Ordering::SeqCst) + 1;
        let mut state = self.lock_state();
        state.attempt = Some(AttemptState { id, token });
        if state
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.trip_locked(&mut state);
        }
        drop(state);
        AttemptGuard {
            watchdog: Arc::clone(self),
            id,
        }
    }

    fn end_attempt(&self, id: u64) {
        let mut state = self.lock_state();
        if state
            .attempt
            .as_ref()
            .is_some_and(|attempt| attempt.id == id)
        {
            state.attempt = None;
        }
    }

    /// Record a retryable failure and (re)arm the shared retry deadline.
    ///
    /// The first failure starts the clock; later failures reuse the same
    /// deadline so accumulated backoff cannot extend the bound. Returns `true`
    /// when the deadline has already elapsed and the watchdog tripped.
    pub(crate) fn record_failure(self: &Arc<Self>) -> bool {
        let mut state = self.lock_state();
        let now = Instant::now();
        let deadline = *state
            .deadline
            .get_or_insert_with(|| now + TURN_RETRY_TOTAL_TIMEOUT);
        if now >= deadline {
            self.trip_locked(&mut state);
            return true;
        }
        if state.timer.is_none() {
            let timer = CancellationToken::new();
            state.timer = Some(timer.clone());
            let generation = state.generation;
            // Hold only a weak reference so dropping the last owner cancels
            // the sleeping task instead of keeping it alive until the deadline.
            let watchdog = Arc::downgrade(self);
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {
                        if let Some(watchdog) = watchdog.upgrade() {
                            watchdog.fire(deadline, generation);
                        }
                    }
                    _ = timer.cancelled() => {}
                }
            });
        }
        false
    }

    /// Disarm the timer while a response stream is open and making progress.
    ///
    /// The deadline is kept so a later retryable failure resumes the same
    /// bounded streak instead of getting a fresh budget.
    pub(crate) fn note_stream_open(&self) {
        let mut state = self.lock_state();
        state.generation = state.generation.wrapping_add(1);
        if let Some(timer) = state.timer.take() {
            timer.cancel();
        }
    }

    fn fire(&self, deadline: Instant, generation: u64) {
        let mut state = self.lock_state();
        if state.generation != generation || state.deadline != Some(deadline) {
            // The stream opened (timer disarmed), the streak was cleared, or a
            // newer timer superseded this one.
            return;
        }
        state.timer = None;
        self.trip_locked(&mut state);
    }

    fn trip_locked(&self, state: &mut WatchdogState) {
        self.tripped.store(true, Ordering::SeqCst);
        if let Some(timer) = state.timer.take() {
            timer.cancel();
        }
        if let Some(attempt) = state.attempt.as_ref() {
            attempt.token.cancel();
        }
    }

    /// Clear the retry streak once a sampling request completes successfully,
    /// so a later unrelated failure gets a fresh budget.
    pub(crate) fn record_success(&self) {
        let mut state = self.lock_state();
        state.deadline = None;
        state.generation = state.generation.wrapping_add(1);
        if let Some(timer) = state.timer.take() {
            timer.cancel();
        }
        self.tripped.store(false, Ordering::SeqCst);
    }

    /// Whether the watchdog cancelled the in-flight attempt because the retry
    /// deadline elapsed.
    pub(crate) fn tripped(&self) -> bool {
        self.tripped.load(Ordering::SeqCst)
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.lock_state().deadline
    }

    pub(crate) fn is_expired(&self) -> bool {
        self.lock_state()
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
    }

    /// Shorten a planned backoff so it never sleeps past the shared deadline.
    ///
    /// The retry card is emitted with this value, so the countdown the client
    /// renders matches the wait that actually happens.
    pub(crate) fn clamp_delay(&self, delay: Duration) -> Duration {
        match self.deadline() {
            Some(deadline) => delay.min(deadline.saturating_duration_since(Instant::now())),
            None => delay,
        }
    }
}

impl Drop for RetryWatchdog {
    fn drop(&mut self) {
        let mut state = self.lock_state();
        if let Some(timer) = state.timer.take() {
            timer.cancel();
        }
    }
}

/// Records transport-level retry attempts against the owning turn's watchdog.
///
/// Used by isolated staged-compact sampling, which otherwise would retry
/// inside the transport client with no turn-level retry loop to bound it.
pub(crate) struct RetryWatchdogObserver {
    watchdog: Arc<RetryWatchdog>,
}

impl RetryWatchdogObserver {
    pub(crate) fn new(watchdog: Arc<RetryWatchdog>) -> Self {
        Self { watchdog }
    }
}

impl RequestRetryObserver for RetryWatchdogObserver {
    fn on_request_retry_scheduled(
        &self,
        _retry_ordinal: u64,
        _delay: Duration,
        _error: &TransportError,
    ) {
        // If the deadline already elapsed, `record_failure` trips the watchdog
        // and cancels the current attempt's token; the caller's cancellation
        // wrapper then returns TurnAborted, which is mapped to RetryLimit.
        let _ = self.watchdog.record_failure();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn yield_until(mut cond: impl FnMut() -> bool) {
        for _ in 0..256 {
            if cond() {
                return;
            }
            tokio::task::yield_now().await;
        }
        assert!(cond(), "condition did not become true");
    }

    #[tokio::test(start_paused = true)]
    async fn deadline_starts_on_first_failure_and_is_shared() {
        let watchdog = Arc::new(RetryWatchdog::new());
        assert!(watchdog.deadline().is_none());
        assert!(!watchdog.record_failure());
        let first = watchdog.deadline().expect("deadline");
        tokio::time::advance(Duration::from_secs(60)).await;
        assert!(!watchdog.record_failure());
        assert_eq!(watchdog.deadline(), Some(first));
        assert_eq!(
            first,
            Instant::now() + TURN_RETRY_TOTAL_TIMEOUT - Duration::from_secs(60)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn success_clears_the_streak_and_restarts_the_clock() {
        let watchdog = Arc::new(RetryWatchdog::new());
        watchdog.record_failure();
        let first = watchdog.deadline().expect("deadline");
        tokio::time::advance(Duration::from_secs(10 * 60)).await;
        watchdog.record_success();
        assert!(watchdog.deadline().is_none());
        assert!(!watchdog.tripped());
        assert!(!watchdog.record_failure());
        let second = watchdog.deadline().expect("deadline");
        assert!(second > first);
        assert_eq!(second, Instant::now() + TURN_RETRY_TOTAL_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn active_attempt_is_cancelled_at_the_deadline() {
        let watchdog = Arc::new(RetryWatchdog::new());
        let token = CancellationToken::new();
        let _guard = watchdog.begin_attempt(token.clone());
        watchdog.record_failure();
        assert!(!token.is_cancelled());
        tokio::time::advance(TURN_RETRY_TOTAL_TIMEOUT).await;
        yield_until(|| token.is_cancelled()).await;
        assert!(token.is_cancelled());
        assert!(watchdog.tripped());
        assert!(watchdog.is_expired());
    }

    #[tokio::test(start_paused = true)]
    async fn open_stream_disarms_timer_but_keeps_the_deadline() {
        let watchdog = Arc::new(RetryWatchdog::new());
        let token = CancellationToken::new();
        let _guard = watchdog.begin_attempt(token.clone());
        watchdog.record_failure();
        let deadline = watchdog.deadline().expect("deadline");
        watchdog.note_stream_open();
        tokio::time::advance(TURN_RETRY_TOTAL_TIMEOUT).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert!(
            !token.is_cancelled(),
            "a long healthy stream must not be interrupted"
        );
        assert!(!watchdog.tripped());
        assert_eq!(watchdog.deadline(), Some(deadline));
        // A later failure resumes the same expired streak.
        assert!(watchdog.record_failure());
        assert!(token.is_cancelled());
        assert!(watchdog.tripped());
    }

    #[tokio::test(start_paused = true)]
    async fn stale_timer_does_not_trip_after_success() {
        let watchdog = Arc::new(RetryWatchdog::new());
        let token = CancellationToken::new();
        let _guard = watchdog.begin_attempt(token.clone());
        watchdog.record_failure();
        watchdog.record_success();
        tokio::time::advance(TURN_RETRY_TOTAL_TIMEOUT).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert!(!token.is_cancelled());
        assert!(!watchdog.tripped());
    }
}
