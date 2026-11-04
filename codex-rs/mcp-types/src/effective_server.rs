use codex_config_types::McpServerConfig;

/// MCP server after runtime additions have been applied.
#[derive(Debug, Clone)]
pub struct EffectiveMcpServer {
    config: Box<McpServerConfig>,
}

impl EffectiveMcpServer {
    pub fn configured(config: McpServerConfig) -> Self {
        Self { config: Box::new(config) }
    }

    pub fn configured_config(&self) -> Option<&McpServerConfig> {
        Some(self.config.as_ref())
    }

    pub fn enabled(&self) -> bool {
        self.config.enabled
    }

    pub fn required(&self) -> bool {
        self.config.required
    }
}
