use crate::models::ContentItem;
use crate::models::ResponseItem;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

const START_MARKER: &str = "<mcp_input>";
const END_MARKER: &str = "</mcp_input>";

/// Canonical extension key advertised by the client for server-pushed inputs.
pub const MCP_INPUT_EXTENSION: &str = "io.morpheus/mcp-input";
/// Pre-rename extension key. Accepted on the read path during the transition;
/// never advertised. New senders must use [`MCP_INPUT_EXTENSION`].
pub const MCP_INPUT_LEGACY_EXTENSION: &str = "io.codex/mcp-input";

/// Typed capability object advertised under [`MCP_INPUT_EXTENSION`].
///
/// Servers parse this to learn how the client will deliver inputs. Keep the
/// shape stable: it is a cross-process contract, not an internal detail.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInputCapabilities {
    pub version: u32,
    pub accepts: McpInputAccepts,
    pub limits: McpInputLimits,
}

impl Default for McpInputCapabilities {
    fn default() -> Self {
        Self {
            version: 1,
            accepts: McpInputAccepts::default(),
            limits: McpInputLimits::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInputAccepts {
    pub text: bool,
    pub markdown: bool,
    pub image: bool,
    pub file: bool,
}

impl Default for McpInputAccepts {
    fn default() -> Self {
        Self {
            text: true,
            markdown: true,
            image: true,
            file: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInputLimits {
    pub max_text_bytes: usize,
    pub max_attachments: usize,
    pub max_image_bytes: usize,
}

impl Default for McpInputLimits {
    fn default() -> Self {
        Self {
            max_text_bytes: 64 * 1024,
            max_attachments: 8,
            max_image_bytes: 5 * 1024 * 1024,
        }
    }
}

/// A single input an MCP server pushed into the agent context out of band.
///
/// The legacy `content` blob is still carried as a fallback for old servers
/// that do not send `text`/`attachments`. New servers should send `text` (and
/// optional `attachments`) instead; `content` is only rendered when there is no
/// `text`, preserving the pre-`text` rendering byte-for-byte.
///
/// `server_name` always comes from the connection the input arrived on, never
/// from the payload, so it cannot be spoofed by the server.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInput {
    pub kind: McpInputKind,
    pub server_name: String,
    pub input_id: String,
    /// Optional human-readable body. When present, it is rendered as the main
    /// text instead of the opaque `content` JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    /// Optional attachments (images/files). Every field is optional so partial
    /// payloads deserialize; old rollouts without this field get an empty vec.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<McpAttachment>,
    /// Legacy server-provided content. Opaque to the client; only rendered when
    /// `text` is absent, matching the original behavior.
    #[serde(default)]
    #[ts(type = "unknown")]
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpAttachment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpInputKind {
    /// A server-initiated push of free-form input into the agent context.
    McpServer,
}

impl McpInput {
    /// Envelope line marking the provenance of a rendered MCP input.
    fn provenance_envelope(&self) -> String {
        let body = serde_json::json!({
            "kind": "mcp_server",
            "serverName": self.server_name,
            "inputId": self.input_id,
        });
        format!("{START_MARKER}{body}{END_MARKER}")
    }

    /// Legacy rendering: the whole `McpInput` as one JSON envelope. Used for
    /// content-only pushes so old servers keep byte-identical behavior.
    pub fn render_message_text(&self) -> String {
        let body = serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                r#"{{"kind":"mcp_server","serverName":"{}","inputId":"{}","content":null}}"#,
                self.server_name, self.input_id
            )
        });
        format!("{START_MARKER}{body}{END_MARKER}")
    }

    /// Renders the input as one or more message content parts.
    ///
    /// - No `text` and no attachments: legacy single JSON envelope (unchanged).
    /// - `text` present: provenance envelope + truncated text, no inlined JSON.
    /// - Image attachments with `data_url`: `InputImage` parts.
    /// - File attachments: one text reference line per file.
    ///
    /// Over-limit text/attachments/images are truncated or replaced with an
    /// explicit marker rather than dropped silently.
    pub fn to_response_item(&self) -> ResponseItem {
        let limits = McpInputLimits::default();
        let has_text = self.text.as_ref().is_some_and(|text| !text.is_empty());
        if !has_text && self.attachments.is_empty() {
            return ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: self.render_message_text(),
                }],
                phase: None,
            };
        }

        let mut content = vec![ContentItem::InputText {
            text: self.provenance_envelope(),
        }];

        if let Some(text) = self.text.as_ref() {
            content.push(ContentItem::InputText {
                text: truncate_text(text, limits.max_text_bytes),
            });
        }

        for (index, attachment) in self.attachments.iter().enumerate() {
            if index >= limits.max_attachments {
                let dropped = self.attachments.len() - limits.max_attachments;
                content.push(ContentItem::InputText {
                    text: format!("…truncated {dropped} attachments"),
                });
                break;
            }
            content.push(self.render_attachment(attachment, &limits));
        }

        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content,
            phase: None,
        }
    }

    fn render_attachment(&self, attachment: &McpAttachment, limits: &McpInputLimits) -> ContentItem {
        let kind = attachment.kind.as_deref().unwrap_or("");
        if kind == "image" {
            if let Some(data_url) = attachment.data_url.as_ref() {
                let byte_len = data_url.len();
                if byte_len > limits.max_image_bytes {
                    return ContentItem::InputText {
                        text: format!(
                            "…truncated image {} ({} bytes exceeds limit {})",
                            attachment_display_name(attachment),
                            byte_len,
                            limits.max_image_bytes
                        ),
                    };
                }
                return ContentItem::InputImage {
                    image_url: data_url.clone(),
                    detail: None,
                };
            }
        }
        ContentItem::InputText {
            text: attachment_reference_line(attachment),
        }
    }
}

fn attachment_display_name(attachment: &McpAttachment) -> &str {
    attachment
        .name
        .as_deref()
        .or(attachment.path.as_deref())
        .unwrap_or("attachment")
}

fn attachment_reference_line(attachment: &McpAttachment) -> String {
    let name = attachment_display_name(attachment);
    let mut line = format!("file: {name}");
    if let Some(path) = attachment.path.as_deref() {
        line.push_str(&format!(" ({path}"));
        if let Some(size) = attachment.size {
            line.push_str(&format!(", {size} bytes"));
        }
        line.push(')');
    } else if let Some(size) = attachment.size {
        line.push_str(&format!(" ({size} bytes)"));
    }
    line
}

/// Truncates `text` to at most `max_bytes` UTF-8 bytes on a char boundary and
/// appends an explicit marker naming how many bytes were removed.
fn truncate_text(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let removed = text.len() - end;
    format!("{}…truncated {removed} bytes", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::McpAttachment;
    use super::McpInput;
    use super::McpInputCapabilities;
    use super::McpInputKind;
    use crate::models::ContentItem;
    use crate::models::ResponseItem;

    fn content_only_input() -> McpInput {
        McpInput {
            kind: McpInputKind::McpServer,
            server_name: "github".to_string(),
            input_id: "evt-1".to_string(),
            text: None,
            attachments: Vec::new(),
            content: serde_json::json!({"hello": "world"}),
        }
    }

    #[test]
    fn renders_structured_provenance_and_marker() {
        let input = content_only_input();

        let text = input.render_message_text();
        assert!(text.starts_with("<mcp_input>"));
        assert!(text.ends_with("</mcp_input>"));
        assert!(text.contains("\"serverName\":\"github\""));
        assert!(text.contains("\"inputId\":\"evt-1\""));
        assert!(text.contains("\"content\":{\"hello\":\"world\"}"));
    }

    #[test]
    fn content_only_renders_legacy_single_envelope() {
        let input = content_only_input();
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        assert_eq!(
            content,
            vec![ContentItem::InputText {
                text: input.render_message_text(),
            }]
        );
    }

    #[test]
    fn text_renders_body_without_inlining_content_json() {
        let mut input = content_only_input();
        input.text = Some("deploy finished".to_string());
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        assert_eq!(content.len(), 2);
        let ContentItem::InputText { text: envelope } = &content[0] else {
            panic!("envelope must be text");
        };
        assert!(envelope.starts_with("<mcp_input>"));
        assert!(envelope.ends_with("</mcp_input>"));
        assert!(envelope.contains("\"serverName\":\"github\""));
        assert!(!envelope.contains("\"content\""));
        assert_eq!(
            content[1],
            ContentItem::InputText {
                text: "deploy finished".to_string(),
            }
        );
    }

    #[test]
    fn image_attachment_renders_input_image() {
        let mut input = content_only_input();
        input.text = Some("see image".to_string());
        input.attachments = vec![McpAttachment {
            kind: Some("image".to_string()),
            mime: Some("image/png".to_string()),
            name: Some("shot.png".to_string()),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            ..McpAttachment::default()
        }];
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        assert_eq!(
            content[2],
            ContentItem::InputImage {
                image_url: "data:image/png;base64,AAAA".to_string(),
                detail: None,
            }
        );
    }

    #[test]
    fn file_attachment_renders_reference_line() {
        let mut input = content_only_input();
        input.text = Some("see file".to_string());
        input.attachments = vec![McpAttachment {
            kind: Some("file".to_string()),
            name: Some("report.pdf".to_string()),
            path: Some("/tmp/report.pdf".to_string()),
            size: Some(2048),
            ..McpAttachment::default()
        }];
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        assert_eq!(
            content[2],
            ContentItem::InputText {
                text: "file: report.pdf (/tmp/report.pdf, 2048 bytes)".to_string(),
            }
        );
    }

    #[test]
    fn over_limit_text_is_truncated_with_marker() {
        let mut input = content_only_input();
        input.text = Some("a".repeat(70 * 1024));
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        let ContentItem::InputText { text } = &content[1] else {
            panic!("expected text");
        };
        assert!(text.ends_with("…truncated 6144 bytes"), "{text}");
        assert_eq!(text.len(), 64 * 1024 + "…truncated 6144 bytes".len());
    }

    #[test]
    fn over_limit_attachments_are_truncated_with_marker() {
        let mut input = content_only_input();
        input.text = Some("many files".to_string());
        input.attachments = (0..10)
            .map(|index| McpAttachment {
                kind: Some("file".to_string()),
                name: Some(format!("f{index}.txt")),
                ..McpAttachment::default()
            })
            .collect();
        let ResponseItem::Message { content, .. } = input.to_response_item() else {
            panic!("expected message");
        };
        // envelope + text + 8 attachments + truncation marker
        assert_eq!(content.len(), 1 + 1 + 8 + 1);
        let ContentItem::InputText { text } = content.last().unwrap() else {
            panic!("expected marker");
        };
        assert_eq!(text, "…truncated 2 attachments");
    }

    #[test]
    fn old_rollout_without_new_fields_deserializes() {
        let json = serde_json::json!({
            "kind": "mcp_server",
            "serverName": "github",
            "inputId": "evt-1",
            "content": {"hello": "world"},
        });
        let input: McpInput = serde_json::from_value(json).expect("old rollout deserializes");
        assert_eq!(input.text, None);
        assert!(input.attachments.is_empty());
        assert_eq!(input.content, serde_json::json!({"hello": "world"}));
    }

    #[test]
    fn capabilities_round_trip_is_stable() {
        let capabilities = McpInputCapabilities::default();
        let value = serde_json::to_value(&capabilities).expect("capabilities serialize");
        assert_eq!(
            value,
            serde_json::json!({
                "version": 1,
                "accepts": {
                    "text": true,
                    "markdown": true,
                    "image": true,
                    "file": true,
                },
                "limits": {
                    "maxTextBytes": 65536,
                    "maxAttachments": 8,
                    "maxImageBytes": 5242880,
                },
            })
        );
        let parsed: McpInputCapabilities =
            serde_json::from_value(value).expect("capabilities deserialize");
        assert_eq!(parsed, capabilities);
    }
}
