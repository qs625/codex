use codex_connectors_api::AppInfo;
use mcp_types::CODEX_APPS_MCP_SERVER_NAME;
use protocol::protocol::APPS_INSTRUCTIONS_CLOSE_TAG;
use protocol::protocol::APPS_INSTRUCTIONS_OPEN_TAG;

use super::ContextualUserFragment;

#[derive(Debug, Clone, PartialEq)]
pub struct AppsInstructions {
    accessible_enabled_count: usize,
}

impl AppsInstructions {
    pub fn from_connectors(connectors: &[AppInfo]) -> Option<Self> {
        let accessible_enabled_count = connectors
            .iter()
            .filter(|connector| connector.is_accessible && connector.is_enabled)
            .count();
        (accessible_enabled_count > 0).then_some(Self {
            accessible_enabled_count,
        })
    }

    pub fn structured_fact(&self) -> protocol::protocol::InitContextAppsFact {
        protocol::protocol::InitContextAppsFact {
            available: self.accessible_enabled_count > 0,
        }
    }
}

impl ContextualUserFragment for AppsInstructions {
    const ROLE: &'static str = "developer";
    const START_MARKER: &'static str = APPS_INSTRUCTIONS_OPEN_TAG;
    const END_MARKER: &'static str = APPS_INSTRUCTIONS_CLOSE_TAG;

    fn body(&self) -> String {
        format!(
            "\n## Apps (Connectors)\nApps (Connectors) can be explicitly triggered in user messages in the format `[$app-name](app://{{connector_id}})`. Apps can also be implicitly triggered as long as the context suggests usage of available apps.\nAn app is equivalent to a set of MCP tools within the `{CODEX_APPS_MCP_SERVER_NAME}` MCP.\nAn installed app's MCP tools are either provided to you already, or can be lazy-loaded through the `tool_search` tool. If `tool_search` is available, the apps that are searchable by `tools_search` will be listed by it.\nDo not additionally call list_mcp_resources or list_mcp_resource_templates for apps.\n"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_fact_only_claims_rendered_availability() {
        let instructions = AppsInstructions {
            accessible_enabled_count: 3,
        };
        assert!(instructions.structured_fact().available);
        assert!(!instructions.render().contains('3'));
    }
}
