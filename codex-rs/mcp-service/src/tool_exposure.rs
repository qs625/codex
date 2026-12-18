use connectors_api::AppInfo;
use config_service::Config;
use config_types::McpToolExposurePolicy;
use mcp_service_api::McpToolExposure;
use mcp_types::BROWSER_MCP_SERVER_NAME;
use mcp_types::CODEX_APPS_MCP_SERVER_NAME;
use mcp_types::COMPUTER_USE_MCP_SERVER_NAME;
use mcp_types::ToolInfo as McpToolInfo;
use std::ops::Deref;
use tool_config::ToolsConfig;

/// Split every MCP tool into the `direct` and `deferred` buckets using each
/// server's configured [`McpToolExposurePolicy`].
///
/// This replaces the old global `DIRECT_MCP_TOOL_EXPOSURE_THRESHOLD` heuristic
/// and the `ToolSearchAlwaysDeferMcpTools` feature switch: exposure is now a
/// per-server decision that does not depend on how many tools exist globally.
///
/// Buckets:
/// * `direct` — rendered top-level, or inside the `exec` description when code
///   mode is available.
/// * `deferred` — hidden from the model until `tool_search` loads the whole
///   server by name. Only the server catalog (name + MCP instructions) is
///   advertised up front.
///
pub fn build_mcp_tool_exposure(
    all_mcp_tools: &[McpToolInfo],
    _connectors: Option<&[AppInfo]>,
    _explicitly_enabled_connectors: &[AppInfo],
    config: &Config,
    _tools_config: &ToolsConfig,
) -> McpToolExposure {
    let mut direct_tools = Vec::new();
    let mut deferred_tools = Vec::new();
    for tool in all_mcp_tools {
        if is_host_injected_direct_server(tool.server_name.as_str()) {
            direct_tools.push(tool.clone());
            continue;
        }
        // codex_apps is a synthesized server pending removal (see task
        // 62b5e939); keep it out of direct exposure regardless of config.
        if tool.server_name == CODEX_APPS_MCP_SERVER_NAME {
            deferred_tools.push(tool.clone());
            continue;
        }
        let policy = config
            .mcp_servers
            .deref()
            .get(tool.server_name.as_str())
            .map(|server| server.tool_exposure)
            .unwrap_or_default();
        match policy {
            McpToolExposurePolicy::Always => direct_tools.push(tool.clone()),
            McpToolExposurePolicy::Deferred => deferred_tools.push(tool.clone()),
        }
    }

    McpToolExposure {
        direct_tools,
        deferred_tools: (!deferred_tools.is_empty()).then_some(deferred_tools),
    }
}

/// Whether `server_name` is a server injected by the host process (the
/// desktop listener) rather than configured in the user's `config.toml`.
///
/// These servers are never present in `config.mcp_servers`:
/// `effective_mcp_servers_from_configured` removes any stale user entry and
/// re-inserts them from the process environment (`MORPHEUS_BROWSER_MCP_URL` /
/// `MORPHEUS_COMPUTER_USE_HTTP_URL`). Looking them up in `config.mcp_servers`
/// therefore always misses and falls back to the `Deferred` default, which
/// hides their tools from the model until a `tool_search` load that never
/// happens. They must stay direct so their tools reach the model (as nested
/// tool declarations inside `exec` under code mode).
///
/// Disabled servers are already dropped from the effective set before this
/// runs, so no separate enabled/disabled check is needed here.
fn is_host_injected_direct_server(server_name: &str) -> bool {
    matches!(
        server_name,
        COMPUTER_USE_MCP_SERVER_NAME | BROWSER_MCP_SERVER_NAME
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use config_service::ConfigBuilder;
    use config_types::McpServerConfig;
    use config_types::McpServerTransportConfig;
    use features::Features;
    use mcp_types::McpTool;
    use mcp_types::ToolInfo as McpToolInfo;
    use model_service::test_support::construct_model_info_offline_for_tests;
    use pretty_assertions::assert_eq;
    use protocol::config_types::WebSearchMode;
    use protocol::config_types::WindowsSandboxLevel;
    use protocol::models::PermissionProfile;
    use protocol::protocol::SessionSource;
    use std::collections::HashMap;
    use std::collections::HashSet;
    use tempfile::tempdir;
    use tool_config::ToolsConfig;
    use tool_config::ToolsConfigParams;

    #[test]
    fn exposure_public_paths_share_type_identity() {
        fn through_service(exposure: crate::McpToolExposure) -> mcp_service_api::McpToolExposure {
            exposure
        }

        let exposure: crate::McpToolExposure = mcp_service_api::McpToolExposure {
            direct_tools: Vec::new(),
            deferred_tools: Some(Vec::new()),
        };
        let exposure = through_service(exposure);
        assert!(exposure.direct_tools.is_empty());
        assert_eq!(exposure.deferred_tools.map(|tools| tools.len()), Some(0));
    }

    fn make_mcp_tool(
        server_name: &str,
        tool_name: &str,
        callable_namespace: &str,
        callable_name: &str,
    ) -> McpToolInfo {
        McpToolInfo {
            server_name: server_name.to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: callable_name.to_string(),
            callable_namespace: callable_namespace.to_string(),
            namespace_description: None,
            tool: McpTool::new(
                tool_name,
                format!("Test tool: {tool_name}"),
                serde_json::Value::Object(serde_json::Map::new()),
            ),
            connector_id: None,
            connector_name: None,
            plugin_display_names: Vec::new(),
        }
    }

    fn numbered_mcp_tools(server_name: &str, count: usize) -> Vec<McpToolInfo> {
        let namespace = format!("mcp__{server_name}__");
        (0..count)
            .map(|index| {
                let tool_name = format!("tool_{index}");
                make_mcp_tool(server_name, &tool_name, &namespace, &tool_name)
            })
            .collect()
    }

    fn tool_names(tools: &[McpToolInfo]) -> HashSet<String> {
        tools
            .iter()
            .map(|tool| tool.canonical_tool_name().to_flat_name().into_owned())
            .collect()
    }

    fn server_config(policy: McpToolExposurePolicy) -> McpServerConfig {
        McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                command: "test".to_string(),
                args: Vec::new(),
                env: None,
                env_vars: Vec::new(),
                cwd: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: policy,
            disabled_reason: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        }
    }

    async fn test_config_with_servers(servers: Vec<(&str, McpToolExposurePolicy)>) -> Config {
        let codex_home = tempdir().expect("temp dir");
        let mcp_servers = servers
            .into_iter()
            .map(|(name, policy)| (name.to_string(), server_config(policy)))
            .collect::<HashMap<_, _>>();
        let mut config = ConfigBuilder::default()
            .codex_home(codex_home.path().to_path_buf())
            .build()
            .await
            .expect("load default test config");
        config
            .mcp_servers
            .set(mcp_servers)
            .expect("set mcp_servers for test");
        config
    }

    async fn tools_config() -> ToolsConfig {
        let config = test_config_with_servers(Vec::new()).await;
        let model_info =
            construct_model_info_offline_for_tests("gpt-5.4", &config.to_models_manager_config());
        let features = Features::with_defaults();
        let available_models = Vec::new();
        ToolsConfig::new(&ToolsConfigParams {
            model_info: &model_info,
            available_models: &available_models,
            features: &features,
            provider_capabilities: model_service_api::ProviderCapabilities::default(),
            image_generation_available: false,
            web_search_mode: Some(WebSearchMode::Cached),
            web_search_mode_explicitly_configured: false,
            session_source: SessionSource::Cli,
            permission_profile: &PermissionProfile::Disabled,
            windows_sandbox_level: WindowsSandboxLevel::Disabled,
        })
    }

    #[tokio::test]
    async fn deferred_is_the_default_policy() {
        // Server present in config without explicit policy defaults to deferred.
        let config = test_config_with_servers(vec![("rmcp", McpToolExposurePolicy::Deferred)]).await;
        let tools_config = tools_config().await;
        let mcp_tools = numbered_mcp_tools("rmcp", 5);

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        assert!(exposure.direct_tools.is_empty());
        assert_eq!(
            tool_names(exposure.deferred_tools.as_ref().unwrap()),
            tool_names(&mcp_tools)
        );
    }

    #[tokio::test]
    async fn unknown_server_defaults_to_deferred() {
        // A tool whose server is absent from config still defaults to deferred.
        let config = test_config_with_servers(Vec::new()).await;
        let tools_config = tools_config().await;
        let mcp_tools = numbered_mcp_tools("unconfigured", 3);

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        assert!(exposure.direct_tools.is_empty());
        assert_eq!(
            tool_names(exposure.deferred_tools.as_ref().unwrap()),
            tool_names(&mcp_tools)
        );
    }

    #[tokio::test]
    async fn always_server_exposes_every_tool_directly() {
        let config = test_config_with_servers(vec![("rmcp", McpToolExposurePolicy::Always)]).await;
        let tools_config = tools_config().await;
        let mcp_tools = numbered_mcp_tools("rmcp", 250);

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        // Always is zero-regression: every tool is direct regardless of count,
        // and nothing is deferred.
        assert_eq!(tool_names(&exposure.direct_tools), tool_names(&mcp_tools));
        assert!(exposure.deferred_tools.is_none());
    }

    #[tokio::test]
    async fn host_injected_servers_are_direct_without_config_entries() {
        // computer_use / morpheus_browser are injected from the process
        // environment, so they never appear in `config.mcp_servers`. They must
        // still be direct, otherwise they silently fall back to the Deferred
        // default and never reach the model's tool table.
        let config = test_config_with_servers(Vec::new()).await;
        let tools_config = tools_config().await;
        let mut mcp_tools = numbered_mcp_tools("rmcp", 4);
        let computer_use = make_mcp_tool(
            mcp_types::COMPUTER_USE_MCP_SERVER_NAME,
            "computer.observe",
            "mcp__computer_use__",
            "computer_observe",
        );
        let browser = make_mcp_tool(
            mcp_types::BROWSER_MCP_SERVER_NAME,
            "navigate",
            "mcp__morpheus_browser__",
            "navigate",
        );
        mcp_tools.push(computer_use.clone());
        mcp_tools.push(browser.clone());

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        let direct = tool_names(&exposure.direct_tools);
        assert!(
            direct.contains(&computer_use.canonical_tool_name().to_flat_name().into_owned()),
            "host-injected computer_use must be direct"
        );
        assert!(
            direct.contains(&browser.canonical_tool_name().to_flat_name().into_owned()),
            "host-injected morpheus_browser must be direct"
        );
        // The ordinary unconfigured server still defaults to deferred.
        assert_eq!(
            tool_names(exposure.deferred_tools.as_ref().unwrap()),
            tool_names(&numbered_mcp_tools("rmcp", 4))
        );
    }

    #[tokio::test]
    async fn explicit_deferred_config_still_applies_to_normal_servers() {
        // The host-injected override must not leak into ordinary servers: an
        // explicit Deferred policy is still honored.
        let config =
            test_config_with_servers(vec![("rmcp", McpToolExposurePolicy::Deferred)]).await;
        let tools_config = tools_config().await;
        let mcp_tools = numbered_mcp_tools("rmcp", 5);

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        assert!(exposure.direct_tools.is_empty());
        assert_eq!(
            tool_names(exposure.deferred_tools.as_ref().unwrap()),
            tool_names(&mcp_tools)
        );
    }

    #[tokio::test]
    async fn codex_apps_stays_deferred_regardless_of_config() {
        let config =
            test_config_with_servers(vec![(CODEX_APPS_MCP_SERVER_NAME, McpToolExposurePolicy::Always)])
                .await;
        let tools_config = tools_config().await;
        let apps_tool = make_mcp_tool(
            CODEX_APPS_MCP_SERVER_NAME,
            "calendar_create_event",
            "mcp__codex_apps__calendar",
            "_create_event",
        );
        let mcp_tools = vec![apps_tool];

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        assert!(
            exposure.direct_tools.is_empty(),
            "codex_apps is synthesized pending removal and must stay out of direct exposure"
        );
        assert_eq!(
            tool_names(exposure.deferred_tools.as_ref().unwrap()),
            tool_names(&mcp_tools)
        );
    }

    #[tokio::test]
    async fn mixed_policies_split_tools_per_server() {
        let config = test_config_with_servers(vec![
            ("alpha", McpToolExposurePolicy::Always),
            ("beta", McpToolExposurePolicy::Deferred),
        ])
        .await;
        let tools_config = tools_config().await;
        let mut mcp_tools = numbered_mcp_tools("alpha", 3);
        mcp_tools.extend(numbered_mcp_tools("beta", 4));

        let exposure =
            build_mcp_tool_exposure(&mcp_tools, None, &[], &config, &tools_config);

        let direct = tool_names(&exposure.direct_tools);
        let deferred = tool_names(exposure.deferred_tools.as_ref().unwrap());
        assert_eq!(direct.len(), 3);
        assert_eq!(deferred.len(), 4);
        assert!(direct.is_disjoint(&deferred));
    }

    #[tokio::test]
    async fn exposure_preserves_order_and_payloads() {
        let config = test_config_with_servers(vec![("rmcp", McpToolExposurePolicy::Deferred)]).await;
        let tools_config = tools_config().await;
        let mut tools = numbered_mcp_tools("rmcp", 2);
        tools[0].tool.input_schema = serde_json::json!({
            "type": "object",
            "properties": {"options": {"type": "object"}}
        });
        tools[1].tool.output_schema = Some(serde_json::json!({"type": "object"}));
        let original = serde_json::to_value(&tools).unwrap();

        let exposure =
            build_mcp_tool_exposure(&tools, None, &[], &config, &tools_config);

        assert_eq!(
            serde_json::to_value(exposure.deferred_tools.as_ref().unwrap()).unwrap(),
            serde_json::to_value(&tools).unwrap(),
        );
        assert_eq!(serde_json::to_value(&tools).unwrap(), original);
    }
}
