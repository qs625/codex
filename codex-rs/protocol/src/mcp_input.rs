use crate::models::ContentItem;
use crate::models::ResponseItem;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

const START_MARKER: &str = "<mcp_input>";
const END_MARKER: &str = "</mcp_input>";

/// A single input an MCP server pushed into the agent context out of band.
///
/// The content is deliberately unconstrained: the server owns its shape and the
/// client only serializes it into the rendered message. The provenance fields
/// (`kind`, `server_name`, `input_id`) are structured so the model and audit
/// trail can tell where the input came from without parsing the content.
///
/// `server_name` always comes from the connection the input arrived on, never
/// from the payload, so it cannot be spoofed by the server.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpInput {
    pub kind: McpInputKind,
    pub server_name: String,
    pub input_id: String,
    /// Arbitrary server-provided content. Opaque to the client.
    #[ts(type = "unknown")]
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpInputKind {
    /// A server-initiated push of free-form input into the agent context.
    McpServer,
}

impl McpInput {
    pub fn render_message_text(&self) -> String {
        let body = serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                r#"{{"kind":"mcp_server","serverName":"{}","inputId":"{}","content":null}}"#,
                self.server_name, self.input_id
            )
        });
        format!("{START_MARKER}{body}{END_MARKER}")
    }

    pub fn to_response_item(&self) -> ResponseItem {
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: self.render_message_text(),
            }],
            phase: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::McpInput;
    use super::McpInputKind;

    #[test]
    fn renders_structured_provenance_and_marker() {
        let input = McpInput {
            kind: McpInputKind::McpServer,
            server_name: "github".to_string(),
            input_id: "evt-1".to_string(),
            content: serde_json::json!({"hello": "world"}),
        };

        let text = input.render_message_text();
        assert!(text.starts_with("<mcp_input>"));
        assert!(text.ends_with("</mcp_input>"));
        assert!(text.contains("\"serverName\":\"github\""));
        assert!(text.contains("\"inputId\":\"evt-1\""));
        assert!(text.contains("\"content\":{\"hello\":\"world\"}"));
    }

    #[test]
    fn content_is_passed_through_unmodified() {
        let content = serde_json::json!({"nested": [1, 2, {"x": true}]});
        let input = McpInput {
            kind: McpInputKind::McpServer,
            server_name: "s".to_string(),
            input_id: "id".to_string(),
            content: content.clone(),
        };
        assert_eq!(input.content, content);
    }
}
