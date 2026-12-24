use crate::config_manager::ConfigManager;
use app_server_protocol::Config as ApiConfig;
use app_server_protocol::ConfigBatchWriteParams;
use app_server_protocol::ConfigLayerMetadata;
use app_server_protocol::ConfigLayerSource;
use app_server_protocol::ConfigReadParams;
use app_server_protocol::ConfigReadResponse;
use app_server_protocol::ConfigValueWriteParams;
use app_server_protocol::ConfigWriteErrorCode;
use app_server_protocol::ConfigWriteResponse;
use app_server_protocol::MergeStrategy;
use app_server_protocol::OverriddenMetadata;
use app_server_protocol::WriteStatus;
use config_toml::config_toml::ConfigToml;
use config_toml::deserialize_config_toml_with_base;
use config_types::CONFIG_TOML_FILE;
use utils_absolute_path::AbsolutePathBuf;
use config_service::ConfigLayerEntry;
use config_service::ConfigLayerStack;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigRequirementsToml;
use config_service::merge_toml_values;
use serde_json::Value as JsonValue;
use std::borrow::Cow;
use std::path::Path;
use std::path::PathBuf;
use thiserror::Error;
use thread_service::config::Config;
use thread_service::config::edit::ConfigEdit;
use thread_service::config::edit::ConfigEditsBuilder;
use thread_service::config::validate_feature_requirements_for_config_toml;
use thread_service::path_utils;
use thread_service::path_utils::SymlinkWritePaths;
use thread_service::path_utils::resolve_symlink_write_paths;
use tokio::task;
use toml::Value as TomlValue;
use toml_edit::Item as TomlItem;

#[path = "config_manager_workspace.rs"]
mod workspace;

/// Legacy per-model capacity keys that no longer have a config override.
///
/// They are not written any more, but an older `model_options` row may still
/// carry them. Such a row stays editable as a basic row (only these keys plus
/// `model`/`provider`/`context_window`) and saving it drops the legacy keys
/// instead of demoting it to "advanced".
pub(crate) const LEGACY_MODEL_OPTION_CAPACITY_KEYS: &[&str] = &[
    "max_context_window",
    "auto_compact_token_limit",
    "auto_compact_byte_limit",
    "max_request_bytes",
];

/// True when `key` is one of the removable legacy per-model capacity keys.
pub(crate) fn is_legacy_model_option_capacity_key(key: &str) -> bool {
    LEGACY_MODEL_OPTION_CAPACITY_KEYS.contains(&key)
}

/// Resolve the on-disk file for a configuration layer that is editable here.
pub(crate) fn config_layer_path(layer: &ConfigLayerEntry) -> Option<AbsolutePathBuf> {
    match &layer.name {
        ConfigLayerSource::User { file, .. } => Some(file.clone()),
        ConfigLayerSource::Project { dot_codex_folder } => Some(dot_codex_folder.join(CONFIG_TOML_FILE)),
        _ => None,
    }
}

#[derive(Debug, Error)]
pub(crate) enum ConfigManagerError {
    #[error("{message}")]
    Write {
        code: ConfigWriteErrorCode,
        message: String,
    },

    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("{context}: {source}")]
    Json {
        context: &'static str,
        #[source]
        source: serde_json::Error,
    },

    #[error("{context}: {source}")]
    Toml {
        context: &'static str,
        #[source]
        source: toml::de::Error,
    },

    #[error("{context}: {source}")]
    Anyhow {
        context: &'static str,
        #[source]
        source: anyhow::Error,
    },
}

impl ConfigManagerError {
    fn write(code: ConfigWriteErrorCode, message: impl Into<String>) -> Self {
        Self::Write {
            code,
            message: message.into(),
        }
    }

    fn io(context: &'static str, source: std::io::Error) -> Self {
        Self::Io { context, source }
    }

    fn json(context: &'static str, source: serde_json::Error) -> Self {
        Self::Json { context, source }
    }

    fn toml(context: &'static str, source: toml::de::Error) -> Self {
        Self::Toml { context, source }
    }

    fn anyhow(context: &'static str, source: anyhow::Error) -> Self {
        Self::Anyhow { context, source }
    }

    pub(crate) fn write_error_code(&self) -> Option<ConfigWriteErrorCode> {
        match self {
            Self::Write { code, .. } => Some(code.clone()),
            _ => None,
        }
    }
}

struct ConfigWriteEdit {
    key_path: String,
    segments: Option<Vec<String>>,
    value: JsonValue,
    merge_strategy: MergeStrategy,
}

struct ConfigWriteRequest {
    file_path: Option<String>,
    expected_version: Option<String>,
    edits: Vec<ConfigWriteEdit>,
}

impl ConfigWriteRequest {
    fn single(params: ConfigValueWriteParams) -> Self {
        Self {
            file_path: params.file_path,
            expected_version: params.expected_version,
            edits: vec![ConfigWriteEdit {
                key_path: params.key_path,
                segments: None,
                value: params.value,
                merge_strategy: params.merge_strategy,
            }],
        }
    }

    fn batch(params: ConfigBatchWriteParams) -> Self {
        Self {
            file_path: params.file_path,
            expected_version: params.expected_version,
            edits: params
                .edits
                .into_iter()
                .map(|edit| ConfigWriteEdit {
                    key_path: edit.key_path,
                    segments: None,
                    value: edit.value,
                    merge_strategy: edit.merge_strategy,
                })
                .collect(),
        }
    }
}

struct ConfigWriteTarget {
    path: AbsolutePathBuf,
}

impl ConfigWriteTarget {
    fn resolve(
        file_path: Option<String>,
        allowed_path: AbsolutePathBuf,
    ) -> Result<Self, ConfigManagerError> {
        let provided_path = match file_path {
            Some(path) => AbsolutePathBuf::from_absolute_path(PathBuf::from(path))
                .map_err(|err| ConfigManagerError::io("failed to resolve user config path", err))?,
            None => allowed_path.clone(),
        };

        if !paths_match(&allowed_path, &provided_path) {
            return Err(ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigLayerReadonly,
                "Only writes to the user config are allowed",
            ));
        }

        Ok(Self {
            path: provided_path,
        })
    }
}

struct ConfigWritePlan {
    user_config: TomlValue,
    parsed_segments: Vec<Vec<String>>,
    config_edits: Vec<ConfigEdit>,
}

impl ConfigWritePlan {
    fn new(user_config: TomlValue) -> Self {
        Self {
            user_config,
            parsed_segments: Vec::new(),
            config_edits: Vec::new(),
        }
    }

    fn apply_edits(mut self, edits: Vec<ConfigWriteEdit>) -> Result<Self, ConfigManagerError> {
        for edit in edits {
            self.apply_edit(edit)?;
        }
        Ok(self)
    }

    fn apply_edit(&mut self, edit: ConfigWriteEdit) -> Result<(), ConfigManagerError> {
        let ConfigWriteEdit {
            key_path,
            segments,
            value,
            merge_strategy,
        } = edit;
        let segments = segments.map(Ok).unwrap_or_else(|| parse_key_path(&key_path)).map_err(|message| {
            ConfigManagerError::write(ConfigWriteErrorCode::ConfigValidationError, message)
        })?;
        let original_value = value_at_path(&self.user_config, &segments).cloned();
        let parsed_value = parse_value(value).map_err(|message| {
            ConfigManagerError::write(ConfigWriteErrorCode::ConfigValidationError, message)
        })?;

        apply_merge(
            &mut self.user_config,
            &segments,
            parsed_value.as_ref(),
            merge_strategy,
        )
        .map_err(|err| match err {
            MergeError::Validation(message) => {
                ConfigManagerError::write(ConfigWriteErrorCode::ConfigValidationError, message)
            }
        })?;

        let updated_value = value_at_path(&self.user_config, &segments).cloned();
        if original_value != updated_value {
            let edit = match updated_value {
                Some(value) => ConfigEdit::SetPath {
                    segments: segments.clone(),
                    value: toml_value_to_item(&value).map_err(|err| {
                        ConfigManagerError::anyhow("failed to build config edits", err)
                    })?,
                },
                None => ConfigEdit::ClearPath {
                    segments: segments.clone(),
                },
            };
            self.config_edits.push(edit);
        }

        self.parsed_segments.push(segments);
        Ok(())
    }
}

impl ConfigManager {
    pub(crate) async fn read(
        &self,
        params: ConfigReadParams,
    ) -> Result<ConfigReadResponse, ConfigManagerError> {
        let layers = match params.cwd.as_deref() {
            Some(cwd) => {
                let cwd = AbsolutePathBuf::try_from(PathBuf::from(cwd)).map_err(|err| {
                    ConfigManagerError::io("failed to resolve config cwd to an absolute path", err)
                })?;
                self.load_config_layers(Some(cwd)).await.map_err(|err| {
                    ConfigManagerError::io("failed to read configuration layers", err)
                })?
            }
            None => self.load_thread_agnostic_config().await.map_err(|err| {
                ConfigManagerError::io("failed to read configuration layers", err)
            })?,
        };

        let effective = layers.effective_config();

        let effective_config_toml: ConfigToml = effective
            .try_into()
            .map_err(|err| ConfigManagerError::toml("invalid configuration", err))?;

        let json_value = serde_json::to_value(&effective_config_toml)
            .map_err(|err| ConfigManagerError::json("failed to serialize configuration", err))?;
        let config: ApiConfig = serde_json::from_value(json_value)
            .map_err(|err| ConfigManagerError::json("failed to deserialize configuration", err))?;

        Ok(ConfigReadResponse {
            config,
            origins: layers.origins(),
            layers: params.include_layers.then(|| {
                layers
                    .get_layers(
                        ConfigLayerStackOrdering::HighestPrecedenceFirst,
                        /*include_disabled*/ true,
                    )
                    .iter()
                    .map(|layer| layer.as_layer())
                    .collect()
            }),
        })
    }

    pub(crate) async fn read_requirements(
        &self,
    ) -> Result<Option<ConfigRequirementsToml>, ConfigManagerError> {
        let layers = self
            .load_thread_agnostic_config()
            .await
            .map_err(|err| ConfigManagerError::io("failed to read configuration layers", err))?;

        let requirements = layers.requirements_toml().clone();
        if requirements.is_empty() {
            Ok(None)
        } else {
            Ok(Some(requirements))
        }
    }

    pub(crate) async fn write_value(
        &self,
        params: ConfigValueWriteParams,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        self.apply_edits(ConfigWriteRequest::single(params)).await
    }

    pub(crate) async fn batch_write(
        &self,
        params: ConfigBatchWriteParams,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        self.apply_edits(ConfigWriteRequest::batch(params)).await
    }

    /// Drop `model_options` rows for `provider_id` whose model is no longer in
    /// the provider's authoritative remote catalog.
    ///
    /// Only rows for this provider are considered; rows for other providers,
    /// the active model, and every other top-level key are left untouched.
    /// Returns the number of removed rows. A write failure is returned to the
    /// caller, which logs it; callers never fail the read path on this.
    pub(crate) async fn prune_stale_model_options(
        &self,
        provider_id: &str,
        remote_slugs: &[String],
        active_model: Option<&str>,
    ) -> Result<usize, ConfigManagerError> {
        if provider_id.is_empty() || remote_slugs.is_empty() {
            return Ok(0);
        }
        let layers = self
            .load_thread_agnostic_config()
            .await
            .map_err(|err| ConfigManagerError::io("failed to load configuration", err))?;
        let Some(user_layer) = layers.get_active_user_layer() else {
            return Ok(0);
        };
        let Some(options) = user_layer
            .config
            .get("model_options")
            .and_then(TomlValue::as_array)
        else {
            return Ok(0);
        };
        let mut kept = Vec::with_capacity(options.len());
        let mut removed = 0usize;
        for option in options {
            let row_provider = option.get("provider").and_then(TomlValue::as_str);
            let row_model = option.get("model").and_then(TomlValue::as_str);
            let stale = row_provider == Some(provider_id)
                && match row_model {
                    Some(model) => {
                        !remote_slugs.iter().any(|slug| slug == model)
                            && active_model != Some(model)
                    }
                    None => false,
                };
            if stale {
                removed += 1;
            } else {
                kept.push(option.clone());
            }
        }
        if removed == 0 {
            return Ok(0);
        }
        let params = ConfigValueWriteParams {
            key_path: "model_options".to_string(),
            value: serde_json::to_value(TomlValue::Array(kept)).map_err(|err| {
                ConfigManagerError::json("failed to serialize model_options", err)
            })?,
            merge_strategy: MergeStrategy::Replace,
            file_path: None,
            expected_version: Some(user_layer.version.clone()),
        };
        self.write_value(params).await?;
        Ok(removed)
    }

    /// Remove every stale `model_options` row for the active provider using the
    /// latest authoritative remote catalog recorded for this codex home.
    ///
    /// A no-op unless a successful, non-empty remote refresh was recorded.
    /// Write failures are logged and swallowed so read paths stay healthy.
    pub(crate) async fn prune_stale_model_options_from_remote_catalog(
        &self,
        config: &Config,
    ) -> usize {
        let active_provider = config.model_provider_id.as_str();
        let active_model = config.model.as_deref();
        let mut provider_ids = config.model_providers.keys().cloned().collect::<Vec<_>>();
        provider_ids.sort();
        let mut removed_total = 0usize;
        for provider_id in provider_ids {
            let Some(snapshot) = model_service::remote_catalog::take_remote_model_catalog(
                self.codex_home(),
                provider_id.as_str(),
            ) else {
                continue;
            };
            let active_model = (provider_id == active_provider).then_some(active_model).flatten();
            match self
                .prune_stale_model_options(
                    provider_id.as_str(),
                    snapshot.slugs.as_slice(),
                    active_model,
                )
                .await
            {
                Ok(removed) => removed_total += removed,
                Err(err) => {
                    tracing::warn!(
                        provider_id,
                        error = %err,
                        "failed to prune stale model_options after remote model catalog refresh"
                    );
                }
            }
        }
        removed_total
    }

    async fn apply_edits(
        &self,
        request: ConfigWriteRequest,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        let manager = self.clone();
        // A disconnected request must not release the lock while the blocking
        // persistence worker is still committing the accepted write.
        tokio::spawn(async move { manager.apply_edits_locked(request).await })
            .await
            .map_err(|err| ConfigManagerError::anyhow("config write task failed", err.into()))?
    }

    async fn apply_edits_locked(
        &self,
        request: ConfigWriteRequest,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        let ConfigWriteRequest {
            file_path,
            expected_version,
            edits,
        } = request;
        let allowed_path = self
            .user_config_path()
            .map_err(|err| ConfigManagerError::io("failed to resolve user config path", err))?;
        let target = ConfigWriteTarget::resolve(file_path, allowed_path.clone())?;
        // Keep the same filesystem lock across reload, version check, validation
        // and commit. Atomic rename alone does not make expected_version a CAS.
        // This coordinates ConfigManager writers in separate app-server processes;
        // external editors that ignore the lock are not serialized by it.
        let write_paths = resolve_symlink_write_paths(target.path.as_path())
            .map_err(|err| ConfigManagerError::io("failed to resolve config write target", err))?;
        let _write_lock = acquire_config_write_lock(write_paths.write_path.clone()).await?;
        let locked_paths = resolve_symlink_write_paths(target.path.as_path())
            .map_err(|err| ConfigManagerError::io("failed to resolve locked config target", err))?;
        if locked_paths.write_path != write_paths.write_path {
            return Err(ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigVersionConflict,
                "Configuration target changed while acquiring its write lock.",
            ));
        }

        let layers = self
            .load_thread_agnostic_config()
            .await
            .map_err(|err| ConfigManagerError::io("failed to load configuration", err))?;
        let user_layer = match layers.get_active_user_layer() {
            Some(layer) => Cow::Borrowed(layer),
            None => Cow::Owned(create_empty_user_layer(&allowed_path).await?),
        };

        if let Some(expected) = expected_version.as_deref()
            && expected != user_layer.version
        {
            return Err(ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigVersionConflict,
                "Configuration was modified since last read. Fetch latest version and retry.",
            ));
        }

        let plan = ConfigWritePlan::new(user_layer.config.clone()).apply_edits(edits)?;

        validate_config(&plan.user_config).map_err(|err| {
            ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigValidationError,
                format!("Invalid configuration: {err}"),
            )
        })?;
        let user_config_toml =
            deserialize_config_toml_with_base(plan.user_config.clone(), self.codex_home())
                .map_err(|err| {
                    ConfigManagerError::write(
                        ConfigWriteErrorCode::ConfigValidationError,
                        format!("Invalid configuration: {err}"),
                    )
                })?;
        validate_feature_requirements_for_config_toml(
            &user_config_toml,
            layers.requirements().feature_requirements.as_ref(),
        )
        .map_err(|err| {
            ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigValidationError,
                format!("Invalid configuration: {err}"),
            )
        })?;
        let updated_layers = layers.with_user_config(&target.path, plan.user_config.clone());
        let effective = updated_layers.effective_config();
        validate_config(&effective).map_err(|err| {
            ConfigManagerError::write(
                ConfigWriteErrorCode::ConfigValidationError,
                format!("Invalid configuration: {err}"),
            )
        })?;

        if !plan.config_edits.is_empty() {
            let current_paths = resolve_symlink_write_paths(target.path.as_path())
                .map_err(|err| ConfigManagerError::io("failed to revalidate config target", err))?;
            if current_paths.write_path != write_paths.write_path {
                return Err(ConfigManagerError::write(
                    ConfigWriteErrorCode::ConfigVersionConflict,
                    "Configuration target changed before commit.",
                ));
            }
            ConfigEditsBuilder::for_config_path(&write_paths.write_path)
                .with_edits(plan.config_edits)
                .apply_locked()
                .await
                .map_err(|err| ConfigManagerError::anyhow("failed to persist config.toml", err))?;
        }

        let overridden = first_overridden_edit(&updated_layers, &effective, &plan.parsed_segments);
        let status = overridden
            .as_ref()
            .map(|_| WriteStatus::OkOverridden)
            .unwrap_or(WriteStatus::Ok);

        Ok(ConfigWriteResponse {
            status,
            version: updated_layers
                .get_active_user_layer()
                .ok_or_else(|| {
                    ConfigManagerError::write(
                        ConfigWriteErrorCode::UserLayerNotFound,
                        "user layer not found in updated layers",
                    )
                })?
                .version
                .clone(),
            file_path: target.path,
            overridden_metadata: overridden,
        })
    }

    /// Loads a "thread-agnostic" config, which means the config layers do not
    /// include any in-repo .morpheus/ folders because there is no cwd/project root
    /// associated with this query.
    async fn load_thread_agnostic_config(&self) -> std::io::Result<ConfigLayerStack> {
        self.load_config_layers(/*cwd*/ None).await
    }
}

async fn create_empty_user_layer(
    config_toml: &AbsolutePathBuf,
) -> Result<ConfigLayerEntry, ConfigManagerError> {
    let SymlinkWritePaths {
        read_path,
        write_path: _,
    } = resolve_symlink_write_paths(config_toml.as_path())
        .map_err(|err| ConfigManagerError::io("failed to resolve user config path", err))?;
    let toml_value = match read_path {
        Some(path) => match tokio::fs::read_to_string(&path).await {
            Ok(contents) => toml::from_str(&contents).map_err(|e| {
                ConfigManagerError::toml("failed to parse existing user config.toml", e)
            })?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                TomlValue::Table(toml::map::Map::new())
            }
            Err(err) => {
                return Err(ConfigManagerError::io(
                    "failed to read user config.toml",
                    err,
                ));
            }
        },
        None => TomlValue::Table(toml::map::Map::new()),
    };
    Ok(ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: config_toml.clone(),
            profile: None,
        },
        toml_value,
    ))
}

fn parse_value(value: JsonValue) -> Result<Option<TomlValue>, String> {
    if value.is_null() {
        return Ok(None);
    }

    serde_json::from_value::<TomlValue>(value)
        .map(Some)
        .map_err(|err| format!("invalid value: {err}"))
}

fn parse_key_path(path: &str) -> Result<Vec<String>, String> {
    if path.trim().is_empty() {
        return Err("keyPath must not be empty".to_string());
    }
    Ok(path
        .split('.')
        .map(std::string::ToString::to_string)
        .collect())
}

#[derive(Debug)]
enum MergeError {
    Validation(String),
}

fn apply_merge(
    root: &mut TomlValue,
    segments: &[String],
    value: Option<&TomlValue>,
    strategy: MergeStrategy,
) -> Result<bool, MergeError> {
    let Some(value) = value else {
        return clear_path(root, segments);
    };

    let Some((last, parents)) = segments.split_last() else {
        return Err(MergeError::Validation(
            "keyPath must not be empty".to_string(),
        ));
    };

    let mut current = root;

    for segment in parents {
        match current {
            TomlValue::Table(table) => {
                current = table
                    .entry(segment.clone())
                    .or_insert_with(|| TomlValue::Table(toml::map::Map::new()));
            }
            _ => {
                *current = TomlValue::Table(toml::map::Map::new());
                if let TomlValue::Table(table) = current {
                    current = table
                        .entry(segment.clone())
                        .or_insert_with(|| TomlValue::Table(toml::map::Map::new()));
                }
            }
        }
    }

    let table = current.as_table_mut().ok_or_else(|| {
        MergeError::Validation("cannot set value on non-table parent".to_string())
    })?;

    if matches!(strategy, MergeStrategy::Upsert)
        && let Some(existing) = table.get_mut(last)
        && matches!(existing, TomlValue::Table(_))
        && matches!(value, TomlValue::Table(_))
    {
        merge_toml_values(existing, value);
        return Ok(true);
    }

    let changed = table
        .get(last)
        .map(|existing| Some(existing) != Some(value))
        .unwrap_or(true);
    table.insert(last.clone(), value.clone());
    Ok(changed)
}

fn clear_path(root: &mut TomlValue, segments: &[String]) -> Result<bool, MergeError> {
    let Some((last, parents)) = segments.split_last() else {
        return Err(MergeError::Validation(
            "keyPath must not be empty".to_string(),
        ));
    };

    let mut current = root;
    for segment in parents {
        match current {
            TomlValue::Table(table) => {
                let Some(next) = table.get_mut(segment) else {
                    return Ok(false);
                };
                current = next;
            }
            _ => return Ok(false),
        }
    }

    let Some(parent) = current.as_table_mut() else {
        return Ok(false);
    };

    Ok(parent.remove(last).is_some())
}

fn toml_value_to_item(value: &TomlValue) -> anyhow::Result<TomlItem> {
    match value {
        TomlValue::Table(table) => {
            let mut table_item = toml_edit::Table::new();
            table_item.set_implicit(false);
            for (key, val) in table {
                table_item.insert(key, toml_value_to_item(val)?);
            }
            Ok(TomlItem::Table(table_item))
        }
        other => Ok(TomlItem::Value(toml_value_to_value(other)?)),
    }
}

fn toml_value_to_value(value: &TomlValue) -> anyhow::Result<toml_edit::Value> {
    match value {
        TomlValue::String(val) => Ok(toml_edit::Value::from(val.clone())),
        TomlValue::Integer(val) => Ok(toml_edit::Value::from(*val)),
        TomlValue::Float(val) => Ok(toml_edit::Value::from(*val)),
        TomlValue::Boolean(val) => Ok(toml_edit::Value::from(*val)),
        TomlValue::Datetime(val) => Ok(toml_edit::Value::from(*val)),
        TomlValue::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(toml_value_to_value(item)?);
            }
            Ok(toml_edit::Value::Array(array))
        }
        TomlValue::Table(table) => {
            let mut inline = toml_edit::InlineTable::new();
            for (key, val) in table {
                inline.insert(key, toml_value_to_value(val)?);
            }
            Ok(toml_edit::Value::InlineTable(inline))
        }
    }
}

fn validate_config(value: &TomlValue) -> Result<(), String> {
    let _config: ConfigToml = value
        .clone()
        .try_into()
        .map_err(|err: toml::de::Error| err.to_string())?;
    Ok(())
}

fn paths_match(expected: impl AsRef<Path>, provided: impl AsRef<Path>) -> bool {
    path_utils::paths_match_after_normalization(expected, provided)
}

fn value_at_path<'a>(root: &'a TomlValue, segments: &[String]) -> Option<&'a TomlValue> {
    let mut current = root;
    for segment in segments {
        match current {
            TomlValue::Table(table) => {
                current = table.get(segment)?;
            }
            TomlValue::Array(items) => {
                let idx = segment.parse::<i64>().ok()?;
                let idx = usize::try_from(idx).ok()?;
                current = items.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

fn override_message(layer: &ConfigLayerSource) -> String {
    match layer {
        ConfigLayerSource::Mdm { domain, key: _ } => {
            format!("Overridden by managed policy (MDM): {domain}")
        }
        ConfigLayerSource::System { file } => {
            format!("Overridden by managed config (system): {}", file.display())
        }
        ConfigLayerSource::Project { dot_codex_folder } => format!(
            "Overridden by project config: {}/{CONFIG_TOML_FILE}",
            dot_codex_folder.display(),
        ),
        ConfigLayerSource::SessionFlags => "Overridden by session flags".to_string(),
        ConfigLayerSource::User { file, .. } => {
            format!("Overridden by user config: {}", file.display())
        }
        ConfigLayerSource::LegacyManagedConfigTomlFromFile { file } => {
            format!(
                "Overridden by legacy managed_config.toml: {}",
                file.display()
            )
        }
        ConfigLayerSource::LegacyManagedConfigTomlFromMdm => {
            "Overridden by legacy managed configuration from MDM".to_string()
        }
    }
}

fn compute_override_metadata(
    layers: &ConfigLayerStack,
    effective: &TomlValue,
    segments: &[String],
) -> Option<OverriddenMetadata> {
    let user_value = match layers.get_active_user_layer() {
        Some(user_layer) => value_at_path(&user_layer.config, segments),
        None => return None,
    };
    let effective_value = value_at_path(effective, segments);

    if user_value.is_some() && user_value == effective_value {
        return None;
    }

    if user_value.is_none() && effective_value.is_none() {
        return None;
    }

    let overriding_layer = find_effective_layer(layers, segments)?;
    let message = override_message(&overriding_layer.name);

    Some(OverriddenMetadata {
        message,
        overriding_layer,
        effective_value: effective_value
            .and_then(|value| serde_json::to_value(value).ok())
            .unwrap_or(JsonValue::Null),
    })
}

fn first_overridden_edit(
    layers: &ConfigLayerStack,
    effective: &TomlValue,
    edits: &[Vec<String>],
) -> Option<OverriddenMetadata> {
    for segments in edits {
        if let Some(meta) = compute_override_metadata(layers, effective, segments) {
            return Some(meta);
        }
    }
    None
}

fn find_effective_layer(
    layers: &ConfigLayerStack,
    segments: &[String],
) -> Option<ConfigLayerMetadata> {
    for layer in layers.layers_high_to_low() {
        if let Some(meta) = value_at_path(&layer.config, segments).map(|_| layer.metadata()) {
            return Some(meta);
        }
    }

    None
}

#[cfg(test)]
#[path = "config_manager_service_tests.rs"]
mod tests;

/// Attempts and spacing for the short retry on the config write lock.
///
/// `File::try_lock` is `flock(2)`, which is bound to the open file
/// description. A concurrently spawned child process inherits the lock fd
/// between fork and exec (O_CLOEXEC only closes it at exec), so a lock the
/// previous write already released can still report `WouldBlock` for a few
/// milliseconds. Retry briefly so that transient window does not surface as a
/// spurious `ConfigVersionConflict`; a lock that is genuinely held for the
/// whole write still fails within this budget.
const WRITE_LOCK_RETRY_ATTEMPTS: u32 = 20;
const WRITE_LOCK_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(10);

/// Opens and exclusively locks the `<config>.toml.lock` sibling of `lock_target`.
///
/// Each attempt runs the non-blocking `try_lock` on the blocking pool and
/// never parks a worker there: the lock holder itself needs that pool for
/// filesystem IO.
pub(super) async fn acquire_config_write_lock(
    lock_target: PathBuf,
) -> Result<std::fs::File, ConfigManagerError> {
    for attempt in 0..WRITE_LOCK_RETRY_ATTEMPTS {
        let attempt_target = lock_target.clone();
        let result = task::spawn_blocking(move || -> std::io::Result<std::fs::File> {
            let lock_path = attempt_target.with_extension("toml.lock");
            // Match the existing atomic writer's first-write behavior. A
            // rejected request may leave this directory and stable lock file,
            // but must never create or truncate the config itself.
            if let Some(parent) = lock_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(lock_path)?;
            file.try_lock().map_err(std::io::Error::from)?;
            Ok(file)
        })
        .await
        .map_err(|err| ConfigManagerError::anyhow("config lock task panicked", err.into()))?;

        match result {
            Ok(file) => return Ok(file),
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    && attempt + 1 < WRITE_LOCK_RETRY_ATTEMPTS =>
            {
                tokio::time::sleep(WRITE_LOCK_RETRY_DELAY).await;
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                return Err(ConfigManagerError::write(
                    ConfigWriteErrorCode::ConfigVersionConflict,
                    "Another configuration write is in progress. Read the latest configuration before retrying.",
                ));
            }
            Err(err) => {
                return Err(ConfigManagerError::io(
                    "failed to lock config write target",
                    err,
                ));
            }
        }
    }
    Err(ConfigManagerError::write(
        ConfigWriteErrorCode::ConfigVersionConflict,
        "Another configuration write is in progress. Read the latest configuration before retrying.",
    ))
}
