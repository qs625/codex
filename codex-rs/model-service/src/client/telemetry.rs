use super::*;
use feedback_api::emit_feedback_auth_recovery_tags;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
/// Handles a 401 response by optionally refreshing ChatGPT tokens once.
///
/// When refresh succeeds, the caller should retry the API call; otherwise
/// the mapped `ProtocolErr` is returned to the caller.
#[derive(Clone, Copy, Debug)]
pub(super) struct UnauthorizedRecoveryExecution {
    pub(super) mode: &'static str,
    pub(super) phase: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PendingUnauthorizedRetry {
    pub(super) retry_after_unauthorized: bool,
    pub(super) recovery_mode: Option<&'static str>,
    pub(super) recovery_phase: Option<&'static str>,
}

impl PendingUnauthorizedRetry {
    pub(super) fn from_recovery(recovery: UnauthorizedRecoveryExecution) -> Self {
        Self {
            retry_after_unauthorized: true,
            recovery_mode: Some(recovery.mode),
            recovery_phase: Some(recovery.phase),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AuthRequestTelemetryContext {
    pub(super) auth_mode: Option<&'static str>,
    pub(super) auth_header_attached: bool,
    pub(super) auth_header_name: Option<&'static str>,
    pub(super) retry_after_unauthorized: bool,
    pub(super) recovery_mode: Option<&'static str>,
    pub(super) recovery_phase: Option<&'static str>,
}

impl AuthRequestTelemetryContext {
    pub(super) fn new(
        auth_mode: Option<AuthMode>,
        api_auth: &dyn AuthProvider,
        retry: PendingUnauthorizedRetry,
    ) -> Self {
        let auth_telemetry = auth_header_telemetry(api_auth);
        Self {
            auth_mode: auth_mode.map(|mode| match mode {
                AuthMode::ApiKey => "ApiKey",
                AuthMode::Chatgpt | AuthMode::ChatgptAuthTokens | AuthMode::AgentIdentity => {
                    "Chatgpt"
                }
            }),
            auth_header_attached: auth_telemetry.attached,
            auth_header_name: auth_telemetry.name,
            retry_after_unauthorized: retry.retry_after_unauthorized,
            recovery_mode: retry.recovery_mode,
            recovery_phase: retry.recovery_phase,
        }
    }
}

pub(super) async fn handle_unauthorized(
    transport: TransportError,
    auth_recovery: &mut Option<Box<dyn ModelProviderUnauthorizedRecovery>>,
    session_telemetry: &SharedSessionTelemetry,
) -> Result<UnauthorizedRecoveryExecution> {
    let debug = extract_response_debug_context(&transport);
    if let Some(recovery) = auth_recovery
        && recovery.has_next()
    {
        let mode = recovery.mode_name();
        let phase = recovery.step_name();
        return match recovery.next().await {
            Ok(step_result) => {
                session_telemetry.record_auth_recovery(
                    mode,
                    phase,
                    "recovery_succeeded",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                    /*recovery_reason*/ None,
                    step_result.auth_state_changed(),
                );
                emit_feedback_auth_recovery_tags(
                    mode,
                    phase,
                    "recovery_succeeded",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                );
                Ok(UnauthorizedRecoveryExecution { mode, phase })
            }
            Err(ModelProviderAuthRecoveryError::Permanent(failed)) => {
                session_telemetry.record_auth_recovery(
                    mode,
                    phase,
                    "recovery_failed_permanent",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                    /*recovery_reason*/ None,
                    /*auth_state_changed*/ None,
                );
                emit_feedback_auth_recovery_tags(
                    mode,
                    phase,
                    "recovery_failed_permanent",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                );
                Err(ProtocolErr::RefreshTokenFailed(failed))
            }
            Err(ModelProviderAuthRecoveryError::Transient(other)) => {
                session_telemetry.record_auth_recovery(
                    mode,
                    phase,
                    "recovery_failed_transient",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                    /*recovery_reason*/ None,
                    /*auth_state_changed*/ None,
                );
                emit_feedback_auth_recovery_tags(
                    mode,
                    phase,
                    "recovery_failed_transient",
                    debug.request_id.as_deref(),
                    debug.cf_ray.as_deref(),
                    debug.auth_error.as_deref(),
                    debug.auth_error_code.as_deref(),
                );
                Err(ProtocolErr::Io(other))
            }
        };
    }

    let (mode, phase, recovery_reason) = match auth_recovery.as_ref() {
        Some(recovery) => (
            recovery.mode_name(),
            recovery.step_name(),
            Some(recovery.unavailable_reason()),
        ),
        None => ("none", "none", Some("auth_manager_missing")),
    };
    session_telemetry.record_auth_recovery(
        mode,
        phase,
        "recovery_not_run",
        debug.request_id.as_deref(),
        debug.cf_ray.as_deref(),
        debug.auth_error.as_deref(),
        debug.auth_error_code.as_deref(),
        recovery_reason,
        /*auth_state_changed*/ None,
    );
    emit_feedback_auth_recovery_tags(
        mode,
        phase,
        "recovery_not_run",
        debug.request_id.as_deref(),
        debug.cf_ray.as_deref(),
        debug.auth_error.as_deref(),
        debug.auth_error_code.as_deref(),
    );

    Err(map_api_error(ApiError::Transport(transport)))
}

pub(super) fn api_error_http_status(error: &ApiError) -> Option<u16> {
    match error {
        ApiError::Transport(TransportError::Http { status, .. }) => Some(status.as_u16()),
        _ => None,
    }
}

pub(super) struct ApiTelemetry {
    session_telemetry: SharedSessionTelemetry,
    auth_context: AuthRequestTelemetryContext,
    request_route_telemetry: RequestRouteTelemetry,
    auth_env_telemetry: AuthEnvTelemetry,
    last_http_attempt_finished: Mutex<Option<Instant>>,
    logical_request: Option<Arc<StdMutex<LogicalRequestState>>>,
    prepared_http_attempt: Mutex<Option<model_service_api::ProviderAttemptContext>>,
    usage_invocation: Option<Arc<dyn model_service_api::ModelUsageInvocation>>,
    http_attempts: Mutex<HashMap<u64, (
        model_service_api::ProviderAttemptContext,
        Instant,
        Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    )>>,
    latest_http_attempt: Mutex<Option<(
        ProviderAttemptTiming,
        Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    )>>,
    request_retry_observer: Mutex<Option<model_service_api::SharedRequestRetryObserver>>,
}

impl ApiTelemetry {
    pub(super) fn new(
        session_telemetry: SharedSessionTelemetry,
        auth_context: AuthRequestTelemetryContext,
        request_route_telemetry: RequestRouteTelemetry,
        auth_env_telemetry: AuthEnvTelemetry,
        logical_request: Option<Arc<StdMutex<LogicalRequestState>>>,
        usage_invocation: Option<Arc<dyn model_service_api::ModelUsageInvocation>>,
    ) -> Self {
        Self {
            session_telemetry,
            auth_context,
            request_route_telemetry,
            auth_env_telemetry,
            last_http_attempt_finished: Mutex::new(None),
            logical_request,
            usage_invocation,
            prepared_http_attempt: Mutex::new(None),
            http_attempts: Mutex::new(HashMap::new()),
            latest_http_attempt: Mutex::new(None),
            request_retry_observer: Mutex::new(None),
        }
    }

    pub(super) fn with_request_retry_observer(
        self,
        observer: Option<model_service_api::SharedRequestRetryObserver>,
    ) -> Self {
        let mut slot = self
            .request_retry_observer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = observer;
        drop(slot);
        self
    }

    pub(super) fn latest_http_attempt_context(&self) -> Option<ProviderAttemptTiming> {
        let guard = self
            .latest_http_attempt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.as_ref().map(|(timing, _)| *timing)
    }

    pub(super) fn latest_http_usage_attempt(
        &self,
    ) -> Option<Arc<dyn model_service_api::ModelUsageAttempt>> {
        let guard = self
            .latest_http_attempt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.as_ref().and_then(|(_, usage)| usage.clone())
    }

    fn next_attempt_context(&self) -> Option<model_service_api::ProviderAttemptContext> {
        let state = self.logical_request.as_ref()?;
        let mut state = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = state.id.unwrap_or_else(|| {
            let id = super::turn_session::next_logical_request_id();
            state.id = Some(id);
            id
        });
        state.next_send_ordinal = state.next_send_ordinal.saturating_add(1);
        Some(model_service_api::ProviderAttemptContext {
            logical_request_id: id,
            send_ordinal: state.next_send_ordinal,
        })
    }

    fn emit_terminal(context: model_service_api::ProviderAttemptContext, outcome: &'static str) {
        crate::ProviderPhase::attempt_event("stream_terminal", outcome, context);
        tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_terminal", logical_request_id = context.logical_request_id, send_ordinal = context.send_ordinal, outcome);
    }
}

fn emit_body_size_facts(
    logical_request_id: u64,
    send_ordinal: u64,
    facts: &transport_client_types::BodySizeFacts,
) {
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "provider_body_size",
        logical_request_id,
        send_ordinal,
        body_bytes = facts.body_bytes,
        wire_bytes = facts.wire_bytes,
        instructions_bytes = facts.instructions_bytes,
        tools_bytes = facts.tools_bytes,
        input_bytes = facts.input_bytes,
        input_items = facts.input_items,
    );
}

impl RequestTelemetry for ApiTelemetry {
    fn on_request_send_started(&self, attempt: u64) {
        let context = self
            .prepared_http_attempt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .or_else(|| self.next_attempt_context());
        let Some(context) = context else {
            return;
        };
        let usage = self.usage_invocation.as_ref().map(|invocation| {
            invocation.begin_attempt(context, model_service_api::ModelUsageTransport::Http)
        });
        let mut attempts = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        attempts.insert(attempt, (context, Instant::now(), usage));
    }

    fn on_request_transport_invoked(&self, attempt: u64, request: &transport_client_types::Request) {
        let context = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&attempt)
            .map(|(context, _, _)| *context);
        if let Some(context) = context {
            crate::ProviderPhase::attempt_event("http_transport", "invoked", context);
            crate::phase_trace::http_wire_facts(request, context);
        }
        let usage = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&attempt)
            .and_then(|(_, _, usage)| usage.clone());
        if let Some(usage) = usage {
            usage.possible_send();
            usage.send_started();
        }
    }

    fn attach_body_size_probe(&self, attempt: u64, request: &mut transport_client_types::Request) {
        if !crate::ProviderPhase::enabled() {
            return;
        }
        let context = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&attempt)
            .map(|(context, _, _)| *context);
        let Some(context) = context else {
            return;
        };
        let logical_request_id = context.logical_request_id;
        let send_ordinal = context.send_ordinal;
        request.body_size_probe = transport_client_types::BodySizeProbe::new(std::sync::Arc::new(
            move |facts: &transport_client_types::BodySizeFacts| {
                emit_body_size_facts(logical_request_id, send_ordinal, facts);
            },
        ));
    }

    fn on_retry_scheduled(
        &self,
        retry_ordinal: u64,
        delay: Duration,
        error: &TransportError,
    ) {
        let slot = self
            .request_retry_observer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let observer = slot.clone();
        drop(slot);
        if let Some(observer) = observer {
            observer.on_request_retry_scheduled(retry_ordinal, delay, error);
        }
    }

    fn on_request(
        &self,
        attempt: u64,
        status: Option<HttpStatusCode>,
        error: Option<&TransportError>,
        duration: Duration,
    ) {
        // This callback sits immediately around each transport send, including
        // hidden retry-policy attempts.  Keep the trace-safe boundary numeric
        // and fixed-enum only; error payloads remain in the legacy telemetry.
        let completed_at = Instant::now();
        let observed = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&attempt);
        let usage_attempt = observed.as_ref().and_then(|(_, _, usage)| usage.clone());
        if let (Some(usage), Some(error)) = (usage_attempt.as_ref(), error) {
            if matches!(error, TransportError::Build(_)) {
                usage.no_send();
            } else {
                usage.missing_terminal();
            }
        }
        let attempt_timing = observed.map(|(context, send_started, _)| ProviderAttemptTiming {
                    context,
                    send_started,
                    transport_ready: completed_at,
                    transport: "http",
        });
        let started_at = attempt_timing
            .map(|timing| timing.send_started)
            .unwrap_or_else(|| completed_at.checked_sub(duration).unwrap_or(completed_at));
        let observed_retry_gap_ms = {
            let mut last = self
                .last_http_attempt_finished
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            last.replace(completed_at)
                .map(|previous| {
                    started_at.saturating_duration_since(previous).as_millis() as u64
                })
                .unwrap_or(0)
        };
        if let Some(timing) = attempt_timing {
            if let Some(error) = error {
                let (class, status) = crate::phase_trace::PhaseFailure::http(error);
                crate::ProviderPhase::failure("http_attempt", timing.context, class, status);
            }
            if error.is_none() {
                let mut latest = self
                    .latest_http_attempt
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *latest = Some((timing, usage_attempt));
                drop(latest);
            }
            tracing::trace!(target: "codex_otel.trace_safe", event = "provider_attempt_send", transport = "http", logical_request_id = timing.context.logical_request_id, send_ordinal = timing.context.send_ordinal, request_wait_ms = duration.as_millis() as u64, observed_retry_gap_ms, outcome = if error.is_some() { "provider_failure" } else { "sent" });
            if error.is_some() {
                Self::emit_terminal(timing.context, "provider_failure");
            }
        }
        let error_message = error.map(telemetry_transport_error_message);
        let status = status.map(|s| s.as_u16());
        let debug = error
            .map(extract_response_debug_context)
            .unwrap_or_default();
        self.session_telemetry.record_api_request(
            attempt,
            status,
            error_message.as_deref(),
            duration,
            self.auth_context.auth_header_attached,
            self.auth_context.auth_header_name,
            self.auth_context.retry_after_unauthorized,
            self.auth_context.recovery_mode,
            self.auth_context.recovery_phase,
            self.request_route_telemetry.endpoint,
            debug.request_id.as_deref(),
            debug.cf_ray.as_deref(),
            debug.auth_error.as_deref(),
            debug.auth_error_code.as_deref(),
        );
        emit_feedback_request_tags_with_auth_env(
            &FeedbackRequestTags {
                endpoint: self.request_route_telemetry.endpoint,
                auth_header_attached: self.auth_context.auth_header_attached,
                auth_header_name: self.auth_context.auth_header_name,
                auth_mode: self.auth_context.auth_mode,
                auth_retry_after_unauthorized: Some(self.auth_context.retry_after_unauthorized),
                auth_recovery_mode: self.auth_context.recovery_mode,
                auth_recovery_phase: self.auth_context.recovery_phase,
                auth_connection_reused: None,
                auth_request_id: debug.request_id.as_deref(),
                auth_cf_ray: debug.cf_ray.as_deref(),
                auth_error: debug.auth_error.as_deref(),
                auth_error_code: debug.auth_error_code.as_deref(),
                auth_recovery_followup_success: self
                    .auth_context
                    .retry_after_unauthorized
                    .then_some(error.is_none()),
                auth_recovery_followup_status: self
                    .auth_context
                    .retry_after_unauthorized
                    .then_some(status)
                    .flatten(),
            },
            &self.auth_env_telemetry.to_otel_metadata(),
        );
    }

    fn on_request_cancelled(&self, attempt: u64, duration: Duration) {
        let observed = self
            .http_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&attempt);
        let Some((context, _, usage_attempt)) = observed else {
            return;
        };
        if let Some(usage) = usage_attempt.as_ref() {
            usage.missing_terminal();
        }
        Self::emit_terminal(context, "caller_cancelled");
        tracing::trace!(
            target: "codex_otel.trace_safe",
            event = "provider_attempt_send",
            transport = "http",
            logical_request_id = context.logical_request_id,
            send_ordinal = context.send_ordinal,
            request_wait_ms = duration.as_millis() as u64,
            outcome = "caller_cancelled",
        );
    }

    fn on_request_serialize(&self, duration: Duration, succeeded: bool) {
        let Some(context) = self.next_attempt_context() else {
            return;
        };
        tracing::trace!(target: "codex_otel.trace_safe", event = "provider_request_serialize", logical_request_id = context.logical_request_id, send_ordinal = context.send_ordinal, serialize_ms = duration.as_millis() as u64, outcome = if succeeded { "succeeded" } else { "failed" });
        if succeeded {
            let mut prepared = self
                .prepared_http_attempt
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *prepared = Some(context);
            drop(prepared);
        } else {
            Self::emit_terminal(context, "provider_failure");
        }
    }
}

impl SseTelemetry for ApiTelemetry {
    fn provider_attempt_context(&self) -> Option<model_service_api::ProviderAttemptContext> {
        self.latest_http_attempt_context().map(|timing| timing.context)
    }
    fn usage_attempt(&self) -> Option<Arc<dyn model_service_api::ModelUsageAttempt>> {
        self.latest_http_usage_attempt()
    }
    fn on_sse_poll(&self, event: Option<&SseEventTelemetry>, duration: Duration) {
        self.session_telemetry.log_sse_event(event, duration);
    }
}

impl WebsocketTelemetry for ApiTelemetry {
    fn on_ws_request(
        &self,
        context: model_service_api::ProviderAttemptContext,
        duration: Duration,
        error: Option<&ApiError>,
        connection_reused: bool,
    ) {
        tracing::trace!(
            target: "codex_otel.trace_safe",
            event = "provider_attempt_send",
            transport = "websocket",
            logical_request_id = context.logical_request_id,
            send_ordinal = context.send_ordinal,
            connection_reused,
            outcome = if error.is_some() { "provider_failure" } else { "sent" },
            send_wait_ms = duration.as_millis() as u64,
        );
        if error.is_some() {
            Self::emit_terminal(context, "provider_failure");
        }
        let error_message = error.map(telemetry_api_error_message);
        let status = error.and_then(api_error_http_status);
        let debug = error
            .map(extract_response_debug_context_from_api_error)
            .unwrap_or_default();
        self.session_telemetry.record_websocket_request(
            duration,
            error_message.as_deref(),
            connection_reused,
        );
        emit_feedback_request_tags_with_auth_env(
            &FeedbackRequestTags {
                endpoint: self.request_route_telemetry.endpoint,
                auth_header_attached: self.auth_context.auth_header_attached,
                auth_header_name: self.auth_context.auth_header_name,
                auth_mode: self.auth_context.auth_mode,
                auth_retry_after_unauthorized: Some(self.auth_context.retry_after_unauthorized),
                auth_recovery_mode: self.auth_context.recovery_mode,
                auth_recovery_phase: self.auth_context.recovery_phase,
                auth_connection_reused: Some(connection_reused),
                auth_request_id: debug.request_id.as_deref(),
                auth_cf_ray: debug.cf_ray.as_deref(),
                auth_error: debug.auth_error.as_deref(),
                auth_error_code: debug.auth_error_code.as_deref(),
                auth_recovery_followup_success: self
                    .auth_context
                    .retry_after_unauthorized
                    .then_some(error.is_none()),
                auth_recovery_followup_status: self
                    .auth_context
                    .retry_after_unauthorized
                    .then_some(status)
                    .flatten(),
            },
            &self.auth_env_telemetry.to_otel_metadata(),
        );
    }

    fn on_ws_event(&self, event: Option<&WebsocketEventTelemetry>, duration: Duration) {
        self.session_telemetry
            .record_websocket_event(event, duration);
    }
}

#[cfg(test)]
mod body_size_tests {
    use super::emit_body_size_facts;
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone, Default)]
    struct Capture(
        std::sync::Arc<std::sync::Mutex<Vec<std::collections::BTreeMap<String, String>>>>,
    );

    struct Fields(std::collections::BTreeMap<String, String>);

    impl tracing::field::Visit for Fields {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.insert(field.name().to_string(), format!("{value:?}"));
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut fields = Fields(Default::default());
            event.record(&mut fields);
            self.0.lock().unwrap().push(fields.0);
        }
    }

    #[test]
    fn body_size_event_carries_counts_only_and_no_payload() {
        let capture = Capture::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        tracing::subscriber::with_default(subscriber, || {
            emit_body_size_facts(
                42,
                3,
                &transport_client_types::BodySizeFacts {
                    body_bytes: 1606,
                    wire_bytes: 1606,
                    instructions_bytes: Some(1242),
                    tools_bytes: Some(67),
                    input_bytes: Some(168),
                    input_items: Some(2),
                },
            );
        });

        let events = capture.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        let fields = &events[0];
        assert_eq!(fields["event"], "\"provider_body_size\"");
        assert_eq!(fields["logical_request_id"], "42");
        assert_eq!(fields["send_ordinal"], "3");
        assert_eq!(fields["body_bytes"], "1606");
        assert_eq!(fields["wire_bytes"], "1606");
        assert_eq!(fields["input_items"], "2");
        // Counts only: no prompt/tool text, URLs, or headers.
        for key in fields.keys() {
            assert!(
                matches!(
                    key.as_str(),
                    "event"
                        | "message"
                        | "logical_request_id"
                        | "send_ordinal"
                        | "body_bytes"
                        | "wire_bytes"
                        | "instructions_bytes"
                        | "tools_bytes"
                        | "input_bytes"
                        | "input_items"
                ),
                "unexpected field {key}"
            );
        }
    }
}
