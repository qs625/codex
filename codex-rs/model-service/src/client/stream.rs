use super::*;
use tracing::Instrument;
use std::sync::atomic::{AtomicBool, Ordering};

struct StreamTerminalGuard {
    emitted: AtomicBool,
    context: Option<model_service_api::ProviderAttemptContext>,
    outcome: &'static str,
}

#[cfg(test)]
mod first_item_delivery_tests {
    use super::*;
    use futures::SinkExt;
    use serde_json::json;
    use std::collections::BTreeMap;
    use tracing_subscriber::layer::SubscriberExt;

    type Summary = BTreeMap<String, String>;

    #[derive(Clone, Default)]
    struct Capture(Arc<std::sync::Mutex<Vec<Summary>>>);

    struct Fields(Summary);

    impl tracing::field::Visit for Fields {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.insert(field.name().into(), format!("{value:?}"));
        }
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.insert(field.name().into(), serde_json::to_string(value).unwrap());
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
            let mut fields = Fields(BTreeMap::new());
            event.record(&mut fields);
            if fields.0.get("event").map(String::as_str) == Some("\"response_delivery_summary\"") {
                self.0.lock().unwrap().push(fields.0);
            }
        }
    }

    // Each test uses its own current-thread runtime. This flag and subscriber
    // are thread-local; neither changes the installed/global diagnostic flag.
    struct Enabled(bool);
    impl Enabled {
        fn new() -> Self {
            Self(crate::phase_trace::TEST_DELIVERY_ENABLED.with(|flag| flag.replace(true)))
        }
    }
    impl Drop for Enabled {
        fn drop(&mut self) {
            crate::phase_trace::TEST_DELIVERY_ENABLED.with(|flag| flag.set(self.0));
        }
    }

    fn telemetry() -> SharedSessionTelemetry {
        use session_telemetry_api::SessionTelemetryFactory;
        session_telemetry_api::DisabledSessionTelemetryFactory.create(
            session_telemetry_api::SessionTelemetryCreateParams {
                conversation_id: ThreadId::new(), model: "fixture".into(), slug: "fixture".into(),
                account_id: None, account_email: None, auth_mode: None, auth_env: Default::default(),
                originator: "first-item-fixture".into(), log_user_prompts: false,
                terminal_type: "test".into(), session_source: SessionSource::Exec,
                metrics_service_name: None,
            },
        )
    }

    async fn reader(
        websocket: bool,
        events: Vec<serde_json::Value>,
        context: model_service_api::ProviderAttemptContext,
    ) -> (ApiResponseStream, Option<tokio::task::JoinHandle<()>>) {
        if !websocket {
            struct Telemetry(model_service_api::ProviderAttemptContext);
            impl model_service_api::SseTelemetry for Telemetry {
                fn on_sse_poll(&self, _: Option<&model_service_api::SseEventTelemetry>, _: std::time::Duration) {}
                fn provider_attempt_context(&self) -> Option<model_service_api::ProviderAttemptContext> {
                    Some(self.0)
                }
            }
            let data = events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>();
            let response = transport_client::StreamResponse {
                status: http::StatusCode::OK, headers: http::HeaderMap::new(),
                bytes: Box::pin(futures::stream::iter([Ok(bytes::Bytes::from(data))])),
            };
            return (crate::responses_sse::spawn_response_stream(
                response, std::time::Duration::from_secs(2),
                Some(Arc::new(Telemetry(context))), None, Vec::new(),
            ), None);
        }
        struct NoAuth;
        impl model_service_api::AuthProvider for NoAuth {
            fn add_auth_headers(&self, _: &mut http::HeaderMap) {}
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut extensions = tungstenite::extensions::ExtensionsConfig::default();
            extensions.permessage_deflate = Some(
                tungstenite::extensions::compression::deflate::DeflateConfig::default(),
            );
            let mut config = tungstenite::protocol::WebSocketConfig::default();
            config.extensions = extensions;
            let mut socket = tokio_tungstenite::accept_async_with_config(socket, Some(config))
                .await.unwrap();
            socket.next().await.unwrap().unwrap();
            for event in events {
                socket.send(tokio_tungstenite::tungstenite::Message::Text(event.to_string().into()))
                    .await.unwrap();
            }
            // Let the real reader consume completion before dropping the fixture socket.
            while socket.next().await.is_some() {}
        });
        let provider = model_service_api::Provider {
            name: "fixture".into(), base_url: format!("http://{address}/v1"),
            query_params: None, headers: http::HeaderMap::new(),
            retry: model_service_api::RetryConfig {
                max_attempts: Some(1), base_delay: std::time::Duration::from_millis(1), max_delay: None,
                retry_429: false, retry_5xx: false, retry_transport: false,
            },
            stream_idle_timeout: std::time::Duration::from_secs(2),
        };
        let client = crate::responses_websocket_client::ResponsesWebsocketClient::new(
            provider,
            Arc::new(NoAuth),
        );
        let connection = client.connect(http::HeaderMap::new(), http::HeaderMap::new(), None, None)
            .await.unwrap();
        let stream = connection.stream_request(
            model_service_api::ResponsesWsRequest::ResponseProcessed(
                model_service_api::ResponseProcessedWsRequest { response_id: "fixture".into() },
            ), false, context,
        ).await.unwrap();
        // The stream owns the reader task and connection guard.
        (stream, Some(server))
    }

    #[tokio::test(flavor = "current_thread")]
    async fn first_item_real_readers_to_consumer_emit_matrix() {
        let _enabled = Enabled::new();
        let capture = Capture::default();
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(capture.clone()),
        );
        let cases = [
            ("valid", Some("actual-provider-item".to_string()), Some("actual-provider-item".to_string())),
            ("missing", None, None),
            ("empty", Some(String::new()), None),
            ("oversized", Some("x".repeat(513)), None),
            ("unicode_oversized", Some("你".repeat(171)), None),
            ("bounded", Some("x".repeat(512)), Some("x".repeat(512))),
        ];
        let mut exports = Vec::new();
        for websocket in [false, true] {
            for (name, first_id, expected_id) in &cases {
                capture.0.lock().unwrap().clear();
                let context = model_service_api::ProviderAttemptContext {
                    logical_request_id: 17, send_ordinal: 1,
                };
                let mut first = json!({"type":"response.output_text.delta","delta":"你"});
                if let Some(id) = first_id { first["item_id"] = json!(id); }
                let events = vec![
                    json!({"type":"response.output_text.delta","item_id":"stale-empty","delta":""}),
                    json!({"type":"response.created","response":{"id":"fixture"}}),
                    first,
                    json!({"type":"response.output_text.delta","item_id":"later-must-not-overwrite","delta":"hello"}),
                    json!({"type":"response.completed","response":{"id":"fixture","usage":{
                        "input_tokens":11,"output_tokens":7,"total_tokens":18,
                        "output_tokens_details":{"reasoning_tokens":2}
                    },"output":[]}}),
                ];
                let (upstream, server) = reader(websocket, events, context).await;
                let now = std::time::Instant::now();
                let (mut stream, completed) = map_response_stream(
                    upstream, telemetry(), InferenceTraceAttempt::disabled(), None,
                    Some(ProviderAttemptTiming {
                        context, send_started: now, transport_ready: now,
                        transport: if websocket { "websocket" } else { "http" },
                    }), false, None,
                );
                let mut text = String::new();
                while let Some(event) = stream.next().await {
                    if let ResponseEvent::OutputTextDelta { delta, .. } = event.unwrap() {
                        text.push_str(&delta);
                    }
                }
                completed.await.unwrap();
                assert_eq!(text, "你hello");
                // End-of-stream is sent before the task's trace destructor runs.
                tokio::task::yield_now().await;
                if let Some(server) = server {
                    server.abort();
                    let _ = server.await;
                }
                let summaries = capture.0.lock().unwrap().clone();
                assert_eq!(summaries.len(), 2, "{websocket}/{name}");
                for summary in &summaries {
                    let actual = summary.get("first_text_item_id");
                    assert_eq!(actual, expected_id.as_ref().map(|id| serde_json::to_string(id).unwrap()).as_ref(),
                        "{websocket}/{name}");
                    assert_eq!(summary.get("text_bytes").map(String::as_str), Some("8"));
                    assert_eq!(summary.get("text_deltas").map(String::as_str), Some("2"));
                    assert_eq!(summary.get("output_tokens").map(String::as_str), Some("7"));
                    assert_eq!(summary.get("reasoning_output_tokens").map(String::as_str), Some("2"));
                    assert_eq!(summary.get("response_completed_observed").map(String::as_str), Some("true"));
                }
                let reader_layer = if websocket { "\"ws_reader\"" } else { "\"sse_reader\"" };
                assert!(summaries.iter().any(|s| s.get("layer").map(String::as_str) == Some(reader_layer)));
                if !websocket {
                    let reader = summaries.iter().find(|s|
                        s.get("layer").map(String::as_str) == Some(reader_layer)).unwrap();
                    // This SSE fixture provides request context but no usage attempt;
                    // the production reader's existing trace identity comes from usage.
                    assert!(!reader.contains_key("logical_request_id"));
                    assert!(!reader.contains_key("send_ordinal"));
                }
                assert!(summaries.iter().any(|s| s.get("layer").map(String::as_str) == Some("\"model_consumer\"")));
                exports.push(json!({"transport":if websocket {"ws"} else {"sse"}, "case":name,
                    "expected_id":expected_id, "summaries":summaries}));
            }
        }
        // Optional owner verification export: only synthetic fixture fields.
        // It is consumed by the already reviewed offline parser, never live logs.
        if let Some(path) = std::env::var_os("MORPHEUS_FIRST_ITEM_FIXTURE_OUTPUT") {
            std::fs::write(path, serde_json::to_vec_pretty(&exports).unwrap()).unwrap();
        }
    }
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

pub(super) fn response_event_is_metadata(event: &ResponseEvent) -> bool {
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
