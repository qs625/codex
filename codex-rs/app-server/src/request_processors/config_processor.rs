use std::collections::BTreeMap;
use std::sync::Arc;

use crate::config_manager::ConfigManager;
use crate::config_manager_service::ConfigManagerError;
use crate::error_code::internal_error;
use crate::error_code::invalid_request;
use crate::outgoing_message::ConnectionRequestId;
use crate::outgoing_message::OutgoingMessageSender;
use app_server_protocol::ClientResponsePayload;
use app_server_protocol::ConfigBatchWriteParams;
use app_server_protocol::ConfigReadParams;
use app_server_protocol::ConfigReadResponse;
use app_server_protocol::ConfigRequirements;
use app_server_protocol::ConfigRequirementsReadResponse;
use app_server_protocol::ConfigValueWriteParams;
use app_server_protocol::ConfigWriteErrorCode;
use app_server_protocol::ConfigWriteResponse;
use app_server_protocol::ConfiguredHookHandler;
use app_server_protocol::ConfiguredHookMatcherGroup;
use app_server_protocol::ExperimentalFeatureEnablementSetParams;
use app_server_protocol::ExperimentalFeatureEnablementSetResponse;
use app_server_protocol::JSONRPCErrorError;
use app_server_protocol::ManagedHooksRequirements;
use app_server_protocol::ModelProviderCapabilitiesReadResponse;
use app_server_protocol::NetworkDomainPermission;
use app_server_protocol::NetworkRequirements;
use app_server_protocol::NetworkUnixSocketPermission;
use app_server_protocol::SandboxMode;
use config_types::HookEventsToml;
use config_types::HookHandlerConfig as CoreHookHandlerConfig;
use config_types::ManagedHooksRequirementsToml;
use config_types::MatcherGroup as CoreMatcherGroup;
use config_types::ResidencyRequirement as CoreResidencyRequirement;
use features::canonical_feature_for_key;
use features::feature_for_key;
use login::AuthManager;
use config_service::ConfigRequirementsToml;
use config_service::NetworkDomainPermissionToml;
use config_service::NetworkDomainPermissionsToml;
use config_service::NetworkRequirementsToml;
use config_service::NetworkUnixSocketPermissionToml;
use config_service::NetworkUnixSocketPermissionsToml;
use config_service::SandboxModeRequirement as CoreSandboxModeRequirement;
use futures::future::BoxFuture;
use model_service::create_model_provider_for_id;
use protocol::config_types::WebSearchMode;
use serde_json::json;
use skill_service_api::SharedSkillServiceApi;
use std::path::PathBuf;
use thread_service::ThreadService;

mod workspace;

const SUPPORTED_EXPERIMENTAL_FEATURE_ENABLEMENT: &[&str] = &[
    "apps",
    "memories",
    "mentions_v2",
    "tool_search",
    "tool_call_mcp_elicitation",
];

pub(crate) trait ConfigReloadRuntime: Send + Sync {
    fn config_workspace_context(
        &self,
        thread_id: String,
    ) -> BoxFuture<'_, Result<app_server_protocol::ConfigWorkspaceContext, JSONRPCErrorError>>;

    /// Live per-provider model catalog, keyed by provider id. Mirrors
    /// `model/list` (`supported_models`): visible presets only, read from the
    /// provider-scoped cache without blocking on an uncached network fetch.
    fn workspace_provider_catalog<'a>(
        &'a self,
        _config: &'a thread_service::config::Config,
    ) -> BoxFuture<'a, BTreeMap<String, Vec<app_server_protocol::Model>>> {
        Box::pin(async { BTreeMap::new() })
    }

    fn refresh_live_threads_runtime_config(
        &self,
        next_config: thread_service::config::Config,
    ) -> BoxFuture<'_, ()>;

    fn queue_best_effort_mcp_refresh_for_current_config<'a>(
        &'a self,
        config_manager: &'a ConfigManager,
    ) -> BoxFuture<'a, ()>;
}

impl ConfigReloadRuntime for ThreadService {
    fn config_workspace_context(
        &self,
        thread_id: String,
    ) -> BoxFuture<'_, Result<app_server_protocol::ConfigWorkspaceContext, JSONRPCErrorError>> {
        Box::pin(workspace::thread_context(self, thread_id))
    }

    fn workspace_provider_catalog<'a>(
        &'a self,
        config: &'a thread_service::config::Config,
    ) -> BoxFuture<'a, BTreeMap<String, Vec<app_server_protocol::Model>>> {
        Box::pin(async move {
            let mut catalog: BTreeMap<String, Vec<app_server_protocol::Model>> = BTreeMap::new();
            // `Offline` serves the existing provider-scoped cache (fresh or
            // stale) and never starts a network refresh on the config read
            // path; cache changes reach the UI through `model/list` + the
            // silent snapshot re-read.
            for model in crate::models::supported_models_with_refresh(
                self,
                config,
                /*include_hidden*/ false,
                model_service_api::ModelCatalogRefresh::Offline,
            )
            .await
            {
                if let Some(provider) = model.model_provider.clone() {
                    catalog.entry(provider).or_default().push(model);
                }
            }
            catalog
        })
    }

    fn refresh_live_threads_runtime_config(
        &self,
        next_config: thread_service::config::Config,
    ) -> BoxFuture<'_, ()> {
        Box::pin(ThreadService::refresh_live_threads_runtime_config(
            self,
            next_config,
        ))
    }

    fn queue_best_effort_mcp_refresh_for_current_config<'a>(
        &'a self,
        config_manager: &'a ConfigManager,
    ) -> BoxFuture<'a, ()> {
        Box::pin(crate::mcp_refresh::queue_best_effort_refresh(
            self,
            config_manager,
        ))
    }
}

#[derive(Clone)]
pub(crate) struct ConfigRequestProcessor {
    outgoing: Arc<OutgoingMessageSender>,
    config_manager: ConfigManager,
    auth_manager: Arc<AuthManager>,
    reload_runtime: Arc<dyn ConfigReloadRuntime>,
    skill_service: SharedSkillServiceApi,
}

impl ConfigRequestProcessor {
    pub(crate) fn new(
        outgoing: Arc<OutgoingMessageSender>,
        config_manager: ConfigManager,
        auth_manager: Arc<AuthManager>,
        thread_service: Arc<ThreadService>,
        skill_service: SharedSkillServiceApi,
    ) -> Self {
        let reload_runtime: Arc<dyn ConfigReloadRuntime> = thread_service;
        Self {
            outgoing,
            config_manager,
            auth_manager,
            reload_runtime,
            skill_service,
        }
    }

    pub(crate) async fn read(
        &self,
        params: ConfigReadParams,
    ) -> Result<ConfigReadResponse, JSONRPCErrorError> {
        let fallback_cwd = params.cwd.as_ref().map(PathBuf::from);
        let mut response = self.config_manager.read(params).await.map_err(map_error)?;
        let config = self.load_latest_config(fallback_cwd).await?;
        for feature_key in SUPPORTED_EXPERIMENTAL_FEATURE_ENABLEMENT {
            let Some(feature) = feature_for_key(feature_key) else {
                continue;
            };
            let features = response
                .config
                .additional
                .entry("features".to_string())
                .or_insert_with(|| json!({}));
            if !features.is_object() {
                *features = json!({});
            }
            if let Some(features) = features.as_object_mut() {
                features.insert(
                    (*feature_key).to_string(),
                    json!(config.features.enabled(feature)),
                );
            }
        }
        Ok(response)
    }

    pub(crate) async fn config_requirements_read(
        &self,
    ) -> Result<ConfigRequirementsReadResponse, JSONRPCErrorError> {
        let requirements = self
            .config_manager
            .read_requirements()
            .await
            .map_err(map_error)?
            .map(map_requirements_toml_to_api);

        Ok(ConfigRequirementsReadResponse { requirements })
    }

    pub(crate) async fn value_write(
        &self,
        params: ConfigValueWriteParams,
    ) -> Result<ClientResponsePayload, JSONRPCErrorError> {
        self.handle_config_mutation_result(self.write_value(params).await)
            .await
            .map(ClientResponsePayload::ConfigValueWrite)
    }

    pub(crate) async fn batch_write(
        &self,
        params: ConfigBatchWriteParams,
    ) -> Result<ClientResponsePayload, JSONRPCErrorError> {
        self.handle_config_mutation_result(self.batch_write_inner(params).await)
            .await
            .map(ClientResponsePayload::ConfigBatchWrite)
    }

    pub(crate) async fn experimental_feature_enablement_set(
        &self,
        request_id: ConnectionRequestId,
        params: ExperimentalFeatureEnablementSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let response = self
            .handle_config_mutation_result(self.set_experimental_feature_enablement(params).await)
            .await?;
        self.outgoing
            .send_response_as(
                request_id,
                ClientResponsePayload::ExperimentalFeatureEnablementSet(response),
            )
            .await;
        Ok(None)
    }

    pub(crate) async fn model_provider_capabilities_read(
        &self,
    ) -> Result<ModelProviderCapabilitiesReadResponse, JSONRPCErrorError> {
        let config = self.load_latest_config(/*fallback_cwd*/ None).await?;
        let provider = create_model_provider_for_id(
            &config.model_provider_id,
            config.model_provider,
            Some(Arc::clone(&self.auth_manager)),
        );
        let capabilities = match provider.request_setup().await {
            Ok(setup) => provider.capabilities_for_request_setup(&setup),
            Err(err) => {
                tracing::debug!(
                    error = %err,
                    "provider request setup could not be resolved for capability read"
                );
                provider.capabilities()
            }
        };
        Ok(ModelProviderCapabilitiesReadResponse {
            namespace_tools: capabilities.namespace_tools,
            image_generation: capabilities.image_generation,
            web_search: capabilities.hosted_web_search.is_available()
                && capabilities.web_search_content.is_enabled(),
        })
    }

    pub(crate) fn handle_config_mutation(&self) {
        self.skill_service.clear_cache();
    }

    async fn handle_config_mutation_result<T>(
        &self,
        result: std::result::Result<T, JSONRPCErrorError>,
    ) -> Result<T, JSONRPCErrorError> {
        let response = result?;
        self.handle_config_mutation();
        Ok(response)
    }

    async fn load_latest_config(
        &self,
        fallback_cwd: Option<PathBuf>,
    ) -> Result<thread_service::config::Config, JSONRPCErrorError> {
        self.config_manager
            .load_latest_config(fallback_cwd)
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to resolve feature override precedence: {err}"
                ))
            })
    }

    async fn write_value(
        &self,
        params: ConfigValueWriteParams,
    ) -> Result<ConfigWriteResponse, JSONRPCErrorError> {
        let response = self
            .config_manager
            .write_value(params)
            .await
            .map_err(map_error)?;
        Ok(response)
    }

    async fn batch_write_inner(
        &self,
        params: ConfigBatchWriteParams,
    ) -> Result<ConfigWriteResponse, JSONRPCErrorError> {
        let reload_user_config = params.reload_user_config;
        let response = self
            .config_manager
            .batch_write(params)
            .await
            .map_err(map_error)?;
        if reload_user_config {
            self.reload_user_config().await;
        }
        Ok(response)
    }

    async fn set_experimental_feature_enablement(
        &self,
        params: ExperimentalFeatureEnablementSetParams,
    ) -> Result<ExperimentalFeatureEnablementSetResponse, JSONRPCErrorError> {
        let ExperimentalFeatureEnablementSetParams { enablement } = params;
        for key in enablement.keys() {
            if features::REMOVED_FEATURE_KEYS.contains(&key.as_str()) {
                // Removed feature key: still accepted (and echoed back) so
                // older clients keep working, but it resolves to no feature.
                continue;
            }
            if canonical_feature_for_key(key).is_some() {
                if SUPPORTED_EXPERIMENTAL_FEATURE_ENABLEMENT.contains(&key.as_str()) {
                    continue;
                }

                return Err(invalid_request(format!(
                    "unsupported feature enablement `{key}`: currently supported features are {}",
                    SUPPORTED_EXPERIMENTAL_FEATURE_ENABLEMENT.join(", ")
                )));
            }

            let message = if let Some(feature) = feature_for_key(key) {
                format!(
                    "invalid feature enablement `{key}`: use canonical feature key `{}`",
                    feature.key()
                )
            } else {
                format!("invalid feature enablement `{key}`")
            };
            return Err(invalid_request(message));
        }

        if enablement.is_empty() {
            return Ok(ExperimentalFeatureEnablementSetResponse { enablement });
        }

        self.config_manager
            .extend_runtime_feature_enablement(
                enablement
                    .iter()
                    .map(|(name, enabled)| (name.clone(), *enabled)),
            )
            .map_err(|_| internal_error("failed to update feature enablement"))?;

        self.load_latest_config(/*fallback_cwd*/ None).await?;
        self.reload_user_config().await;

        Ok(ExperimentalFeatureEnablementSetResponse { enablement })
    }

    async fn reload_user_config(&self) {
        let next_config = match self.load_latest_config(/*fallback_cwd*/ None).await {
            Ok(config) => config,
            Err(err) => {
                tracing::warn!(
                    "failed to rebuild user config for runtime refresh: {}",
                    err.message
                );
                return;
            }
        };
        self.reload_runtime
            .refresh_live_threads_runtime_config(next_config)
            .await;
        self.reload_runtime
            .queue_best_effort_mcp_refresh_for_current_config(&self.config_manager)
            .await;
    }

}

fn map_requirements_toml_to_api(requirements: ConfigRequirementsToml) -> ConfigRequirements {
    ConfigRequirements {
        allowed_approval_policies: map_optional_vec(
            requirements.allowed_approval_policies,
            app_server_protocol::AskForApproval::from,
        ),
        allowed_approvals_reviewers: map_optional_vec(
            requirements.allowed_approvals_reviewers,
            app_server_protocol::ApprovalsReviewer::from,
        ),
        allowed_sandbox_modes: filter_map_optional_vec(
            requirements.allowed_sandbox_modes,
            map_sandbox_mode_requirement_to_api,
        ),
        allowed_web_search_modes: requirements
            .allowed_web_search_modes
            .map(map_allowed_web_search_modes),
        allow_managed_hooks_only: requirements.allow_managed_hooks_only,
        feature_requirements: requirements
            .feature_requirements
            .map(|requirements| requirements.entries),
        hooks: requirements.hooks.map(map_hooks_requirements_to_api),
        enforce_residency: requirements
            .enforce_residency
            .map(map_residency_requirement_to_api),
        network: requirements.network.map(map_network_requirements_to_api),
    }
}

fn map_optional_vec<T, U>(items: Option<Vec<T>>, map_item: impl FnMut(T) -> U) -> Option<Vec<U>> {
    items.map(|items| items.into_iter().map(map_item).collect())
}

fn filter_map_optional_vec<T, U>(
    items: Option<Vec<T>>,
    map_item: impl FnMut(T) -> Option<U>,
) -> Option<Vec<U>> {
    items.map(|items| items.into_iter().filter_map(map_item).collect())
}

fn map_allowed_web_search_modes(
    modes: Vec<config_service::WebSearchModeRequirement>,
) -> Vec<WebSearchMode> {
    let mut normalized = modes.into_iter().map(Into::into).collect::<Vec<_>>();
    if !normalized.contains(&WebSearchMode::Disabled) {
        normalized.push(WebSearchMode::Disabled);
    }
    normalized
}

fn map_hooks_requirements_to_api(hooks: ManagedHooksRequirementsToml) -> ManagedHooksRequirements {
    let ManagedHooksRequirementsToml {
        managed_dir,
        windows_managed_dir,
        hooks,
    } = hooks;
    let HookEventsToml {
        pre_tool_use,
        permission_request,
        post_tool_use,
        pre_compact,
        post_compact,
        session_start,
        user_prompt_submit,
        stop,
    } = hooks;

    ManagedHooksRequirements {
        managed_dir,
        windows_managed_dir,
        pre_tool_use: map_hook_matcher_groups_to_api(pre_tool_use),
        permission_request: map_hook_matcher_groups_to_api(permission_request),
        post_tool_use: map_hook_matcher_groups_to_api(post_tool_use),
        pre_compact: map_hook_matcher_groups_to_api(pre_compact),
        post_compact: map_hook_matcher_groups_to_api(post_compact),
        session_start: map_hook_matcher_groups_to_api(session_start),
        user_prompt_submit: map_hook_matcher_groups_to_api(user_prompt_submit),
        stop: map_hook_matcher_groups_to_api(stop),
    }
}

fn map_hook_matcher_groups_to_api(
    groups: Vec<CoreMatcherGroup>,
) -> Vec<ConfiguredHookMatcherGroup> {
    groups
        .into_iter()
        .map(map_hook_matcher_group_to_api)
        .collect()
}

fn map_hook_matcher_group_to_api(group: CoreMatcherGroup) -> ConfiguredHookMatcherGroup {
    ConfiguredHookMatcherGroup {
        matcher: group.matcher,
        hooks: group
            .hooks
            .into_iter()
            .map(map_hook_handler_to_api)
            .collect(),
    }
}

fn map_hook_handler_to_api(handler: CoreHookHandlerConfig) -> ConfiguredHookHandler {
    match handler {
        CoreHookHandlerConfig::Command {
            command,
            command_windows,
            timeout_sec,
            r#async,
            status_message,
        } => ConfiguredHookHandler::Command {
            command,
            command_windows,
            timeout_sec,
            r#async,
            status_message,
        },
        CoreHookHandlerConfig::Prompt {} => ConfiguredHookHandler::Prompt {},
        CoreHookHandlerConfig::Agent {} => ConfiguredHookHandler::Agent {},
    }
}

fn map_sandbox_mode_requirement_to_api(mode: CoreSandboxModeRequirement) -> Option<SandboxMode> {
    match mode {
        CoreSandboxModeRequirement::ReadOnly => Some(SandboxMode::ReadOnly),
        CoreSandboxModeRequirement::WorkspaceWrite => Some(SandboxMode::WorkspaceWrite),
        CoreSandboxModeRequirement::DangerFullAccess => Some(SandboxMode::DangerFullAccess),
        CoreSandboxModeRequirement::ExternalSandbox => None,
    }
}

fn map_residency_requirement_to_api(
    residency: CoreResidencyRequirement,
) -> app_server_protocol::ResidencyRequirement {
    match residency {
        CoreResidencyRequirement::Us => app_server_protocol::ResidencyRequirement::Us,
    }
}

fn map_network_requirements_to_api(network: NetworkRequirementsToml) -> NetworkRequirements {
    let allowed_domains = network
        .domains
        .as_ref()
        .and_then(NetworkDomainPermissionsToml::allowed_domains);
    let denied_domains = network
        .domains
        .as_ref()
        .and_then(NetworkDomainPermissionsToml::denied_domains);
    let allow_unix_sockets = network
        .unix_sockets
        .as_ref()
        .map(NetworkUnixSocketPermissionsToml::allow_unix_sockets)
        .filter(|entries| !entries.is_empty());

    NetworkRequirements {
        enabled: network.enabled,
        http_port: network.http_port,
        socks_port: network.socks_port,
        allow_upstream_proxy: network.allow_upstream_proxy,
        dangerously_allow_non_loopback_proxy: network.dangerously_allow_non_loopback_proxy,
        dangerously_allow_all_unix_sockets: network.dangerously_allow_all_unix_sockets,
        domains: network.domains.map(map_network_domain_permissions_to_api),
        managed_allowed_domains_only: network.managed_allowed_domains_only,
        allowed_domains,
        denied_domains,
        unix_sockets: network
            .unix_sockets
            .map(map_network_unix_socket_permissions_to_api),
        allow_unix_sockets,
        allow_local_binding: network.allow_local_binding,
    }
}

fn map_network_domain_permissions_to_api(
    domains: NetworkDomainPermissionsToml,
) -> BTreeMap<String, NetworkDomainPermission> {
    domains
        .entries
        .into_iter()
        .map(|(pattern, permission)| (pattern, map_network_domain_permission_to_api(permission)))
        .collect()
}

fn map_network_domain_permission_to_api(
    permission: NetworkDomainPermissionToml,
) -> NetworkDomainPermission {
    match permission {
        NetworkDomainPermissionToml::Allow => NetworkDomainPermission::Allow,
        NetworkDomainPermissionToml::Deny => NetworkDomainPermission::Deny,
    }
}

fn map_network_unix_socket_permissions_to_api(
    unix_sockets: NetworkUnixSocketPermissionsToml,
) -> BTreeMap<String, NetworkUnixSocketPermission> {
    unix_sockets
        .entries
        .into_iter()
        .map(|(path, permission)| (path, map_network_unix_socket_permission_to_api(permission)))
        .collect()
}

fn map_network_unix_socket_permission_to_api(
    permission: NetworkUnixSocketPermissionToml,
) -> NetworkUnixSocketPermission {
    match permission {
        NetworkUnixSocketPermissionToml::Allow => NetworkUnixSocketPermission::Allow,
        NetworkUnixSocketPermissionToml::None => NetworkUnixSocketPermission::None,
    }
}

fn map_error(err: ConfigManagerError) -> JSONRPCErrorError {
    if let Some(code) = err.write_error_code() {
        return config_write_error(code, err.to_string());
    }

    internal_error(err.to_string())
}

fn config_write_error(code: ConfigWriteErrorCode, message: impl Into<String>) -> JSONRPCErrorError {
    let mut error = invalid_request(message);
    error.data = Some(json!({
        "config_write_error_code": code,
    }));
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use analytics::AnalyticsEventsClient;
    use app_server_protocol::ConfigEdit;
    use app_server_protocol::MergeStrategy;
    use app_server_protocol::NetworkDomainPermission;
    use app_server_protocol::NetworkUnixSocketPermission;
    use app_server_protocol::WriteStatus;
    use login::AuthMethod;
    use utils_absolute_path::AbsolutePathBuf;
    use config_service::ConfigRequirementsToml;
    use config_service::NetworkDomainPermissionToml;
    use config_service::NetworkDomainPermissionsToml;
    use config_service::NetworkRequirementsToml;
    use config_service::NetworkUnixSocketPermissionToml;
    use config_service::NetworkUnixSocketPermissionsToml;
    use config_service::WebSearchModeRequirement;
    use pretty_assertions::assert_eq;
    use protocol::config_types::WebSearchMode;
    use protocol::protocol::Product;
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tempfile::TempDir;
    use tokio::sync::mpsc;

    struct FakeConfigReloadRuntime {
        runtime_config_refreshes: AtomicUsize,
        mcp_refreshes: AtomicUsize,
        workspace_context: std::sync::Mutex<Option<app_server_protocol::ConfigWorkspaceContext>>,
        provider_catalog: std::sync::Mutex<BTreeMap<String, Vec<app_server_protocol::Model>>>,
    }

    impl FakeConfigReloadRuntime {
        fn new() -> Self {
            Self {
                runtime_config_refreshes: AtomicUsize::new(0),
                mcp_refreshes: AtomicUsize::new(0),
                workspace_context: std::sync::Mutex::new(None),
                provider_catalog: std::sync::Mutex::new(BTreeMap::new()),
            }
        }

        fn set_provider_catalog(&self, catalog: BTreeMap<String, Vec<app_server_protocol::Model>>) {
            *self.provider_catalog.lock().unwrap() = catalog;
        }

        fn runtime_config_refreshes(&self) -> usize {
            self.runtime_config_refreshes.load(Ordering::Relaxed)
        }

        fn mcp_refreshes(&self) -> usize {
            self.mcp_refreshes.load(Ordering::Relaxed)
        }
    }

    impl ConfigReloadRuntime for FakeConfigReloadRuntime {
        fn config_workspace_context(
            &self,
            thread_id: String,
        ) -> BoxFuture<'_, Result<app_server_protocol::ConfigWorkspaceContext, JSONRPCErrorError>> {
            Box::pin(async move {
                if let Some(context) = self.workspace_context.lock().unwrap().as_ref() {
                    return Ok(context.clone());
                }
                Ok(app_server_protocol::ConfigWorkspaceContext {
                    thread_id: Some(thread_id),
                    cwd: None,
                    cwd_identity: None,
                    filesystem: None,
                    unavailable_reason: Some("No loaded test thread.".into()),
                })
            })
        }

        fn workspace_provider_catalog<'a>(
            &'a self,
            _config: &'a thread_service::config::Config,
        ) -> BoxFuture<'a, BTreeMap<String, Vec<app_server_protocol::Model>>> {
            let catalog = self.provider_catalog.lock().unwrap().clone();
            Box::pin(async move { catalog })
        }

        fn refresh_live_threads_runtime_config(
            &self,
            _next_config: thread_service::config::Config,
        ) -> BoxFuture<'_, ()> {
            Box::pin(async move {
                self.runtime_config_refreshes
                    .fetch_add(1, Ordering::Relaxed);
            })
        }

        fn queue_best_effort_mcp_refresh_for_current_config<'a>(
            &'a self,
            _config_manager: &'a ConfigManager,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.mcp_refreshes.fetch_add(1, Ordering::Relaxed);
            })
        }
    }

    fn config_path(temp_dir: &TempDir) -> std::path::PathBuf {
        temp_dir.path().join("config.toml")
    }

    fn test_processor(
        temp_dir: &TempDir,
    ) -> anyhow::Result<(ConfigRequestProcessor, Arc<FakeConfigReloadRuntime>)> {
        let config_manager =
            ConfigManager::without_managed_config_for_tests(temp_dir.path().to_path_buf());
        let reload_runtime = Arc::new(FakeConfigReloadRuntime::new());
        let (tx, _rx) = mpsc::channel(8);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("dummy"));
        let codex_home = AbsolutePathBuf::try_from(temp_dir.path().canonicalize()?)?;
        let skill_service = Arc::new(skill_service::SkillService::new_with_restriction_product(
            codex_home,
            /* bundled_skills_enabled */ false,
            Some(Product::Codex),
        ));
        let processor = ConfigRequestProcessor {
            outgoing,
            config_manager,
            auth_manager,
            reload_runtime: reload_runtime.clone(),
            skill_service,
        };
        Ok((processor, reload_runtime))
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn workspace_user_resources_do_not_use_selected_project_sources() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceContext, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?;
        let cwd = home.join("project");
        let project = cwd.join(".morpheus");
        std::fs::create_dir_all(project.join("instructions"))?;
        std::fs::create_dir_all(home.join("instructions"))?;
        std::fs::create_dir(cwd.join(".git"))?;
        let user_file = home.join("instructions/user.md");
        let configured = home.join("explicit.md");
        let project_file = project.join("instructions/project.md");
        std::fs::write(&user_file, "User disk instructions")?;
        std::fs::write(&configured, "Configured User disk instructions")?;
        std::fs::write(&project_file, "Project instructions")?;
        std::fs::write(home.join("config.toml"), format!(
            "instruction_files=[{}]\n[projects.{}]\ntrust_level='trusted'\n",
            serde_json::to_string(&configured.to_string_lossy())?,
            serde_json::to_string(&cwd.to_string_lossy())?,
        ))?;
        std::fs::write(project.join("config.toml"), format!(
            "instruction_files=[{}]\n", serde_json::to_string(&project_file.to_string_lossy())?,
        ))?;
        let (mut processor, runtime) = test_processor(&temp)?;
        processor.config_manager = ConfigManager::without_managed_config_for_tests(home.clone());
        let metadata = std::fs::metadata(&cwd)?;
        *runtime.workspace_context.lock().unwrap() = Some(ConfigWorkspaceContext {
            thread_id: Some("test".into()), cwd: Some(AbsolutePathBuf::from_absolute_path(&cwd)?),
            cwd_identity: Some(format!("{}:{}", metadata.dev(), metadata.ino())),
            filesystem: Some("local".into()), unavailable_reason: None,
        });
        for thread_id in [None, Some("test".into())] {
            let response = processor.workspace_read(ConfigWorkspaceReadParams {
                thread_id, scope: ConfigWorkspaceScope::User,
            }).await.map_err(|error| anyhow::anyhow!(error.message))?;
            let paths: Vec<_> = response.instructions.sources.iter().map(|source| source.path.as_path()).collect();
            assert!(paths.contains(&user_file.as_path()));
            assert!(paths.contains(&configured.as_path()));
            assert!(!paths.contains(&project_file.as_path()));
            assert!(response.skills.roots.iter().all(|root| !root.as_path().starts_with(&cwd)));
        }
        Ok(())
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn workspace_compact_user_scope_never_uses_project_sources() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceCompactSource as Source, ConfigWorkspaceContext, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?;
        let explicit = home.join("explicit-user.md");
        std::fs::write(&explicit, "User explicit")?;
        let user_config = |extra: &str, cwd: &std::path::Path| format!(
            "{extra}\n[projects.{}]\ntrust_level='trusted'\n",
            serde_json::to_string(&cwd.to_string_lossy()).unwrap(),
        );
        for project_name in ["same-workspace", "different-cwd"] {
            let cwd = home.join(project_name);
            let project = cwd.join(".morpheus");
            std::fs::create_dir_all(project.join("compact"))?;
            std::fs::create_dir(cwd.join(".git"))?;
            std::fs::write(project.join("compact/COMPACT.md"), "Project file")?;
            let (processor, runtime) = test_processor(&temp)?;
            let metadata = std::fs::metadata(&cwd)?;
            let local = ConfigWorkspaceContext {
                thread_id: Some("test".into()), cwd: Some(AbsolutePathBuf::from_absolute_path(&cwd)?),
                cwd_identity: Some(format!("{}:{}", metadata.dev(), metadata.ino())),
                filesystem: Some("local".into()), unavailable_reason: None,
            };
            *runtime.workspace_context.lock().unwrap() = Some(local.clone());
            for project_config in ["", "compact_prompt='Project inline'\n", "experimental_compact_prompt_file='/not-a-user-file'\n"] {
                std::fs::write(project.join("config.toml"), project_config)?;
                std::fs::write(home.join("config.toml"), user_config("", &cwd))?;
                let read = |scope| processor.workspace_read(ConfigWorkspaceReadParams { thread_id: Some("test".into()), scope });
                let missing = read(ConfigWorkspaceScope::User).await.map_err(|e| anyhow::anyhow!(e.message))?;
                assert!(missing.compact_preview.is_none());
                assert_eq!(missing.compact_error.as_deref(), Some("Missing User Compact source."));
                std::fs::create_dir_all(home.join("compact"))?;
                std::fs::write(home.join("compact/COMPACT.md"), "User file")?;
                let user = read(ConfigWorkspaceScope::User).await.map_err(|e| anyhow::anyhow!(e.message))?.compact_preview.unwrap();
                assert_eq!(user.source, Source::UserFile);
                assert_eq!(user.text.as_deref(), Some("User file"));
                std::fs::remove_file(home.join("compact/COMPACT.md"))?;
            }
            std::fs::write(project.join("config.toml"), "")?;
            let thread = processor.workspace_read(ConfigWorkspaceReadParams { thread_id: Some("test".into()), scope: ConfigWorkspaceScope::Thread })
                .await.map_err(|e| anyhow::anyhow!(e.message))?.compact_preview.unwrap();
            assert_eq!(thread.source, Source::WorkspaceFile);
            assert_eq!(thread.text.as_deref(), Some("Project file"));
            let override_config = format!("experimental_compact_prompt_file={}\n", serde_json::to_string(&explicit.to_string_lossy())?);
            for (extra, expected_source, expected_text) in [
                (override_config.clone(), Source::ExplicitFile, "User explicit"),
                (format!("compact_prompt='User inline'\n{override_config}"), Source::Inline, "User inline"),
                (format!("profile='user'\n[profiles.user]\n{override_config}"), Source::ExplicitFile, "User explicit"),
                ("experimental_compact_prompt_file='explicit-user.md'\n".into(), Source::ExplicitFile, "User explicit"),
                ("profile='user'\n[profiles.user]\nexperimental_compact_prompt_file='explicit-user.md'\n".into(), Source::ExplicitFile, "User explicit"),
            ] {
                std::fs::write(home.join("config.toml"), user_config(&extra, &cwd))?;
                for unavailable in [false, true] {
                    *runtime.workspace_context.lock().unwrap() = Some(if unavailable {
                        ConfigWorkspaceContext { cwd: None, cwd_identity: None, filesystem: None,
                            unavailable_reason: Some("Remote filesystem unavailable".into()), ..local.clone() }
                    } else { local.clone() });
                    let user = processor.workspace_read(ConfigWorkspaceReadParams { thread_id: Some("test".into()), scope: ConfigWorkspaceScope::User })
                        .await.map_err(|e| anyhow::anyhow!(e.message))?.compact_preview.unwrap();
                    assert_eq!(user.source, expected_source);
                    assert_eq!(user.text.as_deref(), Some(expected_text));
                    if expected_source == Source::ExplicitFile {
                        assert_eq!(user.path.as_ref().unwrap().as_path().canonicalize()?, explicit);
                    }
                    if unavailable {
                        let thread = processor.workspace_read(ConfigWorkspaceReadParams { thread_id: Some("test".into()), scope: ConfigWorkspaceScope::Thread })
                            .await.map_err(|e| anyhow::anyhow!(e.message))?;
                        assert!(thread.compact_preview.is_none());
                    }
                }
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn workspace_read_keeps_user_available_without_guessing_thread_filesystem() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(app_server_protocol::ConfigWorkspaceReadParams {
            thread_id: None,
            scope: app_server_protocol::ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        assert!(response.context.cwd.is_none());
        assert!(response.context.filesystem.is_none());
        let target = response.target.expect("absent User target");
        assert!(!target.exists);
        assert_eq!(target.path.as_path(), config_path(&temp));
        assert!(!config_path(&temp).exists());
        let response = processor.workspace_read(app_server_protocol::ConfigWorkspaceReadParams {
            thread_id: Some("unloaded".into()),
            scope: app_server_protocol::ConfigWorkspaceScope::Thread,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        assert!(response.target.is_none());
        assert!(response.compact_preview.is_none());
        assert!(response.context.unavailable_reason.is_some());
        Ok(())
    }

    #[tokio::test]
    async fn workspace_model_options_include_active_provider_catalog_rows_and_effective_limit() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceModelSource, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), r#"
model_provider = "openai"
[[model_options]]
model = "gpt-5.4"
provider = "openai"
context_window = 900000
[[model_options]]
model = "hand-made"
provider = "openai"
"#)?;
        let (processor, runtime) = test_processor(&temp)?;
        runtime.set_provider_catalog(BTreeMap::from([
            ("openai".to_string(), vec![
                catalog_test_model("openai", "gpt-5.4", 272_000, 1_000_000),
                catalog_test_model("openai", "gpt-5.5", 272_000, 272_000),
            ]),
        ]));
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;

        let catalog_row = response.model_options.iter()
            .find(|row| row.model == "gpt-5.4").expect("catalog row for gpt-5.4");
        assert_eq!(catalog_row.provider, "openai");
        assert_eq!(catalog_row.source, Some(ConfigWorkspaceModelSource::Override));
        assert_eq!(catalog_row.catalog_max_context_window, Some(1_000_000));
        assert_eq!(catalog_row.catalog_context_window, Some(272_000));
        assert_eq!(catalog_row.context_window, Some(900_000));

        // A catalog model with no override is still listed, sourced as Catalog.
        let plain_catalog = response.model_options.iter()
            .find(|row| row.model == "gpt-5.5").expect("unconfigured catalog row");
        assert_eq!(plain_catalog.source, Some(ConfigWorkspaceModelSource::Catalog));
        assert_eq!(plain_catalog.context_window, None);
        assert_eq!(plain_catalog.catalog_max_context_window, Some(272_000));

        // The hand-made option keeps its configured source and has no catalog.
        let hand_made = response.model_options.iter()
            .find(|row| row.model == "hand-made").expect("hand-made row");
        assert_eq!(hand_made.source, Some(ConfigWorkspaceModelSource::Configured));
        assert_eq!(hand_made.catalog_max_context_window, None);
        Ok(())
    }

    #[tokio::test]
    async fn workspace_model_options_project_catalog_rows_for_non_openai_active_provider() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceModelSource, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), r#"
model_provider = "custom"
[model_providers.custom]
name = "Custom"
base_url = "https://example.test/v1"
wire_api = "responses"
[[model_options]]
model = "gpt-5.4"
provider = "custom"
"#)?;
        let (processor, runtime) = test_processor(&temp)?;
        // Every provider's live catalog is projected, matching `model/list`:
        // the active provider's rows come first, then the rest.
        runtime.set_provider_catalog(BTreeMap::from([
            ("custom".to_string(), vec![
                catalog_test_model("custom", "gpt-5.4", 272_000, 1_000_000),
                catalog_test_model("custom", "custom-live-model", 128_000, 128_000),
            ]),
            ("traex".to_string(), vec![catalog_test_model("traex", "DeepSeek-V4.1-Flash-1214", 500_000, 500_000)]),
            ("ark".to_string(), vec![catalog_test_model("ark", "ep-20261105152702-dhzxm", 128_000, 128_000)]),
        ]));
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        // The active provider's catalog rows come first and include models that
        // are not part of the bundled OpenAI catalog.
        let first = &response.model_options[0];
        assert_eq!(first.provider, "custom");
        assert_eq!(first.model, "gpt-5.4");
        assert_eq!(first.source, Some(ConfigWorkspaceModelSource::Override));
        assert!(
            response.model_options.iter().any(|row| {
                row.source == Some(ConfigWorkspaceModelSource::Catalog)
                    && row.provider == "custom"
                    && row.model == "custom-live-model"
            }),
            "catalog rows must be projected for the non-openai active provider"
        );
        // Other providers' live catalogs are projected too, so switching
        // providers in the config UI shows that provider's real models.
        assert!(response.model_options.iter().any(|row| {
            row.provider == "traex" && row.model == "DeepSeek-V4.1-Flash-1214"
        }));
        assert!(response.model_options.iter().any(|row| {
            row.provider == "ark" && row.model == "ep-20261105152702-dhzxm"
        }));
        // The configured `gpt-5.4` entry (same slug) is folded into that catalog
        // row as an Override rather than listed twice.
        assert!(
            response.model_options.iter().any(|row| {
                row.source == Some(ConfigWorkspaceModelSource::Catalog)
                    && row.provider == "custom"
            }),
            "catalog rows must be projected for the non-openai active provider"
        );
        let matching: Vec<_> = response
            .model_options
            .iter()
            .filter(|row| row.model == "gpt-5.4")
            .collect();
        assert_eq!(matching.len(), 1, "configured + catalog must not duplicate");
        let row = matching[0];
        assert_eq!(row.provider, "custom");
        assert_eq!(row.source, Some(ConfigWorkspaceModelSource::Override));
        assert!(row.catalog_context_window.is_some());
        Ok(())
    }

    fn catalog_test_model(provider: &str, model: &str, context: i64, max: i64) -> app_server_protocol::Model {
        app_server_protocol::Model {
            id: format!("provider:{provider}:{model}"),
            model: model.into(),
            model_provider: Some(provider.into()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: model.into(),
            description: String::new(),
            hidden: false,
            supported_reasoning_efforts: Vec::new(),
            default_reasoning_effort: "medium".into(),
            input_modalities: Vec::new(),
            context_window: Some(context),
            max_context_window: Some(max),
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        }
    }

    #[tokio::test]
    async fn workspace_model_option_with_only_legacy_capacity_keys_stays_editable() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), r#"
model_provider = "openai"
[[model_options]]
model = "gpt-5.4"
provider = "openai"
max_context_window = 1000000
auto_compact_token_limit = 200000
auto_compact_byte_limit = 4000000
max_request_bytes = 8000000
"#)?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;

        // A row carrying only the removed legacy capacity keys is still a basic
        // (writable) row, so the UI can edit it and strip the keys on save.
        let row = response.model_options.iter()
            .find(|row| row.model == "gpt-5.4" && row.provider == "openai")
            .expect("gpt-5.4 row");
        assert!(row.readonly_reason.is_none(), "legacy capacity keys must not demote the row to advanced");

        // A row with a genuinely unknown/advanced key is still read-only.
        std::fs::write(config_path(&temp), r#"
model_provider = "openai"
[[model_options]]
model = "gpt-5.4"
provider = "openai"
http_headers = { Authorization = "x" }
"#)?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        let row = response.model_options.iter()
            .find(|row| row.model == "gpt-5.4" && row.provider == "openai")
            .expect("gpt-5.4 row");
        assert!(row.readonly_reason.is_some(), "unknown advanced keys must stay read-only");
        Ok(())
    }

    #[tokio::test]
    async fn workspace_provider_projection_never_serializes_advanced_or_url_secrets() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), r#"
[model_providers.simple]
name = "Simple"
base_url = "https://example.test/v1"
wire_api = "responses"
env_key = "PROVIDER_API_KEY"
[model_providers.advanced]
name = "Advanced"
experimental_bearer_token = "bearer-never-cross-boundary"
http_headers = { Authorization = "header-never-cross-boundary" }
[model_providers.url_secret]
name = "Secret URL"
base_url = "https://example.test/v1?api_key=query-never-cross-boundary"
"#)?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(app_server_protocol::ConfigWorkspaceReadParams {
            thread_id: None,
            scope: app_server_protocol::ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        let simple = response.providers.iter().find(|provider| provider.id == "simple").unwrap();
        assert_eq!(simple.base_url.as_deref(), Some("https://example.test/v1"));
        assert!(simple.readonly_reason.is_none());
        for id in ["advanced", "url_secret"] {
            let provider = response.providers.iter().find(|provider| provider.id == id).unwrap();
            assert!(provider.readonly_reason.is_some());
            assert!(provider.base_url.is_none());
            assert_eq!(provider.name.as_deref(), Some(if id == "advanced" { "Advanced" } else { "Secret URL" }));
        }
        let serialized = serde_json::to_string(&response)?;
        for secret in ["bearer-never-cross-boundary", "header-never-cross-boundary", "query-never-cross-boundary"] {
            assert!(!serialized.contains(secret));
        }
        Ok(())
    }

    #[tokio::test]
    async fn workspace_error_responses_do_not_include_parser_or_typed_secret_diagnostics() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceReadParams, ConfigWorkspaceScope, ConfigWorkspaceWriteParams};
        for invalid in [
            "[model_providers.secret]\nname='Secret'\nexperimental_bearer_token = \"credential-sentinel",
            "[model_providers.secret]\nname='Secret'\nexperimental_bearer_token = ['credential-sentinel']\n",
        ] {
            let temp = tempfile::tempdir()?;
            std::fs::write(config_path(&temp), "model='valid'\n")?;
            let (processor, _) = test_processor(&temp)?;
            let baseline = processor.workspace_read(ConfigWorkspaceReadParams {
                thread_id: None, scope: ConfigWorkspaceScope::User,
            }).await.map_err(|error| anyhow::anyhow!(error.message))?;
            std::fs::write(config_path(&temp), invalid)?;
            let read_error = processor.workspace_read(ConfigWorkspaceReadParams {
                thread_id: None, scope: ConfigWorkspaceScope::User,
            }).await.unwrap_err();
            assert!(!serde_json::to_string(&read_error)?.contains("credential-sentinel"));
            let mut target = baseline.target.unwrap();
            if let Ok(raw) = toml::from_str::<toml::Value>(invalid) {
                target.version = config_service::ConfigLayerEntry::new(
                    app_server_protocol::ConfigLayerSource::User {
                        file: AbsolutePathBuf::from_absolute_path(config_path(&temp))?, profile: None,
                    }, raw,
                ).version;
            }
            let write_error = processor.workspace_write(ConfigWorkspaceWriteParams {
                scope: ConfigWorkspaceScope::User, context: baseline.context, target,
                fields: BTreeMap::from([("model".into(), serde_json::json!("changed"))]),
                providers: vec![], models: vec![], catalog_models: vec![],
            }).await.unwrap_err();
            assert!(!serde_json::to_string(&write_error)?.contains("credential-sentinel"));
            assert_eq!(std::fs::read_to_string(config_path(&temp))?, invalid);
        }
        Ok(())
    }

    #[tokio::test]
    async fn workspace_provider_key_is_never_returned_and_write_debug_is_redacted() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceProviderEdit, ConfigWorkspaceProviderPatchField, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        let temp = tempfile::tempdir()?;
        let fake = "r332-write-only-fixture-token";
        std::fs::write(temp.path().join("config.toml"),
            format!("[model_providers.custom]\nname='Custom'\nexperimental_bearer_token='{fake}'\n"))?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        assert!(!serde_json::to_string(&response)?.contains(fake));
        let row = response.providers.iter().find(|provider| provider.id == "custom").unwrap();
        assert!(row.editable_fields.contains(&ConfigWorkspaceProviderPatchField::ApiKey));
        let edit = ConfigWorkspaceProviderEdit {
            original_id: Some("custom".into()), value: None,
            patch: Some(BTreeMap::from([(ConfigWorkspaceProviderPatchField::ApiKey, Some(serde_json::Value::String(fake.into())))])),
        };
        assert!(!format!("{edit:?}").contains(fake));
        let request = app_server_protocol::ConfigWorkspaceWriteParams {
            scope: ConfigWorkspaceScope::User, context: response.context,
            target: response.target.unwrap(), fields: BTreeMap::new(), providers: vec![edit], models: vec![], catalog_models: vec![],
        };
        assert!(!format!("{request:?}").contains(fake));
        let client: app_server_protocol::ClientRequest = serde_json::from_value(serde_json::json!({
            "id": 1, "method": "config/workspace/write", "params": request,
        }))?;
        assert!(!format!("{client:?}").contains(fake));
        Ok(())
    }

    #[tokio::test]
    async fn workspace_advanced_provider_exposes_wire_api_but_not_secret_editors() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceProviderPatchField, ConfigWorkspaceReadParams, ConfigWorkspaceScope};
        let temp = tempfile::tempdir()?;
        std::fs::write(temp.path().join("config.toml"), r#"
[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.test/v1"
wire_api = "chat_completions"
experimental_bearer_token = "r332-write-only-fixture-token"
"#)?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        let row = response.providers.iter().find(|provider| provider.id == "deepseek").unwrap();
        // The protocol selector is a non-secret field: it stays visible and
        // editable even though the provider is "advanced" (inline token).
        assert_eq!(row.wire_api.as_deref(), Some("chat_completions"));
        assert!(row.editable_fields.contains(&ConfigWorkspaceProviderPatchField::WireApi));
        assert!(row.editable_fields.contains(&ConfigWorkspaceProviderPatchField::Name));
        assert!(row.editable_fields.contains(&ConfigWorkspaceProviderPatchField::BaseUrl));
        Ok(())
    }

    #[tokio::test]
    async fn workspace_user_target_remains_base_with_profile_or_explicit_override() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceReadParams, ConfigWorkspaceScope, ConfigWorkspaceWriteParams};
        for profile in [None, Some("work")] {
            let temp = tempfile::tempdir()?;
            let home = temp.path().canonicalize()?;
            let base = home.join("config.toml");
            let overridden = home.join("override.toml");
            std::fs::write(&base, "model='base'\n")?;
            std::fs::write(&overridden, "model='override'\n")?;
            let (mut processor, _) = test_processor(&temp)?;
            let mut overrides = config_service::LoaderOverrides::without_managed_config_for_tests();
            overrides.user_config_path = Some(AbsolutePathBuf::from_absolute_path(&overridden)?);
            overrides.user_config_profile = profile.map(|name| name.parse().unwrap());
            processor.config_manager = ConfigManager::new_for_tests(
                home, vec![], overrides, config_service::CloudRequirementsLoader::default(),
            );
            let response = processor.workspace_read(ConfigWorkspaceReadParams {
                thread_id: None, scope: ConfigWorkspaceScope::User,
            }).await.map_err(|error| anyhow::anyhow!(error.message))?;
            assert_eq!(response.target.as_ref().unwrap().path.as_path(), base);
            assert_eq!(response.values.get("model"), Some(&serde_json::json!("base")));
            assert_eq!(response.effective_values.get("model"), Some(&serde_json::json!("override")));
            assert_eq!(response.inherited_values.get("model"), Some(&serde_json::json!("override")));
            assert!(!response.inherited_values.contains_key("model_providers"));
            processor.workspace_write(ConfigWorkspaceWriteParams {
                scope: ConfigWorkspaceScope::User, context: response.context,
                target: response.target.unwrap(),
                fields: BTreeMap::from([("model".into(), serde_json::json!("saved base"))]),
                providers: vec![], models: vec![], catalog_models: vec![],
            }).await.map_err(|error| anyhow::anyhow!(error.message))?;
            let saved: toml::Value = toml::from_str(&std::fs::read_to_string(base)?)?;
            assert_eq!(saved["model"].as_str(), Some("saved base"));
            assert_eq!(std::fs::read_to_string(overridden)?, "model='override'\n");
        }
        Ok(())
    }

    #[tokio::test]
    async fn workspace_read_and_write_expose_image_provider() -> anyhow::Result<()> {
        use app_server_protocol::{ConfigWorkspaceReadParams, ConfigWorkspaceScope, ConfigWorkspaceWriteParams};
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), r#"
model_provider = "traex"
image_provider = "images"
[model_providers.traex]
name = "Traex"
base_url = "https://traex.example.test/v1"
wire_api = "responses"
[model_providers.images]
name = "Images"
base_url = "https://images.example.test/v1"
"#)?;
        let (processor, _) = test_processor(&temp)?;
        let response = processor.workspace_read(ConfigWorkspaceReadParams {
            thread_id: None, scope: ConfigWorkspaceScope::User,
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        assert_eq!(response.values.get("image_provider"), Some(&serde_json::json!("images")));
        assert_eq!(response.effective_values.get("image_provider"), Some(&serde_json::json!("images")));
        assert!(response.origins.contains_key("image_provider"));
        assert!(response.providers.iter().any(|provider| provider.id == "images"));

        processor.workspace_write(ConfigWorkspaceWriteParams {
            scope: ConfigWorkspaceScope::User, context: response.context,
            target: response.target.unwrap(),
            fields: BTreeMap::from([("image_provider".into(), serde_json::json!("traex"))]),
            providers: vec![], models: vec![], catalog_models: vec![],
        }).await.map_err(|error| anyhow::anyhow!(error.message))?;
        let saved: toml::Value = toml::from_str(&std::fs::read_to_string(config_path(&temp))?)?;
        assert_eq!(saved["image_provider"].as_str(), Some("traex"));
        assert_eq!(saved["model_provider"].as_str(), Some("traex"));
        Ok(())
    }

    #[tokio::test]
    async fn workspace_user_write_refreshes_live_threads() -> anyhow::Result<()> {
        use app_server_protocol::{
            ConfigWorkspaceReadParams, ConfigWorkspaceScope, ConfigWorkspaceWriteParams,
        };
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), "model='base'\n")?;
        let (processor, runtime) = test_processor(&temp)?;
        let response = processor
            .workspace_read(ConfigWorkspaceReadParams {
                thread_id: None,
                scope: ConfigWorkspaceScope::User,
            })
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;

        let written = processor
            .workspace_write(ConfigWorkspaceWriteParams {
                scope: ConfigWorkspaceScope::User,
                context: response.context,
                target: response.target.unwrap(),
                fields: BTreeMap::from([(
                    "image_provider".into(),
                    serde_json::json!("openai"),
                )]),
                providers: vec![],
                models: vec![],
                catalog_models: vec![],
            })
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;

        assert_eq!(written.status, WriteStatus::Ok);
        assert_eq!(runtime.runtime_config_refreshes(), 1);
        assert_eq!(runtime.mcp_refreshes(), 1);
        let saved: toml::Value =
            toml::from_str(&std::fs::read_to_string(config_path(&temp))?)?;
        assert_eq!(saved["image_provider"].as_str(), Some("openai"));
        Ok(())
    }

    #[tokio::test]
    async fn workspace_failed_user_write_does_not_refresh_live_threads() -> anyhow::Result<()> {
        use app_server_protocol::{
            ConfigWorkspaceReadParams, ConfigWorkspaceScope, ConfigWorkspaceWriteParams,
        };
        let temp = tempfile::tempdir()?;
        std::fs::write(config_path(&temp), "model='base'\n")?;
        let (processor, runtime) = test_processor(&temp)?;
        let response = processor
            .workspace_read(ConfigWorkspaceReadParams {
                thread_id: None,
                scope: ConfigWorkspaceScope::User,
            })
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let mut target = response.target.unwrap();
        target.version = "sha256:stale".to_string();

        let error = processor
            .workspace_write(ConfigWorkspaceWriteParams {
                scope: ConfigWorkspaceScope::User,
                context: response.context,
                target,
                fields: BTreeMap::from([(
                    "image_provider".into(),
                    serde_json::json!("openai"),
                )]),
                providers: vec![],
                models: vec![],
                catalog_models: vec![],
            })
            .await
            .expect_err("stale workspace write should fail");

        assert_eq!(
            error
                .data
                .as_ref()
                .and_then(|data| data.get("config_write_error_code"))
                .and_then(serde_json::Value::as_str),
            Some("configVersionConflict"),
        );
        assert_eq!(runtime.runtime_config_refreshes(), 0);
        assert_eq!(runtime.mcp_refreshes(), 0);
        assert_eq!(
            std::fs::read_to_string(config_path(&temp))?,
            "model='base'\n"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn workspace_thread_write_does_not_refresh_live_threads() -> anyhow::Result<()> {
        use app_server_protocol::{
            ConfigWorkspaceContext, ConfigWorkspaceReadParams, ConfigWorkspaceScope,
            ConfigWorkspaceWriteParams,
        };
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?;
        let cwd = home.join("project");
        let folder = cwd.join(".morpheus");
        std::fs::create_dir_all(&folder)?;
        std::fs::create_dir(cwd.join(".git"))?;
        std::fs::write(
            home.join("config.toml"),
            format!(
                "[projects.{}]\ntrust_level='trusted'\n",
                serde_json::to_string(&cwd.to_string_lossy())?
            ),
        )?;
        let path = folder.join("config.toml");
        std::fs::write(&path, "model='original'\n")?;
        let (mut processor, runtime) = test_processor(&temp)?;
        processor.config_manager = ConfigManager::without_managed_config_for_tests(home.clone());
        let metadata = std::fs::metadata(&cwd)?;
        *runtime.workspace_context.lock().unwrap() = Some(ConfigWorkspaceContext {
            thread_id: Some("test-thread".into()),
            cwd: Some(AbsolutePathBuf::from_absolute_path(&cwd)?),
            cwd_identity: Some(format!("{}:{}", metadata.dev(), metadata.ino())),
            filesystem: Some("local".into()),
            unavailable_reason: None,
        });
        let response = processor
            .workspace_read(ConfigWorkspaceReadParams {
                thread_id: Some("test-thread".into()),
                scope: ConfigWorkspaceScope::Thread,
            })
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;

        let written = processor
            .workspace_write(ConfigWorkspaceWriteParams {
                scope: ConfigWorkspaceScope::Thread,
                context: response.context,
                target: response.target.unwrap(),
                fields: BTreeMap::from([("model".into(), serde_json::json!("saved"))]),
                providers: vec![],
                models: vec![],
                catalog_models: vec![],
            })
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;

        assert_eq!(written.status, WriteStatus::Ok);
        assert_eq!(runtime.runtime_config_refreshes(), 0);
        assert_eq!(runtime.mcp_refreshes(), 0);
        let saved: toml::Value = toml::from_str(&std::fs::read_to_string(path)?)?;
        assert_eq!(saved["model"].as_str(), Some("saved"));
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn workspace_thread_read_never_pairs_old_values_with_new_version() -> anyhow::Result<()> {
        use app_server_protocol::{
            ConfigWorkspaceContext, ConfigWorkspaceModelSource, ConfigWorkspaceReadParams,
            ConfigWorkspaceScope,
        };
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?;
        let cwd = home.join("project");
        let folder = cwd.join(".morpheus");
        std::fs::create_dir_all(&folder)?;
        std::fs::create_dir(cwd.join(".git"))?;
        let user_config = |name: &str| format!(
            "model='user inherited'\n[projects.{}]\ntrust_level='trusted'\n[model_providers.custom]\nname='{name}'\nbase_url='https://example.test/v1'\nwire_api='responses'\n",
            serde_json::to_string(&cwd.to_string_lossy()).unwrap(),
        );
        std::fs::write(home.join("config.toml"), user_config("providerA"))?;
        let path = folder.join("config.toml");
        // `model_options` is on the project-local denylist (it can synthesize
        // providers with credential destinations), so use another project-layer
        // field to prove the snapshot never pairs old values with a new version.
        std::fs::write(&path, "model='A'\nmodel_reasoning_effort='low'\n")?;
        let (mut processor, runtime) = test_processor(&temp)?;
        processor.config_manager = ConfigManager::without_managed_config_for_tests(home.clone());
        let metadata = std::fs::metadata(&cwd)?;
        *runtime.workspace_context.lock().unwrap() = Some(ConfigWorkspaceContext {
            thread_id: Some("test".into()),
            cwd: Some(AbsolutePathBuf::from_absolute_path(&cwd)?),
            cwd_identity: Some(format!("{}:{}", metadata.dev(), metadata.ino())),
            filesystem: Some("local".into()), unavailable_reason: None,
        });
        let response = processor.workspace_read_prepared(ConfigWorkspaceReadParams {
            thread_id: Some("test".into()), scope: ConfigWorkspaceScope::Thread,
        }, || {
            std::fs::write(&path, "model='B'\nmodel_reasoning_effort='high'\n").unwrap();
            std::fs::write(home.join("config.toml"), user_config("providerB")).unwrap();
        })
            .await.map_err(|error| anyhow::anyhow!(error.message))?;
        let expected = config_service::ConfigLayerEntry::new(
            app_server_protocol::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::from_absolute_path(folder)?,
            },
            toml::from_str("model='B'\nmodel_reasoning_effort='high'\n")?,
        );
        assert_eq!(response.values.get("model"), Some(&serde_json::json!("B")));
        assert_eq!(response.effective_values.get("model"), Some(&serde_json::json!("B")));
        assert_eq!(
            response.values.get("model_reasoning_effort"),
            Some(&serde_json::json!("high"))
        );
        assert_eq!(response.inherited_values.get("model"), Some(&serde_json::json!("user inherited")));
        assert!(!response.inherited_values.contains_key("model_options"));
        assert!(!response.inherited_values.contains_key("model_providers"));
        assert_eq!(response.target.unwrap().version, expected.version);
        assert_eq!(response.origins.get("model").unwrap().version, expected.version);
        // Project-local `model_options` is stripped before projection, so the
        // selected project layer contributes no configured model rows.
        assert!(
            response
                .model_options
                .iter()
                .all(|row| row.source != Some(ConfigWorkspaceModelSource::Configured)),
            "project-local model_options must not surface in the workspace read"
        );
        assert_eq!(response.providers.iter().find(|provider| provider.id == "custom").unwrap().name.as_deref(), Some("providerB"));
        Ok(())
    }

    fn batch_write_params(temp_dir: &TempDir, reload_user_config: bool) -> ConfigBatchWriteParams {
        ConfigBatchWriteParams {
            file_path: Some(config_path(temp_dir).display().to_string()),
            edits: vec![ConfigEdit {
                key_path: "mcp_servers.docs.command".to_string(),
                value: serde_json::json!("docs-server"),
                merge_strategy: MergeStrategy::Replace,
            }],
            expected_version: None,
            reload_user_config,
        }
    }

    #[test]
    fn requirements_api_includes_allow_managed_hooks_only() {
        let mapped = map_requirements_toml_to_api(ConfigRequirementsToml {
            allow_managed_hooks_only: Some(true),
            ..ConfigRequirementsToml::default()
        });

        assert_eq!(mapped.allow_managed_hooks_only, Some(true));
        assert_eq!(mapped.hooks, None);
    }

    #[test]
    fn requirements_api_web_search_modes_include_disabled() {
        let mapped = map_requirements_toml_to_api(ConfigRequirementsToml {
            allowed_web_search_modes: Some(vec![WebSearchModeRequirement::Cached]),
            ..ConfigRequirementsToml::default()
        });

        assert_eq!(
            mapped.allowed_web_search_modes,
            Some(vec![WebSearchMode::Cached, WebSearchMode::Disabled])
        );
    }

    #[test]
    fn requirements_api_maps_network_permissions() {
        let mapped = map_requirements_toml_to_api(ConfigRequirementsToml {
            network: Some(NetworkRequirementsToml {
                domains: Some(NetworkDomainPermissionsToml {
                    entries: BTreeMap::from([
                        (
                            "allowed.example".to_string(),
                            NetworkDomainPermissionToml::Allow,
                        ),
                        (
                            "denied.example".to_string(),
                            NetworkDomainPermissionToml::Deny,
                        ),
                    ]),
                }),
                unix_sockets: Some(NetworkUnixSocketPermissionsToml {
                    entries: BTreeMap::from([
                        (
                            "/tmp/allowed.sock".to_string(),
                            NetworkUnixSocketPermissionToml::Allow,
                        ),
                        (
                            "/tmp/blocked.sock".to_string(),
                            NetworkUnixSocketPermissionToml::None,
                        ),
                    ]),
                }),
                ..NetworkRequirementsToml::default()
            }),
            ..ConfigRequirementsToml::default()
        });

        let network = mapped
            .network
            .expect("network requirements should be mapped");
        assert_eq!(
            network.domains,
            Some(BTreeMap::from([
                (
                    "allowed.example".to_string(),
                    NetworkDomainPermission::Allow,
                ),
                ("denied.example".to_string(), NetworkDomainPermission::Deny),
            ]))
        );
        assert_eq!(
            network.allowed_domains,
            Some(vec!["allowed.example".to_string()])
        );
        assert_eq!(
            network.denied_domains,
            Some(vec!["denied.example".to_string()])
        );
        assert_eq!(
            network.unix_sockets,
            Some(BTreeMap::from([
                (
                    "/tmp/allowed.sock".to_string(),
                    NetworkUnixSocketPermission::Allow,
                ),
                (
                    "/tmp/blocked.sock".to_string(),
                    NetworkUnixSocketPermission::None,
                ),
            ]))
        );
        assert_eq!(
            network.allow_unix_sockets,
            Some(vec!["/tmp/allowed.sock".to_string()])
        );
    }

    #[tokio::test]
    async fn batch_write_with_reload_user_config_queues_mcp_refresh() -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        std::fs::write(config_path(&temp_dir), "")?;
        let (processor, runtime) = test_processor(&temp_dir)?;

        let response = processor
            .batch_write_inner(batch_write_params(&temp_dir, true))
            .await
            .expect("batch write with reload should succeed");

        assert_eq!(response.status, WriteStatus::Ok);
        assert_eq!(runtime.runtime_config_refreshes(), 1);
        assert_eq!(runtime.mcp_refreshes(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn batch_write_without_reload_user_config_does_not_queue_mcp_refresh()
    -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        std::fs::write(config_path(&temp_dir), "")?;
        let (processor, runtime) = test_processor(&temp_dir)?;

        let response = processor
            .batch_write_inner(batch_write_params(&temp_dir, false))
            .await
            .expect("batch write without reload should succeed");

        assert_eq!(response.status, WriteStatus::Ok);
        assert_eq!(runtime.runtime_config_refreshes(), 0);
        assert_eq!(runtime.mcp_refreshes(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn failed_batch_write_does_not_queue_mcp_refresh() -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        std::fs::write(config_path(&temp_dir), "")?;
        let (processor, runtime) = test_processor(&temp_dir)?;
        let mut params = batch_write_params(&temp_dir, true);
        params.expected_version = Some("sha256:stale".to_string());

        let err = processor
            .batch_write_inner(params)
            .await
            .expect_err("stale config write should fail");

        assert_eq!(
            err.data
                .as_ref()
                .and_then(|data| data.get("config_write_error_code"))
                .and_then(serde_json::Value::as_str),
            Some("configVersionConflict"),
        );
        assert_eq!(runtime.runtime_config_refreshes(), 0);
        assert_eq!(runtime.mcp_refreshes(), 0);
        Ok(())
    }
}
