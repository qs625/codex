use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseInputItem;
use serde_json::Value as JsonValue;

use crate::LoadableToolSpec;
use crate::ToolPayload;

const TELEMETRY_PREVIEW_MAX_BYTES: usize = 2 * 1024;
const TELEMETRY_PREVIEW_MAX_LINES: usize = 64;
const TELEMETRY_PREVIEW_TRUNCATION_NOTICE: &str = "[... telemetry preview truncated ...]";

/// Model-facing output contract returned by executable tool runtimes.
pub trait ToolOutput: Send {
    fn log_preview(&self, payload: &ToolPayload) -> String {
        telemetry_preview(&response_item_log_text(&self.to_response_item("", payload)))
    }

    fn success_for_logging(&self) -> bool;

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem;

    /// Returns the stable value exposed to `PostToolUse` hooks for this tool output.
    ///
    /// Tool handlers decide whether a tool participates in `PostToolUse`, but
    /// this method lets the output type own any conversion from model-facing
    /// response content to hook-facing data. Returning `None` means the output
    /// should not produce a post-use hook payload, not merely that the tool had
    /// empty output.
    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        None
    }

    fn code_mode_result(&self, payload: &ToolPayload) -> JsonValue {
        response_input_to_code_mode_result(self.to_response_item("", payload))
    }
}

impl<T> ToolOutput for Box<T>
where
    T: ToolOutput + ?Sized,
{
    fn log_preview(&self, payload: &ToolPayload) -> String {
        (**self).log_preview(payload)
    }

    fn success_for_logging(&self) -> bool {
        (**self).success_for_logging()
    }

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem {
        (**self).to_response_item(call_id, payload)
    }

    fn post_tool_use_response(&self, call_id: &str, payload: &ToolPayload) -> Option<JsonValue> {
        (**self).post_tool_use_response(call_id, payload)
    }

    fn code_mode_result(&self, payload: &ToolPayload) -> JsonValue {
        (**self).code_mode_result(payload)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct JsonToolOutput {
    value: JsonValue,
}

impl JsonToolOutput {
    pub fn new(value: JsonValue) -> Self {
        Self { value }
    }
}

impl ToolOutput for JsonToolOutput {
    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem {
        let output = FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text(self.value.to_string()),
            success: Some(true),
        };

        if matches!(payload, ToolPayload::Custom { .. }) {
            return ResponseInputItem::CustomToolCallOutput {
                call_id: call_id.to_string(),
                name: None,
                output,
            };
        }

        ResponseInputItem::FunctionCallOutput {
            call_id: call_id.to_string(),
            output,
        }
    }

    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        Some(self.value.clone())
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> JsonValue {
        self.value.clone()
    }
}

impl ToolOutput for protocol::mcp::CallToolResult {
    fn log_preview(&self, _payload: &ToolPayload) -> String {
        let output = self.as_function_call_output_payload();
        let preview = output
            .body
            .to_text()
            .unwrap_or_else(|| output.to_string());
        telemetry_preview(&preview)
    }

    fn success_for_logging(&self) -> bool {
        self.success()
    }

    fn to_response_item(&self, call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
        ResponseInputItem::McpToolCallOutput {
            call_id: call_id.to_string(),
            output: self.clone(),
        }
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> JsonValue {
        serde_json::to_value(self).unwrap_or_else(|err| {
            JsonValue::String(format!("failed to serialize mcp result: {err}"))
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolSearchOutput {
    pub tools: Vec<LoadableToolSpec>,
}

impl ToolOutput for ToolSearchOutput {
    fn log_preview(&self, _payload: &ToolPayload) -> String {
        let tools = self
            .tools
            .iter()
            .map(|tool| {
                serde_json::to_value(tool).unwrap_or_else(|err| {
                    JsonValue::String(format!("failed to serialize tool_search output: {err}"))
                })
            })
            .collect();
        telemetry_preview(&JsonValue::Array(tools).to_string())
    }

    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
        ResponseInputItem::ToolSearchOutput {
            call_id: call_id.to_string(),
            status: "completed".to_string(),
            execution: "client".to_string(),
            tools: self
                .tools
                .iter()
                .map(|tool| {
                    serde_json::to_value(tool).unwrap_or_else(|err| {
                        JsonValue::String(format!("failed to serialize tool_search output: {err}"))
                    })
                })
                .collect(),
        }
    }
}

fn response_input_to_code_mode_result(response: ResponseInputItem) -> JsonValue {
    match response {
        ResponseInputItem::Message { content, .. } => content_items_to_code_mode_result(
            &content
                .into_iter()
                .map(|item| match item {
                    protocol::models::ContentItem::InputText { text }
                    | protocol::models::ContentItem::OutputText { text } => {
                        FunctionCallOutputContentItem::InputText { text }
                    }
                    protocol::models::ContentItem::InputImage { image_url, detail } => {
                        FunctionCallOutputContentItem::InputImage {
                            image_url,
                            detail: detail.or(Some(DEFAULT_IMAGE_DETAIL)),
                        }
                    }
                })
                .collect::<Vec<_>>(),
        ),
        ResponseInputItem::FunctionCallOutput { output, .. }
        | ResponseInputItem::CustomToolCallOutput { output, .. } => match output.body {
            FunctionCallOutputBody::Text(text) => JsonValue::String(text),
            FunctionCallOutputBody::ContentItems(items) => {
                content_items_to_code_mode_result(&items)
            }
        },
        ResponseInputItem::ToolSearchOutput { tools, .. } => JsonValue::Array(tools),
        ResponseInputItem::McpToolCallOutput { output, .. } => serde_json::to_value(output)
            .unwrap_or_else(|err| {
                JsonValue::String(format!("failed to serialize mcp result: {err}"))
            }),
    }
}

fn response_item_log_text(response: &ResponseInputItem) -> String {
    match response {
        ResponseInputItem::Message { content, .. } => content
            .iter()
            .filter_map(|item| match item {
                protocol::models::ContentItem::InputText { text }
                | protocol::models::ContentItem::OutputText { text }
                    if !text.trim().is_empty() =>
                {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        ResponseInputItem::FunctionCallOutput { output, .. }
        | ResponseInputItem::CustomToolCallOutput { output, .. } => {
            output.body.to_text().unwrap_or_default()
        }
        ResponseInputItem::ToolSearchOutput { tools, .. } => {
            JsonValue::Array(tools.clone()).to_string()
        }
        ResponseInputItem::McpToolCallOutput { output, .. } => output
            .as_function_call_output_payload()
            .body
            .to_text()
            .unwrap_or_default(),
    }
}

/// Bounds tool result telemetry payloads to a compact, UTF-8-safe preview.
pub fn telemetry_preview(content: &str) -> String {
    let truncated_slice = take_bytes_at_char_boundary(content, TELEMETRY_PREVIEW_MAX_BYTES);
    let truncated_by_bytes = truncated_slice.len() < content.len();

    let mut preview = String::new();
    let mut lines_iter = truncated_slice.lines();
    for idx in 0..TELEMETRY_PREVIEW_MAX_LINES {
        match lines_iter.next() {
            Some(line) => {
                if idx > 0 {
                    preview.push('\n');
                }
                preview.push_str(line);
            }
            None => break,
        }
    }
    let truncated_by_lines = lines_iter.next().is_some();

    if !truncated_by_bytes && !truncated_by_lines {
        return content.to_string();
    }

    if preview.len() < truncated_slice.len()
        && truncated_slice
            .as_bytes()
            .get(preview.len())
            .is_some_and(|byte| *byte == b'\n')
    {
        preview.push('\n');
    }

    if !preview.is_empty() && !preview.ends_with('\n') {
        preview.push('\n');
    }
    preview.push_str(TELEMETRY_PREVIEW_TRUNCATION_NOTICE);

    preview
}

fn take_bytes_at_char_boundary(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn content_items_to_code_mode_result(items: &[FunctionCallOutputContentItem]) -> JsonValue {
    JsonValue::String(
        items
            .iter()
            .filter_map(|item| match item {
                FunctionCallOutputContentItem::InputText { text } if !text.trim().is_empty() => {
                    Some(text.as_str())
                }
                FunctionCallOutputContentItem::InputImage { image_url, .. }
                    if !image_url.trim().is_empty() =>
                {
                    Some(image_url.as_str())
                }
                FunctionCallOutputContentItem::InputText { .. }
                | FunctionCallOutputContentItem::InputImage { .. } => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JsonSchema;
    use crate::ResponsesApiTool;
    use protocol::models::SearchToolCallParams;

    #[test]
    fn content_items_preserve_code_mode_string_contract() {
        let text = |text: &str| FunctionCallOutputContentItem::InputText {
            text: text.to_owned(),
        };
        let image = |url: &str| FunctionCallOutputContentItem::InputImage {
            image_url: url.to_owned(),
            detail: None,
        };
        let cases = [
            (vec![], ""),
            (vec![text(""), text("\u{2003}\u{00a0}"), image(" \t\n")], ""),
            (vec![image(" image ")], " image "),
            (
                vec![
                    text(" first \n"),
                    text("\u{2003}"),
                    image(" image "),
                    text("last\nline"),
                    image(""),
                    text(" first \n"),
                ],
                " first \n\n image \nlast\nline\n first \n",
            ),
        ];
        for (items, expected) in cases {
            assert_eq!(
                content_items_to_code_mode_result(&items),
                JsonValue::String(expected.to_owned())
            );
        }
    }

    #[test]
    fn default_code_mode_result_preserves_content_response_contract() {
        struct ContentResponse(ResponseInputItem);

        impl ToolOutput for ContentResponse {
            fn success_for_logging(&self) -> bool {
                true
            }

            fn to_response_item(&self, _call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
                self.0.clone()
            }
        }

        let items = vec![
            FunctionCallOutputContentItem::InputText {
                text: " first \n".to_owned(),
            },
            FunctionCallOutputContentItem::InputImage {
                image_url: " image ".to_owned(),
                detail: None,
            },
            FunctionCallOutputContentItem::InputText {
                text: "\u{2003}".to_owned(),
            },
        ];
        let output = FunctionCallOutputPayload {
            body: FunctionCallOutputBody::ContentItems(items),
            success: Some(true),
        };
        let responses = [
            ResponseInputItem::FunctionCallOutput {
                call_id: "function-call".to_owned(),
                output: output.clone(),
            },
            ResponseInputItem::CustomToolCallOutput {
                call_id: "custom-call".to_owned(),
                name: None,
                output,
            },
        ];
        let payload = ToolPayload::Function {
            arguments: "{}".to_owned(),
        };
        for response in responses {
            let fixture = ContentResponse(response);
            let result: &dyn ToolOutput = &fixture;
            assert_eq!(
                result.code_mode_result(&payload),
                JsonValue::String(" first \n\n image ".to_owned())
            );
        }
    }

    #[test]
    fn json_tool_output_preserves_response_and_hook_contracts() {
        let value = serde_json::json!({
            "count": 3,
            "items": [null, false, {"message": "nested output"}]
        });
        let output = JsonToolOutput::new(value.clone());
        let output: &dyn ToolOutput = &output;
        let expected_body = r#"{"count":3,"items":[null,false,{"message":"nested output"}]}"#;
        let function_payload = ToolPayload::Function {
            arguments: "{}".to_string(),
        };
        let custom_payload = ToolPayload::Custom {
            input: "custom input".to_string(),
        };

        for _ in 0..2 {
            assert!(output.success_for_logging());
            assert_eq!(
                output.to_response_item("function-call", &function_payload),
                ResponseInputItem::FunctionCallOutput {
                    call_id: "function-call".to_string(),
                    output: FunctionCallOutputPayload {
                        body: FunctionCallOutputBody::Text(expected_body.to_string()),
                        success: Some(true),
                    },
                }
            );
            assert_eq!(
                output.to_response_item("custom-call", &custom_payload),
                ResponseInputItem::CustomToolCallOutput {
                    call_id: "custom-call".to_string(),
                    name: None,
                    output: FunctionCallOutputPayload {
                        body: FunctionCallOutputBody::Text(expected_body.to_string()),
                        success: Some(true),
                    },
                }
            );
            for payload in [&function_payload, &custom_payload] {
                assert_eq!(
                    output.post_tool_use_response("hook-call", payload),
                    Some(value.clone())
                );
                assert_eq!(output.code_mode_result(payload), value);
            }
        }
    }

    #[test]
    fn tool_search_payloads_roundtrip_as_tool_search_outputs() {
        let payload = ToolPayload::ToolSearch {
            arguments: SearchToolCallParams {
                query: "calendar".to_string(),
                limit: None,
                server: None,
            },
        };
        let response = ToolSearchOutput {
            tools: vec![LoadableToolSpec::Function(ResponsesApiTool {
                name: "create_event".to_string(),
                description: String::new(),
                strict: false,
                defer_loading: Some(true),
                parameters: JsonSchema::object(
                    /*properties*/ Default::default(),
                    /*required*/ None,
                    /*additional_properties*/ None,
                ),
                output_schema: None,
            })],
        }
        .to_response_item("search-1", &payload);

        match response {
            ResponseInputItem::ToolSearchOutput {
                call_id,
                status,
                execution,
                tools,
            } => {
                assert_eq!(call_id, "search-1");
                assert_eq!(status, "completed");
                assert_eq!(execution, "client");
                assert_eq!(
                    tools,
                    vec![serde_json::json!({
                        "type": "function",
                        "name": "create_event",
                        "description": "",
                        "strict": false,
                        "defer_loading": true,
                        "parameters": {
                            "type": "object",
                            "properties": {}
                        }
                    })]
                );
            }
            other => panic!("expected ToolSearchOutput, got {other:?}"),
        }
    }
}
