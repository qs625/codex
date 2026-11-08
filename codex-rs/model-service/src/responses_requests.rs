use model_service_api::ApiError;
use protocol::error::InvalidModelInputError;
use protocol::error::ModelInputItemReference;
use protocol::models::ResponseItem;
use serde_json::Value;

// Responses accepts model-emitted structured items as output more permissively than it validates
// the same items when they return as the next request's input. Keep this conservative local guard
// bounded to the known recursive object-key failure class; unknown constraints still use the
// provider's structured invalid-input recovery path.
//
// The provider reports this as a string-length limit without documenting whether non-ASCII names
// are measured in Unicode scalar values or encoded bytes. Enforce the encoded-byte bound, which
// also enforces the scalar bound because every UTF-8 scalar uses at least one byte. The local
// preflight is never wider than either interpretation of the provider's 256-length contract.
const MAX_STRUCTURED_JSON_PROPERTY_NAME_LENGTH: usize = 256;
const INVALID_PROPERTY_NAME_CODE: &str = "property_name_above_max_length";

pub(crate) fn validate_responses_input_items(
    input: &[ResponseItem],
    sources: &[Option<ModelInputItemReference>],
) -> Result<(), ApiError> {
    for (index, item) in input.iter().enumerate() {
        let Some((field, value)) = structured_model_output_value(item) else {
            continue;
        };
        if !contains_oversized_property_name(&value) {
            continue;
        }
        return Err(ApiError::InvalidModelInput(InvalidModelInputError {
            message: format!(
                "Historical structured model output contains a JSON property name above the \
                 provider maximum length of {MAX_STRUCTURED_JSON_PROPERTY_NAME_LENGTH}."
            ),
            error_type: Some("invalid_request_error".to_string()),
            code: Some(INVALID_PROPERTY_NAME_CODE.to_string()),
            param: Some(format!("input[{index}].{field}.<oversized_property_name>")),
            input_index: Some(index),
            source: sources.get(index).cloned().flatten(),
        }));
    }
    Ok(())
}

fn structured_model_output_value(item: &ResponseItem) -> Option<(&'static str, Value)> {
    match item {
        ResponseItem::FunctionCall { arguments, .. } => serde_json::from_str(arguments)
            .ok()
            .map(|value| ("arguments", value)),
        ResponseItem::ToolSearchCall { arguments, .. } => Some(("arguments", arguments.clone())),
        ResponseItem::CustomToolCall { input, .. } => serde_json::from_str(input)
            .ok()
            .map(|value| ("input", value)),
        ResponseItem::LocalShellCall { action, .. } => serde_json::to_value(action)
            .ok()
            .map(|value| ("action", value)),
        _ => None,
    }
}

fn contains_oversized_property_name(value: &Value) -> bool {
    fn property_name_exceeds_provider_limit(name: &str) -> bool {
        name.len() > MAX_STRUCTURED_JSON_PROPERTY_NAME_LENGTH
    }

    fn visit(value: &Value) -> bool {
        match value {
            Value::Object(object) => {
                for (name, value) in object {
                    if property_name_exceeds_provider_limit(name) {
                        return true;
                    }
                    if visit(value) {
                        return true;
                    }
                }
                false
            }
            Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }

    visit(value)
}

pub(crate) fn attach_item_ids(payload_json: &mut Value, original_items: &[ResponseItem]) {
    let Some(input_value) = payload_json.get_mut("input") else {
        return;
    };
    let Value::Array(items) = input_value else {
        return;
    };

    for (value, item) in items.iter_mut().zip(original_items.iter()) {
        if let ResponseItem::Reasoning { id, .. }
        | ResponseItem::Message { id: Some(id), .. }
        | ResponseItem::WebSearchCall { id: Some(id), .. }
        | ResponseItem::FunctionCall { id: Some(id), .. }
        | ResponseItem::ToolSearchCall { id: Some(id), .. }
        | ResponseItem::LocalShellCall { id: Some(id), .. }
        | ResponseItem::CustomToolCall { id: Some(id), .. } = item
        {
            if id.is_empty() {
                continue;
            }

            if let Some(obj) = value.as_object_mut() {
                obj.insert("id".to_string(), Value::String(id.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::error::ModelInputItemKind;
    use protocol::models::ContentItem;
    use protocol::models::ReasoningItemContent;
    use protocol::models::ReasoningItemReasoningSummary;

    fn target() -> ModelInputItemReference {
        ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: "call-1".to_string(),
        }
    }

    fn reasoning(content: ReasoningItemContent) -> ResponseItem {
        ResponseItem::Reasoning {
            id: "reasoning-1".to_string(),
            summary: vec![ReasoningItemReasoningSummary::SummaryText {
                text: "summary".to_string(),
            }],
            content: Some(vec![content]),
            encrypted_content: None,
        }
    }

    #[test]
    fn provider_shaping_replays_deepseek_reasoning_text_and_preserves_openai_contract() {
        let input = vec![reasoning(ReasoningItemContent::ReasoningText {
            text: "think before tool".to_string(),
        })];
        let mut deepseek = serde_json::json!({ "input": input });
        let mut openai = deepseek.clone();

        model_service_api::shape_reasoning_content_for_provider(&mut deepseek, true);
        model_service_api::shape_reasoning_content_for_provider(&mut openai, false);

        assert_eq!(
            deepseek["input"][0]["content"],
            serde_json::json!([{
                "type": "reasoning_text",
                "text": "think before tool"
            }])
        );
        assert!(openai["input"][0].get("content").is_none());
    }

    #[test]
    fn provider_shaping_keeps_non_reasoning_text_content() {
        let input = vec![reasoning(ReasoningItemContent::Text {
            text: "provider-visible text".to_string(),
        })];
        let mut payload = serde_json::json!({ "input": input });

        model_service_api::shape_reasoning_content_for_provider(&mut payload, false);

        assert_eq!(
            payload["input"][0]["content"],
            serde_json::json!([{
                "type": "text",
                "text": "provider-visible text"
            }])
        );
    }

    #[test]
    fn preflight_rejects_ascii_property_names_from_257_through_1024_with_exact_source() {
        for length in [257, 512, 1_024] {
            let oversized_name = "x".repeat(length);
            let input = vec![ResponseItem::FunctionCall {
                id: None,
                name: "lookup".to_string(),
                namespace: None,
                arguments: serde_json::json!({
                    "outer": {
                        (oversized_name): true
                    }
                })
                .to_string(),
                call_id: "call-1".to_string(),
            }];
            let sources = vec![Some(target())];

            let error = validate_responses_input_items(&input, &sources)
                .expect_err("oversized property should be rejected before transport");
            let ApiError::InvalidModelInput(details) = error else {
                panic!("expected structured invalid model input");
            };
            assert_eq!(details.input_index, Some(0));
            assert_eq!(details.source, Some(target()));
            assert_eq!(
                details.code.as_deref(),
                Some("property_name_above_max_length")
            );
            assert_eq!(
                details.param.as_deref(),
                Some("input[0].arguments.<oversized_property_name>")
            );
        }
    }

    #[test]
    fn preflight_allows_ascii_property_name_at_provider_limit() {
        let property_name = "x".repeat(256);
        let input = vec![ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: serde_json::json!({(property_name): true}).to_string(),
            call_id: "call-1".to_string(),
        }];

        assert!(validate_responses_input_items(&input, &[Some(target())]).is_ok());
    }

    #[test]
    fn preflight_conservatively_enforces_multibyte_property_name_boundary() {
        let accepted_name = "界".repeat(85);
        assert_eq!(accepted_name.chars().count(), 85);
        assert_eq!(accepted_name.len(), 255);
        let accepted = vec![ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: serde_json::json!({(accepted_name): true}).to_string(),
            call_id: "call-1".to_string(),
        }];
        assert!(validate_responses_input_items(&accepted, &[Some(target())]).is_ok());

        let rejected_name = "界".repeat(86);
        assert_eq!(rejected_name.chars().count(), 86);
        assert_eq!(rejected_name.len(), 258);
        let rejected = vec![ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: serde_json::json!({(rejected_name): true}).to_string(),
            call_id: "call-1".to_string(),
        }];
        let error = validate_responses_input_items(&rejected, &[Some(target())])
            .expect_err("conservative preflight should reject a multibyte name above 256 bytes");
        assert!(matches!(error, ApiError::InvalidModelInput(_)));
    }

    #[test]
    fn preflight_checks_encoded_key_boundaries_inside_arrays_and_objects() {
        for unit in ["x", "é", "界", "😀", "e\u{301}", "\0"] {
            for bytes in [255, 256, 257, 258] {
                let key = format!(
                    "{}{}",
                    unit.repeat(bytes / unit.len()),
                    "x".repeat(bytes % unit.len())
                );
                assert_eq!(key.len(), bytes);
                let input = [ResponseItem::FunctionCall {
                    id: None,
                    name: "lookup".to_string(),
                    namespace: None,
                    arguments: serde_json::json!({"outer": [{"inner": {(key): true}}]}).to_string(),
                    call_id: "call-1".to_string(),
                }];
                let result = validate_responses_input_items(&input, &[]);
                if bytes <= 256 {
                    assert!(result.is_ok(), "unit {unit:?}, bytes {bytes}");
                } else {
                    assert!(
                        matches!(result, Err(ApiError::InvalidModelInput(_))),
                        "unit {unit:?}, bytes {bytes}"
                    );
                }
            }
        }
        let input = [ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: r#"{"":[{"":true}]}"#.to_string(),
            call_id: "call-1".to_string(),
        }];
        assert!(validate_responses_input_items(&input, &[]).is_ok());
    }

    #[test]
    fn preflight_preserves_first_bad_item_and_complete_error_with_sparse_sources() {
        let call = |arguments: String, call_id: &str| ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments,
            call_id: call_id.to_string(),
        };
        let input = [
            call(r#"{"valid":true}"#.to_string(), "valid"),
            call("{".to_string(), "malformed"),
            call(
                serde_json::json!({"outer": [{("x".repeat(257)): true}]}).to_string(),
                "first-bad",
            ),
            call(
                serde_json::json!({("y".repeat(258)): true}).to_string(),
                "second-bad",
            ),
        ];
        let reference = ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: "first-bad".to_string(),
        };
        for (sources, expected_source) in [
            (vec![Some(target())], None),
            (vec![Some(target()), None, None], None),
            (
                vec![Some(target()), None, Some(reference.clone())],
                Some(reference),
            ),
        ] {
            let error = validate_responses_input_items(&input, &sources).unwrap_err();
            let ApiError::InvalidModelInput(details) = error else {
                panic!("expected structured invalid model input");
            };
            assert_eq!(
                details,
                InvalidModelInputError {
                    message: "Historical structured model output contains a JSON property name above the provider maximum length of 256.".to_string(),
                    error_type: Some("invalid_request_error".to_string()),
                    code: Some("property_name_above_max_length".to_string()),
                    param: Some("input[2].arguments.<oversized_property_name>".to_string()),
                    input_index: Some(2),
                    source: expected_source,
                }
            );
        }
    }

    #[test]
    fn preflight_does_not_parse_json_looking_assistant_text() {
        let oversized_name = "x".repeat(1_872);
        let input = vec![ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: serde_json::json!({(oversized_name): true}).to_string(),
            }],
            phase: None,
        }];

        assert!(validate_responses_input_items(&input, &[None]).is_ok());
    }
}
