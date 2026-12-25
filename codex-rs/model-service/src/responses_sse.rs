use std::pin::Pin;
use std::sync::Arc;
use std::sync::OnceLock;
use std::task::Context;
use std::task::Poll;
use std::time::Duration;

use eventsource_stream::Eventsource;
use futures::Stream;
use futures::StreamExt;
use model_service_api::ApiError;
use model_service_api::ResponseEvent;
use model_service_api::ResponseStream;
use model_service_api::SseTelemetry;
use model_service_api::rate_limits::parse_all_rate_limits;
use protocol::models::ResponseItem;
use protocol::protocol::ModelVerification;
use protocol::protocol::TokenUsage;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::OwnedPermit;
use tokio::time::Instant;
use tokio::time::timeout_at;
use tracing::debug;
use tracing::Instrument;
use tracing::trace;
use tracing::warn;
use transport_client::ByteStream;
use transport_client::StreamResponse;

use crate::transport_telemetry::summarize_sse_poll;

const X_REASONING_INCLUDED_HEADER: &str = "x-reasoning-included";
pub(crate) fn parse_reasoning_included_header(headers: &http::HeaderMap) -> Option<bool> {
    let value = headers.get(X_REASONING_INCLUDED_HEADER)?.to_str().ok()?;
    match value.trim().to_ascii_lowercase().as_str() {
        // Preserve the legacy empty opt-in header, but do not misread explicit
        // false as true merely because a header exists.
        "" | "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod reasoning_coverage_tests {
    use super::parse_reasoning_included_header;

    #[test]
    fn reasoning_coverage_distinguishes_absence_false_and_legacy_opt_in() {
        let mut headers = http::HeaderMap::new();
        assert_eq!(parse_reasoning_included_header(&headers), None);
        for (value, expected) in [
            ("true", Some(true)), ("1", Some(true)), ("", Some(true)),
            ("false", Some(false)), ("0", Some(false)), ("unknown", None),
        ] {
            headers.insert("x-reasoning-included", http::HeaderValue::from_static(value));
            assert_eq!(parse_reasoning_included_header(&headers), expected);
        }
    }
}
const OPENAI_MODEL_HEADER: &str = "openai-model";
const REQUEST_ID_HEADER: &str = "x-request-id";
const TRUSTED_ACCESS_FOR_CYBER_VERIFICATION: &str = "trusted_access_for_cyber";
const RESPONSE_EVENT_CHANNEL_CAPACITY: usize = 1600;

struct ReceiverResponseStream {
    rx_event: mpsc::Receiver<Result<ResponseEvent, ApiError>>,
}

impl Stream for ReceiverResponseStream {
    type Item = Result<ResponseEvent, ApiError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx_event.poll_recv(cx)
    }
}

pub(crate) fn response_stream_from_receiver(
    rx_event: mpsc::Receiver<Result<ResponseEvent, ApiError>>,
    upstream_request_id: Option<String>,
) -> ResponseStream {
    ResponseStream::new(ReceiverResponseStream { rx_event }, upstream_request_id)
}

pub(crate) fn response_event_channel() -> (
    mpsc::Sender<Result<ResponseEvent, ApiError>>,
    mpsc::Receiver<Result<ResponseEvent, ApiError>>,
    OwnedPermit<Result<ResponseEvent, ApiError>>,
) {
    let (tx_event, rx_event) = mpsc::channel(RESPONSE_EVENT_CHANNEL_CAPACITY + 1);
    let terminal_error = tx_event
        .clone()
        .try_reserve_owned()
        .expect("fresh response event channel has terminal error capacity");
    (tx_event, rx_event, terminal_error)
}

pub(crate) fn spawn_response_stream(
    stream_response: StreamResponse,
    idle_timeout: Duration,
    telemetry: Option<Arc<dyn SseTelemetry>>,
    turn_state: Option<Arc<OnceLock<String>>>,
    input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
) -> ResponseStream {
    let attempt_context = telemetry.as_ref().and_then(|telemetry| telemetry.provider_attempt_context());
    let usage_attempt = telemetry.as_ref().and_then(|telemetry| telemetry.usage_attempt());
    let http_status = stream_response.status.as_u16();
    let rate_limit_snapshots = parse_all_rate_limits(&stream_response.headers);
    let models_etag = stream_response
        .headers
        .get("X-Models-Etag")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let server_model = stream_response
        .headers
        .get(OPENAI_MODEL_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let reasoning_included = parse_reasoning_included_header(&stream_response.headers);
    let upstream_request_id = stream_response
        .headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let stream_request_id = upstream_request_id.clone();
    if let Some(turn_state) = turn_state.as_ref()
        && let Some(header_value) = stream_response
            .headers
            .get("x-codex-turn-state")
            .and_then(|value| value.to_str().ok())
    {
        let _ = turn_state.set(header_value.to_string());
    }

    let (tx_event, rx_event, terminal_error) = response_event_channel();
    let delivery_span = crate::ProviderPhase::task_span();
    tokio::spawn(async move {
        let mut delivery = crate::phase_trace::ResponseDeliveryTrace::new(
            "sse_reader", usage_attempt.as_ref().and_then(|a| a.provider_attempt_context()),
        );
        if let Some(model) = server_model {
            let _ = delivery.send(tx_event.send(Ok(ResponseEvent::ServerModel(model)))).await;
        }
        for snapshot in rate_limit_snapshots {
            let _ = delivery.send(tx_event.send(Ok(ResponseEvent::RateLimits(snapshot)))).await;
        }
        if let Some(etag) = models_etag {
            let _ = delivery.send(tx_event.send(Ok(ResponseEvent::ModelsEtag(etag)))).await;
        }
        if let Some(included) = reasoning_included {
            let _ = delivery.send(tx_event
                .send(Ok(ResponseEvent::ServerReasoningIncluded(included))))
                .await;
        }
        process_sse(
            stream_response.bytes,
            tx_event,
            terminal_error,
            idle_timeout,
            telemetry,
            input_sources,
            stream_request_id,
            http_status,
            usage_attempt,
            attempt_context,
            delivery,
        )
        .await;
    }.instrument(delivery_span));

    response_stream_from_receiver(rx_event, upstream_request_id)
}

#[derive(Debug, Deserialize)]
struct Error {
    r#type: Option<String>,
    code: Option<String>,
    param: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResponseCompleted {
    id: String,
    #[serde(default)]
    usage: Option<ResponseCompletedUsage>,
    #[serde(default)]
    end_turn: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ResponseCompletedUsage {
    input_tokens: i64,
    input_tokens_details: Option<ResponseCompletedInputTokensDetails>,
    output_tokens: i64,
    output_tokens_details: Option<ResponseCompletedOutputTokensDetails>,
    total_tokens: i64,
}

impl From<ResponseCompletedUsage> for TokenUsage {
    fn from(value: ResponseCompletedUsage) -> Self {
        TokenUsage {
            input_tokens: value.input_tokens,
            cached_input_tokens: value
                .input_tokens_details
                .map(|details| details.cached_tokens)
                .unwrap_or(0),
            output_tokens: value.output_tokens,
            reasoning_output_tokens: value
                .output_tokens_details
                .map(|details| details.reasoning_tokens)
                .unwrap_or(0),
            total_tokens: value.total_tokens,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ResponseCompletedInputTokensDetails {
    cached_tokens: i64,
}

#[derive(Debug, Deserialize)]
struct ResponseCompletedOutputTokensDetails {
    reasoning_tokens: i64,
}

#[derive(Deserialize, Debug)]
pub(crate) struct ResponsesStreamEvent {
    #[serde(rename = "type")]
    pub(crate) kind: String,
    headers: Option<Value>,
    metadata: Option<Value>,
    error: Option<Value>,
    code: Option<String>,
    param: Option<String>,
    message: Option<String>,
    response: Option<Value>,
    item: Option<Value>,
    item_id: Option<String>,
    call_id: Option<String>,
    delta: Option<String>,
    summary_index: Option<i64>,
    content_index: Option<i64>,
}

impl ResponsesStreamEvent {
    pub(crate) fn observe_generation(
        &self,
        capture: &mut crate::responses_generation::ResponsesGeneration,
    ) -> (bool, bool) {
        let valid_delta = match self.kind.as_str() {
            "response.reasoning_summary_text.delta" => self.summary_index.is_some(),
            "response.reasoning_text.delta" => self.content_index.is_some(),
            "response.custom_tool_call_input.delta" => self.item_id.is_some() || self.call_id.is_some(),
            _ => true,
        };
        let observed = capture.delta(
            &self.kind, self.item_id.as_deref(), self.content_index, self.delta.as_deref(),
        );
        let first = valid_delta && observed;
        let complete = self.kind == "response.completed" && capture.completed(self.response.as_ref());
        (first, complete)
    }
    pub(crate) fn response_model(&self) -> Option<String> {
        let response_headers_model = self
            .response
            .as_ref()
            .and_then(|response| response.get("headers"))
            .and_then(header_openai_model_value_from_json);

        match response_headers_model {
            Some(model) => Some(model),
            None => self
                .headers
                .as_ref()
                .and_then(header_openai_model_value_from_json),
        }
    }

    pub(crate) fn model_verifications(&self) -> Option<Vec<ModelVerification>> {
        if self.kind != "response.metadata" {
            return None;
        }

        self.metadata
            .as_ref()
            .and_then(|metadata| metadata.get("openai_verification_recommendation"))
            .and_then(model_verifications_from_json_value)
    }
}

fn header_openai_model_value_from_json(value: &Value) -> Option<String> {
    let headers = value.as_object()?;
    headers.iter().find_map(|(name, value)| {
        if name.eq_ignore_ascii_case("openai-model") || name.eq_ignore_ascii_case("x-openai-model")
        {
            json_value_as_string(value)
        } else {
            None
        }
    })
}

fn model_verifications_from_json_value(value: &Value) -> Option<Vec<ModelVerification>> {
    let verifications = value
        .as_array()
        .map(|items| {
            let mut verifications = Vec::new();
            for verification in items
                .iter()
                .filter_map(Value::as_str)
                .filter_map(parse_model_verification)
            {
                if !verifications.contains(&verification) {
                    verifications.push(verification);
                }
            }
            verifications
        })
        .unwrap_or_default();

    if verifications.is_empty() {
        None
    } else {
        Some(verifications)
    }
}

fn parse_model_verification(value: &str) -> Option<ModelVerification> {
    match value {
        TRUSTED_ACCESS_FOR_CYBER_VERIFICATION => Some(ModelVerification::TrustedAccessForCyber),
        _ => None,
    }
}

fn json_value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Array(items) => items.first().and_then(json_value_as_string),
        _ => None,
    }
}

pub(crate) enum ResponsesEventError {
    Api(ApiError),
}

impl ResponsesEventError {
    pub(crate) fn into_api_error(self) -> ApiError {
        match self {
            Self::Api(error) => error,
        }
    }
}

#[cfg(test)]
mod tier_compatibility_tests {
    use super::*;

    #[test]
    fn observed_completion_preserves_unknown_and_mistyped_tiers() {
        for tier in [
            serde_json::Value::Null,
            serde_json::json!("priority"),
            serde_json::json!("default"),
            serde_json::json!("secret-sentinel"),
            serde_json::json!(123),
            serde_json::json!({"secret-sentinel": true}),
        ] {
            let value = serde_json::json!({
                "type": "response.completed",
                "response": {"id": "response-test", "service_tier": tier, "end_turn": true}
            });
            let original = process_responses_event(serde_json::from_value(value.clone()).unwrap())
                .unwrap_or_else(|_| panic!("original completion failed"));
            let observed = process_responses_event_observed(serde_json::from_value(value).unwrap(), None)
                .unwrap_or_else(|_| panic!("observed completion failed"));
            match (original, observed) {
                (Some(ResponseEvent::Completed { response_id: a, end_turn: x, .. }),
                 Some(ResponseEvent::Completed { response_id: b, end_turn: y, .. })) => {
                    assert_eq!(a, b);
                    assert_eq!(x, y);
                }
                _ => panic!("completion behavior changed"),
            }
        }
    }
}

pub(crate) fn process_responses_event_observed(
    event: ResponsesStreamEvent,
    context: Option<model_service_api::ProviderAttemptContext>,
) -> Result<Option<ResponseEvent>, ResponsesEventError> {
    let tier = crate::phase_trace::completed_tier_projection(event.response.as_ref());
    let result = process_responses_event(event);
    if matches!(&result, Ok(Some(ResponseEvent::Completed { .. }))) {
        crate::phase_trace::completed_tier(tier, context);
    }
    result
}

pub(crate) fn process_responses_event(
    event: ResponsesStreamEvent,
) -> Result<Option<ResponseEvent>, ResponsesEventError> {
    match event.kind.as_str() {
        "error" => {
            let nested_error = event
                .error
                .and_then(|error| serde_json::from_value::<Error>(error).ok())
                .map(api_error_from_response_error);
            let top_level_error = (event.code.is_some()
                || event.param.is_some()
                || event.message.is_some())
            .then(|| {
                api_error_from_response_error(Error {
                    r#type: None,
                    code: event.code,
                    param: event.param,
                    message: event.message,
                })
            });
            let error = nested_error
                .or(top_level_error)
                .unwrap_or_else(|| ApiError::Stream("error event received".into()));
            return Err(ResponsesEventError::Api(error));
        }
        "response.output_item.done" => {
            if let Some(item_val) = event.item {
                if let Ok(item) = serde_json::from_value::<ResponseItem>(item_val) {
                    return Ok(Some(ResponseEvent::OutputItemDone(item)));
                }
                debug!("failed to parse ResponseItem from output_item.done");
            }
        }
        "response.output_text.delta" => {
            if let Some(delta) = event.delta {
                return Ok(Some(ResponseEvent::OutputTextDelta { delta, item_id: event.item_id }));
            }
        }
        "response.custom_tool_call_input.delta" => {
            if let (Some(delta), Some(item_id)) =
                (event.delta, event.item_id.or_else(|| event.call_id.clone()))
            {
                return Ok(Some(ResponseEvent::ToolCallInputDelta {
                    item_id,
                    call_id: event.call_id,
                    delta,
                }));
            }
        }
        "response.reasoning_summary_text.delta" => {
            if let (Some(delta), Some(summary_index)) = (event.delta, event.summary_index) {
                return Ok(Some(ResponseEvent::ReasoningSummaryDelta {
                    delta,
                    summary_index,
                }));
            }
        }
        "response.reasoning_text.delta" => {
            if let (Some(delta), Some(content_index)) = (event.delta, event.content_index) {
                return Ok(Some(ResponseEvent::ReasoningContentDelta {
                    delta,
                    content_index,
                }));
            }
        }
        "response.created" => {
            if event.response.is_some() {
                return Ok(Some(ResponseEvent::Created {}));
            }
        }
        "response.failed" => {
            if let Some(response_val) = event.response {
                let mut response_error = ApiError::Stream("response.failed event received".into());
                if let Some(error) = response_val.get("error")
                    && let Ok(error) = serde_json::from_value::<Error>(error.clone())
                {
                    response_error = api_error_from_response_error(error);
                }
                return Err(ResponsesEventError::Api(response_error));
            }
            return Err(ResponsesEventError::Api(ApiError::Stream(
                "response.failed event received".into(),
            )));
        }
        "response.incomplete" => {
            let reason = event.response.as_ref().and_then(|response| {
                response
                    .get("incomplete_details")
                    .and_then(|details| details.get("reason"))
                    .and_then(Value::as_str)
            });
            let reason = reason.unwrap_or("unknown");
            return Err(ResponsesEventError::Api(ApiError::Stream(format!(
                "Incomplete response returned, reason: {reason}"
            ))));
        }
        "response.completed" => {
            if let Some(response_val) = event.response {
                match serde_json::from_value::<ResponseCompleted>(response_val) {
                    Ok(response) => {
                        let source_usage = protocol::protocol::SourceTokenUsage {
                            input_tokens: response.usage.as_ref().map_or(
                                protocol::protocol::SourceTokenCount::Missing,
                                |usage| protocol::protocol::SourceTokenCount::Integer {
                                    value: usage.input_tokens,
                                },
                            ),
                            cached_input_tokens: response.usage.as_ref()
                                .and_then(|usage| usage.input_tokens_details.as_ref())
                                .map_or(protocol::protocol::SourceTokenCount::Missing, |details| {
                                    protocol::protocol::SourceTokenCount::Integer {
                                        value: details.cached_tokens,
                                    }
                                }),
                            output_tokens: response.usage.as_ref().map_or(
                                protocol::protocol::SourceTokenCount::Missing,
                                |usage| protocol::protocol::SourceTokenCount::Integer { value: usage.output_tokens },
                            ),
                            reasoning_output_tokens: response.usage.as_ref()
                                .and_then(|usage| usage.output_tokens_details.as_ref())
                                .map_or(protocol::protocol::SourceTokenCount::Missing, |details| {
                                    protocol::protocol::SourceTokenCount::Integer { value: details.reasoning_tokens }
                                }),
                        };
                        return Ok(Some(ResponseEvent::Completed {
                            response_id: response.id,
                            token_usage: response.usage.map(Into::into),
                            source_usage,
                            end_turn: response.end_turn,
                        }));
                    }
                    Err(error) => {
                        let error = format!("failed to parse ResponseCompleted: {error}");
                        debug!("{error}");
                        return Err(ResponsesEventError::Api(ApiError::Stream(error)));
                    }
                }
            }
        }
        "response.output_item.added" => {
            if let Some(item_val) = event.item {
                if let Ok(item) = serde_json::from_value::<ResponseItem>(item_val) {
                    return Ok(Some(ResponseEvent::OutputItemAdded(item)));
                }
                debug!("failed to parse ResponseItem from output_item.added");
            }
        }
        "response.reasoning_summary_part.added" => {
            if let Some(summary_index) = event.summary_index {
                return Ok(Some(ResponseEvent::ReasoningSummaryPartAdded {
                    summary_index,
                }));
            }
        }
        _ => {
            trace!("unhandled responses event: {}", event.kind);
        }
    }

    Ok(None)
}

fn api_error_from_response_error(error: Error) -> ApiError {
    if is_context_window_error(&error) {
        ApiError::ContextWindowExceeded
    } else if is_quota_exceeded_error(&error) {
        ApiError::QuotaExceeded
    } else if is_usage_not_included(&error) {
        ApiError::UsageNotIncluded
    } else if is_cyber_policy_error(&error) {
        let message = cyber_policy_message(error.message);
        ApiError::CyberPolicy { message }
    } else if is_invalid_request_error(&error) {
        ApiError::InvalidModelInput(protocol::error::InvalidModelInputError {
            message: error
                .message
                .unwrap_or_else(|| "Invalid request.".to_string()),
            error_type: error.r#type,
            code: error.code,
            param: error.param,
            input_index: None,
            source: None,
        })
    } else if is_server_overloaded_error(&error) {
        ApiError::ServerOverloaded
    } else {
        // Every remaining gateway error is treated as retryable. In particular
        // the traex `4001` / `ErrParamInvalid` "app is not found" failure is a
        // recoverable server-side registration state, not a bad request, so it
        // must re-enter the normal retry loop rather than terminate the turn.
        // Retries still back off between attempts; how many are allowed follows
        // the provider's `stream_max_retries` (unset/0 means retry until the
        // turn is cancelled), so absent a server-supplied zero delay this falls
        // back to the exponential backoff schedule rather than spinning.
        let delay = try_parse_retry_after(&error);
        let message = error.message.unwrap_or_default();
        ApiError::Retryable { message, delay }
    }
}

async fn process_sse(
    stream: ByteStream,
    tx_event: mpsc::Sender<Result<ResponseEvent, ApiError>>,
    terminal_error: OwnedPermit<Result<ResponseEvent, ApiError>>,
    idle_timeout: Duration,
    telemetry: Option<Arc<dyn SseTelemetry>>,
    input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
    upstream_request_id: Option<String>,
    http_status: u16,
    usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    attempt_context: Option<model_service_api::ProviderAttemptContext>,
    mut delivery: crate::phase_trace::ResponseDeliveryTrace,
) {
    let mut generation = crate::responses_generation::ResponsesGeneration::default();
    let mut stream = stream.eventsource();
    let mut response_error: Option<ApiError> = None;
    let mut last_server_model: Option<String> = None;
    let mut received_events = 0usize;
    let mut last_event_type: Option<String> = None;
    let mut response_deadline = Instant::now() + idle_timeout;

    loop {
        let start = Instant::now();
        let response = timeout_at(response_deadline, stream.next()).await;
        if let Some(telemetry) = telemetry.as_ref() {
            let event = summarize_sse_poll(&response);
            telemetry.on_sse_poll(event.as_ref(), start.elapsed());
        }
        let sse = match response {
            Ok(Some(Ok(sse))) => sse,
            Ok(Some(Err(error))) => {
                warn!(
                    upstream_request_id = ?upstream_request_id,
                    http_status,
                    received_events,
                    last_event_type = ?last_event_type,
                    error = %error,
                    "SSE transport failed before response.completed"
                );
                let mut error =
                    response_error.unwrap_or_else(|| ApiError::Stream(error.to_string()));
                model_service_api::attach_model_input_source(&mut error, &input_sources);
                terminal_error.send(Err(error));
                return;
            }
            Ok(None) => {
                warn!(
                    upstream_request_id = ?upstream_request_id,
                    http_status,
                    received_events,
                    last_event_type = ?last_event_type,
                    had_response_error = response_error.is_some(),
                    "SSE stream closed before response.completed"
                );
                let mut error = response_error.unwrap_or(ApiError::Stream(
                    "stream closed before response.completed".into(),
                ));
                model_service_api::attach_model_input_source(&mut error, &input_sources);
                terminal_error.send(Err(error));
                return;
            }
            Err(_) => {
                warn!(
                    upstream_request_id = ?upstream_request_id,
                    http_status,
                    received_events,
                    last_event_type = ?last_event_type,
                    had_response_error = response_error.is_some(),
                    idle_timeout_ms = idle_timeout.as_millis(),
                    "SSE idle timeout before response.completed"
                );
                let mut error = response_error.unwrap_or(ApiError::Stream(
                    "idle timeout waiting for SSE".into(),
                ));
                model_service_api::attach_model_input_source(&mut error, &input_sources);
                terminal_error.send(Err(error));
                return;
            }
        };

        trace!("SSE event: {}", crate::phase_trace::redacted_event_payload(&sse.data));

        let event: ResponsesStreamEvent = match serde_json::from_str(&sse.data) {
            Ok(event) => event,
            Err(error) => {
                debug!(
                    "Failed to parse SSE event: {error}, data: {}",
                    crate::phase_trace::redacted_event_payload(&sse.data)
                );
                continue;
            }
        };
        received_events += 1;
        last_event_type = Some(event.kind.clone());
        let model_verifications = event.model_verifications();
        let response_model = event.response_model();
        let (has_output, complete_stream) = event.observe_generation(&mut generation);
        let processed = process_responses_event_observed(event, attempt_context);
        if let Ok(Some(event)) = &processed { delivery.observe(event); }
        if let Some(attempt) = usage_attempt.as_ref() {
            if processed.is_err() { attempt.responses_invalid(); }
            if has_output && processed.is_ok() { attempt.responses_output_observed(); }
            if let Ok(Some(ResponseEvent::Completed { source_usage, .. })) = &processed {
                attempt.responses_completed(source_usage, complete_stream);
            }
        }

        if let Some(model) = response_model
            && last_server_model.as_deref() != Some(model.as_str())
        {
            match delivery.send(timeout_at(
                response_deadline,
                tx_event.send(Ok(ResponseEvent::ServerModel(model.clone()))),
            ))
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return,
                Err(_) => {
                    terminal_error
                        .send(Err(ApiError::Stream("idle timeout waiting for SSE".into())));
                    return;
                }
            }
            last_server_model = Some(model);
        }
        if let Some(verifications) = model_verifications {
            match delivery.send(timeout_at(
                response_deadline,
                tx_event.send(Ok(ResponseEvent::ModelVerifications(verifications))),
            ))
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return,
                Err(_) => {
                    terminal_error
                        .send(Err(ApiError::Stream("idle timeout waiting for SSE".into())));
                    return;
                }
            }
        }

        match processed {
            Ok(Some(event)) => {
                let is_completed = matches!(event, ResponseEvent::Completed { .. });
                let next_deadline = Instant::now() + idle_timeout;
                match delivery.send(timeout_at(next_deadline, tx_event.send(Ok(event)))).await {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => return,
                    Err(_) => {
                        terminal_error
                            .send(Err(ApiError::Stream("idle timeout waiting for SSE".into())));
                        return;
                    }
                }
                response_deadline = next_deadline;
                if is_completed {
                    return;
                }
            }
            Ok(None) => {}
            Err(error) => {
                let mut error = error.into_api_error();
                model_service_api::attach_model_input_source(&mut error, &input_sources);
                warn!(api_error = ?error, "Responses API returned an error event");
                response_error = Some(error);
            }
        }
    }
}

fn try_parse_retry_after(error: &Error) -> Option<Duration> {
    if error.code.as_deref() != Some("rate_limit_exceeded") {
        return None;
    }

    let re =
        regex_lite::Regex::new(r"try again in ([0-9]+(?:\.[0-9]+)?)\s*(ms|s|seconds?)").ok()?;
    if let Some(message) = &error.message
        && let Some(captures) = re.captures(message)
    {
        let seconds = captures.get(1);
        let unit = captures.get(2);

        if let (Some(value), Some(unit)) = (seconds, unit) {
            let value = value.as_str().parse::<f64>().ok()?;
            let unit = unit.as_str().to_ascii_lowercase();

            if unit == "s" || unit.starts_with("second") {
                return Some(parse_retry_after_duration(value, RetryAfterUnit::Seconds));
            } else if unit == "ms" {
                return Some(parse_retry_after_duration(value, RetryAfterUnit::Milliseconds));
            }
        }
    }
    None
}

enum RetryAfterUnit {
    Seconds,
    Milliseconds,
}

/// Upper bound for a provider-supplied retry delay.
///
/// Provider error messages are untrusted input: a value large enough to
/// overflow `Duration` must not panic the SSE reader task, and a server asking
/// us to wait years should be capped instead of parking the turn forever.
const MAX_RETRY_AFTER_DELAY: Duration = Duration::from_secs(24 * 60 * 60);

fn parse_retry_after_duration(value: f64, unit: RetryAfterUnit) -> Duration {
    let delay = match unit {
        RetryAfterUnit::Seconds => Duration::try_from_secs_f64(value).unwrap_or(MAX_RETRY_AFTER_DELAY),
        RetryAfterUnit::Milliseconds => Duration::from_millis(value as u64),
    };
    delay.min(MAX_RETRY_AFTER_DELAY)
}

fn is_context_window_error(error: &Error) -> bool {
    error.code.as_deref() == Some("context_length_exceeded")
}

fn is_quota_exceeded_error(error: &Error) -> bool {
    error.code.as_deref() == Some("insufficient_quota")
}

fn is_usage_not_included(error: &Error) -> bool {
    error.code.as_deref() == Some("usage_not_included")
}

fn is_invalid_request_error(error: &Error) -> bool {
    error.r#type.as_deref() == Some("invalid_request_error")
        || matches!(
            error.code.as_deref(),
            Some(
                "invalid_request_error"
                    | "invalid_prompt"
                    | "invalid_value"
                    | "string_too_long"
                    | "json_property_name_too_long"
                    | "property_name_above_max_length"
                    | "model_context_invalid_json_property_name"
            )
        )
}

fn is_server_overloaded_error(error: &Error) -> bool {
    matches!(
        error.code.as_deref(),
        Some("server_is_overloaded" | "slow_down")
    )
}

fn is_cyber_policy_error(error: &Error) -> bool {
    error.code.as_deref() == Some("cyber_policy")
}

fn cyber_policy_message(message: Option<String>) -> String {
    message.unwrap_or_else(|| {
        "This request has been flagged for possible cybersecurity risk.".to_string()
    })
}

#[cfg(test)]
mod source_usage_tests {
    use super::*;
    use protocol::protocol::SourceTokenCount::*;
    use serde_json::json;

    #[test]
    fn generation_malformed_opaque_deltas_exclude_output_without_changing_parser() {
        for kind in [
            "response.reasoning_text.delta",
            "response.reasoning_summary_text.delta",
            "response.custom_tool_call_input.delta",
        ] {
            let mut capture = crate::responses_generation::ResponsesGeneration::default();
            let malformed: ResponsesStreamEvent = serde_json::from_value(json!({
                "type": kind, "delta": "opaque",
            })).unwrap();
            assert_eq!(malformed.observe_generation(&mut capture), (false, false));
            assert!(matches!(process_responses_event(malformed), Ok(None)));
            let text: ResponsesStreamEvent = serde_json::from_value(json!({
                "type": "response.output_text.delta", "item_id": "m",
                "content_index": 0, "delta": "hello",
            })).unwrap();
            assert_eq!(text.observe_generation(&mut capture), (true, false));
            assert!(matches!(process_responses_event(text), Ok(Some(ResponseEvent::OutputTextDelta { .. }))));
            let completed: ResponsesStreamEvent = serde_json::from_value(json!({
                "type": "response.completed", "response": {"id": "r",
                    "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2,
                        "output_tokens_details": {"reasoning_tokens": 0}},
                    "output": [{"id": "m", "type": "message", "role": "assistant",
                        "content": [{"type": "output_text", "text": "hello"}]}]},
            })).unwrap();
            assert_eq!(completed.observe_generation(&mut capture), (false, false));
            assert!(matches!(process_responses_event(completed), Ok(Some(ResponseEvent::Completed { .. }))));
        }
    }

    #[test]
    fn generation_raw_reasoning_presence_is_not_default_zero() {
        for (details, expected) in [
            (None, Missing), (Some(json!(null)), Missing),
            (Some(json!({"reasoning_tokens":0})), Integer { value: 0 }),
            (Some(json!({"reasoning_tokens":7})), Integer { value: 7 }),
            (Some(json!({"reasoning_tokens":-1})), Integer { value: -1 }),
        ] {
            let mut usage = json!({"input_tokens":1,"output_tokens":2,"total_tokens":3});
            if let Some(details) = details { usage["output_tokens_details"] = details; }
            let event = serde_json::from_value(json!({"type":"response.completed",
                "response":{"id":"r","usage":usage}})).unwrap();
            let Some(ResponseEvent::Completed { source_usage, .. }) = process_responses_event(event)
                .unwrap_or_else(|_| panic!("valid source completion")) else { panic!("completion"); };
            assert_eq!(source_usage.output_tokens, Integer { value: 2 });
            assert_eq!(source_usage.reasoning_output_tokens, expected);
        }
    }

    #[tokio::test]
    async fn generation_sse_pump_captures_real_decode_before_forwarding() {
        struct Telemetry(Arc<dyn model_service_api::ModelUsageAttempt>);
        impl SseTelemetry for Telemetry {
            fn on_sse_poll(&self, _: Option<&model_service_api::SseEventTelemetry>, _: Duration) {}
            fn usage_attempt(&self) -> Option<Arc<dyn model_service_api::ModelUsageAttempt>> { Some(self.0.clone()) }
        }
        let observation = crate::usage_observation::create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(model_service_api::ProviderAttemptContext {
            logical_request_id: 1, send_ordinal: 1,
        }, model_service_api::ModelUsageTransport::Http);
        attempt.possible_send();
        attempt.send_started();
        let events = [
            json!({"type":"response.created","response":{"id":"r"}}),
            json!({"type":"response.output_text.delta","item_id":"m","content_index":0,"delta":""}),
            json!({"type":"response.output_text.delta","item_id":"m","content_index":0,"delta":"hello"}),
            json!({"type":"response.completed","response":{"id":"r","usage":{
                "input_tokens":1,"output_tokens":2,"total_tokens":3,"output_tokens_details":{"reasoning_tokens":0}},
                "output":[{"id":"m","type":"message","role":"assistant","content":[{"type":"output_text","text":"hello"}]}]}}),
        ];
        let data = events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>();
        let response = StreamResponse {
            status: http::StatusCode::OK, headers: http::HeaderMap::new(),
            bytes: Box::pin(futures::stream::iter([Ok(bytes::Bytes::from(data))])),
        };
        let mut stream = spawn_response_stream(response, Duration::from_secs(1),
            Some(Arc::new(Telemetry(attempt.clone()))), None, vec![]);
        while let Some(event) = stream.next().await {
            if let ResponseEvent::Completed { source_usage, .. } = event.unwrap() {
                attempt.source_completed(&source_usage);
            }
        }
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.generation.completed_attempts, 1);
        assert_eq!(usage.generation.ttft_samples, 1);
        assert_eq!(usage.generation.output_samples, 1);
        assert_eq!(usage.generation.output_tokens, 2);
        assert!(usage.generation.output_total_micros > 0);
        assert_eq!(usage.ended_requests, None);
    }

    #[tokio::test]
    async fn generation_rate_responses_reasoning_missing_zero_and_no_usage() {
        struct Telemetry(Arc<dyn model_service_api::ModelUsageAttempt>);
        impl SseTelemetry for Telemetry {
            fn on_sse_poll(&self, _: Option<&model_service_api::SseEventTelemetry>, _: Duration) {}
            fn usage_attempt(&self) -> Option<Arc<dyn model_service_api::ModelUsageAttempt>> { Some(self.0.clone()) }
        }
        for (reasoning, output, present, expected) in [
            (Some(78), 349, true, 1),
            (Some(0), 0, true, 1),
            (None, 349, true, 1),
            (Some(0), -1, true, 0),
            (None, 0, false, 0),
        ] {
            let observation = crate::usage_observation::create_observation();
            let invocation = observation.observer().unwrap().enter();
            let attempt = invocation.begin_attempt(model_service_api::ProviderAttemptContext {
                logical_request_id: 1, send_ordinal: 1,
            }, model_service_api::ModelUsageTransport::Http);
            attempt.possible_send();
            attempt.send_started();
            tokio::time::sleep(Duration::from_millis(1)).await;
            let mut response = json!({"id":"fixture","output":[{"id":"r","type":"reasoning"}]});
            if present {
                let mut usage = json!({"input_tokens":1,"output_tokens":output,"total_tokens":output+1});
                if let Some(reasoning) = reasoning {
                    usage["output_tokens_details"] = json!({"reasoning_tokens":reasoning});
                }
                response["usage"] = usage;
            }
            let data = format!("data: {}\n\n", json!({"type":"response.completed","response":response}));
            let response = StreamResponse {
                status: http::StatusCode::OK, headers: http::HeaderMap::new(),
                bytes: Box::pin(futures::stream::iter([Ok(bytes::Bytes::from(data))])),
            };
            let mut stream = spawn_response_stream(response, Duration::from_secs(1),
                Some(Arc::new(Telemetry(attempt.clone()))), None, vec![]);
            while let Some(event) = stream.next().await {
                if let ResponseEvent::Completed { source_usage, .. } = event.unwrap() {
                    attempt.source_completed(&source_usage);
                }
            }
            drop(stream);
            drop(invocation);
            let usage = observation.finish();
            let rate = usage.generation.generation_rate;
            assert_eq!(rate.completed_attempts, 1);
            assert_eq!(rate.samples, expected);
            if expected == 1 {
                assert_eq!(rate.output_tokens, output as u128);
                assert!(rate.total_micros > 0);
            }
            assert_eq!(usage.generation.ttft_samples, 0, "no synthetic first output");
        }
    }

    #[test]
    fn source_usage_keeps_strict_responses_decode_and_raw_counts() {
        let cases = [
            (json!(null), Missing, Missing),
            (json!({"input_tokens": 10, "output_tokens": 2, "total_tokens": 12}), Integer { value: 10 }, Missing),
            (json!({"input_tokens": 0, "input_tokens_details": null, "output_tokens": 0, "total_tokens": 0}), Integer { value: 0 }, Missing),
            (json!({"input_tokens": -2, "input_tokens_details": {"cached_tokens": -3}, "output_tokens": 0, "total_tokens": -2}), Integer { value: -2 }, Integer { value: -3 }),
            (json!({"input_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 2, "total_tokens": 12}), Integer { value: 10 }, Integer { value: 0 }),
        ];
        for (usage, input, cached) in cases {
            let response = json!({"id": "source-sentinel", "usage": usage});
            let legacy = serde_json::from_value::<ResponseCompleted>(response.clone()).unwrap()
                .usage.map(TokenUsage::from);
            let event = serde_json::from_value(json!({"type": "response.completed", "response": response})).unwrap();
            match process_responses_event(event).unwrap_or_else(|_| panic!("valid completion failed")) {
                Some(ResponseEvent::Completed { token_usage, source_usage, .. }) => {
                    assert_eq!(token_usage, legacy);
                    assert_eq!(source_usage.input_tokens, input);
                    assert_eq!(source_usage.cached_input_tokens, cached);
                }
                _ => panic!("missing completion"),
            }
        }
        for usage in [
            json!({}),
            json!({"input_tokens": "10", "output_tokens": 2, "total_tokens": 12}),
            json!({"input_tokens": 10, "output_tokens": 2, "total_tokens": 12, "input_tokens_details": {}}),
            json!({"input_tokens": 10, "output_tokens": 2, "total_tokens": 12, "input_tokens_details": {"cached_tokens": 1.0}}),
            json!({"input_tokens": 10, "output_tokens": 2, "total_tokens": 12, "output_tokens_details": {}}),
            json!({"input_tokens": 10, "output_tokens": 2, "total_tokens": 12, "output_tokens_details": {"reasoning_tokens": 18446744073709551615u64}}),
        ] {
            let response = json!({"id": "bad-source", "usage": usage});
            let original_error = serde_json::from_value::<ResponseCompleted>(response.clone()).unwrap_err();
            let event = serde_json::from_value(json!({"type": "response.completed", "response": response})).unwrap();
            match process_responses_event(event) {
                Err(ResponsesEventError::Api(ApiError::Stream(message))) => {
                    assert_eq!(message, format!("failed to parse ResponseCompleted: {original_error}"));
                }
                _ => panic!("strict error changed"),
            }
        }
    }
}

#[cfg(test)]
mod custom_tool_delta_tests {
    use super::*;

    #[test]
    fn custom_tool_delta_preserves_optional_ids_and_delta() {
        let id_cases = [
            (None, None, None),
            (None, Some(""), Some("")),
            (None, Some("call-value"), Some("call-value")),
            (Some(""), None, Some("")),
            (Some(""), Some(""), Some("")),
            (Some(""), Some("call-value"), Some("")),
            (Some("item-value"), None, Some("item-value")),
            (Some("item-value"), Some(""), Some("item-value")),
            (Some("item-value"), Some("call-value"), Some("item-value")),
        ];
        for (item_id, call_id, expected_item_id) in id_cases {
            for delta in [None, Some(""), Some("delta-value")] {
                let event: ResponsesStreamEvent = serde_json::from_value(serde_json::json!({
                    "type": "response.custom_tool_call_input.delta",
                    "item_id": item_id,
                    "call_id": call_id,
                    "delta": delta,
                }))
                .unwrap();
                let expected = match (delta, expected_item_id) {
                    (Some(delta), Some(item_id)) => Some(ResponseEvent::ToolCallInputDelta {
                        item_id: item_id.to_string(),
                        call_id: call_id.map(str::to_string),
                        delta: delta.to_string(),
                    }),
                    _ => None,
                };
                let actual = process_responses_event(event)
                    .unwrap_or_else(|_| panic!("unexpected error in custom tool delta event"));
                match (actual, expected) {
                    (
                        Some(ResponseEvent::ToolCallInputDelta {
                            item_id,
                            call_id,
                            delta,
                        }),
                        Some(ResponseEvent::ToolCallInputDelta {
                            item_id: expected_item_id,
                            call_id: expected_call_id,
                            delta: expected_delta,
                        }),
                    ) => assert_eq!(
                        (item_id, call_id, delta),
                        (expected_item_id, expected_call_id, expected_delta)
                    ),
                    (None, None) => {}
                    _ => panic!("unexpected event for item_id={item_id:?}, call_id={call_id:?}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod invalid_model_input_tests {
    use super::*;

    #[test]
    fn invalid_request_error_type_is_preserved_even_without_code() {
        let error = Error {
            r#type: Some("invalid_request_error".to_string()),
            code: None,
            param: Some("input[2].arguments".to_string()),
            message: Some("invalid input".to_string()),
        };

        assert!(is_invalid_request_error(&error));
    }
}

#[cfg(test)]
mod gateway_error_retry_tests {
    use super::*;

    fn gateway_error(message: &str) -> ApiError {
        api_error_from_response_error(Error {
            r#type: None,
            code: Some("traex_error".to_string()),
            param: None,
            message: Some(message.to_string()),
        })
    }

    /// `4001` / `ErrParamInvalid` "app is not found" is a recoverable server-side
    /// registration state, not a bad request, so it must re-enter the bounded
    /// retry loop instead of terminating the turn.
    #[test]
    fn param_invalid_gateway_error_is_retryable() {
        let error = gateway_error(
            "trae gateway error (4001): biz error: rpc error: code = ErrParamInvalid \
             desc = We're sorry, the param is invalid. Please try with a valid param., \
             origin err = app is not found",
        );
        let ApiError::Retryable { message, .. } = error else {
            panic!("expected gateway app-not-found error to be retryable");
        };
        assert!(message.contains("ErrParamInvalid"));
    }

    #[test]
    fn rpc_code_gateway_error_is_retryable() {
        let error = gateway_error(
            "trae gateway error: biz error: rpc error: code = ErrParamInvalid desc = bad param",
        );
        assert!(matches!(error, ApiError::Retryable { .. }));
    }

    #[test]
    fn transient_gateway_errors_stay_retryable() {
        for message in [
            "cannot reach trae gateway: error sending request for url \
             (https://copilot-cn.bytedance.net/api/ide/v2/llm_raw_chat)",
            "trae gateway timed out: operation timed out",
            "trae gateway error (5001): rpc error: code = ErrInternal desc = try again later",
            "stream closed before response.completed",
        ] {
            assert!(
                matches!(gateway_error(message), ApiError::Retryable { .. }),
                "expected retryable classification for {message}"
            );
        }
    }

    /// The retryable `else` is now the fallback, so lock the specific classes
    /// that must keep winning ahead of it. A future reordering that let them
    /// fall into the retry path (or, worse, a new catch-all) would fail here.
    #[test]
    fn specific_error_classes_still_win_over_the_retryable_fallback() {
        let classify = |code: Option<&str>, error_type: Option<&str>, message: &str| {
            api_error_from_response_error(Error {
                r#type: error_type.map(str::to_string),
                code: code.map(str::to_string),
                param: None,
                message: Some(message.to_string()),
            })
        };

        assert!(matches!(
            classify(Some("context_length_exceeded"), None, "too long"),
            ApiError::ContextWindowExceeded
        ));
        assert!(matches!(
            classify(Some("insufficient_quota"), None, "quota"),
            ApiError::QuotaExceeded
        ));
        assert!(matches!(
            classify(Some("usage_not_included"), None, "usage"),
            ApiError::UsageNotIncluded
        ));
        assert!(matches!(
            classify(Some("cyber_policy"), None, "policy"),
            ApiError::CyberPolicy { .. }
        ));
        assert!(matches!(
            classify(
                Some("invalid_request_error"),
                None,
                "trae gateway error (4001): rpc error: code = ErrParamInvalid",
            ),
            ApiError::InvalidModelInput(_)
        ));
    }

    #[test]
    fn huge_retry_after_values_do_not_panic_and_are_clamped() {
        let error = api_error_from_response_error(Error {
            r#type: None,
            code: Some("rate_limit_exceeded".to_string()),
            param: None,
            message: Some("Rate limit reached: try again in 99999999999999999999 s".to_string()),
        });
        let ApiError::Retryable { delay, .. } = error else {
            panic!("expected rate limit error to stay retryable");
        };
        let delay = delay.expect("seconds form should still yield a bounded delay");
        assert!(delay > Duration::ZERO);
        assert!(delay <= MAX_RETRY_AFTER_DELAY);

        let error = api_error_from_response_error(Error {
            r#type: None,
            code: Some("rate_limit_exceeded".to_string()),
            param: None,
            message: Some("Rate limit reached: try again in 99999999999999999999 ms".to_string()),
        });
        let ApiError::Retryable { delay, .. } = error else {
            panic!("expected rate limit error to stay retryable");
        };
        let delay = delay.expect("milliseconds form should still yield a bounded delay");
        assert!(delay > Duration::ZERO);
        assert!(delay <= MAX_RETRY_AFTER_DELAY);
    }

    #[test]
    fn retry_after_preserves_normal_provider_delay() {
        let delay = try_parse_retry_after(&Error {
            r#type: None,
            code: Some("rate_limit_exceeded".to_string()),
            param: None,
            message: Some("try again in 1.5s".to_string()),
        });
        assert_eq!(delay, Some(Duration::from_millis(1500)));
    }
}
