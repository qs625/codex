use std::collections::BTreeSet;

use codex_connectors_api::AppInfo;
use codex_connectors_api::metadata::connector_display_label;
use codex_context_manager::ContextualUserFragment;
use codex_context_manager::PluginInstructions;
use mcp_types::CODEX_APPS_MCP_SERVER_NAME;
use mcp_types::ToolInfo;
use plugin_service_api::PluginCapabilitySummary;
use protocol::models::ResponseItem;

pub(crate) fn build_plugin_injections(
    mentioned_plugins: &[PluginCapabilitySummary],
    mcp_tools: &[ToolInfo],
    available_connectors: &[AppInfo],
) -> Vec<ResponseItem> {
    if mentioned_plugins.is_empty() {
        return Vec::new();
    }

    mentioned_plugins
        .iter()
        .filter_map(|plugin| {
            let available_mcp_servers = mcp_tools
                .iter()
                .filter(|tool| {
                    tool.server_name != CODEX_APPS_MCP_SERVER_NAME
                        && tool
                            .plugin_display_names
                            .iter()
                            .any(|plugin_name| plugin_name == &plugin.display_name)
                })
                .map(|tool| tool.server_name.clone())
                .collect::<BTreeSet<String>>();
            let available_apps = available_connectors
                .iter()
                .filter(|connector| {
                    connector.is_enabled
                        && connector
                            .plugin_display_names
                            .iter()
                            .any(|plugin_name| plugin_name == &plugin.display_name)
                })
                .map(connector_display_label)
                .collect::<BTreeSet<String>>();
            render_explicit_plugin_instructions(plugin, available_mcp_servers, available_apps)
                .map(PluginInstructions::new)
                .map(ContextualUserFragment::into)
        })
        .collect()
}

fn render_explicit_plugin_instructions(
    plugin: &PluginCapabilitySummary,
    available_mcp_servers: BTreeSet<String>,
    available_apps: BTreeSet<String>,
) -> Option<String> {
    let mut lines = vec![format!(
        "Capabilities from the `{}` plugin:",
        plugin.display_name
    )];

    if plugin.has_skills {
        lines.push(format!(
            "- Skills from this plugin are prefixed with `{}:`.",
            plugin.display_name
        ));
    }

    if !available_mcp_servers.is_empty() {
        lines.push(format!(
            "- MCP servers from this plugin available in this session: {}.",
            available_mcp_servers
                .into_iter()
                .map(|server| format!("`{server}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    if !available_apps.is_empty() {
        lines.push(format!(
            "- Apps from this plugin available in this session: {}.",
            available_apps
                .into_iter()
                .map(|app| format!("`{app}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    if lines.len() == 1 {
        return None;
    }

    lines.push("Use these plugin-associated capabilities to help solve the task.".to_string());
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_types::McpTool;
    use protocol::models::ContentItem;

    fn plugin(display_name: &str, has_skills: bool) -> PluginCapabilitySummary {
        PluginCapabilitySummary {
            config_name: format!("{display_name}@test"),
            display_name: display_name.to_string(),
            has_skills,
            ..PluginCapabilitySummary::default()
        }
    }

    fn tool(server_name: &str, plugin_display_names: &[&str]) -> ToolInfo {
        ToolInfo {
            server_name: server_name.to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: "tool".to_string(),
            callable_namespace: format!("mcp__{server_name}__"),
            namespace_description: None,
            tool: McpTool::new("tool", "test tool", serde_json::json!({})),
            connector_id: None,
            connector_name: None,
            plugin_display_names: plugin_display_names
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
        }
    }

    fn connector(id: &str, name: &str, is_enabled: bool, plugin_display_names: &[&str]) -> AppInfo {
        AppInfo {
            id: id.to_string(),
            name: name.to_string(),
            description: None,
            logo_url: None,
            logo_url_dark: None,
            distribution_channel: None,
            branding: None,
            app_metadata: None,
            labels: None,
            install_url: None,
            is_accessible: true,
            is_enabled,
            plugin_display_names: plugin_display_names
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
        }
    }

    fn plugin_message(text: &str) -> ResponseItem {
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: text.to_string(),
            }],
            phase: None,
        }
    }

    #[test]
    fn omits_empty_and_capability_free_plugin_injections() {
        assert!(build_plugin_injections(&[], &[], &[]).is_empty());
        assert!(build_plugin_injections(&[plugin("empty", false)], &[], &[]).is_empty());
        assert_eq!(
            build_plugin_injections(&[plugin("skills", true)], &[], &[]),
            vec![plugin_message(
                "Capabilities from the `skills` plugin:\n\
                 - Skills from this plugin are prefixed with `skills:`.\n\
                 Use these plugin-associated capabilities to help solve the task."
            )]
        );
    }

    #[test]
    fn renders_deduped_sorted_domain_labels_in_plugin_order() {
        let mentioned_plugins = vec![
            plugin("alpha-plugin", true),
            plugin("beta-plugin", false),
            plugin("no-capabilities", false),
        ];
        let mcp_tools = vec![
            tool("zeta", &["alpha-plugin"]),
            tool("alpha", &["alpha-plugin"]),
            tool("zeta", &["alpha-plugin"]),
            tool("Shared", &["alpha-plugin"]),
            tool(CODEX_APPS_MCP_SERVER_NAME, &["alpha-plugin"]),
            tool("beta", &["beta-plugin"]),
            tool("unrelated", &["other-plugin"]),
        ];
        let connectors = vec![
            connector("calendar-2", "Calendar", true, &["alpha-plugin"]),
            connector("shared", "Shared", true, &["alpha-plugin"]),
            connector("calendar-1", "Calendar", true, &["alpha-plugin"]),
            connector("disabled", "Disabled", false, &["alpha-plugin"]),
            connector("beta-app", "Beta App", true, &["beta-plugin"]),
            connector("unrelated", "Unrelated", true, &["other-plugin"]),
        ];

        assert_eq!(
            build_plugin_injections(&mentioned_plugins, &mcp_tools, &connectors),
            vec![
                plugin_message(
                    "Capabilities from the `alpha-plugin` plugin:\n\
                     - Skills from this plugin are prefixed with `alpha-plugin:`.\n\
                     - MCP servers from this plugin available in this session: `Shared`, `alpha`, `zeta`.\n\
                     - Apps from this plugin available in this session: `Calendar`, `Shared`.\n\
                     Use these plugin-associated capabilities to help solve the task."
                ),
                plugin_message(
                    "Capabilities from the `beta-plugin` plugin:\n\
                     - MCP servers from this plugin available in this session: `beta`.\n\
                     - Apps from this plugin available in this session: `Beta App`.\n\
                     Use these plugin-associated capabilities to help solve the task."
                ),
            ]
        );
    }
}
