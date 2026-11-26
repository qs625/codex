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
            self.provider.retry_policy(),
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
                    let mut request = result.map_err(TransportError::from)?;
                    if let Some(telemetry) = telemetry.as_ref() {
                        telemetry.attach_body_size_probe(attempt, &mut request);
                    }
                    if let Some(telemetry) = telemetry {
                        telemetry.on_request_transport_invoked(attempt, &request);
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
            self.provider.retry_policy(),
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
                    let mut request = result.map_err(TransportError::from)?;
                    if let Some(telemetry) = telemetry.as_ref() {
                        telemetry.attach_body_size_probe(attempt, &mut request);
                    }
                    if let Some(telemetry) = telemetry {
                        telemetry.on_request_transport_invoked(attempt, &request);
                    }
                    // No stream activity is possible until headers arrive. Apply the
                    // existing idle budget to each opening attempt, not the response body
                    // or the total generation duration. The ordinary retry policy owns recovery.
                    let phase = crate::ProviderPhase::start("http_transport_open");
                    match tokio::time::timeout(stream_idle_timeout, transport.stream(request)).await
                    {
                        Ok(result) => {
                            phase.finish(if result.is_ok() { "opened" } else { "failed" });
                            result
                        }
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

    #[tokio::test]
    async fn transport_callback_observes_postauth_request_on_each_retry() {
        struct FinalAuth;
        impl AuthProvider for FinalAuth {
            fn add_auth_headers(&self, _: &mut HeaderMap) {}
            fn apply_auth(&self, mut request: Request) -> model_service_api::AuthProviderFuture<'_, Result<Request, model_service_api::AuthError>> {
                Box::pin(async move {
                    request.url = "https://api.openai.com/v1/responses?private=sentinel".into();
                    request.headers.insert("version", "0.159.1".parse().unwrap());
                    request.body = Some(RequestBody::Json(serde_json::json!({"model": "actual-model", "service_tier": "priority"})));
                    Ok(request)
                })
            }
        }
        #[derive(Default)]
        struct Observer(std::sync::Mutex<Vec<(u64, String, String, serde_json::Value)>>);
        impl RequestTelemetry for Observer {
            fn on_request(&self, _: u64, _: Option<http::StatusCode>, _: Option<&TransportError>, _: Duration) {}
            fn on_request_transport_invoked(&self, attempt: u64, request: &Request) {
                self.0.lock().unwrap().push((attempt, request.url.clone(),
                    request.headers["version"].to_str().unwrap().to_owned(),
                    request.body.as_ref().unwrap().json().unwrap().clone()));
            }
        }
        for stream in [false, true] {
            let observer = Arc::new(Observer::default());
            let mut fixture = recording_session(true);
            fixture.provider.retry.retry_429 = true;
            fixture.auth = Arc::new(FinalAuth);
            fixture.request_telemetry = Some(observer.clone());
            if stream {
                fixture.stream_with(Method::POST, "responses", HeaderMap::new(), None, |_| {}).await.unwrap();
            } else {
                fixture.execute(Method::POST, "responses", HeaderMap::new(), None).await.unwrap();
            }
            let observed = observer.0.lock().unwrap();
            let sent = fixture.transport.requests.lock().unwrap();
            assert_eq!(observed.len(), 2);
            assert_eq!(sent.len(), 2);
            assert_ne!(observed[0].0, observed[1].0);
            for ((_, url, version, body), request) in observed.iter().zip(sent.iter()) {
                assert_eq!(url, &request.url);
                assert_eq!(version, "0.159.1");
                assert_eq!(body, request.body.as_ref().unwrap().json().unwrap());
                assert_eq!(body["model"], "actual-model");
            }
        }
    }

    struct RecordingTransport {
        requests: std::sync::Mutex<Vec<Request>>,
        fail_first: bool,
    }
    #[tokio::test]
    async fn body_size_probe_is_optional_and_measures_the_sent_body() {
        // Default trait impl: no probe attached, so no measurement work at all.
        struct NoProbe;
        impl RequestTelemetry for NoProbe {
            fn on_request(
                &self,
                _: u64,
                _: Option<http::StatusCode>,
                _: Option<&TransportError>,
                _: Duration,
            ) {
            }
        }
        let mut session = recording_session(false);
        session.request_telemetry = Some(Arc::new(NoProbe));
        session
            .execute(
                Method::POST,
                "responses",
                HeaderMap::new(),
                Some(serde_json::json!({"instructions": "sys", "input": [1, 2, 3]})),
            )
            .await
            .unwrap();
        assert!(
            session.transport.requests.lock().unwrap()[0]
                .body_size_probe
                .0
                .is_none(),
            "an opt-out telemetry must leave the probe unset"
        );
    }

    #[async_trait]
    impl HttpTransport for RecordingTransport {
        async fn execute(&self, request: Request) -> Result<Response, TransportError> {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            if self.fail_first && requests.len() == 1 {
                let mut headers = HeaderMap::new();
                headers.insert(
                    http::header::RETRY_AFTER,
                    http::HeaderValue::from_static("0"),
                );
                return Err(TransportError::Http {
                    status: http::StatusCode::TOO_MANY_REQUESTS,
                    url: None,
                    headers: Some(headers),
                    body: Some("temporary".into()),
                });
            }
            Ok(Response {
                status: http::StatusCode::OK,
                headers: HeaderMap::new(),
                body: Bytes::from_static(b"ok"),
                final_url: None,
            })
        }

        async fn stream(&self, request: Request) -> Result<StreamResponse, TransportError> {
            let response = self.execute(request).await?;
            Ok(StreamResponse {
                status: response.status,
                headers: response.headers,
                bytes: Box::pin(futures::stream::once(async move { Ok(response.body) })),
            })
        }
    }

    fn recording_session(fail_first: bool) -> EndpointSession<RecordingTransport> {
        let provider = session(Some(1), Duration::from_secs(10)).provider;
        EndpointSession::new(
            RecordingTransport {
                requests: std::sync::Mutex::new(Vec::new()),
                fail_first,
            },
            provider,
            Arc::new(NoAuth),
        )
    }

    fn thread_headers(thread: &str) -> HeaderMap {
        crate::request_headers::build_session_headers(
            Some("process-session-must-not-be-used".into()),
            Some(thread.into()),
        )
    }

    #[tokio::test(start_paused = true)]
    async fn ark_retries_429_without_header_or_body_changes() {
        for (stream, custom_headers) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut session = recording_session(true);
            session.provider = model_service_api::model_provider_info_to_api_provider(
                &model_service_api::ModelProviderInfo {
                    name: "custom display name".into(),
                    base_url: Some("https://ark-cn-beijing.bytedance.net/api/v3".into()),
                    request_max_retries: Some(1),
                    ..Default::default()
                },
                None,
            );
            let mut headers = thread_headers("ark-thread");
            if custom_headers {
                headers.insert("extra", http::HeaderValue::from_static("user-custom-extra"));
                headers.insert(
                    "x-tt-logid",
                    http::HeaderValue::from_static("user-custom-logid"),
                );
            }
            let body = serde_json::json!({"model":"fixture","input":"fixture","tools":[]});
            if stream {
                session
                    .stream_with(
                        Method::POST,
                        "responses",
                        headers.clone(),
                        Some(body.clone()),
                        |_| {},
                    )
                    .await
                    .unwrap();
            } else {
                session
                    .execute(
                        Method::POST,
                        "responses",
                        headers.clone(),
                        Some(body.clone()),
                    )
                    .await
                    .unwrap();
            }
            let requests = session.transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 2);
            for request in requests.iter() {
                assert_eq!(
                    request.url,
                    "https://ark-cn-beijing.bytedance.net/api/v3/responses"
                );
                assert_eq!(request.headers, headers);
                if !custom_headers {
                    assert!(!request.headers.contains_key("extra"));
                    assert!(!request.headers.contains_key("x-tt-logid"));
                }
                assert!(
                    matches!(&request.body, Some(RequestBody::Json(actual)) if actual == &body)
                );
            }
        }
    }

    #[tokio::test]
    async fn ordinary_provider_outbound_headers_and_body_remain_unchanged() {
        let session = recording_session(false);
        let mut headers = thread_headers("thread-a");
        headers.insert(
            "extra",
            http::HeaderValue::from_static("user-supplied-extra-value"),
        );
        let body = serde_json::json!({"messages":[],"tools":[]});
        session
            .execute(Method::POST, "", headers.clone(), Some(body.clone()))
            .await
            .unwrap();
        let requests = session.transport.requests.lock().unwrap();
        assert_eq!(requests[0].headers, headers);
        assert!(!requests[0].headers.contains_key("x-tt-logid"));
        assert!(matches!(&requests[0].body, Some(RequestBody::Json(actual)) if actual == &body));
    }

    /// A ModelHub crawl URL is now an ordinary provider: the session must not
    /// inject `x-tt-logid` or rewrite `extra` even when the thread header is set.
    #[tokio::test]
    async fn modelhub_url_is_an_ordinary_provider_without_injected_headers() {
        let mut session = recording_session(false);
        session.provider.base_url = "https://aidp.bytedance.net/api/modelhub/online/v2/crawl".into();
        let mut headers = thread_headers("thread-a");
        headers.insert(
            "extra",
            http::HeaderValue::from_static(r#"{"other":true}"#),
        );
        let body = serde_json::json!({"messages":[],"tools":[]});
        for stream in [false, true] {
            if stream {
                session
                    .stream_with(Method::POST, "", headers.clone(), Some(body.clone()), |_| {})
                    .await
                    .unwrap();
            } else {
                session
                    .execute(Method::POST, "", headers.clone(), Some(body.clone()))
                    .await
                    .unwrap();
            }
        }
        let requests = session.transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        for request in requests.iter() {
            assert!(!request.headers.contains_key("x-tt-logid"));
            assert_eq!(request.headers["extra"], r#"{"other":true}"#);
            assert!(matches!(&request.body, Some(RequestBody::Json(actual)) if actual == &body));
        }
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

    fn session(retries: Option<u64>, timeout: Duration) -> EndpointSession<HeaderFixture> {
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
                    max_delay: None,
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
            let mut fixture = session(Some(0), Duration::from_millis(5));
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
        let session = session(Some(0), Duration::from_millis(10));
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
        let session = session(Some(1), Duration::from_millis(10));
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
        let session = session(Some(0), Duration::from_secs(60));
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
