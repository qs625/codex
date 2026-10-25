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
