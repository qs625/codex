//! RMCP Streamable HTTP adapter built on top of the shared `HttpClient`
//! capability.
//!
//! This module runs in the orchestrator process. It turns high-level RMCP
//! operations like `post_message` and `get_stream` into calls on
//! `Arc<dyn HttpClient>`, which may be:
//! - a local HTTP client that issues requests from the orchestrator, or
//! - a remote HTTP client that forwards requests to the remote runtime

use std::io;
use std::sync::Arc;

use bytes::Bytes;
use exec_server_protocol::HttpHeader;
use exec_server_protocol::HttpRequestParams;
use exec_server_api::ExecRuntimeError;
use exec_server_api::HttpClient;
use exec_server_api::HttpResponseBodyStream;
use futures::StreamExt;
use futures::stream;
use futures::stream::BoxStream;
use mcp_service_api::SharedMcpAuthHeaderProvider;
use reqwest::StatusCode;
use reqwest::header::ACCEPT;
use reqwest::header::AUTHORIZATION;
use reqwest::header::CONTENT_TYPE;
use reqwest::header::HeaderMap;
use reqwest::header::HeaderName;
use rmcp::model::ClientJsonRpcMessage;
use rmcp::model::ServerJsonRpcMessage;
use rmcp::transport::streamable_http_client::AuthRequiredError;
use rmcp::transport::streamable_http_client::StreamableHttpClient;
use rmcp::transport::streamable_http_client::StreamableHttpError;
use rmcp::transport::streamable_http_client::StreamableHttpPostResponse;
use sse_stream::Sse;
use sse_stream::SseStream;
use tracing::warn;

const EVENT_STREAM_MIME_TYPE: &str = "text/event-stream";
const JSON_MIME_TYPE: &str = "application/json";
const HEADER_SESSION_ID: &str = "Mcp-Session-Id";
const NON_JSON_RESPONSE_BODY_PREVIEW_BYTES: usize = 8_192;
/// Hard cap for a buffered JSON-RPC response body.
///
/// MCP tool results can legitimately be a few MB, but an unbounded read lets a
/// broken or hostile server exhaust orchestrator memory. Oversized bodies fail
/// with a typed client error instead of growing the buffer without limit.
const MAX_RESPONSE_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct StreamableHttpClientAdapter {
    http_client: Arc<dyn HttpClient>,
    default_headers: HeaderMap,
    auth_provider: Option<SharedMcpAuthHeaderProvider>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum StreamableHttpClientAdapterError {
    #[error("streamable HTTP session expired with 404 Not Found")]
    SessionExpired404,
    #[error("streamable HTTP response body exceeded {limit_bytes} bytes")]
    ResponseBodyTooLarge { limit_bytes: usize },
    #[error(transparent)]
    HttpRequest(#[from] ExecRuntimeError),
    #[error("invalid HTTP header: {0}")]
    Header(String),
}

impl StreamableHttpClientAdapter {
    pub(crate) fn new(
        http_client: Arc<dyn HttpClient>,
        default_headers: HeaderMap,
        auth_provider: Option<SharedMcpAuthHeaderProvider>,
    ) -> Self {
        Self {
            http_client,
            default_headers,
            auth_provider,
        }
    }
}

impl StreamableHttpClient for StreamableHttpClientAdapter {
    type Error = StreamableHttpClientAdapterError;

    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_token: Option<String>,
    ) -> std::result::Result<StreamableHttpPostResponse, StreamableHttpError<Self::Error>> {
        let mut headers = self.default_headers.clone();
        self.add_auth_headers(&mut headers);
        insert_header(
            &mut headers,
            ACCEPT,
            [EVENT_STREAM_MIME_TYPE, JSON_MIME_TYPE].join(", "),
            StreamableHttpClientAdapterError::Header,
        )?;
        insert_header(
            &mut headers,
            CONTENT_TYPE,
            JSON_MIME_TYPE.to_string(),
            StreamableHttpClientAdapterError::Header,
        )?;
        if let Some(auth_token) = auth_token {
            insert_header(
                &mut headers,
                AUTHORIZATION,
                format!("Bearer {auth_token}"),
                StreamableHttpClientAdapterError::Header,
            )?;
        }
        if let Some(session_id_value) = session_id.as_ref() {
            insert_header(
                &mut headers,
                HeaderName::from_static("mcp-session-id"),
                session_id_value.to_string(),
                StreamableHttpClientAdapterError::Header,
            )?;
        }

        let body = serde_json::to_vec(&message).map_err(StreamableHttpError::Deserialize)?;
        let (response, mut body_stream) = self
            .http_client
            .http_request_stream(HttpRequestParams {
                method: "POST".to_string(),
                url: uri.to_string(),
                headers: protocol_headers(&headers),
                body: Some(body.into()),
                timeout_ms: None,
                request_id: "buffered-request".to_string(),
                stream_response: true,
            })
            .await
            .map_err(StreamableHttpClientAdapterError::from)
            .map_err(StreamableHttpError::Client)?;

        if response.status == StatusCode::NOT_FOUND.as_u16() && session_id.is_some() {
            return Err(StreamableHttpError::Client(
                StreamableHttpClientAdapterError::SessionExpired404,
            ));
        }
        // A 401 is usually "the credential this request carried was rejected",
        // whether or not the server bothers to send `www-authenticate`. Servers
        // in the wild (including the ChatGPT MCP endpoints) answer with a
        // `text/plain` JSON body such as `{"code":"token_expired",...}` and no
        // challenge header; letting that fall through to content-type dispatch
        // turned a routine expired token into `UnexpectedContentType`, which the
        // rmcp worker treats as fatal.
        //
        // But a stale `Mcp-Session-Id` (e.g. after the server restarted and lost
        // its session store) is also reported as 401, with a body like
        // `Unauthorized: Session not found`. Treating that as an auth failure
        // caches "not logged in" forever. The body disambiguates: an explicit
        // challenge header still wins (credential failure), otherwise a session
        // body means the session expired and the client should re-initialize.
        if response.status == StatusCode::UNAUTHORIZED.as_u16() {
            let header = response_header(&response.headers, reqwest::header::WWW_AUTHENTICATE)
                .unwrap_or_default();
            if header.is_empty()
                && session_id.is_some()
                && is_session_expired_401_body(&read_body_preview(&mut body_stream).await?)
            {
                return Err(StreamableHttpError::Client(
                    StreamableHttpClientAdapterError::SessionExpired404,
                ));
            }
            return Err(StreamableHttpError::AuthRequired(AuthRequiredError {
                www_authenticate_header: header,
            }));
        }
        if matches!(
            StatusCode::from_u16(response.status).ok(),
            Some(StatusCode::ACCEPTED | StatusCode::NO_CONTENT)
        ) {
            return Ok(StreamableHttpPostResponse::Accepted);
        }

        let content_type = response_header(&response.headers, CONTENT_TYPE);
        let session_id = response_header(&response.headers, HEADER_SESSION_ID);
        match content_type.as_deref() {
            Some(content_type) if content_type.starts_with(EVENT_STREAM_MIME_TYPE) => {
                let event_stream = sse_stream_from_body(body_stream);
                Ok(StreamableHttpPostResponse::Sse(event_stream, session_id))
            }
            Some(content_type) if content_type.starts_with(JSON_MIME_TYPE) => {
                let body = collect_body(&mut body_stream).await?;
                let message: ServerJsonRpcMessage =
                    serde_json::from_slice(&body).map_err(StreamableHttpError::Deserialize)?;
                Ok(StreamableHttpPostResponse::Json(message, session_id))
            }
            _ => {
                // Error classification only needs a bounded preview; do not
                // drain an unbounded body just to format the error message.
                let body = read_body_preview(&mut body_stream).await?;
                let content_type = content_type.unwrap_or_else(|| "missing-content-type".into());
                Err(StreamableHttpError::UnexpectedContentType(Some(format!(
                    "{content_type}; body: {}",
                    body_preview(body)
                ))))
            }
        }
    }

    async fn delete_session(
        &self,
        uri: Arc<str>,
        session: Arc<str>,
        auth_token: Option<String>,
    ) -> std::result::Result<(), StreamableHttpError<Self::Error>> {
        let mut headers = self.default_headers.clone();
        self.add_auth_headers(&mut headers);
        if let Some(auth_token) = auth_token {
            insert_header(
                &mut headers,
                AUTHORIZATION,
                format!("Bearer {auth_token}"),
                StreamableHttpClientAdapterError::Header,
            )?;
        }
        insert_header(
            &mut headers,
            HeaderName::from_static("mcp-session-id"),
            session.to_string(),
            StreamableHttpClientAdapterError::Header,
        )?;

        let response = self
            .http_client
            .http_request(HttpRequestParams {
                method: "DELETE".to_string(),
                url: uri.to_string(),
                headers: protocol_headers(&headers),
                body: None,
                timeout_ms: None,
                request_id: "buffered-request".to_string(),
                stream_response: false,
            })
            .await
            .map_err(StreamableHttpClientAdapterError::from)
            .map_err(StreamableHttpError::Client)?;

        if response.status == StatusCode::METHOD_NOT_ALLOWED.as_u16() {
            return Ok(());
        }
        if !status_is_success(response.status) {
            return Err(StreamableHttpError::UnexpectedServerResponse(
                format!("DELETE returned HTTP {}", response.status).into(),
            ));
        }
        Ok(())
    }

    async fn get_stream(
        &self,
        uri: Arc<str>,
        session_id: Arc<str>,
        last_event_id: Option<String>,
        auth_token: Option<String>,
    ) -> std::result::Result<
        BoxStream<'static, std::result::Result<Sse, sse_stream::Error>>,
        StreamableHttpError<Self::Error>,
    > {
        let mut headers = self.default_headers.clone();
        self.add_auth_headers(&mut headers);
        insert_header(
            &mut headers,
            ACCEPT,
            [EVENT_STREAM_MIME_TYPE, JSON_MIME_TYPE].join(", "),
            StreamableHttpClientAdapterError::Header,
        )?;
        insert_header(
            &mut headers,
            HeaderName::from_static("mcp-session-id"),
            session_id.to_string(),
            StreamableHttpClientAdapterError::Header,
        )?;
        if let Some(last_event_id) = last_event_id {
            insert_header(
                &mut headers,
                HeaderName::from_static("last-event-id"),
                last_event_id,
                StreamableHttpClientAdapterError::Header,
            )?;
        }
        if let Some(auth_token) = auth_token {
            insert_header(
                &mut headers,
                AUTHORIZATION,
                format!("Bearer {auth_token}"),
                StreamableHttpClientAdapterError::Header,
            )?;
        }

        let (response, body_stream) = self
            .http_client
            .http_request_stream(HttpRequestParams {
                method: "GET".to_string(),
                url: uri.to_string(),
                headers: protocol_headers(&headers),
                body: None,
                timeout_ms: None,
                request_id: "buffered-request".to_string(),
                stream_response: true,
            })
            .await
            .map_err(StreamableHttpClientAdapterError::from)
            .map_err(StreamableHttpError::Client)?;

        if response.status == StatusCode::METHOD_NOT_ALLOWED.as_u16() {
            return Err(StreamableHttpError::ServerDoesNotSupportSse);
        }
        // Some servers answer the optional GET SSE stream with 400 Bad Request
        // instead of the spec's 405 when they simply do not implement it. Every
        // request that matters (initialize, tools/list, tools/call) goes over
        // POST and still succeeds, so a 400 here means "no common stream", not a
        // broken request. Downgrade it to the same unsupported-SSE signal so the
        // transport logs it at debug instead of spamming ERROR.
        if response.status == StatusCode::BAD_REQUEST.as_u16() {
            return Err(StreamableHttpError::ServerDoesNotSupportSse);
        }
        if response.status == StatusCode::NOT_FOUND.as_u16() {
            return Err(StreamableHttpError::Client(
                StreamableHttpClientAdapterError::SessionExpired404,
            ));
        }
        if !status_is_success(response.status) {
            return Err(StreamableHttpError::UnexpectedServerResponse(
                format!("GET returned HTTP {}", response.status).into(),
            ));
        }

        match response_header(&response.headers, CONTENT_TYPE).as_deref() {
            Some(content_type) if is_streamable_http_content_type(content_type) => {}
            Some(content_type) => {
                return Err(StreamableHttpError::UnexpectedContentType(Some(
                    content_type.to_string(),
                )));
            }
            None => {
                return Err(StreamableHttpError::UnexpectedContentType(None));
            }
        }

        Ok(sse_stream_from_body(body_stream))
    }
}

impl StreamableHttpClientAdapter {
    fn add_auth_headers(&self, headers: &mut HeaderMap) {
        if let Some(auth_provider) = &self.auth_provider {
            headers.extend(auth_provider.to_auth_headers());
        }
    }
}

fn body_preview(body: impl Into<String>) -> String {
    let mut body_preview = body.into();
    let body_len = body_preview.len();
    if body_len > NON_JSON_RESPONSE_BODY_PREVIEW_BYTES {
        let mut boundary = NON_JSON_RESPONSE_BODY_PREVIEW_BYTES;
        while !body_preview.is_char_boundary(boundary) {
            boundary = boundary.saturating_sub(1);
        }
        body_preview.truncate(boundary);
        body_preview.push_str(&format!(
            "... (truncated {} bytes)",
            body_len.saturating_sub(boundary)
        ));
    }
    body_preview
}

fn insert_header<Error>(
    headers: &mut HeaderMap,
    name: HeaderName,
    value: String,
    map_error: impl FnOnce(String) -> Error,
) -> std::result::Result<(), StreamableHttpError<Error>>
where
    Error: std::error::Error + Send + Sync + 'static,
{
    let value = reqwest::header::HeaderValue::from_str(&value)
        .map_err(|error| StreamableHttpError::Client(map_error(error.to_string())))?;
    headers.insert(name, value);
    Ok(())
}

fn is_streamable_http_content_type(content_type: &str) -> bool {
    content_type
        .as_bytes()
        .starts_with(EVENT_STREAM_MIME_TYPE.as_bytes())
        || content_type
            .as_bytes()
            .starts_with(JSON_MIME_TYPE.as_bytes())
}

fn protocol_headers(headers: &HeaderMap) -> Vec<HttpHeader> {
    headers
        .iter()
        .filter_map(|(name, value)| {
            let Some(value) = value.to_str().ok() else {
                warn!(
                    "Dropping non-UTF-8 HTTP header '{}' from protocol header list",
                    name.as_str()
                );
                return None;
            };
            Some(HttpHeader {
                name: name.as_str().to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

fn response_header(headers: &[HttpHeader], name: impl AsRef<str>) -> Option<String> {
    let name = name.as_ref();
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.clone())
}

fn status_is_success(status: u16) -> bool {
    StatusCode::from_u16(status).is_ok_and(|status| status.is_success())
}

/// Read at most [`NON_JSON_RESPONSE_BODY_PREVIEW_BYTES`] of a response body so
/// error classification never drains an unbounded stream.
async fn read_body_preview(
    body_stream: &mut HttpResponseBodyStream,
) -> std::result::Result<String, StreamableHttpError<StreamableHttpClientAdapterError>> {
    let mut body = Vec::new();
    while body.len() < NON_JSON_RESPONSE_BODY_PREVIEW_BYTES {
        let Some(chunk) = body_stream
            .recv()
            .await
            .map_err(StreamableHttpClientAdapterError::from)
            .map_err(StreamableHttpError::Client)?
        else {
            break;
        };
        let remaining = NON_JSON_RESPONSE_BODY_PREVIEW_BYTES.saturating_sub(body.len());
        body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
    }
    Ok(String::from_utf8_lossy(&body).to_string())
}

/// Whether a 401 body says the *session* is gone rather than the credential.
///
/// Matches only the two observed server forms, case-insensitively. Kept
/// narrow on purpose: a real token failure (`{"code":"token_expired"}`) must
/// stay `AuthRequired`.
fn is_session_expired_401_body(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    body.contains("session not found") || body.contains("session id required")
}

async fn collect_body(
    body_stream: &mut HttpResponseBodyStream,
) -> std::result::Result<Vec<u8>, StreamableHttpError<StreamableHttpClientAdapterError>> {
    collect_body_with_limit(body_stream, MAX_RESPONSE_BODY_BYTES).await
}

async fn collect_body_with_limit(
    body_stream: &mut HttpResponseBodyStream,
    limit_bytes: usize,
) -> std::result::Result<Vec<u8>, StreamableHttpError<StreamableHttpClientAdapterError>> {
    let mut body = Vec::new();
    while let Some(chunk) = body_stream
        .recv()
        .await
        .map_err(StreamableHttpClientAdapterError::from)
        .map_err(StreamableHttpError::Client)?
    {
        if body.len().saturating_add(chunk.len()) > limit_bytes {
            return Err(StreamableHttpError::Client(
                StreamableHttpClientAdapterError::ResponseBodyTooLarge { limit_bytes },
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn sse_stream_from_body(
    body_stream: HttpResponseBodyStream,
) -> BoxStream<'static, std::result::Result<Sse, sse_stream::Error>> {
    SseStream::from_byte_stream(stream::unfold(body_stream, |mut body_stream| async move {
        match body_stream.recv().await {
            Ok(Some(bytes)) => Some((Ok(Bytes::from(bytes)), body_stream)),
            Ok(None) => None,
            Err(error) => Some((Err(io::Error::other(error)), body_stream)),
        }
    }))
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use exec_server_protocol::ByteChunk;
    use exec_server_protocol::HttpRequestResponse;
    use exec_server_api::ExecRuntimeResult;
    use exec_server_api::HttpResponseBody;
    use futures::future::BoxFuture;
    use std::sync::Mutex;

    /// A scripted `HttpClient` that answers every request with one status and
    /// records the methods it saw, so the adapter's status mapping can be
    /// exercised without a live server.
    struct StatusClient {
        status: u16,
        headers: Vec<exec_server_protocol::HttpHeader>,
        body: Vec<u8>,
        seen_methods: Mutex<Vec<String>>,
    }

    struct EmptyBody;

    #[test]
    fn protocol_headers_drops_non_utf8_values() {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-good"),
            reqwest::header::HeaderValue::from_static("value"),
        );
        headers.insert(
            HeaderName::from_static("x-bad"),
            reqwest::header::HeaderValue::from_bytes(b"\xff\xfe").expect("opaque header value"),
        );

        let protocol = protocol_headers(&headers);
        assert_eq!(protocol.len(), 1);
        assert_eq!(protocol[0].name, "x-good");
        assert_eq!(protocol[0].value, "value");
    }

    impl HttpResponseBody for EmptyBody {
        fn recv(&mut self) -> BoxFuture<'_, ExecRuntimeResult<Option<Vec<u8>>>> {
            Box::pin(async { Ok(None) })
        }
    }

    impl StatusClient {
        fn new(status: u16) -> Arc<Self> {
            Arc::new(Self {
                status,
                headers: Vec::new(),
                body: Vec::new(),
                seen_methods: Mutex::new(Vec::new()),
            })
        }

        fn new_with_headers(status: u16, headers: &[(&str, &str)]) -> Arc<Self> {
            Arc::new(Self {
                status,
                headers: headers
                    .iter()
                    .map(|(name, value)| exec_server_protocol::HttpHeader {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                    .collect(),
                body: Vec::new(),
                seen_methods: Mutex::new(Vec::new()),
            })
        }

        fn new_with_body(status: u16, body: &str) -> Arc<Self> {
            Arc::new(Self {
                status,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
                seen_methods: Mutex::new(Vec::new()),
            })
        }

        fn new_with_headers_and_body(
            status: u16,
            headers: &[(&str, &str)],
            body: &str,
        ) -> Arc<Self> {
            Arc::new(Self {
                status,
                headers: headers
                    .iter()
                    .map(|(name, value)| exec_server_protocol::HttpHeader {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                    .collect(),
                body: body.as_bytes().to_vec(),
                seen_methods: Mutex::new(Vec::new()),
            })
        }

        fn response(&self, params: &HttpRequestParams) -> HttpRequestResponse {
            self.seen_methods
                .lock()
                .expect("method log")
                .push(params.method.clone());
            HttpRequestResponse {
                status: self.status,
                headers: self.headers.clone(),
                body: ByteChunk::from(Vec::new()),
            }
        }

        fn body_stream(&self) -> HttpResponseBodyStream {
            Box::new(ScriptedBody {
                chunks: std::collections::VecDeque::from([self.body.clone()]),
            })
        }
    }

    /// Yields one scripted chunk, then EOF.
    struct ScriptedBody {
        chunks: std::collections::VecDeque<Vec<u8>>,
    }

    impl HttpResponseBody for ScriptedBody {
        fn recv(&mut self) -> BoxFuture<'_, ExecRuntimeResult<Option<Vec<u8>>>> {
            Box::pin(async move { Ok(self.chunks.pop_front()) })
        }
    }

    impl HttpClient for StatusClient {
        fn http_request(
            &self,
            params: HttpRequestParams,
        ) -> BoxFuture<'_, ExecRuntimeResult<HttpRequestResponse>> {
            let response = self.response(&params);
            Box::pin(async move { Ok(response) })
        }

        fn http_request_stream(
            &self,
            params: HttpRequestParams,
        ) -> BoxFuture<'_, ExecRuntimeResult<(HttpRequestResponse, HttpResponseBodyStream)>> {
            let response = self.response(&params);
            let body = self.body_stream();
            Box::pin(async move { Ok((response, body)) })
        }
    }

    fn adapter(client: Arc<StatusClient>) -> StreamableHttpClientAdapter {
        StreamableHttpClientAdapter::new(client, HeaderMap::new(), None)
    }

    async fn get_stream_error(status: u16) -> StreamableHttpError<StreamableHttpClientAdapterError> {
        let client = StatusClient::new(status);
        let result = adapter(client.clone())
            .get_stream(
                Arc::from("https://example.test/mcp"),
                Arc::from("session-1"),
                None,
                None,
            )
            .await;
        assert_eq!(
            client.seen_methods.lock().unwrap().as_slice(),
            ["GET"],
            "get_stream must issue exactly one GET"
        );
        match result {
            Ok(_) => panic!("non-success status must not yield a stream"),
            Err(err) => err,
        }
    }

    #[tokio::test]
    async fn get_stream_maps_unsupported_sse_statuses_to_debug_signal() {
        for status in [405, 400] {
            let err = get_stream_error(status).await;
            assert!(
                matches!(err, StreamableHttpError::ServerDoesNotSupportSse),
                "GET {status} must map to ServerDoesNotSupportSse, got {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn get_stream_maps_expired_session_and_other_failures() {
        assert!(matches!(
            get_stream_error(404).await,
            StreamableHttpError::Client(StreamableHttpClientAdapterError::SessionExpired404)
        ));
        assert!(matches!(
            get_stream_error(500).await,
            StreamableHttpError::UnexpectedServerResponse(_)
        ));
    }

    /// A POST 400 is a real request error and must not be downgraded to the
    /// unsupported-SSE signal; only the optional GET stream gets that treatment.
    #[tokio::test]
    async fn post_message_does_not_map_400_to_unsupported_sse() {
        let client = StatusClient::new(400);
        let err = adapter(client.clone())
            .post_message(
                Arc::from("https://example.test/mcp"),
                ClientJsonRpcMessage::Notification(
                    rmcp::model::JsonRpcNotification {
                        jsonrpc: rmcp::model::JsonRpcVersion2_0,
                        notification: rmcp::model::ClientNotification::InitializedNotification(
                            rmcp::model::InitializedNotification::default(),
                        ),
                    },
                ),
                None,
                None,
            )
            .await
            .expect_err("POST 400 must fail");
        assert!(
            !matches!(err, StreamableHttpError::ServerDoesNotSupportSse),
            "POST 400 must not be treated as unsupported SSE, got {err:?}"
        );
        assert_eq!(client.seen_methods.lock().unwrap().as_slice(), ["POST"]);
    }

    fn initialized_notification() -> ClientJsonRpcMessage {
        ClientJsonRpcMessage::Notification(rmcp::model::JsonRpcNotification {
            jsonrpc: rmcp::model::JsonRpcVersion2_0,
            notification: rmcp::model::ClientNotification::InitializedNotification(
                rmcp::model::InitializedNotification::default(),
            ),
        })
    }

    async fn post_message_error(
        client: Arc<StatusClient>,
    ) -> StreamableHttpError<StreamableHttpClientAdapterError> {
        post_message_error_with_session(client, None).await
    }

    async fn post_message_error_with_session(
        client: Arc<StatusClient>,
        session_id: Option<&str>,
    ) -> StreamableHttpError<StreamableHttpClientAdapterError> {
        adapter(client)
            .post_message(
                Arc::from("https://example.test/mcp"),
                initialized_notification(),
                session_id.map(Arc::from),
                None,
            )
            .await
            .expect_err("401 must fail")
    }

    fn auth_header(err: &StreamableHttpError<StreamableHttpClientAdapterError>) -> String {
        match err {
            StreamableHttpError::AuthRequired(AuthRequiredError {
                www_authenticate_header,
            }) => www_authenticate_header.clone(),
            other => panic!("expected AuthRequired, got {other:?}"),
        }
    }

    /// A 401 with a challenge header is the textbook auth failure.
    #[tokio::test]
    async fn post_message_maps_401_with_www_authenticate_to_auth_required() {
        let client =
            StatusClient::new_with_headers(401, &[("www-authenticate", "Bearer realm=\"mcp\"")]);
        let err = post_message_error(client).await;
        assert_eq!(auth_header(&err), "Bearer realm=\"mcp\"");
    }

    /// The ChatGPT MCP endpoints answer an expired token with a 401, a
    /// `text/plain` JSON body, and no challenge header. That must still be an
    /// auth error; otherwise it falls through to `UnexpectedContentType`, which
    /// kills the rmcp worker and rebuilds the whole child.
    #[tokio::test]
    async fn post_message_maps_401_without_www_authenticate_to_auth_required() {
        let client = StatusClient::new_with_headers(401, &[("content-type", "text/plain")]);
        let err = post_message_error(client).await;
        assert_eq!(
            auth_header(&err),
            "",
            "a missing challenge header must not block the auth mapping"
        );
    }

    /// A stale `Mcp-Session-Id` (server restarted, session store gone) is
    /// reported as 401 with `Unauthorized: Session not found`. That is a lost
    /// session, not a credential failure, so it must route to the existing
    /// re-initialize recovery instead of caching "auth required" forever.
    #[tokio::test]
    async fn post_message_maps_401_session_not_found_to_session_expired() {
        let client = StatusClient::new_with_body(401, "Unauthorized: Session not found");
        let err = post_message_error_with_session(client, Some("session-1")).await;
        assert!(
            matches!(
                err,
                StreamableHttpError::Client(StreamableHttpClientAdapterError::SessionExpired404)
            ),
            "stale session must map to SessionExpired404, got {err:?}"
        );
    }

    #[tokio::test]
    async fn post_message_maps_401_session_id_required_to_session_expired() {
        let client = StatusClient::new_with_body(401, "Session ID required");
        let err = post_message_error_with_session(client, Some("session-1")).await;
        assert!(
            matches!(
                err,
                StreamableHttpError::Client(StreamableHttpClientAdapterError::SessionExpired404)
            ),
            "missing session must map to SessionExpired404, got {err:?}"
        );
    }

    /// Without a session id there is no session to expire: the same body is a
    /// genuine credential failure.
    #[tokio::test]
    async fn post_message_keeps_401_session_body_without_session_id_as_auth() {
        let client = StatusClient::new_with_body(401, "Unauthorized: Session not found");
        let err = post_message_error_with_session(client, None).await;
        assert_eq!(auth_header(&err), "");
    }

    /// An explicit challenge header wins: it says the credential itself was
    /// rejected, so a session-shaped body must not downgrade it to a retryable
    /// expiry.
    #[tokio::test]
    async fn post_message_keeps_401_with_challenge_as_auth_even_with_session_body() {
        let client = StatusClient::new_with_headers_and_body(
            401,
            &[("www-authenticate", "Bearer realm=\"mcp\"")],
            "Unauthorized: Session not found",
        );
        let err = post_message_error_with_session(client, Some("session-1")).await;
        assert_eq!(auth_header(&err), "Bearer realm=\"mcp\"");
    }

    /// The preview is bounded: a session keyword beyond the read window is not
    /// seen, so an oversized body must not be misclassified as session expiry.
    #[tokio::test]
    async fn post_message_ignores_session_keyword_beyond_preview_window() {
        let mut body = "x".repeat(NON_JSON_RESPONSE_BODY_PREVIEW_BYTES + 64);
        body.push_str("Session not found");
        let client = StatusClient::new_with_body(401, &body);
        let err = post_message_error_with_session(client, Some("session-1")).await;
        assert_eq!(auth_header(&err), "");
    }

    /// A token-shaped body must stay an auth error even with a session id.
    #[tokio::test]
    async fn post_message_keeps_401_token_body_as_auth() {
        let client = StatusClient::new_with_body(401, "{\"code\":\"token_expired\"}");
        let err = post_message_error_with_session(client, Some("session-1")).await;
        assert_eq!(auth_header(&err), "");
    }

    /// Only 401 is an auth error: a 500 must stay a server failure so a real
    /// outage is never downgraded to "log in again".
    #[tokio::test]
    async fn post_message_does_not_map_500_to_auth_required() {
        let client = StatusClient::new(500);
        let err = post_message_error(client).await;
        assert!(
            !matches!(err, StreamableHttpError::AuthRequired(_)),
            "500 must not be treated as an auth error, got {err:?}"
        );
    }

    /// 403 is an authorization decision, not an expired credential, so it must
    /// keep its own error rather than prompting a re-login.
    #[tokio::test]
    async fn post_message_does_not_map_403_to_auth_required() {
        let client = StatusClient::new(403);
        let err = post_message_error(client).await;
        assert!(
            !matches!(err, StreamableHttpError::AuthRequired(_)),
            "403 must not be treated as an auth error, got {err:?}"
        );
    }

    #[tokio::test]
    async fn collect_body_rejects_oversized_response() {
        let mut chunks = std::collections::VecDeque::new();
        chunks.push_back(vec![b'x'; 64]);
        chunks.push_back(vec![b'y'; 64]);
        let mut body: HttpResponseBodyStream = Box::new(ScriptedBody { chunks });

        let err = collect_body_with_limit(&mut body, /*limit_bytes*/ 100)
            .await
            .expect_err("body larger than the limit must fail");

        assert!(
            matches!(
                err,
                StreamableHttpError::Client(
                    StreamableHttpClientAdapterError::ResponseBodyTooLarge { limit_bytes: 100 }
                )
            ),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn collect_body_accepts_body_at_limit() {
        let mut chunks = std::collections::VecDeque::new();
        chunks.push_back(vec![b'x'; 50]);
        chunks.push_back(vec![b'y'; 50]);
        let mut body: HttpResponseBodyStream = Box::new(ScriptedBody { chunks });

        let collected = collect_body_with_limit(&mut body, /*limit_bytes*/ 100)
            .await
            .expect("body exactly at the limit must be accepted");

        assert_eq!(collected.len(), 100);
    }

    /// A provider that reads a shared, mutable token on every call (read the
    /// current credential per request, never a build-time snapshot).
    struct SwappableProvider {
        token: Arc<Mutex<String>>,
    }

    impl mcp_service_api::McpAuthHeaderProvider for SwappableProvider {
        fn to_auth_headers(&self) -> HeaderMap {
            let mut headers = HeaderMap::new();
            let value = format!("Bearer {}", self.token.lock().expect("token"));
            headers.insert(AUTHORIZATION, value.parse().expect("header value"));
            headers
        }
    }

    /// Records the `Authorization` header of every POST and answers with a
    /// scripted status sequence (401 first, then 202 Accepted).
    struct RecordingAuthClient {
        seen_auth: Mutex<Vec<String>>,
        statuses: Mutex<Vec<u16>>,
    }

    impl RecordingAuthClient {
        fn new(statuses: Vec<u16>) -> Arc<Self> {
            Arc::new(Self {
                seen_auth: Mutex::new(Vec::new()),
                statuses: Mutex::new(statuses),
            })
        }

        fn response(&self, params: &HttpRequestParams) -> HttpRequestResponse {
            let auth = params
                .headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("authorization"))
                .map(|header| header.value.clone())
                .unwrap_or_default();
            self.seen_auth.lock().expect("auth log").push(auth);
            let status = {
                let mut statuses = self.statuses.lock().expect("statuses");
                if statuses.len() > 1 {
                    statuses.remove(0)
                } else {
                    statuses.first().copied().unwrap_or(202)
                }
            };
            HttpRequestResponse {
                status,
                headers: Vec::new(),
                body: ByteChunk::from(Vec::new()),
            }
        }
    }

    impl HttpClient for RecordingAuthClient {
        fn http_request(
            &self,
            params: HttpRequestParams,
        ) -> BoxFuture<'_, ExecRuntimeResult<HttpRequestResponse>> {
            let response = self.response(&params);
            Box::pin(async move { Ok(response) })
        }

        fn http_request_stream(
            &self,
            params: HttpRequestParams,
        ) -> BoxFuture<'_, ExecRuntimeResult<(HttpRequestResponse, HttpResponseBodyStream)>> {
            let response = self.response(&params);
            Box::pin(async move {
                let body: HttpResponseBodyStream = Box::new(EmptyBody);
                Ok((response, body))
            })
        }
    }

    /// Key integration test for a rotating auth header provider: the SAME
    /// adapter (same transport, same provider instance) must carry the new
    /// credential on the next request after the token is swapped — without
    /// rebuilding the child. A static build-time snapshot would keep sending
    /// the old token and fail this test.
    #[tokio::test]
    async fn same_adapter_reads_swapped_token_on_next_request() {
        let token = Arc::new(Mutex::new("token-A".to_string()));
        let provider: SharedMcpAuthHeaderProvider = Arc::new(SwappableProvider {
            token: Arc::clone(&token),
        });
        let client = RecordingAuthClient::new(vec![401, 202]);
        let adapter =
            StreamableHttpClientAdapter::new(client.clone(), HeaderMap::new(), Some(provider));

        // First request: stale token -> 401 (auth required).
        let first = adapter
            .post_message(
                Arc::from("https://example.test/mcp"),
                initialized_notification(),
                None,
                None,
            )
            .await;
        assert!(
            matches!(first, Err(StreamableHttpError::AuthRequired(_))),
            "first request with the stale token must be 401, got {first:?}"
        );

        // Credential refreshed out-of-band (login / implicit refresh).
        *token.lock().expect("token") = "token-B".to_string();

        // Second request on the SAME adapter: the live provider must send the
        // new token and succeed. No rebuild, no new child.
        adapter
            .post_message(
                Arc::from("https://example.test/mcp"),
                initialized_notification(),
                None,
                None,
            )
            .await
            .expect("second request with the refreshed token must succeed");

        let seen = client.seen_auth.lock().expect("auth log").clone();
        assert_eq!(
            seen,
            vec!["Bearer token-A".to_string(), "Bearer token-B".to_string()],
            "the same transport must send the old token then the refreshed token"
        );
    }
}
