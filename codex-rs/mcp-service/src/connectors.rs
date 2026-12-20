//! Connector discovery surface.
//!
//! Connectors (ChatGPT app MCP tools) were only ever produced by the
//! host-owned `codex_apps` MCP server, which was removed in 62b5e939. With that
//! server gone, no `ToolInfo` carries connector metadata, so every
//! connector-derived result here is empty. The functions are kept as thin
//! empty stubs so the session/app-server/TUI connector plumbing keeps
//! compiling without reintroducing the removed server.

use connectors_api::AppInfo;
use mcp_types::ToolInfo;

pub fn accessible_connectors_from_mcp_tools(_mcp_tools: &[ToolInfo]) -> Vec<AppInfo> {
    Vec::new()
}
