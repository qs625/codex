use rand::Rng;
use std::future::Future;
use std::time::Duration;
use std::time::SystemTime;
use tokio::time::sleep;
use transport_client_types::Request;
use transport_client_types::RetryPolicy;
use transport_client_types::TransportError;

const MAX_RATE_LIMIT_DELAY: Duration = Duration::from_secs(30);
const RATE_LIMIT_BASE_DELAY: Duration = Duration::from_secs(2);

fn rate_limit_backoff(attempt: u64, base_delay: Duration, max_delay: Duration) -> Duration {
    // Bound the exponent for the supported provider schedules, including
    // very large retry budgets.
    backoff(base_delay, attempt.min(8)).min(max_delay)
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

pub fn backoff(base: Duration, attempt: u64) -> Duration {
    if attempt == 0 {
        return base;
    }
    let exp = 2u64.saturating_pow(attempt as u32 - 1);
    let millis = base.as_millis() as u64;
    let raw = millis.saturating_mul(exp);
    let jitter: f64 = rand::rng().random_range(0.9..1.1);
    Duration::from_millis((raw as f64 * jitter) as u64)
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
    for attempt in 0..=policy.max_attempts {
        let req = make_req();
        match op(req, attempt).await {
            Ok(resp) => return Ok(resp),
            Err(err)
                if policy
                    .retry_on
                    .should_retry(&err, attempt, policy.max_attempts)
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
                    backoff(policy.base_delay, attempt + 1)
                };
                sleep(delay).await;
            }
            Err(err) => return Err(err),
        }
    }
    Err(TransportError::RetryLimit)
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

    fn policy(enabled: bool, retries: u64) -> RetryPolicy {
        RetryPolicy {
            max_attempts: retries,
            base_delay: Duration::from_millis(200),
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
        let result = run_with_retry(policy(true, 2), request, |req, attempt| {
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
        let result: Result<(), _> = run_with_retry(policy(true, 2), request, |_, attempt| {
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
        let result: Result<(), _> = run_with_retry(policy(true, 0), request, |_, _| {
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
            let result: Result<(), _> = run_with_retry(policy(true, 4), request, |_, _| {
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
            assert!(
                (Duration::from_secs(27)..=Duration::from_secs(33)).contains(&started.elapsed())
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn default_429_schedule_is_two_four_eight_sixteen_thirty() {
        let sends = std::cell::RefCell::new(Vec::new());
        let result: Result<(), _> = run_with_retry(policy(true, 5), request, |_, _| {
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
        assert_eq!(sends.len(), 6);
        let waits = sends
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect::<Vec<_>>();
        assert_eq!(waits.len(), 5);
        for (index, nominal_secs) in [2, 4, 8, 16].into_iter().enumerate() {
            let nominal = Duration::from_secs(nominal_secs);
            let lower = nominal.mul_f64(0.9);
            let upper = nominal.mul_f64(1.1) + Duration::from_millis(1);
            assert!(
                (lower..=upper).contains(&waits[index]),
                "wait {index} was {:?}, expected around {nominal:?}",
                waits[index]
            );
        }
        assert!(
            (Duration::from_millis(28_800)..=MAX_RATE_LIMIT_DELAY).contains(&waits[4]),
            "capped wait was {:?}",
            waits[4]
        );
        assert_eq!(MAX_RATE_LIMIT_DELAY, Duration::from_secs(30));
    }

    #[test]
    fn fallback_caps_each_wait_even_for_extreme_attempt_numbers() {
        for attempt in [6, 7, 100, u32::MAX as u64 + 1, u64::MAX] {
            let delay = rate_limit_backoff(attempt, RATE_LIMIT_BASE_DELAY, MAX_RATE_LIMIT_DELAY);
            assert!(delay <= MAX_RATE_LIMIT_DELAY);
            if attempt >= 7 {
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
                let mut policy = policy(true, retries);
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
        let result: Result<(), _> = run_with_retry(policy(true, 7), request, |_, _| {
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
        // Waits are 2s, 4s, 8s, 16s, then three capped 30s waits.
        // The first five jitter by +/-10%; the last two are exact caps.
        // Worst case is 1.8 + 3.6 + 7.2 + 14.4 + 28.8 + 30 + 30 = 115.8s.
        assert!(
            (Duration::from_millis(115_800)..=Duration::from_millis(123_010))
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
                let mut retry_policy = policy(true, 5);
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
            let result: Result<(), _> = run_with_retry(policy(false, 2), request, |_, _| {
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
            let mut retry_policy = policy(enabled, 1);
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
            let mut retry_policy = policy(true, 5);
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
}
