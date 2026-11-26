use std::sync::Arc;
use std::sync::OnceLock;

use http::HeaderMap;
use http::HeaderValue;
use http::Method;
use model_service_api::ApiError;
use model_service_api::Compression;
use model_service_api::FinalizedResponsesApiRequest;
use model_service_api::Provider;
use model_service_api::ResponseStream;
use model_service_api::ResponsesApiRequest;
use model_service_api::ResponsesOptions;
use model_service_api::SharedAuthProvider;
use model_service_api::SseTelemetry;
use protocol::error::ModelInputItemReference;
use serde_json::Value;
use tracing::instrument;
use transport_client::HttpTransport;
use transport_client::RequestCompression;
use transport_client_types::RequestTelemetry;

use crate::endpoint_session::EndpointSession;
use crate::request_headers::build_session_headers;
use crate::request_headers::insert_header;
use crate::request_headers::subagent_header;
use crate::responses_requests::attach_item_ids;
use crate::responses_requests::validate_responses_input_items;
use crate::responses_sse::spawn_response_stream;

pub struct ResponsesClient<T: HttpTransport> {
    session: EndpointSession<T>,
    sse_telemetry: Option<Arc<dyn SseTelemetry>>,
    request_telemetry: Option<Arc<dyn RequestTelemetry>>,
}

/// Counts the bytes `serde_json` would write without buffering them, so the byte
/// guard measures the exact serialized body without allocating a second copy.
struct ByteCounter(usize);

impl std::io::Write for ByteCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Exact length of the JSON `serde_json` would produce for `body`, without
/// allocating it. Shared with the WebSocket path so both transports measure the
/// same bytes.
pub(crate) fn measure_json_len<T>(body: &T) -> Result<usize, serde_json::Error>
where
    T: serde::Serialize + ?Sized,
{
    let mut counter = ByteCounter(0);
    serde_json::to_writer(&mut counter, body)?;
    Ok(counter.0)
}

impl<T: HttpTransport> ResponsesClient<T> {
    pub fn new(transport: T, provider: Provider, auth: SharedAuthProvider) -> Self {
        Self {
            session: EndpointSession::new(transport, provider, auth),
            sse_telemetry: None,
            request_telemetry: None,
        }
    }

    pub fn with_telemetry(
        self,
        request: Option<Arc<dyn RequestTelemetry>>,
        sse: Option<Arc<dyn SseTelemetry>>,
    ) -> Self {
        Self {
            session: self.session.with_request_telemetry(request.clone()),
            sse_telemetry: sse,
            request_telemetry: request,
        }
    }

    pub async fn stream_request(
        &self,
        request: ResponsesApiRequest,
        options: ResponsesOptions,
    ) -> Result<ResponseStream, ApiError> {
        self.stream_finalized_request(FinalizedResponsesApiRequest::finalize(request), options)
            .await
    }

    #[instrument(
        name = "responses.stream_request",
        level = "info",
        skip_all,
        fields(transport = "responses_http", http.method = "POST", api.path = "responses")
    )]
    pub(crate) async fn stream_finalized_request(
        &self,
        request: FinalizedResponsesApiRequest,
        options: ResponsesOptions,
    ) -> Result<ResponseStream, ApiError> {
        let ResponsesOptions {
            session_id,
            thread_id,
            session_source,
            extra_headers,
            compression,
            turn_state,
            max_request_bytes,
        } = options;

        let raw_request = request.as_request();
        validate_responses_input_items(request.input(), request.input_sources())?;
        let input_sources = request.input_sources().to_vec();
        let serialize_started = std::time::Instant::now();
        let body_result = serde_json::to_value(&request);
        if let Some(telemetry) = &self.request_telemetry {
            telemetry.on_request_serialize(serialize_started.elapsed(), body_result.is_ok());
        }
        let mut body = body_result.map_err(|error| {
            ApiError::Stream(format!("failed to encode responses request: {error}"))
        })?;
        if raw_request.store && self.session.provider().is_azure_responses_endpoint() {
            attach_item_ids(&mut body, request.input());
        }
        // Byte guard: the provider's hard limit is on serialized bytes, while
        // auto-compaction only tracks tokens. Measure the exact body we are
        // about to send (after any request-shaping, before transport-level
        // encoding) and surface an oversized body as a recoverable error so the
        // turn compacts instead of hitting the provider limit.
        //
        // This is a conservative pre-compression measure: headers and zstd
        // framing are not counted, so a body can only be rejected earlier than
        // the provider would reject it. Unset keeps the old behaviour and costs
        // nothing; set, it costs one extra serialization pass per request.
        if let Some(limit) = max_request_bytes {
            let bytes = measure_json_len(&body).map_err(|error| {
                ApiError::Stream(format!("failed to measure responses request: {error}"))
            })?;
            if bytes > limit {
                return Err(ApiError::RequestBodyTooLarge { bytes, limit });
            }
        }

        let mut headers = extra_headers;
        if let Some(thread_id) = thread_id.as_ref() {
            insert_header(&mut headers, "x-client-request-id", thread_id);
        }
        headers.extend(build_session_headers(session_id, thread_id));
        if let Some(subagent) = subagent_header(&session_source) {
            insert_header(&mut headers, "x-openai-subagent", &subagent);
        }

        self.stream(body, headers, compression, turn_state, input_sources)
            .await
    }

    fn path() -> &'static str {
        "responses"
    }

    #[instrument(
        name = "responses.stream",
        level = "info",
        skip_all,
        fields(
            transport = "responses_http",
            http.method = "POST",
            api.path = "responses",
            turn.has_state = turn_state.is_some()
        )
    )]
    pub async fn stream(
        &self,
        body: Value,
        extra_headers: HeaderMap,
        compression: Compression,
        turn_state: Option<Arc<OnceLock<String>>>,
        input_sources: Vec<Option<ModelInputItemReference>>,
    ) -> Result<ResponseStream, ApiError> {
        let request_compression = match compression {
            Compression::None => RequestCompression::None,
            Compression::Zstd => RequestCompression::Zstd,
        };

        let stream_response = match self
            .session
            .stream_with(
                Method::POST,
                Self::path(),
                extra_headers,
                Some(body),
                |request| {
                    request.headers.insert(
                        http::header::ACCEPT,
                        HeaderValue::from_static("text/event-stream"),
                    );
                    request.compression = request_compression;
                },
            )
            .await
        {
            Ok(response) => response,
            Err(mut error) => {
                model_service_api::attach_model_input_source(&mut error, &input_sources);
                return Err(error);
            }
        };

        Ok(spawn_response_stream(
            stream_response,
            self.session.provider().stream_idle_timeout,
            self.sse_telemetry.clone(),
            turn_state,
            input_sources,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use model_service_api::AuthProvider;
    use model_service_api::RetryConfig;
    use protocol::models::ResponseItem;
    use std::sync::Mutex;
    use std::time::Duration;
    use transport_client::StreamResponse;

    struct NoAuth;

    impl AuthProvider for NoAuth {
        fn add_auth_headers(&self, _: &mut HeaderMap) {}
    }

    struct RecordingTransport {
        sends: Arc<Mutex<usize>>,
    }

    #[async_trait]
    impl HttpTransport for RecordingTransport {
        async fn execute(
            &self,
            _request: transport_client_types::Request,
        ) -> Result<transport_client_types::Response, transport_client_types::TransportError>
        {
            unreachable!("streaming only")
        }

        async fn stream(
            &self,
            _request: transport_client_types::Request,
        ) -> Result<StreamResponse, transport_client_types::TransportError> {
            *self.sends.lock().unwrap() += 1;
            Ok(StreamResponse {
                status: http::StatusCode::OK,
                headers: HeaderMap::new(),
                bytes: Box::pin(futures::stream::empty()),
            })
        }
    }

    fn provider() -> Provider {
        Provider {
            name: "local".to_string(),
            base_url: "http://localhost".to_string(),
            query_params: None,
            headers: HeaderMap::new(),
            retry: RetryConfig {
                max_attempts: Some(1),
                base_delay: Duration::from_millis(1),
                max_delay: None,
                retry_429: false,
                retry_5xx: false,
                retry_transport: false,
            },
            stream_idle_timeout: Duration::from_secs(5),
        }
    }

    fn request(input_text: &str) -> FinalizedResponsesApiRequest {
        FinalizedResponsesApiRequest::finalize(ResponsesApiRequest {
            model: "test-model".to_string(),
            instructions: String::new(),
            input: vec![ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![protocol::models::ContentItem::InputText {
                    text: input_text.to_string(),
                }],
                phase: None,
            }],
            input_sources: vec![None],
            tools: Vec::new(),
            tool_choice: "auto".to_string(),
            parallel_tool_calls: false,
            reasoning: None,
            store: false,
            stream: true,
            include: Vec::new(),
            service_tier: None,
            prompt_cache_key: None,
            text: None,
            client_metadata: None,
            chat_completions_max_tokens: None,
        })
    }

    async fn run(input_text: &str, max_request_bytes: Option<usize>) -> (Result<(), ApiError>, usize) {
        let sends = Arc::new(Mutex::new(0));
        let transport = RecordingTransport {
            sends: Arc::clone(&sends),
        };
        let client = ResponsesClient::new(
            transport,
            provider(),
            Arc::new(NoAuth) as model_service_api::SharedAuthProvider,
        );
        let result = client
            .stream_finalized_request(
                request(input_text),
                ResponsesOptions {
                    max_request_bytes,
                    ..Default::default()
                },
            )
            .await
            .map(|_| ());
        let sent = *sends.lock().unwrap();
        (result, sent)
    }

    #[tokio::test]
    async fn oversized_body_is_refused_before_send() {
        let (result, sent) = run(&"x".repeat(4096), Some(1024)).await;
        match result {
            Err(ApiError::RequestBodyTooLarge { bytes, limit }) => {
                assert!(bytes > limit, "{bytes} must exceed {limit}");
                assert_eq!(limit, 1024);
            }
            other => panic!("expected RequestBodyTooLarge, got {other:?}"),
        }
        assert_eq!(sent, 0, "an oversized body must not reach the transport");
    }

    #[tokio::test]
    async fn unset_limit_sends_normally() {
        let (result, sent) = run(&"x".repeat(4096), None).await;
        assert!(result.is_ok(), "no limit must preserve existing behaviour");
        assert_eq!(sent, 1);
    }

    #[tokio::test]
    async fn body_under_limit_is_sent() {
        let (result, sent) = run("small", Some(1024 * 1024)).await;
        assert!(result.is_ok());
        assert_eq!(sent, 1);
    }

    #[tokio::test]
    async fn body_exactly_at_limit_is_sent() {
        let body = request("small");
        let exact = measure_json_len(&body).expect("measure body");
        let (result, sent) = run("small", Some(exact)).await;
        assert!(result.is_ok(), "a body equal to the limit must be allowed");
        assert_eq!(sent, 1);
    }
}
