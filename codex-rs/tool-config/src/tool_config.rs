use features::Feature;
use features::Features;
use utils_absolute_path::AbsolutePathBuf;
use model_service_api::HostedWebSearchCapability;
use model_service_api::ProviderCapabilities;
use protocol::config_types::WebSearchConfig;
use protocol::config_types::WebSearchMode;
use protocol::openai_models::ConfigShellToolType;
use protocol::openai_models::InputModality;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::WebSearchToolType;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ShellCommandBackendConfig {
    Classic,
    ZshFork,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ToolUserShellType {
    Zsh,
    Bash,
    PowerShell,
    Sh,
    Cmd,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum UnifiedExecShellMode {
    Direct,
    ZshFork(ZshForkConfig),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ZshForkConfig {
    pub shell_zsh_path: AbsolutePathBuf,
    pub main_execve_wrapper_exe: AbsolutePathBuf,
}

impl UnifiedExecShellMode {
    fn for_session(
        shell_command_backend: ShellCommandBackendConfig,
        user_shell_type: ToolUserShellType,
        shell_zsh_path: Option<&PathBuf>,
        main_execve_wrapper_exe: Option<&PathBuf>,
    ) -> Self {
        if cfg!(unix)
            && shell_command_backend == ShellCommandBackendConfig::ZshFork
            && matches!(user_shell_type, ToolUserShellType::Zsh)
            && let (Some(shell_zsh_path), Some(main_execve_wrapper_exe)) =
                (shell_zsh_path, main_execve_wrapper_exe)
            && let (Ok(shell_zsh_path), Ok(main_execve_wrapper_exe)) = (
                AbsolutePathBuf::try_from(shell_zsh_path.as_path()).inspect_err(|err| {
                    tracing::warn!(
                        "Failed to convert shell_zsh_path `{shell_zsh_path:?}`: {err:?}"
                    )
                }),
                AbsolutePathBuf::try_from(main_execve_wrapper_exe.as_path()).inspect_err(
                    |err| {
                        tracing::warn!(
                            "Failed to convert main_execve_wrapper_exe `{main_execve_wrapper_exe:?}`: {err:?}"
                        )
                    },
                ),
            )
        {
            Self::ZshFork(ZshForkConfig {
                shell_zsh_path,
                main_execve_wrapper_exe,
            })
        } else {
            Self::Direct
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolsConfig {
    pub shell_type: ConfigShellToolType,
    pub shell_command_backend: ShellCommandBackendConfig,
    pub unified_exec_shell_mode: UnifiedExecShellMode,
    pub environment_mode: ToolEnvironmentMode,
    pub allow_login_shell: bool,
    pub web_search_mode: Option<WebSearchMode>,
    pub web_search_config: Option<WebSearchConfig>,
    pub web_search_tool_type: WebSearchToolType,
    pub unsupported_hosted_web_search_mode: Option<WebSearchMode>,
    pub image_gen_tool: bool,
    pub exec_permission_approvals_enabled: bool,
    pub code_mode_only_enabled: bool,
    /// Whether the active provider accepts the grammar-backed free-form `exec`
    /// tool. When false, `exec` is removed from the model-visible specs and
    /// nested-only tools must stay exposed at the top level.
    pub freeform_exec_tool: bool,
    pub goal_tools: bool,
}

pub struct ToolsConfigParams<'a> {
    pub model_info: &'a ModelInfo,
    pub features: &'a Features,
    pub provider_capabilities: ProviderCapabilities,
    /// Whether a standalone image generation provider is available. This is
    /// independent from the LLM provider's capabilities: an explicitly
    /// configured image provider enables the tool even when the LLM provider
    /// does not support standalone image generation.
    pub image_generation_available: bool,
    pub web_search_mode: Option<WebSearchMode>,
    pub web_search_mode_explicitly_configured: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolEnvironmentMode {
    None,
    Single,
    Multiple,
}

impl ToolEnvironmentMode {
    pub fn from_count(count: usize) -> Self {
        match count {
            0 => Self::None,
            1 => Self::Single,
            _ => Self::Multiple,
        }
    }

    pub fn has_environment(self) -> bool {
        !matches!(self, Self::None)
    }
}

impl ToolsConfig {
    pub fn new(params: &ToolsConfigParams<'_>) -> Self {
        let ToolsConfigParams {
            model_info,
            features,
            provider_capabilities,
            image_generation_available,
            web_search_mode,
            web_search_mode_explicitly_configured,
        } = params;
        let include_code_mode = features.enabled(Feature::CodeMode);
        let include_code_mode_only = include_code_mode && features.enabled(Feature::CodeModeOnly);
        let include_goal_tools = features.enabled(Feature::Goals);
        let include_image_gen_tool = *image_generation_available
            && features.enabled(Feature::ImageGeneration)
            && supports_image_generation(model_info);
        let exec_permission_approvals_enabled = features.enabled(Feature::ExecPermissionApprovals);
        let shell_command_backend =
            if features.enabled(Feature::ShellTool) && features.enabled(Feature::ShellZshFork) {
                ShellCommandBackendConfig::ZshFork
            } else {
                ShellCommandBackendConfig::Classic
            };
        let unified_exec_enabled = features.enabled(Feature::UnifiedExec);
        let model_shell_type = match model_info.shell_type {
            ConfigShellToolType::UnifiedExec if !unified_exec_enabled => {
                ConfigShellToolType::ShellCommand
            }
            ConfigShellToolType::Default | ConfigShellToolType::Local => {
                ConfigShellToolType::ShellCommand
            }
            other => other,
        };
        let shell_type = if !features.enabled(Feature::ShellTool) {
            ConfigShellToolType::Disabled
        } else if features.enabled(Feature::ShellZshFork) {
            ConfigShellToolType::ShellCommand
        } else if unified_exec_enabled {
            if utils_pty::conpty_supported() {
                ConfigShellToolType::UnifiedExec
            } else {
                ConfigShellToolType::ShellCommand
            }
        } else {
            model_shell_type
        };

        let web_search_tool_type = provider_capabilities
            .web_search_content
            .negotiate(model_info.web_search_tool_type);
        let hosted_web_search_available = matches!(
            provider_capabilities.hosted_web_search,
            HostedWebSearchCapability::Available
        );
        let effective_web_search_mode = if hosted_web_search_available {
            web_search_tool_type.and(*web_search_mode)
        } else {
            None
        };
        let unsupported_hosted_web_search_mode = (!hosted_web_search_available
            && *web_search_mode_explicitly_configured)
            .then_some(*web_search_mode)
            .flatten()
            .filter(|mode| *mode != WebSearchMode::Disabled);

        Self {
            shell_type,
            shell_command_backend,
            unified_exec_shell_mode: UnifiedExecShellMode::Direct,
            environment_mode: ToolEnvironmentMode::Single,
            allow_login_shell: true,
            web_search_mode: effective_web_search_mode,
            web_search_config: None,
            web_search_tool_type: web_search_tool_type.unwrap_or(WebSearchToolType::Text),
            unsupported_hosted_web_search_mode,
            image_gen_tool: include_image_gen_tool,
            exec_permission_approvals_enabled,
            code_mode_only_enabled: include_code_mode_only,
            freeform_exec_tool: provider_capabilities.freeform_exec_tool,
            goal_tools: include_goal_tools,
        }
    }

    pub fn with_goal_tools_allowed(mut self, allowed: bool) -> Self {
        self.goal_tools = self.goal_tools && allowed;
        self
    }

    pub fn with_allow_login_shell(mut self, allow_login_shell: bool) -> Self {
        self.allow_login_shell = allow_login_shell;
        self
    }

    pub fn with_environment_mode(mut self, environment_mode: ToolEnvironmentMode) -> Self {
        self.environment_mode = environment_mode;
        self
    }

    pub fn with_unified_exec_shell_mode(
        mut self,
        unified_exec_shell_mode: UnifiedExecShellMode,
    ) -> Self {
        self.unified_exec_shell_mode = unified_exec_shell_mode;
        self
    }

    pub fn with_unified_exec_shell_mode_for_session(
        mut self,
        user_shell_type: ToolUserShellType,
        shell_zsh_path: Option<&PathBuf>,
        main_execve_wrapper_exe: Option<&PathBuf>,
    ) -> Self {
        self.unified_exec_shell_mode = UnifiedExecShellMode::for_session(
            self.shell_command_backend,
            user_shell_type,
            shell_zsh_path,
            main_execve_wrapper_exe,
        );
        self
    }

    pub fn with_web_search_config(mut self, web_search_config: Option<WebSearchConfig>) -> Self {
        self.web_search_config = web_search_config;
        self
    }
}

fn supports_image_generation(model_info: &ModelInfo) -> bool {
    model_info.input_modalities.contains(&InputModality::Image)
}
