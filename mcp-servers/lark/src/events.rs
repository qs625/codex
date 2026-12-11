//! Inbound push: turn `lark-cli event consume im.message.receive_v1` NDJSON
//! lines into MCP `mcp-input` notifications.
//!
//! The event payload follows the `im.message.receive_v1` schema emitted by
//! `lark-cli` (`event schema im.message.receive_v1`): each line is a single JSON
//! object carrying `message_id`, `message_type`, a pre-rendered human-readable
//! `content` string, and assorted metadata. We map it to the protocol's
//! `{ inputId, text, content }` params:
//! - `inputId` = Feishu `message_id` (stable and replayable).
//! - `text` = a structured JSON envelope (`source: "lark"`) that carries the
//!   chat/thread/sender/message facts plus the human-readable body in its
//!   `text` field. The kernel renders `text` verbatim, so the model gets the
//!   full conversation context it needs to reply (e.g. inside a thread).
//!   Unknown message types keep a single-line placeholder body.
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
///
/// Serializable so an offline-thread message can be buffered in
/// `pending_inputs` and replayed verbatim on the thread's next registration.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InboundMessage {
    pub input_id: String,
    /// Feishu chat id (`oc_...`) used to route the message to its thread.
    pub chat_id: Option<String>,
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
    let body = extract_text(object);
    let text = structured_text(object, &input_id, &body);
    let chat_id = string_field(object, "chat_id");
    Some(InboundMessage {
        input_id,
        chat_id,
        text,
        content: truncate_content(&value),
    })
}

/// Field name used by the structured `text` envelope.
const STRUCTURED_SOURCE: &str = "lark";

/// Serialize the inbound message into the structured `text` envelope the model
/// reads. The human-readable body lives in `text`; every other field is a
/// stable fact the model can use to address a reply (chat type, thread ids,
/// sender, message type/time, mentions). Missing fields are `null` rather than
/// omitted so the shape stays stable across events.
pub fn structured_text(
    object: &serde_json::Map<String, Value>,
    message_id: &str,
    body: &str,
) -> String {
    let chat_type = match string_field(object, "chat_type").as_deref() {
        Some("p2p") => Value::String("p2p".to_string()),
        Some("group") => Value::String("group".to_string()),
        _ => Value::Null,
    };
    json!({
        "source": STRUCTURED_SOURCE,
        "chat": {
            "id": string_field_or_null(object, "chat_id"),
            "type": chat_type,
        },
        "thread": {
            "thread_id": string_field_or_null(object, "thread_id"),
            "root_id": string_field_or_null(object, "root_id"),
            "reply_to": string_field_or_null(object, "reply_to"),
        },
        "sender": {
            "id": string_field_or_null(object, "sender_id"),
            "type": string_field_or_null(object, "sender_type"),
        },
        "message": {
            "id": message_id,
            "type": string_field_or_null(object, "message_type"),
            "create_time": string_field_or_null(object, "create_time"),
        },
        "mentions": compact_mentions(object),
        "text": body,
    })
    .to_string()
}

fn string_field(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn string_field_or_null(object: &serde_json::Map<String, Value>, key: &str) -> Value {
    string_field(object, key).map_or(Value::Null, Value::String)
}

/// Keep only the compact mention facts (`id`, `name`, `key`), dropping anything
/// else the event might carry.
fn compact_mentions(object: &serde_json::Map<String, Value>) -> Value {
    let Some(Value::Array(items)) = object.get("mentions") else {
        return Value::Array(Vec::new());
    };
    let mentions = items
        .iter()
        .filter_map(Value::as_object)
        .map(|mention| {
            json!({
                "id": string_field_or_null(mention, "id"),
                "name": string_field_or_null(mention, "name"),
                "key": string_field_or_null(mention, "key"),
            })
        })
        .collect::<Vec<_>>();
    Value::Array(mentions)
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
/// Emits only the body (`text` + `content`); the backend derives provenance and
/// there is no server-supplied input id. The platform `message.id` lives inside
/// the structured `text` body.
/// Build the `notifications/mcp-input` params for one inbound message.
///
/// `thread_id` is the routing target. It travels as a top-level
/// `params.threadId` (not `params._meta.threadId`): rmcp 0.15's untagged
/// `ServerNotification` enum drops `params._meta` when it deserializes a custom
/// server notification, so `_meta` would never reach the client. A plain
/// `params.threadId` survives the same path, and the client reads it (falling
/// back to `_meta` for forward-compat). A per-thread connection can ignore it.
pub fn notification_params(message: &InboundMessage, thread_id: &str) -> Value {
    json!({
        "threadId": thread_id,
        "text": message.text,
        "content": message.content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed_text(line: &str) -> serde_json::Value {
        let message = parse_event_line(line).expect("event should parse");
        serde_json::from_str(&message.text).expect("text must be structured JSON")
    }

    #[test]
    fn maps_text_message_to_input_id_and_text() {
        let line = json!({
            "type": "im.message.receive_v1",
            "message_id": "om_123",
            "id": "om_123",
            "message_type": "text",
            "content": "hello from lark",
            "chat_id": "oc_x",
            "chat_type": "p2p",
            "sender_id": "ou_y",
            "sender_type": "user",
            "create_time": "1700000000000"
        })
        .to_string();

        let message = parse_event_line(&line).expect("text event should parse");
        assert_eq!(message.input_id, "om_123");
        assert_eq!(message.content["message_id"], json!("om_123"));
        let text: Value = serde_json::from_str(&message.text).expect("structured json");
        assert_eq!(text["source"], json!("lark"));
        assert_eq!(text["text"], json!("hello from lark"));
        assert_eq!(text["chat"]["id"], json!("oc_x"));
        assert_eq!(text["chat"]["type"], json!("p2p"));
        assert_eq!(text["sender"]["id"], json!("ou_y"));
        assert_eq!(text["sender"]["type"], json!("user"));
        assert_eq!(text["message"]["id"], json!("om_123"));
        assert_eq!(text["message"]["type"], json!("text"));
        assert_eq!(text["message"]["create_time"], json!("1700000000000"));
        assert_eq!(text["mentions"], json!([]));
    }

    #[test]
    fn notification_params_always_include_text_and_content() {
        let message = InboundMessage {
            input_id: "om_1".to_string(),
            chat_id: Some("oc_1".to_string()),
            text: structured_text(&serde_json::Map::new(), "om_1", "hi"),
            content: json!({"message_id": "om_1"}),
        };
        let params = notification_params(&message, "thread-1");
        // Server pushes carry only the body; no input id or provenance source.
        assert!(params.get("inputId").is_none());
        assert!(params.get("source").is_none());
        // The target thread rides on a top-level `threadId` (survives rmcp's
        // ServerNotification parse, unlike `_meta`).
        assert_eq!(params["threadId"], json!("thread-1"));
        let text: Value = serde_json::from_str(params["text"].as_str().expect("text is a string"))
            .expect("structured json");
        assert_eq!(text["source"], json!("lark"));
        assert_eq!(text["text"], json!("hi"));
        assert_eq!(params["content"]["message_id"], json!("om_1"));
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
        let text: Value = serde_json::from_str(&message.text).expect("structured json");
        assert!(
            text["text"]
                .as_str()
                .expect("body is a string")
                .contains("unsupported message type: image")
        );
        assert_eq!(text["message"]["type"], json!("image"));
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
        let text = parsed_text(&line);
        assert_eq!(text["text"], json!("first line second line"));
        assert_eq!(text["message"]["type"], json!("post"));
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
        let text: Value = serde_json::from_str(&message.text).expect("structured json");
        assert_eq!(text["message"]["id"], json!("om_legacy"));
        assert_eq!(text["text"], json!("legacy"));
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

    #[test]
    fn p2p_message_serializes_chat_sender_and_message_facts() {
        let line = json!({
            "message_id": "om_p2p",
            "message_type": "text",
            "content": "私聊正文",
            "chat_id": "oc_p2p",
            "chat_type": "p2p",
            "sender_id": "ou_alice",
            "sender_type": "user",
            "create_time": "1700000000123"
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(text["chat"]["type"], json!("p2p"));
        assert_eq!(text["chat"]["id"], json!("oc_p2p"));
        assert_eq!(text["sender"]["id"], json!("ou_alice"));
        assert_eq!(text["sender"]["type"], json!("user"));
        assert_eq!(text["thread"]["thread_id"], Value::Null);
        assert_eq!(text["text"], json!("私聊正文"));
    }

    #[test]
    fn group_message_with_mentions_keeps_compact_mention_facts() {
        let line = json!({
            "message_id": "om_group",
            "message_type": "text",
            "content": "@_user_1 帮我看下",
            "chat_id": "oc_group",
            "chat_type": "group",
            "sender_id": "ou_bob",
            "sender_type": "user",
            "mentions": [
                {"id": "ou_alice", "name": "Alice", "key": "@_user_1", "tenant_key": "t"},
                {"id": "ou_carol", "name": "Carol", "key": "@_user_2"}
            ]
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(text["chat"]["type"], json!("group"));
        assert_eq!(text["mentions"][0]["id"], json!("ou_alice"));
        assert_eq!(text["mentions"][0]["name"], json!("Alice"));
        assert_eq!(text["mentions"][0]["key"], json!("@_user_1"));
        assert_eq!(text["mentions"].as_array().unwrap().len(), 2);
        assert!(
            text["mentions"][0].get("tenant_key").is_none(),
            "non-compact mention fields must be dropped"
        );
        assert_eq!(text["text"], json!("@_user_1 帮我看下"));
    }

    #[test]
    fn thread_message_serializes_thread_root_and_reply_to() {
        let line = json!({
            "message_id": "om_thread",
            "message_type": "text",
            "content": "话题内回复",
            "chat_id": "oc_group",
            "chat_type": "group",
            "thread_id": "omt_abc",
            "root_id": "om_root",
            "reply_to": "om_parent",
            "sender_id": "ou_dave",
            "sender_type": "user"
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(text["thread"]["thread_id"], json!("omt_abc"));
        assert_eq!(text["thread"]["root_id"], json!("om_root"));
        assert_eq!(text["thread"]["reply_to"], json!("om_parent"));
    }

    #[test]
    fn missing_optional_fields_degrade_to_null_without_dropping_body() {
        let line = json!({
            "message_id": "om_sparse",
            "message_type": "text",
            "content": "只有正文"
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(text["source"], json!("lark"));
        assert_eq!(text["text"], json!("只有正文"));
        assert_eq!(text["chat"]["id"], Value::Null);
        assert_eq!(text["chat"]["type"], Value::Null);
        assert_eq!(text["thread"]["thread_id"], Value::Null);
        assert_eq!(text["thread"]["root_id"], Value::Null);
        assert_eq!(text["thread"]["reply_to"], Value::Null);
        assert_eq!(text["sender"]["id"], Value::Null);
        assert_eq!(text["sender"]["type"], Value::Null);
        assert_eq!(text["message"]["id"], json!("om_sparse"));
        assert_eq!(text["message"]["create_time"], Value::Null);
        assert_eq!(text["mentions"], json!([]));
    }

    #[test]
    fn unknown_chat_type_is_null_not_a_bogus_enum_value() {
        let line = json!({
            "message_id": "om_weird",
            "message_type": "text",
            "content": "hi",
            "chat_type": "channel"
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(text["chat"]["type"], Value::Null);
        assert_eq!(text["text"], json!("hi"));
    }

    #[test]
    fn missing_message_type_is_null_but_body_keeps_placeholder() {
        let line = json!({
            "message_id": "om_notype",
            "content": "whatever"
        })
        .to_string();
        let text = parsed_text(&line);
        assert_eq!(
            text["message"]["type"],
            Value::Null,
            "missing message_type must be null, not a bogus 'unknown' string"
        );
        assert!(
            text["text"]
                .as_str()
                .expect("body is a string")
                .contains("unsupported message type: unknown"),
            "placeholder body still names the unknown type"
        );
    }
}
