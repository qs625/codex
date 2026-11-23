//! Applies agent-role configuration layers on top of an existing session config.
//!
//! Roles are selected at spawn time and are loaded with the same config machinery as
//! `config.toml`. This module resolves built-in and user-defined role files, inserts the role as a
//! high-precedence layer, and preserves the caller's current profile/provider unless the role
//! explicitly takes ownership of model selection. It does not decide when to spawn a sub-agent or
//! which role to use; the multi-agent tool handler owns that orchestration.

use anyhow::anyhow;
use codex_agent_roles::AgentCapabilityAllowlist;
use codex_agent_roles::AgentRoleConfig;
use codex_agent_roles::DEFAULT_ROLE_NAME;
use codex_agent_roles::built_in_config_file_contents;
use codex_agent_roles::parse_agent_role_file_contents;
use codex_agent_roles::resolve_role_config;
use codex_config_toml::config_toml::ConfigToml;
use codex_config_toml::deserialize_config_toml_with_base;
use codex_config_toml::resolve_relative_paths_in_config_toml;
use codex_config_types::ConfigLayerSource;
use codex_file_system::LOCAL_FS;
use config_service::Config;
use config_service::ConfigLayerEntry;
use config_service::ConfigLayerStack;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigOverrides;
use serde::Serialize;
use std::time::Duration;
use std::time::Instant;
use toml::Value as TomlValue;

pub const AGENT_TYPE_UNAVAILABLE_ERROR: &str = "agent type is currently not available";

/// Opt-in sub-laps for the agent-role config rebuild.
///
/// Callers pass `None` on the normal path so an install that does not opt into
/// phase tracing pays nothing beyond a boolean branch. Every lap is a plain
/// `Instant` delta; no state is cached across calls, so config reload semantics
/// are unchanged.
#[derive(Default, Debug, Clone)]
pub struct RoleConfigTimings {
    pub load_role_layer: Option<Duration>,
    pub clone_config: Option<Duration>,
    pub build_layer_stack: Option<Duration>,
    pub resolved_profile_layer: Option<Duration>,
    pub resolved_profile_deserialize: Option<Duration>,
    pub deserialize_effective: Option<Duration>,
    pub load_with_layer_stack: Option<Duration>,
    pub total: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct AgentRoleLayer {
    config: TomlValue,
}

impl AgentRoleLayer {
    pub fn developer_instructions(&self) -> Option<&str> {
        self.config
            .as_table()
            .and_then(|table| table.get("developer_instructions"))
            .and_then(TomlValue::as_str)
            .map(str::trim)
            .filter(|instructions| !instructions.is_empty())
    }

    fn into_config(self) -> TomlValue {
        self.config
    }
}

/// Loads and validates the effective config layer for a named agent role.
///
/// Custom role files are read on every call so edits become visible to subsequent turns. Built-in
/// relative paths are based at `codex_home`; custom relative paths are based at the role file's
/// parent directory.
pub async fn load_agent_role_layer(
    config: &Config,
    role_name: &str,
) -> anyhow::Result<Option<AgentRoleLayer>> {
    let role = resolve_role_config(&config.agent_roles, role_name)
        .ok_or_else(|| anyhow!("unknown agent_type '{role_name}'"))?;
    let Some(role_file) = role.source_path.as_deref().or(role.config_file.as_deref()) else {
        return Ok(None);
    };
    let is_built_in = !config.agent_roles.contains_key(role_name);
    let (role_config_toml, role_config_base) = if is_built_in {
        let role_config_contents = built_in_config_file_contents(role_file)
            .ok_or_else(|| anyhow!("No corresponding config content"))?;
        let role_config_toml: TomlValue = toml::from_str(role_config_contents)?;
        (role_config_toml, config.codex_home.as_path())
    } else {
        let role_config_contents = tokio::fs::read_to_string(role_file).await?;
        let role_config_base = role_file
            .parent()
            .ok_or_else(|| anyhow!("No corresponding config content"))?;
        let role_config_toml = parse_agent_role_file_contents(
            &role_config_contents,
            role_file,
            role_config_base,
            Some(role_name),
        )?
        .config;
        (role_config_toml, role_config_base)
    };

    deserialize_config_toml_with_base(role_config_toml.clone(), role_config_base)?;
    let config = resolve_relative_paths_in_config_toml(role_config_toml, role_config_base)?;
    Ok(Some(AgentRoleLayer { config }))
}

/// Applies a named role layer to `config` while preserving caller-owned model selection.
///
/// The role layer is inserted at session-flag precedence so it can override persisted config, but
/// the caller's current `profile` and `model_provider` remain sticky runtime choices unless the
/// role explicitly sets `profile`, explicitly sets `model_provider`, or rewrites the active
/// profile's `model_provider` in place. Rebuilding the config without those overrides would make a
/// spawned agent silently fall back to the default provider, which is the bug this preservation
/// logic avoids.
pub async fn apply_role_to_config(
    config: &mut Config,
    role_name: Option<&str>,
) -> Result<(), String> {
    apply_role_to_config_with_timings(config, role_name, None).await
}

/// Same as [`apply_role_to_config`], recording opt-in sub-lap timings.
pub async fn apply_role_to_config_with_timings(
    config: &mut Config,
    role_name: Option<&str>,
    timings: Option<&mut RoleConfigTimings>,
) -> Result<(), String> {
    let role_name = role_name.unwrap_or(DEFAULT_ROLE_NAME);

    let role = resolve_role_config(&config.agent_roles, role_name)
        .cloned()
        .ok_or_else(|| format!("unknown agent_type '{role_name}'"))?;

    apply_role_to_config_inner(config, role_name, &role, timings)
        .await
        .map_err(|err| {
            tracing::warn!("failed to apply role to config: {err}");
            AGENT_TYPE_UNAVAILABLE_ERROR.to_string()
        })
}

async fn apply_role_to_config_inner(
    config: &mut Config,
    role_name: &str,
    role: &AgentRoleConfig,
    mut timings: Option<&mut RoleConfigTimings>,
) -> anyhow::Result<()> {
    let total_started = timings.as_ref().map(|_| Instant::now());
    let role_layer_started = timings.as_ref().map(|_| Instant::now());
    let role_layer = load_agent_role_layer(config, role_name).await?;
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), role_layer_started) {
        timings.load_role_layer = Some(started.elapsed());
    }
    let Some(role_layer) = role_layer else {
        return Ok(());
    };
    let role_layer_toml = role_layer.into_config();
    if role_layer_toml
        .as_table()
        .is_some_and(toml::map::Map::is_empty)
    {
        return Ok(());
    }
    let inherited_tool_patterns = config.agent_tool_patterns.clone();
    let inherited_skill_patterns = config.agent_skill_patterns.clone();
    let (preserve_current_profile, preserve_current_provider) =
        preservation_policy(config, &role_layer_toml);

    let clone_started = timings.as_ref().map(|_| Instant::now());
    let current_config = config.clone();
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), clone_started) {
        timings.clone_config = Some(started.elapsed());
    }
    let mut next_config = reload::build_next_config(
        config,
        role_layer_toml.clone(),
        preserve_current_profile,
        preserve_current_provider,
        timings.as_deref_mut(),
    )
    .await?;
    preserve_runtime_session_fields(&current_config, &mut next_config, &role_layer_toml);
    *config = next_config;
    config.agent_tool_patterns =
        resolve_allowlist_patterns(&role.tool_allowlist, inherited_tool_patterns);
    config.agent_skill_patterns =
        resolve_allowlist_patterns(&role.skill_allowlist, inherited_skill_patterns);
    if let (Some(timings), Some(started)) = (timings, total_started) {
        timings.total = Some(started.elapsed());
    }
    Ok(())
}

fn preserve_runtime_session_fields(
    current_config: &Config,
    next_config: &mut Config,
    role_layer_toml: &TomlValue,
) {
    if role_preserves_field(current_config, role_layer_toml, "model") {
        next_config.model = current_config.model.clone();
    }
    if role_preserves_field(current_config, role_layer_toml, "model_reasoning_effort") {
        next_config.model_reasoning_effort = current_config.model_reasoning_effort;
    }
    if role_preserves_field(current_config, role_layer_toml, "model_reasoning_summary") {
        next_config.model_reasoning_summary = current_config.model_reasoning_summary;
    }
    if role_preserves_field(current_config, role_layer_toml, "service_tier") {
        next_config.service_tier = current_config.service_tier.clone();
    }
    if role_preserves_field(current_config, role_layer_toml, "personality") {
        next_config.personality = current_config.personality;
    }
    if role_preserves_field(current_config, role_layer_toml, "approval_policy") {
        next_config.permissions.approval_policy =
            current_config.permissions.approval_policy.clone();
    }
    if role_preserves_field(current_config, role_layer_toml, "approvals_reviewer") {
        next_config.approvals_reviewer = current_config.approvals_reviewer;
    }
    if role_preserves_field(current_config, role_layer_toml, "developer_instructions") {
        next_config.developer_instructions = current_config.developer_instructions.clone();
    }
    if role_preserves_field(current_config, role_layer_toml, "compact_prompt") {
        next_config.compact_prompt = current_config.compact_prompt.clone();
    }
    if role_preserves_permission_profile(current_config, role_layer_toml) {
        let role_permissions = next_config.permissions.clone();
        next_config.permissions = current_config.permissions.clone();
        if !role_preserves_field(current_config, role_layer_toml, "approval_policy") {
            next_config.permissions.approval_policy = role_permissions.approval_policy;
        }
        if !role_preserves_field(current_config, role_layer_toml, "allow_login_shell") {
            next_config.permissions.allow_login_shell = role_permissions.allow_login_shell;
        }
        if !role_preserves_field(current_config, role_layer_toml, "shell_environment_policy") {
            next_config.permissions.shell_environment_policy =
                role_permissions.shell_environment_policy;
        }
        if !role_preserves_field(current_config, role_layer_toml, "windows") {
            next_config.permissions.windows_sandbox_mode = role_permissions.windows_sandbox_mode;
            next_config.permissions.windows_sandbox_private_desktop =
                role_permissions.windows_sandbox_private_desktop;
        }
        next_config.workspace_roots = current_config.workspace_roots.clone();
        next_config.workspace_roots_explicit = current_config.workspace_roots_explicit;
    }
}

fn role_preserves_field(config: &Config, role_layer_toml: &TomlValue, key: &str) -> bool {
    role_layer_toml.get("profile").is_none()
        && role_layer_toml.get(key).is_none()
        && !role_active_profile_contains(config, role_layer_toml, key)
}

fn role_preserves_permission_profile(config: &Config, role_layer_toml: &TomlValue) -> bool {
    role_layer_toml.get("profile").is_none()
        && [
            "sandbox_mode",
            "default_permissions",
            "permissions",
            "sandbox_workspace_write",
        ]
        .into_iter()
        .all(|key| {
            role_layer_toml.get(key).is_none()
                && !role_active_profile_contains(config, role_layer_toml, key)
        })
}

fn role_active_profile_contains(config: &Config, role_layer_toml: &TomlValue, key: &str) -> bool {
    let Some(active_profile) = config.active_profile.as_deref() else {
        return false;
    };
    role_layer_toml
        .get("profiles")
        .and_then(TomlValue::as_table)
        .and_then(|profiles| profiles.get(active_profile))
        .and_then(TomlValue::as_table)
        .is_some_and(|profile| profile.contains_key(key))
}

fn resolve_allowlist_patterns(
    allowlist: &AgentCapabilityAllowlist,
    inherited_patterns: Option<Vec<String>>,
) -> Option<Vec<String>> {
    match allowlist {
        AgentCapabilityAllowlist::Inherit => inherited_patterns,
        AgentCapabilityAllowlist::All => None,
        AgentCapabilityAllowlist::Patterns(patterns) => Some(patterns.clone()),
    }
}

fn preservation_policy(config: &Config, role_layer_toml: &TomlValue) -> (bool, bool) {
    let role_selects_provider = role_layer_toml.get("model_provider").is_some();
    let role_selects_profile = role_layer_toml.get("profile").is_some();
    let role_updates_active_profile_provider = config
        .active_profile
        .as_ref()
        .and_then(|active_profile| {
            role_layer_toml
                .get("profiles")
                .and_then(TomlValue::as_table)
                .and_then(|profiles| profiles.get(active_profile))
                .and_then(TomlValue::as_table)
                .map(|profile| profile.contains_key("model_provider"))
        })
        .unwrap_or(false);
    let preserve_current_profile = !role_selects_provider && !role_selects_profile;
    let preserve_current_provider =
        preserve_current_profile && !role_updates_active_profile_provider;
    (preserve_current_profile, preserve_current_provider)
}

mod reload {
    use super::*;

    pub(super) async fn build_next_config(
        config: &Config,
        role_layer_toml: TomlValue,
        preserve_current_profile: bool,
        preserve_current_provider: bool,
        mut timings: Option<&mut RoleConfigTimings>,
    ) -> anyhow::Result<Config> {
        let active_profile_name = preserve_current_profile
            .then_some(config.active_profile.as_deref())
            .flatten();
        let stack_started = timings.as_ref().map(|_| Instant::now());
        let config_layer_stack = build_config_layer_stack(
            config,
            &role_layer_toml,
            active_profile_name,
            timings.as_deref_mut(),
        )?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), stack_started) {
            timings.build_layer_stack = Some(started.elapsed());
        }
        let deserialize_started = timings.as_ref().map(|_| Instant::now());
        let mut merged_config = deserialize_effective_config(config, &config_layer_stack)?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), deserialize_started) {
            timings.deserialize_effective = Some(started.elapsed());
        }
        if preserve_current_profile {
            merged_config.profile = None;
        }

        let load_started = timings.as_ref().map(|_| Instant::now());
        let mut next_config = Config::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            merged_config,
            reload_overrides(config, preserve_current_provider),
            config.codex_home.clone(),
            config_layer_stack,
        )
        .await?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), load_started) {
            timings.load_with_layer_stack = Some(started.elapsed());
        }
        if preserve_current_profile {
            next_config.active_profile = config.active_profile.clone();
        }
        Ok(next_config)
    }

    fn build_config_layer_stack(
        config: &Config,
        role_layer_toml: &TomlValue,
        active_profile_name: Option<&str>,
        mut timings: Option<&mut RoleConfigTimings>,
    ) -> anyhow::Result<ConfigLayerStack> {
        let mut layers = existing_layers(config);
        if let Some(session_runtime_layer) = session_runtime_layer(config, role_layer_toml)? {
            insert_layer(&mut layers, session_runtime_layer);
        }
        let profile_started = timings.as_ref().map(|_| Instant::now());
        let resolved = resolved_profile_layer(
            config,
            &layers,
            role_layer_toml,
            active_profile_name,
            timings.as_deref_mut(),
        )?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), profile_started) {
            timings.resolved_profile_layer = Some(started.elapsed());
        }
        if let Some(resolved_profile_layer) = resolved {
            insert_layer(&mut layers, resolved_profile_layer);
        }
        insert_layer(&mut layers, role_layer(role_layer_toml.clone()));
        Ok(ConfigLayerStack::new(
            layers,
            config.config_layer_stack.requirements().clone(),
            config.config_layer_stack.requirements_toml().clone(),
        )?)
    }

    fn resolved_profile_layer(
        config: &Config,
        existing_layers: &[ConfigLayerEntry],
        role_layer_toml: &TomlValue,
        active_profile_name: Option<&str>,
        mut timings: Option<&mut RoleConfigTimings>,
    ) -> anyhow::Result<Option<ConfigLayerEntry>> {
        let Some(active_profile_name) = active_profile_name else {
            return Ok(None);
        };

        let mut layers = existing_layers.to_vec();
        insert_layer(&mut layers, role_layer(role_layer_toml.clone()));
        let deserialize_started = timings.as_ref().map(|_| Instant::now());
        let merged_config = deserialize_effective_config(
            config,
            &ConfigLayerStack::new(
                layers,
                config.config_layer_stack.requirements().clone(),
                config.config_layer_stack.requirements_toml().clone(),
            )?,
        )?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), deserialize_started) {
            timings.resolved_profile_deserialize = Some(started.elapsed());
        }
        let resolved_profile =
            merged_config.get_config_profile(Some(active_profile_name.to_string()))?;
        Ok(Some(
            ConfigLayerEntry::new(
                ConfigLayerSource::SessionFlags,
                TomlValue::try_from(resolved_profile)?,
            )
            .with_role_derived_origin(),
        ))
    }

    fn session_runtime_layer(
        config: &Config,
        role_layer_toml: &TomlValue,
    ) -> anyhow::Result<Option<ConfigLayerEntry>> {
        let mut table = toml::map::Map::new();
        if role_preserves_field(config, role_layer_toml, "model")
            && let Some(model) = config.model.as_ref()
        {
            table.insert("model".to_string(), TomlValue::String(model.clone()));
        }
        if role_preserves_field(config, role_layer_toml, "model_reasoning_effort") {
            insert_serialized_option(
                &mut table,
                "model_reasoning_effort",
                config.model_reasoning_effort,
            )?;
        }
        if role_preserves_field(config, role_layer_toml, "model_reasoning_summary") {
            insert_serialized_option(
                &mut table,
                "model_reasoning_summary",
                config.model_reasoning_summary,
            )?;
        }
        if role_preserves_field(config, role_layer_toml, "service_tier") {
            insert_serialized_option(&mut table, "service_tier", config.service_tier.as_ref())?;
        }
        if role_preserves_field(config, role_layer_toml, "personality") {
            insert_serialized_option(&mut table, "personality", config.personality)?;
        }
        if role_preserves_field(config, role_layer_toml, "approval_policy") {
            insert_serialized(
                &mut table,
                "approval_policy",
                config.permissions.approval_policy.value(),
            )?;
        }
        if role_preserves_field(config, role_layer_toml, "approvals_reviewer") {
            insert_serialized(&mut table, "approvals_reviewer", config.approvals_reviewer)?;
        }
        if role_preserves_field(config, role_layer_toml, "developer_instructions") {
            insert_serialized_option(
                &mut table,
                "developer_instructions",
                config.developer_instructions.as_ref(),
            )?;
        }
        if role_preserves_field(config, role_layer_toml, "compact_prompt") {
            insert_serialized_option(&mut table, "compact_prompt", config.compact_prompt.as_ref())?;
        }

        Ok((!table.is_empty()).then(|| {
            ConfigLayerEntry::new(ConfigLayerSource::SessionFlags, TomlValue::Table(table))
                .with_role_derived_origin()
        }))
    }

    fn insert_serialized<T: Serialize>(
        table: &mut toml::map::Map<String, TomlValue>,
        key: &str,
        value: T,
    ) -> anyhow::Result<()> {
        table.insert(key.to_string(), TomlValue::try_from(value)?);
        Ok(())
    }

    fn insert_serialized_option<T: Serialize>(
        table: &mut toml::map::Map<String, TomlValue>,
        key: &str,
        value: Option<T>,
    ) -> anyhow::Result<()> {
        if let Some(value) = value {
            insert_serialized(table, key, value)?;
        }
        Ok(())
    }

    fn deserialize_effective_config(
        config: &Config,
        config_layer_stack: &ConfigLayerStack,
    ) -> anyhow::Result<ConfigToml> {
        Ok(deserialize_config_toml_with_base(
            config_layer_stack.effective_config(),
            &config.codex_home,
        )?)
    }

    fn existing_layers(config: &Config) -> Vec<ConfigLayerEntry> {
        config
            .config_layer_stack
            .get_layers(
                ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ true,
            )
            .into_iter()
            .cloned()
            .collect()
    }

    fn insert_layer(layers: &mut Vec<ConfigLayerEntry>, layer: ConfigLayerEntry) {
        let insertion_index =
            layers.partition_point(|existing_layer| existing_layer.name <= layer.name);
        layers.insert(insertion_index, layer);
    }

    fn role_layer(role_layer_toml: TomlValue) -> ConfigLayerEntry {
        ConfigLayerEntry::new(ConfigLayerSource::SessionFlags, role_layer_toml)
            .with_role_derived_origin()
    }

    fn reload_overrides(config: &Config, preserve_current_provider: bool) -> ConfigOverrides {
        ConfigOverrides {
            cwd: Some(config.cwd.to_path_buf()),
            model_provider: preserve_current_provider.then(|| config.model_provider_id.clone()),
            codex_linux_sandbox_exe: config.codex_linux_sandbox_exe.clone(),
            main_execve_wrapper_exe: config.main_execve_wrapper_exe.clone(),
            ..Default::default()
        }
    }
}
