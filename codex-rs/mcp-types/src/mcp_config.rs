use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::time::Duration;

use config_types::Constrained;
use config_types::McpServerConfig;
use config_types::McpServerTransportConfig;
use config_types::OAuthCredentialsStoreMode;
use plugin_service_api::PluginCapabilitySummary;
use protocol::protocol::AskForApproval;
use url::Url;

use crate::AppsAuthContext;
use crate::EffectiveMcpServer;
use crate::McpClientElicitationSupport;
use crate::ToolPluginProvenance;

pub const COMPUTER_USE_MCP_SERVER_NAME: &str = "computer_use";
pub const BROWSER_MCP_SERVER_NAME: &str = "morpheus_browser";
const COMPUTER_USE_HTTP_URL_ENV_VAR: &str = "MORPHEUS_COMPUTER_USE_HTTP_URL";
const COMPUTER_USE_HTTP_TOKEN_ENV_VAR: &str = "MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN";
const COMPUTER_USE_DISABLED_ENV_VAR: &str = "MORPHEUS_COMPUTER_USE_DISABLED";
const BROWSER_MCP_URL_ENV_VAR: &str = "MORPHEUS_BROWSER_MCP_URL";

/// MCP runtime settings derived from `codex_core::config::Config`.
///
/// This struct contains long-lived configuration values needed to compute the
/// effective MCP server view and to initialize the MCP runtime. Request-scoped
/// or auth-scoped state should be passed explicitly to helper functions.
#[derive(Debug, Clone)]
pub struct McpConfig {
    /// Base URL for ChatGPT-hosted app MCP servers, copied from the root config.
    ///
    /// No longer read by the MCP runtime after codex_apps removal (62b5e939);
    /// retained for the remaining apps/connectors surfaces removed in stage 2.
    pub chatgpt_base_url: String,
    /// Optional path override for the host-owned apps MCP server.
    ///
    /// No longer read by the MCP runtime (62b5e939); retained for stage 2.
    pub apps_mcp_path_override: Option<String>,
    /// Codex home directory used for MCP OAuth state and app-tool cache files.
    pub codex_home: PathBuf,
    /// Preferred credential store for MCP OAuth tokens.
    pub mcp_oauth_credentials_store_mode: OAuthCredentialsStoreMode,
    /// Optional fixed localhost callback port for MCP OAuth login.
    pub mcp_oauth_callback_port: Option<u16>,
    /// Optional OAuth redirect URI override for MCP login.
    pub mcp_oauth_callback_url: Option<String>,
    /// Whether skill MCP dependency installation prompts are enabled.
    pub skill_mcp_dependency_install_enabled: bool,
    /// Approval policy used for MCP tool calls and MCP elicitation requests.
    pub approval_policy: Constrained<AskForApproval>,
    /// Optional path to `codex-linux-sandbox` for sandboxed MCP tool execution.
    pub codex_linux_sandbox_exe: Option<PathBuf>,
    /// Whether to use legacy Landlock behavior in the MCP sandbox state.
    pub use_legacy_landlock: bool,
    /// Whether the app MCP integration is enabled by config.
    ///
    /// No longer gates a host-owned codex_apps MCP server (removed in
    /// 62b5e939); retained for the remaining apps/connectors surfaces that
    /// stage 2 removes.
    pub apps_enabled: bool,
    /// Client-side elicitation support advertised during MCP initialization.
    pub client_elicitation_support: McpClientElicitationSupport,
    /// Config-backed MCP servers keyed by server name.
    ///
    /// Runtime-only additions (computer_use / browser) are merged later by
    /// [`effective_mcp_servers`]. `codex_apps` is no longer one of them.
    pub configured_mcp_servers: HashMap<String, McpServerConfig>,
    /// Non-authorizing, point-in-time Runtime Capsule observations. These are
    /// intentionally inert and never merged into configured/effective servers.
    /// Plugin metadata used to attribute MCP tools/connectors to plugin display names.
    pub plugin_capability_summaries: Vec<PluginCapabilitySummary>,
}

pub fn configured_mcp_servers(config: &McpConfig) -> HashMap<String, McpServerConfig> {
    config.configured_mcp_servers.clone()
}

// TODO(62b5e939 stage 2 / B4): remove with the connectors probe.
/// Deprecated no-op retained for the connector probe (stage-2 removal target).
///
/// `codex_apps` is no longer a host-owned MCP server, so this never inserts or
/// removes anything; it returns the input map unchanged.
pub fn with_codex_apps_mcp(
    servers: HashMap<String, EffectiveMcpServer>,
    _auth_context: Option<&AppsAuthContext>,
    _config: &McpConfig,
) -> HashMap<String, EffectiveMcpServer> {
    servers
}

// TODO(62b5e939 stage 2 / B4): remove with the connectors probe. Note: the
// thread path still derives a `host_owned_codex_apps_enabled` value from
// `features.apps_enabled_for_auth` and passes it into the connection runtime;
// B4 must delete that source too or a user-configured `[mcp_servers.codex_apps]`
// would still be treated as host-owned there.
/// Deprecated: `codex_apps` is never host-owned anymore, so this is always
/// `false`. Retained for the connector probe (stage-2 removal target).
pub fn host_owned_codex_apps_enabled(
    _config: &McpConfig,
    _auth_context: Option<&AppsAuthContext>,
) -> bool {
    false
}

pub fn effective_mcp_servers(
    config: &McpConfig,
    _auth_context: Option<&AppsAuthContext>,
) -> HashMap<String, EffectiveMcpServer> {
    effective_mcp_servers_from_configured(configured_mcp_servers(config), config, _auth_context)
}

pub fn effective_mcp_servers_from_configured(
    configured_servers: HashMap<String, McpServerConfig>,
    _config: &McpConfig,
    _auth_context: Option<&AppsAuthContext>,
) -> HashMap<String, EffectiveMcpServer> {
    let host_computer_use = host_computer_use_http_server();
    let mut servers = configured_servers
        .into_iter()
        .map(|(name, server)| {
            let server = augment_configured_mcp_server(&name, server);
            (name, EffectiveMcpServer::configured(server))
        })
        .collect::<HashMap<_, _>>();
    if computer_use_disabled() {
        servers.remove(COMPUTER_USE_MCP_SERVER_NAME);
    } else if let Some(server) = host_computer_use {
        servers.insert(
            COMPUTER_USE_MCP_SERVER_NAME.to_string(),
            EffectiveMcpServer::configured(server),
        );
    }
    // The desktop listener is process-owned and never persisted to user config.
    // Reserve this name so an inherited stale config cannot impersonate it.
    servers.remove(BROWSER_MCP_SERVER_NAME);
    if let Some(server) = host_browser_http_server(env::var(BROWSER_MCP_URL_ENV_VAR).ok()) {
        servers.insert(
            BROWSER_MCP_SERVER_NAME.to_string(),
            EffectiveMcpServer::configured(server),
        );
    }
    servers
}

fn host_browser_http_server(endpoint: Option<String>) -> Option<McpServerConfig> {
    let url = endpoint?;
    let parsed = Url::parse(&url).ok()?;
    if parsed.scheme() != "http"
        || parsed.host_str() != Some("127.0.0.1")
        || parsed.port().is_none_or(|port| port == 0)
        || parsed.path() != "/mcp"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    Some(McpServerConfig {
        transport: McpServerTransportConfig::StreamableHttp {
            url,
            bearer_token_env_var: None,
            http_headers: None,
            env_http_headers: None,
        },
        experimental_environment: None,
        enabled: true,
        required: false,
        supports_parallel_tool_calls: false,
        tool_exposure: Default::default(),
        disabled_reason: None,
        startup_timeout_sec: Some(Duration::from_secs(5)),
        tool_timeout_sec: Some(Duration::from_secs(25)),
        default_tools_approval_mode: None,
        enabled_tools: None,
        disabled_tools: None,
        scopes: None,
        oauth: None,
        oauth_resource: None,
        tools: HashMap::new(),
    })
}

fn computer_use_disabled() -> bool {
    env::var(COMPUTER_USE_DISABLED_ENV_VAR).as_deref() == Ok("1")
}

fn augment_configured_mcp_server(name: &str, server: McpServerConfig) -> McpServerConfig {
    let _ = name;
    server
}

fn host_computer_use_http_server() -> Option<McpServerConfig> {
    host_computer_use_http_server_from_values(
        env::var(COMPUTER_USE_HTTP_URL_ENV_VAR).ok(),
        env::var(COMPUTER_USE_HTTP_TOKEN_ENV_VAR).ok(),
    )
}

fn host_computer_use_http_server_from_values(
    url: Option<String>,
    token: Option<String>,
) -> Option<McpServerConfig> {
    let url = url?;
    let parsed = Url::parse(&url).ok()?;
    if parsed.scheme() != "http"
        || parsed.host_str() != Some("127.0.0.1")
        || parsed.port().is_none()
        || parsed.path() != "/mcp"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    if token.is_none_or(|token| token.len() < 32) {
        return None;
    }
    Some(McpServerConfig {
        transport: McpServerTransportConfig::StreamableHttp {
            url,
            bearer_token_env_var: Some(COMPUTER_USE_HTTP_TOKEN_ENV_VAR.to_string()),
            http_headers: None,
            env_http_headers: None,
        },
        experimental_environment: None,
        enabled: true,
        required: false,
        supports_parallel_tool_calls: false,
        tool_exposure: Default::default(),
        disabled_reason: None,
        startup_timeout_sec: Some(Duration::from_secs(5)),
        tool_timeout_sec: Some(Duration::from_secs(30)),
        default_tools_approval_mode: None,
        enabled_tools: None,
        disabled_tools: None,
        scopes: None,
        oauth: None,
        oauth_resource: None,
        tools: HashMap::new(),
    })
}

pub fn tool_plugin_provenance(config: &McpConfig) -> ToolPluginProvenance {
    tool_plugin_provenance_from_capability_summaries(&config.plugin_capability_summaries)
}

fn tool_plugin_provenance_from_capability_summaries(
    capability_summaries: &[PluginCapabilitySummary],
) -> ToolPluginProvenance {
    let connector_sources = capability_summaries.iter().flat_map(|plugin| {
        plugin
            .app_connector_ids
            .iter()
            .map(|connector_id| (connector_id.0.clone(), plugin.display_name.clone()))
    });
    let mcp_server_sources = capability_summaries.iter().flat_map(|plugin| {
        plugin
            .mcp_server_names
            .iter()
            .map(|server_name| (server_name.clone(), plugin.display_name.clone()))
    });
    ToolPluginProvenance::from_plugin_sources(connector_sources, mcp_server_sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config_types::Constrained;
    use plugin_service_api::AppConnectorId;

    #[test]
    fn desktop_browser_endpoint_is_runtime_only_loopback_http() {
        for endpoint in [
            "https://127.0.0.1:123/mcp", "http://localhost:123/mcp",
            "http://127.0.0.1/mcp", "http://127.0.0.1:0/mcp",
            "http://127.0.0.1:123/other", "http://127.0.0.1:123/mcp?x=1",
            "http://user@127.0.0.1:123/mcp",
        ] {
            assert!(host_browser_http_server(Some(endpoint.to_string())).is_none(), "{endpoint}");
        }
        assert!(host_browser_http_server(None).is_none());
        let config = host_browser_http_server(Some("http://127.0.0.1:12345/mcp".into())).unwrap();
        assert!(config.enabled);
        assert!(!config.supports_parallel_tool_calls);
        assert!(matches!(config.transport,
            McpServerTransportConfig::StreamableHttp { bearer_token_env_var: None, .. }));
    }

    fn test_mcp_config(codex_home: PathBuf) -> McpConfig {
        McpConfig {
            chatgpt_base_url: "https://chatgpt.com".to_string(),
            apps_mcp_path_override: None,
            codex_home,
            mcp_oauth_credentials_store_mode: OAuthCredentialsStoreMode::default(),
            mcp_oauth_callback_port: None,
            mcp_oauth_callback_url: None,
            skill_mcp_dependency_install_enabled: true,
            approval_policy: Constrained::allow_any(AskForApproval::OnFailure),
            codex_linux_sandbox_exe: None,
            use_legacy_landlock: false,
            apps_enabled: false,
            client_elicitation_support: McpClientElicitationSupport::Disabled,
            configured_mcp_servers: HashMap::new(),
            plugin_capability_summaries: Vec::new(),
        }
    }

    fn stdio_mcp_server(command: &str, args: Vec<&str>, env_vars: Vec<&str>) -> McpServerConfig {
        McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                command: command.to_string(),
                args: args.into_iter().map(str::to_string).collect(),
                env: None,
                env_vars: env_vars.into_iter().map(Into::into).collect(),
                cwd: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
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

    #[test]
    fn tool_plugin_provenance_collects_app_and_mcp_sources() {
        let provenance = tool_plugin_provenance_from_capability_summaries(&[
            PluginCapabilitySummary {
                display_name: "alpha-plugin".to_string(),
                app_connector_ids: vec![AppConnectorId("connector_example".to_string())],
                mcp_server_names: vec!["alpha".to_string()],
                ..PluginCapabilitySummary::default()
            },
            PluginCapabilitySummary {
                display_name: "beta-plugin".to_string(),
                app_connector_ids: vec![
                    AppConnectorId("connector_example".to_string()),
                    AppConnectorId("connector_gmail".to_string()),
                ],
                mcp_server_names: vec!["beta".to_string()],
                ..PluginCapabilitySummary::default()
            },
        ]);

        assert_eq!(
            provenance.plugin_display_names_for_connector_id("connector_example"),
            &["alpha-plugin".to_string(), "beta-plugin".to_string()]
        );
        assert_eq!(
            provenance.plugin_display_names_for_connector_id("connector_gmail"),
            &["beta-plugin".to_string()]
        );
        assert_eq!(
            provenance.plugin_display_names_for_mcp_server_name("alpha"),
            &["alpha-plugin".to_string()]
        );
        assert_eq!(
            provenance.plugin_display_names_for_mcp_server_name("beta"),
            &["beta-plugin".to_string()]
        );
    }

    #[test]
    fn effective_mcp_servers_preserve_user_servers_without_codex_apps() {
        let mut config = test_mcp_config(PathBuf::from("/tmp"));
        config.apps_enabled = true;

        config.configured_mcp_servers.insert(
            "sample".to_string(),
            McpServerConfig {
                transport: McpServerTransportConfig::StreamableHttp {
                    url: "https://user.example/mcp".to_string(),
                    bearer_token_env_var: None,
                    http_headers: None,
                    env_http_headers: None,
                },
                experimental_environment: None,
                enabled: true,
                required: false,
                supports_parallel_tool_calls: false,
                tool_exposure: Default::default(),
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
            },
        );
        config.configured_mcp_servers.insert(
            "docs".to_string(),
            McpServerConfig {
                transport: McpServerTransportConfig::StreamableHttp {
                    url: "https://docs.example/mcp".to_string(),
                    bearer_token_env_var: None,
                    http_headers: None,
                    env_http_headers: None,
                },
                experimental_environment: None,
                enabled: true,
                required: false,
                supports_parallel_tool_calls: false,
                tool_exposure: Default::default(),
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
            },
        );

        let effective = effective_mcp_servers(&config, /*auth_context*/ None);

        let sample = effective.get("sample").expect("user server should exist");
        let docs = effective
            .get("docs")
            .expect("configured server should exist");
        assert!(
            !effective.contains_key(crate::CODEX_APPS_MCP_SERVER_NAME),
            "codex_apps is no longer injected as a host-owned MCP server"
        );

        let sample = sample
            .configured_config()
            .expect("configured server should retain transport");
        let docs = docs
            .configured_config()
            .expect("configured server should retain transport");

        match &sample.transport {
            McpServerTransportConfig::StreamableHttp { url, .. } => {
                assert_eq!(url, "https://user.example/mcp");
            }
            other => panic!("expected streamable http transport, got {other:?}"),
        }
        match &docs.transport {
            McpServerTransportConfig::StreamableHttp { url, .. } => {
                assert_eq!(url, "https://docs.example/mcp");
            }
            other => panic!("expected streamable http transport, got {other:?}"),
        }
    }

    #[test]
    fn host_computer_use_http_server_uses_direct_loopback_bearer_transport() {
        let server = host_computer_use_http_server_from_values(
            Some("http://127.0.0.1:43123/mcp".to_string()),
            Some("a".repeat(32)),
        )
        .expect("valid host endpoint");

        match server.transport {
            McpServerTransportConfig::StreamableHttp {
                url,
                bearer_token_env_var,
                http_headers,
                env_http_headers,
            } => {
                assert_eq!(url, "http://127.0.0.1:43123/mcp");
                assert_eq!(
                    bearer_token_env_var.as_deref(),
                    Some(COMPUTER_USE_HTTP_TOKEN_ENV_VAR)
                );
                assert!(http_headers.is_none());
                assert!(env_http_headers.is_none());
            }
            other => panic!("expected streamable HTTP transport, got {other:?}"),
        }
    }

    #[test]
    fn host_computer_use_http_server_rejects_non_loopback_or_missing_secret() {
        assert!(
            host_computer_use_http_server_from_values(
                Some("https://example.com/mcp".to_string()),
                Some("a".repeat(32)),
            )
            .is_none()
        );
        assert!(
            host_computer_use_http_server_from_values(
                Some("http://127.0.0.1:43123/mcp".to_string()),
                None,
            )
            .is_none()
        );
        for spoofed in [
            "http://127.0.0.1:43123@example.com/mcp",
            "http://user@127.0.0.1:43123/mcp",
            "http://127.0.0.1:43123/mcp?redirect=example.com",
            "http://127.0.0.1:43123/mcp#fragment",
            "http://127.0.0.1/mcp",
            "http://[::1]:43123/mcp",
        ] {
            assert!(
                host_computer_use_http_server_from_values(
                    Some(spoofed.to_string()),
                    Some("a".repeat(32)),
                )
                .is_none(),
                "accepted spoofed URL {spoofed}"
            );
        }
    }
}
