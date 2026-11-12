use std::sync::Arc;

use transport_client::HttpTransport;
use transport_client::Request;
use transport_client::RequestBody;
use transport_client::Response;
use transport_client::StreamResponse;
use transport_client::TransportError;
use transport_client_types::RequestTelemetry;
use http::HeaderMap;
use http::Method;
use model_service_api::ApiError;
use model_service_api::Provider;
use model_service_api::SharedAuthProvider;
use serde_json::Value;

use crate::transport_telemetry::run_with_request_telemetry;

pub(crate) struct EndpointSession<T: HttpTransport> {
    transport: T,
    provider: Provider,
    auth: SharedAuthProvider,
    request_telemetry: Option<Arc<dyn RequestTelemetry>>,
}

impl<T: HttpTransport> EndpointSession<T> {
    pub(crate) fn new(transport: T, provider: Provider, auth: SharedAuthProvider) -> Self {
        Self {
            transport,
            provider,
            auth,
            request_telemetry: None,
        }
    }

    pub(crate) fn with_request_telemetry(
        mut self,
        request: Option<Arc<dyn RequestTelemetry>>,
    ) -> Self {
        self.request_telemetry = request;
        self
    }

    pub(crate) fn provider(&self) -> &Provider {
        &self.provider
    }

    fn make_request(
        &self,
        method: &Method,
        path: &str,
        extra_headers: &HeaderMap,
        body: Option<&Value>,
    ) -> Request {
        let mut request = self.provider.build_request(method.clone(), path);
        request.headers.extend(extra_headers.clone());
        if let Some(body) = body {
            request.body = Some(RequestBody::Json(body.clone()));
        }
        request
    }

    pub(crate) async fn execute(
        &self,
        method: Method,
        path: &str,
        extra_headers: HeaderMap,
        body: Option<Value>,
    ) -> Result<Response, ApiError> {
        self.execute_with(method, path, extra_headers, body, |_| {})
            .await
    }

    pub(crate) async fn execute_with<C>(
        &self,
        method: Method,
        path: &str,
        extra_headers: HeaderMap,
        body: Option<Value>,
        configure: C,
    ) -> Result<Response, ApiError>
    where
        C: Fn(&mut Request),
    {
        let make_request = || {
            let mut request = self.make_request(&method, path, &extra_headers, body.as_ref());
            configure(&mut request);
            request
        };

        run_with_request_telemetry(
            self.provider.retry.to_policy(),
            self.request_telemetry.clone(),
            make_request,
            |request, attempt| {
                let auth = self.auth.clone();
                let transport = &self.transport;
                let telemetry = self.request_telemetry.clone();
                async move {
                    let phase = crate::ProviderPhase::start("http_apply_auth");
                    let result = auth.apply_auth(request).await;
                    phase.finish(if result.is_ok() { "end" } else { "failed" });
                    let request = result.map_err(TransportError::from)?;
                    if let Some(telemetry) = telemetry {
                        telemetry.on_request_transport_invoked(attempt);
                    }
                    transport.execute(request).await
                }
            },
        )
        .await
        .map_err(ApiError::from)
    }

    pub(crate) async fn stream_with<C>(
        &self,
        method: Method,
        path: &str,
        extra_headers: HeaderMap,
        body: Option<Value>,
        configure: C,
    ) -> Result<StreamResponse, ApiError>
    where
        C: Fn(&mut Request),
    {
        let stream_idle_timeout = self.provider.stream_idle_timeout;
        let make_request = || {
            let mut request = self.make_request(&method, path, &extra_headers, body.as_ref());
            configure(&mut request);
            request
        };

        run_with_request_telemetry(
            self.provider.retry.to_policy(),
            self.request_telemetry.clone(),
            make_request,
            |request, attempt| {
                let auth = self.auth.clone();
                let transport = &self.transport;
                let telemetry = self.request_telemetry.clone();
                async move {
                    let phase = crate::ProviderPhase::start("http_apply_auth");
                    let result = auth.apply_auth(request).await;
                    phase.finish(if result.is_ok() { "end" } else { "failed" });
                    let request = result.map_err(TransportError::from)?;
                    if let Some(telemetry) = telemetry {
                        telemetry.on_request_transport_invoked(attempt);
                    }
                    // No stream activity is possible until headers arrive. Apply the
                    // existing idle budget to each opening attempt, not the response body
                    // or the total generation duration. The ordinary retry policy owns recovery.
                    let phase = crate::ProviderPhase::start("http_transport_open");
                    match tokio::time::timeout(stream_idle_timeout, transport.stream(request)).await {
                        Ok(result) => {
                            phase.finish(if result.is_ok() { "opened" } else { "failed" });
                            result
                        },
                        Err(_) => {
                            phase.finish("timedOut");
                            tracing::warn!(
                                attempt,
                                idle_timeout_ms = stream_idle_timeout.as_millis(),
                                "HTTP stream opening timed out"
                            );
                            Err(TransportError::Timeout)
                        }
                    }
                }
            },
        )
        .await
        .map_err(ApiError::from)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use async_trait::async_trait;
    use bytes::Bytes;
    use futures::StreamExt;
    use model_service_api::AuthProvider;
    use model_service_api::RetryConfig;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tokio::sync::Notify;

    struct NoAuth;
    impl AuthProvider for NoAuth {
        fn add_auth_headers(&self, _: &mut HeaderMap) {}
    }

    struct PendingGuard(Arc<AtomicUsize>);
    impl Drop for PendingGuard {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct HeaderFixture {
        calls: Arc<AtomicUsize>,
        dropped: Arc<AtomicUsize>,
        started: Arc<Notify>,
    }

    #[async_trait]
    impl HttpTransport for HeaderFixture {
        async fn execute(&self, _: Request) -> Result<Response, TransportError> {
            unreachable!("stream-only fixture")
        }

        async fn stream(&self, _: Request) -> Result<StreamResponse, TransportError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                let _guard = PendingGuard(Arc::clone(&self.dropped));
                self.started.notify_one();
                return std::future::pending().await;
            }
            Ok(StreamResponse {
                status: http::StatusCode::OK,
                headers: HeaderMap::new(),
                bytes: Box::pin(futures::stream::once(async {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    Ok(Bytes::from_static(b"slow body"))
                })),
            })
        }
    }

    fn session(retries: u64, timeout: Duration) -> EndpointSession<HeaderFixture> {
        EndpointSession::new(
            HeaderFixture {
                calls: Arc::new(AtomicUsize::new(0)),
                dropped: Arc::new(AtomicUsize::new(0)),
                started: Arc::new(Notify::new()),
            },
            Provider {
                name: "local".to_string(),
                base_url: "http://localhost".to_string(),
                query_params: None,
                headers: HeaderMap::new(),
                retry: RetryConfig {
                    max_attempts: retries,
                    base_delay: Duration::from_millis(1),
                    retry_429: false,
                    retry_5xx: false,
                    retry_transport: true,
                },
                stream_idle_timeout: timeout,
            },
            Arc::new(NoAuth),
        )
    }

    pub(crate) async fn exercise_auth_phase_fixtures() {
        struct FixtureAuth(bool);
        impl AuthProvider for FixtureAuth {
            fn add_auth_headers(&self, _: &mut HeaderMap) {}
            fn apply_auth(&self, _: Request) -> model_service_api::AuthProviderFuture<'_, Result<Request, model_service_api::AuthError>> {
                Box::pin(async move {
                    if self.0 {
                        return std::future::pending().await;
                    }
                    Err(model_service_api::AuthError::Build("fixture-private-value".into()))
                })
            }
        }
        for pending in [false, true] {
            let mut fixture = session(0, Duration::from_millis(5));
            fixture.auth = Arc::new(FixtureAuth(pending));
            for stream in [false, true] {
                let call = async {
                    if stream {
                        fixture.stream_with(Method::POST, "responses", HeaderMap::new(), None, |_| {}).await.map(|_| ())
                    } else {
                        fixture.execute(Method::POST, "responses", HeaderMap::new(), None).await.map(|_| ())
                    }
                };
                let result = tokio::time::timeout(Duration::from_millis(20), call).await;
                if pending {
                    assert!(result.is_err());
                } else {
                    assert!(result.unwrap().is_err());
                }
            }
            assert_eq!(fixture.transport.calls.load(Ordering::SeqCst), 0);
        }
    }

    #[tokio::test]
    async fn stream_opening_timeout_is_typed_and_drops_pending_transport() {
        let session = session(0, Duration::from_millis(10));
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            session.stream_with(Method::POST, "responses", HeaderMap::new(), None, |_| {}),
        )
        .await
        .expect("opening must have a finite inactivity bound");
        assert!(matches!(result, Err(ApiError::Transport(TransportError::Timeout))));
        assert_eq!(session.transport.dropped.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stream_opening_timeout_retries_without_limiting_body_duration() {
        let session = session(1, Duration::from_millis(10));
        let mut response = tokio::time::timeout(
            Duration::from_secs(2),
            session.stream_with(Method::POST, "responses", HeaderMap::new(), None, |_| {}),
        )
        .await
        .expect("retry must finish")
        .expect("second opening should succeed");
        assert_eq!(session.transport.calls.load(Ordering::SeqCst), 2);
        assert_eq!(session.transport.dropped.load(Ordering::SeqCst), 1);
        assert_eq!(
            response.bytes.next().await.unwrap().unwrap(),
            Bytes::from_static(b"slow body"),
        );
    }

    #[tokio::test]
    async fn cancelling_stream_opening_drops_transport_before_idle_budget() {
        let session = session(0, Duration::from_secs(60));
        let mut opening = Box::pin(
            session.stream_with(Method::POST, "responses", HeaderMap::new(), None, |_| {}),
        );
        tokio::select! {
            _ = session.transport.started.notified() => {}
            _ = &mut opening => panic!("headers should remain pending"),
        }
        drop(opening);
        assert_eq!(session.transport.dropped.load(Ordering::SeqCst), 1);
        assert_eq!(session.transport.calls.load(Ordering::SeqCst), 1);
    }
}
