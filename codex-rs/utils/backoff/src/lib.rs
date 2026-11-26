use std::time::Duration;

use rand::Rng;

const INITIAL_DELAY_MS: u64 = 200;
const BACKOFF_FACTOR: f64 = 2.0;

/// Default first-retry wait for the shared retry schedule (30s).
pub const DEFAULT_RETRY_BASE_DELAY: Duration = Duration::from_secs(30);
/// Default ceiling for the shared retry schedule (10 minutes).
pub const DEFAULT_RETRY_MAX_DELAY: Duration = Duration::from_secs(10 * 60);

/// Return an exponential retry delay with a small random jitter.
///
/// The first retry window is centered around 200ms and later attempts double.
pub fn backoff(attempt: u64) -> Duration {
    let exp = BACKOFF_FACTOR.powi(attempt.saturating_sub(1) as i32);
    let base = (INITIAL_DELAY_MS as f64 * exp) as u64;
    let jitter = rand::rng().random_range(0.9..1.1);
    Duration::from_millis((base as f64 * jitter) as u64)
}

/// Exponential backoff from `base`, doubling per attempt, jittered +/-10% and
/// capped at `max_delay`. Jitter is applied before the cap so the result never
/// exceeds `max_delay`. The exponent is bounded so very large attempt counts
/// stay cheap and saturating.
pub fn capped_backoff(base: Duration, attempt: u64, max_delay: Duration) -> Duration {
    let raw = if attempt == 0 {
        base
    } else {
        let exp = BACKOFF_FACTOR.powi(attempt.min(32) as i32 - 1);
        let base_ms = base.as_millis() as f64;
        Duration::from_millis((base_ms * exp) as u64)
    };
    let jitter = rand::rng().random_range(0.9..1.1);
    let jittered = Duration::from_millis((raw.as_millis() as f64 * jitter) as u64);
    jittered.min(max_delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_preserves_initial_window_for_zero_and_first_attempt() {
        let attempt_zero = backoff(0);
        let attempt_one = backoff(1);

        assert!((180..=220).contains(&attempt_zero.as_millis()));
        assert!((180..=220).contains(&attempt_one.as_millis()));
    }

    #[test]
    fn backoff_doubles_each_attempt_with_jitter_range() {
        let attempt_two = backoff(2);
        let attempt_three = backoff(3);

        assert!((360..=440).contains(&attempt_two.as_millis()));
        assert!((720..=880).contains(&attempt_three.as_millis()));
    }

    #[test]
    fn capped_backoff_starts_at_base_and_never_exceeds_max() {
        for attempt in 1..=12u64 {
            let delay = capped_backoff(
                DEFAULT_RETRY_BASE_DELAY,
                attempt,
                DEFAULT_RETRY_MAX_DELAY,
            );
            assert!(delay <= DEFAULT_RETRY_MAX_DELAY, "attempt {attempt}");
        }
        // First retry centers on 30s, second on 60s.
        let first = capped_backoff(DEFAULT_RETRY_BASE_DELAY, 1, DEFAULT_RETRY_MAX_DELAY);
        assert!(
            (Duration::from_millis(27_000)..=Duration::from_millis(33_001)).contains(&first),
            "{first:?}"
        );
        let second = capped_backoff(DEFAULT_RETRY_BASE_DELAY, 2, DEFAULT_RETRY_MAX_DELAY);
        assert!(
            (Duration::from_millis(54_000)..=Duration::from_millis(66_001)).contains(&second),
            "{second:?}"
        );
        // Attempt 5 is 480s; attempt 6 would be 960s and is clamped to the cap.
        assert!(
            capped_backoff(DEFAULT_RETRY_BASE_DELAY, 5, DEFAULT_RETRY_MAX_DELAY)
                <= DEFAULT_RETRY_MAX_DELAY
        );
        // Beyond the ceiling the wait is exactly the cap.
        for attempt in [6, 7, 100, u64::MAX] {
            assert_eq!(
                capped_backoff(DEFAULT_RETRY_BASE_DELAY, attempt, DEFAULT_RETRY_MAX_DELAY),
                DEFAULT_RETRY_MAX_DELAY
            );
        }
    }
}
