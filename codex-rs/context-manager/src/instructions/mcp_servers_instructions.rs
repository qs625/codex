use protocol::protocol::MCP_SERVERS_INSTRUCTIONS_CLOSE_TAG;
use protocol::protocol::MCP_SERVERS_INSTRUCTIONS_OPEN_TAG;

use super::ContextualUserFragment;

/// A single MCP server's `initialize` instructions, rendered once into the
/// initialization context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerInstructionsEntry {
    pub name: String,
    pub instructions: String,
}

/// Model-visible `MCP Servers` initialization-context section.
///
/// The same rendered text is used for the developer message and the UI section
/// projection, so the model and the audit view can never drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServersInstructions {
    servers: Vec<McpServerInstructionsEntry>,
}

impl McpServersInstructions {
    /// Build the section from servers that actually returned non-empty
    /// `initialize` instructions. Returns `None` when nothing would render, so
    /// threads without MCP instructions never gain an empty section.
    pub fn from_servers(servers: Vec<McpServerInstructionsEntry>) -> Option<Self> {
        let servers = servers
            .into_iter()
            .filter(|server| !server.instructions.trim().is_empty())
            .collect::<Vec<_>>();
        if servers.is_empty() {
            return None;
        }
        Some(Self { servers })
    }
}

impl ContextualUserFragment for McpServersInstructions {
    const ROLE: &'static str = "developer";
    const START_MARKER: &'static str = MCP_SERVERS_INSTRUCTIONS_OPEN_TAG;
    const END_MARKER: &'static str = MCP_SERVERS_INSTRUCTIONS_CLOSE_TAG;

    fn body(&self) -> String {
        let mut lines = vec![
            "## MCP Servers".to_string(),
            "The following instructions were provided by MCP servers during initialization."
                .to_string(),
        ];
        for server in &self.servers {
            lines.push(format!("### {}", server.name));
            lines.push(server.instructions.trim().to_string());
        }
        format!("\n{}\n", lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, instructions: &str) -> McpServerInstructionsEntry {
        McpServerInstructionsEntry {
            name: name.to_string(),
            instructions: instructions.to_string(),
        }
    }

    #[test]
    fn renders_each_server_once_in_name_order() {
        let section = McpServersInstructions::from_servers(vec![
            entry("alpha", "Alpha instructions."),
            entry("beta", "Beta instructions."),
        ])
        .expect("section");
        assert_eq!(
            section.render(),
            format!(
                "{MCP_SERVERS_INSTRUCTIONS_OPEN_TAG}\n## MCP Servers\nThe following instructions were provided by MCP servers during initialization.\n### alpha\nAlpha instructions.\n### beta\nBeta instructions.\n{MCP_SERVERS_INSTRUCTIONS_CLOSE_TAG}"
            )
        );
    }

    #[test]
    fn skips_servers_without_instructions() {
        assert!(
            McpServersInstructions::from_servers(vec![
                entry("blank", "   "),
                entry("empty", ""),
            ])
            .is_none()
        );
    }

    #[test]
    fn model_message_matches_section_render() {
        let section = McpServersInstructions::from_servers(vec![entry("alpha", "Alpha.")])
            .expect("section");
        let rendered = section.render();
        let message = ContextualUserFragment::into(section);
        let protocol::models::ResponseItem::Message { role, content, .. } = message else {
            panic!("expected developer message");
        };
        assert_eq!(role, "developer");
        let [protocol::models::ContentItem::InputText { text }] = content.as_slice() else {
            panic!("expected single input text");
        };
        assert_eq!(text, &rendered, "model message must equal the UI render");
        assert!(text.starts_with(MCP_SERVERS_INSTRUCTIONS_OPEN_TAG));
    }
}
