use super::ApiError;
use super::error::attach_invalid_model_input_source;
use super::error::parse_invalid_model_input_error;
use super::rate_limits::parse_promo_message;
use super::rate_limits::parse_rate_limit_for_limit;
use super::response_debug_context::extract_header;
use super::response_debug_context::extract_request_id;
use super::response_debug_context::extract_x_error_json_code;
use chrono::DateTime;
use chrono::Utc;
use http::HeaderMap;
use protocol::auth::PlanType;
use protocol::error::ProtocolErr;
use protocol::error::ModelInputItemReference;
use protocol::error::RetryLimitReachedError;
use protocol::error::UnexpectedResponseError;
use protocol::error::UsageLimitReachedError;
use protocol::error::is_local_proxy_body_limit;
use serde::Deserialize;
use serde_json::Value;
use transport_client_types::TransportError;

pub fn attach_model_input_source(
    error: &mut ApiError,
    sources: &[Option<ModelInputItemReference>],
) {
    if let ApiError::InvalidModelInput(details) = error {
        attach_invalid_model_input_source(details, sources);
        return;
    }

    let parsed = match error {
        ApiError::Transport(TransportError::Http {
            status,
            body: Some(body),
            ..
        }) if *status == http::StatusCode::BAD_REQUEST
            && !body.contains("The image data you provided does not represent a valid image") =>
        {
            let parsed = parse_invalid_model_input_error(body);
            parsed.filter(|details| details.code.as_deref() != Some(CYBER_POLICY_ERROR_CODE))
        }
        _ => None,
    };
    if let Some(mut details) = parsed {
        attach_invalid_model_input_source(&mut details, sources);
        *error = ApiError::InvalidModelInput(details);
    }
}

pub fn map_api_error(err: ApiError) -> ProtocolErr {
    match err {
        ApiError::ContextWindowExceeded => ProtocolErr::ContextWindowExceeded,
        ApiError::RequestBodyTooLarge { bytes, limit } => {
            ProtocolErr::RequestBodyTooLarge { bytes, limit }
        }
        ApiError::QuotaExceeded => ProtocolErr::QuotaExceeded,
        ApiError::UsageNotIncluded => ProtocolErr::UsageNotIncluded,
        ApiError::Retryable { message, delay } => ProtocolErr::Stream(message, delay),
        ApiError::Stream(msg) => ProtocolErr::Stream(msg, None),
        ApiError::ServerOverloaded => ProtocolErr::ServerOverloaded,
        ApiError::Api { status, message } => ProtocolErr::UnexpectedStatus(UnexpectedResponseError {
            status,
            body: message,
            url: None,
            cf_ray: None,
            request_id: None,
            identity_authorization_error: None,
            identity_error_code: None,
        }),
        ApiError::InvalidRequest { message } => ProtocolErr::InvalidRequest(message),
        ApiError::InvalidModelInput(error) => ProtocolErr::InvalidModelInput(error),
        ApiError::CyberPolicy { message } => ProtocolErr::CyberPolicy { message },
        ApiError::Transport(transport) => match transport {
            TransportError::Http {
                status,
                url,
                headers,
                body,
            } => {
                let body_text = body.unwrap_or_default();

                if status == http::StatusCode::SERVICE_UNAVAILABLE
                    && let Ok(value) = serde_json::from_str::<serde_json::Value>(&body_text)
                    && matches!(
                        value
                            .get("error")
                            .and_then(|error| error.get("code"))
                            .and_then(serde_json::Value::as_str),
                        Some("server_is_overloaded" | "slow_down")
                    )
                {
                    return ProtocolErr::ServerOverloaded;
                }

                if status == http::StatusCode::BAD_REQUEST {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&body_text)
                        && let Some(error) = parsed.get("error")
                        && error.get("code").and_then(Value::as_str)
                            == Some(CYBER_POLICY_ERROR_CODE)
                    {
                        let message = error
                            .get("message")
                            .and_then(Value::as_str)
                            .filter(|message| !message.trim().is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| CYBER_POLICY_FALLBACK_MESSAGE.to_string());
                        ProtocolErr::CyberPolicy { message }
                    } else if body_text
                        .contains("The image data you provided does not represent a valid image")
                    {
                        ProtocolErr::InvalidImageRequest()
                    } else if let Some(error) = parse_invalid_model_input_error(&body_text) {
                        ProtocolErr::InvalidModelInput(error)
                    } else {
                        ProtocolErr::InvalidRequest(body_text)
                    }
                } else if status == http::StatusCode::INTERNAL_SERVER_ERROR {
                    ProtocolErr::InternalServerError
                } else if status == http::StatusCode::TOO_MANY_REQUESTS {
                    if let Ok(err) = serde_json::from_str::<UsageErrorResponse>(&body_text) {
                        if err.error.error_type.as_deref() == Some("usage_limit_reached") {
                            let limit_id = extract_header(headers.as_ref(), ACTIVE_LIMIT_HEADER);
                            let rate_limits = headers.as_ref().and_then(|map| {
                                parse_rate_limit_for_limit(map, limit_id.as_deref())
                            });
                            let promo_message = headers.as_ref().and_then(parse_promo_message);
                            let resets_at = err
                                .error
                                .resets_at
                                .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0));
                            return ProtocolErr::UsageLimitReached(UsageLimitReachedError {
                                plan_type: err.error.plan_type,
                                resets_at,
                                rate_limits: rate_limits.map(Box::new),
                                promo_message,
                            });
                        } else if err.error.error_type.as_deref() == Some("usage_not_included") {
                            return ProtocolErr::UsageNotIncluded;
                        }
                    }

                    ProtocolErr::RetryLimit(RetryLimitReachedError {
                        status,
                        request_id: extract_request_tracking_id(headers.as_ref()),
                    })
                } else if status == http::StatusCode::PAYLOAD_TOO_LARGE
                    && is_context_window_overflow_body(&body_text)
                {
                    // A 413 is normally a permanent request-size failure, but some
                    // providers reuse it for "context length exceeded". Only that
                    // specific signal may enter the bounded auto-compaction path;
                    // any other 413 stays a terminal client error.
                    ProtocolErr::ContextWindowExceeded
                } else if status == http::StatusCode::PAYLOAD_TOO_LARGE
                    && is_local_proxy_body_limit(&body_text)
                {
                    // The installed-state local proxy rejects an oversized
                    // request body with `Failed to buffer the request body:
                    // length limit exceeded` before the provider sees it. The
                    // body is too large to send, which is recoverable by
                    // compacting history exactly like a configured byte limit,
                    // so it must not stay a terminal 413. Any other 413 (for
                    // example a generic `Payload Too Large` with no size
                    // signal) remains a terminal client error below.
                    ProtocolErr::LocalProxyBodyLimit(UnexpectedResponseError {
                        status,
                        body: body_text,
                        url,
                        cf_ray: extract_header(headers.as_ref(), CF_RAY_HEADER),
                        request_id: extract_request_id(headers.as_ref()),
                        identity_authorization_error: extract_header(
                            headers.as_ref(),
                            X_OPENAI_AUTHORIZATION_ERROR_HEADER,
                        ),
                        identity_error_code: extract_x_error_json_code(headers.as_ref()),
                    })
                } else {
                    ProtocolErr::UnexpectedStatus(UnexpectedResponseError {
                        status,
                        body: body_text,
                        url,
                        cf_ray: extract_header(headers.as_ref(), CF_RAY_HEADER),
                        request_id: extract_request_id(headers.as_ref()),
                        identity_authorization_error: extract_header(
                            headers.as_ref(),
                            X_OPENAI_AUTHORIZATION_ERROR_HEADER,
                        ),
                        identity_error_code: extract_x_error_json_code(headers.as_ref()),
                    })
                }
            }
            TransportError::RetryLimit => ProtocolErr::RetryLimit(RetryLimitReachedError {
                status: http::StatusCode::INTERNAL_SERVER_ERROR,
                request_id: None,
            }),
            TransportError::Timeout => ProtocolErr::Timeout,
            TransportError::Network(msg) | TransportError::Build(msg) => {
                ProtocolErr::Stream(msg, None)
            }
        },
        ApiError::RateLimit(msg) => ProtocolErr::Stream(msg, None),
    }
}

const ACTIVE_LIMIT_HEADER: &str = "x-codex-active-limit";
const CF_RAY_HEADER: &str = "cf-ray";
const X_OPENAI_AUTHORIZATION_ERROR_HEADER: &str = "x-openai-authorization-error";
const CYBER_POLICY_ERROR_CODE: &str = "cyber_policy";
const CYBER_POLICY_FALLBACK_MESSAGE: &str =
    "This request has been flagged for possible cybersecurity risk.";

/// Provider error codes that mean "the prompt did not fit the context window".
const CONTEXT_WINDOW_ERROR_CODES: &[&str] = &[
    "context_length_exceeded",
    "context_window_exceeded",
    "string_above_max_length",
    "input_too_long",
    "prompt_too_long",
];

/// Whole-word (case-insensitive) phrases some providers put in the message
/// instead of a machine-readable code.
const CONTEXT_WINDOW_MESSAGE_PHRASES: &[&str] = &[
    "context length",
    "context window",
    "maximum context",
    "too many tokens",
    "prompt is too long",
    "input is too long",
    "request too large for model context",
];

/// Whether a 413 body is really a context-window overflow.
///
/// Deliberately narrow: an explicit error `code`/`type` wins, and message text
/// is only accepted as a whole-word phrase so a generic "payload too large"
/// body can never be mistaken for an overflow and trigger compaction.
///
/// The installed-state failure that motivated the 413 fix was *not* an
/// overflow: `unexpected status 413 Payload Too Large: Failed to buffer the
/// request body: length limit exceeded, url http://127.0.0.1:8766/v1/responses`
/// is the local proxy rejecting a request body it could not buffer. That body
/// matches none of the phrases below; it is mapped to the recoverable
/// `LocalProxyBodyLimit` variant instead of a terminal 413.
fn is_context_window_overflow_body(body: &str) -> bool {
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        let error = parsed.get("error").unwrap_or(&parsed);
        for field in ["code", "type"] {
            if let Some(code) = error.get(field).and_then(Value::as_str)
                && CONTEXT_WINDOW_ERROR_CODES
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(code))
            {
                return true;
            }
        }
    }
    contains_whole_word_phrase(body, CONTEXT_WINDOW_MESSAGE_PHRASES)
}

/// Case-insensitive whole-word phrase search.
///
/// A match must start and end on a non-alphanumeric boundary so that e.g.
/// "context length" does not match "context lengthsunknown" or a word that
/// merely contains the phrase as a substring.
fn contains_whole_word_phrase(haystack: &str, phrases: &[&str]) -> bool {
    let haystack = haystack.to_ascii_lowercase();
    phrases.iter().any(|phrase| {
        let phrase = phrase.to_ascii_lowercase();
        let mut from = 0;
        while let Some(offset) = haystack[from..].find(&phrase) {
            let start = from + offset;
            let end = start + phrase.len();
            let before_ok = start == 0
                || !haystack[..start]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            let after_ok = end == haystack.len()
                || !haystack[end..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            if before_ok && after_ok {
                return true;
            }
            from = start + phrase.len();
        }
        false
    })
}

#[cfg(test)]
#[path = "api_bridge_tests.rs"]
mod tests;

fn extract_request_tracking_id(headers: Option<&HeaderMap>) -> Option<String> {
    extract_request_id(headers).or_else(|| extract_header(headers, CF_RAY_HEADER))
}

#[derive(Debug, Deserialize)]
struct UsageErrorResponse {
    error: UsageErrorBody,
}

#[derive(Debug, Deserialize)]
struct UsageErrorBody {
    #[serde(rename = "type")]
    error_type: Option<String>,
    plan_type: Option<PlanType>,
    resets_at: Option<i64>,
}
