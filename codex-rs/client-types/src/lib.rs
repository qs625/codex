use bytes::Bytes;
use http::HeaderMap;
use http::HeaderValue;
use http::Method;
use http::StatusCode;
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::time::Duration;

/// Default first-retry wait for the self-computed exponential backoff.
pub const DEFAULT_RETRY_BASE_DELAY: Duration = Duration::from_secs(30);
/// Default ceiling for the self-computed exponential backoff. Retries keep
/// happening past this point; only the wait stops growing.
pub const DEFAULT_RETRY_MAX_DELAY: Duration = Duration::from_secs(10 * 60);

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

/// Coarse, payload-free classification of a transport failure, used only for
/// logging and retry-card facts.
pub fn transport_error_class(err: &TransportError) -> &'static str {
    match err {
        TransportError::Http { status, .. } => {
            if *status == StatusCode::TOO_MANY_REQUESTS {
                "http_429"
            } else if status.is_server_error() {
                "http_5xx"
            } else {
                "http_4xx"
            }
        }
        TransportError::Timeout => "timeout",
        TransportError::Network(_) => "network",
        TransportError::Build(_) => "build",
        TransportError::RetryLimit => "retry_limit",
    }
}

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

    /// Observes an in-flight transport send whose future was dropped before
    /// [`Self::on_request`] could record a result (caller cancellation or an
    /// outer timeout). Default: no-op, so existing callers keep their previous
    /// behavior.
    fn on_request_cancelled(&self, _attempt: u64, _duration: Duration) {}

    /// Records serialization at the concrete client serde boundary.  Existing
    /// transport users need not implement it.
    fn on_request_serialize(&self, _duration: Duration, _succeeded: bool) {}

    /// Installs a per-send body-size probe. Default: no probe, so callers that
    /// do not opt in pay no measurement cost.
    fn attach_body_size_probe(&self, _attempt: u64, _request: &mut Request) {}

    /// Observes an upcoming transport-level retry, called immediately before
    /// the backoff sleep. `retry_ordinal` is 1-based. Default: no-op, so callers
    /// that do not observe retries keep the previous behavior exactly.
    fn on_retry_scheduled(
        &self,
        _retry_ordinal: u64,
        _delay: Duration,
        _error: &TransportError,
    ) {
    }
}

/// Payload-size facts for one request body.
///
/// `body_bytes` is the uncompressed body length: serialized JSON for JSON
/// requests, raw payload length for multipart/SDP bodies. It is stable across
/// compression settings. `wire_bytes` is what the transport actually sends
/// (post-compression when enabled) and is the number a byte-limit proxy
/// enforces. The part breakdown is only populated for JSON objects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BodySizeFacts {
    pub body_bytes: usize,
    pub wire_bytes: usize,
    pub instructions_bytes: Option<usize>,
    pub tools_bytes: Option<usize>,
    pub input_bytes: Option<usize>,
    pub input_items: Option<usize>,
}

/// Observer invoked with the size facts of one serialized JSON body.
pub type BodySizeObserver = std::sync::Arc<dyn Fn(&BodySizeFacts) + Send + Sync>;

/// Optional per-request body-size observer. Wrapped so `Request` keeps its
/// derived `Debug`/`Clone` without exposing the closure in debug output.
#[derive(Clone, Default)]
pub struct BodySizeProbe(pub Option<BodySizeObserver>);

impl fmt::Debug for BodySizeProbe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("BodySizeProbe").field(&self.0.is_some()).finish()
    }
}

impl BodySizeProbe {
    pub fn new(observer: BodySizeObserver) -> Self {
        Self(Some(observer))
    }
}

/// Measures top-level `instructions` / `tools` / `input` spans on
/// already-serialized JSON. Each span is the raw JSON text of that field, so a
/// string value of length N reports N + 2 (its enclosing quotes). Returns
/// `None` when the body is not a JSON object.
///
/// This never re-serializes the body: the top-level object is walked once with
/// `serde_json::RawValue`, and the `input` array is then walked a second time
/// with `IgnoredAny` to count items without allocating.
pub(crate) fn measure_json_body(bytes: &[u8]) -> Option<BodySizeFacts> {
    use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};

    struct Fields(BodySizeFacts);

    struct ItemCount(std::rc::Rc<std::cell::Cell<usize>>);

    impl<'de> Visitor<'de> for ItemCount {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a JSON array")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {
                self.0.set(self.0.get() + 1);
            }
            Ok(())
        }
    }

    impl<'de> Visitor<'de> for &mut Fields {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a JSON object")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "instructions" => {
                        let value = map.next_value::<&serde_json::value::RawValue>()?;
                        self.0.instructions_bytes = Some(value.get().len());
                    }
                    "tools" => {
                        let value = map.next_value::<&serde_json::value::RawValue>()?;
                        self.0.tools_bytes = Some(value.get().len());
                    }
                    "input" => {
                        let value = map.next_value::<&serde_json::value::RawValue>()?;
                        self.0.input_bytes = Some(value.get().len());
                        let count = std::rc::Rc::new(std::cell::Cell::new(0));
                        let counter = ItemCount(std::rc::Rc::clone(&count));
                        let mut deserializer =
                            serde_json::Deserializer::from_str(value.get());
                        if serde::de::Deserializer::deserialize_seq(&mut deserializer, counter)
                            .is_ok()
                        {
                            self.0.input_items = Some(count.get());
                        }
                    }
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(())
        }
    }

    let mut fields = Fields(BodySizeFacts {
        body_bytes: bytes.len(),
        ..BodySizeFacts::default()
    });
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    serde::de::Deserializer::deserialize_map(&mut deserializer, &mut fields).ok()?;
    Some(fields.0)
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
    /// Diagnostic-only; `None` (the default) costs no measurement work.
    pub body_size_probe: BodySizeProbe,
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
            body_size_probe: BodySizeProbe::default(),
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

    pub(crate) fn with_compression(mut self, compression: RequestCompression) -> Self {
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
                if let Some(observer) = self.body_size_probe.0.as_ref() {
                    // Raw bodies are not always JSON (multipart, SDP), so fall
                    // back to a length-only fact when the breakdown is unknown.
                    let mut facts = measure_json_body(raw_body).unwrap_or(BodySizeFacts {
                        body_bytes: raw_body.len(),
                        wire_bytes: raw_body.len(),
                        ..BodySizeFacts::default()
                    });
                    // Raw bodies are never compressed, so the wire bytes are
                    // exactly the raw length even when the breakdown parsed.
                    facts.wire_bytes = raw_body.len();
                    observer(&facts);
                }
                Ok(PreparedRequestBody {
                    headers,
                    body: Some(raw_body.clone()),
                })
            }
            Some(RequestBody::Json(body)) => {
                let json = serialize_json(body).map_err(|err| err.to_string())?;
                observe_json(&json);
                // Measure before `json` is consumed by compression below.
                let measured = self.body_size_probe.0.as_ref().map(|observer| {
                    let facts = measure_json_body(&json).unwrap_or(BodySizeFacts {
                        body_bytes: json.len(),
                        ..BodySizeFacts::default()
                    });
                    (observer, facts)
                });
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

                if let Some((observer, mut facts)) = measured {
                    facts.wire_bytes = bytes.len();
                    observer(&facts);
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
    /// Number of retries allowed after the first attempt. `None` means unlimited
    /// retries: the loop only stops on a non-retryable error or caller cancel.
    pub max_attempts: Option<u64>,
    pub base_delay: Duration,
    /// Ceiling for the self-computed exponential backoff. Jittered waits never
    /// exceed this value. `None` leaves the delay uncapped.
    pub max_delay: Option<Duration>,
    pub retry_on: RetryOn,
    /// Optional ceiling for 429 waits; absent uses the shared 10-minute default.
    pub rate_limit_max_delay: Option<Duration>,
    /// Optional exponential 429 wait floor, also applied when Retry-After is present.
    /// Absent preserves header-first behavior with the shared 30-second base.
    pub rate_limit_backoff_floor: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct RetryOn {
    pub retry_429: bool,
    pub retry_5xx: bool,
    pub retry_transport: bool,
}

impl RetryOn {
    /// Whether the failure class itself is retryable, ignoring the budget.
    ///
    /// Retry-budget exhaustion is decided by the caller so that an unlimited
    /// budget (`max_attempts: None`) never terminates on the attempt counter.
    pub(crate) fn is_retryable_error(&self, err: &TransportError) -> bool {
        match err {
            TransportError::Http { status, .. } => {
                (self.retry_429 && status.as_u16() == 429)
                    || (self.retry_5xx && status.is_server_error())
            }
            TransportError::Timeout | TransportError::Network(_) => self.retry_transport,
            TransportError::RetryLimit | TransportError::Build(_) => false,
        }
    }

    pub fn should_retry(
        &self,
        err: &TransportError,
        attempt: u64,
        max_attempts: Option<u64>,
    ) -> bool {
        if let Some(max_attempts) = max_attempts
            && attempt >= max_attempts
        {
            return false;
        }
        self.is_retryable_error(err)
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
    fn measured_body_parts_reconcile_with_total_bytes() {
        let body = json!({
            "model": "m",
            "instructions": "sys",
            "tools": [{"type": "function", "name": "a"}],
            "input": [{"role": "user"}, {"role": "assistant"}, {"role": "user"}],
            "stream": true
        });
        let bytes = serde_json::to_vec(&body).expect("serialize fixture");
        let facts = measure_json_body(&bytes).expect("object body");

        assert_eq!(facts.body_bytes, bytes.len());
        assert_eq!(facts.input_items, Some(3));
        // Spans are raw JSON text: strings include their quotes.
        assert_eq!(facts.instructions_bytes, Some("\"sys\"".len()));
        assert_eq!(
            facts.tools_bytes,
            Some(
                serde_json::to_string(&body["tools"])
                    .expect("serialize tools")
                    .len()
            )
        );
        assert_eq!(
            facts.input_bytes,
            Some(
                serde_json::to_string(&body["input"])
                    .expect("serialize input")
                    .len()
            )
        );

        // Fixed overhead is the total minus the three measured spans. It is the
        // key text, colons, commas, braces and the unmeasured `model`/`stream`
        // fields, so assert the exact decomposition rather than a heuristic.
        let measured = facts.instructions_bytes.unwrap()
            + facts.tools_bytes.unwrap()
            + facts.input_bytes.unwrap();
        let unmeasured = serde_json::to_string(&body["model"]).unwrap().len()
            + serde_json::to_string(&body["stream"]).unwrap().len();
        let scaffolding = "{\"model\":,\"instructions\":,\"tools\":,\"input\":,\"stream\":}"
            .len();
        assert_eq!(bytes.len(), measured + unmeasured + scaffolding);
    }

    #[test]
    #[cfg(feature = "body-compression")]
    fn compressed_body_reports_uncompressed_body_bytes_and_wire_bytes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let mut request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"input": ["a".repeat(4096)], "instructions": "s".repeat(2048)}))
            .with_compression(RequestCompression::Zstd);
        request.body_size_probe = BodySizeProbe::new(std::sync::Arc::new(move |facts| {
            sink.lock().unwrap().push(*facts);
        }));

        let prepared = request.prepare_body_for_send().expect("body should prepare");
        let facts = seen.lock().unwrap()[0];
        let wire = prepared.body.expect("compressed body").len();
        assert_eq!(facts.wire_bytes, wire);
        assert!(
            facts.body_bytes > facts.wire_bytes,
            "repetitive JSON should compress: body={} wire={}",
            facts.body_bytes,
            facts.wire_bytes
        );
        // The breakdown describes the uncompressed JSON, not the compressed bytes.
        assert_eq!(facts.input_items, Some(1));
        assert!(facts.instructions_bytes.unwrap() > 2048);
    }

    #[test]
    fn raw_json_body_still_reports_breakdown() {
        let body = serde_json::to_vec(&json!({"instructions": "sys", "input": [1, 2]}))
            .expect("serialize fixture");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let mut request =
            Request::new(Method::POST, "https://example.com".to_string()).with_raw_body(body);
        request.body_size_probe = BodySizeProbe::new(std::sync::Arc::new(move |facts| {
            sink.lock().unwrap().push(*facts);
        }));

        request.prepare_body_for_send().expect("raw body should prepare");
        let facts = seen.lock().unwrap()[0];
        assert_eq!(facts.input_items, Some(2));
        assert_eq!(facts.instructions_bytes, Some("\"sys\"".len()));
        assert_eq!(facts.body_bytes, facts.wire_bytes);
    }

    #[test]
    fn body_size_probe_measures_once_and_reports_wire_bytes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let mut request = Request::new(Method::POST, "https://example.com".to_string())
            .with_json(&json!({"instructions": "sys", "input": [1, 2]}));
        request.body_size_probe = BodySizeProbe::new(std::sync::Arc::new(move |facts| {
            sink.lock().unwrap().push(*facts);
        }));

        let prepared = request.prepare_body_for_send().expect("body should prepare");
        let facts = seen.lock().unwrap().clone();
        assert_eq!(facts.len(), 1, "the probe must fire exactly once per send");
        assert_eq!(facts[0].input_items, Some(2));
        assert_eq!(facts[0].wire_bytes, prepared.body.expect("body").len());
        assert_eq!(facts[0].body_bytes, facts[0].wire_bytes);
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
