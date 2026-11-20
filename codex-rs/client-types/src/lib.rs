use bytes::Bytes;
use http::HeaderMap;
use http::HeaderValue;
use http::Method;
use http::StatusCode;
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::time::Duration;

#[derive(Debug)]
pub enum TransportError {
    Http {
        status: StatusCode,
        url: Option<String>,
        headers: Option<HeaderMap>,
        body: Option<String>,
    },
    RetryLimit,
    Timeout,
    Network(String),
    Build(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http { status, body, .. } => write!(f, "http {status}: {body:?}"),
            Self::RetryLimit => f.write_str("retry limit reached"),
            Self::Timeout => f.write_str("timeout"),
            Self::Network(message) => write!(f, "network error: {message}"),
            Self::Build(message) => write!(f, "request build error: {message}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// API request telemetry callback used by higher-level clients.
pub trait RequestTelemetry: Send + Sync {
    /// Called immediately before each concrete transport send.  The transport
    /// retry ordinal is stable for the lifetime of this request.
    fn on_request_send_started(&self, _attempt: u64) {}

    /// Observes invocation after authentication; this does not prove a network
    /// write, request completion, or billing.
    fn on_request_transport_invoked(&self, _attempt: u64, _request: &Request) {}

    fn on_request(
        &self,
        attempt: u64,
        status: Option<StatusCode>,
        error: Option<&TransportError>,
        duration: Duration,
    );

    /// Records serialization at the concrete client serde boundary.  Existing
    /// transport users need not implement it.
    fn on_request_serialize(&self, _duration: Duration, _succeeded: bool) {}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RequestCompression {
    #[default]
    None,
    Zstd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestBody {
    Json(Value),
    Raw(Bytes),
}

impl RequestBody {
    pub fn json(&self) -> Option<&Value> {
        match self {
            Self::Json(value) => Some(value),
            Self::Raw(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedRequestBody {
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
}

impl PreparedRequestBody {
    pub fn body_bytes(&self) -> Bytes {
        self.body.clone().unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: HeaderMap,
    pub body: Option<RequestBody>,
    pub compression: RequestCompression,
    pub timeout: Option<Duration>,
}

impl Request {
    pub fn new(method: Method, url: String) -> Self {
        Self {
            method,
            url,
            headers: HeaderMap::new(),
            body: None,
            compression: RequestCompression::None,
            timeout: None,
        }
    }

    pub fn with_json<T: Serialize>(mut self, body: &T) -> Self {
        self.body = serde_json::to_value(body).ok().map(RequestBody::Json);
        self
    }

    pub fn with_raw_body(mut self, body: impl Into<Bytes>) -> Self {
        self.body = Some(RequestBody::Raw(body.into()));
        self
    }

    pub fn with_compression(mut self, compression: RequestCompression) -> Self {
        self.compression = compression;
        self
    }

    /// Convert the request body into the exact bytes that will be sent.
    ///
    /// Auth schemes such as AWS SigV4 need to sign the final body bytes,
    /// including compression and content headers. Calling this method does not
    /// mutate the request.
    pub fn prepare_body_for_send(&self) -> Result<PreparedRequestBody, String> {
        self.prepare_body_for_send_observing_json(|_| {})
    }

    /// Convert the request body into the exact bytes that will be sent, while
    /// synchronously observing serialized, uncompressed JSON bytes.
    #[doc(hidden)]
    pub fn prepare_body_for_send_observing_json(
        &self,
        observe_json: impl FnOnce(&[u8]),
    ) -> Result<PreparedRequestBody, String> {
        self.prepare_body_for_send_with(serde_json::to_vec, observe_json)
    }

    fn prepare_body_for_send_with(
        &self,
        serialize_json: impl FnOnce(&Value) -> Result<Vec<u8>, serde_json::Error>,
        observe_json: impl FnOnce(&[u8]),
    ) -> Result<PreparedRequestBody, String> {
        let mut headers = self.headers.clone();
        match self.body.as_ref() {
            Some(RequestBody::Raw(raw_body)) => {
                if self.compression != RequestCompression::None {
                    return Err("request compression cannot be used with raw bodies".to_string());
                }
                Ok(PreparedRequestBody {
                    headers,
                    body: Some(raw_body.clone()),
                })
            }
            Some(RequestBody::Json(body)) => {
                let json = serialize_json(body).map_err(|err| err.to_string())?;
                observe_json(&json);
                let bytes = if self.compression != RequestCompression::None {
                    if headers.contains_key(http::header::CONTENT_ENCODING) {
                        return Err(
                            "request compression was requested but content-encoding is already set"
                                .to_string(),
                        );
                    }

                    let (compressed, content_encoding) =
                        compress_json_body(json, self.compression)?;
                    headers.insert(http::header::CONTENT_ENCODING, content_encoding);
                    compressed
                } else {
                    json
                };

                if !headers.contains_key(http::header::CONTENT_TYPE) {
                    headers.insert(
                        http::header::CONTENT_TYPE,
                        HeaderValue::from_static("application/json"),
                    );
                }

                Ok(PreparedRequestBody {
                    headers,
                    body: Some(Bytes::from(bytes)),
                })
            }
            None => Ok(PreparedRequestBody {
                headers,
                body: None,
            }),
        }
    }
}

fn compress_json_body(
    json: Vec<u8>,
    compression: RequestCompression,
) -> Result<(Vec<u8>, HeaderValue), String> {
    match compression {
        RequestCompression::None => unreachable!("guarded by compression != None"),
        RequestCompression::Zstd => compress_json_body_zstd(json),
    }
}

#[cfg(feature = "body-compression")]
fn compress_json_body_zstd(json: Vec<u8>) -> Result<(Vec<u8>, HeaderValue), String> {
    let pre_compression_bytes = json.len();
    let compression_start = std::time::Instant::now();
    let compressed =
        zstd::stream::encode_all(std::io::Cursor::new(json), 3).map_err(|err| err.to_string())?;
    let post_compression_bytes = compressed.len();
    let compression_duration = compression_start.elapsed();

    tracing::debug!(
        pre_compression_bytes,
        post_compression_bytes,
        compression_duration_ms = compression_duration.as_millis(),
        "Compressed request body with zstd"
    );

    Ok((compressed, HeaderValue::from_static("zstd")))
}

#[cfg(not(feature = "body-compression"))]
fn compress_json_body_zstd(_json: Vec<u8>) -> Result<(Vec<u8>, HeaderValue), String> {
    Err("request compression support is not enabled".to_string())
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
    pub final_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_attempts: u64,
    pub base_delay: Duration,
    pub retry_on: RetryOn,
    /// Optional provider-specific ceiling for 429 waits; absent uses 120 seconds.
    pub rate_limit_max_delay: Option<Duration>,
    /// Optional exponential 429 wait floor, also applied when Retry-After is present.
    /// Absent preserves header-first behavior with a 2-second fallback base.
    pub rate_limit_backoff_floor: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct RetryOn {
    pub retry_429: bool,
    pub retry_5xx: bool,
    pub retry_transport: bool,
}

impl RetryOn {
    pub fn should_retry(&self, err: &TransportError, attempt: u64, max_attempts: u64) -> bool {
        if attempt >= max_attempts {
            return false;
        }
        match err {
            TransportError::Http { status, .. } => {
                (self.retry_429 && status.as_u16() == 429)
                    || (self.retry_5xx && status.is_server_error())
            }
            TransportError::Timeout | TransportError::Network(_) => self.retry_transport,
            TransportError::RetryLimit | TransportError::Build(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::cell::Cell;
    use std::cell::RefCell;

    #[test]
    fn prepare_body_for_send_serializes_json_and_sets_content_type() {
        let request = Request::new(Method::POST, "https://example.com/v1/responses".to_string())
            .with_json(&json!({"model": "test-model"}));

        let prepared = request
            .prepare_body_for_send()
            .expect("body should prepare");

        assert_eq!(
            prepared.body,
            Some(Bytes::from_static(br#"{"model":"test-model"}"#))
        );
        assert_eq!(
            prepared
                .headers
                .get(http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            request.body,
            Some(RequestBody::Json(json!({"model": "test-model"})))
        );
        assert_eq!(request.compression, RequestCompression::None);
    }

    #[test]
    fn prepare_body_for_send_rejects_existing_content_encoding_when_compressing() {
        let mut request =
            Request::new(Method::POST, "https://example.com/v1/responses".to_string())
                .with_json(&json!({"model": "test-model"}))
                .with_compression(RequestCompression::Zstd);
        request.headers.insert(
            http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );

        let err = request
            .prepare_body_for_send()
            .expect_err("conflicting content-encoding should fail");

        assert_eq!(
            err,
            "request compression was requested but content-encoding is already set"
        );
    }

    #[test]
    fn json_observer_sees_exact_uncompressed_wire_bytes_once() {
        let request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"unicode": "终", "escaped": "\"\\/\n\u{0001}"}));
        let calls = Cell::new(0);
        let observed = RefCell::new(Vec::new());

        let prepared = request
            .prepare_body_for_send_with(
                |value| {
                    calls.set(calls.get() + 1);
                    serde_json::to_vec(value)
                },
                |bytes| observed.borrow_mut().extend_from_slice(bytes),
            )
            .expect("body should prepare");

        assert_eq!(calls.get(), 1);
        assert_eq!(prepared.body.as_deref(), Some(observed.borrow().as_slice()));
        assert_eq!(
            std::str::from_utf8(&observed.borrow()).expect("JSON is UTF-8"),
            r#"{"escaped":"\"\\/\n\u0001","unicode":"终"}"#
        );
    }

    #[test]
    fn observer_runs_before_content_encoding_conflict() {
        let mut request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"model": "test"}))
            .with_compression(RequestCompression::Zstd);
        request.headers.insert(
            http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let observed = Cell::new(false);

        let err = request
            .prepare_body_for_send_observing_json(|_| observed.set(true))
            .expect_err("conflicting content-encoding should fail");

        assert!(observed.get());
        assert_eq!(
            err,
            "request compression was requested but content-encoding is already set"
        );
    }

    #[test]
    fn raw_and_empty_bodies_do_not_call_json_observer() {
        for request in [
            Request::new(Method::POST, "https://example.com".to_string())
                .with_raw_body(Bytes::from_static(b"raw")),
            Request::new(Method::POST, "https://example.com".to_string()),
        ] {
            let observed = Cell::new(false);
            request
                .prepare_body_for_send_observing_json(|_| observed.set(true))
                .expect("body should prepare");
            assert!(!observed.get());
        }
    }

    #[test]
    fn serialization_error_does_not_call_json_observer() {
        let request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"model": "test"}));
        let observed = Cell::new(false);

        let err = request
            .prepare_body_for_send_with(
                |_| serde_json::from_str::<Value>("{").map(|_| Vec::new()),
                |_| observed.set(true),
            )
            .expect_err("serialization seam should fail");

        assert!(!err.is_empty());
        assert!(!observed.get());
    }

    #[cfg(feature = "body-compression")]
    #[test]
    fn compressed_body_decodes_to_observed_json_bytes() {
        let request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"unicode": "终", "quoted": "\""}))
            .with_compression(RequestCompression::Zstd);
        let observed = RefCell::new(Vec::new());

        let prepared = request
            .prepare_body_for_send_observing_json(|bytes| {
                observed.borrow_mut().extend_from_slice(bytes)
            })
            .expect("compressed body should prepare");
        let decoded = zstd::stream::decode_all(std::io::Cursor::new(
            prepared.body.expect("compressed body"),
        ))
        .expect("decode zstd");

        assert_eq!(decoded, *observed.borrow());
        assert_eq!(
            prepared.headers.get(http::header::CONTENT_ENCODING),
            Some(&HeaderValue::from_static("zstd"))
        );
    }
}
