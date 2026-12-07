use app_server_protocol::McpToolCallResult;
use app_server_protocol::Thread;
use app_server_protocol::ThreadItem;
use serde_json::Value as JsonValue;

// Temporary bandaid for remote clients: thread/resume can include large MCP and
// image-generation payloads. Keep this response-only so persisted rollout
// history, model resume history, and other APIs stay unchanged.
const REDACTED_PAYLOAD: &str = "[redacted]";
const CHATGPT_REMOTE_CLIENT_NAMES: &[&str] =
    &["codex_chatgpt_android_remote", "codex_chatgpt_ios_remote"];
// MCP inputs reach remote resume with full text and base64 `dataUrl`
// attachments. Cap the text and the legacy `content` blob at the same size;
// attachment bytes are always dropped while keeping their metadata.
const MCP_INPUT_REMOTE_MAX_BYTES: usize = 64 * 1024;

pub(super) fn should_redact_thread_resume_payloads(client_name: Option<&str>) -> bool {
    client_name.is_some_and(|client_name| CHATGPT_REMOTE_CLIENT_NAMES.contains(&client_name))
}

pub(super) fn redact_thread_resume_payloads(thread: &mut Thread) {
    for turn in &mut thread.turns {
        turn.items.retain_mut(|item| match item {
            ThreadItem::McpToolCall {
                arguments,
                result,
                error,
                ..
            } => {
                *arguments = JsonValue::String(REDACTED_PAYLOAD.to_string());
                if result.is_some() {
                    *result = Some(Box::new(redacted_mcp_tool_call_result()));
                }
                if let Some(error) = error {
                    error.message = REDACTED_PAYLOAD.to_string();
                }
                true
            }
            ThreadItem::ImageGeneration { .. } => false,
            ThreadItem::McpInput {
                text,
                attachments,
                content,
                ..
            } => {
                if let Some(text) = text {
                    truncate_mcp_input_text(text, MCP_INPUT_REMOTE_MAX_BYTES);
                }
                for attachment in attachments.iter_mut() {
                    attachment.data_url = None;
                }
                let content_bytes = mcp_input_content_bytes(content);
                if content_bytes > MCP_INPUT_REMOTE_MAX_BYTES {
                    *content = truncated_mcp_input_content(content_bytes);
                }
                true
            }
            ThreadItem::UserMessage { .. }
            | ThreadItem::HookPrompt { .. }
            | ThreadItem::InjectedContext { .. }
            | ThreadItem::AgentMessage { .. }
            | ThreadItem::Plan { .. }
            | ThreadItem::Reasoning { .. }
            | ThreadItem::CommandExecution { .. }
            | ThreadItem::CodeModeCellNotification { .. }
            | ThreadItem::CommandExecutionNotification { .. }
            | ThreadItem::CommandWait { .. }
            | ThreadItem::CommandWriteStdin { .. }
            | ThreadItem::FileChange { .. }
            | ThreadItem::BuiltinToolCall { .. }
            | ThreadItem::DynamicToolCall { .. }
            | ThreadItem::EventDrivenToolCall { .. }
            | ThreadItem::EventDrivenTool { .. }
            | ThreadItem::EventCommandCall { .. }
            | ThreadItem::EventCommandEvent { .. }
            | ThreadItem::ThreadGoalUpdate { .. }
            | ThreadItem::CollabAgentMessage { .. }
            | ThreadItem::ClientRecovery { .. }
            | ThreadItem::ModelStreamRecovery { .. }
            | ThreadItem::CollabAgentToolCall { .. }
            | ThreadItem::CollabAgentStatusUpdate { .. }
            | ThreadItem::WorkflowRunProgress { .. }
            | ThreadItem::WebSearch { .. }
            | ThreadItem::ImageView { .. }
            | ThreadItem::EnteredReviewMode { .. }
            | ThreadItem::ExitedReviewMode { .. }
            | ThreadItem::ContextCompaction { .. } => true,
        });
    }
}

/// Truncates over-limit MCP input text on a char boundary and appends the same
/// `…truncated N bytes` marker the model-side renderer uses, so remote clients
/// can tell a truncated body from a genuinely short one.
fn truncate_mcp_input_text(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let removed = text.len() - end;
    text.truncate(end);
    text.push_str(&truncation_marker(removed));
}

fn mcp_input_content_bytes(content: &JsonValue) -> usize {
    serde_json::to_string(content)
        .map(|serialized| serialized.len())
        .unwrap_or_default()
}

/// Replaces an over-limit legacy `content` blob with a compact summary. The
/// value is opaque to clients and only rendered when `text` is absent, so the
/// shape does not matter; the marker keeps the loss visible.
fn truncated_mcp_input_content(content_bytes: usize) -> JsonValue {
    JsonValue::String(truncation_marker(
        content_bytes.saturating_sub(MCP_INPUT_REMOTE_MAX_BYTES),
    ))
}

fn truncation_marker(removed_bytes: usize) -> String {
    format!("…truncated {removed_bytes} bytes")
}

fn redacted_mcp_tool_call_result() -> McpToolCallResult {
    McpToolCallResult {
        content: vec![serde_json::json!({
            "type": "text",
            "text": REDACTED_PAYLOAD,
        })],
        structured_content: None,
        meta: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::McpToolCallError;
    use app_server_protocol::McpToolCallStatus;
    use app_server_protocol::SessionSource;
    use app_server_protocol::ThreadLifecycleStatus;
    use app_server_protocol::Turn;
    use app_server_protocol::TurnItemsView;
    use app_server_protocol::TurnStatus;
    use pretty_assertions::assert_eq;
    use protocol::mcp_input::McpAttachment;
    use protocol::mcp_input::McpInputSource;
    use protocol::mcp_input::McpInputSourceKind;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::test_path_buf;

    #[test]
    fn redacts_mcp_success_result_and_removes_image_generation() {
        let mut thread = test_thread(vec![
            ThreadItem::AgentMessage {
                id: "agent-1".to_string(),
                text: "kept".to_string(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            },
            ThreadItem::McpToolCall {
                id: "mcp-1".to_string(),
                server: "docs".to_string(),
                tool: "lookup".to_string(),
                status: McpToolCallStatus::Completed,
                arguments: serde_json::json!({"secret":"argument"}),
                mcp_app_resource_uri: Some("ui://widget/lookup.html".to_string()),
                result: Some(Box::new(McpToolCallResult {
                    content: vec![serde_json::json!({
                        "type": "text",
                        "text": "secret result"
                    })],
                    structured_content: Some(serde_json::json!({"secret":"structured"})),
                    meta: Some(serde_json::json!({"secret":"meta"})),
                })),
                error: None,
                duration_ms: Some(8),
                created_at_ms: None,
            },
            ThreadItem::ImageGeneration {
                id: "ig-1".to_string(),
                status: "completed".to_string(),
                arguments: serde_json::json!({"prompt": "revised"}),
                revised_prompt: Some("revised".to_string()),
                result: "base64-result".to_string(),
                saved_path: Some(test_path_buf("/tmp/ig-1.png").abs()),
                image_url: Some("data:image/png;base64,Zm9v".to_string()),
            },
        ]);

        redact_thread_resume_payloads(&mut thread);

        assert_eq!(thread.turns[0].items.len(), 2);
        assert_eq!(
            thread.turns[0].items[0],
            ThreadItem::AgentMessage {
                id: "agent-1".to_string(),
                text: "kept".to_string(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            }
        );
        assert_eq!(
            thread.turns[0].items[1],
            ThreadItem::McpToolCall {
                id: "mcp-1".to_string(),
                server: "docs".to_string(),
                tool: "lookup".to_string(),
                status: McpToolCallStatus::Completed,
                arguments: JsonValue::String(REDACTED_PAYLOAD.to_string()),
                mcp_app_resource_uri: Some("ui://widget/lookup.html".to_string()),
                result: Some(Box::new(redacted_mcp_tool_call_result())),
                error: None,
                duration_ms: Some(8),
                created_at_ms: None,
            }
        );
    }

    #[test]
    fn redacts_mcp_error_message() {
        let mut thread = test_thread(vec![ThreadItem::McpToolCall {
            id: "mcp-1".to_string(),
            server: "docs".to_string(),
            tool: "lookup".to_string(),
            status: McpToolCallStatus::Failed,
            arguments: serde_json::json!({"secret":"argument"}),
            mcp_app_resource_uri: None,
            result: None,
            error: Some(McpToolCallError {
                message: "secret error".to_string(),
            }),
            duration_ms: Some(8),
            created_at_ms: None,
        }]);

        redact_thread_resume_payloads(&mut thread);

        assert_eq!(
            thread.turns[0].items[0],
            ThreadItem::McpToolCall {
                id: "mcp-1".to_string(),
                server: "docs".to_string(),
                tool: "lookup".to_string(),
                status: McpToolCallStatus::Failed,
                arguments: JsonValue::String(REDACTED_PAYLOAD.to_string()),
                mcp_app_resource_uri: None,
                result: None,
                error: Some(McpToolCallError {
                    message: REDACTED_PAYLOAD.to_string(),
                }),
                duration_ms: Some(8),
                created_at_ms: None,
            }
        );
    }

    #[test]
    fn redacts_remote_mcp_input_payloads_but_keeps_provenance() {
        let oversized_text = "a".repeat(70 * 1024);
        let oversized_content = serde_json::json!({
            "blob": "x".repeat(70 * 1024),
        });
        let mut thread = test_thread(vec![mcp_input_item(
            Some(oversized_text),
            vec![
                McpAttachment {
                    kind: Some("image".to_string()),
                    mime: Some("image/png".to_string()),
                    name: Some("shot.png".to_string()),
                    path: Some("/tmp/shot.png".to_string()),
                    data_url: Some(format!("data:image/png;base64,{}", "A".repeat(4096))),
                    size: Some(4096),
                },
                McpAttachment {
                    kind: Some("file".to_string()),
                    mime: Some("application/pdf".to_string()),
                    name: Some("report.pdf".to_string()),
                    path: Some("/tmp/report.pdf".to_string()),
                    data_url: Some(format!("data:application/pdf;base64,{}", "B".repeat(4096))),
                    size: Some(2048),
                },
            ],
            oversized_content,
        )]);

        redact_thread_resume_payloads(&mut thread);

        let ThreadItem::McpInput {
            id,
            server_name,
            input_id,
            source,
            text,
            attachments,
            content,
            created_at_ms,
        } = &thread.turns[0].items[0]
        else {
            panic!("expected MCP input item");
        };
        assert_eq!(*created_at_ms, Some(1_700_000_000_000));

        // Provenance facts drive the remote source chip and must survive.
        assert_eq!(id, "mcp-input-1");
        assert_eq!(server_name, "lark");
        assert_eq!(input_id, "om_1");
        assert_eq!(
            source,
            &Some(McpInputSource {
                kind: McpInputSourceKind::ExternalApp,
                label: Some("Feishu".to_string()),
                r#ref: Some("om_1".to_string()),
            })
        );

        // Oversized text is truncated on a char boundary with a visible marker.
        let text = text.as_ref().expect("text kept");
        assert!(text.ends_with("…truncated 6144 bytes"), "{text}");
        assert_eq!(text.len(), 64 * 1024 + "…truncated 6144 bytes".len());

        // Attachment bytes are dropped; metadata is preserved verbatim.
        assert_eq!(attachments.len(), 2);
        assert!(attachments.iter().all(|attachment| attachment.data_url.is_none()));
        assert_eq!(
            attachments[0],
            McpAttachment {
                kind: Some("image".to_string()),
                mime: Some("image/png".to_string()),
                name: Some("shot.png".to_string()),
                path: Some("/tmp/shot.png".to_string()),
                data_url: None,
                size: Some(4096),
            }
        );
        assert_eq!(
            attachments[1],
            McpAttachment {
                kind: Some("file".to_string()),
                mime: Some("application/pdf".to_string()),
                name: Some("report.pdf".to_string()),
                path: Some("/tmp/report.pdf".to_string()),
                data_url: None,
                size: Some(2048),
            }
        );

        // The opaque legacy content blob is capped too, with the same marker.
        let content = content.as_str().expect("content replaced by summary");
        assert!(content.starts_with("…truncated "), "{content}");
        assert!(content.ends_with(" bytes"), "{content}");
    }

    #[test]
    fn keeps_under_limit_mcp_input_text_and_content() {
        let content = serde_json::json!({"hello": "world"});
        let mut thread = test_thread(vec![mcp_input_item(
            Some("deploy finished".to_string()),
            vec![McpAttachment {
                kind: Some("image".to_string()),
                name: Some("shot.png".to_string()),
                data_url: Some("data:image/png;base64,AAAA".to_string()),
                ..McpAttachment::default()
            }],
            content.clone(),
        )]);

        redact_thread_resume_payloads(&mut thread);

        let ThreadItem::McpInput {
            text,
            attachments,
            content: redacted_content,
            ..
        } = &thread.turns[0].items[0]
        else {
            panic!("expected MCP input item");
        };
        assert_eq!(text.as_deref(), Some("deploy finished"));
        assert_eq!(redacted_content, &content);
        // Attachment bytes are still stripped even when the text is short.
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].data_url, None);
        assert_eq!(attachments[0].name.as_deref(), Some("shot.png"));
    }

    #[test]
    fn leaves_mcp_input_untouched_for_non_remote_clients() {
        let oversized_text = "a".repeat(70 * 1024);
        let data_url = "data:image/png;base64,AAAA".to_string();
        let content = serde_json::json!({"blob": "x".repeat(70 * 1024)});
        let thread = test_thread(vec![mcp_input_item(
            Some(oversized_text.clone()),
            vec![McpAttachment {
                kind: Some("image".to_string()),
                data_url: Some(data_url.clone()),
                ..McpAttachment::default()
            }],
            content.clone(),
        )]);
        let before = serde_json::to_value(&thread).expect("thread serializes");

        for client_name in [
            None,
            Some("some_other_client"),
            Some("root_worker_prototype_electron"),
        ] {
            assert!(
                !should_redact_thread_resume_payloads(client_name),
                "{client_name:?} must not trigger remote redaction"
            );
        }

        // Production only calls the redactor when the guard above is true, so
        // the local app-ui resume payload stays byte-for-byte unchanged.
        assert_eq!(
            serde_json::to_value(&thread).expect("thread serializes"),
            before
        );
        let ThreadItem::McpInput {
            text,
            attachments,
            content: kept_content,
            ..
        } = &thread.turns[0].items[0]
        else {
            panic!("expected MCP input item");
        };
        assert_eq!(text.as_deref(), Some(oversized_text.as_str()));
        assert_eq!(attachments[0].data_url.as_deref(), Some(data_url.as_str()));
        assert_eq!(kept_content, &content);
    }

    fn mcp_input_item(
        text: Option<String>,
        attachments: Vec<McpAttachment>,
        content: JsonValue,
    ) -> ThreadItem {
        ThreadItem::McpInput {
            id: "mcp-input-1".to_string(),
            server_name: "lark".to_string(),
            input_id: "om_1".to_string(),
            source: Some(McpInputSource {
                kind: McpInputSourceKind::ExternalApp,
                label: Some("Feishu".to_string()),
                r#ref: Some("om_1".to_string()),
            }),
            text,
            attachments,
            content,
            created_at_ms: Some(1_700_000_000_000),
        }
    }

    fn test_thread(items: Vec<ThreadItem>) -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: "preview".to_string(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: vec![Turn {
                id: "turn-1".to_string(),
                items,
                items_view: TurnItemsView::Full,
                status: TurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                duration_ms: None,
            }],
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }
}
