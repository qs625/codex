use crate::models::ContentItem;
use crate::models::ResponseItem;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

const START_MARKER: &str = "<mcp_input>";
const END_MARKER: &str = "</mcp_input>";

/// Canonical extension key advertised by the client for server-pushed inputs.
pub const MCP_INPUT_EXTENSION: &str = "mcp-input";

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
///
/// `source` is a declarative provenance claim supplied by the pushing server.
/// Unlike `server_name` it is not verified by the client and must not be
/// treated as trusted identity. It never enters the rendered envelope or the
/// model body; it is carried as structured fact alongside the input.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInput {
    pub kind: McpInputKind,
    pub server_name: String,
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
    /// Optional structured provenance for where this input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<McpInputSource>,
    /// Wall-clock time the input was pushed, in Unix milliseconds. Durable so
    /// replay can show the input's own clock instead of the consuming turn's.
    /// Old rollouts predate the field and deserialize as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub created_at_ms: Option<i64>,
}

/// Structured provenance claim for an inbound input.
///
/// This is declarative data reported by the pushing server, not a verified
/// identity. `label` is a human-readable source name (e.g. "Feishu"). Any
/// platform-native id (e.g. a Lark `message.id`) belongs to that server's own
/// structured body, never to this protocol source.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInputSource {
    pub kind: McpInputSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpInputSourceKind {
    Client,
    Agent,
    Event,
    ExternalApp,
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
    /// Serializes the legacy envelope body, which is the `McpInput` fields
    /// minus `source`. Provenance is a structured fact, never part of the
    /// rendered model body, so this keeps rendering byte-identical whether or
    /// not `source` is present.
    fn legacy_envelope_body(&self) -> serde_json::Result<String> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct LegacyEnvelope<'a> {
            kind: McpInputKind,
            server_name: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            text: Option<&'a str>,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            attachments: &'a Vec<McpAttachment>,
            content: &'a serde_json::Value,
        }

        serde_json::to_string(&LegacyEnvelope {
            kind: self.kind,
            server_name: &self.server_name,
            text: self.text.as_deref(),
            attachments: &self.attachments,
            content: &self.content,
        })
    }

    /// Envelope line marking the provenance of a rendered MCP input.
    fn provenance_envelope(&self) -> String {
        render_provenance_envelope(&self.server_name)
    }

    /// Legacy rendering: the legacy `McpInput` fields (everything except
    /// `source`) as one JSON envelope. Used for content-only pushes so old
    /// servers keep byte-identical behavior.
    pub fn render_message_text(&self) -> String {
        // `LegacyEnvelope` only holds serde-serializable fields; keep the
        // fallback a fixed valid JSON object instead of unescaped interpolation.
        let body = self
            .legacy_envelope_body()
            .unwrap_or_else(|_| r#"{"error":"serialization failed"}"#.to_string());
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

/// Renders the canonical `<mcp_input>{"source":"<name>"}</mcp_input>`
/// provenance envelope for one input. This is the single source of the envelope
/// format: MCP input rendering and the client-input provenance injection both go
/// through it so the shape can never drift between the two.
///
/// The envelope carries only the origin `source`; no server name or input id.
/// Any platform-specific addressing data (e.g. a Lark `message.id`) belongs to
/// the originating server's own structured body, never to this envelope.
pub fn render_provenance_envelope(source: &str) -> String {
    let body = serde_json::json!({ "source": source });
    format!("{START_MARKER}{body}{END_MARKER}")
}

/// Recognizes exactly a `{"source":"client"}` provenance envelope rendered by
/// [`render_provenance_envelope`], returning `true`. Used to strip the envelope
/// from model-facing text where a pure body is required (e.g. hook
/// `input_messages`) without touching any real server-pushed MCP input, whose
/// source is never `"client"`.
pub fn is_client_provenance_envelope(text: &str) -> bool {
    let trimmed = text.trim();
    let Some(body) = trimmed
        .strip_prefix(START_MARKER)
        .and_then(|rest| rest.strip_suffix(END_MARKER))
    else {
        return false;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    parsed
        .as_object()
        .and_then(|object| object.get("source"))
        .and_then(serde_json::Value::as_str)
        == Some("client")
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
    use super::is_client_provenance_envelope;
    use super::render_provenance_envelope;
    use crate::models::ContentItem;
    use crate::models::ResponseItem;

    #[test]
    fn provenance_envelope_carries_only_source() {
        let envelope = render_provenance_envelope("client");
        assert_eq!(envelope, r#"<mcp_input>{"source":"client"}</mcp_input>"#);
        assert!(is_client_provenance_envelope(&envelope));
        // No server name or input id ever appears in the envelope.
        assert!(!envelope.contains("serverName"));
        assert!(!envelope.contains("inputId"));

        // A non-client source is not a client envelope.
        assert!(!is_client_provenance_envelope(&render_provenance_envelope(
            "lark"
        )));
        // Ordinary text is never an envelope.
        assert!(!is_client_provenance_envelope("hello"));
    }

    fn content_only_input() -> McpInput {
        McpInput {
            kind: McpInputKind::McpServer,
            server_name: "github".to_string(),
            text: None,
            attachments: Vec::new(),
            content: serde_json::json!({"hello": "world"}),
            source: None,
            created_at_ms: None,
        }
    }

    #[test]
    fn renders_structured_provenance_and_marker() {
        let input = content_only_input();

        let text = input.render_message_text();
        assert!(text.starts_with("<mcp_input>"));
        assert!(text.ends_with("</mcp_input>"));
        // Content-only pushes keep the legacy envelope: it is the whole body,
        // so it still carries the server name. There is no server input id.
        assert!(text.contains("\"serverName\":\"github\""));
        assert!(!text.contains("\"inputId\""));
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
        assert!(envelope.contains("\"source\":\"github\""));
        assert!(!envelope.contains("\"serverName\""));
        assert!(!envelope.contains("\"inputId\""));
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
        assert_eq!(input.source, None);
        assert_eq!(input.created_at_ms, None);
        // A source-less input still serializes without a `source` key, so old
        // payloads round-trip byte-for-byte.
        let serialized = serde_json::to_value(&input).expect("input serializes");
        assert!(serialized.get("source").is_none());
    }

    #[test]
    fn created_at_ms_is_carried_and_skipped_when_absent() {
        let mut input = content_only_input();
        input.created_at_ms = Some(1_700_000_000_000);
        let value = serde_json::to_value(&input).expect("input serializes");
        assert_eq!(value["createdAtMs"], serde_json::json!(1_700_000_000_000i64));

        input.created_at_ms = None;
        let value = serde_json::to_value(&input).expect("input serializes");
        assert!(
            value.get("createdAtMs").is_none(),
            "absent time must not change the legacy wire shape"
        );
    }

    /// The timestamp is display/audit-only: it must never enter the model body
    /// or the rendered `<mcp_input>` envelope.
    #[test]
    fn created_at_ms_does_not_change_rendering() {
        let legacy = content_only_input();
        let mut timed = legacy.clone();
        timed.created_at_ms = Some(1_700_000_000_000);
        assert_eq!(timed.to_response_item(), legacy.to_response_item());
        assert_eq!(timed.render_message_text(), legacy.render_message_text());
        assert!(!timed.render_message_text().contains("1700000000000"));
    }

    #[test]
    fn source_is_preserved_without_changing_rendering() {
        let legacy = content_only_input();
        let mut with_source = legacy.clone();
        with_source.source = Some(super::McpInputSource {
            kind: super::McpInputSourceKind::ExternalApp,
            label: Some("飞书".to_string()),
        });

        // Rendering is unaffected by provenance: `source` never enters the
        // model body or the `<mcp_input>` envelope.
        assert_eq!(
            with_source.to_response_item(),
            legacy.to_response_item()
        );
        assert_eq!(
            with_source.render_message_text(),
            legacy.render_message_text()
        );

        // The structured facts survive a serialize/deserialize round-trip.
        let value = serde_json::to_value(&with_source).expect("input serializes");
        assert_eq!(
            value["source"],
            serde_json::json!({
                "kind": "external_app",
                "label": "飞书",
            })
        );
        // The protocol source carries no platform id.
        assert!(value["source"].get("ref").is_none());
        let parsed: McpInput = serde_json::from_value(value).expect("input deserializes");
        assert_eq!(parsed.source, with_source.source);
    }

    /// Guard for `LegacyEnvelope`: with no `source`, the rendered body must
    /// stay identical to serializing the whole `McpInput`. If a future field is
    /// added to `McpInput` but not to `LegacyEnvelope`, this fails instead of
    /// silently dropping it from the rendered envelope.
    #[test]
    fn legacy_envelope_body_matches_full_serde_without_source() {
        let mut with_text_and_files = content_only_input();
        with_text_and_files.text = Some("body".to_string());
        with_text_and_files.attachments = vec![McpAttachment {
            kind: Some("file".to_string()),
            name: Some("report.pdf".to_string()),
            size: Some(2048),
            ..McpAttachment::default()
        }];

        for input in [content_only_input(), with_text_and_files] {
            assert_eq!(input.source, None);
            let body = input
                .legacy_envelope_body()
                .expect("legacy envelope serializes");
            assert_eq!(body, serde_json::to_string(&input).expect("input serializes"));
        }
    }

    /// Compile-time guard for the same invariant: this destructuring has no
    /// `..`, so adding or removing a `McpInput` field breaks compilation here.
    /// It closes the blind spot of the byte-equality test above, which cannot
    /// see a new field that is skipped when it holds its default value. Keep
    /// `LegacyEnvelope` (everything except `source`) in sync when this fails.
    #[test]
    fn mcp_input_field_set_is_reviewed() {
        let input = content_only_input();
        let McpInput {
            kind: _,
            server_name: _,
            text: _,
            attachments: _,
            content: _,
            source: _,
            created_at_ms: _,
        } = input;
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
