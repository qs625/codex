use std::sync::Arc;

use transport_client::HttpTransport;
use transport_client_types::RequestTelemetry;
use http::HeaderMap;
use http::Method;
use model_service_api::ApiError;
use model_service_api::CompactionInput;
use model_service_api::CompactionOutput;
use model_service_api::Provider;
use model_service_api::SharedAuthProvider;
use protocol::models::ResponseItem;
use serde::Deserialize;
use serde_json::Value;
use serde_json::to_value;

use crate::endpoint_session::EndpointSession;

/// Lightweight `/responses/compact` client owned by `model-service`.
pub struct CompactClient<T: HttpTransport> {
    session: EndpointSession<T>,
}

impl<T: HttpTransport> CompactClient<T> {
    pub fn new(transport: T, provider: Provider, auth: SharedAuthProvider) -> Self {
        Self {
            session: EndpointSession::new(transport, provider, auth),
        }
    }

    pub fn with_telemetry(self, request: Option<Arc<dyn RequestTelemetry>>) -> Self {
        Self {
            session: self.session.with_request_telemetry(request),
        }
    }

    fn path() -> &'static str {
        "responses/compact"
    }

    pub async fn compact(
        &self,
        body: Value,
        extra_headers: HeaderMap,
    ) -> Result<CompactionOutput, ApiError> {
        let response = self
            .session
            .execute(Method::POST, Self::path(), extra_headers, Some(body))
            .await?;
        parse_compaction_response(&response.body)
    }

    pub async fn compact_input(
        &self,
        input: &CompactionInput<'_>,
        extra_headers: HeaderMap,
    ) -> Result<CompactionOutput, ApiError> {
        let mut body = to_value(input).map_err(|error| {
            ApiError::Stream(format!("failed to encode compaction input: {error}"))
        })?;
        // Remote compaction currently targets OpenAI-compatible endpoints,
        // which retain the historical omission of plaintext reasoning.
        model_service_api::shape_reasoning_content_for_provider(&mut body, false);
        self.compact(body, extra_headers).await
    }
}

#[derive(Debug, Deserialize)]
struct CompactHistoryResponse {
    output: Vec<ResponseItem>,
}

fn parse_compaction_response(body: &[u8]) -> Result<CompactionOutput, ApiError> {
    let parsed: CompactHistoryResponse = serde_json::from_slice(body)
        .map_err(|error| ApiError::Stream(error.to_string()))?;
    Ok(CompactionOutput {
        output: parsed.output,
        source_usage: protocol::protocol::SourceTokenUsage {
            input_tokens: crate::source_usage::response_input(body),
            cached_input_tokens: crate::source_usage::response_cache(body),
            ..Default::default()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::SourceTokenCount::*;
    use serde_json::json;

    #[test]
    fn source_usage_raw_compact_fields_cannot_add_provider_errors() {
        let usages = [
            r#""usage":{},"usage":{}"#.to_string(),
            r#""usage":1e400"#.to_string(),
            r#""usage":{"input_tokens":1,"input_tokens":2}"#.to_string(),
            format!(r#""usage":{}0{}"#, "[".repeat(200), "]".repeat(200)),
        ];
        for usage in usages {
            let body = format!(r#"{{"output":[],{usage}}}"#);
            let result = parse_compaction_response(body.as_bytes()).unwrap();
            assert!(result.output.is_empty());
            assert_eq!(result.source_usage.input_tokens, protocol::protocol::SourceTokenCount::Invalid);
            let invalid_output = body.replace(r#""output":[]"#, r#""output":false"#);
            let original = serde_json::from_slice::<CompactHistoryResponse>(invalid_output.as_bytes())
                .unwrap_err().to_string();
            match parse_compaction_response(invalid_output.as_bytes()) {
                Err(ApiError::Stream(message)) => assert_eq!(message, original),
                _ => panic!("original output error changed"),
            }
        }
        let result = parse_compaction_response(
            br#"{"output":[],"usage":{"input_tokens":7,"input_tokens_details":{"cached_tokens":1,"cached_tokens":2}}}"#
        ).unwrap();
        assert_eq!(result.source_usage.input_tokens, protocol::protocol::SourceTokenCount::Integer { value: 7 });
        assert_eq!(result.source_usage.cached_input_tokens, protocol::protocol::SourceTokenCount::Invalid);
    }

    #[test]
    fn source_usage_never_adds_compact_output_errors() {
        let cases = [
            (json!(null), Missing, Missing),
            (json!({}), Missing, Missing),
            (json!([]), Invalid, Invalid),
            (json!({"input_tokens": 20}), Integer { value: 20 }, Missing),
            (json!({"input_tokens": -1, "input_tokens_details": {"cached_tokens": 0}}), Integer { value: -1 }, Integer { value: 0 }),
            (json!({"input_tokens": 0, "input_tokens_details": null}), Integer { value: 0 }, Missing),
            (json!({"input_tokens": 20, "input_tokens_details": true}), Integer { value: 20 }, Invalid),
            (json!({"input_tokens": "20", "input_tokens_details": {"cached_tokens": 7}}), Invalid, Integer { value: 7 }),
            (json!({"input_tokens": 1.0, "input_tokens_details": {"cached_tokens": u64::MAX}}), Invalid, Invalid),
        ];
        let output = json!([{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "compacted"}]}]);
        let expected: Vec<ResponseItem> = serde_json::from_value(output.clone()).unwrap();
        for (usage, input, cached) in cases {
            let result = parse_compaction_response(&serde_json::to_vec(&json!({
                "output": output, "usage": usage,
            })).unwrap()).unwrap();
            assert_eq!(result.output, expected);
            assert_eq!(result.source_usage.input_tokens, input);
            assert_eq!(result.source_usage.cached_input_tokens, cached);
        }
        #[derive(Debug, Deserialize)]
        struct OriginalResponse {
            #[allow(dead_code)]
            output: Vec<ResponseItem>,
        }
        for value in [json!({}), json!({"output": false}), json!({"output": [false]})] {
            let body = serde_json::to_vec(&value).unwrap();
            let expected = serde_json::from_slice::<OriginalResponse>(&body).unwrap_err().to_string();
            match parse_compaction_response(&body) {
                Err(ApiError::Stream(message)) => assert_eq!(message, expected),
                _ => panic!("original output error changed"),
            }
        }
    }
}
