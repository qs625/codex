//! Connector discovery surface.
//!
//! Connectors (ChatGPT app MCP tools) were only ever produced by the
//! host-owned `codex_apps` MCP server, which was removed in 62b5e939. With that
//! server gone, no `ToolInfo` carries connector metadata, so every
//! connector-derived result here is empty. The functions are kept as thin
//! empty stubs so the session/app-server/TUI connector plumbing keeps
//! compiling without reintroducing the removed server.

use auth_types::RequestAuthSnapshot;
use config_service::Config;
use connectors_api::AppInfo;
use exec_server_api::ExecEnvironmentProvider;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpConnectionRuntimeFactory;
use mcp_types::AppsAuthContext;
use mcp_types::ToolInfo;

#[derive(Debug, Clone)]
pub struct AccessibleConnectorsStatus {
    pub connectors: Vec<AppInfo>,
    pub codex_apps_ready: bool,
}

pub async fn list_accessible_connectors_from_mcp_tools(
    _config: &Config,
    _auth_snapshot: Option<&RequestAuthSnapshot>,
    _environment_provider: &dyn ExecEnvironmentProvider,
    _mcp_auth_runtime: &dyn McpAuthRuntime,
    _mcp_connection_runtime_factory: &dyn McpConnectionRuntimeFactory,
) -> anyhow::Result<Vec<AppInfo>> {
    Ok(Vec::new())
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
