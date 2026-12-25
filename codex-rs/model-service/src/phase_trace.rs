//! Opt-in, payload-free diagnostics for a single provider wait boundary.
use std::time::Instant;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Cheap-timings gate, independent of [`ENABLED`].
///
/// `ENABLED` (`provider-phase-trace.flag`) covers expensive diagnostics: JSON
/// body scans, token estimates, RSS reads, payload-capacity walks. This second
/// gate (`performance-timings.flag`) covers only pure clock laps and the INFO
/// events they feed. Keeping them separate lets timings stay on for latency
/// attribution while the expensive provider noise stays off.
static TIMINGS_ENABLED: AtomicBool = AtomicBool::new(false);

/// The diagnostic gate. In production this is exactly the process-wide marker
/// flag; tests may additionally enable it per-thread so they do not race on the
/// global flag.
fn gate_enabled() -> bool {
    let global = ENABLED.load(Ordering::Relaxed);
    #[cfg(test)]
    {
        global || TEST_DELIVERY_ENABLED.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        global
    }
}

/// Whether the cheap clock-lap timings gate is on.
///
/// In production this is a single relaxed atomic load. Unit tests may
/// additionally enable it per-thread so a fixture does not race on the global
/// flag; that TLS read is compiled out of non-test builds.
pub fn performance_timings_enabled() -> bool {
    let global = TIMINGS_ENABLED.load(Ordering::Relaxed);
    #[cfg(test)]
    {
        global || TEST_TIMINGS_OVERRIDE.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        global
    }
}

#[cfg(test)]
thread_local! {
    /// Per-thread override for this crate's own unit tests so a fixture can
    /// enable the timings gate without racing on the process-wide atomic. Set
    /// only through [`set_performance_timings_for_test`].
    static TEST_TIMINGS_OVERRIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test-only per-thread override of the timings gate.
///
/// Returns the previous value so a caller can restore it. Only available in
/// `cfg(test)` builds of this crate; downstream crates' tests drive the gate
/// through the marker file instead.
#[cfg(test)]
pub fn set_performance_timings_for_test(enabled: bool) -> bool {
    TEST_TIMINGS_OVERRIDE.with(|flag| flag.replace(enabled))
}
static DELIVERY_ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    // Current-thread fixture runtimes can enable only their own observations.
    pub(crate) static TEST_DELIVERY_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Only bounded, deliberately selected wire metadata may cross this boundary.
#[derive(Clone, Debug, Default)]
pub(crate) struct WireRoute {
    scheme: &'static str,
    host: &'static str,
    path: &'static str,
    version: String,
}

pub(crate) fn wire_route(url: &str, headers: &http::HeaderMap) -> Option<WireRoute> {
    if !gate_enabled() { return None; }
    sanitize_wire_route(url, headers)
}

pub(crate) fn wire_diagnostics_enabled() -> bool {
    gate_enabled()
}

/// Bounded, secret-redacted preview of an upstream event payload for
/// trace/debug logging. Model output and echoed tool input can carry secrets
/// and can be large, so only a short prefix is ever emitted.
pub(crate) const LOGGED_EVENT_PAYLOAD_MAX_CHARS: usize = 256;

pub(crate) fn redacted_event_payload(payload: &str) -> String {
    let bounded: String = payload.chars().take(LOGGED_EVENT_PAYLOAD_MAX_CHARS).collect();
    secrets::redact_secrets(bounded)
}

fn sanitize_wire_route(url: &str, headers: &http::HeaderMap) -> Option<WireRoute> {
    let url = url::Url::parse(url).ok()?;
    let scheme = match url.scheme() {
        "https" => "https", "http" => "http", "wss" => "wss", "ws" => "ws", _ => "other",
    };
    let host = match url.host_str() {
        Some("chatgpt.com") => "chatgpt.com",
        Some("api.openai.com") => "api.openai.com",
        Some("localhost" | "127.0.0.1" | "[::1]") => "local",
        _ => "other",
    };
    let path = match url.path() {
        "/backend-api/codex/responses" => "/backend-api/codex/responses",
        "/v1/responses" => "/v1/responses",
        "/responses" => "/responses",
        _ => "other",
    };
    let version = headers.get("version").and_then(|v| v.to_str().ok())
        .filter(|v| {
            v.len() <= 32 && v.split('.').count() == 3
                && v.split('.').all(|part| !part.is_empty() && part.len() <= 10
                    && part.bytes().all(|b| b.is_ascii_digit())
                    && (part.len() == 1 || !part.starts_with('0')))
        }).unwrap_or("other").to_owned();
    Some(WireRoute { scheme, host, path, version })
}

fn closed_value<'a>(value: Option<&'a serde_json::Value>, allowed: &[&str]) -> &'a str {
    match value {
        None => "missing",
        Some(serde_json::Value::String(s)) if allowed.contains(&s.as_str()) => s,
        _ => "other",
    }
}

pub(crate) fn wire_facts(
    route: Option<&WireRoute>,
    body: Option<&serde_json::Value>,
    context: model_service_api::ProviderAttemptContext,
    transport: &'static str,
) {
    if !gate_enabled() { return; }
    let model = body.and_then(|b| b.get("model")).and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && s.len() <= 96
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
        .unwrap_or("other");
    let effort = closed_value(body.and_then(|b| b.get("reasoning")).and_then(|b| b.get("effort")),
        &["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"]);
    let tier = closed_value(body.and_then(|b| b.get("service_tier")),
        &["auto", "default", "flex", "priority", "scale"]);
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "provider_wire_facts", transport,
        logical_request_id = context.logical_request_id, send_ordinal = context.send_ordinal,
        scheme = route.map(|r| r.scheme).unwrap_or("unknown"),
        host = route.map(|r| r.host).unwrap_or("unknown"),
        path = route.map(|r| r.path).unwrap_or("unknown"),
        version = route.map(|r| r.version.as_str()).unwrap_or("unknown"),
        model, effort, requested_tier = tier,
    );
}

pub(crate) fn http_wire_facts(
    request: &transport_client_types::Request,
    context: model_service_api::ProviderAttemptContext,
) {
    if !gate_enabled() { return; }
    let route = wire_route(&request.url, &request.headers);
    wire_facts(route.as_ref(), request.body.as_ref().and_then(|b| b.json()), context, "http");
}

pub(crate) fn completed_tier(
    tier: &'static str,
    context: Option<model_service_api::ProviderAttemptContext>,
) {
    if !gate_enabled() { return; }
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "provider_completed_tier", returned_tier = tier,
        context_missing = context.is_none(),
        logical_request_id = context.map(|c| c.logical_request_id),
        send_ordinal = context.map(|c| c.send_ordinal),
    );
}

pub(crate) fn completed_tier_projection(response: Option<&serde_json::Value>) -> &'static str {
    if !gate_enabled() { return "missing"; }
    sanitize_completed_tier(response)
}

fn sanitize_completed_tier(response: Option<&serde_json::Value>) -> &'static str {
    match response.and_then(|r| r.get("service_tier")).and_then(|v| v.as_str()) {
        Some("auto") => "auto", Some("default") => "default", Some("flex") => "flex",
        Some("priority") => "priority", Some("scale") => "scale",
        _ if response.and_then(|r| r.get("service_tier")).is_none() => "missing",
        _ => "other",
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    #[test]
    fn route_never_retains_credentials_or_custom_components() {
        let mut headers = http::HeaderMap::new();
        headers.insert("authorization", "secret-sentinel".parse().unwrap());
        headers.insert("version", "secret-sentinel".parse().unwrap());
        let route = sanitize_wire_route(
            "https://secret-sentinel:password@private.example/secret-sentinel?q=secret-sentinel#secret-sentinel",
            &headers,
        ).unwrap();
        assert_eq!(route.scheme, "https");
        assert_eq!(route.host, "other");
        assert_eq!(route.path, "other");
        assert_eq!(route.version, "other");
        assert!(!format!("{route:?}").contains("secret-sentinel"));
        headers.insert("version", "0.159.1".parse().unwrap());
        let route = sanitize_wire_route("wss://chatgpt.com/backend-api/codex/responses?q=secret", &headers).unwrap();
        assert_eq!(route.host, "chatgpt.com");
        assert_eq!(route.version, "0.159.1");
        for version in ["01.2.3", "1.2", "1.2.3-secret", "1.2.3.4"] {
            headers.insert("version", version.parse().unwrap());
            assert_eq!(sanitize_wire_route("https://api.openai.com/v1/responses", &headers).unwrap().version, "other");
        }
    }

    #[test]
    fn completed_tier_is_a_closed_projection() {
        for (value, expected) in [
            (serde_json::json!({}), "missing"),
            (serde_json::json!({"service_tier": null}), "other"),
            (serde_json::json!({"service_tier": 123}), "other"),
            (serde_json::json!({"service_tier": "secret-sentinel"}), "other"),
            (serde_json::json!({"service_tier": "priority"}), "priority"),
            (serde_json::json!({"service_tier": "default"}), "default"),
        ] {
            assert_eq!(sanitize_completed_tier(Some(&value)), expected);
        }
    }
}

/// Closed diagnostic vocabulary. Never derived from error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhaseFailure {
    Io,
    Closed,
    Protocol,
    Tls,
    Capacity,
    WebsocketOther,
    Api,
    Idle,
    ConsumerDropped,
    HttpTimeout,
    HttpStatus,
    HttpBuild,
    HttpNetwork,
    HttpRetryLimit,
}

impl PhaseFailure {
    fn label(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Closed => "closed",
            Self::Protocol => "protocol",
            Self::Tls => "tls",
            Self::Capacity => "capacity",
            Self::WebsocketOther => "websocket_other",
            Self::Api => "api",
            Self::Idle => "idle",
            Self::ConsumerDropped => "consumer_dropped",
            Self::HttpTimeout => "http_timeout",
            Self::HttpStatus => "http_status",
            Self::HttpBuild => "http_build",
            Self::HttpNetwork => "http_network",
            Self::HttpRetryLimit => "http_retry_limit",
        }
    }

    pub(crate) fn http(error: &transport_client_types::TransportError) -> (Self, Option<http::StatusCode>) {
        use transport_client_types::TransportError;
        match error {
            TransportError::Http { status, .. } => (Self::HttpStatus, Some(*status)),
            TransportError::Timeout => (Self::HttpTimeout, None),
            TransportError::Network(_) => (Self::HttpNetwork, None),
            TransportError::Build(_) => (Self::HttpBuild, None),
            TransportError::RetryLimit => (Self::HttpRetryLimit, None),
        }
    }
}

/// Called once by the app-server with its resolved home, before accepting requests.
#[doc(hidden)]
pub fn initialize_provider_phase_trace(home: &Path) -> bool {
    let enabled = marker_enabled(home);
    if enabled { DELIVERY_ORIGIN.get_or_init(Instant::now); }
    ENABLED.store(enabled, Ordering::Relaxed);
    enabled
}

fn marker_enabled(home: &Path) -> bool {
    std::fs::read(home.join("diagnostics/provider-phase-trace.flag"))
        .is_ok_and(|contents| contents == b"1")
}

/// Called once by the app-server with its resolved home, before accepting requests.
///
/// Reads `diagnostics/performance-timings.flag` (exact bytes `b"1"`), the cheap
/// clock-lap gate. Independent of the expensive provider-phase gate.
#[doc(hidden)]
pub fn initialize_performance_timings(home: &Path) -> bool {
    let enabled = std::fs::read(home.join("diagnostics/performance-timings.flag"))
        .is_ok_and(|contents| contents == b"1");
    TIMINGS_ENABLED.store(enabled, Ordering::Relaxed);
    enabled
}

/// A diagnostic scope, not a deadline. Dropping a pending future closes its scope.
#[doc(hidden)]
pub struct ProviderPhase {
    phase: &'static str,
    started: Instant,
    outcome: &'static str,
    enabled: bool,
    span: tracing::Span,
    attempt: Option<model_service_api::ProviderAttemptContext>,
    connection_reused: Option<bool>,
}

impl ProviderPhase {
    /// Shares the existing exact-marker gate with payload-free compact diagnostics.
    pub fn enabled() -> bool {
        gate_enabled()
    }

    pub(crate) fn failure(
        phase: &'static str,
        context: model_service_api::ProviderAttemptContext,
        class: PhaseFailure,
        status: Option<http::StatusCode>,
    ) {
        if gate_enabled() {
            tracing::warn!(
                target: "codex_otel.trace_safe.phase",
                event = "provider_phase_failure",
                phase,
                error_class = class.label(),
                http_status = status
                    .filter(|status| status.is_client_error() || status.is_server_error())
                    .map(|status| status.as_u16()),
                logical_request_id = context.logical_request_id,
                send_ordinal = context.send_ordinal,
            );
        }
    }

    pub(crate) fn task_span() -> tracing::Span {
        if gate_enabled() {
            // The SQLite layer filters out INFO/TRACE spans. A spawned task
            // entering only such a span has no enabled span on its stack,
            // even when that span has a WARN request ancestor.
            tracing::warn_span!(
                target: "codex_otel.trace_safe.phase",
                "provider_phase_task",
            )
        } else {
            tracing::Span::current()
        }
    }

    pub(crate) fn attempt_event(
        phase: &'static str,
        outcome: &'static str,
        context: model_service_api::ProviderAttemptContext,
    ) {
        if gate_enabled() {
            macro_rules! attempt_event {
                ($level:ident) => {
                    tracing::$level!(
                        target: "codex_otel.trace_safe.phase",
                        event = "provider_phase",
                        phase,
                        boundary = outcome,
                        logical_request_id = context.logical_request_id,
                        send_ordinal = context.send_ordinal,
                    )
                };
            }
            if is_failure_boundary(outcome) {
                attempt_event!(warn)
            } else {
                attempt_event!(info)
            }
        }
    }

    pub fn request_span(thread_id: &str, turn_id: &str) -> tracing::Span {
        if gate_enabled() {
            tracing::warn_span!(
                target: "codex_otel.trace_safe.phase",
                "provider_request_phase",
                thread_id,
                turn_id,
            )
        } else {
            tracing::Span::none()
        }
    }

    pub fn start(phase: &'static str) -> Self {
        let scope = Self {
            phase,
            started: Instant::now(),
            outcome: "dropped",
            enabled: gate_enabled(),
            span: tracing::Span::current(),
            attempt: None,
            connection_reused: None,
        };
        scope.emit("start");
        scope
    }

    pub(crate) fn start_attempt(
        phase: &'static str,
        context: model_service_api::ProviderAttemptContext,
        connection_reused: bool,
    ) -> Self {
        let scope = Self {
            phase,
            started: Instant::now(),
            outcome: "dropped",
            enabled: gate_enabled(),
            span: tracing::Span::current(),
            attempt: Some(context),
            connection_reused: Some(connection_reused),
        };
        scope.emit("start");
        scope
    }

    pub fn finish(mut self, outcome: &'static str) {
        self.outcome = outcome;
    }

    fn emit(&self, boundary: &'static str) {
        if self.enabled {
            self.span.in_scope(|| {
                macro_rules! phase_event {
                    ($level:ident) => {
                        tracing::$level!(
                            target: "codex_otel.trace_safe.phase",
                            event = "provider_phase",
                            phase = self.phase,
                            boundary,
                            elapsed_ms = self.started.elapsed().as_millis() as u64,
                            logical_request_id = self.attempt.map(|context| context.logical_request_id),
                            send_ordinal = self.attempt.map(|context| context.send_ordinal),
                            connection_reused = self.connection_reused,
                        )
                    };
                }
                // A boundary that means the attempt did not succeed is an
                // abnormal terminal state and stays on the WARN channel. Every
                // other boundary is routine opt-in observation.
                if is_failure_boundary(boundary) {
                    phase_event!(warn)
                } else {
                    phase_event!(info)
                }
            });
        }
    }
}

/// Boundaries that report a non-success outcome for the attempt or stream.
///
/// These stay at WARN so real failures are not demoted along with the routine
/// per-phase observation. `start`/`end`/`opened`/`invoked`/`completed`/
/// `acquired`/`first_business_event`/`dropped` are normal observation.
fn is_failure_boundary(boundary: &str) -> bool {
    matches!(
        boundary,
        "failed" | "timedOut" | "eof" | "provider_failure" | "provider_eof" | "caller_cancelled"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_failure_mapping_ignores_untrusted_fields() {
        use transport_client_types::TransportError;
        let secret = "secret-fixture https://private.invalid/?token=fixture";
        for (error, expected, status) in [
            (TransportError::Timeout, PhaseFailure::HttpTimeout, None),
            (TransportError::Build(secret.into()), PhaseFailure::HttpBuild, None),
            (TransportError::Network(secret.into()), PhaseFailure::HttpNetwork, None),
            (TransportError::RetryLimit, PhaseFailure::HttpRetryLimit, None),
            (TransportError::Http {
                status: http::StatusCode::TOO_MANY_REQUESTS,
                url: Some(secret.into()),
                headers: Some(http::HeaderMap::new()),
                body: Some(secret.into()),
            }, PhaseFailure::HttpStatus, Some(http::StatusCode::TOO_MANY_REQUESTS)),
        ] {
            assert_eq!(PhaseFailure::http(&error), (expected, status));
        }
    }

    #[test]
    fn diagnostic_marker_is_exact_and_fail_closed() {
        let home = tempfile::tempdir().unwrap();
        assert!(!marker_enabled(home.path()));
        std::fs::create_dir(home.path().join("diagnostics")).unwrap();
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        for content in [b"".as_slice(), b"true", b"1\n", b" 1", b"0", b"11"] {
            std::fs::write(&flag, content).unwrap();
            assert!(!marker_enabled(home.path()));
        }
        std::fs::write(&flag, b"1").unwrap();
        assert!(marker_enabled(home.path()));
        std::fs::remove_file(&flag).unwrap();
        std::fs::create_dir(&flag).unwrap();
        assert!(!marker_enabled(home.path()));
    }

    /// Records `(target, level)` for every event so a test can assert which
    /// channel the opt-in diagnostics use.
    #[derive(Clone, Default)]
    struct LevelCapture(std::sync::Arc<std::sync::Mutex<Vec<tracing::Level>>>);

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for LevelCapture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            self.0.lock().unwrap().push(*event.metadata().level());
        }
    }

    fn capture_levels(run: impl FnOnce()) -> Vec<tracing::Level> {
        use tracing_subscriber::layer::SubscriberExt;
        let capture = LevelCapture::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        // Enable the gate for this thread only so the tests do not race on the
        // process-wide diagnostic flag.
        TEST_DELIVERY_ENABLED.with(|flag| flag.set(true));
        tracing::subscriber::with_default(subscriber, run);
        TEST_DELIVERY_ENABLED.with(|flag| flag.set(false));
        let levels = capture.0.lock().unwrap().clone();
        levels
    }

    #[test]
    fn normal_phase_diagnostics_do_not_use_warn() {
        let context = model_service_api::ProviderAttemptContext {
            logical_request_id: 7,
            send_ordinal: 1,
        };
        let levels = capture_levels(|| {
            ProviderPhase::attempt_event("http_transport_open", "start", context);
            ProviderPhase::attempt_event("http_transport_open", "opened", context);
            let mut phase = ProviderPhase::start_attempt("http_transport", context, false);
            phase.enabled = true;
            phase.finish("end");
            completed_tier("priority", Some(context));
            wire_facts(None, Some(&serde_json::json!({"model": "fixture"})), context, "http");
        });
        assert!(
            !levels.is_empty(),
            "diagnostics should still be emitted"
        );
        assert!(
            levels.iter().all(|level| *level == tracing::Level::INFO),
            "normal phase diagnostics must be INFO, got {levels:?}"
        );
    }

    #[test]
    fn failure_phase_diagnostics_stay_on_warn() {
        let context = model_service_api::ProviderAttemptContext {
            logical_request_id: 9,
            send_ordinal: 2,
        };
        let levels = capture_levels(|| {
            ProviderPhase::attempt_event("stream_terminal", "provider_failure", context);
            ProviderPhase::attempt_event("http_transport_open", "failed", context);
            let mut phase = ProviderPhase::start_attempt("http_transport", context, false);
            phase.enabled = true;
            phase.finish("timedOut");
            ProviderPhase::failure(
                "http_attempt",
                context,
                PhaseFailure::HttpRetryLimit,
                None,
            );
        });
        // `start_attempt` emits a routine `start` boundary (INFO) before the
        // failure paths run, so only the failure boundaries are expected on
        // WARN: two `attempt_event`s, the `timedOut` terminal, and `failure`.
        let warn_count = levels
            .iter()
            .filter(|level| **level == tracing::Level::WARN)
            .count();
        let info_count = levels
            .iter()
            .filter(|level| **level == tracing::Level::INFO)
            .count();
        assert_eq!(
            warn_count, 4,
            "failure boundaries must stay WARN, got {levels:?}"
        );
        assert_eq!(
            info_count, 1,
            "only the routine start boundary may be INFO, got {levels:?}"
        );
        assert_eq!(levels.len(), 5, "every failure event should be emitted");
    }
}

impl Drop for ProviderPhase {
    fn drop(&mut self) {
        self.emit(self.outcome);
    }
}

// A process-local monotonic clock shared by reader, mapper and turn markers.
fn delivery_clock_us() -> u64 {
    DELIVERY_ORIGIN.get_or_init(Instant::now).elapsed().as_micros().min(u64::MAX as u128) as u64
}

/// One stack-owned observation per existing response-pump attempt, not a ledger.
pub(crate) struct ResponseDeliveryTrace {
    enabled: bool,
    layer: &'static str,
    context: Option<model_service_api::ProviderAttemptContext>,
    span: tracing::Span,
    started_us: Option<u64>,
    send_started_us: Option<u64>,
    first_text_us: Option<u64>,
    last_text_us: Option<u64>,
    max_intertext_gap_us: Option<u64>,
    first_text_item_id: Option<String>,
    terminal_us: Option<u64>,
    output_tokens: Option<i64>,
    input_tokens: Option<i64>,
    cached_input_tokens: Option<i64>,
    reasoning_output_tokens: Option<i64>,
    text_bytes: u64,
    text_deltas: u64,
    send_count: u64,
    send_wait_us: u64,
    send_max_us: u64,
    send_in_flight: Option<Instant>,
}

impl ResponseDeliveryTrace {
    pub(crate) fn new(layer: &'static str, context: Option<model_service_api::ProviderAttemptContext>) -> Self {
        let enabled = gate_enabled();
        Self {
            enabled, layer, context, span: if enabled { tracing::Span::current() } else { tracing::Span::none() },
            started_us: enabled.then(delivery_clock_us),
            send_started_us: None,
            first_text_us: None, last_text_us: None, max_intertext_gap_us: None,
            first_text_item_id: None, terminal_us: None,
            output_tokens: None, input_tokens: None, cached_input_tokens: None,
            reasoning_output_tokens: None, text_bytes: 0, text_deltas: 0,
            send_count: 0, send_wait_us: 0, send_max_us: 0,
            send_in_flight: None,
        }
    }

    pub(crate) fn send_started(&mut self, instant: Instant) {
        if self.enabled {
            self.send_started_us = instant.checked_duration_since(*DELIVERY_ORIGIN.get_or_init(Instant::now))
                .map(|d| d.as_micros().min(u64::MAX as u128) as u64);
        }
    }

    pub(crate) fn observe(&mut self, event: &model_service_api::ResponseEvent) {
        if !self.enabled { return; }
        match event {
            model_service_api::ResponseEvent::OutputTextDelta { delta, item_id } if !delta.is_empty() => {
                if self.first_text_us.is_none() {
                    self.first_text_item_id = item_id.as_deref()
                        .filter(|id| !id.is_empty() && id.len() <= 512)
                        .map(str::to_owned);
                }
                self.observe_text_at(delivery_clock_us(), delta.len() as u64);
            }
            model_service_api::ResponseEvent::Completed { source_usage, .. } => {
                self.terminal_us = Some(delivery_clock_us());
                let integer = |count: &protocol::protocol::SourceTokenCount| match count {
                    protocol::protocol::SourceTokenCount::Integer { value } if *value >= 0 => Some(*value),
                    _ => None,
                };
                self.output_tokens = integer(&source_usage.output_tokens);
                self.input_tokens = integer(&source_usage.input_tokens);
                self.cached_input_tokens = integer(&source_usage.cached_input_tokens);
                self.reasoning_output_tokens = integer(&source_usage.reasoning_output_tokens);
            }
            _ => {}
        }
    }

    fn observe_text_at(&mut self, now_us: u64, bytes: u64) {
        self.first_text_us.get_or_insert(now_us);
        if let Some(previous) = self.last_text_us {
            let gap = now_us.saturating_sub(previous);
            self.max_intertext_gap_us = Some(self.max_intertext_gap_us.unwrap_or(0).max(gap));
        }
        self.last_text_us = Some(now_us);
        self.text_bytes = self.text_bytes.saturating_add(bytes);
        self.text_deltas = self.text_deltas.saturating_add(1);
    }

    // No span for zero/one delta. A zero span for multiple observations is valid
    // clock-resolution evidence, but cannot be used as a rate denominator.
    fn text_span_us(&self) -> Option<u64> {
        if self.text_deltas < 2 { return None; }
        self.last_text_us.zip(self.first_text_us).map(|(last, first)| last.saturating_sub(first))
    }

    // Wrap the existing timeout+send as a whole: failed/timed-out awaits count too.
    pub(crate) async fn send<T>(&mut self, future: impl std::future::Future<Output = T>) -> T {
        self.send_in_flight = self.enabled.then(Instant::now);
        if self.enabled { self.send_count = self.send_count.saturating_add(1); }
        let result = future.await;
        self.finish_send();
        result
    }

    fn finish_send(&mut self) {
        if let Some(started) = self.send_in_flight.take() {
            let elapsed = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
            self.send_wait_us = self.send_wait_us.saturating_add(elapsed);
            self.send_max_us = self.send_max_us.max(elapsed);
        }
    }
}

impl Drop for ResponseDeliveryTrace {
    fn drop(&mut self) {
        if !self.enabled { return; }
        self.finish_send();
        self.span.in_scope(|| tracing::info!(
            target: "codex_otel.trace_safe.phase",
            event = "response_delivery_summary", layer = self.layer,
            logical_request_id = self.context.map(|c| c.logical_request_id),
            send_ordinal = self.context.map(|c| c.send_ordinal),
            started_monotonic_us = self.started_us,
            send_started_monotonic_us = self.send_started_us,
            first_text_monotonic_us = self.first_text_us,
            last_text_monotonic_us = self.last_text_us,
            max_intertext_gap_us = self.max_intertext_gap_us,
            text_span_us = self.text_span_us(),
            first_text_item_id = self.first_text_item_id.as_deref(),
            terminal_monotonic_us = self.terminal_us,
            response_completed_observed = self.terminal_us.is_some(), output_tokens = self.output_tokens,
            input_tokens = self.input_tokens, cached_input_tokens = self.cached_input_tokens,
            reasoning_output_tokens = self.reasoning_output_tokens,
            text_bytes = self.text_bytes, text_deltas = self.text_deltas,
            channel_send_count = self.send_count,
            channel_send_await_total_us = self.send_wait_us,
            channel_send_await_max_us = self.send_max_us,
            "response delivery observation; send await includes scheduling"
        ));
    }
}

/// One marker at the first actual visible text enqueue in a sampling attempt.
pub fn trace_first_visible_text(thread_id: &impl std::fmt::Display, turn_id: &str, item_id: &str, first: &mut bool) {
    if !*first || !gate_enabled() { return; }
    emit_visible_text_marker(thread_id, turn_id, item_id, first);
}

fn emit_visible_text_marker(thread_id: &impl std::fmt::Display, turn_id: &str, item_id: &str, first: &mut bool) {
    if !*first { return; }
    *first = false;
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "response_first_visible_text_emit", thread_id = %thread_id, turn_id, item_id,
        monotonic_us = delivery_clock_us(),
        "first visible text submitted to session event delivery; not IPC or UI commit"
    );
}

/// Start marker for a subagent turn, which never crosses the app-server RPC
/// boundary and so never produces a `turn/start` phase event.
///
/// Shares `delivery_clock_us` with `response_first_visible_text_emit` so the two
/// can be subtracted without mixing clocks.
pub fn trace_subagent_turn_start(thread_id: &impl std::fmt::Display, turn_id: &str) {
    if !gate_enabled() { return; }
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "subagent_turn_start_emit", thread_id = %thread_id, turn_id,
        monotonic_us = delivery_clock_us(),
        "subagent turn start marker; not an RPC turn/start"
    );
}

pub fn trace_first_visible_item(
    thread_id: &impl std::fmt::Display, turn_id: &str,
    item: &protocol::items::TurnItem, first: &mut bool,
) {
    if !*first || !gate_enabled() { return; }
    if let Some(id) = visible_text_item_id(item) {
        trace_first_visible_text(thread_id, turn_id, id, first);
    }
}

fn visible_text_item_id(item: &protocol::items::TurnItem) -> Option<&str> {
    match item {
        protocol::items::TurnItem::AgentMessage(item) if item.content.iter().any(|content| matches!(
            content, protocol::items::AgentMessageContent::Text { text } if !text.is_empty()
        )) => Some(&item.id),
        protocol::items::TurnItem::Plan(item) if !item.text.is_empty() => Some(&item.id),
        _ => None,
    }
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    use model_service_api::ResponseEvent;
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone)]
    struct Capture(std::sync::Arc<std::sync::Mutex<Vec<std::collections::BTreeMap<String, String>>>>);
    struct Fields(std::collections::BTreeMap<String, String>);
    impl tracing::field::Visit for Fields {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.insert(field.name().to_string(), format!("{value:?}"));
        }
    }
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
            let mut fields = Fields(Default::default());
            event.record(&mut fields);
            self.0.lock().unwrap().push(fields.0);
        }
    }

    fn enabled_trace() -> ResponseDeliveryTrace {
        let mut trace = ResponseDeliveryTrace::new("fixture", Some(model_service_api::ProviderAttemptContext {
            logical_request_id: 17, send_ordinal: 2,
        }));
        // Do not toggle the process-wide installed diagnostic flag in parallel tests.
        trace.enabled = true;
        trace.started_us = Some(delivery_clock_us());
        trace
    }

    #[test]
    fn delivery_diagnostics_text_span_and_gaps_are_request_local() {
        let mut trace = enabled_trace();
        assert_eq!(trace.text_span_us(), None);
        assert_eq!(trace.max_intertext_gap_us, None);
        trace.observe_text_at(100, 3);
        assert_eq!(trace.text_span_us(), None);
        assert_eq!(trace.max_intertext_gap_us, None);
        trace.observe(&ResponseEvent::OutputTextDelta { delta: String::new(), item_id: None });
        assert_eq!(trace.last_text_us, Some(100));
        trace.observe_text_at(450, 5);
        trace.observe_text_at(500, 1);
        assert_eq!(trace.text_span_us(), Some(400));
        assert_eq!(trace.max_intertext_gap_us, Some(350));
        assert_eq!((trace.text_bytes, trace.text_deltas), (9, 3));
        let other = enabled_trace();
        assert_eq!(other.last_text_us, None);
        assert_eq!(other.text_span_us(), None);
    }

    #[test]
    fn delivery_diagnostics_only_nonempty_text_counts_not_created() {
        let mut trace = enabled_trace();
        trace.observe(&ResponseEvent::Created {});
        trace.observe(&ResponseEvent::OutputTextDelta { delta: String::new(), item_id: None });
        assert!(trace.first_text_us.is_none());
        trace.observe(&ResponseEvent::OutputTextDelta { delta: "你".into(), item_id: Some("item-17".into()) });
        let first = trace.first_text_us;
        trace.observe(&ResponseEvent::OutputTextDelta { delta: "hello".into(), item_id: Some("later-item".into()) });
        assert_eq!(trace.first_text_us, first);
        assert_eq!((trace.text_bytes, trace.text_deltas), (8, 2));
        assert_eq!(trace.first_text_item_id.as_deref(), Some("item-17"));
        assert!(trace.terminal_us.is_none());
        assert!(trace.output_tokens.is_none());
        assert_eq!(trace.context.unwrap().send_ordinal, 2);
    }

    #[test]
    fn delivery_diagnostics_first_identity_is_atomic_bounded_and_never_backfilled() {
        for first_id in [None, Some(String::new()), Some("x".repeat(513)), Some("你".repeat(171))] {
            let mut trace = enabled_trace();
            trace.observe(&ResponseEvent::OutputTextDelta {
                delta: String::new(), item_id: Some("empty-delta-id".into()),
            });
            trace.observe(&ResponseEvent::Created {});
            assert!(trace.first_text_us.is_none());
            assert!(trace.first_text_item_id.is_none());
            trace.observe(&ResponseEvent::OutputTextDelta { delta: "你".into(), item_id: first_id });
            let first = trace.first_text_us;
            trace.observe(&ResponseEvent::OutputTextDelta {
                delta: "later".into(), item_id: Some("must-not-backfill".into()),
            });
            assert!(trace.first_text_item_id.is_none());
            assert_eq!(trace.first_text_us, first);
            assert_eq!((trace.text_bytes, trace.text_deltas), (8, 2));
        }
        let mut trace = enabled_trace();
        let bounded = "x".repeat(512);
        trace.observe(&ResponseEvent::OutputTextDelta {
            delta: "first".into(), item_id: Some(bounded.clone()),
        });
        trace.observe(&ResponseEvent::OutputTextDelta {
            delta: "second item".into(), item_id: Some("other".into()),
        });
        assert_eq!(trace.first_text_item_id, Some(bounded));
    }

    #[test]
    fn delivery_diagnostics_terminal_uses_source_output_not_estimated_bytes() {
        let mut trace = enabled_trace();
        trace.observe(&ResponseEvent::Completed {
            response_id: "r".into(), token_usage: None,
            source_usage: protocol::protocol::SourceTokenUsage::default(),
            end_turn: None,
        });
        assert!(trace.terminal_us.is_some());
        assert!(trace.first_text_us.is_none());
        assert!(trace.output_tokens.is_none());
        trace.observe(&ResponseEvent::Completed {
            response_id: "r".into(), token_usage: None,
            source_usage: protocol::protocol::SourceTokenUsage {
                output_tokens: protocol::protocol::SourceTokenCount::Integer { value: 41 },
                ..Default::default()
            },
            end_turn: None,
        });
        assert_eq!(trace.output_tokens, Some(41));
        trace.observe(&ResponseEvent::Completed {
            response_id: "r".into(), token_usage: None,
            source_usage: protocol::protocol::SourceTokenUsage {
                input_tokens: protocol::protocol::SourceTokenCount::Integer { value: -1 },
                cached_input_tokens: protocol::protocol::SourceTokenCount::Invalid,
                reasoning_output_tokens: protocol::protocol::SourceTokenCount::Integer { value: -2 },
                ..Default::default()
            },
            end_turn: None,
        });
        assert!(trace.input_tokens.is_none());
        assert!(trace.cached_input_tokens.is_none());
        assert!(trace.reasoning_output_tokens.is_none());
    }

    #[tokio::test]
    async fn delivery_diagnostics_full_channel_wait_and_timeout_preserve_result() {
        let mut trace = enabled_trace();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tx.send(1).await.unwrap();
        let release = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            assert_eq!(rx.recv().await, Some(1));
            assert_eq!(rx.recv().await, Some(2));
        });
        trace.send(tx.send(2)).await.unwrap();
        release.await.unwrap();
        assert_eq!(trace.send_count, 1);
        assert!(trace.send_max_us >= 20_000);
        assert_eq!(trace.send_max_us, trace.send_wait_us);
        let result = trace.send(tokio::time::timeout(
            std::time::Duration::from_millis(5), std::future::pending::<()>(),
        )).await;
        assert!(result.is_err());
        assert_eq!(trace.send_count, 2);
        assert!(trace.send_wait_us >= trace.send_max_us);
        assert!(trace.terminal_us.is_none());
    }

    #[tokio::test]
    async fn delivery_diagnostics_disabled_does_not_collect_or_change_send() {
        let mut trace = enabled_trace();
        trace.enabled = false;
        trace.first_text_us = None;
        trace.observe(&ResponseEvent::OutputTextDelta { delta: "not logged".into(), item_id: Some("not retained".into()) });
        assert_eq!(trace.send(std::future::ready(23)).await, 23);
        assert_eq!(trace.text_bytes, 0);
        assert_eq!(trace.send_count, 0);
        assert!(trace.first_text_us.is_none());
    }

    #[test]
    fn delivery_diagnostics_drop_emits_once_with_missing_not_zero_and_retry_identity() {
        let capture = Capture(Default::default());
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        tracing::subscriber::with_default(subscriber, || {
            let trace = enabled_trace();
            drop(trace);
        });
        let events = capture.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        let fields = &events[0];
        assert_eq!(fields["send_ordinal"], "2");
        assert_eq!(fields["logical_request_id"], "17");
        assert!(!fields.contains_key("first_text_monotonic_us"));
        assert!(!fields.contains_key("terminal_monotonic_us"));
        assert!(!fields.contains_key("output_tokens"));
        assert_eq!(fields["response_completed_observed"], "false");
    }

    #[test]
    fn delivery_diagnostics_cancel_entire_pump_counts_inflight_and_summarizes_once() {
        use std::future::Future;
        let capture = Capture(Default::default());
        tracing::subscriber::with_default(tracing_subscriber::registry().with(capture.clone()), || {
            let mut future = Box::pin(async {
                let mut trace = enabled_trace();
                trace.send(std::future::pending::<()>()).await;
            });
            let waker = futures::task::noop_waker();
            let mut context = std::task::Context::from_waker(&waker);
            assert!(future.as_mut().poll(&mut context).is_pending());
            std::thread::sleep(std::time::Duration::from_millis(5));
            drop(future);
        });
        let events = capture.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["channel_send_count"], "1");
        assert!(events[0]["channel_send_await_total_us"].parse::<u64>().unwrap() >= 4000);
        assert_eq!(events[0]["channel_send_await_total_us"], events[0]["channel_send_await_max_us"]);
        assert!(!events[0].contains_key("terminal_monotonic_us"));
    }

    #[test]
    fn delivery_diagnostics_seeded_and_completed_only_items_need_no_delta_and_mark_once() {
        use protocol::items::{AgentMessageContent, AgentMessageItem, TurnItem};
        let item = TurnItem::AgentMessage(AgentMessageItem {
            id: "display-item".into(),
            content: vec![AgentMessageContent::Text { text: "seeded or final-only".into() }],
            phase: None, memory_citation: None,
        });
        let capture = Capture(Default::default());
        tracing::subscriber::with_default(tracing_subscriber::registry().with(capture.clone()), || {
            let mut first = true;
            let id = visible_text_item_id(&item).unwrap();
            emit_visible_text_marker(&"thread", "turn", id, &mut first);
            // A completed item after a seeded started item cannot mark a second time.
            emit_visible_text_marker(&"thread", "turn", id, &mut first);
            assert!(!first);
            let mut final_only = true;
            emit_visible_text_marker(&"thread", "another-turn", id, &mut final_only);
            assert!(!final_only);
        });
        let events = capture.0.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| !format!("{event:?}").contains("seeded or final-only")));
    }
}

#[cfg(test)]
mod gate_split_tests {
    //! The provider-phase gate (expensive) and the performance-timings gate
    //! (cheap clock laps) must be independent. These tests drive the two
    //! thread-local test switches through all four combinations.
    use super::*;
    use std::sync::Arc;
    use std::sync::Mutex;
    use tracing_subscriber::layer::SubscriberExt;

    /// Sets both per-thread test gates for the duration of a scope and restores
    /// the previous values on drop.
    struct Gates {
        prev_provider: bool,
        prev_timings: bool,
    }
    impl Gates {
        fn set(provider: bool, timings: bool) -> Self {
            let prev_provider =
                TEST_DELIVERY_ENABLED.with(|flag| flag.replace(provider));
            let prev_timings = set_performance_timings_for_test(timings);
            Self {
                prev_provider,
                prev_timings,
            }
        }
    }
    impl Drop for Gates {
        fn drop(&mut self) {
            TEST_DELIVERY_ENABLED.with(|flag| flag.set(self.prev_provider));
            set_performance_timings_for_test(self.prev_timings);
        }
    }

    #[derive(Clone, Default)]
    struct TargetCapture(Arc<Mutex<Vec<String>>>);
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for TargetCapture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            self.0.lock().unwrap().push(event.metadata().target().to_string());
        }
    }

    fn capture(run: impl FnOnce()) -> Vec<String> {
        let capture = TargetCapture::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        tracing::subscriber::with_default(subscriber, run);
        let targets = capture.0.lock().unwrap().clone();
        targets
    }

    fn provider_events(targets: &[String]) -> usize {
        targets
            .iter()
            .filter(|target| target.starts_with("codex_otel.trace_safe.phase"))
            .count()
    }

    fn timing_events(targets: &[String]) -> usize {
        targets
            .iter()
            .filter(|target| target.as_str() == "app_server.performance")
            .count()
    }

    /// A representative cheap-timings emitter: every timing bucket in the
    /// workspace reads its clock and emits its INFO event only when
    /// [`performance_timings_enabled`] is true, under `app_server.performance`.
    /// This mirrors the real `turn_start_phases` / `thread_read_completed` sites.
    fn emit_cheap_timing_bucket() {
        let enabled = performance_timings_enabled();
        let lap = enabled.then(Instant::now);
        if lap.is_some() {
            tracing::info!(
                target: "app_server.performance",
                event = "cheap_timing_bucket",
                elapsed_ms = lap.map(|l| l.elapsed().as_secs_f64() * 1_000.0),
                "representative cheap timing bucket"
            );
        }
    }

    #[test]
    fn provider_gate_controls_provider_events_independently_of_timings() {
        // provider off / timings off -> no provider events.
        {
            let _gates = Gates::set(false, false);
            let targets = capture(|| {
                wire_facts(
                    None,
                    Some(&serde_json::json!({"model": "fixture"})),
                    model_service_api::ProviderAttemptContext {
                        logical_request_id: 1,
                        send_ordinal: 1,
                    },
                    "http",
                );
            });
            assert_eq!(provider_events(&targets), 0, "provider off must stay silent");
        }
        // provider off / timings on -> still no provider events.
        {
            let _gates = Gates::set(false, true);
            let targets = capture(|| {
                wire_facts(
                    None,
                    Some(&serde_json::json!({"model": "fixture"})),
                    model_service_api::ProviderAttemptContext {
                        logical_request_id: 2,
                        send_ordinal: 1,
                    },
                    "http",
                );
            });
            assert_eq!(
                provider_events(&targets),
                0,
                "timings must not turn on provider events"
            );
        }
        // provider on / timings off -> provider events present.
        {
            let _gates = Gates::set(true, false);
            let targets = capture(|| {
                wire_facts(
                    None,
                    Some(&serde_json::json!({"model": "fixture"})),
                    model_service_api::ProviderAttemptContext {
                        logical_request_id: 3,
                        send_ordinal: 1,
                    },
                    "http",
                );
            });
            assert!(
                provider_events(&targets) > 0,
                "provider on must emit provider events"
            );
        }
    }

    #[test]
    fn timings_gate_emits_cheap_events_even_when_provider_gate_is_off() {
        // This is the core value of the split: the cheap clock-lap event must
        // fire while the expensive provider diagnostics stay silent.
        // provider off / timings on -> cheap timing event emitted.
        {
            let _gates = Gates::set(false, true);
            let targets = capture(emit_cheap_timing_bucket);
            assert_eq!(
                timing_events(&targets),
                1,
                "provider off + timings on must still emit the cheap timing event"
            );
            assert_eq!(
                provider_events(&targets),
                0,
                "the provider gate must stay silent in this combination"
            );
        }
        // provider on / timings off -> cheap timing event suppressed.
        {
            let _gates = Gates::set(true, false);
            let targets = capture(emit_cheap_timing_bucket);
            assert_eq!(
                timing_events(&targets),
                0,
                "timings off must suppress the cheap timing event regardless of provider"
            );
        }
        // provider off / timings off -> nothing at all.
        {
            let _gates = Gates::set(false, false);
            let targets = capture(emit_cheap_timing_bucket);
            assert_eq!(timing_events(&targets), 0);
            assert_eq!(provider_events(&targets), 0);
        }
    }

    #[test]
    fn timings_gate_reports_enabled_independently_of_provider_gate() {
        // The cheap-timings predicate must follow only its own flag.
        for (provider, timings, expected) in [
            (false, false, false),
            (false, true, true),
            (true, false, false),
            (true, true, true),
        ] {
            let _gates = Gates::set(provider, timings);
            assert_eq!(
                performance_timings_enabled(),
                expected,
                "provider={provider} timings={timings}"
            );
        }
    }

    #[test]
    fn provider_phase_enabled_ignores_the_timings_gate() {
        // `ProviderPhase::enabled()` must keep following only the provider gate.
        for (provider, timings, expected) in [
            (false, false, false),
            (false, true, false),
            (true, false, true),
            (true, true, true),
        ] {
            let _gates = Gates::set(provider, timings);
            assert_eq!(
                ProviderPhase::enabled(),
                expected,
                "provider={provider} timings={timings}"
            );
        }
    }
}
