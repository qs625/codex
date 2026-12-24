use super::*;
use app_server_protocol::{
    ConfigLayerSource, ConfigWorkspaceCompactPreview, ConfigWorkspaceCompactSource,
    ConfigWorkspaceContext, ConfigWorkspaceProvider, ConfigWorkspaceReadParams,
    ConfigWorkspaceReadResponse, ConfigWorkspaceScope, ConfigWorkspaceTarget,
};
use config_toml::config_toml::ConfigToml;
use utils_absolute_path::AbsolutePathBuf;
use config_service::{CompactPromptSource, ConfigLayerEntry, ConfigLayerStackOrdering};
use crate::config_manager_service::config_layer_path;
use crate::request_processors::request_errors::parse_thread_id;
use thread_service::config::Config;

const FORM_FIELDS: &[&str] = &[
    "model", "model_provider", "image_provider", "model_reasoning_effort", "model_verbosity",
    "approval_policy", "sandbox_mode", "web_search", "personality",
    "model_auto_compact_ratio",
];

fn safe_workspace_error(error: JSONRPCErrorError) -> JSONRPCErrorError {
    let code = error.data.as_ref()
        .and_then(|data| data.get("config_write_error_code"))
        .and_then(|value| serde_json::from_value::<ConfigWriteErrorCode>(value.clone()).ok());
    match code {
        Some(code) => {
            let message = match code {
                ConfigWriteErrorCode::ConfigVersionConflict => "Configuration or its thread context changed. Keep the draft, then reload and discard it before retrying.",
                ConfigWriteErrorCode::ConfigLayerReadonly => "This configuration source cannot be safely edited. Check source access and context, then reload.",
                _ => "Configuration validation failed. Check the form and provider references, or open the source file.",
            };
            config_write_error(code, message)
        }
        None => internal_error("Configuration preview or write failed. Check the source file and retry."),
    }
}

pub(super) async fn thread_context(
    runtime: &ThreadService,
    id: String,
) -> Result<ConfigWorkspaceContext, JSONRPCErrorError> {
    let mut context = ConfigWorkspaceContext {
        thread_id: Some(id.clone()),
        cwd: None,
        cwd_identity: None,
        filesystem: None,
        unavailable_reason: Some("Thread configuration filesystem could not be verified.".into()),
    };
    let thread_id = parse_thread_id(&id)?;
    let Ok(thread) = runtime.get_thread(thread_id).await else {
        // Do not guess an unloaded/legacy thread's filesystem from the local
        // app-server cwd or from its most recent command.
        return Ok(context);
    };
    let snapshot = thread.config_snapshot().await;
    context.cwd = Some(snapshot.cwd.clone());
    let environments = thread.environment_selections().await;
    let [selection] = environments.as_slice() else {
        return Ok(context);
    };
    if selection.cwd != snapshot.cwd {
        return Ok(context);
    }
    let Some(environment) = runtime.environment_provider().get_environment(&selection.environment_id) else {
        return Ok(context);
    };
    if environment.is_remote() {
        return Ok(context);
    }
    let Ok(canonical) = tokio::fs::canonicalize(snapshot.cwd.as_path()).await else {
        context.unavailable_reason = Some("Thread cwd is unavailable on its filesystem.".into());
        return Ok(context);
    };
    if canonical != snapshot.cwd.as_path() {
        context.unavailable_reason = Some("Thread cwd resolves through a different filesystem path.".into());
        return Ok(context);
    }
    context.filesystem = Some(selection.environment_id.clone());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = tokio::fs::metadata(snapshot.cwd.as_path()).await
            .map_err(|error| invalid_request(format!("Thread cwd identity unavailable: {error}")))?;
        context.cwd_identity = Some(format!("{}:{}", metadata.dev(), metadata.ino()));
    }
    context.unavailable_reason = None;
    Ok(context)
}

/// Project each provider's live model catalog plus the selected layer's
/// `model_options` into the read response.
///
/// The catalog is the same source the composer uses (`model/list`): every
/// configured/built-in provider is listed through
/// `ThreadService::list_models_for_provider` with hidden models filtered out.
/// A catalog row that already has a `model_options` entry for the same
/// `(provider, model)` is merged into that configured row instead of being
/// listed twice. The active provider's catalog is emitted first, then the
/// remaining providers in id order, and configured-only entries last.
fn project_model_options(
    selected_layer: Option<&ConfigLayerEntry>,
    provider_catalog: &BTreeMap<String, Vec<app_server_protocol::Model>>,
    active_provider: Option<&str>,
    readonly_reason: Option<String>,
    user_scope: bool,
) -> Vec<app_server_protocol::ConfigWorkspaceModelOption> {
    use app_server_protocol::{ConfigWorkspaceModelOption, ConfigWorkspaceModelSource};

    struct ConfiguredRow {
        index: usize,
        model: String,
        provider: String,
        context_window: Option<i64>,
        readonly_reason: Option<String>,
    }

    // Configured `model_options` entries, in array order.
    let configured: Vec<ConfiguredRow> = selected_layer
        .and_then(|layer| layer.config.get("model_options"))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, option)| {
            let model = option.get("model")?.as_str()?.to_owned();
            let provider = option.get("provider")?.as_str()?.to_owned();
            let simple = option.as_table().is_some_and(|table| table.keys()
                .all(|key| matches!(key.as_str(), "model" | "provider" | "context_window")
                    || crate::config_manager_service::is_legacy_model_option_capacity_key(key)));
            let reason = if !user_scope {
                Some("Model entries in this source are read-only here.".into())
            } else if simple {
                readonly_reason.clone()
            } else {
                Some("Advanced or sensitive model configuration; edit the source file.".into())
            };
            Some(ConfiguredRow {
                index,
                model,
                provider,
                context_window: option.get("context_window").and_then(toml::Value::as_integer),
                readonly_reason: reason,
            })
        })
        .collect();

    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Emit catalog rows first so an unconfigured catalog model is visible even
    // though it has no `model_options` entry yet. A configured entry for the
    // same `(provider, model)` is folded into this row. The active provider's
    // rows come first, then the rest in provider-id order.
    let mut provider_ids: Vec<&String> = provider_catalog.keys().collect();
    provider_ids.sort_by(|left, right| {
        let left_active = Some(left.as_str()) == active_provider;
        let right_active = Some(right.as_str()) == active_provider;
        right_active.cmp(&left_active).then_with(|| left.cmp(right))
    });
    for provider in provider_ids {
        let Some(models) = provider_catalog.get(provider) else {
            continue;
        };
        for model in models {
            let key = (provider.clone(), model.model.clone());
            if !seen.insert(key) {
                continue;
            }
            let configured_override = configured
                .iter()
                .find(|row| &row.provider == provider && row.model == model.model);
            rows.push(ConfigWorkspaceModelOption {
                index: configured_override.map(|row| row.index),
                model: model.model.clone(),
                provider: provider.clone(),
                source: Some(if configured_override.is_some() {
                    ConfigWorkspaceModelSource::Override
                } else {
                    ConfigWorkspaceModelSource::Catalog
                }),
                catalog_context_window: model.context_window,
                catalog_max_context_window: model.max_context_window,
                context_window: configured_override.and_then(|row| row.context_window),
                readonly_reason: configured_override
                    .map(|row| row.readonly_reason.clone())
                    .unwrap_or_else(|| readonly_reason.clone()),
            });
        }
    }
    for row in configured {
        if seen.contains(&(row.provider.clone(), row.model.clone())) {
            continue;
        }
        rows.push(ConfigWorkspaceModelOption {
            index: Some(row.index),
            model: row.model,
            provider: row.provider,
            source: Some(ConfigWorkspaceModelSource::Configured),
            catalog_context_window: None,
            catalog_max_context_window: None,
            context_window: row.context_window,
            readonly_reason: row.readonly_reason,
        });
    }
    rows
}

fn form_values(value: &toml::Value) -> BTreeMap<String, serde_json::Value> {
    FORM_FIELDS.iter().filter_map(|key| {
        let value = value.get(*key)?;
        if !matches!(value, toml::Value::String(_) | toml::Value::Integer(_) | toml::Value::Float(_) | toml::Value::Boolean(_)) {
            return None;
        }
        Some(((*key).into(), serde_json::to_value(value).ok()?))
    }).collect()
}

fn default_model_from_catalog<'a>(
    provider_catalog: &'a BTreeMap<String, Vec<app_server_protocol::Model>>,
    active_provider: Option<&str>,
) -> Option<&'a app_server_protocol::Model> {
    let mut providers: Vec<&String> = provider_catalog.keys().collect();
    providers.sort_by(|left, right| {
        let left_active = Some(left.as_str()) == active_provider;
        let right_active = Some(right.as_str()) == active_provider;
        right_active
            .cmp(&left_active)
            .then_with(|| left.cmp(right))
    });
    let mut first_visible: Option<&app_server_protocol::Model> = None;
    for provider in providers {
        let Some(models) = provider_catalog.get(provider) else {
            continue;
        };
        for model in models {
            if model.hidden {
                continue;
            }
            if first_visible.is_none() {
                first_visible = Some(model);
            }
            if model.is_default {
                return Some(model);
            }
        }
    }
    first_visible
}

/// Built-in defaults for the form fields, so the config UI can label the
/// default option. Only fields with a statically known default (or a default
/// that can be derived from the model catalog) are included.
fn form_defaults(
    provider_catalog: &BTreeMap<String, Vec<app_server_protocol::Model>>,
    active_provider: Option<&str>,
) -> BTreeMap<String, serde_json::Value> {
    use protocol::config_types::Personality;
    use protocol::config_types::SandboxMode;
    use protocol::config_types::Verbosity;
    use protocol::config_types::WebSearchMode;
    use protocol::protocol::AskForApproval;

    let mut defaults = BTreeMap::new();
    defaults.insert(
        "model_provider".to_string(),
        serde_json::Value::String(model_service_api::OPENAI_PROVIDER_ID.to_string()),
    );
    defaults.insert(
        "model_verbosity".to_string(),
        serde_json::Value::String(Verbosity::default().to_string()),
    );
    defaults.insert(
        "approval_policy".to_string(),
        serde_json::Value::String(AskForApproval::default().to_string()),
    );
    defaults.insert(
        "sandbox_mode".to_string(),
        serde_json::Value::String(SandboxMode::default().to_string()),
    );
    defaults.insert(
        "web_search".to_string(),
        serde_json::Value::String(WebSearchMode::default().to_string()),
    );
    defaults.insert(
        "personality".to_string(),
        serde_json::Value::String(Personality::None.to_string()),
    );
    defaults.insert(
        "model_auto_compact_ratio".to_string(),
        serde_json::json!(config_types::DEFAULT_AUTO_COMPACT_RATIO),
    );
    if let Some(model) = default_model_from_catalog(provider_catalog, active_provider) {
        defaults.insert(
            "model".to_string(),
            serde_json::Value::String(model.model.clone()),
        );
        let effort = model.default_reasoning_effort.to_string();
        if !effort.is_empty() {
            defaults.insert(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String(effort),
            );
        }
    }
    defaults
}

fn project_provider(
    id: &str,
    value: &toml::Value,
    layer: &ConfigLayerEntry,
    owned: bool,
) -> ConfigWorkspaceProvider {
    let simple = ConfigManager::workspace_provider_is_basic(value);
    use app_server_protocol::ConfigWorkspaceProviderPatchField::{
        Id, Name, BaseUrl, WireApi, EnvKey, ApiKey, RequestMaxRetries,
        RequestRetryBaseDelayMs, RequestRetryMaxDelayMs, StreamMaxRetries, StreamIdleTimeoutMs,
    };
    let editable_fields = if owned && layer.disabled_reason.is_none() {
        if simple {
            // Basic providers expose the whole identity plus the five integer
            // retry/timeout fields; the write side accepts exactly this set.
            vec![
                Id, Name, BaseUrl, WireApi, EnvKey, ApiKey, RequestMaxRetries,
                RequestRetryBaseDelayMs, RequestRetryMaxDelayMs, StreamMaxRetries,
                StreamIdleTimeoutMs,
            ]
        } else { ConfigManager::workspace_provider_patch_fields(value) }
    } else { Vec::new() };
    let text = |key| simple.then(|| value.get(key).and_then(toml::Value::as_str).map(str::to_owned)).flatten();
    // Integers are read regardless of `simple` so an existing `0` (unlimited)
    // round-trips as `0` instead of reading back as empty.
    let integer = |key| value.get(key).and_then(toml::Value::as_integer)
        .and_then(|number| u64::try_from(number).ok());
    ConfigWorkspaceProvider {
        id: id.into(),
        name: if editable_fields.contains(&Name) { value.get("name").and_then(toml::Value::as_str).map(str::to_owned) } else { text("name") },
        base_url: if editable_fields.contains(&BaseUrl) { value.get("base_url").and_then(toml::Value::as_str).map(str::to_owned) } else { text("base_url") },
        // `wire_api` is a protocol selector, not a secret, and stays editable
        // on advanced providers through `safe_provider_patch_fields`.
        wire_api: value.get("wire_api").and_then(toml::Value::as_str).map(str::to_owned),
        env_key: text("env_key"),
        request_max_retries: integer("request_max_retries"),
        request_retry_base_delay_ms: integer("request_retry_base_delay_ms"),
        request_retry_max_delay_ms: integer("request_retry_max_delay_ms"),
        stream_max_retries: integer("stream_max_retries"),
        stream_idle_timeout_ms: integer("stream_idle_timeout_ms"),
        editable_fields,
        origin: Some(app_server_protocol::ConfigLayerMetadata {
            name: layer.name.clone(), version: layer.version.clone(),
        }),
        readonly_reason: if !simple { Some("Advanced or sensitive fields; edit the source file.".into()) }
            else if !owned { Some("Provider belongs to another configuration source.".into()) }
            else { layer.disabled_reason.clone() },
    }
}

async fn target_readonly_reason(path: &AbsolutePathBuf) -> Option<String> {
    for component in path.as_path().ancestors() {
        match tokio::fs::symlink_metadata(component).await {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Some("Configuration source resolves through a symlink; open the source file.".into());
            }
            Ok(metadata) if metadata.permissions().readonly() => {
                return Some("Configuration source is read-only.".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Some("Configuration source access could not be verified.".into()),
        }
    }
    None
}

impl ConfigRequestProcessor {
    pub(crate) async fn workspace_write(
        &self,
        params: app_server_protocol::ConfigWorkspaceWriteParams,
    ) -> Result<ConfigWriteResponse, JSONRPCErrorError> {
        // User defaults apply to every live thread, so a successful User-scope
        // save refreshes running threads (and MCP servers) the same way a
        // config/batchWrite does. Thread-scope saves only touch that thread's
        // project layer and are picked up on the next load.
        let is_user_scope = params.scope == ConfigWorkspaceScope::User;
        let response = self
            .config_manager
            .workspace_write(params, self.reload_runtime.clone())
            .await
            .map_err(map_error)
            .map_err(safe_workspace_error)?;
        if is_user_scope {
            self.reload_user_config().await;
            self.handle_config_mutation();
        }
        Ok(response)
    }

    pub(crate) async fn workspace_read(
        &self,
        params: ConfigWorkspaceReadParams,
    ) -> Result<ConfigWorkspaceReadResponse, JSONRPCErrorError> {
        self.workspace_read_inner(params).await.map_err(safe_workspace_error)
    }

    #[cfg(test)]
    async fn workspace_read_inner(
        &self,
        params: ConfigWorkspaceReadParams,
    ) -> Result<ConfigWorkspaceReadResponse, JSONRPCErrorError> {
        self.workspace_read_with_hook(params, || {}).await
    }

    #[cfg(not(test))]
    async fn workspace_read_inner(
        &self,
        params: ConfigWorkspaceReadParams,
    ) -> Result<ConfigWorkspaceReadResponse, JSONRPCErrorError> {
        self.workspace_read_with_hook(params).await
    }

    #[cfg(test)]
    pub(super) async fn workspace_read_prepared(
        &self,
        params: ConfigWorkspaceReadParams,
        before_capture: impl FnOnce(),
    ) -> Result<ConfigWorkspaceReadResponse, JSONRPCErrorError> {
        self.workspace_read_with_hook(params, before_capture).await
    }

    async fn workspace_read_with_hook(
        &self,
        params: ConfigWorkspaceReadParams,
        #[cfg(test)] before_capture: impl FnOnce(),
    ) -> Result<ConfigWorkspaceReadResponse, JSONRPCErrorError> {
        let context = match params.thread_id {
            Some(id) => self.reload_runtime.config_workspace_context(id).await?,
            None => ConfigWorkspaceContext {
                thread_id: None, cwd: None, cwd_identity: None, filesystem: None,
                unavailable_reason: Some("No thread selected.".into()),
            },
        };
        let verified_cwd = context.unavailable_reason.is_none().then(|| context.cwd.clone()).flatten();
        let scope_available = params.scope == ConfigWorkspaceScope::User || verified_cwd.is_some();
        // A successful remote `/models` refresh may have recorded an
        // authoritative catalog; prune stale `model_options` before projecting
        // this read so the workspace reflects the cleaned file. Never fetches.
        match self
            .config_manager
            .load_latest_config(verified_cwd.as_ref().map(|cwd| cwd.as_path().to_path_buf()))
            .await
        {
            Ok(config) => {
                self.config_manager
                    .prune_stale_model_options_from_remote_catalog(&config)
                    .await;
            }
            Err(err) => {
                tracing::warn!(
                    "failed to reload config before pruning stale model options: {err}"
                );
            }
        }
        let mut layers = self.config_manager.load_config_layers(verified_cwd.clone()).await
            .map_err(|error| internal_error(format!("Failed to read config context: {error}")))?;
        #[cfg(test)]
        before_capture();
        let mut protected_snapshot = None;
        let mut protection_unavailable = false;
        if params.scope == ConfigWorkspaceScope::Thread && scope_available {
            let candidate = layers.get_layers(ConfigLayerStackOrdering::HighestPrecedenceFirst, true)
                .into_iter().find(|layer| matches!(layer.name, ConfigLayerSource::Project { .. }))
                .and_then(|layer| config_layer_path(layer).map(|path| (path, layer.name.clone())));
            if let Some((path, source)) = candidate {
                let captured_path = path.clone();
                let captured = tokio::task::spawn_blocking(move || {
                    config_service::RestrictedConfigTarget::open(captured_path.as_path())
                }).await.map_err(|error| internal_error(error.to_string()))?;
                match captured {
                    Err(_) => protection_unavailable = true,
                    Ok(capability) => {
                        // Reload all projections after capture, then prove the
                        // captured source stayed unchanged through that load.
                        layers = self.config_manager.load_config_layers(verified_cwd.clone()).await
                            .map_err(|error| internal_error(error.to_string()))?;
                        let selected = layers.get_layers(ConfigLayerStackOrdering::HighestPrecedenceFirst, true)
                            .into_iter().find(|layer| matches!(layer.name, ConfigLayerSource::Project { .. }));
                        if selected.is_none_or(|layer| layer.name != source || config_layer_path(layer).as_ref() != Some(&path)) {
                            return Err(config_write_error(ConfigWriteErrorCode::ConfigVersionConflict, "Thread configuration target changed while reading."));
                        }
                        let snapshot = tokio::task::spawn_blocking(move || {
                            capability.revalidate()?;
                            let raw: toml::Value = if capability.contents().is_empty() {
                                toml::Value::Table(Default::default())
                            } else {
                                toml::from_str(capability.contents()).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?
                            };
                            Ok::<_, std::io::Error>((
                                ConfigLayerEntry::new(source, raw).version,
                                capability.exists(), capability.identity()?,
                            ))
                        }).await.map_err(|error| internal_error(error.to_string()))?
                            .map_err(|_| config_write_error(ConfigWriteErrorCode::ConfigVersionConflict, "Thread configuration changed while reading."))?;
                        protected_snapshot = Some(snapshot);
                    }
                }
            }
        }
        let base_user = if params.scope == ConfigWorkspaceScope::User {
            let captured = self.config_manager.workspace_base_user_layer().await.map_err(map_error)?;
            layers = self.config_manager.load_config_layers(verified_cwd.clone()).await
                .map_err(|error| internal_error(error.to_string()))?;
            let check = self.config_manager.workspace_base_user_layer().await.map_err(map_error)?;
            if captured.0.version != check.0.version || captured.1 != check.1 {
                return Err(config_write_error(ConfigWriteErrorCode::ConfigVersionConflict, "User configuration changed while reading."));
            }
            Some(captured)
        } else { None };
        let selected_layer = match params.scope {
            ConfigWorkspaceScope::User => base_user.as_ref().map(|(layer, _)| layer),
            ConfigWorkspaceScope::Thread => layers
                .get_layers(ConfigLayerStackOrdering::HighestPrecedenceFirst, true)
                .into_iter().find(|layer| matches!(layer.name, ConfigLayerSource::Project { .. })),
        }.filter(|_| scope_available);
        let mut target = if let Some(layer) = selected_layer {
            let path = config_layer_path(layer).expect("selected file layer");
            let exists = base_user.as_ref().map(|(_, exists)| *exists)
                .or_else(|| protected_snapshot.as_ref().map(|(_, exists, _)| *exists))
                .unwrap_or(false);
            let readonly_reason = match &layer.disabled_reason {
                    Some(reason) => Some(reason.clone()),
                    None if params.scope == ConfigWorkspaceScope::User => {
                        tokio::fs::metadata(path.as_path()).await.ok()
                            .filter(|metadata| metadata.permissions().readonly())
                            .map(|_| "Configuration source is read-only.".into())
                    }
                    None => target_readonly_reason(&path).await,
                };
            Some(ConfigWorkspaceTarget {
                path, version: layer.version.clone(), exists, identity: None, readonly_reason,
            })
        } else {
            None
        };
        if let Some(target) = target.as_mut() {
            if let Some((version, exists, identity)) = protected_snapshot {
                target.version = version;
                target.exists = exists;
                target.identity = Some(identity);
            } else if protection_unavailable {
                target.readonly_reason = Some("Protected filesystem access is unavailable for this source.".into());
            }
        }
        let effective = layers.effective_config();
        let values = selected_layer.map(|layer| form_values(&layer.config)).unwrap_or_default();
        let effective_values = form_values(&effective);
        let mut inherited = toml::Value::Table(Default::default());
        for layer in layers.get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, false) {
            if selected_layer.is_some_and(|selected| selected.name == layer.name) {
                let mut without_fields = layer.config.clone();
                if let Some(table) = without_fields.as_table_mut() {
                    for field in FORM_FIELDS { table.remove(*field); }
                }
                config_service::merge_toml_values(&mut inherited, &without_fields);
            } else {
                config_service::merge_toml_values(&mut inherited, &layer.config);
            }
        }
        let inherited_values = form_values(&inherited);
        let mut providers = BTreeMap::new();
        let builtins = model_service_api::built_in_model_providers(None);
        for (id, provider) in &builtins {
            providers.insert(id.clone(), ConfigWorkspaceProvider {
                id: id.clone(), name: Some(provider.name.clone()), base_url: None, wire_api: None, env_key: None,
                request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None,
                stream_max_retries: None, stream_idle_timeout_ms: None,
                origin: None, readonly_reason: Some("Built-in provider".into()),
                editable_fields: Vec::new(),
            });
        }
        for layer in layers.get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, false) {
            let Some(entries) = layer.config.get("model_providers").and_then(toml::Value::as_table) else {
                continue;
            };
            for (id, provider) in entries {
                let owned = matches!(layer.name, ConfigLayerSource::User { .. })
                    && selected_layer.is_some_and(|selected| selected.name == layer.name)
                    && params.scope == ConfigWorkspaceScope::User
                    && !builtins.contains_key(id);
                providers.insert(id.clone(), project_provider(id, provider, layer, owned));
            }
        }
        let cfg: ConfigToml = effective.try_into()
            .map_err(|error| internal_error(format!("Invalid config context: {error}")))?;
        for option in &cfg.model_options {
            if option.has_inline_provider_config() && !providers.contains_key(&option.provider) {
                providers.insert(option.provider.clone(), ConfigWorkspaceProvider {
                    id: option.provider.clone(), name: Some(option.provider.clone()),
                    base_url: None, wire_api: None, env_key: None,
                    request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None,
                    stream_max_retries: None, stream_idle_timeout_ms: None,
                    origin: layers.origins().get("model_options").cloned(),
                    readonly_reason: Some("Provider derived from inline model configuration.".into()),
                    editable_fields: Vec::new(),
                });
            }
        }
        let mut provider_rows: Vec<_> = providers.into_values().collect();
        if let Some((base, _)) = &base_user
            && let Some(registry) = base.config.get("model_providers").and_then(toml::Value::as_table)
        {
            for (id, provider) in registry {
                let owned = !builtins.contains_key(id);
                let row = project_provider(id, provider, base, owned);
                if let Some(existing) = provider_rows.iter_mut().find(|existing| {
                    existing.id == *id && existing.origin.as_ref().is_some_and(|origin| origin.name == base.name)
                }) {
                    *existing = row;
                } else { provider_rows.push(row); }
            }
        }
        // Same config load the composer's `model/list` uses, so the catalog
        // reflects the live provider registry and configured `model_catalog`.
        let catalog_config = self.load_latest_config(verified_cwd.as_ref().map(|cwd| cwd.as_path().to_path_buf()))
            .await
            .ok();
        // The resolved `model_provider_id` (profile override or the default
        // `openai`) is the provider the runtime actually uses, so its catalog
        // rows are emitted first even when the selected layer omits
        // `model_provider`.
        let (provider_catalog, active_provider) = match catalog_config {
            Some(config) => {
                let active = config.model_provider_id.clone();
                let catalog = self.reload_runtime.workspace_provider_catalog(&config).await;
                (catalog, Some(active))
            }
            None => (BTreeMap::new(), cfg.model_provider.clone()),
        };
        let model_options = project_model_options(
            selected_layer,
            &provider_catalog,
            active_provider.as_deref(),
            target.as_ref().and_then(|target| target.readonly_reason.clone()),
            params.scope == ConfigWorkspaceScope::User,
        );
        let defaults = form_defaults(&provider_catalog, active_provider.as_deref());
        let compact_cfg: ConfigToml = if params.scope == ConfigWorkspaceScope::User {
            config_service::ConfigLayerStack::new(
                layers.get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, true)
                    .into_iter().filter(|layer| !matches!(layer.name, ConfigLayerSource::Project { .. }))
                    .cloned().collect(),
                layers.requirements().clone(), layers.requirements_toml().clone(),
            ).map_err(|error| internal_error(error.to_string()))?
                .effective_config().try_into()
                .map_err(|error| internal_error(format!("Invalid User compact configuration: {error}")))?
        } else { cfg };
        let profile = compact_cfg.get_config_profile(None)
            .map_err(|error| internal_error(format!("Invalid config profile: {error}")))?;
        let inline = compact_cfg.compact_prompt.clone().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        let explicit = profile.experimental_compact_prompt_file.as_ref()
            .or(compact_cfg.experimental_compact_prompt_file.as_ref());
        let home = AbsolutePathBuf::from_absolute_path(self.config_manager.codex_home())
            .map_err(|error| internal_error(error.to_string()))?;
        let mut compact_error = None;
        let compact_preview = if params.scope == ConfigWorkspaceScope::Thread && verified_cwd.is_none() {
            None
        } else {
            let resolution = Config::resolve_compact_prompt_preview(
                exec_server::LOCAL_FS.as_ref(), inline, explicit,
                verified_cwd.as_ref().filter(|_| params.scope == ConfigWorkspaceScope::Thread), &home,
            ).await;
            match resolution {
            Err(_) => {
                compact_error = Some("Compact preview is unavailable. Check the source file and retry.".into());
                None
            }
            Ok((_, CompactPromptSource::BuiltIn)) if params.scope == ConfigWorkspaceScope::User => {
                compact_error = Some("Missing User Compact source.".into());
                None
            }
            Ok((text, source)) => {
            let (source, path) = match source {
                CompactPromptSource::Inline => (ConfigWorkspaceCompactSource::Inline, None),
                CompactPromptSource::ExplicitFile(path) => (ConfigWorkspaceCompactSource::ExplicitFile, Some(path)),
                CompactPromptSource::WorkspaceFile(path) => (ConfigWorkspaceCompactSource::WorkspaceFile, Some(path)),
                CompactPromptSource::UserFile(path) => (ConfigWorkspaceCompactSource::UserFile, Some(path)),
                CompactPromptSource::BuiltIn => (ConfigWorkspaceCompactSource::BuiltIn, None),
            };
            let text = if source == ConfigWorkspaceCompactSource::BuiltIn {
                Some(thread_service::compact::SUMMARIZATION_PROMPT.to_owned())
            } else { text };
            Some(ConfigWorkspaceCompactPreview { source, path, text })
            }
            }
        };
        let (instructions, skills) = self.workspace_resources(
            params.scope, verified_cwd.as_ref(), &home, &layers,
        ).await;
        if let Some(id) = &context.thread_id {
            let current = self.reload_runtime.config_workspace_context(id.clone()).await?;
            if current != context {
                return Err(config_write_error(ConfigWriteErrorCode::ConfigVersionConflict, "Thread configuration context changed while reading."));
            }
        }
        Ok(ConfigWorkspaceReadResponse {
            context, target, values, effective_values, inherited_values, defaults,
            origins: layers.origins().into_iter().filter(|(key, _)| FORM_FIELDS.contains(&key.as_str())).collect(),
            providers: provider_rows, model_options, compact_preview, compact_error, instructions, skills,
        })
    }

    async fn workspace_resources(
        &self,
        scope: ConfigWorkspaceScope,
        cwd: Option<&AbsolutePathBuf>,
        home: &AbsolutePathBuf,
        layers: &config_service::ConfigLayerStack,
    ) -> (app_server_protocol::ConfigWorkspaceResources, app_server_protocol::ConfigWorkspaceResources) {
        use app_server_protocol::{ConfigWorkspaceResource, ConfigWorkspaceResources};
        let empty = || ConfigWorkspaceResources {
            sources: vec![], roots: vec![], unavailable_reason: None, omissions: vec![],
        };
        let mut instructions = empty();
        let mut skills = empty();
        let project = scope == ConfigWorkspaceScope::Thread;
        if project && cwd.is_none() {
            instructions.unavailable_reason = Some("Thread filesystem context is unavailable.".into());
            skills.unavailable_reason = instructions.unavailable_reason.clone();
            return (instructions, skills);
        }
        let resource_stack = match config_service::ConfigLayerStack::new(
            layers.get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, true)
                .into_iter().filter(|layer| project || !matches!(layer.name, ConfigLayerSource::Project { .. }))
                .cloned().collect(),
            layers.requirements().clone(), layers.requirements_toml().clone(),
        ) {
            Ok(stack) => stack,
            Err(_) => {
                instructions.unavailable_reason = Some("Resource configuration layers could not be resolved.".into());
                skills.unavailable_reason = instructions.unavailable_reason.clone();
                return (instructions, skills);
            }
        };
        let resource_cfg: Result<ConfigToml, _> = resource_stack.effective_config().try_into();
        let paths = if project {
            match self.load_latest_config(cwd.map(|path| path.as_path().to_path_buf())).await {
                Ok(config) => thread_service::AgentsMdManager::new(&config)
                    .instruction_sources(exec_server::LOCAL_FS.as_ref()).await,
                Err(_) => {
                    instructions.unavailable_reason = Some("Instruction configuration could not be resolved.".into());
                    vec![]
                }
            }
        } else {
            instructions.roots.push(home.join("instructions"));
            instructions.omissions.push("Repository instruction candidates are omitted in User-only discovery.".into());
            let configured = match &resource_cfg {
                Ok(cfg) => cfg.instruction_files.clone().unwrap_or_default(),
                Err(_) => {
                    instructions.unavailable_reason = Some("Configured User instruction files could not be resolved.".into());
                    vec![]
                }
            };
            thread_service::AgentsMdManager::user_instruction_sources(
                exec_server::LOCAL_FS.as_ref(), home, &configured,
            ).await.unwrap_or_else(|_| {
                instructions.unavailable_reason = Some("Some User instruction sources could not be inspected.".into());
                vec![]
            })
        };
        instructions.omissions.push("Instruction discovery is best effort; unreadable or empty files may be omitted. This is not historical injection evidence.".into());
        instructions.sources = paths.into_iter().map(|path| ConfigWorkspaceResource {
            name: path.as_path().file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(), path, enabled: true,
        }).collect();
        let stack = thread_service::config::skill_config_layer_stack_from_config_layer_stack(&resource_stack);
        let bundled = skill_service_api::bundled_skills_enabled_from_stack(&stack);
        let mut input = skill_service_api::SkillsLoadInput::new(
            cwd.cloned().unwrap_or_else(|| home.clone()), stack, bundled,
        );
        input.include_project_sources = project;
        skills.omissions.push("Disk discovery is best effort; inaccessible roots may be omitted. This does not prove which skills a running thread loaded.".into());
        skills.roots = self.skill_service.skill_root_paths_for_config(
            &input, None,
        ).await;
        let outcome = self.skill_service.skills_for_cwd(
            &input, true, None,
        ).await;
        if !outcome.errors.is_empty() {
            skills.omissions.push("Some skill sources could not be read or validated; inspect their source files.".into());
        }
        skills.sources = outcome.skills.iter().map(|skill| ConfigWorkspaceResource {
            path: skill.path_to_skills_md.clone(), name: skill.name.clone(),
            enabled: outcome.is_skill_enabled(skill),
        }).collect();
        (instructions, skills)
    }
}

#[cfg(test)]
mod model_options_tests {
    use super::*;
    use app_server_protocol::{ConfigWorkspaceModelSource, Model};

    fn catalog_model(provider: &str, model: &str, context: i64, max: i64) -> Model {
        Model {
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

    fn catalog(entries: &[(&str, &str, i64, i64)]) -> BTreeMap<String, Vec<Model>> {
        let mut catalog: BTreeMap<String, Vec<Model>> = BTreeMap::new();
        for (provider, model, context, max) in entries {
            catalog
                .entry((*provider).into())
                .or_default()
                .push(catalog_model(provider, model, *context, *max));
        }
        catalog
    }

    fn user_layer(config: &str) -> ConfigLayerEntry {
        let file = AbsolutePathBuf::from_absolute_path("/tmp/config.toml").expect("absolute path");
        ConfigLayerEntry::new(
            ConfigLayerSource::User { file, profile: None },
            toml::from_str::<toml::Value>(config).expect("valid toml"),
        )
    }

    /// Every provider's own live catalog is projected, not just the active
    /// provider, so switching providers in the config UI shows that provider's
    /// real models. The active provider's rows come first.
    #[test]
    fn projects_each_provider_live_catalog_with_active_provider_first() {
        let layer = user_layer(
            r#"
model_provider = "traex"
"#,
        );
        let provider_catalog = catalog(&[
            ("openai", "gpt-5.4", 272_000, 1_000_000),
            ("traex", "DeepSeek-V4.1-Flash-1214", 500_000, 500_000),
            ("ark", "ep-20261105152702-dhzxm", 128_000, 128_000),
        ]);
        let rows = project_model_options(
            Some(&layer),
            &provider_catalog,
            Some("traex"),
            None,
            /*user_scope*/ true,
        );
        let providers: Vec<&str> = rows.iter().map(|row| row.provider.as_str()).collect();
        assert_eq!(providers, vec!["traex", "ark", "openai"]);
        let traex = &rows[0];
        assert_eq!(traex.model, "DeepSeek-V4.1-Flash-1214");
        assert_eq!(traex.source, Some(ConfigWorkspaceModelSource::Catalog));
        assert_eq!(traex.catalog_context_window, Some(500_000));
        assert_eq!(traex.catalog_max_context_window, Some(500_000));
        assert!(traex.index.is_none());
        assert_eq!(rows[1].provider, "ark");
        assert_eq!(rows[1].model, "ep-20261105152702-dhzxm");
        assert_eq!(rows[2].provider, "openai");
        assert_eq!(rows[2].model, "gpt-5.4");
    }

    /// A configured `model_options` entry that matches a catalog slug
    /// (case-sensitive, same as the runtime `slug == model` match) is folded
    /// into that catalog row as an Override, not duplicated.
    #[test]
    fn configured_entry_matching_catalog_slug_is_merged_as_override() {
        let layer = user_layer(
            r#"
model_provider = "traex"

[[model_options]]
model = "gpt-6.1-sol"
provider = "traex"
context_window = 123456
"#,
        );
        let provider_catalog = catalog(&[("traex", "gpt-6.1-sol", 475_000, 500_000)]);
        let rows = project_model_options(Some(&layer), &provider_catalog, Some("traex"), None, true);

        let matching: Vec<_> = rows
            .iter()
            .filter(|row| row.model == "gpt-6.1-sol")
            .collect();
        assert_eq!(matching.len(), 1, "catalog + configured must not duplicate");
        let row = matching[0];
        assert_eq!(row.source, Some(ConfigWorkspaceModelSource::Override));
        assert_eq!(row.provider, "traex");
        assert_eq!(row.index, Some(0));
        // The configured context_window is surfaced, catalog values still shown.
        assert_eq!(row.context_window, Some(123456));
        assert!(row.catalog_context_window.is_some());
    }

    /// A configured entry whose model differs from the catalog slug only by
    /// case is NOT the same model at runtime (`slug == model` is exact), so it
    /// stays a separate Configured row rather than being merged case-insensitively.
    #[test]
    fn configured_entry_with_different_case_is_kept_separate() {
        let layer = user_layer(
            r#"
model_provider = "traex"

[[model_options]]
model = "GPT-6.1-Sol"
provider = "traex"
"#,
        );
        let provider_catalog = catalog(&[("traex", "gpt-6.1-sol", 475_000, 500_000)]);
        let rows = project_model_options(Some(&layer), &provider_catalog, Some("traex"), None, true);

        let configured: Vec<_> = rows
            .iter()
            .filter(|row| row.source == Some(ConfigWorkspaceModelSource::Configured))
            .collect();
        assert_eq!(configured.len(), 1);
        assert_eq!(configured[0].model, "GPT-6.1-Sol");
        assert_eq!(configured[0].provider, "traex");
        // The lowercase catalog row is still present separately.
        assert!(
            rows.iter()
                .any(|row| row.model == "gpt-6.1-sol"
                    && row.source == Some(ConfigWorkspaceModelSource::Catalog))
        );
    }

    #[test]
    fn form_defaults_include_static_defaults_and_catalog_model() {
        let mut provider_catalog = catalog(&[
            ("openai", "gpt-5.4", 272_000, 1_000_000),
            ("traex", "DeepSeek-V4.1-Flash-1214", 500_000, 500_000),
        ]);
        provider_catalog.get_mut("openai").unwrap()[0].is_default = true;
        let defaults = form_defaults(&provider_catalog, Some("traex"));
        assert_eq!(defaults.get("model_provider"), Some(&serde_json::json!("openai")));
        assert_eq!(defaults.get("model_verbosity"), Some(&serde_json::json!("medium")));
        assert_eq!(defaults.get("approval_policy"), Some(&serde_json::json!("on-request")));
        assert_eq!(defaults.get("sandbox_mode"), Some(&serde_json::json!("read-only")));
        assert_eq!(defaults.get("web_search"), Some(&serde_json::json!("cached")));
        assert_eq!(defaults.get("personality"), Some(&serde_json::json!("none")));
        assert_eq!(
            defaults.get("model_auto_compact_ratio"),
            Some(&serde_json::json!(config_types::DEFAULT_AUTO_COMPACT_RATIO)),
        );
        assert_eq!(defaults.get("model"), Some(&serde_json::json!("gpt-5.4")));
        assert_eq!(defaults.get("model_reasoning_effort"), Some(&serde_json::json!("medium")));
        assert!(!defaults.contains_key("image_provider"));
    }

    #[test]
    fn default_model_prefers_default_then_active_provider_first_visible() {
        let provider_catalog = catalog(&[
            ("ark", "ark-model", 128_000, 128_000),
            ("traex", "traex-model", 128_000, 128_000),
        ]);
        assert_eq!(
            default_model_from_catalog(&provider_catalog, Some("traex"))
                .map(|model| model.model.as_str()),
            Some("traex-model"),
        );
        assert_eq!(
            default_model_from_catalog(&provider_catalog, Some("openai"))
                .map(|model| model.model.as_str()),
            Some("ark-model"),
        );
        let mut hidden_first = catalog(&[
            ("traex", "hidden", 128_000, 128_000),
            ("traex", "visible", 128_000, 128_000),
        ]);
        hidden_first.get_mut("traex").unwrap()[0].hidden = true;
        assert_eq!(
            default_model_from_catalog(&hidden_first, Some("traex"))
                .map(|model| model.model.as_str()),
            Some("visible"),
        );
        assert!(default_model_from_catalog(&BTreeMap::new(), Some("traex")).is_none());
    }

    #[test]
    fn form_defaults_without_catalog_omit_model_defaults() {
        let defaults = form_defaults(&BTreeMap::new(), None);
        assert!(!defaults.contains_key("model"));
        assert!(!defaults.contains_key("model_reasoning_effort"));
        assert_eq!(defaults.get("model_provider"), Some(&serde_json::json!("openai")));
    }
}
