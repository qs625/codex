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
