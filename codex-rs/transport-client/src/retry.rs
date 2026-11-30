use rand::Rng;
use std::future::Future;
use std::time::Duration;
use std::time::SystemTime;
use tokio::time::sleep;
use transport_client_types::Request;
use transport_client_types::RetryPolicy;
use transport_client_types::TransportError;

pub use transport_client_types::DEFAULT_RETRY_BASE_DELAY;
pub use transport_client_types::DEFAULT_RETRY_MAX_DELAY;
const MAX_RATE_LIMIT_DELAY: Duration = DEFAULT_RETRY_MAX_DELAY;
const RATE_LIMIT_BASE_DELAY: Duration = DEFAULT_RETRY_BASE_DELAY;

fn rate_limit_backoff(attempt: u64, base_delay: Duration, max_delay: Duration) -> Duration {
    // Bound the exponent for the supported provider schedules, including
    // very large retry budgets.
    backoff(base_delay, attempt.min(8), Some(max_delay))
}

fn permanent_quota_error(err: &TransportError) -> bool {
    let TransportError::Http {
        status,
        body: Some(body),
        ..
    } = err
    else {
        return false;
    };
    if *status != http::StatusCode::TOO_MANY_REQUESTS {
        return false;
    }
    let Ok(body) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    ["type", "code"].iter().any(|field| {
        matches!(
            body.get("error")
                .and_then(|error| error.get(field))
                .and_then(serde_json::Value::as_str),
            Some(
                "usage_limit_reached"
                    | "usage_not_included"
                    | "insufficient_quota"
                    | "billing_hard_limit_reached"
                    | "billing_not_active"
            )
        )
    })
}

fn rate_limit_delay(err: &TransportError, now: SystemTime) -> Option<Duration> {
    let TransportError::Http {
        status,
        headers: Some(headers),
        ..
    } = err
    else {
        return None;
    };
    if *status != http::StatusCode::TOO_MANY_REQUESTS {
        return None;
    }
    let value = headers
        .get(http::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim();
    // A server-requested `Retry-After` is authoritative and is intentionally not
    // clamped to the local backoff cap: honoring the provider's wait avoids
    // hammering a rate-limited endpoint with requests it explicitly asked us to
    // delay. Oversized legal delta-seconds still saturate rather than panic.
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Some(Duration::from_secs(value.parse::<u64>().unwrap_or(u64::MAX)))
    } else {
        Some(
            httpdate::parse_http_date(value)
                .ok()?
                .duration_since(now)
                .unwrap_or_default(),
        )
    }
}

/// Exponential backoff with +/-10% jitter, capped at `max_delay`.
///
/// The cap is applied after jitter so an uncapped schedule can never overshoot
/// the ceiling. The exponent is bounded so huge attempt counts stay cheap and
/// saturating.
pub fn backoff(base: Duration, attempt: u64, max_delay: Option<Duration>) -> Duration {
    let raw = if attempt == 0 {
        base
    } else {
        let exp = 2u64.saturating_pow(attempt.min(32) as u32 - 1);
        let millis = base.as_millis() as u64;
        Duration::from_millis(millis.saturating_mul(exp))
    };
    let jitter: f64 = rand::rng().random_range(0.9..1.1);
    let jittered = Duration::from_millis((raw.as_millis() as f64 * jitter) as u64);
    match max_delay {
        Some(max_delay) => jittered.min(max_delay),
        None => jittered,
    }
}

pub async fn run_with_retry<T, F, Fut>(
    policy: RetryPolicy,
    mut make_req: impl FnMut() -> Request,
    op: F,
) -> Result<T, TransportError>
where
    F: Fn(Request, u64) -> Fut,
    Fut: Future<Output = Result<T, TransportError>>,
{
    let rate_limit_max_delay = policy.rate_limit_max_delay.unwrap_or(MAX_RATE_LIMIT_DELAY);
    let mut attempt: u64 = 0;
    loop {
        let req = make_req();
        match op(req, attempt).await {
            Ok(resp) => return Ok(resp),
            Err(err)
                if policy.retry_on.should_retry(&err, attempt, policy.max_attempts)
                    && !(policy.retry_on.retry_429 && permanent_quota_error(&err)) =>
            {
                let delay = if policy.retry_on.retry_429
                    && matches!(&err, TransportError::Http { status, .. } if *status == http::StatusCode::TOO_MANY_REQUESTS)
                {
                    let server_delay = rate_limit_delay(&err, SystemTime::now());
                    if let Some(base) = policy.rate_limit_backoff_floor {
                        let scheduled = rate_limit_backoff(attempt + 1, base, rate_limit_max_delay);
                        scheduled.max(server_delay.unwrap_or_default())
                    } else {
                        server_delay.unwrap_or_else(|| {
                            rate_limit_backoff(
                                attempt + 1,
                                RATE_LIMIT_BASE_DELAY,
                                rate_limit_max_delay,
                            )
                        })
                    }
                } else {
                    backoff(policy.base_delay, attempt + 1, policy.max_delay)
                };
                sleep(delay).await;
                attempt = attempt.saturating_add(1);
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderMap;
    use http::HeaderValue;
    use http::StatusCode;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use transport_client_types::RetryOn;

    fn policy(enabled: bool, retries: Option<u64>) -> RetryPolicy {
        RetryPolicy {
            max_attempts: retries,
            base_delay: Duration::from_millis(200),
            max_delay: None,
            rate_limit_max_delay: None,
            rate_limit_backoff_floor: None,
            retry_on: RetryOn {
                retry_429: enabled,
                retry_5xx: true,
                retry_transport: true,
            },
        }
    }

    fn request() -> Request {
        Request::new(http::Method::POST, "https://example.test/chat".into())
    }

    fn error(status: StatusCode, retry_after: Option<&str>, body: &str) -> TransportError {
        let mut headers = HeaderMap::new();
        if let Some(value) = retry_after {
            headers.insert(
                http::header::RETRY_AFTER,
                HeaderValue::from_str(value).unwrap(),
            );
        }
        TransportError::Http {
            status,
            url: Some("https://example.test/chat".into()),
            headers: Some(headers),
            body: Some(body.into()),
        }
    }

    #[test]
    fn retry_after_seconds_dates_invalid_and_past() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (header, expected) in [
            ("3".to_string(), Some(Duration::from_secs(3))),
            ("0".to_string(), Some(Duration::ZERO)),
            (
                httpdate::fmt_http_date(now + Duration::from_secs(12)),
                Some(Duration::from_secs(12)),
            ),
            (
                httpdate::fmt_http_date(now - Duration::from_secs(12)),
                Some(Duration::ZERO),
            ),
            ("invalid".to_string(), None),
            ("-1".to_string(), None),
            ("1.5".to_string(), None),
        ] {
            assert_eq!(
                rate_limit_delay(
                    &error(StatusCode::TOO_MANY_REQUESTS, Some(&header), ""),
                    now,
                ),
                expected,
                "{header}"
            );
        }
        assert_eq!(
            rate_limit_delay(&error(StatusCode::TOO_MANY_REQUESTS, None, ""), now),
            None
        );
        assert_eq!(
            rate_limit_delay(&error(StatusCode::BAD_GATEWAY, Some("10"), ""), now),
            None
        );
    }

    #[test]
    fn retry_after_is_not_clamped_to_local_cap() {
        // A server-requested Retry-After is authoritative and must exceed the
        // local 10min backoff cap; otherwise a provider asking for an hour is
        // retried far too early.
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!(
            rate_limit_delay(
                &error(StatusCode::TOO_MANY_REQUESTS, Some("3600"), ""),
                now,
            ),
            Some(Duration::from_secs(3600)),
        );
        assert_eq!(
            rate_limit_delay(
                &error(StatusCode::TOO_MANY_REQUESTS, Some("7200"), ""),
                now,
            ),
            Some(Duration::from_secs(7200)),
        );
        assert_eq!(
            rate_limit_delay(
                &error(
                    StatusCode::TOO_MANY_REQUESTS,
                    Some(&httpdate::fmt_http_date(now + Duration::from_secs(5400))),
                    "",
                ),
                now,
            ),
            Some(Duration::from_secs(5400)),
        );
    }

    #[tokio::test(start_paused = true)]
    async fn temporary_429_retries_then_returns_only_success() {
        let calls = AtomicUsize::new(0);
        let started = tokio::time::Instant::now();
        let result = run_with_retry(policy(true, Some(2)), request, |req, attempt| {
            assert_eq!(req.url, "https://example.test/chat");
            assert_eq!(attempt as usize, calls.fetch_add(1, Ordering::SeqCst));
            async move {
                if attempt == 0 {
                    Err(error(StatusCode::TOO_MANY_REQUESTS, Some("3"), "temporary"))
                } else {
                    Ok("single business result")
                }
            }
        })
        .await;
        assert_eq!(result.unwrap(), "single business result");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(started.elapsed(), Duration::from_secs(3));
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_429_exhausts_cap_and_preserves_last_http_error() {
        let calls = AtomicUsize::new(0);
        let started = tokio::time::Instant::now();
        let result: Result<(), _> = run_with_retry(policy(true, Some(2)), request, |_, attempt| {
            calls.fetch_add(1, Ordering::SeqCst);
            async move {
                Err(error(
                    StatusCode::TOO_MANY_REQUESTS,
                    Some("2"),
                    &format!("last-{attempt}"),
                ))
            }
        })
        .await;
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(started.elapsed(), Duration::from_secs(4));
        assert!(
            matches!(result, Err(TransportError::Http { status: StatusCode::TOO_MANY_REQUESTS, body: Some(body), .. }) if body == "last-2")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn zero_retry_budget_returns_first_429_without_waiting() {
        let calls = AtomicUsize::new(0);
        let started = tokio::time::Instant::now();
        let result: Result<(), _> = run_with_retry(policy(true, Some(0)), request, |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Err(error(StatusCode::TOO_MANY_REQUESTS, Some("60"), "first")) }
        })
        .await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(started.elapsed(), Duration::ZERO);
        assert!(
            matches!(result, Err(TransportError::Http { body: Some(body), .. }) if body == "first")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn absent_or_invalid_retry_after_uses_longer_bounded_jittered_backoff() {
        for header in [None, Some("invalid")] {
            let calls = AtomicUsize::new(0);
            let started = tokio::time::Instant::now();
            let result: Result<(), _> = run_with_retry(policy(true, Some(4)), request, |_, _| {
                calls.fetch_add(1, Ordering::SeqCst);
                async move { Err(error(StatusCode::TOO_MANY_REQUESTS, header, "temporary")) }
            })
            .await;
            assert!(matches!(
                result,
                Err(TransportError::Http {
                    status: StatusCode::TOO_MANY_REQUESTS,
                    ..
                })
            ));
            assert_eq!(calls.load(Ordering::SeqCst), 5);
            // Waits are ~30 + 60 + 120 + 240 = 450s (+/-10% jitter).
            assert!(
                (Duration::from_secs(405)..=Duration::from_secs(495)).contains(&started.elapsed())
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn default_429_schedule_starts_at_thirty_and_caps_at_ten_minutes() {
        let sends = std::cell::RefCell::new(Vec::new());
        let result: Result<(), _> = run_with_retry(policy(true, Some(6)), request, |_, _| {
            sends.borrow_mut().push(tokio::time::Instant::now());
            async { Err(error(StatusCode::TOO_MANY_REQUESTS, None, "temporary")) }
        })
        .await;
        assert!(matches!(
            result,
            Err(TransportError::Http {
                status: StatusCode::TOO_MANY_REQUESTS,
                ..
            })
        ));
        let sends = sends.into_inner();
        assert_eq!(sends.len(), 7);
        let waits = sends
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect::<Vec<_>>();
        assert_eq!(waits.len(), 6);
        // 30s, 60s, 120s, 240s, 480s, then 960s capped to 600s.
        for (index, nominal_secs) in [30, 60, 120, 240, 480].into_iter().enumerate() {
            let nominal = Duration::from_secs(nominal_secs);
            let lower = nominal.mul_f64(0.9);
            let upper = nominal.mul_f64(1.1) + Duration::from_millis(1);
            assert!(
                (lower..=upper).contains(&waits[index]),
                "wait {index} was {:?}, expected around {nominal:?}",
                waits[index]
            );
        }
        assert_eq!(waits[5], MAX_RATE_LIMIT_DELAY);
        assert_eq!(MAX_RATE_LIMIT_DELAY, Duration::from_secs(600));
    }

    #[test]
    fn fallback_caps_each_wait_even_for_extreme_attempt_numbers() {
        for attempt in [5, 6, 7, 100, u32::MAX as u64 + 1, u64::MAX] {
            let delay = rate_limit_backoff(attempt, RATE_LIMIT_BASE_DELAY, MAX_RATE_LIMIT_DELAY);
            assert!(delay <= MAX_RATE_LIMIT_DELAY);
            // 30s base doubling: attempt 5 is 480s, attempt 6 would be 960s and
            // is clamped to the 600s ceiling.
            if attempt >= 6 {
                assert_eq!(delay, MAX_RATE_LIMIT_DELAY);
            }
        }
    }

    #[test]
    fn provider_cap_applies_to_fallback_backoff_only() {
        // The local cap still bounds the *fallback* schedule, but a
        // server-requested Retry-After is never clamped to it (see
        // `retry_after_is_not_clamped_to_local_cap`).
        for (base, cap) in [
            (RATE_LIMIT_BASE_DELAY, MAX_RATE_LIMIT_DELAY),
            (Duration::from_secs(60), Duration::from_secs(480)),
        ] {
            for attempt in [8, 100, u64::MAX] {
                assert_eq!(rate_limit_backoff(attempt, base, cap), cap);
            }
            assert!(rate_limit_backoff(7, base, cap) <= cap);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ark_budget_and_wait_floor_use_simulated_time() {
        for retries in [0, 2, 5] {
            for header in [
                None,
                Some("invalid"),
                Some("3"),
                Some("300"),
                Some("999"),
                Some("Fri, 01 Jan 2100 00:00:00 GMT"),
                Some("Thu, 01 Jan 1970 00:00:00 GMT"),
            ] {
                let mut policy = policy(true, Some(retries));
                policy.rate_limit_max_delay = Some(Duration::from_secs(480));
                policy.rate_limit_backoff_floor = Some(Duration::from_secs(60));
                let sends = std::cell::RefCell::new(Vec::new());
                let result: Result<(), _> = run_with_retry(policy, request, |_, _| {
                    sends.borrow_mut().push(tokio::time::Instant::now());
                    async move { Err(error(StatusCode::TOO_MANY_REQUESTS, header, "temporary")) }
                })
                .await;
                assert!(result.is_err());
                let sends = sends.into_inner();
                assert_eq!(sends.len() as u64, retries + 1);
                for (index, pair) in sends.windows(2).enumerate() {
                    let delay = pair[1] - pair[0];
                    match header {
                        // A server Retry-After is honored in full, even beyond
                        // the local 480s cap.
                        Some("999") => assert_eq!(delay, Duration::from_secs(999)),
                        Some("Fri, 01 Jan 2100 00:00:00 GMT") => {
                            // Far-future date: honored, well beyond the cap.
                            assert!(delay > Duration::from_secs(480));
                        }
                        // Server Retry-After wins over the local cap, but the
                        // configured backoff *floor* still applies
                        // (`scheduled.max(server_delay)`), so once the floor
                        // exceeds 300s the gap is the floor.
                        Some("300") if index < 3 => assert_eq!(delay, Duration::from_secs(300)),
                        // Fallback (no/!invalid/past Retry-After): jittered
                        // exponential backoff from the 60s floor, capped at 480s.
                        _ if index < 4 => {
                            let nominal_ms = 60_000 * (1 << index);
                            assert!(
                                (Duration::from_millis(nominal_ms * 9 / 10)
                                    ..=Duration::from_millis(
                                        (nominal_ms * 11 / 10 + 1).min(480_000)
                                    ))
                                    .contains(&delay)
                            );
                        }
                        _ => assert_eq!(delay, Duration::from_secs(480)),
                    }
                }
                if retries == 5 {
                    // The last gap reflects the floor (480s) which dominates a
                    // 300s server ask, and is honored in full for larger asks.
                    match header {
                        Some("999") => {
                            assert_eq!(sends[5] - sends[4], Duration::from_secs(999))
                        }
                        Some("Fri, 01 Jan 2100 00:00:00 GMT") => {
                            assert!(sends[5] - sends[4] > Duration::from_secs(480))
                        }
                        _ => assert_eq!(sends[5] - sends[4], Duration::from_secs(480)),
                    }
                }
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn seven_retry_budget_exhausts_with_bounded_fallback_waits() {
        let sends = std::cell::RefCell::new(Vec::new());
        let result: Result<(), _> = run_with_retry(policy(true, Some(7)), request, |_, _| {
            sends.borrow_mut().push(tokio::time::Instant::now());
            async { Err(error(StatusCode::TOO_MANY_REQUESTS, None, "temporary")) }
        })
        .await;
        assert!(matches!(
            result,
            Err(TransportError::Http {
                status: StatusCode::TOO_MANY_REQUESTS,
                ..
            })
        ));
        let sends = sends.into_inner();
        assert_eq!(sends.len(), 8);
        for pair in sends.windows(2) {
            assert!(pair[1] - pair[0] <= MAX_RATE_LIMIT_DELAY);
        }
        assert_eq!(sends[7] - sends[6], MAX_RATE_LIMIT_DELAY);
        // Waits are 30s, 60s, 120s, 240s, 480s, then two capped 600s waits.
        // The first five jitter by +/-10%; the last two are exact caps.
        // Range is 27 + 54 + 108 + 216 + 432 + 600 + 600 = 2037s at the low
        // end to 33 + 66 + 132 + 264 + 528 + 600 + 600 = 2223s at the high end.
        assert!(
            (Duration::from_millis(2_037_000)..=Duration::from_millis(2_223_010))
                .contains(&(sends[7] - sends[0]))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn explicit_quota_errors_and_disabled_429_never_retry() {
        for field in ["type", "code"] {
            for code in [
                "usage_limit_reached",
                "usage_not_included",
                "insufficient_quota",
                "billing_hard_limit_reached",
                "billing_not_active",
            ] {
                let body = serde_json::json!({"error": {(field): code}}).to_string();
                let calls = AtomicUsize::new(0);
                let mut retry_policy = policy(true, Some(5));
                retry_policy.rate_limit_max_delay = Some(Duration::from_secs(480));
                retry_policy.rate_limit_backoff_floor = Some(Duration::from_secs(60));
                let result: Result<(), _> = run_with_retry(retry_policy, request, |_, _| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    let body = body.clone();
                    async move { Err(error(StatusCode::TOO_MANY_REQUESTS, Some("60"), &body)) }
                })
                .await;
                assert_eq!(calls.load(Ordering::SeqCst), 1, "{field}/{code}");
                assert!(
                    matches!(result, Err(TransportError::Http { body: Some(actual), .. }) if actual == body)
                );
            }
        }
        for status in [
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::BAD_REQUEST,
            StatusCode::UNAUTHORIZED,
        ] {
            let calls = AtomicUsize::new(0);
            let result: Result<(), _> = run_with_retry(policy(false, Some(2)), request, |_, _| {
                calls.fetch_add(1, Ordering::SeqCst);
                async move { Err(error(status, Some("60"), "unchanged")) }
            })
            .await;
            assert!(result.is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn non_429_keeps_existing_retry_and_delay_policy() {
        for enabled in [false, true] {
            let started = tokio::time::Instant::now();
            let calls = AtomicUsize::new(0);
            let mut retry_policy = policy(enabled, Some(1));
            retry_policy.rate_limit_max_delay = Some(Duration::from_secs(480));
            retry_policy.rate_limit_backoff_floor = Some(Duration::from_secs(60));
            let result = run_with_retry(retry_policy, request, |_, attempt| {
                calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    if attempt == 0 {
                        Err(error(StatusCode::BAD_GATEWAY, Some("60"), "unchanged"))
                    } else {
                        Ok(())
                    }
                }
            })
            .await;
            assert!(result.is_ok());
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            assert!(
                (Duration::from_millis(180)..=Duration::from_millis(221))
                    .contains(&started.elapsed())
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_wait_does_not_send_another_request() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let task = tokio::spawn(async move {
            let mut retry_policy = policy(true, Some(5));
            retry_policy.rate_limit_max_delay = Some(Duration::from_secs(480));
            retry_policy.rate_limit_backoff_floor = Some(Duration::from_secs(60));
            run_with_retry(retry_policy, request, |_, _| {
                observed.fetch_add(1, Ordering::SeqCst);
                async {
                    Err::<(), _>(error(
                        StatusCode::TOO_MANY_REQUESTS,
                        Some("480"),
                        "temporary",
                    ))
                }
            })
            .await
        });
        tokio::task::yield_now().await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        tokio::time::advance(Duration::from_secs(480)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn generic_backoff_caps_at_max_delay_after_jitter() {
        let base = Duration::from_secs(30);
        let cap = Duration::from_secs(600);
        for attempt in [1u64, 2, 5, 6, 100, u64::MAX] {
            let delay = backoff(base, attempt, Some(cap));
            assert!(delay <= cap, "attempt {attempt} -> {delay:?}");
        }
        // First two attempts center on 30s and 60s.
        let first = backoff(base, 1, Some(cap));
        assert!((Duration::from_millis(27_000)..=Duration::from_millis(33_001)).contains(&first));
        let second = backoff(base, 2, Some(cap));
        assert!((Duration::from_millis(54_000)..=Duration::from_millis(66_001)).contains(&second));
        // Uncapped leaves the raw exponential schedule intact.
        assert!(backoff(base, 6, None) > cap);
    }

    #[tokio::test(start_paused = true)]
    async fn unlimited_budget_retries_until_success_or_non_retryable() {
        // Unlimited budget keeps retrying transient 5xx errors and only stops on
        // success, here after many attempts.
        let calls = AtomicUsize::new(0);
        let result = run_with_retry(policy(false, None), request, |_, attempt| {
            calls.fetch_add(1, Ordering::SeqCst);
            async move {
                if attempt < 50 {
                    Err(error(StatusCode::BAD_GATEWAY, None, "transient"))
                } else {
                    Ok("eventual success")
                }
            }
        })
        .await;
        assert_eq!(result.unwrap(), "eventual success");
        assert_eq!(calls.load(Ordering::SeqCst), 51);
    }

    #[tokio::test(start_paused = true)]
    async fn unlimited_budget_still_stops_on_non_retryable_error() {
        let calls = AtomicUsize::new(0);
        let result: Result<(), _> = run_with_retry(policy(true, None), request, |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Err(error(StatusCode::BAD_REQUEST, None, "permanent")) }
        })
        .await;
        assert!(matches!(
            result,
            Err(TransportError::Http {
                status: StatusCode::BAD_REQUEST,
                ..
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn retry_after_beyond_cap_is_honored_in_full() {
        let mut retry_policy = policy(true, Some(1));
        retry_policy.rate_limit_max_delay = Some(Duration::from_secs(600));
        let started = tokio::time::Instant::now();
        let result = run_with_retry(retry_policy, request, |_, attempt| async move {
            if attempt == 0 {
                Err(error(StatusCode::TOO_MANY_REQUESTS, Some("3600"), "temporary"))
            } else {
                Ok(())
            }
        })
        .await;
        assert!(result.is_ok());
        // The server asked for 3600s and that is honored, not clamped to 600s.
        assert_eq!(started.elapsed(), Duration::from_secs(3600));
    }
}
