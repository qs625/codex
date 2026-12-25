use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Duration;

use utils_rustls_provider::ensure_rustls_crypto_provider;
use futures::SinkExt;
use futures::StreamExt;
use http::HeaderMap;
use http::HeaderName;
use http::HeaderValue;
use http::StatusCode;
use model_service_api::ApiError;
use model_service_api::ApiRuntimeFuture;
use model_service_api::FinalizedResponsesWsRequest;
use model_service_api::Provider;
use model_service_api::ProviderAttemptContext;
use model_service_api::ResponseEvent;
use model_service_api::ResponseStream;
use model_service_api::ResponsesWebsocketConnectRequest;
use model_service_api::ResponsesWebsocketConnectionRuntime;
use model_service_api::ResponsesWebsocketConnectorRuntime;
use model_service_api::ResponsesWsRequest;
use model_service_api::SharedAuthProvider;
use model_service_api::WebsocketTelemetry;
use model_service_api::rate_limits::parse_rate_limit_event;
use serde::Deserialize;
use serde_json::Value;
use serde_json::map::Map as JsonMap;

use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::time::Instant;
use tokio::time::timeout_at;
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::connect_async_tls_with_config;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tracing::Instrument;
use tracing::debug;
use tracing::error;
use tracing::info;
use tracing::instrument;
use tracing::trace;
use transport_client::TransportError;
use transport_client::maybe_build_rustls_client_config_with_custom_ca;
use tungstenite::extensions::ExtensionsConfig;
use tungstenite::extensions::compression::deflate::DeflateConfig;
use tungstenite::protocol::WebSocketConfig;
use url::Url;

use crate::request_headers::merge_request_headers;
use crate::request_headers::with_default_client_headers;
use crate::responses_requests::validate_responses_input_items;
use crate::responses_sse::ResponsesStreamEvent;
use crate::responses_sse::process_responses_event_observed;
use crate::responses_sse::response_event_channel;
use crate::responses_sse::response_stream_from_receiver;
use crate::transport_telemetry::summarize_websocket_poll;

fn websocket_url_for_provider_path(
    provider: &Provider,
    path: &str,
) -> Result<Url, url::ParseError> {
    let mut url = Url::parse(&provider.url_for_path(path))?;

    let scheme = match url.scheme() {
        "http" => "ws",
        "https" => "wss",
        "ws" | "wss" => return Ok(url),
        _ => return Ok(url),
    };
    let _ = url.set_scheme(scheme);
    Ok(url)
}

/// Log-safe projection of a websocket URL: `scheme://host/path` only.
///
/// Provider base URLs may carry credentials in the query string (ModelHub-style
/// `ak=<api key>`) or in the userinfo. Neither may reach the stderr logger,
/// the persistent log DB, or the feedback ring buffer.
fn redacted_url_for_log(url: &Url) -> String {
    let mut redacted = url.clone();
    redacted.set_query(None);
    redacted.set_fragment(None);
    redacted.set_password(None).ok();
    redacted.set_username("").ok();
    redacted.to_string()
}
struct WsStream {
    tx_command: mpsc::Sender<WsCommand>,
    rx_message: mpsc::Receiver<Result<Message, WsError>>,
    pump_task: tokio::task::JoinHandle<()>,
}

/// Bound on frames buffered between the websocket pump task and the reader.
///
/// The pump task awaits when this queue is full, which applies backpressure to
/// the socket instead of buffering an unbounded response in memory while the
/// downstream consumer is slow.
const WS_MESSAGE_QUEUE_CAPACITY: usize = 64;

enum WsCommand {
    Send {
        message: Message,
        tx_result: oneshot::Sender<Result<(), WsError>>,
        usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    },
}

impl WsStream {
    fn new(inner: WebSocketStream<MaybeTlsStream<TcpStream>>) -> Self {
        let (tx_command, mut rx_command) = mpsc::channel::<WsCommand>(32);
        let (tx_message, rx_message) =
            mpsc::channel::<Result<Message, WsError>>(WS_MESSAGE_QUEUE_CAPACITY);

        let pump_task = tokio::spawn(async move {
            let mut inner = inner;
            loop {
                tokio::select! {
                    command = rx_command.recv() => {
                        let Some(command) = command else {
                            break;
                        };
                        match command {
                            WsCommand::Send { message, tx_result, usage_attempt } => {
                                if let Some(usage) = usage_attempt.as_ref() { usage.send_started(); }
                                let result = inner.send(message).await;
                                let should_break = result.is_err();
                                let _ = tx_result.send(result);
                                drop(usage_attempt);
                                if should_break {
                                    break;
                                }
                            }
                        }
                    }
                    message = inner.next() => {
                        let Some(message) = message else {
                            break;
                        };
                        match message {
                            Ok(Message::Ping(payload)) => {
                                if let Err(err) = inner.send(Message::Pong(payload)).await {
                                    let _ = tx_message.send(Err(err)).await;
                                    break;
                                }
                            }
                            Ok(Message::Pong(_)) => {}
                            Ok(message @ (Message::Text(_)
                            | Message::Binary(_)
                            | Message::Close(_)
                            | Message::Frame(_))) => {
                                let is_close = matches!(message, Message::Close(_));
                                if tx_message.send(Ok(message)).await.is_err() {
                                    break;
                                }
                                if is_close {
                                    break;
                                }
                            }
                            Err(err) => {
                                let _ = tx_message.send(Err(err)).await;
                                break;
                            }
                        }
                    }
                }
            }
        });

        Self {
            tx_command,
            rx_message,
            pump_task,
        }
    }

    async fn send_observed(
        &self,
        message: Message,
        usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    ) -> Result<(), WsError> {
        struct AdmissionGuard {
            usage: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
            admitted: bool,
        }
        impl Drop for AdmissionGuard {
            fn drop(&mut self) {
                if !self.admitted
                    && let Some(usage) = self.usage.as_ref()
                {
                    usage.no_send();
                }
            }
        }
        let mut admission = AdmissionGuard {
            usage: usage_attempt.clone(),
            admitted: false,
        };
        if let Some(usage) = usage_attempt.as_ref() {
            usage.possible_send();
        }
        let (tx_result, rx_result) = oneshot::channel();
        self.tx_command.send(WsCommand::Send { message, tx_result, usage_attempt })
            .await.map_err(|_| WsError::ConnectionClosed)?;
        admission.admitted = true;
        rx_result.await.unwrap_or(Err(WsError::ConnectionClosed))
    }

    async fn next(&mut self) -> Option<Result<Message, WsError>> {
        self.rx_message.recv().await
    }
}

impl Drop for WsStream {
    fn drop(&mut self) {
        self.pump_task.abort();
    }
}

const X_CODEX_TURN_STATE_HEADER: &str = "x-codex-turn-state";
const X_MODELS_ETAG_HEADER: &str = "x-models-etag";
const OPENAI_MODEL_HEADER: &str = "openai-model";
const WEBSOCKET_CONNECTION_LIMIT_REACHED_CODE: &str = "websocket_connection_limit_reached";
const WEBSOCKET_CONNECTION_LIMIT_REACHED_MESSAGE: &str = "Responses websocket connection limit reached (60 minutes). Create a new websocket connection to continue.";

pub struct ResponsesWebsocketConnection {
    wire_route: Option<crate::phase_trace::WireRoute>,
    stream: Arc<Mutex<Option<WsStream>>>,
    idle_timeout: Duration,
    server_reasoning_included: Option<bool>,
    models_etag: Option<String>,
    server_model: Option<String>,
    telemetry: Option<Arc<dyn WebsocketTelemetry>>,
}

impl std::fmt::Debug for ResponsesWebsocketConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResponsesWebsocketConnection")
            .field("stream", &"<ws-stream>")
            .field("idle_timeout", &self.idle_timeout)
            .field("server_reasoning_included", &self.server_reasoning_included)
            .field("models_etag", &self.models_etag)
            .field("server_model", &self.server_model)
            .field("telemetry", &self.telemetry.as_ref().map(|_| "<telemetry>"))
            .finish()
    }
}

impl ResponsesWebsocketConnection {
    fn new(
        stream: WsStream,
        wire_route: Option<crate::phase_trace::WireRoute>,
        idle_timeout: Duration,
        server_reasoning_included: Option<bool>,
        models_etag: Option<String>,
        server_model: Option<String>,
        telemetry: Option<Arc<dyn WebsocketTelemetry>>,
    ) -> Self {
        Self {
            wire_route,
            stream: Arc::new(Mutex::new(Some(stream))),
            idle_timeout,
            server_reasoning_included,
            models_etag,
            server_model,
            telemetry,
        }
    }

    pub async fn is_closed(&self) -> bool {
        let phase = crate::ProviderPhase::start("ws_existing_lock");
        let guard = self.stream.lock().await;
        phase.finish("acquired");
        guard.is_none()
    }

    #[instrument(
        name = "responses_websocket.send_response_processed",
        level = "info",
        skip_all,
        fields(transport = "responses_websocket", api.path = "responses")
    )]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the guard serializes exclusive use of the websocket while sending a request frame"
    )]
    pub async fn send_response_processed(&self, response_id: String) -> Result<(), ApiError> {
        let request = FinalizedResponsesWsRequest::response_processed(response_id);
        let request_body = serde_json::to_value(&request).map_err(|err| {
            ApiError::Stream(format!("failed to encode websocket request: {err}"))
        })?;

        let phase = crate::ProviderPhase::start("ws_ack_lock");
        let mut guard = self.stream.lock().await;
        phase.finish("acquired");
        let Some(ws_stream) = guard.as_mut() else {
            return Err(ApiError::Stream(
                "websocket connection is closed".to_string(),
            ));
        };

        let result = send_websocket_request(
            ws_stream,
            request_body,
            self.idle_timeout,
            // response.processed is an acknowledgement, not a provider attempt.
            None,
            /*connection_reused*/ true,
            None,
            None,
        )
        .await;
        if result.is_err() {
            let failed_stream = guard.take();
            drop(guard);
            drop(failed_stream);
        }
        result
    }

    #[instrument(
        name = "responses_websocket.stream_request",
        level = "info",
        skip_all,
        fields(transport = "responses_websocket", api.path = "responses")
    )]
    pub async fn stream_request(
        &self,
        request: ResponsesWsRequest,
        connection_reused: bool,
        context: ProviderAttemptContext,
    ) -> Result<ResponseStream, ApiError> {
        self.stream_finalized_request(
            FinalizedResponsesWsRequest::finalize(request),
            connection_reused,
            context,
            None,
        )
        .await
    }

    async fn stream_finalized_request(
        &self,
        request: FinalizedResponsesWsRequest,
        connection_reused: bool,
        context: ProviderAttemptContext,
        usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    ) -> Result<ResponseStream, ApiError> {
        let (tx_event, rx_event, terminal_error) = response_event_channel();
        let stream = Arc::clone(&self.stream);
        let idle_timeout = self.idle_timeout;
        let server_reasoning_included = self.server_reasoning_included;
        let models_etag = self.models_etag.clone();
        let server_model = self.server_model.clone();
        let telemetry = self.telemetry.clone();
        if let Err(error) = validate_responses_input_items(request.input(), request.input_sources())
        {
            record_websocket_presend_failure(
                telemetry.as_ref(),
                context,
                connection_reused,
                &error,
            );
            return Err(error);
        }
        let input_sources = request.input_sources().to_vec();
        let request_body = match serde_json::to_value(&request) {
            Ok(body) => body,
            Err(err) => {
                let error = ApiError::Stream(format!("failed to encode websocket request: {err}"));
                record_websocket_presend_failure(
                    telemetry.as_ref(),
                    context,
                    connection_reused,
                    &error,
                );
                return Err(error);
            }
        };

        let phase = crate::ProviderPhase::start_attempt("ws_request_lock", context, connection_reused);
        let mut guard = stream.lock_owned().await;
        phase.finish("acquired");
        let Some(ws_stream) = guard.as_mut() else {
            let error = ApiError::Stream("websocket connection is closed".to_string());
            record_websocket_presend_failure(
                telemetry.as_ref(),
                context,
                connection_reused,
                &error,
            );
            return Err(error);
        };
        let phase = crate::ProviderPhase::start_attempt("ws_send", context, connection_reused);
        crate::phase_trace::wire_facts(self.wire_route.as_ref(), Some(&request_body), context, "websocket");
        let send_result = send_websocket_request(
            ws_stream,
            request_body,
            idle_timeout,
            telemetry.as_ref(),
            connection_reused,
            Some(context),
            usage_attempt.clone(),
        )
        .await;
        phase.finish(if send_result.is_ok() { "end" } else { "failed" });
        if let Err(err) = send_result {
            let failed_stream = guard.take();
            drop(guard);
            drop(failed_stream);
            return Err(err);
        }

        let current_span = crate::ProviderPhase::task_span();
        tokio::spawn(
            async move {
                let mut delivery = crate::phase_trace::ResponseDeliveryTrace::new("ws_reader", Some(context));
                if let Some(model) = server_model {
                    let _ = delivery.send(tx_event.send(Ok(ResponseEvent::ServerModel(model)))).await;
                }
                if let Some(etag) = models_etag {
                    let _ = delivery.send(tx_event.send(Ok(ResponseEvent::ModelsEtag(etag)))).await;
                }
                if let Some(included) = server_reasoning_included {
                    let _ = delivery.send(tx_event
                        .send(Ok(ResponseEvent::ServerReasoningIncluded(included))))
                        .await;
                }
                let phase = crate::ProviderPhase::start_attempt("ws_reader", context, connection_reused);
                let result = {
                    match guard.as_mut() {
                        Some(ws_stream) => {
                            read_websocket_response_stream(
                                ws_stream,
                                tx_event.clone(),
                                idle_timeout,
                                telemetry,
                                input_sources,
                                usage_attempt,
                                context,
                                delivery,
                            )
                            .await
                        }
                        None => Err(ApiError::Stream(
                            "websocket connection is closed".to_string(),
                        )),
                    }
                };
                phase.finish(if result.is_ok() { "end" } else { "failed" });

                if let Err(err) = result {
                    let failed_stream = guard.take();
                    drop(guard);
                    drop(failed_stream);
                    terminal_error.send(Err(err));
                }
            }
            .instrument(current_span),
        );

        Ok(response_stream_from_receiver(
            rx_event, /*upstream_request_id*/ None,
        ))
    }
}

impl ResponsesWebsocketConnectionRuntime for ResponsesWebsocketConnection {
    fn is_closed(&self) -> ApiRuntimeFuture<'_, bool> {
        Box::pin(async move { ResponsesWebsocketConnection::is_closed(self).await })
    }

    fn send_response_processed(
        &self,
        response_id: String,
    ) -> ApiRuntimeFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            ResponsesWebsocketConnection::send_response_processed(self, response_id).await
        })
    }

    fn stream_request(
        &self,
        request: FinalizedResponsesWsRequest,
        connection_reused: bool,
        context: ProviderAttemptContext,
        usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    ) -> ApiRuntimeFuture<'_, Result<ResponseStream, ApiError>> {
        Box::pin(async move {
            ResponsesWebsocketConnection::stream_finalized_request(
                self,
                request,
                connection_reused,
                context,
                usage_attempt,
            )
            .await
        })
    }
}

pub struct ResponsesWebsocketClient {
    provider: Provider,
    auth: SharedAuthProvider,
}

impl ResponsesWebsocketClient {
    pub fn new(provider: Provider, auth: SharedAuthProvider) -> Self {
        Self { provider, auth }
    }

    #[instrument(
        name = "responses_websocket.connect",
        level = "info",
        skip_all,
        fields(transport = "responses_websocket", api.path = "responses")
    )]
    pub async fn connect(
        &self,
        extra_headers: HeaderMap,
        default_headers: HeaderMap,
        turn_state: Option<Arc<OnceLock<String>>>,
        telemetry: Option<Arc<dyn WebsocketTelemetry>>,
    ) -> Result<ResponsesWebsocketConnection, ApiError> {
        let ws_url = websocket_url_for_provider_path(&self.provider, "responses")
            .map_err(|err| ApiError::Stream(format!("failed to build websocket URL: {err}")))?;

        let mut headers = merge_request_headers(
            &self.provider.headers,
            extra_headers,
            with_default_client_headers(default_headers),
        );
        self.auth.add_auth_headers(&mut headers);

        let (stream, _status, server_reasoning_included, models_etag, server_model, wire_route) =
            connect_websocket(ws_url, headers, turn_state.clone()).await?;
        Ok(ResponsesWebsocketConnection::new(
            stream,
            wire_route,
            self.provider.stream_idle_timeout,
            server_reasoning_included,
            models_etag,
            server_model,
            telemetry,
        ))
    }
}

impl ResponsesWebsocketConnectorRuntime for ResponsesWebsocketClient {
    fn connect(
        &self,
        request: ResponsesWebsocketConnectRequest,
    ) -> ApiRuntimeFuture<'_, Result<Box<dyn ResponsesWebsocketConnectionRuntime>, ApiError>> {
        Box::pin(async move {
            let connection = ResponsesWebsocketClient::connect(
                self,
                request.extra_headers,
                request.default_headers,
                request.turn_state,
                request.telemetry,
            )
            .await?;
            Ok(Box::new(connection) as Box<dyn ResponsesWebsocketConnectionRuntime>)
        })
    }
}

async fn connect_websocket(
    url: Url,
    headers: HeaderMap,
    turn_state: Option<Arc<OnceLock<String>>>,
) -> Result<(WsStream, StatusCode, Option<bool>, Option<String>, Option<String>, Option<crate::phase_trace::WireRoute>), ApiError> {
    ensure_rustls_crypto_provider();
    let log_url = redacted_url_for_log(&url);
    info!("connecting to websocket: {log_url}");

    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|err| ApiError::Stream(format!("failed to build websocket request: {err}")))?;
    request.headers_mut().extend(headers);
    let wire_route = if crate::phase_trace::wire_diagnostics_enabled() {
        crate::phase_trace::wire_route(&request.uri().to_string(), request.headers())
    } else {
        None
    };

    let connector = maybe_build_rustls_client_config_with_custom_ca()
        .map_err(|err| ApiError::Stream(format!("failed to configure websocket TLS: {err}")))?
        .map(tokio_tungstenite::Connector::Rustls);

    let response =
        connect_async_tls_with_config(request, Some(websocket_config()), false, connector).await;

    let (stream, response) = match response {
        Ok((stream, response)) => {
            // Handshake response headers can carry session cookies (e.g.
            // `set-cookie: __cf_bm`); never log the header table, only the
            // status plus the closed set of diagnostic headers we already
            // consume.
            info!(
                "successfully connected to websocket: {log_url}, status: {}",
                response.status()
            );
            (stream, response)
        }
        Err(err) => {
            error!("failed to connect to websocket: {err}, url: {log_url}");
            return Err(map_ws_error(err, &url));
        }
    };

    let reasoning_included = crate::responses_sse::parse_reasoning_included_header(response.headers());
    let models_etag = response
        .headers()
        .get(X_MODELS_ETAG_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let server_model = response
        .headers()
        .get(OPENAI_MODEL_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    if let Some(turn_state) = turn_state
        && let Some(header_value) = response
            .headers()
            .get(X_CODEX_TURN_STATE_HEADER)
            .and_then(|value| value.to_str().ok())
    {
        let _ = turn_state.set(header_value.to_string());
    }
    Ok((
        WsStream::new(stream),
        response.status(),
        reasoning_included,
        models_etag,
        server_model,
        wire_route,
    ))
}

fn websocket_config() -> WebSocketConfig {
    let mut extensions = ExtensionsConfig::default();
    extensions.permessage_deflate = Some(DeflateConfig::default());

    let mut config = WebSocketConfig::default();
    config.extensions = extensions;
    config
}

fn map_ws_error(err: WsError, url: &Url) -> ApiError {
    match err {
        WsError::Http(response) => {
            let status = response.status();
            let headers = response.headers().clone();
            let body = response
                .body()
                .as_ref()
                .and_then(|bytes| String::from_utf8(bytes.clone()).ok());
            ApiError::Transport(TransportError::Http {
                status,
                url: Some(redacted_url_for_log(url)),
                headers: Some(headers),
                body,
            })
        }
        WsError::ConnectionClosed | WsError::AlreadyClosed => {
            ApiError::Stream("websocket closed".to_string())
        }
        WsError::Io(err) => ApiError::Transport(TransportError::Network(err.to_string())),
        other => ApiError::Transport(TransportError::Network(other.to_string())),
    }
}

#[derive(Debug, Deserialize)]
struct WrappedWebsocketError {
    code: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WrappedWebsocketErrorEvent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(alias = "status_code")]
    status: Option<u16>,
    #[serde(default)]
    error: Option<WrappedWebsocketError>,
    #[serde(default)]
    headers: Option<JsonMap<String, Value>>,
}

fn parse_wrapped_websocket_error_event(payload: &str) -> Option<WrappedWebsocketErrorEvent> {
    let event: WrappedWebsocketErrorEvent = serde_json::from_str(payload).ok()?;
    if event.kind != "error" {
        return None;
    }
    Some(event)
}

fn map_wrapped_websocket_error_event(
    event: WrappedWebsocketErrorEvent,
    original_payload: String,
) -> Option<ApiError> {
    let WrappedWebsocketErrorEvent {
        status,
        error,
        headers,
        ..
    } = event;

    if let Some(error) = error.as_ref()
        && let Some(code) = error.code.as_deref()
        && code == WEBSOCKET_CONNECTION_LIMIT_REACHED_CODE
    {
        return Some(ApiError::Retryable {
            message: error
                .message
                .clone()
                .unwrap_or_else(|| WEBSOCKET_CONNECTION_LIMIT_REACHED_MESSAGE.to_string()),
            delay: None,
        });
    }

    let status = StatusCode::from_u16(status?).ok()?;
    if status.is_success() {
        return None;
    }

    Some(ApiError::Transport(TransportError::Http {
        status,
        url: None,
        headers: headers.map(json_headers_to_http_headers),
        body: Some(original_payload),
    }))
}

fn json_headers_to_http_headers(headers: JsonMap<String, Value>) -> HeaderMap {
    let mut mapped = HeaderMap::new();
    for (name, value) in headers {
        let Ok(header_name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        let Some(header_value) = json_header_value(value) else {
            continue;
        };
        mapped.insert(header_name, header_value);
    }
    mapped
}

fn json_header_value(value: Value) -> Option<HeaderValue> {
    let value = match value {
        Value::String(value) => value,
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        _ => return None,
    };
    HeaderValue::from_str(&value).ok()
}

fn websocket_failure_class(error: &WsError) -> crate::phase_trace::PhaseFailure {
    use crate::phase_trace::PhaseFailure;
    match error {
        WsError::Io(_) => PhaseFailure::Io,
        WsError::ConnectionClosed | WsError::AlreadyClosed => PhaseFailure::Closed,
        WsError::Protocol(_) | WsError::Utf8(_) | WsError::HttpFormat(_) | WsError::AttackAttempt => PhaseFailure::Protocol,
        WsError::Http(_) => PhaseFailure::Api,
        WsError::Tls(_) => PhaseFailure::Tls,
        WsError::Capacity(_) | WsError::WriteBufferFull(_) => PhaseFailure::Capacity,
        _ => PhaseFailure::WebsocketOther,
    }
}

fn reader_idle_error(context: ProviderAttemptContext) -> ApiError {
    crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::Idle, None);
    ApiError::Stream("idle timeout waiting for websocket".into())
}

fn reader_consumer_error(context: ProviderAttemptContext) -> ApiError {
    crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::ConsumerDropped, None);
    ApiError::Stream("response event consumer dropped".into())
}

fn reader_api_failure(context: ProviderAttemptContext, error: &ApiError) {
    let status = match error {
        ApiError::Transport(TransportError::Http { status, .. }) | ApiError::Api { status, .. } => Some(*status),
        _ => None,
    };
    crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::Api, status);
}

async fn read_websocket_response_stream(
    ws_stream: &mut WsStream,
    tx_event: mpsc::Sender<std::result::Result<ResponseEvent, ApiError>>,
    idle_timeout: Duration,
    telemetry: Option<Arc<dyn WebsocketTelemetry>>,
    input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
    usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    context: ProviderAttemptContext,
    mut delivery: crate::phase_trace::ResponseDeliveryTrace,
) -> Result<(), ApiError> {
    let mut generation = crate::responses_generation::ResponsesGeneration::default();
    let mut last_server_model: Option<String> = None;
    let mut response_deadline = Instant::now() + idle_timeout;
    loop {
        let poll_start = Instant::now();
        let response = timeout_at(response_deadline, ws_stream.next())
            .await
            .map_err(|_| reader_idle_error(context));
        if let Some(t) = telemetry.as_ref() {
            let event = summarize_websocket_poll(&response);
            t.on_ws_event(event.as_ref(), poll_start.elapsed());
        }
        let message = match response {
            Ok(Some(Ok(msg))) => msg,
            Ok(Some(Err(err))) => {
                let status = match &err {
                    WsError::Http(response) => Some(response.status()),
                    _ => None,
                };
                crate::ProviderPhase::failure("ws_reader", context, websocket_failure_class(&err), status);
                return Err(ApiError::Stream(err.to_string()));
            }
            Ok(None) => {
                crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::Closed, None);
                return Err(ApiError::Stream(
                    "stream closed before response.completed".into(),
                ));
            }
            Err(err) => {
                return Err(err);
            }
        };

        match message {
            Message::Text(text) => {
                trace!("websocket event: {}", crate::phase_trace::redacted_event_payload(&text));
                if let Some(wrapped_error) = parse_wrapped_websocket_error_event(&text)
                    && let Some(error) =
                        map_wrapped_websocket_error_event(wrapped_error, text.to_string())
                {
                    let mut error = error;
                    reader_api_failure(context, &error);
                    model_service_api::attach_model_input_source(&mut error, &input_sources);
                    return Err(error);
                }

                let event = match serde_json::from_str::<ResponsesStreamEvent>(&text) {
                    Ok(event) => event,
                    Err(err) => {
                        debug!(
                            "failed to parse websocket event: {err}, data: {}",
                            crate::phase_trace::redacted_event_payload(&text)
                        );
                        continue;
                    }
                };
                let model_verifications = event.model_verifications();
                let response_model = event.response_model();
                let rate_limits = event.kind == "codex.rate_limits";
                let (has_output, complete_stream) = event.observe_generation(&mut generation);
                let processed = process_responses_event_observed(event, Some(context));
                if let Ok(Some(event)) = &processed { delivery.observe(event); }
                if let Some(attempt) = usage_attempt.as_ref() {
                    if processed.is_err() { attempt.responses_invalid(); }
                    if has_output && processed.is_ok() { attempt.responses_output_observed(); }
                    if let Ok(Some(ResponseEvent::Completed { source_usage, .. })) = &processed {
                        attempt.responses_completed(source_usage, complete_stream);
                    }
                }
                if rate_limits {
                    if let Some(snapshot) = parse_rate_limit_event(&text) {
                        delivery.send(timeout_at(
                            response_deadline,
                            tx_event.send(Ok(ResponseEvent::RateLimits(snapshot))),
                        ))
                        .await
                        .map_err(|_| reader_idle_error(context))?
                        .map_err(|_| reader_consumer_error(context))?;
                    }
                    continue;
                }
                if let Some(model) = response_model
                    && last_server_model.as_deref() != Some(model.as_str())
                {
                    delivery.send(timeout_at(
                        response_deadline,
                        tx_event.send(Ok(ResponseEvent::ServerModel(model.clone()))),
                    ))
                    .await
                    .map_err(|_| reader_idle_error(context))?
                    .map_err(|_| reader_consumer_error(context))?;
                    last_server_model = Some(model);
                }
                if let Some(verifications) = model_verifications {
                    delivery.send(timeout_at(
                        response_deadline,
                        tx_event.send(Ok(ResponseEvent::ModelVerifications(verifications))),
                    ))
                    .await
                    .map_err(|_| reader_idle_error(context))?
                    .map_err(|_| reader_consumer_error(context))?;
                }
                match processed {
                    Ok(Some(event)) => {
                        let is_completed = matches!(event, ResponseEvent::Completed { .. });
                        let next_deadline = Instant::now() + idle_timeout;
                        delivery.send(timeout_at(next_deadline, tx_event.send(Ok(event))))
                            .await
                            .map_err(|_| reader_idle_error(context))?
                            .map_err(|_| reader_consumer_error(context))?;
                        response_deadline = next_deadline;
                        if is_completed {
                            break;
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let mut error = error.into_api_error();
                        reader_api_failure(context, &error);
                        model_service_api::attach_model_input_source(&mut error, &input_sources);
                        return Err(error);
                    }
                }
            }
            Message::Binary(_) => {
                crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::Protocol, None);
                return Err(ApiError::Stream("unexpected binary websocket event".into()));
            }
            Message::Close(_) => {
                crate::ProviderPhase::failure("ws_reader", context, crate::phase_trace::PhaseFailure::Closed, None);
                return Err(ApiError::Stream(
                    "websocket closed by server before response.completed".into(),
                ));
            }
            Message::Frame(_) => {}
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }

    Ok(())
}

async fn send_websocket_request(
    ws_stream: &WsStream,
    request_body: Value,
    idle_timeout: Duration,
    telemetry: Option<&Arc<dyn WebsocketTelemetry>>,
    connection_reused: bool,
    context: Option<ProviderAttemptContext>,
    usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
) -> Result<(), ApiError> {
    let request_text = match serde_json::to_string(&request_body) {
        Ok(text) => text,
        Err(err) => {
            let error = ApiError::Stream(format!("failed to encode websocket request: {err}"));
            if let (Some(t), Some(context)) = (telemetry.as_ref(), context) {
                t.on_ws_request(context, Duration::ZERO, Some(&error), connection_reused);
            }
            return Err(error);
        }
    };
    let request_start = Instant::now();
    let result = tokio::time::timeout(
        idle_timeout,
        ws_stream.send_observed(Message::Text(request_text.into()), usage_attempt),
    )
    .await
    .map_err(|_| ApiError::Stream("idle timeout sending websocket request".into()))
    .and_then(|result| result.map_err(map_websocket_send_error));

    if let (Some(t), Some(context)) = (telemetry.as_ref(), context) {
        t.on_ws_request(
            context,
            request_start.elapsed(),
            result.as_ref().err(),
            connection_reused,
        );
    }

    result?;

    Ok(())
}

#[cfg(test)]
mod generation_tests {
    use super::*;
    use futures::{SinkExt, StreamExt};
    use serde_json::json;

    struct NoAuth;
    impl model_service_api::AuthProvider for NoAuth {
        fn add_auth_headers(&self, _: &mut HeaderMap) {}
    }

    #[tokio::test]
    async fn generation_websocket_uses_original_send_pump_and_completed_decode() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut extensions = tokio_tungstenite::tungstenite::extensions::ExtensionsConfig::default();
            extensions.permessage_deflate = Some(
                tokio_tungstenite::tungstenite::extensions::compression::deflate::DeflateConfig::default(),
            );
            let mut config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default();
            config.extensions = extensions;
            let mut socket = tokio_tungstenite::accept_async_with_config(socket, Some(config)).await.unwrap();
            socket.next().await.unwrap().unwrap();
            for event in [
                json!({"type":"response.created","response":{"id":"r"}}),
                json!({"type":"response.function_call_arguments.delta","item_id":"f","delta":"{}"}),
                json!({"type":"response.completed","response":{"id":"r","usage":{
                    "input_tokens":1,"output_tokens":3,"total_tokens":4,"output_tokens_details":{"reasoning_tokens":0}},
                    "output":[{"id":"f","type":"function_call","name":"lookup","call_id":"c","arguments":"{}"}]}}),
            ] {
                socket.send(Message::Text(event.to_string().into())).await.unwrap();
            }
        });
        let provider = model_service_api::Provider {
            name: "fixture".into(), base_url: format!("http://{address}/v1"), query_params: None,
            headers: HeaderMap::new(), retry: model_service_api::RetryConfig {
                max_attempts: Some(1), base_delay: Duration::from_millis(1), max_delay: None,
                retry_429: false, retry_5xx: false, retry_transport: false,
            }, stream_idle_timeout: Duration::from_secs(2),
        };
        let connection = ResponsesWebsocketClient::new(provider, Arc::new(NoAuth))
            .connect(HeaderMap::new(), HeaderMap::new(), None, None).await.unwrap();
        let observation = crate::usage_observation::create_observation();
        let invocation = observation.observer().unwrap().enter();
        let context = ProviderAttemptContext { logical_request_id: 1, send_ordinal: 1 };
        let attempt = invocation.begin_attempt(context, model_service_api::ModelUsageTransport::Websocket);
        let request = model_service_api::ResponsesWsRequest::ResponseProcessed(model_service_api::ResponseProcessedWsRequest {
            response_id: "previous".into(),
        });
        let mut stream = connection.stream_finalized_request(
            FinalizedResponsesWsRequest::finalize(request), false, context, Some(attempt.clone()),
        ).await.unwrap();
        while let Some(event) = stream.next().await {
            if let ResponseEvent::Completed { source_usage, .. } = event.unwrap() {
                attempt.source_completed(&source_usage);
            }
        }
        server.await.unwrap();
        drop(invocation);
        let usage = observation.finish();
        assert_eq!((usage.generation.completed_attempts, usage.generation.ttft_samples, usage.generation.output_samples), (1,1,1));
        assert_eq!(usage.generation.output_tokens, 3);
        assert!(usage.generation.output_total_micros > 0);
        assert_eq!(usage.ended_requests, Some(1));
    }
}

fn record_websocket_presend_failure(
    telemetry: Option<&Arc<dyn WebsocketTelemetry>>,
    context: ProviderAttemptContext,
    connection_reused: bool,
    error: &ApiError,
) {
    if let Some(telemetry) = telemetry {
        telemetry.on_ws_request(context, Duration::ZERO, Some(error), connection_reused);
    }
}

fn map_websocket_send_error(err: WsError) -> ApiError {
    match err {
        WsError::ConnectionClosed | WsError::AlreadyClosed => {
            ApiError::Stream("failed to send websocket request: websocket closed".to_string())
        }
        err => ApiError::Stream(format!("failed to send websocket request: {err}")),
    }
}

pub(crate) fn is_websocket_request_send_closed_error(err: &ApiError) -> bool {
    matches!(
        err,
        ApiError::Stream(message)
            if message == "failed to send websocket request: websocket closed"
    )
}

pub(crate) fn is_websocket_stream_disconnect_error(err: &ApiError) -> bool {
    matches!(
        err,
        ApiError::Stream(message)
            if message == "stream closed before response.completed"
                || message == "websocket closed by server before response.completed"
                || message == "idle timeout waiting for websocket"
                || message.contains("Connection reset without closing handshake")
                || message.contains("WebSocket protocol error")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    async fn exercise_wire_diagnostics() {
        struct HttpTelemetry(std::sync::atomic::AtomicU64);
        impl model_service_api::SseTelemetry for HttpTelemetry {
            fn on_sse_poll(&self, _: Option<&model_service_api::SseEventTelemetry>, _: Duration) {}
            fn provider_attempt_context(&self) -> Option<ProviderAttemptContext> {
                Some(ProviderAttemptContext { logical_request_id: 812, send_ordinal: self.0.load(std::sync::atomic::Ordering::Relaxed) })
            }
        }
        let telemetry = Arc::new(HttpTelemetry(std::sync::atomic::AtomicU64::new(2)));
        assert!(model_service_api::SseTelemetry::usage_attempt(telemetry.as_ref()).is_none());
        let response = transport_client::StreamResponse {
            status: StatusCode::OK, headers: HeaderMap::new(),
            bytes: Box::pin(futures::stream::iter([Ok(bytes::Bytes::from_static(
                b"data: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\",\"service_tier\":\"priority\"}}\n\n"
            ))])),
        };
        let mut stream = crate::responses_sse::spawn_response_stream(response, Duration::from_secs(2),
            Some(telemetry.clone()), None, vec![]);
        // A later attempt must not change the already-created pump's identity.
        telemetry.0.store(99, std::sync::atomic::Ordering::Relaxed);
        while let Some(event) = stream.next().await { event.unwrap(); }
        let response = transport_client::StreamResponse {
            status: StatusCode::OK, headers: HeaderMap::new(),
            bytes: Box::pin(futures::stream::iter([Ok(bytes::Bytes::from_static(
                b"data: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\",\"service_tier\":\"flex\"}}\n\n"
            ))])),
        };
        let mut stream = crate::responses_sse::spawn_response_stream(response, Duration::from_secs(2), None, None, vec![]);
        let mut completed = false;
        while let Some(event) = stream.next().await {
            if matches!(event.unwrap(), ResponseEvent::Completed { .. }) { completed = true; }
        }
        assert!(completed);

        struct NoAuth;
        impl model_service_api::AuthProvider for NoAuth {
            fn add_auth_headers(&self, headers: &mut HeaderMap) {
                headers.insert("version", "0.159.1".parse().unwrap());
                headers.insert("authorization", "fixture-private-value".parse().unwrap());
            }
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async_with_config(socket,
                |request: &tungstenite::handshake::server::Request, response| {
                    assert_eq!(request.uri().path(), "/v1/responses");
                    assert_eq!(request.headers()["version"], "0.159.1");
                    Ok(response)
                }, Some(websocket_config())).await.unwrap();
            for _ in 0..2 {
                let message = socket.next().await.unwrap().unwrap().into_text().unwrap();
                assert_eq!(serde_json::from_str::<Value>(&message).unwrap()["type"], "response.create");
                socket.send(Message::Text(json!({"type":"response.completed",
                    "response":{"id":"r","service_tier":"default"}}).to_string().into())).await.unwrap();
            }
            let message = socket.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&message).unwrap()["type"], "response.processed");
        });
        let provider = model_service_api::Provider {
            name: "fixture".into(), base_url: format!("http://{address}/v1"), query_params: None,
            headers: HeaderMap::new(), retry: model_service_api::RetryConfig {
                max_attempts: Some(0), base_delay: Duration::from_millis(1), max_delay: None,
                retry_429: false, retry_5xx: false, retry_transport: false,
            }, stream_idle_timeout: Duration::from_secs(2),
        };
        let connection = ResponsesWebsocketClient::new(provider, Arc::new(NoAuth))
            .connect(HeaderMap::new(), HeaderMap::new(), None, None).await.unwrap();
        for ordinal in 1..=2 {
            let request = model_service_api::ResponseCreateWsRequest {
                model: "wire-fixture".into(), instructions: String::new(), previous_response_id: None,
                input: vec![], input_sources: vec![], tools: vec![], tool_choice: "auto".into(),
                parallel_tool_calls: true, reasoning: None, store: false, stream: true,
                include: vec![], service_tier: Some("priority".into()), prompt_cache_key: None,
                text: None, generate: None, client_metadata: None,
            };
            let mut stream = connection.stream_finalized_request(FinalizedResponsesWsRequest::finalize(
                model_service_api::ResponsesWsRequest::ResponseCreate(request)),
                ordinal > 1, ProviderAttemptContext { logical_request_id: 813, send_ordinal: ordinal }, None).await.unwrap();
            while let Some(event) = stream.next().await { event.unwrap(); }
        }
        connection.send_response_processed("fixture-private-value".into()).await.unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test reproduces the production response reader, which intentionally holds the stream guard across the in-flight response"
    )]
    async fn phase_trace_records_pending_websocket_locks_and_dropped_waiters() {
        use std::io::Write;
        use tracing_subscriber::prelude::*;
        #[derive(Clone)]
        struct Writer(Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("diagnostics")).unwrap();
        std::fs::write(home.path().join("diagnostics/provider-phase-trace.flag"), b"1").unwrap();
        crate::initialize_provider_phase_trace(home.path());
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                crate::initialize_provider_phase_trace(std::path::Path::new("/nonexistent-r305-diagnostic-home"));
            }
        }
        let _reset = Reset;
        let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = Writer(bytes.clone());
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::fmt::layer()
                .with_writer(std::io::sink)
                .with_filter(tracing_subscriber::filter::LevelFilter::TRACE))
            .with(tracing_subscriber::fmt::layer()
                .with_ansi(false).without_time()
                .with_writer(move || writer.clone())
                // Opt-in phase diagnostics are INFO; failures stay WARN. Scope
                // INFO to the phase target so unrelated INFO chatter (e.g. the
                // websocket connect line carrying upgrade headers) never reaches
                // the phase-trace assertions below.
                .with_filter(
                    tracing_subscriber::filter::Targets::new()
                        .with_default(tracing::Level::WARN)
                        .with_target("codex_otel.trace_safe.phase", tracing::Level::INFO),
                ));
        let _subscriber = tracing::subscriber::set_default(subscriber);
        exercise_wire_diagnostics().await;
        let connection = ResponsesWebsocketConnection {
            wire_route: None,
            stream: Arc::new(Mutex::new(None)),
            idle_timeout: Duration::from_millis(5),
            server_reasoning_included: None,
            models_etag: None,
            server_model: None,
            telemetry: None,
        };
        // The production response reader owns this guard across its response.
        let reader_guard = connection.stream.lock().await;
        {
            let waiting = connection.is_closed();
            tokio::pin!(waiting);
            assert!(tokio::time::timeout(Duration::from_millis(20), &mut waiting).await.is_err());
        }
        let context = ProviderAttemptContext { logical_request_id: 91, send_ordinal: 2 };
        {
            let request = model_service_api::ResponsesWsRequest::ResponseProcessed(
                model_service_api::ResponseProcessedWsRequest { response_id: "fixture-private-value".into() }
            );
            let waiting = connection.stream_finalized_request(
                FinalizedResponsesWsRequest::finalize(request), true, context, None,
            );
            tokio::pin!(waiting);
            assert!(tokio::time::timeout(Duration::from_millis(20), &mut waiting).await.is_err());
        }
        drop(reader_guard);
        assert!(connection.is_closed().await);
        crate::endpoint_session::tests::exercise_auth_phase_fixtures().await;
        let request_span = crate::ProviderPhase::request_span("phase-thread", "phase-turn");
        let task_span = request_span.in_scope(|| {
            let filtered_parent = tracing::info_span!("filtered_provider_parent");
            filtered_parent.in_scope(crate::ProviderPhase::task_span)
        });
        tokio::spawn(async move {
            crate::ProviderPhase::attempt_event("first_business_fixture", "end", context);
            crate::ProviderPhase::attempt_event("terminal_fixture", "completed", context);
            let secret = "fixture-private-value https://private.invalid/?token=credential";
            let fixtures = [
                Some(Err(WsError::Io(std::io::Error::other(secret)))),
                Some(Err(WsError::Protocol(tungstenite::error::ProtocolError::ResetWithoutClosingHandshake))),
                Some(Ok(Message::Close(None))),
                Some(Ok(Message::Binary(Vec::new().into()))),
                Some(Ok(Message::Text(json!({
                    "type":"error", "status":429,
                    "error":{"type":"rate_limit_error","message":secret}
                }).to_string().into()))),
                None,
            ];
            for fixture in fixtures {
                let (tx_command, _rx_command) = mpsc::channel(1);
                let (tx_message, rx_message) = mpsc::channel(1);
                if let Some(message) = fixture { tx_message.try_send(message).unwrap(); }
                let mut stream = WsStream {
                    tx_command, rx_message,
                    pump_task: tokio::spawn(std::future::pending::<()>()),
                };
                let (tx_event, _rx_event) = mpsc::channel(8);
                assert!(read_websocket_response_stream(
                    &mut stream, tx_event, Duration::from_millis(5),
                    None, Vec::new(), None, context,
                    crate::phase_trace::ResponseDeliveryTrace::new("ws_reader", Some(context)),
                ).await.is_err());
                drop(tx_message);
            }
            for error in [
                TransportError::Timeout,
                TransportError::Build(secret.into()),
                TransportError::Network(secret.into()),
                TransportError::RetryLimit,
                TransportError::Http {
                    status: StatusCode::UNAUTHORIZED, url: Some(secret.into()),
                    headers: Some(HeaderMap::new()), body: Some(secret.into()),
                },
            ] {
                let (class, status) = crate::phase_trace::PhaseFailure::http(&error);
                crate::ProviderPhase::failure("http_attempt", context, class, status);
            }
            crate::ProviderPhase::failure("status_outside_allowlist", context,
                crate::phase_trace::PhaseFailure::Api, Some(StatusCode::from_u16(999).unwrap()));
        }.instrument(task_span)).await.unwrap();
        let output = String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        let http_tier = output.lines().find(|line| line.contains("provider_completed_tier") && line.contains("logical_request_id=812")).unwrap();
        assert!(http_tier.contains("send_ordinal=2"));
        assert!(http_tier.contains("returned_tier=\"priority\""));
        assert!(output.lines().any(|line| line.contains("provider_completed_tier")
            && line.contains("returned_tier=\"flex\"") && line.contains("context_missing=true")
            && !line.contains("logical_request_id=")));
        let ws_facts: Vec<_> = output.lines().filter(|line| line.contains("provider_wire_facts") && line.contains("logical_request_id=813")).collect();
        assert_eq!(ws_facts.len(), 2);
        for (index, line) in ws_facts.iter().enumerate() {
            for expected in ["host=\"local\"", "path=\"/v1/responses\"", "version=\"0.159.1\"", "model=\"wire-fixture\""] {
                assert!(line.contains(expected), "{line}");
            }
            assert!(line.contains(&format!("send_ordinal={}", index + 1)));
        }
        for phase in ["ws_existing_lock", "ws_request_lock"] {
            assert!(output.lines().any(|line| line.contains(phase) && line.contains("boundary=\"start\"")));
            assert!(output.lines().any(|line| line.contains(phase) && line.contains("boundary=\"dropped\"")));
        }
        assert!(output.contains("boundary=\"acquired\""));
        for phase in ["first_business_fixture", "terminal_fixture"] {
            let line = output.lines().find(|line| line.contains(phase)).unwrap();
            for field in ["phase-thread", "phase-turn", "logical_request_id=91", "send_ordinal=2"] {
                assert!(line.contains(field), "{line}");
            }
        }
        for class in ["io", "closed", "protocol", "api", "idle",
                      "http_timeout", "http_status", "http_build", "http_network", "http_retry_limit"] {
            let line = output.lines().find(|line| line.contains(&format!("error_class=\"{class}\""))).unwrap();
            for field in ["phase-thread", "phase-turn", "logical_request_id=91", "send_ordinal=2"] {
                assert!(line.contains(field), "{line}");
            }
        }
        assert!(output.contains("http_status=429"));
        assert!(output.contains("http_status=401"));
        assert!(!output.contains("http_status=999"));
        for boundary in ["failed", "dropped"] {
            assert_eq!(output.lines().filter(|line|
                line.contains("phase=\"http_apply_auth\"") &&
                line.contains(&format!("boundary=\"{boundary}\""))
            ).count(), 2);
        }
        // `token` is intentionally absent: `response_delivery_summary` legitimately
        // carries token *counts* (`input_tokens`/`output_tokens`), which are not
        // secrets. Real credentials are still caught by `credential` and
        // `fixture-private-value`.
        for forbidden in ["fixture-private-value", "response_id", "headers", "prompt", "http://", "https://", "credential"] {
            assert!(!output.contains(forbidden), "leaked {forbidden:?} in {output}");
        }
        crate::initialize_provider_phase_trace(std::path::Path::new("/nonexistent-r305-diagnostic-home"));
        let before = bytes.lock().unwrap().len();
        crate::ProviderPhase::failure("off_fixture", context, crate::phase_trace::PhaseFailure::Api, Some(StatusCode::BAD_GATEWAY));
        assert!(crate::phase_trace::wire_route("https://private.invalid/secret", &HeaderMap::new()).is_none());
        crate::phase_trace::wire_facts(None, Some(&json!({"model":"fixture-private-value"})), context, "http");
        crate::phase_trace::completed_tier("priority", Some(context));
        assert_eq!(bytes.lock().unwrap().len(), before);
    }

    #[test]
    fn websocket_config_enables_permessage_deflate() {
        let config = websocket_config();
        assert!(config.extensions.permessage_deflate.is_some());
    }

    #[test]
    fn parse_wrapped_websocket_error_event_maps_to_transport_http() {
        let payload = json!({
            "type": "error",
            "status": 429,
            "error": {
                "type": "usage_limit_reached",
                "message": "The usage limit has been reached",
                "plan_type": "pro",
                "resets_at": 1738888888
            },
            "headers": {
                "x-codex-primary-used-percent": "100.0",
                "x-codex-primary-window-minutes": 15
            }
        })
        .to_string();

        let wrapped_error = parse_wrapped_websocket_error_event(&payload)
            .expect("expected websocket error payload to be parsed");
        let api_error = map_wrapped_websocket_error_event(wrapped_error, payload)
            .expect("expected websocket error payload to map to ApiError");

        let ApiError::Transport(TransportError::Http {
            status,
            headers,
            body,
            ..
        }) = api_error
        else {
            panic!("expected ApiError::Transport(Http)");
        };

        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        let headers = headers.expect("expected headers");
        assert_eq!(
            headers
                .get("x-codex-primary-used-percent")
                .and_then(|value| value.to_str().ok()),
            Some("100.0")
        );
        assert_eq!(
            headers
                .get("x-codex-primary-window-minutes")
                .and_then(|value| value.to_str().ok()),
            Some("15")
        );
        let body = body.expect("expected body");
        assert!(body.contains("usage_limit_reached"));
        assert!(body.contains("The usage limit has been reached"));
    }

    #[test]
    fn parse_wrapped_websocket_error_event_ignores_non_error_payloads() {
        let payload = json!({
            "type": "response.created",
            "response": {
                "id": "resp-1"
            }
        })
        .to_string();

        let wrapped_error = parse_wrapped_websocket_error_event(&payload);
        assert!(wrapped_error.is_none());
    }

    #[test]
    fn parse_wrapped_websocket_error_event_with_status_maps_invalid_request() {
        let payload = json!({
            "type": "error",
            "status": 400,
            "error": {
                "type": "invalid_request_error",
                "message": "Model does not support image inputs"
            }
        })
        .to_string();

        let wrapped_error = parse_wrapped_websocket_error_event(&payload)
            .expect("expected websocket error payload to be parsed");
        let api_error = map_wrapped_websocket_error_event(wrapped_error, payload)
            .expect("expected websocket error payload to map to ApiError");
        let ApiError::Transport(TransportError::Http { status, body, .. }) = api_error else {
            panic!("expected ApiError::Transport(Http)");
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let body = body.expect("expected body");
        assert!(body.contains("invalid_request_error"));
        assert!(body.contains("Model does not support image inputs"));
    }

    #[test]
    fn parse_wrapped_websocket_error_event_with_connection_limit_maps_retryable() {
        let payload = json!({
            "type": "error",
            "status": 400,
            "error": {
                "type": "invalid_request_error",
                "code": "websocket_connection_limit_reached",
                "message": "Responses websocket connection limit reached (60 minutes). Create a new websocket connection to continue."
            }
        })
        .to_string();

        let wrapped_error = parse_wrapped_websocket_error_event(&payload)
            .expect("expected websocket error payload to be parsed");
        let api_error = map_wrapped_websocket_error_event(wrapped_error, payload)
            .expect("expected websocket error payload to map to ApiError");
        let ApiError::Retryable { message, delay } = api_error else {
            panic!("expected ApiError::Retryable");
        };
        assert_eq!(message, WEBSOCKET_CONNECTION_LIMIT_REACHED_MESSAGE);
        assert_eq!(delay, None);
    }

    #[test]
    fn parse_wrapped_websocket_error_event_without_status_is_not_mapped() {
        let payload = json!({
            "type": "error",
            "error": {
                "type": "usage_limit_reached",
                "message": "The usage limit has been reached"
            },
            "headers": {
                "x-codex-primary-used-percent": "100.0",
                "x-codex-primary-window-minutes": 15
            }
        })
        .to_string();

        let wrapped_error = parse_wrapped_websocket_error_event(&payload)
            .expect("expected websocket error payload to be parsed");
        let api_error = map_wrapped_websocket_error_event(wrapped_error, payload);
        assert!(api_error.is_none());
    }

    #[tokio::test]
    async fn websocket_handshake_logs_never_contain_ak_or_set_cookie() {
        use std::io::Write;
        use tracing_subscriber::prelude::*;
        #[derive(Clone)]
        struct Writer(Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        struct LocalNoAuth;
        impl model_service_api::AuthProvider for LocalNoAuth {
            fn add_auth_headers(&self, _: &mut HeaderMap) {}
        }
        let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = Writer(bytes.clone());
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .without_time()
                .with_writer(move || writer.clone())
                .with_filter(tracing_subscriber::filter::LevelFilter::TRACE),
        );
        let _subscriber = tracing::subscriber::set_default(subscriber);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async_with_config(
                socket,
                |_request: &tungstenite::handshake::server::Request,
                 mut response: tungstenite::handshake::server::Response| {
                    response.headers_mut().insert(
                        "set-cookie",
                        HeaderValue::from_static("__cf_bm=session-cookie-sentinel; Path=/"),
                    );
                    response.headers_mut().insert(
                        "cf-ray",
                        HeaderValue::from_static("ray-fixture"),
                    );
                    Ok(response)
                },
                Some(websocket_config()),
            )
            .await
            .unwrap();
            let _ = socket.close(None).await;
        });
        let provider = model_service_api::Provider {
            name: "fixture".into(),
            base_url: format!("http://{address}/v1"),
            query_params: Some(std::collections::HashMap::from([(
                "ak".to_string(),
                "ak-secret-sentinel".to_string(),
            )])),
            headers: HeaderMap::new(),
            retry: model_service_api::RetryConfig {
                max_attempts: Some(0), base_delay: Duration::from_millis(1), max_delay: None,
                retry_429: false, retry_5xx: false, retry_transport: false,
            },
            stream_idle_timeout: Duration::from_secs(2),
        };
        let connection = ResponsesWebsocketClient::new(provider, Arc::new(LocalNoAuth))
            .connect(HeaderMap::new(), HeaderMap::new(), None, None)
            .await
            .unwrap();
        drop(connection);
        server.await.unwrap();

        let output = String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        assert!(output.contains("connecting to websocket: ws://127.0.0.1"), "{output}");
        assert!(output.contains("successfully connected to websocket: ws://127.0.0.1"), "{output}");
        for forbidden in ["ak-secret-sentinel", "session-cookie-sentinel", "set-cookie"] {
            assert!(!output.contains(forbidden), "leaked {forbidden:?} in {output}");
        }
    }

    #[test]
    fn websocket_log_url_drops_credentials_and_query() {
        let url = Url::parse(
            "wss://user:password@example.test:8443/v1/responses?ak=secret-ak&x=1",
        )
        .unwrap();
        let logged = redacted_url_for_log(&url);
        assert_eq!(logged, "wss://example.test:8443/v1/responses");
        assert!(!logged.contains("secret-ak"));
        assert!(!logged.contains("password"));
    }

    #[test]
    fn websocket_event_payload_logging_is_bounded_and_redacted() {
        let payload = format!(
            "{{\"type\":\"response.output_text.delta\",\"delta\":\"sk-proj-{} {}",
            "aB3_".repeat(10),
            "x".repeat(2000)
        );
        let logged = crate::phase_trace::redacted_event_payload(&payload);
        assert!(!logged.contains("sk-proj-"));
        assert!(logged.contains("[REDACTED_SECRET]"));
        assert!(logged.chars().count() <= crate::phase_trace::LOGGED_EVENT_PAYLOAD_MAX_CHARS);
    }

    #[test]
    fn websocket_send_closed_error_is_retry_marker() {
        let err = map_websocket_send_error(WsError::ConnectionClosed);
        assert!(is_websocket_request_send_closed_error(&err));

        let err = map_websocket_send_error(WsError::AlreadyClosed);
        assert!(is_websocket_request_send_closed_error(&err));
    }

    #[test]
    fn websocket_mid_stream_close_is_not_request_send_retry_marker() {
        let err =
            ApiError::Stream("websocket closed by server before response.completed".to_string());

        assert!(!is_websocket_request_send_closed_error(&err));
    }
}
