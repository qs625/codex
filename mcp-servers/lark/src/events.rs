//! Inbound push: turn `lark-cli event consume im.message.receive_v1` NDJSON
//! lines into MCP `mcp-input` notifications.
//!
//! The event payload follows the `im.message.receive_v1` schema emitted by
//! `lark-cli` (`event schema im.message.receive_v1`): each line is a single JSON
//! object carrying `message_id`, `message_type`, a pre-rendered human-readable
//! `content` string, and assorted metadata. We map it to the protocol's
//! `{ inputId, text, content }` params:
//! - `inputId` = Feishu `message_id` (stable and replayable).
//! - `text` = human-readable message body (text extraction; unknown types get a
//!   single-line placeholder).
//! - `content` = the raw event JSON (truncated) as the compatibility fallback.
//!
//! Both `text` and `content` are always emitted. The kernel renders `text`
//! first when present (falling back to the raw `content` envelope only when
//! `text` is absent), so emitting both keeps current and older kernels working.

use serde_json::Value;
use serde_json::json;

/// Cap for the raw `content` fallback so a pathological event cannot bloat the
/// pushed context. The truncation is on the serialized JSON string.
pub const MAX_CONTENT_CHARS: usize = 8_000;

/// A decoded inbound message ready to be pushed into the agent context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboundMessage {
    pub input_id: String,
    pub text: String,
    pub content: Value,
}

/// Parse one NDJSON line. Returns `Ok(None)` for lines that are not JSON objects
/// or that lack a usable message id (e.g. lark-cli diagnostics that slipped onto
/// stdout), so the caller can skip them without aborting the stream.
pub fn parse_event_line(line: &str) -> Option<InboundMessage> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    let object = value.as_object()?;
    let input_id = object
        .get("message_id")
        .or_else(|| object.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())?
        .to_string();
    let text = extract_text(object);
    Some(InboundMessage {
        input_id,
        text,
        content: truncate_content(&value),
    })
}

/// Extract a human-readable body from the event object.
///
/// `lark-cli` pre-renders `content` to human-readable text for text/post/etc.
/// For text-like messages we use it directly (string) or, when a rich-text body
/// arrives as structured JSON, we best-effort concatenate its `text` fields.
/// For unknown/unhandled message types we emit a single-line placeholder that
/// still identifies the type so the agent knows something arrived it cannot
/// render inline.
pub fn extract_text(object: &serde_json::Map<String, Value>) -> String {
    let message_type = object
        .get("message_type")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    match message_type {
        "text" | "post" => match object.get("content") {
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    placeholder(message_type)
                } else {
                    trimmed.to_string()
                }
            }
            Some(Value::Object(_)) | Some(Value::Array(_)) => {
                let extracted = object
                    .get("content")
                    .map(extract_structured_text)
                    .unwrap_or_default();
                let trimmed = extracted.trim();
                if trimmed.is_empty() {
                    placeholder(message_type)
                } else {
                    trimmed.to_string()
                }
            }
            _ => placeholder(message_type),
        },
        _ => placeholder(message_type),
    }
}

/// Best-effort text extraction from structured rich-text content: collect every
/// string value stored under a `text` key, in document order, joined by spaces.
fn extract_structured_text(value: &Value) -> String {
    let mut parts = Vec::new();
    collect_text_fields(value, &mut parts);
    parts.join(" ")
}

fn collect_text_fields(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key == "text"
                    && let Value::String(text) = child
                {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                    continue;
                }
                collect_text_fields(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_text_fields(item, out);
            }
        }
        _ => {}
    }
}

fn placeholder(message_type: &str) -> String {
    format!("[lark] unsupported message type: {message_type}")
}

/// Serialize the raw event back to a JSON string, truncating to
/// `MAX_CONTENT_CHARS` characters (on a char boundary) so the fallback stays
/// bounded.
fn truncate_content(value: &Value) -> Value {
    let serialized = value.to_string();
    if serialized.chars().count() <= MAX_CONTENT_CHARS {
        return value.clone();
    }
    let truncated: String = serialized.chars().take(MAX_CONTENT_CHARS).collect();
    json!({
        "truncated": true,
        "raw": truncated,
    })
}

/// Build the MCP `mcp-input` notification params from an inbound message.
///
/// Always emits both `text` and `content` per the compatibility contract.
pub fn notification_params(message: &InboundMessage) -> Value {
    json!({
        "inputId": message.input_id,
        "text": message.text,
        "content": message.content,
        "source": {
            "kind": "external_app",
            "label": "飞书",
            "ref": message.input_id,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_text_message_to_input_id_and_text() {
        let line = json!({
            "type": "im.message.receive_v1",
            "message_id": "om_123",
            "id": "om_123",
            "message_type": "text",
            "content": "hello from lark",
            "chat_id": "oc_x",
            "sender_id": "ou_y"
        })
        .to_string();

        let message = parse_event_line(&line).expect("text event should parse");
        assert_eq!(message.input_id, "om_123");
        assert_eq!(message.text, "hello from lark");
        assert_eq!(message.content["message_id"], json!("om_123"));
    }

    #[test]
    fn notification_params_always_include_text_and_content() {
        let message = InboundMessage {
            input_id: "om_1".to_string(),
            text: "hi".to_string(),
            content: json!({"message_id": "om_1"}),
        };
        let params = notification_params(&message);
        assert_eq!(params["inputId"], json!("om_1"));
        assert_eq!(params["text"], json!("hi"));
        assert_eq!(params["content"]["message_id"], json!("om_1"));
        assert_eq!(params["source"]["kind"], json!("external_app"));
        assert_eq!(params["source"]["label"], json!("飞书"));
        assert_eq!(params["source"]["ref"], json!("om_1"));
    }

    #[test]
    fn unknown_message_type_gets_placeholder_text() {
        let line = json!({
            "message_id": "om_9",
            "message_type": "image",
            "content": "should not be used"
        })
        .to_string();
        let message = parse_event_line(&line).expect("image event should parse");
        assert_eq!(message.input_id, "om_9");
        assert!(message.text.contains("unsupported message type: image"));
    }

    #[test]
    fn structured_post_content_is_flattened_to_text() {
        let line = json!({
            "message_id": "om_post",
            "message_type": "post",
            "content": {
                "title": "Title",
                "blocks": [
                    {"type": "text", "text": "first line"},
                    {"type": "text", "text": "second line"}
                ]
            }
        })
        .to_string();
        let message = parse_event_line(&line).expect("post event should parse");
        assert_eq!(message.text, "first line second line");
    }

    #[test]
    fn falls_back_to_legacy_id_field() {
        let line = json!({
            "id": "om_legacy",
            "message_type": "text",
            "content": "legacy"
        })
        .to_string();
        let message = parse_event_line(&line).expect("legacy id should parse");
        assert_eq!(message.input_id, "om_legacy");
    }

    #[test]
    fn non_json_and_missing_id_lines_are_skipped() {
        assert!(parse_event_line("not json").is_none());
        assert!(parse_event_line("").is_none());
        assert!(parse_event_line(&json!({"message_type": "text"}).to_string()).is_none());
    }

    #[test]
    fn oversized_content_is_truncated() {
        let big = "x".repeat(MAX_CONTENT_CHARS + 50);
        let line = json!({
            "message_id": "om_big",
            "message_type": "text",
            "content": "hi",
            "blob": big
        })
        .to_string();
        let message = parse_event_line(&line).expect("big event should parse");
        assert_eq!(message.content["truncated"], json!(true));
        assert!(message.content["raw"].as_str().unwrap().chars().count() <= MAX_CONTENT_CHARS);
    }
}
