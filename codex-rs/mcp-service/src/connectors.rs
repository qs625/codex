//! Connector discovery surface.
//!
//! Connectors (ChatGPT app MCP tools) were only ever produced by the
//! host-owned `codex_apps` MCP server, which was removed in 62b5e939. With that
//! server gone, no `ToolInfo` carries connector metadata, so every
//! connector-derived result here is empty. The functions are kept as thin
//! empty stubs so the session/app-server/TUI connector plumbing keeps
//! compiling without reintroducing the removed server.

use std::collections::HashSet;

use auth_types::RequestAuthSnapshot;
use config_service::Config;
use config_types::ToolSuggestDiscoverableType;
use connectors_api::AppInfo;
use exec_server_api::ExecEnvironmentProvider;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_types::AppsAuthContext;
use mcp_types::ToolInfo;
use mcp_types::ToolPluginProvenance;
use plugin_service_api::PluginRuntime;
use tool_service_api::DiscoverableTool;
use transport_client_identity::originator;

#[derive(Debug, Clone)]
pub struct AccessibleConnectorsStatus {
    pub connectors: Vec<AppInfo>,
    pub codex_apps_ready: bool,
}

pub async fn list_accessible_connectors_from_mcp_tools(
    _config: &Config,
    _auth_snapshot: Option<&RequestAuthSnapshot>,
    _plugin_runtime: &dyn plugin_service_api::PluginRuntime,
    _environment_provider: &dyn ExecEnvironmentProvider,
    _mcp_auth_runtime: &dyn McpAuthRuntime,
    _mcp_connection_runtime_factory: &dyn McpConnectionRuntimeFactory,
) -> anyhow::Result<Vec<AppInfo>> {
    Ok(Vec::new())
}

pub async fn list_tool_suggest_discoverable_tools_with_auth(
    config: &Config,
    plugin_runtime: &dyn PluginRuntime,
    _auth_context: Option<&AppsAuthContext>,
    accessible_connectors: &[AppInfo],
) -> anyhow::Result<Vec<DiscoverableTool>> {
    let connector_ids = tool_suggest_connector_ids(config, plugin_runtime).await;
    // No directory connectors exist without codex_apps, so the discoverable
    // connector set is just the configured/plugin-declared ids.
    let directory_connectors =
        connectors_api::merge::merge_plugin_connectors(Vec::new(), connector_ids.iter().cloned());
    let discoverable_connectors =
        connectors_api::filter::filter_tool_suggest_discoverable_connectors(
            directory_connectors,
            accessible_connectors,
            &connector_ids,
            originator().value.as_str(),
        )
        .into_iter()
        .map(DiscoverableTool::from);
    let configured_plugin_ids = config
        .tool_suggest
        .discoverables
        .iter()
        .filter(|discoverable| discoverable.kind == ToolSuggestDiscoverableType::Plugin)
        .map(|discoverable| discoverable.id.clone())
        .collect::<HashSet<_>>();
    let disabled_plugin_ids = config
        .tool_suggest
        .disabled_tools
        .iter()
        .filter(|disabled_tool| disabled_tool.kind == ToolSuggestDiscoverableType::Plugin)
        .map(|disabled_tool| disabled_tool.id.clone())
        .collect::<HashSet<_>>();
    let discoverable_plugins = plugin_runtime
        .list_tool_suggest_discoverable_plugins(
            &config.plugins_config_input(),
            &configured_plugin_ids,
            &disabled_plugin_ids,
        )
        .await
        .map_err(anyhow::Error::msg)?
        .into_iter()
        .map(DiscoverableTool::from);
    Ok(discoverable_connectors
        .chain(discoverable_plugins)
        .collect())
}

pub async fn list_accessible_and_enabled_connectors_from_manager(
    _mcp_connection_manager: &dyn McpConnectionRuntime,
    _config: &Config,
) -> Vec<AppInfo> {
    Vec::new()
}

pub async fn list_cached_accessible_connectors_from_mcp_tools(
    _config: &Config,
    _auth_snapshot: Option<&RequestAuthSnapshot>,
) -> Option<Vec<AppInfo>> {
    Some(Vec::new())
}

pub fn refresh_accessible_connectors_cache_from_mcp_tools(
    _config: &Config,
    _auth_context: Option<&AppsAuthContext>,
    _mcp_tools: &[ToolInfo],
) {
}

pub async fn list_accessible_connectors_from_mcp_tools_with_environment_provider(
    _config: &Config,
    _auth_snapshot: Option<&RequestAuthSnapshot>,
    _force_refetch: bool,
    _plugin_runtime: &dyn plugin_service_api::PluginRuntime,
    _environment_provider: &dyn ExecEnvironmentProvider,
    _mcp_auth_runtime: &dyn McpAuthRuntime,
    _mcp_connection_runtime_factory: &dyn McpConnectionRuntimeFactory,
) -> anyhow::Result<AccessibleConnectorsStatus> {
    Ok(AccessibleConnectorsStatus {
        connectors: Vec::new(),
        codex_apps_ready: true,
    })
}

pub fn accessible_connectors_from_mcp_tools(_mcp_tools: &[ToolInfo]) -> Vec<AppInfo> {
    Vec::new()
}

pub fn with_app_plugin_sources(
    mut connectors: Vec<AppInfo>,
    tool_plugin_provenance: &ToolPluginProvenance,
) -> Vec<AppInfo> {
    for connector in &mut connectors {
        connector.plugin_display_names = tool_plugin_provenance
            .plugin_display_names_for_connector_id(connector.id.as_str())
            .to_vec();
    }
    connectors
}

async fn tool_suggest_connector_ids(
    config: &Config,
    plugin_runtime: &dyn PluginRuntime,
) -> HashSet<String> {
    let plugins_input = config.plugins_config_input();
    let mut connector_ids = plugin_runtime
        .connector_ids_for_config(&plugins_input)
        .await;
    connector_ids.extend(
        config
            .tool_suggest
            .discoverables
            .iter()
            .filter(|discoverable| discoverable.kind == ToolSuggestDiscoverableType::Connector)
            .map(|discoverable| discoverable.id.clone()),
    );
    let disabled_connector_ids = config
        .tool_suggest
        .disabled_tools
        .iter()
        .filter(|disabled_tool| disabled_tool.kind == ToolSuggestDiscoverableType::Connector)
        .map(|disabled_tool| disabled_tool.id.as_str())
        .collect::<HashSet<_>>();
    connector_ids.retain(|connector_id| !disabled_connector_ids.contains(connector_id.as_str()));
    connector_ids
}
