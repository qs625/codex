use super::*;
use crate::TurnContextItemBuildInput;
use crate::build_turn_context_item;
use crate::environment_selection::ResolvedTurnEnvironments;
use codex_auth_types::AuthRuntime;
use codex_auth_types::SharedAuthRuntime;
use codex_sandboxing_api::compatibility_sandbox_policy_for_permission_profile;
use codex_sandboxing_api::policy_transforms::effective_file_system_sandbox_policy;
use codex_sandboxing_api::policy_transforms::effective_network_sandbox_policy;
use config_service::EffectiveSessionConfigOverlay;
use config_service::GhostSnapshotConfig;
use config_service::SessionConfigOverlay;
use config_service::build_effective_session_config_from_session_overlay;
use config_service::build_per_turn_config_from_session_overlay;
use exec_server_api::ExecEnvironment;
use model_service_api::ListModelsRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelProviderFactory;
use model_service_api::PreparedModelProviderRequest;
use model_service_api::SharedModelProvider;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelServiceApi;
use protocol::SessionId;
use protocol::models::AdditionalPermissionProfile;
use protocol::openai_models::ModelPreset;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnEnvironmentSelection;
use skill_service_api::SkillLoadOutcome;
use std::sync::OnceLock;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use tool_service_api::FunctionCallError;

pub(super) async fn prepare_model_provider_request(
    provider: &SharedModelProvider,
) -> PreparedModelProviderRequest {
    let phase = model_service::ProviderPhase::start("auth_prepare");
    let result = provider.request_setup().await;
    phase.finish(if result.is_ok() { "end" } else { "failed" });
    match result {
        Ok(setup) => PreparedModelProviderRequest {
            capabilities: provider.capabilities_for_request_setup(&setup),
            setup: Ok(setup),
        },
        Err(err) => {
            tracing::debug!(
                error = %err,
                "provider request setup could not be prepared during turn planning"
            );
            PreparedModelProviderRequest {
                setup: Err(model_service_api::ModelServiceError::new(err.to_string())),
                capabilities: provider.capabilities(),
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TurnSkillsContext {
    pub(crate) outcome: Arc<SkillLoadOutcome>,
    pub(crate) implicit_invocation_seen_skills: Arc<Mutex<HashSet<String>>>,
}

/// Settings snapshot produced under `settings_update_lock` and consumed by the
/// unlocked half of turn start.
#[derive(Clone)]
pub(crate) struct TurnStartSnapshot {
    pub(crate) sub_id: String,
    /// `SessionState::settings_revision` at the moment this snapshot's
    /// configuration was published.
    pub(crate) settings_revision: u64,
    /// `SessionState::settings_commit_revision` once the mutation's in-lock
    /// side effects completed. A turn may only publish when both revisions
    /// still match.
    pub(crate) settings_commit_revision: u64,
    pub(crate) session_configuration: SessionConfiguration,
    /// Turn-local environment override from the original settings update.
    ///
    /// `SessionConfiguration::apply` does not persist this override, so a
    /// conflict rebuild must carry it forward instead of falling back to the
    /// sticky session environments.
    pub(crate) turn_local_environments: Option<Vec<TurnEnvironmentSelection>>,
    pub(crate) turn_environments: ResolvedTurnEnvironments,
}

impl TurnSkillsContext {
    pub(crate) fn new(outcome: Arc<SkillLoadOutcome>) -> Self {
        Self {
            outcome,
            implicit_invocation_seen_skills: Arc::new(Mutex::new(HashSet::new())),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TurnEnvironment {
    pub(crate) environment_id: String,
    pub(crate) environment: Arc<dyn ExecEnvironment>,
    pub(crate) cwd: AbsolutePathBuf,
    pub(crate) shell: Option<String>,
}

impl TurnEnvironment {
    pub(crate) fn selection(&self) -> TurnEnvironmentSelection {
        TurnEnvironmentSelection {
            environment_id: self.environment_id.clone(),
            cwd: self.cwd.clone(),
        }
    }
}

/// Whether a turn must fall back to the previous per-turn skills cache clear.
///
/// Local app-server threads register `SkillsWatcher` paths for their skill
/// roots, so disk edits invalidate the cache on their own. Remote environments
/// register no watch paths (`thread_skill_watch_paths` returns empty), so a
/// remote `SKILL.md` edit would otherwise stay invisible until the skill config
/// changed; keep the per-turn clear for that case.
pub(crate) fn skill_cache_needs_per_turn_clear(
    primary_turn_environment: Option<&TurnEnvironment>,
) -> bool {
    primary_turn_environment
        .is_some_and(|turn_environment| turn_environment.environment.is_remote())
}

/// Why a turn context is being built. This gates the expensive per-turn work
/// that a throwaway context does not need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnContextPurpose {
    /// A real turn (turn/start, compact, goal continuation, startup prewarm,
    /// tasks). It is fed to `build_initial_context`, executed, or persisted, so
    /// it needs the full skill scan, agent-role refresh, `list_models`, plugin
    /// agent-role merge and derived developer instructions.
    Interactive,
    /// A throwaway context built only to reconstruct a resumed/forked thread's
    /// rollout history. It is consumed solely for `truncation_policy` and the
    /// recorded model slug (plus `sub_id` for events); the skill outcome, agent
    /// roles, spawn tool spec and developer instructions are never read, so the
    /// cold scans that produce them are skipped.
    Reconstruction,
}

/// The context needed for a single turn of the thread.
#[derive(Debug)]
pub struct TurnContext {
    pub(crate) session: Weak<Session>,
    pub(crate) self_weak: OnceLock<Weak<TurnContext>>,
    pub(crate) sub_id: String,
    pub(crate) trace_id: Option<String>,
    pub(crate) realtime_active: bool,
    pub config: Arc<Config>,
    pub(crate) auth_runtime: Option<SharedAuthRuntime>,
    pub(crate) model_info: ModelInfo,
    pub(crate) session_telemetry: SharedSessionTelemetry,
    pub(crate) provider: SharedModelProvider,
    pub(crate) prepared_model_provider_request: PreparedModelProviderRequest,
    pub(crate) reasoning_effort: Option<ReasoningEffortConfig>,
    pub(crate) reasoning_summary: ReasoningSummaryConfig,
    pub(crate) session_source: SessionSource,
    pub(crate) thread_source: Option<ThreadSource>,
    pub(crate) environments: ResolvedTurnEnvironments,
    /// The session's absolute working directory. All relative paths provided
    /// by the model as well as sandbox policies are resolved against this path
    /// instead of `std::env::current_dir()`.
    #[deprecated(note = "use the selected turn environment cwd instead")]
    pub(crate) cwd: AbsolutePathBuf,
    pub(crate) current_date: Option<String>,
    pub(crate) timezone: Option<String>,
    pub(crate) app_server_client_name: Option<String>,
    pub(crate) developer_instructions: Option<String>,
    pub(crate) compact_prompt: Option<String>,
    pub(crate) user_instructions: Option<String>,
    pub(crate) collaboration_mode: CollaborationMode,
    pub(crate) personality: Option<Personality>,
    pub(crate) approval_policy: Constrained<AskForApproval>,
    pub(crate) permission_profile: PermissionProfile,
    pub(crate) network: Option<SharedNetworkProxyRuntime>,
    pub(crate) windows_sandbox_level: WindowsSandboxLevel,
    pub(crate) shell_environment_policy: ShellEnvironmentPolicy,
    pub(crate) tools_config: ToolsConfig,
    pub features: ManagedFeatures,
    pub(crate) ghost_snapshot: GhostSnapshotConfig,
    pub(crate) final_output_json_schema: Option<Value>,
    pub(crate) codex_self_exe: Option<PathBuf>,
    pub(crate) codex_linux_sandbox_exe: Option<PathBuf>,
    pub(crate) truncation_policy: TruncationPolicy,
    pub(crate) dynamic_tools: Vec<DynamicToolSpec>,
    pub(crate) turn_metadata_state: Arc<TurnMetadataState>,
    pub(crate) extension_data: Arc<codex_extension_api::ExtensionData>,
    pub(crate) turn_skills: TurnSkillsContext,
    pub(crate) turn_timing_state: Arc<TurnTimingState>,
    pub(crate) server_model_warning_emitted: AtomicBool,
    pub(crate) model_verification_emitted: AtomicBool,
}
impl TurnContext {
    pub fn session_arc(&self) -> Arc<Session> {
        self.session.upgrade().unwrap_or_else(|| {
            panic!("TurnContext session must remain alive while the turn is active")
        })
    }

    pub fn self_arc(&self) -> Arc<TurnContext> {
        self.self_weak
            .get()
            .and_then(Weak::upgrade)
            .unwrap_or_else(|| panic!("TurnContext self_weak must be initialized"))
    }

    pub(crate) fn resolve_apply_patch_environment(
        &self,
        environment_id: Option<&str>,
    ) -> Result<Option<codex_sandboxing_api::ResolvedApplyPatchEnvironment>, FunctionCallError>
    {
        let environment = environment_id.map_or_else(
            || Ok(self.environments.primary()),
            |environment_id| {
                self.environments
                    .turn_environments
                    .iter()
                    .find(|environment| environment.environment_id == environment_id)
                    .map(Some)
                    .ok_or_else(|| {
                        FunctionCallError::RespondToModel(format!(
                            "unknown turn environment id `{environment_id}`"
                        ))
                    })
            },
        )?;

        Ok(environment.map(|turn_environment| {
            codex_sandboxing_api::ResolvedApplyPatchEnvironment {
                cwd: turn_environment.cwd.clone(),
                environment: crate::apply_patch_environment::CoreApplyPatchEnvironment::new(
                    turn_environment.clone(),
                ),
            }
        }))
    }

    pub(crate) fn resolve_exec_command_environment(
        &self,
        environment_id: Option<&str>,
        workdir: Option<&str>,
    ) -> Result<Option<codex_sandboxing_api::ResolvedExecCommandEnvironment>, FunctionCallError>
    {
        let environment = environment_id.map_or_else(
            || Ok(self.environments.primary()),
            |environment_id| {
                self.environments
                    .turn_environments
                    .iter()
                    .find(|environment| environment.environment_id == environment_id)
                    .map(Some)
                    .ok_or_else(|| {
                        FunctionCallError::RespondToModel(format!(
                            "unknown turn environment id `{environment_id}`"
                        ))
                    })
            },
        )?;

        let Some(turn_environment) = environment else {
            return Ok(None);
        };
        let cwd = workdir.filter(|workdir| !workdir.is_empty()).map_or_else(
            || turn_environment.cwd.clone(),
            |workdir| turn_environment.cwd.join(workdir),
        );
        Ok(Some(codex_sandboxing_api::ResolvedExecCommandEnvironment {
            cwd,
            sandbox_cwd: turn_environment.cwd.clone(),
            environment: turn_environment.environment.clone(),
            apply_patch_environment: crate::apply_patch_environment::CoreApplyPatchEnvironment::new(
                turn_environment.clone(),
            ),
        }))
    }

    pub(crate) fn tool_sandbox_context(&self) -> codex_sandboxing_api::ToolSandboxContext {
        codex_sandboxing_api::ToolSandboxContext {
            turn_id: self.sub_id.clone(),
            telemetry: self.session_telemetry.clone(),
            file_system_sandbox_policy: self.file_system_sandbox_policy(),
            network_sandbox_policy: self.network_sandbox_policy(),
            permission_profile: self.permission_profile.clone(),
            managed_network_active: self.network.is_some(),
            #[allow(deprecated)]
            cwd: self.cwd.clone(),
            codex_linux_sandbox_exe: self.codex_linux_sandbox_exe.clone(),
            use_legacy_landlock: self.features.use_legacy_landlock(),
            windows_sandbox_level: self.windows_sandbox_level,
            windows_sandbox_private_desktop: self
                .config
                .permissions
                .windows_sandbox_private_desktop,
        }
    }

    pub(crate) fn tool_dispatch_telemetry(&self) -> SharedSessionTelemetry {
        self.session_telemetry.clone()
    }

    pub(crate) fn base_tool_result_tags(&self) -> thread_service_api::ToolTelemetryTags {
        vec![
            (
                "sandbox",
                codex_sandboxing_api::permission_profile_sandbox_tag(
                    &self.permission_profile,
                    self.windows_sandbox_level,
                    self.network.is_some(),
                )
                .to_string(),
            ),
            (
                "sandbox_policy",
                codex_sandboxing_api::permission_profile_policy_tag(
                    &self.permission_profile,
                    #[allow(deprecated)]
                    self.cwd.as_path(),
                )
                .to_string(),
            ),
        ]
    }

    pub fn approval_policy(&self) -> AskForApproval {
        self.approval_policy.value()
    }

    pub(crate) fn collaboration_mode_kind(&self) -> ModeKind {
        self.collaboration_mode.mode
    }

    pub(crate) fn turn_id(&self) -> String {
        self.sub_id.clone()
    }

    pub fn turn_id_str(&self) -> &str {
        self.sub_id.as_str()
    }

    pub(crate) fn is_non_root_agent(&self) -> bool {
        self.session_source.is_non_root_agent()
    }

    pub(crate) fn session_source(&self) -> SessionSource {
        self.session_source.clone()
    }

    pub(crate) fn next_child_spawn_depth(&self) -> i32 {
        crate::agent::next_thread_spawn_depth(&self.session_source)
    }

    pub(crate) fn agent_max_depth(&self) -> i32 {
        self.config.agent_max_depth
    }

    pub(crate) fn default_wait_agent_timeouts(&self) -> (i64, i64) {
        (
            self.config.multi_agent_v2.default_wait_timeout_ms,
            self.config.multi_agent_v2.max_wait_timeout_ms,
        )
    }

    pub(crate) fn service_tier(&self) -> Option<&str> {
        self.config.service_tier.as_deref()
    }

    pub(crate) fn hide_spawn_agent_metadata(&self) -> bool {
        self.config.multi_agent_v2.hide_spawn_agent_metadata
    }

    pub(crate) fn spawn_agent_environment_selections(
        &self,
        cwd: Option<&AbsolutePathBuf>,
    ) -> Vec<TurnEnvironmentSelection> {
        let mut environments = self.environments.to_selections();
        if let Some(cwd) = cwd {
            for environment in &mut environments {
                environment.cwd = cwd.clone();
            }
        }
        environments
    }

    pub(crate) fn record_multi_agent_spawn_metric(&self, role_tag: &str) {
        self.session_telemetry.counter(
            "codex.multi_agent.spawn",
            /*inc*/ 1,
            &[("role", role_tag)],
        );
    }

    pub(crate) fn build_agent_shared_config(
        &self,
        cwd: Option<AbsolutePathBuf>,
    ) -> Result<Config, FunctionCallError> {
        let mut config = (*self.config).clone();
        self.apply_agent_shared_config(&mut config, cwd)?;
        Ok(config)
    }

    pub(crate) fn apply_agent_shared_config(
        &self,
        config: &mut Config,
        cwd: Option<AbsolutePathBuf>,
    ) -> Result<(), FunctionCallError> {
        config.model = Some(self.model_info.slug.clone());
        let model_provider_id = self.config.model_provider_id.clone();
        let model_provider = self
            .config
            .model_providers
            .get(&model_provider_id)
            .cloned()
            .unwrap_or_else(|| self.provider.info().clone());
        config.model_provider_id = model_provider_id;
        config.model_provider = model_provider;
        config.model_reasoning_effort = self
            .reasoning_effort
            .or(self.model_info.default_reasoning_level);
        config.model_reasoning_summary = Some(self.reasoning_summary);
        config.developer_instructions = self.developer_instructions.clone();
        config.compact_prompt = self.compact_prompt.clone();
        self.apply_spawn_agent_runtime_overrides(config)?;
        if let Some(cwd) = cwd {
            config.cwd = cwd;
        }

        Ok(())
    }

    pub(crate) fn apply_spawn_agent_runtime_overrides(
        &self,
        config: &mut Config,
    ) -> Result<(), FunctionCallError> {
        config
            .permissions
            .approval_policy
            .set(self.approval_policy.value())
            .map_err(|err| {
                FunctionCallError::RespondToModel(format!("approval_policy is invalid: {err}"))
            })?;
        config.permissions.shell_environment_policy = self.shell_environment_policy.clone();
        config.codex_linux_sandbox_exe = self.codex_linux_sandbox_exe.clone();
        #[allow(deprecated)]
        let turn_cwd = self.cwd.clone();
        config.cwd = turn_cwd;
        config
            .permissions
            .set_permission_profile(self.permission_profile())
            .map_err(|err| {
                FunctionCallError::RespondToModel(format!("permission_profile is invalid: {err}"))
            })?;
        Ok(())
    }

    pub(crate) fn model_slug(&self) -> &str {
        self.model_info.slug.as_str()
    }

    pub(crate) fn supported_reasoning_levels(
        &self,
    ) -> &[protocol::openai_models::ReasoningEffortPreset] {
        &self.model_info.supported_reasoning_levels
    }

    pub fn supports_image_input(&self) -> bool {
        self.model_info
            .input_modalities
            .contains(&protocol::openai_models::InputModality::Image)
    }

    pub fn auth_elicitation_enabled(&self) -> bool {
        self.features.enabled(Feature::AuthElicitation)
    }

    pub(crate) fn tool_call_mcp_elicitation_enabled(&self) -> bool {
        self.features.enabled(Feature::ToolCallMcpElicitation)
    }

    pub fn mcp_turn_metadata_value(&self) -> Option<serde_json::Value> {
        self.turn_metadata_state.current_meta_value_for_mcp_request(
            crate::turn_metadata::McpTurnMetadataContext {
                model: self.model_info.slug.as_str(),
                reasoning_effort: self.effective_reasoning_effort(),
            },
        )
    }

    pub fn mcp_sandbox_state(&self) -> mcp_types::SandboxState {
        mcp_types::SandboxState {
            permission_profile: Some(self.permission_profile()),
            sandbox_policy: self.sandbox_policy(),
            codex_linux_sandbox_exe: self.codex_linux_sandbox_exe.clone(),
            #[allow(deprecated)]
            sandbox_cwd: self.cwd.to_path_buf(),
            use_legacy_landlock: self.features.use_legacy_landlock(),
        }
    }

    pub(crate) fn can_request_original_image_detail(&self) -> bool {
        crate::original_image_detail::can_request_original_image_detail(&self.model_info)
    }

    pub(crate) fn is_apply_patch_streaming_events_enabled(&self) -> bool {
        self.features.enabled(Feature::ApplyPatchStreamingEvents)
    }

    pub(crate) fn discovery_context(&self) -> thread_service_api::ThreadDiscoveryContext {
        let mut project_roots = self
            .config
            .config_layer_stack
            .get_layers(
                config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ false,
            )
            .into_iter()
            .filter_map(|entry| match &entry.name {
                codex_config_types::ConfigLayerSource::Project { dot_codex_folder } => {
                    Some(dot_codex_folder.join("workflows").to_path_buf())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if project_roots.is_empty() {
            project_roots.push(
                self.config
                    .cwd
                    .join(codex_config_types::PROJECT_CONFIG_DIR_NAME)
                    .join("workflows")
                    .to_path_buf(),
            );
        }
        thread_service_api::ThreadDiscoveryContext {
            home_root: self.config.codex_home.join("workflows").to_path_buf(),
            project_roots,
        }
    }

    pub async fn auth_snapshot(&self) -> Option<codex_auth_types::RequestAuthSnapshot> {
        match self.auth_runtime.as_ref() {
            Some(auth_runtime) => auth_runtime.auth().await,
            None => None,
        }
    }

    pub fn codex_app_tool_policy(
        &self,
        metadata: Option<&mcp_types::McpToolApprovalMetadata>,
        tool_name: &str,
    ) -> thread_service_api::ThreadAppToolPolicy {
        self.session_arc()
            .services
            .mcp_service
            .app_tool_policy(&self.config, metadata, tool_name)
    }

    pub async fn cached_accessible_connectors_from_mcp_tools(
        &self,
        auth_snapshot: Option<&codex_auth_types::RequestAuthSnapshot>,
    ) -> Option<Vec<codex_connectors_api::AppInfo>> {
        self.session_arc()
            .services
            .mcp_service
            .list_cached_accessible_connectors(self.config.as_ref(), auth_snapshot)
            .await
    }

    pub fn refresh_accessible_connectors_cache_from_mcp_tools(
        &self,
        connector_auth_context: Option<&mcp_types::CodexAppsAuthContext>,
        mcp_tools: &[mcp_types::ToolInfo],
    ) {
        self.session_arc()
            .services
            .mcp_service
            .refresh_accessible_connectors_cache(&self.config, connector_auth_context, mcp_tools);
    }

    pub(crate) fn chatgpt_base_url(&self) -> &str {
        &self.config.chatgpt_base_url
    }

    pub(crate) fn explicit_shell_env_overrides(&self) -> HashMap<String, String> {
        self.shell_environment_policy.r#set.clone()
    }

    pub(crate) fn managed_network(&self) -> Option<SharedNetworkProxyRuntime> {
        self.network.clone()
    }

    pub(crate) fn windows_sandbox_level(&self) -> WindowsSandboxLevel {
        self.windows_sandbox_level
    }

    pub(crate) fn truncation_policy(&self) -> TruncationPolicy {
        self.truncation_policy
    }

    #[allow(deprecated)]
    pub(crate) fn legacy_cwd(&self) -> AbsolutePathBuf {
        self.cwd.clone()
    }

    pub(crate) fn allow_login_shell(&self) -> bool {
        self.tools_config.allow_login_shell
    }

    pub(crate) fn unified_exec_shell_mode(&self) -> tool_config::UnifiedExecShellMode {
        self.tools_config.unified_exec_shell_mode.clone()
    }

    pub(crate) fn emit_unified_exec_tty_metric(&self, tty: bool) {
        self.session_telemetry.counter(
            metrics_api::TOOL_CALL_UNIFIED_EXEC_METRIC,
            /*inc*/ 1,
            &[("tty", if tty { "true" } else { "false" })],
        );
    }

    pub(crate) fn emit_memories_usage_metric(&self, kind: &str, tool: &str, success: &str) {
        self.session_telemetry.counter(
            "codex_turn_memories_usage",
            /*inc*/ 1,
            &[("kind", kind), ("tool", tool), ("success", success)],
        );
    }

    pub(crate) fn external_context_pollutes_memory_mode(&self) -> bool {
        self.config.memories.disable_on_external_context
    }

    #[allow(deprecated)]
    pub(crate) fn resolve_shell_workdir(&self, workdir: Option<String>) -> AbsolutePathBuf {
        self.resolve_path(workdir)
    }

    pub(crate) fn permission_profile(&self) -> PermissionProfile {
        self.permission_profile.clone()
    }

    pub(crate) fn file_system_sandbox_policy(&self) -> FileSystemSandboxPolicy {
        self.permission_profile.file_system_sandbox_policy()
    }

    pub(crate) fn network_sandbox_policy(&self) -> NetworkSandboxPolicy {
        self.permission_profile.network_sandbox_policy()
    }

    pub(crate) fn sandbox_policy(&self) -> SandboxPolicy {
        let file_system_sandbox_policy = self.file_system_sandbox_policy();
        let network_sandbox_policy = self.network_sandbox_policy();
        compatibility_sandbox_policy_for_permission_profile(
            &self.permission_profile,
            &file_system_sandbox_policy,
            network_sandbox_policy,
            #[allow(deprecated)]
            &self.cwd,
        )
    }

    pub(crate) fn effective_reasoning_effort(&self) -> Option<ReasoningEffortConfig> {
        effective_reasoning_effort(&self.model_info, self.reasoning_effort)
    }

    pub(crate) fn effective_reasoning_effort_for_tracing(&self) -> String {
        self.effective_reasoning_effort()
            .map(|effort| effort.to_string())
            .unwrap_or_else(|| "default".to_string())
    }

    pub(crate) fn model_context_window(&self) -> Option<i64> {
        let effective_context_window_percent = self.model_info.effective_context_window_percent;
        self.model_info
            .resolved_context_window()
            .map(|context_window| {
                context_window.saturating_mul(effective_context_window_percent) / 100
            })
    }

    pub(crate) fn apps_enabled(&self) -> bool {
        let uses_codex_backend = self
            .auth_runtime
            .as_deref()
            .is_some_and(AuthRuntime::current_auth_uses_codex_backend);
        self.features.apps_enabled_for_auth(uses_codex_backend)
    }

    pub(crate) async fn with_model(
        &self,
        model: String,
        model_service: &SharedModelServiceApi,
    ) -> Self {
        let mut config = (*self.config).clone();
        config.model = Some(model.clone());
        let model_info = model_service
            .get_model_info(model.as_str())
            .await
            .unwrap_or_else(|err| panic!("failed to resolve model info for {model}: {err}"));
        let truncation_policy = model_info.truncation_policy.into();
        let supported_reasoning_levels = model_info
            .supported_reasoning_levels
            .iter()
            .map(|preset| preset.effort)
            .collect::<Vec<_>>();
        let reasoning_effort = if let Some(current_reasoning_effort) = self.reasoning_effort {
            if supported_reasoning_levels.contains(&current_reasoning_effort) {
                Some(current_reasoning_effort)
            } else {
                supported_reasoning_levels
                    .get(supported_reasoning_levels.len().saturating_sub(1) / 2)
                    .copied()
                    .or(model_info.default_reasoning_level)
            }
        } else {
            supported_reasoning_levels
                .get(supported_reasoning_levels.len().saturating_sub(1) / 2)
                .copied()
                .or(model_info.default_reasoning_level)
        };
        config.model_reasoning_effort = reasoning_effort;

        let collaboration_mode = self.collaboration_mode.with_updates(
            Some(model.clone()),
            Some(reasoning_effort),
            /*developer_instructions*/ None,
        );
        let features = self.features.clone();
        let prepared_model_provider_request = prepare_model_provider_request(&self.provider).await;
        let provider_capabilities = prepared_model_provider_request.capabilities;
        let available_models = model_service
            .list_models(ListModelsRequest {
                include_hidden: true,
                refresh: ModelCatalogRefresh::OnlineIfUncached,
            })
            .await
            .unwrap_or_default();
        let tools_config = ToolsConfig::new(&ToolsConfigParams {
            model_info: &model_info,
            available_models: &available_models,
            features: &features,
            provider_capabilities,
            web_search_mode: Some(self.config.web_search_mode.value()),
            web_search_mode_explicitly_configured: self
                .config
                .web_search_mode_explicitly_configured,
            session_source: self.session_source.clone(),
            permission_profile: &self.permission_profile,
            windows_sandbox_level: self.windows_sandbox_level,
        })
        .with_unified_exec_shell_mode(self.tools_config.unified_exec_shell_mode.clone())
        .with_web_search_config(self.tools_config.web_search_config.clone())
        .with_allow_login_shell(self.tools_config.allow_login_shell)
        .with_environment_mode(self.tools_config.environment_mode)
        .with_spawn_agent_usage_hint(config.multi_agent_v2.usage_hint_enabled)
        .with_spawn_agent_usage_hint_text(config.multi_agent_v2.usage_hint_text.clone())
        .with_hide_spawn_agent_metadata(config.multi_agent_v2.hide_spawn_agent_metadata)
        .with_multi_agent_v2_non_code_mode_only(config.multi_agent_v2.non_code_mode_only)
        .with_goal_tools_allowed(self.tools_config.goal_tools)
        .with_max_concurrent_threads_per_session(Some(
            config.multi_agent_v2.max_concurrent_threads_per_session,
        ))
        .with_agent_type_description(codex_agent_roles::spawn_tool_spec::build(
            &config.agent_roles,
        ))
        .with_agent_tool_patterns(config.agent_tool_patterns.clone());

        Self {
            session: self.session.clone(),
            self_weak: OnceLock::new(),
            sub_id: self.sub_id.clone(),
            trace_id: self.trace_id.clone(),
            realtime_active: self.realtime_active,
            config: Arc::new(config),
            auth_runtime: self.auth_runtime.clone(),
            model_info: model_info.clone(),
            session_telemetry: self
                .session_telemetry
                .clone()
                .with_model(model.as_str(), model_info.slug.as_str()),
            provider: self.provider.clone(),
            prepared_model_provider_request,
            reasoning_effort,
            reasoning_summary: self.reasoning_summary,
            session_source: self.session_source.clone(),
            thread_source: self.thread_source,
            environments: self.environments.clone(),
            #[allow(deprecated)]
            cwd: self.cwd.clone(),
            current_date: self.current_date.clone(),
            timezone: self.timezone.clone(),
            app_server_client_name: self.app_server_client_name.clone(),
            developer_instructions: self.developer_instructions.clone(),
            compact_prompt: self.compact_prompt.clone(),
            user_instructions: self.user_instructions.clone(),
            collaboration_mode,
            personality: self.personality,
            approval_policy: self.approval_policy.clone(),
            permission_profile: self.permission_profile.clone(),
            network: self.network.clone(),
            windows_sandbox_level: self.windows_sandbox_level,
            shell_environment_policy: self.shell_environment_policy.clone(),
            tools_config,
            features,
            ghost_snapshot: self.ghost_snapshot.clone(),
            final_output_json_schema: self.final_output_json_schema.clone(),
            codex_self_exe: self.codex_self_exe.clone(),
            codex_linux_sandbox_exe: self.codex_linux_sandbox_exe.clone(),
            truncation_policy,
            dynamic_tools: self.dynamic_tools.clone(),
            turn_metadata_state: self.turn_metadata_state.clone(),
            extension_data: Arc::clone(&self.extension_data),
            turn_skills: self.turn_skills.clone(),
            turn_timing_state: Arc::clone(&self.turn_timing_state),
            server_model_warning_emitted: AtomicBool::new(
                self.server_model_warning_emitted.load(Ordering::Relaxed),
            ),
            model_verification_emitted: AtomicBool::new(
                self.model_verification_emitted.load(Ordering::Relaxed),
            ),
        }
    }

    #[deprecated(note = "resolve paths from the selected turn environment cwd instead")]
    pub(crate) fn resolve_path(&self, path: Option<String>) -> AbsolutePathBuf {
        #[allow(deprecated)]
        path.as_ref()
            .map_or_else(|| self.cwd.clone(), |path| self.cwd.join(path))
    }

    pub(crate) fn file_system_sandbox_context(
        &self,
        additional_permissions: Option<AdditionalPermissionProfile>,
        cwd: &AbsolutePathBuf,
    ) -> FileSystemSandboxContext {
        let (base_file_system_sandbox_policy, base_network_sandbox_policy) =
            self.permission_profile.to_runtime_permissions();
        let file_system_sandbox_policy = effective_file_system_sandbox_policy(
            &base_file_system_sandbox_policy,
            additional_permissions.as_ref(),
        );
        let network_sandbox_policy = effective_network_sandbox_policy(
            base_network_sandbox_policy,
            additional_permissions.as_ref(),
        );
        let permissions = PermissionProfile::from_runtime_permissions_with_enforcement(
            self.permission_profile.enforcement(),
            &file_system_sandbox_policy,
            network_sandbox_policy,
        );
        FileSystemSandboxContext {
            permissions,
            cwd: Some(cwd.clone()),
            windows_sandbox_level: self.windows_sandbox_level,
            windows_sandbox_private_desktop: self
                .config
                .permissions
                .windows_sandbox_private_desktop,
            use_legacy_landlock: self.features.use_legacy_landlock(),
        }
    }

    pub(crate) fn compact_prompt(&self) -> &str {
        self.compact_prompt
            .as_deref()
            .unwrap_or(compact::SUMMARIZATION_PROMPT)
    }

    pub(crate) fn to_turn_context_item(&self) -> TurnContextItem {
        build_turn_context_item(TurnContextItemBuildInput {
            turn_id: Some(self.sub_id.clone()),
            trace_id: self.trace_id.clone(),
            #[allow(deprecated)]
            cwd: self.cwd.clone(),
            current_date: self.current_date.clone(),
            timezone: self.timezone.clone(),
            approval_policy: self.approval_policy.value(),
            sandbox_policy: self.sandbox_policy(),
            permission_profile: self.permission_profile(),
            network: self.turn_context_network_item(),
            file_system_sandbox_policy: self.file_system_sandbox_policy(),
            model: self.model_info.slug.clone(),
            personality: self.personality,
            collaboration_mode: self.collaboration_mode.clone(),
            realtime_active: self.realtime_active,
            effort: self.reasoning_effort,
            summary: self.reasoning_summary,
            user_instructions: self.user_instructions.clone(),
            developer_instructions: self.developer_instructions.clone(),
            final_output_json_schema: self.final_output_json_schema.clone(),
            truncation_policy: self.truncation_policy,
        })
    }

    fn turn_context_network_item(&self) -> Option<TurnContextNetworkItem> {
        let network = self
            .config
            .config_layer_stack
            .requirements()
            .network
            .as_ref()?;
        Some(TurnContextNetworkItem {
            allowed_domains: network
                .domains
                .as_ref()
                .and_then(config_service::NetworkDomainPermissionsToml::allowed_domains)
                .unwrap_or_default(),
            denied_domains: network
                .domains
                .as_ref()
                .and_then(config_service::NetworkDomainPermissionsToml::denied_domains)
                .unwrap_or_default(),
        })
    }
}

impl thread_service_api::ThreadCapability for TurnContext {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }
}

fn local_time_context() -> (String, String) {
    match codex_user_info::current_timezone() {
        Some(timezone) => (Local::now().format("%Y-%m-%d").to_string(), timezone),
        None => (
            Utc::now().format("%Y-%m-%d").to_string(),
            "Etc/UTC".to_string(),
        ),
    }
}

impl Session {
    /// Don't expand the number of mutated arguments on config. We are in the process of getting rid of it.
    pub(crate) fn build_per_turn_config(
        session_configuration: &SessionConfiguration,
        cwd: AbsolutePathBuf,
    ) -> Config {
        build_per_turn_config_from_session_overlay(
            &session_configuration.original_config_do_not_use,
            SessionConfigOverlay {
                cwd,
                workspace_roots: session_configuration.workspace_roots.clone(),
                model: session_configuration.collaboration_mode.model().to_string(),
                model_reasoning_effort: session_configuration.collaboration_mode.reasoning_effort(),
                model_reasoning_summary: session_configuration.model_reasoning_summary,
                service_tier: session_configuration.service_tier.clone(),
                personality: session_configuration.personality,
                approvals_reviewer: session_configuration.approvals_reviewer,
                permission_profile_state: session_configuration.permission_profile_state.clone(),
            },
        )
    }

    pub(crate) async fn build_fresh_per_turn_config(
        session_configuration: &SessionConfiguration,
        cwd: AbsolutePathBuf,
        timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) -> Config {
        let mut per_turn_config = Self::build_per_turn_config(session_configuration, cwd);
        let refresh_started = timings.as_ref().map(|_| std::time::Instant::now());
        if let Err(err) = Box::pin(Self::refresh_agent_roles_for_turn_config(
            &mut per_turn_config,
        ))
        .await
        {
            warn!("failed to refresh agent role files for turn context: {err}");
        }
        if let (Some(timings), Some(started)) = (timings, refresh_started) {
            timings.turn_refresh_agent_roles = Some(started.elapsed());
        }
        per_turn_config
    }

    async fn refresh_agent_roles_for_turn_config(config: &mut Config) -> std::io::Result<()> {
        let cfg: ConfigToml = config
            .config_layer_stack
            .effective_config()
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let mut startup_warnings = Vec::new();
        let agent_roles = codex_agent_roles::load_agent_roles(
            LOCAL_FS.as_ref(),
            &cfg,
            &config.config_layer_stack,
            &config.codex_home,
            &config.cwd,
            &mut startup_warnings,
        )
        .await?;
        config.agent_roles = agent_roles;
        config.startup_warnings.extend(startup_warnings);
        Ok(())
    }

    async fn agent_role_developer_instructions_from_config(
        config: &Config,
        role_name: &str,
    ) -> Option<String> {
        codex_agent_runtime::load_agent_role_layer(config, role_name)
            .await
            .ok()??
            .developer_instructions()
            .map(ToOwned::to_owned)
    }

    pub(crate) fn build_effective_session_config(
        session_configuration: &SessionConfiguration,
    ) -> Config {
        build_effective_session_config_from_session_overlay(
            &session_configuration.original_config_do_not_use,
            EffectiveSessionConfigOverlay {
                session: SessionConfigOverlay {
                    cwd: session_configuration.cwd.clone(),
                    workspace_roots: session_configuration.workspace_roots.clone(),
                    model: session_configuration.collaboration_mode.model().to_string(),
                    model_reasoning_effort: session_configuration
                        .collaboration_mode
                        .reasoning_effort(),
                    model_reasoning_summary: session_configuration.model_reasoning_summary,
                    service_tier: session_configuration.service_tier.clone(),
                    personality: session_configuration.personality,
                    approvals_reviewer: session_configuration.approvals_reviewer,
                    permission_profile_state: session_configuration
                        .permission_profile_state
                        .clone(),
                },
                model: session_configuration.collaboration_mode.model().to_string(),
                approval_policy: session_configuration.approval_policy.clone(),
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn make_turn_context(
        thread_id: ThreadId,
        session_id: SessionId,
        auth_runtime: Option<SharedAuthRuntime>,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        model_provider_factory: &dyn ModelProviderFactory,
        session_telemetry: &SharedSessionTelemetry,
        provider: ModelProviderInfo,
        session_configuration: &SessionConfiguration,
        user_shell: &shell::Shell,
        shell_zsh_path: Option<&PathBuf>,
        main_execve_wrapper_exe: Option<&PathBuf>,
        per_turn_config: Config,
        model_info: ModelInfo,
        available_models: &[ModelPreset],
        network: Option<SharedNetworkProxyRuntime>,
        environments: ResolvedTurnEnvironments,
        cwd: AbsolutePathBuf,
        sub_id: String,
        skills_outcome: Arc<SkillLoadOutcome>,
        goal_tools_supported: bool,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) -> TurnContext {
        let reasoning_effort = session_configuration.collaboration_mode.reasoning_effort();
        let reasoning_summary = session_configuration
            .model_reasoning_summary
            .unwrap_or(model_info.default_reasoning_summary);
        let session_telemetry = session_telemetry.clone().with_model(
            session_configuration.collaboration_mode.model(),
            model_info.slug.as_str(),
        );
        let session_source = session_configuration.session_source.clone();
        let provider_for_context = model_provider_factory.create_model_provider_for_id(
            &per_turn_config.model_provider_id,
            provider,
            provider_auth_manager,
        );
        let prepare_started = timings.as_ref().map(|_| std::time::Instant::now());
        let prepared_model_provider_request =
            tracing::Instrument::instrument(
                prepare_model_provider_request(&provider_for_context),
                model_service::ProviderPhase::request_span(&thread_id.to_string(), &sub_id),
            ).await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), prepare_started) {
            timings.turn_prepare_provider = Some(started.elapsed());
        }
        let provider_capabilities = prepared_model_provider_request.capabilities;
        let session_telemetry_for_context = session_telemetry;
        let tools_started = timings.as_ref().map(|_| std::time::Instant::now());
        let tools_config = ToolsConfig::new(&ToolsConfigParams {
            model_info: &model_info,
            available_models,
            features: &per_turn_config.features,
            provider_capabilities,
            web_search_mode: Some(per_turn_config.web_search_mode.value()),
            web_search_mode_explicitly_configured: per_turn_config
                .web_search_mode_explicitly_configured,
            session_source: session_source.clone(),
            permission_profile: &session_configuration.permission_profile(),
            windows_sandbox_level: session_configuration.windows_sandbox_level,
        })
        .with_unified_exec_shell_mode_for_session(
            user_shell.shell_type.tool_user_shell_type(),
            shell_zsh_path,
            main_execve_wrapper_exe,
        )
        .with_web_search_config(per_turn_config.web_search_config.clone())
        .with_allow_login_shell(per_turn_config.permissions.allow_login_shell)
        .with_environment_mode(ToolEnvironmentMode::from_count(
            environments.turn_environments.len(),
        ))
        .with_spawn_agent_usage_hint(per_turn_config.multi_agent_v2.usage_hint_enabled)
        .with_spawn_agent_usage_hint_text(per_turn_config.multi_agent_v2.usage_hint_text.clone())
        .with_hide_spawn_agent_metadata(per_turn_config.multi_agent_v2.hide_spawn_agent_metadata)
        .with_multi_agent_v2_non_code_mode_only(per_turn_config.multi_agent_v2.non_code_mode_only)
        .with_goal_tools_allowed(goal_tools_supported)
        .with_max_concurrent_threads_per_session(Some(
            per_turn_config
                .multi_agent_v2
                .max_concurrent_threads_per_session,
        ))
        .with_agent_type_description(codex_agent_roles::spawn_tool_spec::build(
            &per_turn_config.agent_roles,
        ))
        .with_agent_tool_patterns(per_turn_config.agent_tool_patterns.clone());
        if let (Some(timings), Some(started)) = (timings, tools_started) {
            timings.turn_tools_config = Some(started.elapsed());
        }

        let mut per_turn_config = per_turn_config;
        per_turn_config.service_tier = per_turn_config
            .service_tier
            .filter(|service_tier| model_info.supports_service_tier(service_tier));
        let per_turn_config = Arc::new(per_turn_config);
        let turn_metadata_state = Arc::new(TurnMetadataState::new(
            session_id.to_string(),
            thread_id.to_string(),
            session_configuration.thread_source,
            sub_id.clone(),
            cwd.clone(),
            &session_configuration.permission_profile(),
            session_configuration.windows_sandbox_level,
            network.is_some(),
        ));
        let (current_date, timezone) = local_time_context();
        let extension_data = Arc::new(codex_extension_api::ExtensionData::new(sub_id.clone()));
        TurnContext {
            session: Weak::new(),
            self_weak: OnceLock::new(),
            sub_id,
            trace_id: current_span_trace_id(),
            realtime_active: false,
            config: per_turn_config.clone(),
            auth_runtime,
            model_info: model_info.clone(),
            session_telemetry: session_telemetry_for_context,
            provider: provider_for_context,
            prepared_model_provider_request,
            reasoning_effort,
            reasoning_summary,
            session_source,
            thread_source: session_configuration.thread_source,
            environments,
            #[allow(deprecated)]
            cwd,
            current_date: Some(current_date),
            timezone: Some(timezone),
            app_server_client_name: session_configuration.app_server_client_name.clone(),
            developer_instructions: session_configuration.developer_instructions.clone(),
            compact_prompt: session_configuration.compact_prompt.clone(),
            user_instructions: session_configuration.user_instructions.combined(),
            collaboration_mode: session_configuration.collaboration_mode.clone(),
            personality: session_configuration.personality,
            approval_policy: session_configuration.approval_policy.clone(),
            permission_profile: session_configuration.permission_profile(),
            network,
            windows_sandbox_level: session_configuration.windows_sandbox_level,
            shell_environment_policy: per_turn_config.permissions.shell_environment_policy.clone(),
            tools_config,
            features: per_turn_config.features.clone(),
            ghost_snapshot: per_turn_config.ghost_snapshot.clone(),
            final_output_json_schema: None,
            codex_self_exe: per_turn_config.codex_self_exe.clone(),
            codex_linux_sandbox_exe: per_turn_config.codex_linux_sandbox_exe.clone(),
            truncation_policy: model_info.truncation_policy.into(),
            dynamic_tools: session_configuration.dynamic_tools.clone(),
            turn_metadata_state,
            extension_data,
            turn_skills: TurnSkillsContext::new(skills_outcome),
            turn_timing_state: Arc::new(TurnTimingState::default()),
            server_model_warning_emitted: AtomicBool::new(false),
            model_verification_emitted: AtomicBool::new(false),
        }
    }

    #[cfg(test)]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    pub(crate) async fn new_turn_with_sub_id(
        &self,
        sub_id: String,
        updates: SessionSettingsUpdate,
    ) -> CodexResult<Arc<TurnContext>> {
        // Mirrors the production handler: the lock only covers the settings
        // mutation; the snapshot build runs unlocked and re-validates the
        // settings revision before publishing.
        let snapshot = {
            let _settings_update_guard = self.settings_update_lock.lock().await;
            self.apply_turn_settings_locked(sub_id, &updates).await?
        };
        self
            .build_turn_from_snapshot(snapshot, updates.final_output_json_schema)
            .await
    }

    /// Locked half of turn start: applies the settings update, records the new
    /// configuration, and runs the config-change side effects. Everything that
    /// only needs a snapshot of the resulting configuration is deferred to
    /// [`Self::build_turn_from_snapshot`], which must be called without holding
    /// `settings_update_lock`.
    pub(super) async fn apply_turn_settings_locked(
        &self,
        sub_id: String,
        updates: &SessionSettingsUpdate,
    ) -> CodexResult<TurnStartSnapshot> {
        let notify_config_contributors = !self.services.extensions.config_contributors().is_empty();
        let update_result: CodexResult<_> = {
            let mut state = self.state.lock().await;
            match state.session_configuration.clone().apply(updates) {
                Ok(next) => {
                    let mut effective_environments = updates
                        .environments
                        .clone()
                        .unwrap_or_else(|| next.environments.clone());
                    if updates.environments.is_none() {
                        Self::overlay_runtime_cwd_on_primary_environment(
                            &mut effective_environments,
                            &next.cwd,
                        );
                    }
                    let turn_environments =
                        self.resolve_turn_environments(&effective_environments)?;
                    let previous_cwd = state.session_configuration.cwd.clone();
                    let previous_permission_profile =
                        state.session_configuration.permission_profile();
                    let next_permission_profile = next.permission_profile();
                    let permission_profile_changed =
                        previous_permission_profile != next_permission_profile;
                    let codex_home = next.codex_home.clone();
                    let session_source = next.session_source.clone();
                    let previous_config = notify_config_contributors.then(|| {
                        Self::build_effective_session_config(&state.session_configuration)
                    });
                    let new_config = notify_config_contributors
                        .then(|| Self::build_effective_session_config(&next));
                    state.session_configuration = next.clone();
                    // The assignment revision is bumped in this same critical
                    // section so a concurrent build can never observe the new
                    // configuration while still reading the old revision.
                    let settings_revision = state.bump_settings_revision();
                    Ok((
                        next,
                        settings_revision,
                        turn_environments,
                        permission_profile_changed,
                        previous_cwd,
                        codex_home,
                        session_source,
                        previous_config,
                        new_config,
                    ))
                }
                Err(err) => Err(CodexErr::InvalidRequest(err.to_string())),
            }
        };

        let (
            session_configuration,
            settings_revision,
            turn_environments,
            permission_profile_changed,
            previous_cwd,
            codex_home,
            session_source,
            previous_config,
            new_config,
        ) = match update_result {
            Ok(update) => update,
            Err(err) => {
                let message = err.to_string();
                self.send_event_raw(Event {
                    id: sub_id.clone(),
                    msg: EventMsg::Error(ErrorEvent {
                        message: message.clone(),
                        codex_error_info: Some(CodexErrorInfo::BadRequest),
                    }),
                })
                .await;
                return Err(CodexErr::InvalidRequest(message));
            }
        };

        self.emit_config_changed_contributors(previous_config.as_ref(), new_config.as_ref());
        self.maybe_refresh_shell_snapshot_for_cwd(
            &previous_cwd,
            &session_configuration.cwd,
            &codex_home,
            &session_source,
        );

        if permission_profile_changed {
            self.refresh_managed_network_proxy_for_current_permission_profile()
                .await;
        }
        // MCP approval/permission state is session-scoped and must follow the
        // committed configuration. Applying it here (under
        // `settings_update_lock`, before the commit revision is published)
        // keeps discarded unlocked builds from mutating shared MCP state.
        self.sync_mcp_policy_to(&session_configuration).await;
        // Commit point: every in-lock side effect for this settings change has
        // completed, so a turn built concurrently can now safely observe it.
        let settings_commit_revision = {
            let mut state = self.state.lock().await;
            state.bump_settings_commit_revision()
        };

        Ok(TurnStartSnapshot {
            sub_id,
            settings_revision,
            settings_commit_revision,
            session_configuration,
            turn_local_environments: updates.environments.clone(),
            turn_environments,
        })
    }

    /// Builds the turn context from a settings snapshot without holding
    /// `settings_update_lock`, then confirms the session configuration still
    /// matches the snapshot before publishing the turn.
    ///
    /// If a concurrent settings mutation landed during the build, the turn is
    /// rebuilt from the authoritative configuration. A bounded number of
    /// unlocked attempts is followed by a locked fallback, so the returned turn
    /// never publishes a superseded snapshot.
    #[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock is held across the snapshot build so the turn context is built from one consistent config")]
    pub(crate) async fn build_turn_from_snapshot(
        &self,
        snapshot: TurnStartSnapshot,
        final_output_json_schema: Option<Option<Value>>,
    ) -> CodexResult<Arc<TurnContext>> {
        const MAX_UNLOCKED_ATTEMPTS: usize = 2;
        let mut snapshot = snapshot;
        for attempt in 0..MAX_UNLOCKED_ATTEMPTS {
            self.unlocked_turn_build_hook().await;
            let turn_context = Box::pin(self.new_turn_from_configuration(
                snapshot.sub_id.clone(),
                snapshot.session_configuration.clone(),
                final_output_json_schema.clone(),
                snapshot.turn_environments.clone(),
                /*timings*/ None,
                TurnContextPurpose::Interactive,
            ))
            .await;
            if self.settings_snapshot_is_current(&snapshot).await {
                // Only the build that is actually published may touch shared
                // MCP policy; a discarded attempt must leave it untouched.
                self.sync_mcp_policy_to(&snapshot.session_configuration).await;
                return Ok(turn_context);
            }
            if attempt + 1 == MAX_UNLOCKED_ATTEMPTS {
                break;
            }
            // Wait out any in-flight commit before snapshotting again; this path
            // is unlocked, so acquiring the lock here cannot deadlock.
            self.await_settings_committed().await;
            snapshot = self
                .current_turn_start_snapshot(
                    snapshot.sub_id.clone(),
                    snapshot.turn_local_environments.clone(),
                    snapshot.turn_environments.clone(),
                )
                .await?;
        }
        // Repeated contention: fall back to building under `settings_update_lock`
        // so no settings-mutation path that honors the commit protocol can land
        // mid-build. This restores the pre-change serial semantics instead of
        // publishing a stale snapshot.
        let _settings_update_guard = self.settings_update_lock.lock().await;
        let snapshot = self
            .current_turn_start_snapshot(
                snapshot.sub_id.clone(),
                snapshot.turn_local_environments.clone(),
                snapshot.turn_environments.clone(),
            )
            .await?;
        let turn_context = self
            .new_turn_from_configuration(
                snapshot.sub_id.clone(),
                snapshot.session_configuration.clone(),
                final_output_json_schema,
                snapshot.turn_environments.clone(),
                /*timings*/ None,
                TurnContextPurpose::Interactive,
            )
            .await;
        self.sync_mcp_policy_to(&snapshot.session_configuration).await;
        Ok(turn_context)
    }

    /// True when no settings mutation landed after the snapshot was taken and
    /// the mutation that produced it has fully committed its side effects.
    async fn settings_snapshot_is_current(&self, snapshot: &TurnStartSnapshot) -> bool {
        let state = self.state.lock().await;
        state.settings_revision == snapshot.settings_revision
            // A mutation in flight has already bumped the assignment revision
            // but not yet published its commit revision; such a state must
            // never be treated as current.
            && state.settings_commit_revision == state.settings_revision
            && state.settings_commit_revision == snapshot.settings_commit_revision
    }

    #[cfg(test)]
    async fn unlocked_turn_build_hook(&self) {
        let hook = self.unlocked_turn_build_hook.lock().await.clone();
        let Some(hook) = hook else {
            return;
        };
        hook.entered.add_permits(1);
        let _ = hook.release.acquire().await;
    }

    #[cfg(not(test))]
    async fn unlocked_turn_build_hook(&self) {}

    /// Applies the session-scoped MCP approval policy and permission profile so
    /// MCP elicitations follow the configuration of the turn being built.
    async fn sync_mcp_policy_to(&self, session_configuration: &SessionConfiguration) {
        #[cfg(test)]
        self.mcp_policy_sync_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mcp_connection_manager = self.services.mcp_connection_manager.read().await;
        mcp_connection_manager.set_approval_policy(&session_configuration.approval_policy);
        mcp_connection_manager.set_permission_profile(session_configuration.permission_profile());
    }

    /// Waits until any in-flight settings mutation has finished its in-lock
    /// side effects.
    ///
    /// Settings mutations hold `settings_update_lock` for the whole commit, so
    /// acquiring and immediately releasing it guarantees the commit revision has
    /// caught up with the assignment revision.
    async fn await_settings_committed(&self) {
        drop(self.settings_update_lock.lock().await);
    }

    /// Reads the authoritative configuration for a retry after a concurrent
    /// settings mutation, preserving the turn-local environment override.
    ///
    /// `fallback_environments` is the environment set resolved for the original
    /// snapshot. If a concurrent settings change makes the refreshed environment
    /// selections unresolvable, the turn keeps the already-resolved set instead
    /// of failing: a turn whose environments resolved once should not fail
    /// merely because another settings mutation raced it.
    async fn current_turn_start_snapshot(
        &self,
        sub_id: String,
        turn_local_environments: Option<Vec<TurnEnvironmentSelection>>,
        fallback_environments: ResolvedTurnEnvironments,
    ) -> CodexResult<TurnStartSnapshot> {
        let (
            settings_revision,
            settings_commit_revision,
            session_configuration,
            effective_environments,
        ) = {
            let state = self.state.lock().await;
            let session_configuration = state.session_configuration.clone();
            let mut effective_environments = turn_local_environments
                .clone()
                .unwrap_or_else(|| session_configuration.environments.clone());
            if turn_local_environments.is_none() {
                Self::overlay_runtime_cwd_on_primary_environment(
                    &mut effective_environments,
                    &session_configuration.cwd,
                );
            }
            (
                state.settings_revision,
                state.settings_commit_revision,
                session_configuration,
                effective_environments,
            )
        };
        let turn_environments = match self.resolve_turn_environments(&effective_environments) {
            Ok(turn_environments) => turn_environments,
            Err(err) => {
                warn!(
                    "keeping the original turn environments after a concurrent settings \
                     change made the refreshed selection unresolvable: {err}"
                );
                fallback_environments
            }
        };
        Ok(TurnStartSnapshot {
            sub_id,
            settings_revision,
            settings_commit_revision,
            session_configuration,
            turn_local_environments,
            turn_environments,
        })
    }

    pub(crate) fn resolve_turn_environments(
        &self,
        environments: &[TurnEnvironmentSelection],
    ) -> CodexResult<ResolvedTurnEnvironments> {
        crate::environment_selection::resolve_environment_selections(
            self.services.environment_manager.as_ref(),
            environments,
        )
    }

    pub(crate) async fn new_turn_from_configuration(
        &self,
        sub_id: String,
        mut session_configuration: SessionConfiguration,
        final_output_json_schema: Option<Option<Value>>,
        turn_environments: ResolvedTurnEnvironments,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
        // The throwaway reconstruction context built while restoring a
        // resumed/forked thread passes `Reconstruction`: it is consumed solely
        // for `truncation_policy` and the recorded model slug (plus `sub_id` for
        // events), so the cold skill scan, the `load_agent_roles` refresh, the
        // `list_models` catalog and the plugin agent-role merge — all of which
        // only feed values this context never reads — are skipped. Real turns
        // and the startup prewarm always pass `Interactive`.
        purpose: TurnContextPurpose,
    ) -> Arc<TurnContext> {
        let interactive = purpose == TurnContextPurpose::Interactive;
        let primary_turn_environment = turn_environments.primary();
        let cwd = primary_turn_environment
            .map(|turn_environment| turn_environment.cwd.clone())
            .unwrap_or_else(|| session_configuration.cwd.clone());
        let config_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut per_turn_config = if interactive {
            Box::pin(Self::build_fresh_per_turn_config(
                &session_configuration,
                cwd.clone(),
                timings.as_deref_mut(),
            ))
            .await
        } else {
            // Reconstruction skips the `load_agent_roles` scan; the base
            // config's agent roles are left in place and never read.
            Self::build_per_turn_config(&session_configuration, cwd.clone())
        };
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), config_started) {
            timings.turn_build_config = Some(started.elapsed());
        }
        let current_agent_role = session_configuration
            .root_agent_metadata
            .as_ref()
            .and_then(|metadata| metadata.agent_role.clone())
            .or_else(|| session_configuration.session_source.get_agent_role());
        let model_info_started = timings.as_ref().map(|_| std::time::Instant::now());
        let model_info = self
            .services
            .model_service
            .get_model_info(session_configuration.collaboration_mode.model())
            .await
            .unwrap_or_else(|err| {
                panic!(
                    "failed to resolve turn model info for {}: {err}",
                    session_configuration.collaboration_mode.model()
                )
            });
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), model_info_started) {
            timings.turn_model_info = Some(started.elapsed());
        }
        // Reconstruction discards `available_models` (only read by `ToolsConfig`),
        // the merged agent roles and the derived developer instructions, so skip
        // all three. Real turns keep the full path unchanged.
        let available_models = if interactive {
            let list_models_started = timings.as_ref().map(|_| std::time::Instant::now());
            let available_models = self
                .services
                .model_service
                .list_models(ListModelsRequest {
                    include_hidden: true,
                    refresh: ModelCatalogRefresh::Offline,
                })
                .await
                .unwrap_or_default();
            if let (Some(timings), Some(started)) = (timings.as_deref_mut(), list_models_started) {
                timings.turn_list_models = Some(started.elapsed());
            }
            let merge_started = timings.as_ref().map(|_| std::time::Instant::now());
            crate::session::merge_plugin_agent_roles_for_config(
                self.services.plugins_manager.as_ref(),
                &per_turn_config.plugins_config_input(),
                &mut per_turn_config.agent_roles,
                &mut per_turn_config.startup_warnings,
            )
            .await;
            if let (Some(timings), Some(started)) = (timings.as_deref_mut(), merge_started) {
                timings.turn_merge_agent_roles = Some(started.elapsed());
            }
            if let Some(current_agent_role) = current_agent_role.as_deref() {
                let role_started = timings.as_ref().map(|_| std::time::Instant::now());
                session_configuration.developer_instructions =
                    Self::agent_role_developer_instructions_from_config(
                        &per_turn_config,
                        current_agent_role,
                    )
                    .await;
                if let (Some(timings), Some(started)) = (timings.as_deref_mut(), role_started) {
                    timings.turn_role_instructions = Some(started.elapsed());
                }
            }
            available_models
        } else {
            Vec::new()
        };
        let skills_started = timings.as_ref().map(|_| std::time::Instant::now());
        let effective_skill_roots = self
            .services
            .plugins_manager
            .effective_skill_roots_for_config(&per_turn_config.plugins_config_input())
            .await;
        let skills_input =
            crate::build_skill_service_input_from_config(&per_turn_config, effective_skill_roots);
        let fs = primary_turn_environment
            .map(|turn_environment| turn_environment.environment.get_filesystem());
        // Remote environments register no `SkillsWatcher` paths
        // (`thread_skill_watch_paths` returns empty for them), so a remote
        // `SKILL.md` edit would otherwise stay invisible until the skill config
        // changes. Keep the previous per-turn clear for that case; local
        // app-server threads rely on the watcher and the admission-time version
        // gate instead.
        if skill_cache_needs_per_turn_clear(primary_turn_environment) {
            self.services.skill_service.clear_cache();
        }
        let skills_outcome = if interactive {
            Arc::new(
                self.services
                    .skill_service
                    .skills_for_config(&skills_input, fs)
                    .await,
            )
        } else {
            Arc::new(SkillLoadOutcome::default())
        };
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), skills_started) {
            timings.turn_skills = Some(started.elapsed());
        }
        let goal_tools_supported = !per_turn_config.ephemeral && self.state_db().is_some();
        let make_context_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut turn_context: TurnContext = Self::make_turn_context(
            self.thread_id(),
            self.session_id(),
            Some(Arc::clone(&self.services.auth_runtime)),
            self.services.provider_auth_manager.clone(),
            self.services.model_provider_factory.as_ref(),
            &self.services.session_telemetry,
            session_configuration.provider.clone(),
            &session_configuration,
            self.services.user_shell.as_ref(),
            self.services.shell_zsh_path.as_ref(),
            self.services.main_execve_wrapper_exe.as_ref(),
            per_turn_config,
            model_info,
            &available_models,
            self.services
                .network_proxy
                .as_ref()
                .and_then(|started_proxy| {
                    Self::managed_network_proxy_active_for_permission_profile(
                        &session_configuration.permission_profile(),
                    )
                    .then(|| started_proxy.proxy())
                }),
            turn_environments,
            cwd,
            sub_id,
            skills_outcome,
            goal_tools_supported,
            timings.as_deref_mut(),
        )
        .await;
        if let (Some(timings), Some(started)) = (timings, make_context_started) {
            timings.turn_make_context = Some(started.elapsed());
        }
        turn_context.session = self.self_weak.get().cloned().unwrap_or_default();
        turn_context.realtime_active = self.conversation.running_state().await.is_some();

        if let Some(final_schema) = final_output_json_schema {
            turn_context.final_output_json_schema = final_schema;
        }
        let turn_context = Arc::new(turn_context);
        let _ = turn_context.self_weak.set(Arc::downgrade(&turn_context));
        turn_context.turn_metadata_state.spawn_git_enrichment_task();
        turn_context
    }

    pub(crate) async fn maybe_emit_unknown_model_warning_for_turn(&self, tc: &TurnContext) {
        if tc.model_info.used_fallback_model_metadata {
            self.send_event(
                tc,
                EventMsg::Warning(WarningEvent {
                    message: format!(
                        "Model metadata for `{}` not found. Defaulting to fallback metadata; this can degrade performance and cause issues.",
                        tc.model_info.slug
                    ),
                }),
            )
            .await;
        }
    }

    pub(crate) async fn new_default_turn(&self) -> Arc<TurnContext> {
        self.new_default_turn_with_sub_id(self.next_internal_sub_id())
            .await
    }

    pub(crate) async fn new_default_turn_with_sub_id(&self, sub_id: String) -> Arc<TurnContext> {
        self.new_default_turn_with_sub_id_timed(sub_id, None, TurnContextPurpose::Interactive)
            .await
    }

    /// Split out so the spawn path can pass timings without changing the
    /// signature every other caller uses.
    ///
    /// `purpose` is forwarded to [`Self::new_turn_from_configuration`]; the
    /// resume/fork reconstruction turn passes [`TurnContextPurpose::Reconstruction`]
    /// because its skill outcome, agent roles and derived tool spec are never
    /// read.
    pub(crate) async fn new_default_turn_with_sub_id_timed(
        &self,
        sub_id: String,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
        purpose: TurnContextPurpose,
    ) -> Arc<TurnContext> {
        let session_configuration = {
            let state = self.state.lock().await;
            state.session_configuration.clone()
        };
        let mut effective_environments = session_configuration.environments.clone();
        Self::overlay_runtime_cwd_on_primary_environment(
            &mut effective_environments,
            &session_configuration.cwd,
        );
        let env_started = timings.as_ref().map(|_| std::time::Instant::now());
        let turn_environments = match self.resolve_turn_environments(&effective_environments) {
            Ok(turn_environments) => turn_environments,
            Err(err) => {
                warn!("failed to resolve stored session environments: {err}");
                ResolvedTurnEnvironments::default()
            }
        };
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), env_started) {
            timings.turn_resolve_environments = Some(started.elapsed());
        }
        // Compact/rollback/goal-continuation/prewarm/tasks build turns here
        // rather than through turn start, so MCP policy is synced for them too.
        let mcp_started = timings.as_ref().map(|_| std::time::Instant::now());
        self.sync_mcp_policy_to(&session_configuration).await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), mcp_started) {
            timings.turn_sync_mcp_policy = Some(started.elapsed());
        }

        Box::pin(self.new_turn_from_configuration(
            sub_id,
            session_configuration,
            /*final_output_json_schema*/ None,
            turn_environments,
            timings,
            purpose,
        ))
        .await
    }

    fn overlay_runtime_cwd_on_primary_environment(
        environments: &mut [TurnEnvironmentSelection],
        runtime_cwd: &AbsolutePathBuf,
    ) {
        if let Some(turn_environment) = environments.first_mut()
            && turn_environment.cwd != *runtime_cwd
        {
            turn_environment.cwd = runtime_cwd.clone();
        }
    }
}

/// Resolve the reasoning effort a turn actually sends.
///
/// A model that does not advertise reasoning-summary support must not receive
/// an effort or summary, so this gates both on that capability bit.
fn effective_reasoning_effort(
    model_info: &ModelInfo,
    reasoning_effort: Option<ReasoningEffortConfig>,
) -> Option<ReasoningEffortConfig> {
    if model_info.supports_reasoning_summaries {
        reasoning_effort.or(model_info.default_reasoning_level)
    } else {
        None
    }
}

#[cfg(test)]
mod skill_cache_freshness_tests {
    use super::TurnEnvironment;
    use super::skill_cache_needs_per_turn_clear;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use std::sync::Arc;

    fn turn_environment(remote_url: Option<String>) -> TurnEnvironment {
        let environment = codex_exec_server::Environment::create_for_tests(remote_url)
            .expect("test environment");
        TurnEnvironment {
            environment_id: "test".to_string(),
            environment: Arc::new(environment),
            cwd: AbsolutePathBuf::from_absolute_path_checked(std::env::temp_dir())
                .expect("absolute cwd"),
            shell: None,
        }
    }

    #[tokio::test]
    async fn local_environment_relies_on_watcher_and_version_gate() {
        let environment = turn_environment(/*remote_url*/ None);
        assert!(
            !skill_cache_needs_per_turn_clear(Some(&environment)),
            "a local app-server thread must keep the cache instead of clearing per turn"
        );
        assert!(!skill_cache_needs_per_turn_clear(None));
    }

    #[tokio::test]
    async fn remote_environment_keeps_per_turn_clear() {
        let environment = turn_environment(Some("ws://127.0.0.1:8765".to_string()));
        assert!(
            skill_cache_needs_per_turn_clear(Some(&environment)),
            "remote environments register no watcher paths and must keep the per-turn clear"
        );
    }
}

#[cfg(test)]
mod reasoning_effort_tests {
    use model_service::test_support::configured_fallback_models_for_tests;
    use model_service_api::DEEPSEEK_PROVIDER_ID;
    use model_service_api::ModelMetadataOverride;
    use model_service_api::TRAEX_PROVIDER_ID;
    use protocol::openai_models::ReasoningEffort;

    use super::effective_reasoning_effort;

    /// `TurnContext::effective_reasoning_effort` returns `None` unless the
    /// model advertises reasoning-summary support. On a cold cache the first
    /// turn's `model_info` comes from the configured fallback catalog, so that
    /// fallback must carry the same capability bits as the remote catalog or
    /// the user's `model_reasoning_effort` is silently dropped.
    #[test]
    fn cold_cache_fallback_keeps_configured_reasoning_effort() {
        for provider_id in [TRAEX_PROVIDER_ID, DEEPSEEK_PROVIDER_ID] {
            let overrides = vec![ModelMetadataOverride {
                model: "configured-model".to_string(),
                provider: Some(provider_id.to_string()),
                context_window: None,
                max_context_window: None,
                auto_compact_token_limit: None,
                auto_compact_byte_limit: None,
                max_request_bytes: None,
            }];
            let fallback = configured_fallback_models_for_tests(provider_id, &overrides);
            let model_info = fallback.first().expect("configured fallback model");

            let effective = effective_reasoning_effort(model_info, Some(ReasoningEffort::Low));

            assert_eq!(
                effective,
                Some(ReasoningEffort::Low),
                "{provider_id}: first turn must keep the configured reasoning effort"
            );
        }
    }
}
