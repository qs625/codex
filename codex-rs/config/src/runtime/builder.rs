use super::*;

#[derive(Clone, Default)]
pub struct ConfigBuilder {
    codex_home: Option<PathBuf>,
    cli_overrides: Option<Vec<(String, TomlValue)>>,
    harness_overrides: Option<ConfigOverrides>,
    loader_overrides: Option<LoaderOverrides>,
    strict_config: bool,
    cloud_requirements: CloudRequirementsLoader,
    config_layer_loader: Option<Arc<dyn ConfigLayerLoader>>,
    thread_config_loader: Option<Arc<dyn ThreadConfigLoader>>,
    fallback_cwd: Option<PathBuf>,
}

fn missing_config_layer_loader_error() -> std::io::Error {
    std::io::Error::other(
        "ConfigBuilder requires a ConfigLayerLoader; composition roots must inject one",
    )
}

#[cfg(any(test, feature = "test-support"))]
fn default_config_layer_loader_for_tests() -> Option<Arc<dyn ConfigLayerLoader>> {
    Some(Arc::new(crate::loader::LocalConfigLayerLoader::default()))
}

#[cfg(not(any(test, feature = "test-support")))]
fn default_config_layer_loader_for_tests() -> Option<Arc<dyn ConfigLayerLoader>> {
    None
}

impl ConfigBuilder {
    pub fn codex_home(mut self, codex_home: PathBuf) -> Self {
        self.codex_home = Some(codex_home);
        self
    }

    pub fn cli_overrides(mut self, cli_overrides: Vec<(String, TomlValue)>) -> Self {
        self.cli_overrides = Some(cli_overrides);
        self
    }

    pub fn harness_overrides(mut self, harness_overrides: ConfigOverrides) -> Self {
        self.harness_overrides = Some(harness_overrides);
        self
    }

    pub fn loader_overrides(mut self, loader_overrides: LoaderOverrides) -> Self {
        self.loader_overrides = Some(loader_overrides);
        self
    }

    pub fn strict_config(mut self, strict_config: bool) -> Self {
        self.strict_config = strict_config;
        self
    }

    pub fn cloud_requirements(mut self, cloud_requirements: CloudRequirementsLoader) -> Self {
        self.cloud_requirements = cloud_requirements;
        self
    }

    pub fn config_layer_loader(mut self, config_layer_loader: Arc<dyn ConfigLayerLoader>) -> Self {
        self.config_layer_loader = Some(config_layer_loader);
        self
    }

    pub fn thread_config_loader(
        mut self,
        thread_config_loader: Arc<dyn ThreadConfigLoader>,
    ) -> Self {
        self.thread_config_loader = Some(thread_config_loader);
        self
    }

    pub fn fallback_cwd(mut self, fallback_cwd: Option<PathBuf>) -> Self {
        self.fallback_cwd = fallback_cwd;
        self
    }

    pub async fn build(self) -> std::io::Result<Config> {
        // Keep the large config-loading future off small runtime thread stacks.
        Box::pin(self.build_inner()).await
    }

    async fn build_inner(self) -> std::io::Result<Config> {
        let Self {
            codex_home,
            cli_overrides,
            harness_overrides,
            loader_overrides,
            strict_config,
            cloud_requirements,
            config_layer_loader,
            thread_config_loader,
            fallback_cwd,
        } = self;
        let codex_home = match codex_home {
            Some(codex_home) => AbsolutePathBuf::from_absolute_path(codex_home)?,
            None => find_codex_home()?,
        };
        let cli_overrides = cli_overrides.unwrap_or_default();
        let mut harness_overrides = harness_overrides.unwrap_or_default();
        let loader_overrides = loader_overrides.unwrap_or_default();
        let cwd_override = harness_overrides.cwd.as_deref().or(fallback_cwd.as_deref());
        let cwd = match cwd_override {
            Some(path) => AbsolutePathBuf::relative_to_current_dir(path)?,
            None => AbsolutePathBuf::current_dir()?,
        };
        harness_overrides.cwd = Some(cwd.to_path_buf());
        let Some(config_layer_loader) =
            config_layer_loader.or_else(default_config_layer_loader_for_tests)
        else {
            return Err(missing_config_layer_loader_error());
        };
        let thread_config_loader: Arc<dyn ThreadConfigLoader> =
            thread_config_loader.unwrap_or_else(|| Arc::new(NoopThreadConfigLoader));
        let config_layer_stack = config_layer_loader
            .load(ConfigLayerLoadRequest {
                codex_home: codex_home.clone(),
                cwd: Some(cwd),
                cli_overrides,
                options: ConfigLoadOptions {
                    loader_overrides,
                    strict_config,
                },
                cloud_requirements,
                thread_config_loader,
            })
            .await?;
        let merged_toml = config_layer_stack.effective_config();

        // Note that each layer in ConfigLayerStack should have resolved
        // relative paths to absolute paths based on the parent folder of the
        // respective config file, so we should be safe to deserialize without
        // AbsolutePathBufGuard here.
        let config_toml: ConfigToml = match merged_toml.try_into() {
            Ok(config_toml) => config_toml,
            Err(err) => {
                if let Some(config_error) =
                    first_layer_config_error::<ConfigToml>(&config_layer_stack, CONFIG_TOML_FILE)
                        .await
                {
                    return Err(io_error_from_config_error(
                        std::io::ErrorKind::InvalidData,
                        config_error,
                        Some(err),
                    ));
                }
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, err));
            }
        };
        let config_lock_settings = config_toml
            .debug
            .as_ref()
            .and_then(|debug| debug.config_lockfile.as_ref());
        if let Some(config_lock_load_path) =
            config_lock_settings.and_then(|config_lock| config_lock.load_path.as_ref())
        {
            let allow_codex_version_mismatch = config_lock_settings
                .and_then(|config_lock| config_lock.allow_codex_version_mismatch)
                .unwrap_or(false);
            let save_fields_resolved_from_model_catalog = config_lock_settings
                .and_then(|config_lock| config_lock.save_fields_resolved_from_model_catalog)
                .unwrap_or(true);
            let lockfile_toml = read_config_lock_from_path(config_lock_load_path).await?;
            let expected_lock_config = lockfile_toml.clone();
            let lock_layer = lock_layer_from_config(config_lock_load_path, &lockfile_toml)?;
            let lock_config_toml = config_without_lock_controls(&lockfile_toml.config);
            // Replaying a lock is authoritative: the lock layer replaces the
            // whole normal layer stack, so CLI `-c` overrides (already folded
            // into `config_layer_stack` above) are intentionally not applied
            // here. `harness_overrides` (cwd, etc.) still take effect because
            // they are passed to `load_config_with_layer_stack` separately.
            let lock_config_layer_stack = ConfigLayerStack::new(
                vec![lock_layer],
                config_layer_stack.requirements().clone(),
                config_layer_stack.requirements_toml().clone(),
            )?;
            let mut config = Config::load_config_with_layer_stack(
                LOCAL_FS.as_ref(),
                lock_config_toml,
                harness_overrides,
                codex_home,
                lock_config_layer_stack,
            )
            .await?;
            config.config_lock_toml = Some(Arc::new(expected_lock_config));
            config.config_lock_allow_codex_version_mismatch = allow_codex_version_mismatch;
            config.config_lock_save_fields_resolved_from_model_catalog =
                save_fields_resolved_from_model_catalog;
            return Ok(config);
        }
        Config::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            config_toml,
            harness_overrides,
            codex_home,
            config_layer_stack,
        )
        .await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn without_managed_config_for_tests() -> Self {
        Self::default().loader_overrides(LoaderOverrides::without_managed_config_for_tests())
    }
}

impl Config {
    pub fn legacy_sandbox_policy(&self) -> SandboxPolicy {
        self.permissions.legacy_sandbox_policy(self.cwd.as_path())
    }

    pub fn set_legacy_sandbox_policy(
        &mut self,
        sandbox_policy: SandboxPolicy,
    ) -> ConstraintResult<()> {
        self.workspace_roots_explicit = matches!(
            &sandbox_policy,
            SandboxPolicy::WorkspaceWrite { writable_roots, .. } if !writable_roots.is_empty()
        );
        self.permissions
            .set_legacy_sandbox_policy(sandbox_policy, self.cwd.as_path())?;
        self.workspace_roots = self.permissions.workspace_roots().to_vec();
        Ok(())
    }

    pub fn effective_workspace_roots(&self) -> Vec<AbsolutePathBuf> {
        let mut workspace_roots = self.workspace_roots.clone();
        workspace_roots.extend(self.permissions.profile_workspace_roots().iter().cloned());
        dedupe_absolute_paths(&mut workspace_roots);
        workspace_roots
    }

    pub fn to_models_manager_config(&self) -> ModelsManagerConfig {
        ModelsManagerConfig {
            model_context_window: self.model_context_window,
            tool_output_token_limit: self.tool_output_token_limit,
            base_instructions: self.base_instructions.clone(),
            personality_enabled: self.features.enabled(Feature::Personality),
            model_supports_reasoning_summaries: self.model_supports_reasoning_summaries,
            model_catalog: self.model_catalog.clone(),
            // The Config-level projection has no single provider in view; the
            // per-provider `ModelService` sets this when it builds its own.
            model_provider_id: None,
            model_metadata_overrides: self
                .model_options
                .iter()
                .map(|model_option| ModelMetadataOverride {
                    model: model_option.model.clone(),
                    provider: Some(model_option.provider.clone()),
                    context_window: model_option.context_window,
                })
                .collect(),
        }
    }

    /// Resolve credentials using the same build policy as runtime configuration.
    pub fn discovery_auth_credentials_store_mode(
        configured: config_types::AuthCredentialsStoreMode,
    ) -> config_types::AuthCredentialsStoreMode {
        resolve_cli_auth_credentials_store_mode(configured, env!("CARGO_PKG_VERSION"))
    }

    pub async fn to_mcp_config(&self) -> McpConfig {
        let mut configured_mcp_servers = self.mcp_servers.get().clone();
        if let Some(mcp_requirements) = self.config_layer_stack.requirements().mcp_servers.as_ref()
            && mcp_requirements.value.is_empty()
        {
            // A present empty allowlist bans configurable MCPs.
            filter_mcp_servers_by_requirements(&mut configured_mcp_servers, Some(mcp_requirements));
        }

        McpConfig {
            chatgpt_base_url: self.chatgpt_base_url.clone(),
            codex_home: self.codex_home.to_path_buf(),
            mcp_oauth_credentials_store_mode: self.mcp_oauth_credentials_store_mode,
            mcp_oauth_callback_port: self.mcp_oauth_callback_port,
            mcp_oauth_callback_url: self.mcp_oauth_callback_url.clone(),
            skill_mcp_dependency_install_enabled: self
                .features
                .enabled(Feature::SkillMcpDependencyInstall),
            approval_policy: self.permissions.approval_policy.clone(),
            codex_linux_sandbox_exe: self.codex_linux_sandbox_exe.clone(),
            use_legacy_landlock: self.features.use_legacy_landlock(),
            client_elicitation_support:
                mcp_types::McpClientElicitationSupport::from_auth_elicitation_enabled(
                    self.features.enabled(Feature::AuthElicitation),
                ),
            configured_mcp_servers,
        }
    }

    #[cfg(test)]
    pub async fn rebuild_preserving_session_layers(
        &self,
        refreshed_config: &Config,
    ) -> std::io::Result<Self> {
        let mut layers = refreshed_config
            .config_layer_stack
            .get_layers(
                ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ true,
            )
            .into_iter()
            .filter(|layer| !is_session_layer(&layer.name))
            .cloned()
            .collect::<Vec<_>>();
        layers.extend(
            self.config_layer_stack
                .get_layers(
                    ConfigLayerStackOrdering::LowestPrecedenceFirst,
                    /*include_disabled*/ true,
                )
                .into_iter()
                .filter(|layer| is_session_layer(&layer.name))
                .cloned(),
        );
        layers.sort_by_key(|layer| layer.name.precedence());

        let config_layer_stack = ConfigLayerStack::new(
            layers,
            refreshed_config.config_layer_stack.requirements().clone(),
            refreshed_config
                .config_layer_stack
                .requirements_toml()
                .clone(),
        )?
        .with_user_and_project_exec_policy_rules_ignored(
            refreshed_config
                .config_layer_stack
                .ignore_user_and_project_exec_policy_rules(),
        );
        let cfg: ConfigToml = config_layer_stack
            .effective_config()
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        Self::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            cfg,
            ConfigOverrides {
                cwd: Some(self.cwd.to_path_buf()),
                ..Default::default()
            },
            refreshed_config.codex_home.clone(),
            config_layer_stack,
        )
        .await
    }

    /// Deprecated: prefer [ConfigBuilder], which is the only entry point that
    /// carries the config layer loader and cloud requirements wiring.
    #[deprecated(note = "use ConfigBuilder instead")]
    pub async fn load_with_cli_overrides(
        cli_overrides: Vec<(String, TomlValue)>,
    ) -> std::io::Result<Self> {
        ConfigBuilder::default()
            .cli_overrides(cli_overrides)
            .build()
            .await
    }

    /// Load a default configuration when user config files are invalid.
    pub async fn load_default_with_cli_overrides(
        cli_overrides: Vec<(String, TomlValue)>,
    ) -> std::io::Result<Self> {
        let codex_home = find_codex_home()?;
        Self::load_default_with_cli_overrides_for_codex_home(
            codex_home.to_path_buf(),
            cli_overrides,
        )
        .await
    }

    /// Load a default configuration for a specific Codex home without reading
    /// user, project, or system config layers.
    pub async fn load_default_with_cli_overrides_for_codex_home(
        codex_home: PathBuf,
        cli_overrides: Vec<(String, TomlValue)>,
    ) -> std::io::Result<Self> {
        Self::load_default_with_cli_overrides_and_layer_stack(
            codex_home,
            cli_overrides,
            ConfigLayerStack::default(),
        )
        .await
    }

    /// Load a default configuration without reading user, project, or system
    /// config layers, but still applying managed requirements sources (cloud,
    /// system `requirements.toml`, MDM, legacy managed config).
    ///
    /// Used by app-server when the normal config load fails and it falls back
    /// to defaults: the fallback must not silently drop admin-enforced
    /// constraints. Requirement sources are best-effort so one unreadable
    /// source cannot prevent the fallback from loading.
    pub async fn load_default_preserving_requirements(
        codex_home: PathBuf,
        cli_overrides: Vec<(String, TomlValue)>,
        options: impl Into<ConfigLoadOptions>,
        cloud_requirements: CloudRequirementsLoader,
    ) -> std::io::Result<Self> {
        let config_layer_stack = crate::local_loader::load_managed_requirements_state(
            LOCAL_FS.as_ref(),
            codex_home.as_path(),
            options,
            cloud_requirements,
        )
        .await?;
        Self::load_default_with_cli_overrides_and_layer_stack(
            codex_home,
            cli_overrides,
            config_layer_stack,
        )
        .await
    }

    async fn load_default_with_cli_overrides_and_layer_stack(
        codex_home: PathBuf,
        cli_overrides: Vec<(String, TomlValue)>,
        config_layer_stack: ConfigLayerStack,
    ) -> std::io::Result<Self> {
        let mut merged = toml::Value::try_from(ConfigToml::default()).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("failed to serialize default config: {e}"),
            )
        })?;
        let cli_layer = build_cli_overrides_layer(&cli_overrides);
        merge_toml_values(&mut merged, &cli_layer);
        let codex_home = AbsolutePathBuf::from_absolute_path_checked(codex_home)?;
        let config_toml = deserialize_config_toml_with_base(merged, &codex_home)?;
        Self::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            config_toml,
            ConfigOverrides::default(),
            codex_home,
            config_layer_stack,
        )
        .await
    }
}

pub fn resolve_profile_v2_config_path(
    codex_home: &Path,
    profile_name: &ProfileV2Name,
) -> AbsolutePathBuf {
    AbsolutePathBuf::resolve_path_against_base(
        format!("{profile_name}{CONFIG_PROFILE_V2_SUFFIX}"),
        codex_home,
    )
}

/// DEPRECATED for most callers: prefer [ConfigBuilder] because working with
/// [ConfigToml] directly means
/// [ConfigRequirements] have not been applied yet, which risks skipping
/// required constraints.
pub async fn load_config_as_toml_with_cli_and_load_options(
    codex_home: &Path,
    cwd: Option<&AbsolutePathBuf>,
    cli_overrides: Vec<(String, TomlValue)>,
    options: impl Into<ConfigLoadOptions>,
) -> std::io::Result<ConfigToml> {
    let Some(config_layer_loader) = default_config_layer_loader_for_tests() else {
        return Err(missing_config_layer_loader_error());
    };
    load_config_as_toml_with_cli_and_load_options_and_layer_loader(
        codex_home,
        cwd,
        cli_overrides,
        options,
        config_layer_loader,
    )
    .await
}

pub async fn load_config_as_toml_with_cli_and_load_options_and_layer_loader(
    codex_home: &Path,
    cwd: Option<&AbsolutePathBuf>,
    cli_overrides: Vec<(String, TomlValue)>,
    options: impl Into<ConfigLoadOptions>,
    config_layer_loader: Arc<dyn ConfigLayerLoader>,
) -> std::io::Result<ConfigToml> {
    let config_layer_stack = config_layer_loader
        .load(ConfigLayerLoadRequest {
            codex_home: AbsolutePathBuf::from_absolute_path(codex_home)?,
            cwd: cwd.cloned(),
            cli_overrides,
            options: options.into(),
            cloud_requirements: CloudRequirementsLoader::default(),
            thread_config_loader: Arc::new(NoopThreadConfigLoader),
        })
        .await?;

    let merged_toml = config_layer_stack.effective_config();
    let cfg = deserialize_config_toml_with_base(merged_toml, codex_home).map_err(|e| {
        tracing::error!("Failed to deserialize overridden config: {e}");
        e
    })?;

    Ok(cfg)
}
