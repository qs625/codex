use codex_config_types::McpServerConfig;

use crate::ObservedComputerUseCapsuleEntry;

/// The launch strategy for an MCP server after runtime additions have been applied.
#[derive(Debug, Clone)]
enum McpServerLaunch {
    Configured(Box<McpServerConfig>),
    PackagedComputerUse(ObservedComputerUseCapsuleEntry),
}

/// MCP server after runtime additions have been applied.
#[derive(Debug, Clone)]
pub struct EffectiveMcpServer {
    launch: McpServerLaunch,
}

impl EffectiveMcpServer {
    pub fn configured(config: McpServerConfig) -> Self {
        Self {
            launch: McpServerLaunch::Configured(Box::new(config)),
        }
    }

    pub fn configured_config(&self) -> Option<&McpServerConfig> {
        match &self.launch {
            McpServerLaunch::Configured(config) => Some(config.as_ref()),
            McpServerLaunch::PackagedComputerUse(_) => None,
        }
    }

    pub fn packaged_computer_use(observation: ObservedComputerUseCapsuleEntry) -> Self {
        Self {
            launch: McpServerLaunch::PackagedComputerUse(observation),
        }
    }

    pub fn packaged_computer_use_observation(&self) -> Option<&ObservedComputerUseCapsuleEntry> {
        match &self.launch {
            McpServerLaunch::Configured(_) => None,
            McpServerLaunch::PackagedComputerUse(observation) => Some(observation),
        }
    }

    pub fn enabled(&self) -> bool {
        match &self.launch {
            McpServerLaunch::Configured(config) => config.enabled,
            McpServerLaunch::PackagedComputerUse(_) => true,
        }
    }

    pub fn required(&self) -> bool {
        match &self.launch {
            McpServerLaunch::Configured(config) => config.required,
            McpServerLaunch::PackagedComputerUse(_) => false,
        }
    }
}
