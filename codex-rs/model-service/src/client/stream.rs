use super::*;
use tracing::Instrument;
use std::sync::atomic::{AtomicBool, Ordering};

struct StreamTerminalGuard {
    emitted: AtomicBool,
    context: Option<model_service_api::ProviderAttemptContext>,
    outcome: &'static str,
}

impl StreamTerminalGuard {
    fn new(context: Option<model_service_api::ProviderAttemptContext>) -> Self {
        Self {
            emitted: AtomicBool::new(false),
            context,
            outcome: "caller_cancelled",
        }
    }

    fn outcome(&mut self, outcome: &'static str) {
        self.outcome = outcome;
    }
}

impl Drop for StreamTerminalGuard {
    fn drop(&mut self) {
        if !self.emitted.swap(true, Ordering::AcqRel)
            && let Some(context) = self.context
        {
            crate::ProviderPhase::attempt_event("stream_terminal", self.outcome, context);
            tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_terminal", logical_request_id = context.logical_request_id, send_ordinal = context.send_ordinal, outcome = self.outcome);
        }
    }
}

const RESPONSE_STREAM_CHANNEL_CAPACITY: usize = 1600;
const STREAM_DROPPED_REASON: &str = "response stream dropped before provider terminal event";

struct StreamUsageGuard(Option<Arc<dyn model_service_api::ModelUsageAttempt>>);

impl Drop for StreamUsageGuard {
    fn drop(&mut self) {
        if let Some(attempt) = self.0.as_ref() {
            attempt.missing_terminal();
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct LastResponse {
    pub(super) response_id: String,
    pub(super) items_added: Vec<ResponseItem>,
}

pub(super) fn map_response_stream(
    api_stream: ApiResponseStream,
    session_telemetry: SharedSessionTelemetry,
    inference_trace_attempt: InferenceTraceAttempt,
    probe_lease: Option<Arc<RequestProbeLease>>,
    attempt_timing: Option<ProviderAttemptTiming>,
    first_event_already_timed: bool,
    usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
) -> (ResponseStream, oneshot::Receiver<LastResponse>) {
    let upstream_request_id = api_stream.upstream_request_id().map(str::to_string);
    map_response_events(
        upstream_request_id,
        api_stream,
        session_telemetry,
        inference_trace_attempt,
        probe_lease,
        attempt_timing,
        first_event_already_timed,
        usage_attempt,
    )
}

fn map_response_events<S>(
    upstream_request_id: Option<String>,
    api_stream: S,
    session_telemetry: SharedSessionTelemetry,
    inference_trace_attempt: InferenceTraceAttempt,
    probe_lease: Option<Arc<RequestProbeLease>>,
    attempt_timing: Option<ProviderAttemptTiming>,
    first_event_already_timed: bool,
    usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
) -> (ResponseStream, oneshot::Receiver<LastResponse>)
where
    S: futures::Stream<Item = std::result::Result<ResponseEvent, ApiError>>
        + Unpin
        + Send
        + 'static,
{
    let (tx_event, rx_event) =
        mpsc::channel::<Result<ResponseEvent>>(RESPONSE_STREAM_CHANNEL_CAPACITY);
    let (tx_last_response, rx_last_response) = oneshot::channel::<LastResponse>();
    let consumer_dropped = CancellationToken::new();
    let consumer_dropped_for_stream = consumer_dropped.clone();

    tokio::spawn(async move {
        let usage_guard = StreamUsageGuard(usage_attempt);
        let mut terminal = StreamTerminalGuard::new(attempt_timing.map(|timing| timing.context));
        let mut delivery = crate::phase_trace::ResponseDeliveryTrace::new(
            "model_consumer", attempt_timing.map(|timing| timing.context),
        );
        if let Some(timing) = attempt_timing { delivery.send_started(timing.send_started); }
        let mut first_nonmetadata_seen = first_event_already_timed;
        let mut tx_last_response = Some(tx_last_response);
        let mut items_added: Vec<ResponseItem> = Vec::new();
        let mut api_stream = api_stream;
        let upstream_request_id = upstream_request_id.as_deref();
        if let Some(upstream_request_id) = upstream_request_id {
            feedback_tags!(last_model_request_id = upstream_request_id);
        }
        loop {
            let event = tokio::select! {
                _ = consumer_dropped.cancelled() => {
                    if let Some(probe_lease) = probe_lease.as_ref() {
                        probe_lease.mark_unhealthy();
                    }
                    inference_trace_attempt.record_cancelled(
                        STREAM_DROPPED_REASON,
                        upstream_request_id,
                        &items_added,
                    );
                    terminal.outcome("caller_cancelled");
                    return;
                }
                event = api_stream.next() => event,
            };
            let Some(event) = event else {
                break;
            };
            if let Ok(event) = &event { delivery.observe(event); }
            if let Ok(event) = &event
                && !first_nonmetadata_seen
                && !response_event_is_metadata(event)
            {
                first_nonmetadata_seen = true;
                if let Some(timing) = attempt_timing {
                    record_first_event(timing);
                }
            }
            match event {
                Ok(ResponseEvent::OutputItemDone(item)) => {
                    items_added.push(item.clone());
                    if delivery.send(tx_event
                        .send(Ok(ResponseEvent::OutputItemDone(item))))
                        .await
                        .is_err()
                    {
                        if let Some(probe_lease) = probe_lease.as_ref() {
                            probe_lease.mark_unhealthy();
                        }
                        inference_trace_attempt.record_cancelled(
                            STREAM_DROPPED_REASON,
                            upstream_request_id,
                            &items_added,
                        );
                        terminal.outcome("caller_cancelled");
                        return;
                    }
                }
                Ok(ResponseEvent::Completed {
                    response_id,
                    token_usage,
                    source_usage,
                    end_turn,
                }) => {
                    if let Some(attempt) = usage_guard.0.as_ref() {
                        attempt.source_completed(&source_usage);
                    }
                    if let Some(probe_lease) = probe_lease.as_ref()
                        && probe_lease.mark_healthy()
                    {
                        tracing::info!(
                            "responses websocket recovered after HTTP fallback cooldown"
                        );
                    }
                    feedback_tags!(last_model_response_id = &response_id);
                    if let Some(usage) = &token_usage {
                        session_telemetry.sse_event_completed(
                            usage.input_tokens,
                            usage.output_tokens,
                            Some(usage.cached_input_tokens),
                            Some(usage.reasoning_output_tokens),
                            usage.total_tokens,
                        );
                    }
                    inference_trace_attempt.record_completed(
                        &response_id,
                        upstream_request_id,
                        &token_usage,
                        &items_added,
                    );
                    if let Some(sender) = tx_last_response.take() {
                        let _ = sender.send(LastResponse {
                            response_id: response_id.clone(),
                            items_added: std::mem::take(&mut items_added),
                        });
                    }
                    if delivery.send(tx_event
                        .send(Ok(ResponseEvent::Completed {
                            response_id,
                            token_usage,
                            source_usage,
                            end_turn,
                        })))
                        .await
                        .is_err()
                    {
                        terminal.outcome("caller_cancelled");
                        return;
                    }
                    terminal.outcome("completed");
                    return;
                }
                Ok(event) => {
                    if delivery.send(tx_event.send(Ok(event))).await.is_err() {
                        if let Some(probe_lease) = probe_lease.as_ref() {
                            probe_lease.mark_unhealthy();
                        }
                        inference_trace_attempt.record_cancelled(
                            STREAM_DROPPED_REASON,
                            upstream_request_id,
                            &items_added,
                        );
                        terminal.outcome("caller_cancelled");
                        return;
                    }
                }
                Err(err) => {
                    if let Some(probe_lease) = probe_lease.as_ref() {
                        probe_lease.mark_unhealthy();
                    }
                    let response_debug_context =
                        extract_response_debug_context_from_api_error(&err);
                    let upstream_request_id =
                        upstream_request_id.or(response_debug_context.request_id.as_deref());
                    if let Some(upstream_request_id) = upstream_request_id {
                        feedback_tags!(last_model_request_id = upstream_request_id);
                    }
                    let mapped = map_api_error(err);
                    inference_trace_attempt.record_failed(
                        &mapped,
                        upstream_request_id,
                        &items_added,
                    );
                    session_telemetry.see_event_completed_failed(&mapped);
                    if delivery.send(tx_event.send(Err(mapped))).await.is_err() {
                        terminal.outcome("caller_cancelled");
                        return;
                    }
                    terminal.outcome("provider_failure");
                    return;
                }
            }
        }
        if let Some(probe_lease) = probe_lease.as_ref() {
            probe_lease.mark_unhealthy();
        }
        inference_trace_attempt.record_failed(
            "stream closed before response.completed",
            upstream_request_id,
            &items_added,
        );
        terminal.outcome("provider_eof");
    }.instrument(crate::ProviderPhase::task_span()));

    (
        ResponseStream {
            rx_event,
            consumer_dropped: consumer_dropped_for_stream,
            ark_cache_completion: None,
        },
        rx_last_response,
    )
}

fn response_event_is_metadata(event: &ResponseEvent) -> bool {
    matches!(
        event,
        ResponseEvent::ServerModel(_)
            | ResponseEvent::ModelsEtag(_)
            | ResponseEvent::ServerReasoningIncluded(_)
            | ResponseEvent::RateLimits(_)
    )
}

fn record_first_event(timing: ProviderAttemptTiming) {
    crate::ProviderPhase::attempt_event("stream_first_business_event", "end", timing.context);
    let now = std::time::Instant::now();
    let total_first_event_ms = now
        .saturating_duration_since(timing.send_started)
        .as_millis() as u64;
    let post_ready_ms = now
        .saturating_duration_since(timing.transport_ready)
        .as_millis() as u64;
    match timing.transport {
        "http" => {
            tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_first_event", logical_request_id = timing.context.logical_request_id, send_ordinal = timing.context.send_ordinal, total_first_event_ms, post_headers_first_event_ms = post_ready_ms)
        }
        "websocket" => {
            tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_first_event", logical_request_id = timing.context.logical_request_id, send_ordinal = timing.context.send_ordinal, total_first_event_ms, post_send_first_event_ms = post_ready_ms)
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn source_usage_survives_stream_terminal_rebuild() {
        use session_telemetry_api::SessionTelemetryFactory;
        let telemetry = session_telemetry_api::DisabledSessionTelemetryFactory.create(
            session_telemetry_api::SessionTelemetryCreateParams {
                conversation_id: protocol::ThreadId::new(),
                model: "test".to_string(), slug: "test".to_string(),
                account_id: None, account_email: None, auth_mode: None,
                auth_env: Default::default(), originator: "test".to_string(),
                log_user_prompts: false, terminal_type: "test".to_string(),
                session_source: protocol::protocol::SessionSource::Exec,
                metrics_service_name: None,
            },
        );
        let expected = protocol::protocol::SourceTokenUsage {
            input_tokens: protocol::protocol::SourceTokenCount::Integer { value: 31 },
            cached_input_tokens: protocol::protocol::SourceTokenCount::Invalid,
            ..Default::default()
        };
        let (mut stream, last) = map_response_events(
            None,
            futures::stream::iter(vec![Ok(ResponseEvent::Completed {
                response_id: "source-sentinel".to_string(), token_usage: None,
                source_usage: expected.clone(), end_turn: Some(true),
            })]),
            telemetry, InferenceTraceAttempt::disabled(), None, None, false, None,
        );
        let event = stream.next().await.unwrap().unwrap();
        match event {
            ResponseEvent::Completed { source_usage, .. } =>
                assert_eq!(source_usage, expected),
            event => panic!("unexpected {event:?}"),
        }
        assert_eq!(last.await.unwrap().response_id, "source-sentinel");
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn terminal_guard_defaults_to_caller_cancelled() {
        assert_eq!(StreamTerminalGuard::new(None).outcome, "caller_cancelled");
    }

    #[test]
    fn provider_eof_requires_the_stream_to_set_it_explicitly() {
        let mut guard = StreamTerminalGuard::new(None);
        guard.outcome("provider_eof");
        assert_eq!(guard.outcome, "provider_eof");
    }
}
