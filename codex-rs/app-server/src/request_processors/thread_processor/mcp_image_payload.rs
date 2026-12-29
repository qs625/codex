//! Bounds MCP image payloads in `thread/read` responses.
//!
//! An MCP tool result can carry `{"type":"image","data":"<base64>"}` content
//! blocks. The desktop inspector never renders those: `inspectorContentParts`
//! only projects images for the non-`mcp` shapes, and an MCP result containing
//! an image part falls through to `formatInspectorValue` + truncation. So the
//! bytes are parsed, re-stringified and immediately discarded on the client.
//!
//! A single browser screenshot is ~400KB of base64; one thread can carry
//! megabytes of them. `thread/read` therefore replaces only the `data` field of
//! image parts with an explicit omission marker, keeping the part, its `type`
//! and its `mimeType` so the payload still describes what the tool returned.
//!
//! This is a *response projection* only:
//! - the persisted rollout is never rewritten,
//! - model-visible history is untouched,
//! - text parts, `structuredContent`, `error` and `arguments` are unchanged,
//! - `thread/resume`, `turn/start` and every other response keep full data.
//!
//! The original bytes stay retrievable: they remain in the rollout, and any
//! response that is not `thread/read` still carries them. Re-rendering MCP
//! images in the inspector would be a separate product change.
//!
//! Scope note: only `thread.turns` is walked. `active_subscription_items` is
//! empty (schedule moved to the client) and `active_command_items` is derived
//! from in-progress command executions, so neither can carry an MCP image. If
//! MCP calls are ever mirrored into those sets, this function must cover them.

use app_server_protocol::Thread;
use app_server_protocol::ThreadItem;
use serde_json::Value;

/// Prefix of the placeholder that replaces base64 image data.
const OMITTED_PREFIX: &str = "[image data omitted:";

/// Whether a content part is an MCP image block carrying base64 data that has
/// not already been bounded.
///
/// Per the MCP content contract an image block's `data` is base64, so the field
/// name plus `type` is the predicate; the payload is not re-validated as base64.
/// A non-conforming server that puts something else in `data` would have it
/// replaced too, which is acceptable because the inspector does not render MCP
/// images and the full value remains available from the rollout and from
/// non-`thread/read` responses.
fn is_base64_image_part(part: &Value) -> bool {
    let Some(object) = part.as_object() else {
        return false;
    };
    object.get("type").and_then(Value::as_str) == Some("image")
        && object
            .get("data")
            .and_then(Value::as_str)
            .is_some_and(|data| !data.is_empty() && !data.starts_with(OMITTED_PREFIX))
}

/// Replace base64 `data` of MCP image parts with a bounded marker.
///
/// Returns the number of parts that were bounded, so callers can log or assert
/// on it. Every other field of every part is left untouched.
pub(super) fn bound_mcp_image_payloads(thread: &mut Thread) -> usize {
    let mut bounded = 0;
    for turn in &mut thread.turns {
        // Read-only probe first: `turn.items` is copy-on-write, so taking a
        // mutable reference would clone the whole turn's item vector even when
        // this turn carries no image. Turns without an MCP image keep sharing
        // the cached projection.
        if !turn_has_base64_image_part(turn) {
            continue;
        }
        for item in &mut turn.items {
            let ThreadItem::McpToolCall {
                result: Some(result),
                ..
            } = item
            else {
                continue;
            };
            for part in &mut result.content {
                if !is_base64_image_part(part) {
                    continue;
                }
                let Some(object) = part.as_object_mut() else {
                    continue;
                };
                let encoded_len = object
                    .get("data")
                    .and_then(Value::as_str)
                    .map_or(0, str::len);
                object.insert(
                    "data".to_string(),
                    Value::String(format!("{OMITTED_PREFIX} {encoded_len} base64 bytes]")),
                );
                bounded += 1;
            }
        }
    }
    bounded
}

fn turn_has_base64_image_part(turn: &app_server_protocol::Turn) -> bool {
    turn.items.iter().any(|item| {
        let ThreadItem::McpToolCall {
            result: Some(result),
            ..
        } = item
        else {
            return false;
        };
        result.content.iter().any(is_base64_image_part)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::McpToolCallResult;
    use app_server_protocol::McpToolCallStatus;
    use app_server_protocol::Turn;
    use app_server_protocol::TurnItemsView;
    use app_server_protocol::TurnStatus;
    use serde_json::json;
    use std::path::PathBuf;

    fn turn_with(items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: "turn-1".to_string(),
            items: items.into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    fn mcp_call(result: McpToolCallResult) -> ThreadItem {
        ThreadItem::McpToolCall {
            id: "call-1".to_string(),
            server: "browser".to_string(),
            tool: "screenshot".to_string(),
            status: McpToolCallStatus::Completed,
            arguments: json!({ "tab": "t-1" }),
            mcp_app_resource_uri: None,
            result: Some(Box::new(result)),
            error: None,
            duration_ms: Some(12),
            created_at_ms: None,
        }
    }

    fn thread_with(turns: Vec<Turn>) -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "test".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: app_server_protocol::ThreadLifecycleStatus::NotLoaded,
            path: Some(PathBuf::from("/tmp/rollout.jsonl")),
            cwd: utils_absolute_path::AbsolutePathBuf::from_absolute_path("/tmp")
                .expect("absolute"),
            cli_version: "test".to_string(),
            source: Default::default(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            turns,
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
            stats: None,
        }
    }

    #[test]
    fn image_data_is_replaced_and_everything_else_is_preserved() {
        let base64 = "iVBORw0KGgo".repeat(50_000);
        let mut thread = thread_with(vec![turn_with(vec![mcp_call(McpToolCallResult {
            content: vec![
                json!({ "type": "text", "text": "captured" }),
                json!({ "type": "image", "data": base64, "mimeType": "image/png" }),
            ],
            structured_content: Some(json!({ "url": "https://example.test" })),
            meta: Some(json!({ "trace": "abc" })),
        })])]);

        let before = serde_json::to_vec(&thread).expect("serialize before");
        let bounded = bound_mcp_image_payloads(&mut thread);
        let after = serde_json::to_vec(&thread).expect("serialize after");

        assert_eq!(bounded, 1);
        assert!(
            after.len() * 10 < before.len(),
            "bounding must remove the bulk of the payload: {} -> {}",
            before.len(),
            after.len()
        );

        let ThreadItem::McpToolCall {
            result, arguments, ..
        } = &thread.turns[0].items[0]
        else {
            panic!("item must stay an MCP tool call");
        };
        let result = result.as_ref().expect("result is kept");
        assert_eq!(arguments, &json!({ "tab": "t-1" }), "arguments unchanged");
        assert_eq!(
            result.structured_content,
            Some(json!({ "url": "https://example.test" })),
            "structuredContent unchanged"
        );
        assert_eq!(
            result.meta,
            Some(json!({ "trace": "abc" })),
            "meta unchanged"
        );
        assert_eq!(
            result.content[0],
            json!({ "type": "text", "text": "captured" }),
            "text parts unchanged"
        );

        let image = result.content[1].as_object().expect("image part");
        assert_eq!(image.get("type").and_then(Value::as_str), Some("image"));
        assert_eq!(
            image.get("mimeType").and_then(Value::as_str),
            Some("image/png"),
            "mime type is kept so the part still describes itself"
        );
        let data = image.get("data").and_then(Value::as_str).expect("data");
        assert!(
            data.starts_with(OMITTED_PREFIX),
            "data is an explicit marker"
        );
        assert!(!data.contains("iVBORw0KGgo"), "no base64 payload remains");
    }

    #[test]
    fn non_image_and_non_mcp_content_is_untouched() {
        let audio = json!({ "type": "audio", "data": "AAAA", "mimeType": "audio/wav" });
        let resource = json!({ "type": "resource", "resource": { "uri": "file:///x" } });
        let empty_image = json!({ "type": "image", "data": "", "mimeType": "image/png" });
        let mut thread = thread_with(vec![turn_with(vec![mcp_call(McpToolCallResult {
            content: vec![audio, resource, empty_image],
            structured_content: None,
            meta: None,
        })])]);
        let before = serde_json::to_vec(&thread).expect("serialize before");

        assert_eq!(bound_mcp_image_payloads(&mut thread), 0);

        let after = serde_json::to_vec(&thread).expect("serialize after");
        assert_eq!(before, after, "nothing but base64 image data may change");
    }

    #[test]
    fn non_mcp_items_keep_their_image_payloads() {
        let data = "iVBORw0KGgo".repeat(1_000);
        let builtin = ThreadItem::BuiltinToolCall {
            id: "b-1".to_string(),
            started_at_ms: None,
            completed_at_ms: None,
            tool: "view_image".to_string(),
            arguments: json!({}),
            status: app_server_protocol::DynamicToolCallStatus::Completed,
            output: Some(json!([{
                "type": "input_image",
                "image_url": format!("data:image/png;base64,{data}"),
            }])),
        };
        let mut thread = thread_with(vec![turn_with(vec![builtin])]);
        let before = serde_json::to_vec(&thread).expect("serialize before");

        assert_eq!(bound_mcp_image_payloads(&mut thread), 0);

        let after = serde_json::to_vec(&thread).expect("serialize after");
        assert_eq!(
            before, after,
            "builtin tool images are rendered by the client and must stay"
        );
    }

    /// The strongest statement of the contract: bounding changes *only* the
    /// `data` field of MCP image parts. Restoring those fields from the original
    /// must reproduce the original bytes exactly.
    #[test]
    fn bounding_is_exactly_a_data_field_substitution() {
        let mut thread = thread_with(vec![turn_with(vec![
            mcp_call(McpToolCallResult {
                content: vec![
                    json!({ "type": "text", "text": "first" }),
                    json!({ "type": "image", "data": "AAAA".repeat(1000), "mimeType": "image/png" }),
                    json!({ "type": "text", "text": "between" }),
                    json!({ "type": "image", "data": "BBBB".repeat(2000), "mimeType": "image/jpeg" }),
                ],
                structured_content: Some(json!({ "nested": { "deep": [1, 2, 3] } })),
                meta: None,
            }),
            mcp_call(McpToolCallResult {
                content: vec![json!({ "type": "text", "text": "no images here" })],
                structured_content: None,
                meta: Some(json!({ "k": "v" })),
            }),
        ])]);

        let original = thread.clone();
        let original_bytes = serde_json::to_vec(&original).expect("serialize original");
        assert_eq!(bound_mcp_image_payloads(&mut thread), 2);

        // Put the original data back and require byte-identical output.
        let mut restored = thread.clone();
        for (turn, original_turn) in restored.turns.iter_mut().zip(original.turns.iter()) {
            for (item, original_item) in turn.items.iter_mut().zip(original_turn.items.iter()) {
                let (
                    ThreadItem::McpToolCall {
                        result: Some(result),
                        ..
                    },
                    ThreadItem::McpToolCall {
                        result: Some(original_result),
                        ..
                    },
                ) = (item, original_item)
                else {
                    continue;
                };
                for (part, original_part) in result
                    .content
                    .iter_mut()
                    .zip(original_result.content.iter())
                {
                    let Some(original_data) = original_part.get("data") else {
                        continue;
                    };
                    if let Some(object) = part.as_object_mut() {
                        object.insert("data".to_string(), original_data.clone());
                    }
                }
            }
        }
        assert_eq!(
            serde_json::to_vec(&restored).expect("serialize restored"),
            original_bytes,
            "nothing outside MCP image `data` may change"
        );
    }

    /// Bounding twice must be a no-op: the marker is not base64 data, so a
    /// repeated projection (e.g. a retried read) cannot grow the payload.
    #[test]
    fn bounding_is_idempotent() {
        let mut thread = thread_with(vec![turn_with(vec![mcp_call(McpToolCallResult {
            content: vec![
                json!({ "type": "image", "data": "AAAA".repeat(500), "mimeType": "image/png" }),
            ],
            structured_content: None,
            meta: None,
        })])]);

        assert_eq!(bound_mcp_image_payloads(&mut thread), 1);
        let once = serde_json::to_vec(&thread).expect("serialize once");
        assert_eq!(bound_mcp_image_payloads(&mut thread), 0);
        assert_eq!(serde_json::to_vec(&thread).expect("serialize twice"), once);
    }

    /// `Turn.items` is copy-on-write: bounding an image must copy only the turn
    /// that actually carries one. Turns without an MCP image keep sharing the
    /// cached item buffer, so the response copy stays cheap on large threads.
    #[test]
    fn bounding_only_copies_turns_that_carry_an_image() {
        let mut thread = thread_with(vec![
            turn_with(vec![mcp_call(McpToolCallResult {
                content: vec![json!({ "type": "text", "text": "no image" })],
                structured_content: None,
                meta: None,
            })]),
            turn_with(vec![mcp_call(McpToolCallResult {
                content: vec![json!({ "type": "image", "data": "AAAA".repeat(10) })],
                structured_content: None,
                meta: None,
            })]),
        ]);
        let shared = thread.clone();

        assert_eq!(bound_mcp_image_payloads(&mut thread), 1);

        assert!(
            thread.turns[0].items.shares_storage(&shared.turns[0].items),
            "a turn without an MCP image must not be copied"
        );
        assert!(
            !thread.turns[1].items.shares_storage(&shared.turns[1].items),
            "the bounded turn must own a private item buffer"
        );
        assert!(
            first_image_data(&shared).is_some_and(|data| data == "AAAA".repeat(10)),
            "the original snapshot must keep the unbounded base64 data"
        );
    }

    /// `include_turns=false` responses have no turns, so the call is a no-op and
    /// must not add anything (e.g. an empty marker) to the payload.
    #[test]
    fn a_response_without_turns_is_unchanged() {
        let mut thread = thread_with(Vec::new());
        let before = serde_json::to_vec(&thread).expect("serialize before");

        assert_eq!(bound_mcp_image_payloads(&mut thread), 0);

        assert_eq!(
            serde_json::to_vec(&thread).expect("serialize after"),
            before,
            "a metadata-only read must be byte-identical"
        );
    }

    /// The product decision is "MCP images are not rendered, so `thread/read`
    /// does not transfer them" — not "the data is gone". This drives the real
    /// display projection over a rollout containing an MCP image and shows that
    /// only the bounded `thread/read` copy loses the base64: the same rollout
    /// projected without bounding still carries it, and the rollout file itself
    /// is byte-identical before and after.
    #[tokio::test]
    async fn original_image_data_stays_available_outside_the_bounded_response() {
        use protocol::mcp::CallToolResult;
        use protocol::protocol::EventMsg;
        use protocol::protocol::McpInvocation;
        use protocol::protocol::McpToolCallEndEvent;
        use protocol::protocol::RolloutItem;
        use std::time::Duration;

        let base64 = "iVBORw0KGgo".repeat(20_000);
        let rollout_items = vec![RolloutItem::EventMsg(EventMsg::McpToolCallEnd(
            McpToolCallEndEvent {
                call_id: "call-1".to_string(),
                invocation: McpInvocation {
                    server: "browser".to_string(),
                    tool: "screenshot".to_string(),
                    arguments: None,
                },
                mcp_app_resource_uri: None,
                duration: Duration::from_millis(5),
                completed_at_ms: 0,
                result: Ok(CallToolResult {
                    content: vec![
                        json!({ "type": "text", "text": "captured" }),
                        json!({
                            "type": "image",
                            "data": base64.clone(),
                            "mimeType": "image/png",
                        }),
                    ],
                    structured_content: None,
                    is_error: None,
                    meta: None,
                }),
            },
        ))];

        // The persisted rollout bytes, before any response projection.
        let dir = tempfile::tempdir().expect("tempdir");
        let rollout_path = dir.path().join("rollout.jsonl");
        let persisted = serde_json::to_vec(&rollout_items).expect("serialize rollout");
        tokio::fs::write(&rollout_path, &persisted)
            .await
            .expect("write rollout");
        let sha_before = sha256(&persisted);

        // What `thread/resume` (or any unbounded caller) would return.
        let thread_id = protocol::ThreadId::from_string("01a1bede-de18-75b0-b89e-e45d3c067708")
            .expect("thread id");
        let unbounded_turns = crate::request_processors::thread_processor::thread_read_activity_projection::build_display_turns_from_rollout_items_for_thread(
            &rollout_items,
            thread_id,
        );
        let unbounded = thread_with(unbounded_turns);
        assert_eq!(
            first_image_data(&unbounded),
            Some(base64.clone()),
            "the unbounded projection must still carry the original base64"
        );

        // The `thread/read` copy.
        let mut bounded = unbounded.clone();
        assert_eq!(bound_mcp_image_payloads(&mut bounded), 1);
        let bounded_data = first_image_data(&bounded).expect("image part stays");
        assert!(bounded_data.starts_with(OMITTED_PREFIX));
        assert_ne!(
            bounded_data, base64,
            "the bounded copy must not carry base64"
        );

        // Bounding a response never touches the rollout on disk. This assertion
        // is a guard against accidentally introducing a write side effect into
        // the projection (the function only takes `&mut Thread`), not evidence
        // that the projection is correct — the base64 check below is that.
        let after = tokio::fs::read(&rollout_path).await.expect("read rollout");
        assert_eq!(
            sha256(&after),
            sha_before,
            "the persisted rollout must be byte-identical"
        );
        assert!(
            String::from_utf8_lossy(&after).contains(&base64),
            "the original base64 is still retrievable from the rollout"
        );
        assert!(
            !serde_json::to_string(&bounded)
                .expect("serialize bounded")
                .contains(&base64),
            "the bounded response must not contain the base64 anywhere"
        );
    }

    fn first_image_data(thread: &Thread) -> Option<String> {
        thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .find_map(|item| match item {
                ThreadItem::McpToolCall {
                    result: Some(result),
                    ..
                } => result.content.iter().find_map(|part| {
                    (part.get("type").and_then(Value::as_str) == Some("image"))
                        .then(|| part.get("data").and_then(Value::as_str))
                        .flatten()
                        .map(str::to_string)
                }),
                _ => None,
            })
    }

    fn sha256(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        format!("{:x}", sha2::Sha256::digest(bytes))
    }
}
