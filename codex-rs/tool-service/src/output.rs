use context_manager::truncate_function_output_payload;
use utils_output_truncation::TruncationPolicy;
use utils_output_truncation::formatted_truncate_text;
use command_service_api::resolve_max_tokens;
use protocol::exec_output::ExecToolCallOutput;
use protocol::mcp::CallToolResult;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseInputItem;
use protocol::models::function_call_output_content_items_to_text;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::time::Duration;
use tool_config::sanitize_original_image_detail;
use tool_service_api::ToolOutput;
use tool_service_api::ToolPayload;

#[derive(Clone, Debug)]
pub(crate) struct McpToolOutput {
    pub(crate) result: CallToolResult,
    pub(crate) tool_input: JsonValue,
    pub(crate) wall_time: Duration,
    pub(crate) original_image_detail_supported: bool,
    pub(crate) truncation_policy: TruncationPolicy,
}

impl ToolOutput for McpToolOutput {
    fn success_for_logging(&self) -> bool {
        self.result.success()
    }

    fn to_response_item(&self, call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
        ResponseInputItem::FunctionCallOutput {
            call_id: call_id.to_string(),
            output: self.response_payload(),
        }
    }

    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        serde_json::to_value(&self.result).ok()
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> JsonValue {
        serde_json::to_value(&self.result).unwrap_or_else(|err| {
            JsonValue::String(format!("failed to serialize mcp result: {err}"))
        })
    }
}

impl McpToolOutput {
    fn response_payload(&self) -> FunctionCallOutputPayload {
        let mut payload = self.result.as_function_call_output_payload();
        if let Some(items) = payload.content_items_mut() {
            sanitize_original_image_detail(self.original_image_detail_supported, items);
        }

        let header = format!(
            "Wall time: {:.4} seconds\nOutput:",
            self.wall_time.as_secs_f64()
        );
        match &mut payload.body {
            FunctionCallOutputBody::Text(text) => {
                if text.is_empty() {
                    *text = header;
                } else {
                    *text = format!("{header}\n{text}");
                }
            }
            FunctionCallOutputBody::ContentItems(items) => {
                items.insert(0, FunctionCallOutputContentItem::InputText { text: header });
            }
        }
        truncate_function_output_payload(&payload, self.truncation_policy * 1.2)
    }
}

pub(crate) struct FunctionToolOutput {
    pub(crate) body: Vec<FunctionCallOutputContentItem>,
    pub(crate) success: Option<bool>,
    pub(crate) post_tool_use_response: Option<JsonValue>,
}

impl FunctionToolOutput {
    pub(crate) fn from_text(text: String, success: Option<bool>) -> Self {
        Self {
            body: vec![FunctionCallOutputContentItem::InputText { text }],
            success,
            post_tool_use_response: None,
        }
    }

    pub(crate) fn from_content(
        body: Vec<FunctionCallOutputContentItem>,
        success: Option<bool>,
    ) -> Self {
        Self {
            body,
            success,
            post_tool_use_response: None,
        }
    }

    pub(crate) fn into_text(self) -> String {
        function_call_output_content_items_to_text(&self.body).unwrap_or_default()
    }
}

impl ToolOutput for FunctionToolOutput {
    fn success_for_logging(&self) -> bool {
        self.success.unwrap_or(true)
    }

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem {
        function_tool_response(call_id, payload, self.body.clone(), self.success)
    }

    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        self.post_tool_use_response.clone()
    }
}

pub(crate) struct ApplyPatchToolOutput {
    pub(crate) text: String,
}

impl ApplyPatchToolOutput {
    pub(crate) fn from_text(text: String) -> Self {
        Self { text }
    }
}

impl ToolOutput for ApplyPatchToolOutput {
    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem {
        function_tool_response(
            call_id,
            payload,
            vec![FunctionCallOutputContentItem::InputText {
                text: self.text.clone(),
            }],
            Some(true),
        )
    }

    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        Some(JsonValue::String(self.text.clone()))
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> JsonValue {
        JsonValue::Object(serde_json::Map::new())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExecCommandToolOutput {
    pub(crate) event_call_id: String,
    pub(crate) chunk_id: String,
    pub(crate) wall_time: Duration,
    pub(crate) raw_output: Vec<u8>,
    pub(crate) max_output_tokens: Option<usize>,
    pub(crate) process_id: Option<i32>,
    pub(crate) exit_code: Option<i32>,
    pub(crate) original_token_count: Option<usize>,
    pub(crate) hook_command: Option<String>,
}

impl ToolOutput for ExecCommandToolOutput {
    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, payload: &ToolPayload) -> ResponseInputItem {
        function_tool_response(
            call_id,
            payload,
            vec![FunctionCallOutputContentItem::InputText {
                text: self.response_text(),
            }],
            Some(true),
        )
    }

    fn post_tool_use_response(&self, _call_id: &str, _payload: &ToolPayload) -> Option<JsonValue> {
        if self.process_id.is_some() || self.hook_command.is_none() {
            return None;
        }
        Some(JsonValue::String(self.truncated_output()))
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> JsonValue {
        #[derive(Serialize)]
        struct ExecCodeModeResult {
            #[serde(skip_serializing_if = "Option::is_none")]
            chunk_id: Option<String>,
            wall_time_seconds: f64,
            #[serde(skip_serializing_if = "Option::is_none")]
            exit_code: Option<i32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            command_id: Option<i32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            original_token_count: Option<usize>,
            output: String,
        }

        serde_json::to_value(ExecCodeModeResult {
            chunk_id: (!self.chunk_id.is_empty()).then(|| self.chunk_id.clone()),
            wall_time_seconds: self.wall_time.as_secs_f64(),
            exit_code: self.exit_code,
            command_id: self.process_id,
            original_token_count: self.original_token_count,
            output: self.truncated_output(),
        })
        .unwrap_or_else(|err| JsonValue::String(format!("failed to serialize exec result: {err}")))
    }
}

impl ExecCommandToolOutput {
    fn truncated_output(&self) -> String {
        let text = String::from_utf8_lossy(&self.raw_output).to_string();
        let max_tokens = resolve_max_tokens(self.max_output_tokens);
        formatted_truncate_text(&text, TruncationPolicy::Tokens(max_tokens))
    }

    fn response_text(&self) -> String {
        let mut sections = Vec::new();
        if !self.chunk_id.is_empty() {
            sections.push(format!("Chunk ID: {}", self.chunk_id));
        }
        sections.push(format!(
            "Wall time: {:.4} seconds",
            self.wall_time.as_secs_f64()
        ));
        if let Some(exit_code) = self.exit_code {
            sections.push(format!("Process exited with code {exit_code}"));
        }
        if let Some(process_id) = self.process_id {
            sections.push(format!("Process running with command ID {process_id}"));
        }
        if let Some(original_token_count) = self.original_token_count {
            sections.push(format!("Original token count: {original_token_count}"));
        }
        sections.push("Output:".to_string());
        sections.push(self.truncated_output());
        sections.join("\n")
    }
}

pub(crate) fn format_exec_output_for_model_structured(
    exec_output: &ExecToolCallOutput,
    truncation_policy: TruncationPolicy,
) -> String {
    #[derive(Serialize)]
    struct ExecMetadata {
        exit_code: i32,
        duration_seconds: f32,
    }

    #[derive(Serialize)]
    struct ExecOutput<'a> {
        output: &'a str,
        metadata: ExecMetadata,
    }

    let payload = ExecOutput {
        output: &format_exec_output_str(exec_output, truncation_policy),
        metadata: ExecMetadata {
            exit_code: exec_output.exit_code,
            duration_seconds: ((exec_output.duration.as_secs_f32()) * 10.0).round() / 10.0,
        },
    };
    match serde_json::to_string(&payload) {
        Ok(value) => value,
        Err(err) => format!(
            "{{\"output\":\"failed to serialize exec output: {err}\",\"metadata\":{{\"exit_code\":{},\"duration_seconds\":{}}}}}",
            exec_output.exit_code,
            ((exec_output.duration.as_secs_f32()) * 10.0).round() / 10.0
        ),
    }
}

pub(crate) fn format_exec_output_str(
    exec_output: &ExecToolCallOutput,
    truncation_policy: TruncationPolicy,
) -> String {
    formatted_truncate_text(&build_content_with_timeout(exec_output), truncation_policy)
}

fn build_content_with_timeout(exec_output: &ExecToolCallOutput) -> String {
    if exec_output.timed_out {
        format!(
            "command timed out after {} milliseconds\n{}",
            exec_output.duration.as_millis(),
            exec_output.aggregated_output.text
        )
    } else {
        exec_output.aggregated_output.text.clone()
    }
}

fn function_tool_response(
    call_id: &str,
    payload: &ToolPayload,
    mut body: Vec<FunctionCallOutputContentItem>,
    success: Option<bool>,
) -> ResponseInputItem {
    let body = match body.as_mut_slice() {
        [FunctionCallOutputContentItem::InputText { text }] => {
            FunctionCallOutputBody::Text(std::mem::take(text))
        }
        _ => FunctionCallOutputBody::ContentItems(body),
    };

    if matches!(payload, ToolPayload::Custom { .. }) {
        return ResponseInputItem::CustomToolCallOutput {
            call_id: call_id.to_string(),
            name: None,
            output: FunctionCallOutputPayload { body, success },
        };
    }

    ResponseInputItem::FunctionCallOutput {
        call_id: call_id.to_string(),
        output: FunctionCallOutputPayload { body, success },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::models::ImageDetail;
    use protocol::models::SearchToolCallParams;

    fn payloads() -> [ToolPayload; 3] {
        [
            ToolPayload::Function {
                arguments: "{}".to_string(),
            },
            ToolPayload::Custom {
                input: "input".to_string(),
            },
            ToolPayload::ToolSearch {
                arguments: SearchToolCallParams {
                    query: "query".to_string(),
                    limit: Some(3),
                server: None,
                },
            },
        ]
    }

    fn text(value: &str) -> FunctionCallOutputContentItem {
        FunctionCallOutputContentItem::InputText {
            text: value.to_string(),
        }
    }

    fn image() -> FunctionCallOutputContentItem {
        FunctionCallOutputContentItem::InputImage {
            image_url: "https://example.test/image".to_string(),
            detail: Some(ImageDetail::Original),
        }
    }

    #[test]
    fn function_response_preserves_content_routing_and_success() {
        let cases = [
            (vec![], FunctionCallOutputBody::ContentItems(vec![])),
            (vec![text("")], FunctionCallOutputBody::Text(String::new())),
            (
                vec![text(" \n\t\u{2003}")],
                FunctionCallOutputBody::Text(" \n\t\u{2003}".to_string()),
            ),
            (
                vec![text(" λ💡\n")],
                FunctionCallOutputBody::Text(" λ💡\n".to_string()),
            ),
            (
                vec![text(&"A".repeat(65_536))],
                FunctionCallOutputBody::Text("A".repeat(65_536)),
            ),
            (
                vec![text("one"), text("one")],
                FunctionCallOutputBody::ContentItems(vec![text("one"), text("one")]),
            ),
            (
                vec![image()],
                FunctionCallOutputBody::ContentItems(vec![image()]),
            ),
            (
                vec![text("one"), image(), text("one")],
                FunctionCallOutputBody::ContentItems(vec![text("one"), image(), text("one")]),
            ),
        ];
        for (input, expected_body) in cases {
            for (route, payload) in payloads().iter().enumerate() {
                for success in [None, Some(false), Some(true)] {
                    let expected_output = FunctionCallOutputPayload {
                        body: expected_body.clone(),
                        success,
                    };
                    let expected = match route {
                        0 | 2 => ResponseInputItem::FunctionCallOutput {
                            call_id: "call-λ".to_string(),
                            output: expected_output,
                        },
                        1 => ResponseInputItem::CustomToolCallOutput {
                            call_id: "call-λ".to_string(),
                            name: None,
                            output: expected_output,
                        },
                        _ => unreachable!(),
                    };
                    assert_eq!(
                        function_tool_response("call-λ", payload, input.clone(), success),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn function_output_repeated_reads_preserve_source_hook_and_code_mode() {
        let mut source = FunctionToolOutput::from_content(vec![text(" λ💡\n")], Some(false));
        source.post_tool_use_response = Some(serde_json::json!({"hook": "original"}));
        let original_body = source.body.clone();
        for (route, payload) in payloads().iter().enumerate() {
            let expected_output = FunctionCallOutputPayload {
                body: FunctionCallOutputBody::Text(" λ💡\n".to_string()),
                success: Some(false),
            };
            let expected = match route {
                0 | 2 => ResponseInputItem::FunctionCallOutput {
                    call_id: "call-λ".to_string(),
                    output: expected_output,
                },
                1 => ResponseInputItem::CustomToolCallOutput {
                    call_id: "call-λ".to_string(),
                    name: None,
                    output: expected_output,
                },
                _ => unreachable!(),
            };
            let output: &dyn ToolOutput = &source;
            assert_eq!(output.to_response_item("call-λ", payload), expected);
            assert_eq!(output.to_response_item("call-λ", payload), expected);
            assert!(!output.success_for_logging());
            assert_eq!(
                output.post_tool_use_response("call-λ", payload),
                Some(serde_json::json!({"hook": "original"}))
            );
            assert_eq!(output.code_mode_result(payload), serde_json::json!(" λ💡\n"));
            assert_eq!(source.body, original_body);
            assert_eq!(source.success, Some(false));
            assert_eq!(
                source.post_tool_use_response,
                Some(serde_json::json!({"hook": "original"}))
            );
        }
    }
}
