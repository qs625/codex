use rand::Rng;
use std::future::Future;
use std::time::Duration;
use std::time::SystemTime;
use tokio::time::sleep;
use transport_client_types::Request;
use transport_client_types::RetryPolicy;
use transport_client_types::TransportError;

const MAX_RATE_LIMIT_DELAY: Duration = Duration::from_secs(60);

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
    let delay = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        // Saturate oversized legal delta-seconds before applying the wait cap.
        Duration::from_secs(value.parse::<u64>().unwrap_or(u64::MAX))
    } else {
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(now)
            .unwrap_or_default()
    };
    Some(delay.min(MAX_RATE_LIMIT_DELAY))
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
                let delay = policy
                    .retry_on
                    .retry_429
                    .then(|| rate_limit_delay(&err, SystemTime::now()))
                    .flatten()
                    .unwrap_or_else(|| backoff(policy.base_delay, attempt + 1));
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
                    now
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
    async fn invalid_retry_after_uses_existing_jittered_backoff() {
        let started = tokio::time::Instant::now();
        let result = run_with_retry(policy(true, 1), request, |_, attempt| async move {
            if attempt == 0 {
                Err(error(
                    StatusCode::TOO_MANY_REQUESTS,
                    Some("invalid"),
                    "temporary",
                ))
            } else {
                Ok(())
            }
        })
        .await;
        assert!(result.is_ok());
        assert!(
            (Duration::from_millis(180)..=Duration::from_millis(221)).contains(&started.elapsed())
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
                let result: Result<(), _> = run_with_retry(policy(true, 2), request, |_, _| {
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
            let result = run_with_retry(policy(enabled, 1), request, |_, attempt| {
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
            run_with_retry(policy(true, 2), request, |_, _| {
                observed.fetch_add(1, Ordering::SeqCst);
                async {
                    Err::<(), _>(error(
                        StatusCode::TOO_MANY_REQUESTS,
                        Some("60"),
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
        tokio::time::advance(Duration::from_secs(120)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
