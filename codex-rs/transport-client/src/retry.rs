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

fn rate_limit_delay(
    err: &TransportError,
    now: SystemTime,
    max_delay: Duration,
) -> Option<Duration> {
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
    let delay = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        // Saturate oversized legal delta-seconds before applying the wait cap.
        Duration::from_secs(value.parse::<u64>().unwrap_or(u64::MAX))
    } else {
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(now)
            .unwrap_or_default()
    };
    Some(delay.min(max_delay))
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

pub use transport_client_types::transport_error_class;

/// Retry loop with an optional pre-sleep observer.
///
/// `on_retry` is invoked immediately before each backoff sleep with the 1-based
/// retry ordinal, the planned delay, and the failed attempt's error. Callers
/// that do not observe retries use [`run_with_retry`], which passes a no-op.
pub async fn run_with_retry_observed<T, F, Fut, R>(
    policy: RetryPolicy,
    mut make_req: impl FnMut() -> Request,
    op: F,
    on_retry: R,
) -> Result<T, TransportError>
where
    F: Fn(Request, u64) -> Fut,
    Fut: Future<Output = Result<T, TransportError>>,
    R: FnMut(u64, Duration, &TransportError),
{
    run_with_retry_inner(policy, &mut make_req, op, on_retry, true).await
}

async fn run_with_retry_inner<T, F, Fut, R>(
    policy: RetryPolicy,
    mut make_req: impl FnMut() -> Request,
    op: F,
    mut on_retry: R,
    warn_on_retry: bool,
) -> Result<T, TransportError>
where
    F: Fn(Request, u64) -> Fut,
    Fut: Future<Output = Result<T, TransportError>>,
    R: FnMut(u64, Duration, &TransportError),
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
                    let server_delay =
                        rate_limit_delay(&err, SystemTime::now(), rate_limit_max_delay);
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
                let retry_ordinal = attempt.saturating_add(1);
                if warn_on_retry {
                    tracing::warn!(
                        retry_ordinal,
                        delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                        error_class = transport_error_class(&err),
                        error = %err,
                        "transport request failed; retrying after backoff"
                    );
                }
                on_retry(retry_ordinal, delay, &err);
                sleep(delay).await;
                attempt = attempt.saturating_add(1);
            }
            Err(err) => return Err(err),
        }
    }
}

/// Retry loop without retry observation. Behavior is identical to
/// [`run_with_retry_observed`] with a no-op observer.
pub async fn run_with_retry<T, F, Fut>(
    policy: RetryPolicy,
    make_req: impl FnMut() -> Request,
    op: F,
) -> Result<T, TransportError>
where
    F: Fn(Request, u64) -> Fut,
    Fut: Future<Output = Result<T, TransportError>>,
{
    run_with_retry_inner(policy, make_req, op, |_, _, _| {}, false).await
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
    fn retry_after_seconds_dates_invalid_past_and_wait_cap() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (header, expected) in [
            ("3".to_string(), Some(Duration::from_secs(3))),
            ("0".to_string(), Some(Duration::ZERO)),
            (
                "999999999999999999999999".to_string(),
                Some(MAX_RATE_LIMIT_DELAY),
            ),
            (
                httpdate::fmt_http_date(now + Duration::from_secs(12)),
                Some(Duration::from_secs(12)),
            ),
            (
                httpdate::fmt_http_date(now + Duration::from_secs(600)),
                Some(MAX_RATE_LIMIT_DELAY),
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
                    MAX_RATE_LIMIT_DELAY
                ),
                expected,
                "{header}"
            );
        }
        assert_eq!(
            rate_limit_delay(
                &error(StatusCode::TOO_MANY_REQUESTS, None, ""),
                now,
                MAX_RATE_LIMIT_DELAY
            ),
            None
        );
        assert_eq!(
            rate_limit_delay(
                &error(StatusCode::BAD_GATEWAY, Some("10"), ""),
                now,
                MAX_RATE_LIMIT_DELAY
            ),
            None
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
    fn provider_cap_applies_to_seconds_dates_and_fallback() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (base, cap) in [
            (RATE_LIMIT_BASE_DELAY, MAX_RATE_LIMIT_DELAY),
            (Duration::from_secs(60), Duration::from_secs(480)),
        ] {
            for header in [
                "999999999999999999999999".to_string(),
                httpdate::fmt_http_date(now + Duration::from_secs(600)),
            ] {
                assert_eq!(
                    rate_limit_delay(
                        &error(StatusCode::TOO_MANY_REQUESTS, Some(&header), ""),
                        now,
                        cap
                    ),
                    Some(cap)
                );
            }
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
                    assert!(pair[1] - pair[0] <= Duration::from_secs(480));
                    let delay = pair[1] - pair[0];
                    match header {
                        Some("999") => assert_eq!(delay, Duration::from_secs(480)),
                        Some("Fri, 01 Jan 2100 00:00:00 GMT") => {
                            assert_eq!(delay, Duration::from_secs(480))
                        }
                        Some("300") if index < 3 => assert_eq!(delay, Duration::from_secs(300)),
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
                    assert_eq!(sends[5] - sends[4], Duration::from_secs(480));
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
    async fn retry_after_beyond_cap_is_clamped_to_max_delay() {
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
        // Server asked for 3600s but the wait is clamped to the 600s ceiling.
        assert_eq!(started.elapsed(), Duration::from_secs(600));
    }

    #[tokio::test(start_paused = true)]
    async fn observed_retry_reports_ordinal_delay_and_class_before_sleep() {
        let mut observed = Vec::new();
        let started = tokio::time::Instant::now();
        let result = run_with_retry_observed(
            policy(true, Some(1)),
            request,
            |_, attempt| async move {
                if attempt == 0 {
                    Err(error(StatusCode::BAD_GATEWAY, None, "temporary"))
                } else {
                    Ok(())
                }
            },
            |retry_ordinal, delay, err| {
                observed.push((
                    retry_ordinal,
                    delay,
                    transport_error_class(err),
                    started.elapsed(),
                ));
            },
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(observed.len(), 1);
        let (retry_ordinal, delay, class, elapsed_at_callback) = observed[0];
        assert_eq!(retry_ordinal, 1);
        assert!(class == "http_5xx", "unexpected class {class}");
        // The callback fires before the sleep, so no simulated time has elapsed.
        assert_eq!(elapsed_at_callback, Duration::ZERO);
        assert!(
            (Duration::from_millis(180)..=Duration::from_millis(221)).contains(&delay),
            "unexpected delay {delay:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn unobserved_retry_keeps_identical_schedule() {
        // Default path must not change behavior: same call count and elapsed
        // wait as the observed path with a no-op observer.
        let unobserved_calls = AtomicUsize::new(0);
        let unobserved_started = tokio::time::Instant::now();
        let unobserved: Result<(), _> = run_with_retry(policy(true, Some(3)), request, |_, _| {
            unobserved_calls.fetch_add(1, Ordering::SeqCst);
            async { Err(error(StatusCode::BAD_GATEWAY, None, "transient")) }
        })
        .await;
        assert!(unobserved.is_err());
        assert_eq!(unobserved_calls.load(Ordering::SeqCst), 4);
        let unobserved_elapsed = unobserved_started.elapsed();

        let observed_calls = AtomicUsize::new(0);
        let observed_started = tokio::time::Instant::now();
        let observed: Result<(), _> =
            run_with_retry_observed(policy(true, Some(3)), request, |_, _| {
                observed_calls.fetch_add(1, Ordering::SeqCst);
                async { Err(error(StatusCode::BAD_GATEWAY, None, "transient")) }
            }, |_, _, _| {})
            .await;
        assert!(observed.is_err());
        assert_eq!(observed_calls.load(Ordering::SeqCst), 4);
        // Both schedules use the same 30/60/120ms-equivalent doubling with
        // jitter; the two elapsed totals differ only by jitter, so compare the
        // call count (the deterministic part) and that both are bounded.
        assert_eq!(
            unobserved_calls.load(Ordering::SeqCst),
            observed_calls.load(Ordering::SeqCst)
        );
        assert!(unobserved_elapsed > Duration::ZERO);
        assert!(observed_started.elapsed() > Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn unobserved_retry_does_not_emit_warn_but_observed_does() {
        use std::io::Write;
        use std::sync::Mutex;
        use tracing_subscriber::fmt::MakeWriter;

        #[derive(Clone, Default)]
        struct Captured(Arc<Mutex<Vec<u8>>>);

        impl Write for Captured {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        impl<'a> MakeWriter<'a> for Captured {
            type Writer = Captured;
            fn make_writer(&'a self) -> Self::Writer {
                self.clone()
            }
        }

        fn warn_count(captured: &Captured) -> usize {
            String::from_utf8_lossy(&captured.0.lock().unwrap())
                .matches("transport request failed; retrying after backoff")
                .count()
        }

        // Default path must stay silent: no new WARN on retries.
        let unobserved = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(unobserved.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        let result: Result<(), _> =
            run_with_retry(policy(true, Some(1)), request, |_, _| async {
                Err(error(StatusCode::BAD_GATEWAY, None, "transient"))
            })
            .await;
        drop(guard);
        assert!(result.is_err());
        assert_eq!(warn_count(&unobserved), 0);

        // Observed path keeps the WARN with attempt/delay/error class.
        let observed = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(observed.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        let result: Result<(), _> = run_with_retry_observed(
            policy(true, Some(1)),
            request,
            |_, _| async { Err(error(StatusCode::BAD_GATEWAY, None, "transient")) },
            |_, _, _| {},
        )
        .await;
        drop(guard);
        assert!(result.is_err());
        let logs = String::from_utf8_lossy(&observed.0.lock().unwrap()).to_string();
        assert_eq!(
            logs.matches("transport request failed; retrying after backoff")
                .count(),
            1
        );
        assert!(logs.contains("retry_ordinal=1"), "missing ordinal: {logs}");
        assert!(logs.contains("error_class=\"http_5xx\""), "missing class: {logs}");
    }

    #[test]
    fn transport_error_class_covers_each_variant() {
        assert_eq!(
            transport_error_class(&error(StatusCode::TOO_MANY_REQUESTS, None, "")),
            "http_429"
        );
        assert_eq!(
            transport_error_class(&error(StatusCode::BAD_GATEWAY, None, "")),
            "http_5xx"
        );
        assert_eq!(
            transport_error_class(&error(StatusCode::BAD_REQUEST, None, "")),
            "http_4xx"
        );
        assert_eq!(transport_error_class(&TransportError::Timeout), "timeout");
        assert_eq!(
            transport_error_class(&TransportError::Network("reset".into())),
            "network"
        );
        assert_eq!(
            transport_error_class(&TransportError::Build("bad".into())),
            "build"
        );
        assert_eq!(
            transport_error_class(&TransportError::RetryLimit),
            "retry_limit"
        );
    }
}
