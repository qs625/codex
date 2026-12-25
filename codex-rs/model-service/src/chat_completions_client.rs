use std::sync::Arc;

use http::HeaderMap;
use http::Method;
use model_service_api::ApiError;
use model_service_api::ChatCompletionsPath;
use model_service_api::ResponseEvent;
use model_service_api::ResponseStream;
use model_service_api::ResponsesApiRequest;
use model_service_api::SharedAuthProvider;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::TokenUsage;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc;
use tracing::instrument;
use transport_client::HttpTransport;
use transport_client_types::RequestTelemetry;

use crate::endpoint_session::EndpointSession;
use crate::responses_sse::response_stream_from_receiver;
use model_service_api::Provider;

const RESPONSE_STREAM_CHANNEL_CAPACITY: usize = 16;

pub struct ChatCompletionsClient<T: HttpTransport> {
    session: EndpointSession<T>,
    path: ChatCompletionsPath,
}

#[derive(Debug, Serialize, PartialEq)]
struct ChatCompletionsRequest {
    model: String,
    messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<ChatTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parallel_tool_calls: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u64>,
    stream: bool,
}

#[derive(Debug, Serialize, PartialEq)]
struct ChatMessage {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<ChatMessageContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<ChatToolCall>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(untagged)]
enum ChatMessageContent {
    Text(String),
    Parts(Vec<ChatContentPart>),
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ChatContentPart {
    Text { text: String },
    ImageUrl { image_url: ChatImageUrl },
}

#[derive(Debug, Serialize, PartialEq)]
struct ChatImageUrl {
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct ChatToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    function: ChatFunctionCall,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct ChatFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Debug, Serialize, PartialEq)]
struct ChatTool {
    #[serde(rename = "type")]
    kind: String,
    function: ChatFunctionTool,
}

#[derive(Debug, Serialize, PartialEq)]
struct ChatFunctionTool {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parameters: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    strict: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionsResponse {
    id: Option<String>,
    choices: Vec<ChatChoice>,
    usage: Option<ChatUsage>,
    #[serde(skip)]
    source_cache: protocol::protocol::SourceTokenCount,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatAssistantMessage,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatAssistantMessage {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ChatToolCall>,
    function_call: Option<ChatFunctionCall>,
}

#[derive(Debug, Deserialize)]
struct ChatUsage {
    prompt_tokens: Option<i64>,
    completion_tokens: Option<i64>,
    total_tokens: Option<i64>,
}

impl<T: HttpTransport> ChatCompletionsClient<T> {
    pub fn new(
        transport: T,
        provider: Provider,
        auth: SharedAuthProvider,
        path: ChatCompletionsPath,
    ) -> Self {
        Self {
            session: EndpointSession::new(transport, provider, auth),
            path,
        }
    }

    pub fn with_telemetry(self, request: Option<Arc<dyn RequestTelemetry>>) -> Self {
        Self {
            session: self.session.with_request_telemetry(request),
            path: self.path,
        }
    }

    #[instrument(
        name = "chat_completions.create",
        level = "info",
        skip_all,
        fields(
            transport = "chat_completions_http",
            http.method = "POST",
            api.path = self.path.as_path()
        )
    )]
    pub async fn create(
        &self,
        request: ResponsesApiRequest,
        extra_headers: HeaderMap,
        max_request_bytes: Option<usize>,
    ) -> Result<ResponseStream, ApiError> {
        let body = chat_request_from_responses(request)?;
        let body = serde_json::to_value(body).map_err(|e| {
            ApiError::Stream(format!("failed to encode chat completions request: {e}"))
        })?;
        // Mirror the Responses byte guard so a configured `max_request_bytes`
        // is not a silent no-op for chat-completions providers.
        if let Some(limit) = max_request_bytes {
            let bytes = crate::responses_client::measure_json_len(&body).map_err(|e| {
                ApiError::Stream(format!("failed to measure chat completions request: {e}"))
            })?;
            if bytes > limit {
                return Err(ApiError::RequestBodyTooLarge { bytes, limit });
            }
        }
        let response = self
            .session
            .execute(Method::POST, self.path.as_path(), extra_headers, Some(body))
            .await?;
        let upstream_request_id = response
            .headers
            .get("x-request-id")
            .or_else(|| response.headers.get("x-ms-request-id"))
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let response = parse_chat_response(&response.body)?;

        Ok(stream_from_chat_response(response, upstream_request_id).await)
    }
}

fn parse_chat_response(body: &[u8]) -> Result<ChatCompletionsResponse, ApiError> {
    let mut response: ChatCompletionsResponse = serde_json::from_slice(body).map_err(|e| {
        ApiError::Stream(format!(
            "failed to decode chat completions response: {e}; body: {}",
            crate::decode_error_body_preview(body)
        ))
    })?;
    response.source_cache = crate::source_usage::chat_cache(body);
    Ok(response)
}

fn chat_request_from_responses(
    request: ResponsesApiRequest,
) -> Result<ChatCompletionsRequest, ApiError> {
    let mut messages = Vec::new();
    if !request.instructions.trim().is_empty() {
        messages.push(ChatMessage::text("system", request.instructions));
    }

    for item in request.input {
        if let Some(message) = chat_message_from_response_item(item) {
            messages.push(message);
        }
    }

    let tools = chat_tools_from_responses(request.tools);
    let has_tools = !tools.is_empty();
    Ok(ChatCompletionsRequest {
        model: request.model,
        messages,
        tools,
        tool_choice: has_tools.then_some(request.tool_choice),
        parallel_tool_calls: has_tools.then_some(request.parallel_tool_calls),
        max_tokens: request.chat_completions_max_tokens,
        stream: false,
    })
}

fn chat_message_from_response_item(item: ResponseItem) -> Option<ChatMessage> {
    match item {
        item @ ResponseItem::CodeModeCellNotification { .. } => {
            chat_message_from_response_item(protocol::models::code_mode_cell_notification_message(item))
        }
        ResponseItem::McpInput { input, .. } => {
            chat_message_from_response_item(input.to_response_item())
        }
        ResponseItem::Message { role, content, .. } => {
            let role = if role == "developer" { "system" } else { &role };
            Some(ChatMessage {
                role: role.to_string(),
                content: chat_content_from_content_items(content),
                tool_call_id: None,
                tool_calls: Vec::new(),
            })
        }
        ResponseItem::FunctionCall {
            name,
            arguments,
            call_id,
            ..
        } => Some(ChatMessage {
            role: "assistant".to_string(),
            content: None,
            tool_call_id: None,
            tool_calls: vec![ChatToolCall {
                id: call_id,
                kind: "function".to_string(),
                function: ChatFunctionCall { name, arguments },
            }],
        }),
        ResponseItem::FunctionCallOutput { call_id, output } => Some(ChatMessage {
            role: "tool".to_string(),
            content: Some(chat_content_from_function_output_body(output.body)),
            tool_call_id: Some(call_id),
            tool_calls: Vec::new(),
        }),
        ResponseItem::CustomToolCall {
            call_id,
            name,
            input,
            ..
        } => Some(ChatMessage {
            role: "assistant".to_string(),
            content: None,
            tool_call_id: None,
            tool_calls: vec![ChatToolCall {
                id: call_id,
                kind: "function".to_string(),
                function: ChatFunctionCall {
                    name,
                    arguments: input,
                },
            }],
        }),
        ResponseItem::CustomToolCallOutput {
            call_id, output, ..
        } => Some(ChatMessage {
            role: "tool".to_string(),
            content: Some(chat_content_from_function_output_body(output.body)),
            tool_call_id: Some(call_id),
            tool_calls: Vec::new(),
        }),
        ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::WorkflowRunProgress { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::ThreadGoalUpdate { .. }
        | ResponseItem::InterAgentCommunication { .. }
        | ResponseItem::ModelContextQuarantine { .. }
        | ResponseItem::Reasoning { .. }
        | ResponseItem::LocalShellCall { .. }
        | ResponseItem::ToolSearchCall { .. }
        | ResponseItem::ToolSearchOutput { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. }
        | ResponseItem::Compaction { .. }
        | ResponseItem::ContextCompaction { .. }
        | ResponseItem::Other => None,
    }
}

fn chat_content_from_content_items(content: Vec<ContentItem>) -> Option<ChatMessageContent> {
    let mut parts = Vec::new();
    for item in content {
        match item {
            ContentItem::InputText { text } | ContentItem::OutputText { text } => {
                parts.push(ChatContentPart::Text { text });
            }
            ContentItem::InputImage { image_url, detail } => {
                parts.push(ChatContentPart::ImageUrl {
                    image_url: ChatImageUrl {
                        url: image_url,
                        detail: chat_image_detail(detail),
                    },
                });
            }
        }
    }

    collapse_chat_content_parts(parts)
}

fn chat_image_detail(detail: Option<protocol::models::ImageDetail>) -> Option<String> {
    detail.map(|detail| {
        serde_json::to_value(detail)
            .ok()
            .and_then(|value| value.as_str().map(ToString::to_string))
            .unwrap_or_else(|| "auto".to_string())
    })
}

fn collapse_chat_content_parts(mut parts: Vec<ChatContentPart>) -> Option<ChatMessageContent> {
    if parts.is_empty() {
        None
    } else if matches!(parts.as_slice(), [ChatContentPart::Text { .. }]) {
        let ChatContentPart::Text { text } = parts.remove(0) else {
            unreachable!("checked above")
        };
        Some(ChatMessageContent::Text(text))
    } else {
        Some(ChatMessageContent::Parts(parts))
    }
}

/// Tool outputs can carry multimodal content (e.g. `view_image` returns an
/// image plus a label). Chat Completions accepts an array of content parts on
/// `tool` messages, so keep images instead of flattening them to text (which
/// silently dropped them).
fn chat_content_from_function_output_body(
    body: protocol::models::FunctionCallOutputBody,
) -> ChatMessageContent {
    match body {
        protocol::models::FunctionCallOutputBody::Text(text) => ChatMessageContent::Text(text),
        protocol::models::FunctionCallOutputBody::ContentItems(items) => {
            let mut parts = Vec::new();
            for item in items {
                match item {
                    protocol::models::FunctionCallOutputContentItem::InputText { text } => {
                        parts.push(ChatContentPart::Text { text });
                    }
                    protocol::models::FunctionCallOutputContentItem::InputImage {
                        image_url,
                        detail,
                    } => {
                        parts.push(ChatContentPart::ImageUrl {
                            image_url: ChatImageUrl {
                                url: image_url,
                                detail: chat_image_detail(detail),
                            },
                        });
                    }
                }
            }
            collapse_chat_content_parts(parts).unwrap_or(ChatMessageContent::Text(String::new()))
        }
    }
}

fn chat_tools_from_responses(tools: Vec<Value>) -> Vec<ChatTool> {
    tools
        .into_iter()
        .filter_map(|tool| {
            if tool.get("type").and_then(Value::as_str) != Some("function") {
                return None;
            }
            let name = tool.get("name")?.as_str()?.to_string();
            Some(ChatTool {
                kind: "function".to_string(),
                function: ChatFunctionTool {
                    name,
                    description: tool
                        .get("description")
                        .and_then(Value::as_str)
                        .map(ToString::to_string),
                    parameters: tool.get("parameters").cloned(),
                    strict: tool.get("strict").and_then(Value::as_bool),
                },
            })
        })
        .collect()
}

async fn stream_from_chat_response(
    response: ChatCompletionsResponse,
    upstream_request_id: Option<String>,
) -> ResponseStream {
    let (tx_event, rx_event) = mpsc::channel(RESPONSE_STREAM_CHANNEL_CAPACITY);
    tokio::spawn(async move {
        let response_id = response.id.unwrap_or_default();
        if tx_event.send(Ok(ResponseEvent::Created)).await.is_err() {
            return;
        }

        let Some(choice) = response.choices.into_iter().next() else {
            let _ = tx_event
                .send(Err(ApiError::Stream(
                    "chat completions response did not include choices".to_string(),
                )))
                .await;
            return;
        };
        let finish_reason = choice.finish_reason.clone();
        let output_items = output_items_from_choice(choice);
        if let Some(finish_reason) = finish_reason.as_deref()
            && !matches!(finish_reason, "stop" | "tool_calls" | "function_call")
        {
            let _ = tx_event
                .send(Err(ApiError::Stream(format!(
                    "chat completions response finished with {finish_reason}"
                ))))
                .await;
            return;
        }
        for item in output_items {
            if tx_event
                .send(Ok(ResponseEvent::OutputItemDone(item)))
                .await
                .is_err()
            {
                return;
            }
        }

        let source_usage = response.usage.as_ref().map_or_else(
            protocol::protocol::SourceTokenUsage::default,
            |usage| protocol::protocol::SourceTokenUsage {
                input_tokens: usage.prompt_tokens.map_or(
                    protocol::protocol::SourceTokenCount::Missing,
                    |value| protocol::protocol::SourceTokenCount::Integer { value },
                ),
                cached_input_tokens: response.source_cache.clone(),
                output_tokens: usage.completion_tokens.map_or(
                    protocol::protocol::SourceTokenCount::Missing,
                    |value| protocol::protocol::SourceTokenCount::Integer { value },
                ),
                ..Default::default()
            },
        );
        let _ = tx_event
            .send(Ok(ResponseEvent::Completed {
                response_id,
                token_usage: response.usage.map(TokenUsage::from),
                source_usage,
                end_turn: Some(true),
            }))
            .await;
    });

    response_stream_from_receiver(rx_event, upstream_request_id)
}

fn output_items_from_choice(choice: ChatChoice) -> Vec<ResponseItem> {
    let mut items = Vec::new();
    if let Some(content) = choice.message.content
        && !content.is_empty()
    {
        items.push(ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText { text: content }],
            phase: None,
        });
    }

    items.extend(
        choice
            .message
            .tool_calls
            .into_iter()
            .filter(|tool_call| tool_call.kind == "function")
            .map(|tool_call| ResponseItem::FunctionCall {
                id: None,
                name: tool_call.function.name,
                namespace: None,
                arguments: tool_call.function.arguments,
                call_id: tool_call.id,
            }),
    );
    if let Some(function_call) = choice.message.function_call {
        items.push(ResponseItem::FunctionCall {
            id: None,
            name: function_call.name,
            namespace: None,
            arguments: function_call.arguments,
            call_id: "legacy_function_call".to_string(),
        });
    }
    items
}

impl ChatMessage {
    fn text(role: impl Into<String>, content: String) -> Self {
        Self {
            role: role.into(),
            content: Some(ChatMessageContent::Text(content)),
            tool_call_id: None,
            tool_calls: Vec::new(),
        }
    }
}

impl From<ChatUsage> for TokenUsage {
    fn from(value: ChatUsage) -> Self {
        Self {
            input_tokens: value.prompt_tokens.unwrap_or_default(),
            cached_input_tokens: 0,
            output_tokens: value.completion_tokens.unwrap_or_default(),
            reasoning_output_tokens: 0,
            total_tokens: value.total_tokens.unwrap_or_default(),
        }
    }
}

#[cfg(test)]
#[path = "chat_completions_tests.rs"]
mod tests;

#[cfg(test)]
mod cell_notification_tests {
    use super::*;

    #[test]
    fn actual_chat_adapter_keeps_ordered_images_without_tool_result() {
        let item = ResponseItem::CodeModeCellNotification {
            id: Some("origin:call:cell:1".into()),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: vec![
                ContentItem::InputText { text: "before".into() },
                ContentItem::InputImage { image_url: "data:image/png;base64,AA==".into(), detail: None },
                ContentItem::InputText { text: "after".into() },
            ],
        };
        let message = serde_json::to_value(chat_message_from_response_item(item).unwrap()).unwrap();
        assert_eq!(message["role"], "user");
        assert!(message.get("tool_call_id").is_none());
        assert_eq!(message["content"][1]["text"], "before");
        assert_eq!(message["content"][2]["type"], "image_url");
        assert_eq!(message["content"][2]["image_url"]["url"], "data:image/png;base64,AA==");
        assert_eq!(message["content"][3]["text"], "after");
    }
}
