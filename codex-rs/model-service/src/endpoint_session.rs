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

/// ModelHub accepts opaque diagnostic IDs; these are not ByteLogID V1/V2.
/// Called after auth for each actual HTTP attempt, outside the model-visible body.
fn add_modelhub_headers(request: &mut Request) -> Result<(), TransportError> {
    for name in ["x-tt-logid", "extra"] {
        if request.headers.get_all(name).iter().count() > 1 {
            return Err(TransportError::Build(format!(
                "duplicate ModelHub {name} header"
            )));
        }
    }
    if let Some(value) = request.headers.get("x-tt-logid") {
        if value
            .to_str()
            .ok()
            .is_none_or(|value| value.trim().is_empty())
        {
            return Err(TransportError::Build(
                "invalid ModelHub x-tt-logid header".into(),
            ));
        }
    }
    let mut extra = match request.headers.get("extra") {
        Some(value) => {
            let value = value
                .to_str()
                .map_err(|_| TransportError::Build("invalid ModelHub extra header".into()))?;
            serde_json::from_str::<serde_json::Map<String, Value>>(value).map_err(|_| {
                TransportError::Build("ModelHub extra header must be a JSON object".into())
            })?
        }
        None => serde_json::Map::new(),
    };
    if let Some(session_id) = extra.get("session_id") {
        if session_id
            .as_str()
            .is_none_or(|value| value.trim().is_empty())
        {
            return Err(TransportError::Build(
                "invalid ModelHub extra.session_id".into(),
            ));
        }
    } else if let Some(thread_id) = request
        .headers
        .get("thread-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.trim().is_empty())
    {
        extra.insert("session_id".into(), Value::String(thread_id.into()));
        let extra = http::HeaderValue::from_str(&Value::Object(extra).to_string())
            .map_err(|_| TransportError::Build("invalid ModelHub extra header".into()))?;
        request.headers.insert("extra", extra);
    }
    if !request.headers.contains_key("x-tt-logid") {
        request.headers.insert(
            "x-tt-logid",
            http::HeaderValue::from_str(&uuid::Uuid::new_v4().to_string()).map_err(|_| {
                TransportError::Build("failed to encode ModelHub diagnostic ID".into())
            })?,
        );
    }
    Ok(())
}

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
        let modelhub = self.provider.is_modelhub_endpoint();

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
                    if modelhub {
                        add_modelhub_headers(&mut request)?;
                    }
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
        let modelhub = self.provider.is_modelhub_endpoint();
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
                    if modelhub {
                        add_modelhub_headers(&mut request)?;
                    }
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
            let mut fixture = recording_session(false, true);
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
        let mut session = recording_session(false, false);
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

    fn recording_session(modelhub: bool, fail_first: bool) -> EndpointSession<RecordingTransport> {
        let mut provider = session(1, Duration::from_secs(10)).provider;
        if modelhub {
            provider.base_url = "https://aidp.bytedance.net/api/modelhub/online/v2/crawl".into();
            provider.retry.retry_429 = true;
        }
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
    async fn ark_retries_429_without_modelhub_headers_or_body_changes() {
        for (stream, custom_headers) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut session = recording_session(false, true);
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
    async fn modelhub_final_outbound_headers_keep_thread_across_turns_and_retries() {
        for stream in [false, true] {
            let session = recording_session(true, true);
            let body = serde_json::json!({
                "messages": [{"role": "user", "content": "fixture"}],
                "tools": [{"type": "function", "function": {"name": "fixture"}}]
            });
            for thread in ["thread-a", "thread-a", "thread-b"] {
                if stream {
                    session
                        .stream_with(
                            Method::POST,
                            "",
                            thread_headers(thread),
                            Some(body.clone()),
                            |_| {},
                        )
                        .await
                        .unwrap();
                } else {
                    session
                        .execute(Method::POST, "", thread_headers(thread), Some(body.clone()))
                        .await
                        .unwrap();
                }
            }
            let requests = session.transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 4);
            let mut ids = std::collections::HashSet::new();
            for (request, thread) in requests
                .iter()
                .zip(["thread-a", "thread-a", "thread-a", "thread-b"])
            {
                let extra: Value =
                    serde_json::from_str(request.headers["extra"].to_str().unwrap()).unwrap();
                assert_eq!(extra["session_id"], thread);
                let id = request.headers["x-tt-logid"].to_str().unwrap();
                assert!(
                    uuid::Uuid::parse_str(id).is_ok(),
                    "opaque UUID, not ByteLogID V1/V2"
                );
                assert!(ids.insert(id.to_string()));
                assert!(!request.headers.contains_key("prompt-cache"));
                assert!(
                    matches!(&request.body, Some(RequestBody::Json(actual)) if actual == &body)
                );
            }
        }
    }

    #[tokio::test]
    async fn modelhub_preserves_explicit_headers_and_merges_extra_fields() {
        let mut session = recording_session(true, false);
        session.provider.headers.insert(
            "x-tt-logid",
            http::HeaderValue::from_static("explicit-opaque-diagnostic-id"),
        );
        session.provider.headers.insert(
            "extra",
            http::HeaderValue::from_static(r#"{"other":{"keep":true}}"#),
        );
        let mut headers = thread_headers("thread-a");
        session
            .execute(Method::POST, "", headers.clone(), None)
            .await
            .unwrap();
        headers.insert(
            "extra",
            http::HeaderValue::from_static(r#"{"session_id":"explicit-session","other":42}"#),
        );
        session
            .execute(Method::POST, "", headers, None)
            .await
            .unwrap();
        let requests = session.transport.requests.lock().unwrap();
        assert_eq!(
            requests[0].headers["x-tt-logid"],
            "explicit-opaque-diagnostic-id"
        );
        assert_eq!(
            requests[1].headers["x-tt-logid"],
            "explicit-opaque-diagnostic-id"
        );
        let first: Value =
            serde_json::from_str(requests[0].headers["extra"].to_str().unwrap()).unwrap();
        assert_eq!(
            first,
            serde_json::json!({"session_id":"thread-a","other":{"keep":true}})
        );
        let second: Value =
            serde_json::from_str(requests[1].headers["extra"].to_str().unwrap()).unwrap();
        assert_eq!(
            second,
            serde_json::json!({"session_id":"explicit-session","other":42})
        );
    }

    #[tokio::test]
    async fn modelhub_rejects_invalid_or_duplicate_explicit_headers_before_send() {
        let session = recording_session(true, false);
        for (name, value, duplicate) in [
            ("x-tt-logid", "", false),
            ("x-tt-logid", " ", false),
            ("x-tt-logid", "valid", true),
            ("extra", "", false),
            ("extra", "invalid", false),
            ("extra", "[]", false),
            ("extra", "null", false),
            ("extra", r#"{"session_id":null}"#, false),
            ("extra", r#"{"session_id":5}"#, false),
            ("extra", r#"{"session_id":" "}"#, false),
            ("extra", "{}", true),
        ] {
            let mut headers = thread_headers("thread-a");
            headers.insert(name, http::HeaderValue::from_str(value).unwrap());
            if duplicate {
                headers.append(name, http::HeaderValue::from_str(value).unwrap());
            }
            for stream in [false, true] {
                let result = if stream {
                    session
                        .stream_with(Method::POST, "", headers.clone(), None, |_| {})
                        .await
                        .map(|_| ())
                } else {
                    session
                        .execute(Method::POST, "", headers.clone(), None)
                        .await
                        .map(|_| ())
                };
                assert!(matches!(
                    result,
                    Err(ApiError::Transport(TransportError::Build(_)))
                ));
            }
        }
        for name in ["x-tt-logid", "extra"] {
            let mut headers = thread_headers("thread-a");
            headers.insert(name, http::HeaderValue::from_bytes(b"\xff").unwrap());
            let result = session.execute(Method::POST, "", headers, None).await;
            assert!(matches!(
                result,
                Err(ApiError::Transport(TransportError::Build(_)))
            ));
        }
        assert!(session.transport.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn modelhub_without_thread_does_not_invent_catalog_session() {
        let session = recording_session(true, false);
        session
            .execute(Method::GET, "", HeaderMap::new(), None)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "extra",
            http::HeaderValue::from_static(r#"{ "other": true }"#),
        );
        session
            .execute(Method::GET, "", headers, None)
            .await
            .unwrap();
        let requests = session.transport.requests.lock().unwrap();
        assert!(!requests[0].headers.contains_key("extra"));
        assert_eq!(requests[1].headers["extra"], r#"{ "other": true }"#);
        assert!(
            requests
                .iter()
                .all(|request| request.headers.contains_key("x-tt-logid"))
        );
    }

    #[tokio::test]
    async fn invalid_raw_modelhub_header_configuration_fails_before_transport() {
        for name in ["x-tt-logid", "extra"] {
            let mut session = recording_session(true, false);
            session.provider = model_service_api::model_provider_info_to_api_provider(
                &model_service_api::ModelProviderInfo {
                    base_url: Some(
                        "https://aidp.bytedance.net/api/modelhub/online/v2/crawl".into(),
                    ),
                    http_headers: Some(std::collections::HashMap::from([(
                        name.into(),
                        "invalid\nvalue".into(),
                    )])),
                    ..Default::default()
                },
                None,
            );
            let result = session
                .execute(Method::POST, "", thread_headers("thread-a"), None)
                .await;
            assert!(matches!(
                result,
                Err(ApiError::Transport(TransportError::Build(_)))
            ));
            assert!(session.transport.requests.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn case_variant_duplicate_configuration_fails_before_transport() {
        for (name, alias, valid) in [
            ("x-tt-logid", "X-TT-LOGID", "explicit-id"),
            ("extra", "Extra", "{}"),
        ] {
            for other in [valid, "invalid\nvalue"] {
                let mut session = recording_session(true, false);
                session.provider = model_service_api::model_provider_info_to_api_provider(
                    &model_service_api::ModelProviderInfo {
                        base_url: Some(
                            "https://aidp.bytedance.net/api/modelhub/online/v2/crawl".into(),
                        ),
                        http_headers: Some(std::collections::HashMap::from([
                            (name.into(), valid.into()),
                            (alias.into(), other.into()),
                        ])),
                        ..Default::default()
                    },
                    None,
                );
                for stream in [false, true] {
                    let result = if stream {
                        session
                            .stream_with(Method::POST, "", thread_headers("thread-a"), None, |_| {})
                            .await
                            .map(|_| ())
                    } else {
                        session
                            .execute(Method::POST, "", thread_headers("thread-a"), None)
                            .await
                            .map(|_| ())
                    };
                    assert!(matches!(
                        result,
                        Err(ApiError::Transport(TransportError::Build(_)))
                    ));
                }
                assert!(session.transport.requests.lock().unwrap().is_empty());
            }
        }
    }

    #[tokio::test]
    async fn non_modelhub_outbound_headers_and_body_remain_unchanged() {
        let session = recording_session(false, false);
        let mut headers = thread_headers("thread-a");
        headers.insert(
            "extra",
            http::HeaderValue::from_static("invalid-but-not-modelhub"),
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
