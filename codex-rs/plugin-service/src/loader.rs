use crate::OPENAI_CURATED_MARKETPLACE_NAME;
use crate::config_layers::PluginConfigLayerStack;
use crate::config_layers::PluginConfigLayerStackOrdering;
use crate::manifest::PluginManifestHooks;
use crate::manifest::PluginManifestPaths;
use crate::manifest::find_plugin_manifest_path_async;
use crate::manifest::load_plugin_manifest_async;
use crate::marketplace::MarketplacePluginSource;
use crate::marketplace::PERSONAL_MARKETPLACE_RELATIVE_PATH;
use crate::marketplace::list_marketplaces;
use crate::marketplace::load_marketplace;
use crate::remote_state::RemoteInstalledPlugin;
use crate::store::PluginStore;
use crate::store::plugin_version_for_source;
use config_types::ConfigLayerSource;
use config_types::McpServerConfig;
use config_types::PluginConfig;
use config_types::PluginMcpServerConfig;
use config_types::SkillsConfig;
use file_system::LOCAL_FS;
use utils_absolute_path::AbsolutePathBuf;
use futures::StreamExt;
use plugin_service_api::AppConnectorId;
use plugin_service_api::CODEX_PLUGIN_MANIFEST_RELATIVE_PATH;
use plugin_service_api::LoadedPlugin;
use plugin_service_api::PluginCapabilitySummary;
use plugin_service_api::PluginHookSource;
use plugin_service_api::PluginId;
use plugin_service_api::PluginIdError;
use plugin_service_api::PluginLoadOutcome;
use plugin_service_api::PluginTelemetryMetadata;
use protocol::protocol::Product;
use protocol::protocol::SkillScope;
use serde::Deserialize;
use serde_json::Map as JsonMap;
use serde_json::Value as JsonValue;
use skill_service::SkillConfigLayerEntry;
use skill_service::SkillConfigLayerStack;
use skill_service::SkillMetadata;
use skill_service::config_rules::SkillConfigRules;
use skill_service::config_rules::resolve_disabled_skill_paths;
use skill_service::config_rules::skill_config_rules_from_stack;
use skill_service::loader::SkillRoot;
use skill_service::loader::load_skills_from_roots;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tempfile::TempDir;
use tracing::warn;

const DEFAULT_SKILLS_DIR_NAME: &str = "skills";
const DEFAULT_HOOKS_CONFIG_FILE: &str = "hooks/hooks.json";
const DEFAULT_MCP_CONFIG_FILE: &str = ".mcp.json";
const DEFAULT_APP_CONFIG_FILE: &str = ".app.json";
const CONFIG_TOML_FILE: &str = "config.toml";
const CURATED_PLUGIN_CACHE_VERSION_SHA_PREFIX_LEN: usize = 8;
/// Upper bound on plugins loaded concurrently. Plugin loads are independent
/// (manifest + MCP + apps + skills), so a small bound overlaps their IO without
/// exhausting file descriptors on machines with many installed plugins.
const PLUGIN_LOAD_CONCURRENCY: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NonCuratedCacheRefreshMode {
    IfVersionChanged,
    ForceReinstall,
}

const NOT_INSTALLED_ERROR: &str = "plugin is not installed";

pub fn log_plugin_load_errors(outcome: &PluginLoadOutcome) {
    // A plugin that is configured but was never materialized into the cache is
    // a steady state, not a per-spawn failure: clients that never issue
    // `plugin/list` (the Morpheus desktop client) would otherwise log one line
    // per configured plugin on every app-server spawn, forever. Collapse those
    // into one summary; every real load failure keeps its per-plugin WARN.
    //
    // The summary stays at WARN (not INFO): the log DB drops non-allow-listed
    // INFO targets and stderr only shows INFO when `RUST_LOG` is set, so an
    // INFO summary would be invisible in the default install — the exact
    // silence this diagnostic exists to break. It is a single line per spawn,
    // so it does not reintroduce the flood.
    let mut not_installed = Vec::new();
    for plugin in outcome.plugins() {
        let Some(error) = plugin.error.as_deref() else {
            continue;
        };
        if error == NOT_INSTALLED_ERROR {
            not_installed.push(plugin.config_name.as_str());
            continue;
        }
        warn!(
            plugin = plugin.config_name,
            path = %plugin.root.display(),
            "failed to load plugin: {error}"
        );
    }
    if !not_installed.is_empty() {
        not_installed.sort_unstable();
        warn!(
            plugins = %not_installed.join(","),
            count = not_installed.len(),
            "configured plugins are not materialized in the plugin cache; skipping them"
        );
    }
}

/// Report configured marketplaces whose explicit local source directory no
/// longer contains a marketplace manifest.
///
/// Without this, such a marketplace simply contributes zero plugins, so the
/// configured plugins that reference it never reach the loader at all and their
/// absence looks identical to "not installed yet". Deduplicated per process
/// because a plugin load runs on several hot paths.
fn log_unavailable_marketplace_sources(config_layer_stack: &PluginConfigLayerStack) {
    for (marketplace_name, path) in
        crate::installed_marketplaces::unavailable_local_marketplace_sources_from_layer_stack(
            config_layer_stack,
        )
    {
        let key = format!(
            "plugin-marketplace-unavailable|{marketplace_name}|{}",
            path.display()
        );
        config_types::warn_skipped_hook_handler_once(&key, || {
            format!(
                "configured plugin marketplace `{marketplace_name}` has no marketplace manifest at `{}`; its plugins cannot load",
                path.display()
            )
        });
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginMcpServersFile {
    mcp_servers: HashMap<String, JsonValue>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PluginMcpFile {
    McpServersObject(PluginMcpServersFile),
    ServerMap(HashMap<String, JsonValue>),
}

impl PluginMcpFile {
    fn into_mcp_servers(self) -> HashMap<String, JsonValue> {
        match self {
            Self::McpServersObject(file) => file.mcp_servers,
            Self::ServerMap(mcp_servers) => mcp_servers,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginAppFile {
    #[serde(default)]
    apps: HashMap<String, PluginAppConfig>,
}

#[derive(Debug, Default, Deserialize)]
struct PluginAppConfig {
    id: String,
}

pub async fn load_plugins_from_layer_stack(
    config_layer_stack: &PluginConfigLayerStack,
    extra_plugins: HashMap<String, PluginConfig>,
    store: &PluginStore,
    restriction_product: Option<Product>,
    plugin_hooks_enabled: bool,
) -> PluginLoadOutcome {
    log_unavailable_marketplace_sources(config_layer_stack);
    let skill_config_layer_stack =
        skill_config_layer_stack_from_config_layer_stack(config_layer_stack);
    let skill_config_rules = skill_config_rules_from_stack(&skill_config_layer_stack);
    let mut configured_plugins = configured_plugins_from_stack(config_layer_stack);
    configured_plugins.extend(extra_plugins);
    let mut configured_plugins: Vec<_> = configured_plugins.into_iter().collect();
    configured_plugins.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));

    // Load independent plugins with bounded concurrency, then fold them back in
    // the configured order. `buffered` preserves input order, so the resulting
    // `plugins` vec is identical to the previous serial loop, and the duplicate
    // MCP-server dedup below runs in that same order (keeping the warning's
    // `previous_plugin`/`plugin` attribution stable). No detached tasks: every
    // load future is owned by this stream and cancelled if the caller drops.
    let store_ref = store;
    let rules_ref = &skill_config_rules;
    let plugins = futures::stream::iter(configured_plugins)
        .map(|(configured_name, plugin)| async move {
            load_plugin(
                configured_name,
                &plugin,
                store_ref,
                restriction_product,
                rules_ref,
                plugin_hooks_enabled,
            )
            .await
        })
        .buffered(PLUGIN_LOAD_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

    let mut seen_mcp_server_names = HashMap::<String, String>::new();
    for loaded_plugin in &plugins {
        let configured_name = &loaded_plugin.config_name;
        for name in loaded_plugin.mcp_servers.keys() {
            if let Some(previous_plugin) =
                seen_mcp_server_names.insert(name.clone(), configured_name.clone())
            {
                warn!(
                    plugin = configured_name,
                    previous_plugin,
                    server = name,
                    "skipping duplicate plugin MCP server name"
                );
            }
        }
    }

    PluginLoadOutcome::from_plugins(plugins)
}

pub(crate) fn skill_config_layer_stack_from_config_layer_stack(
    config_layer_stack: &PluginConfigLayerStack,
) -> SkillConfigLayerStack {
    let layers = config_layer_stack
        .get_layers(
            PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .map(|layer| {
            SkillConfigLayerEntry::new_with_config_folder(
                layer.name.clone(),
                layer.config.clone(),
                layer.config_folder(),
                layer.is_disabled(),
            )
        })
        .collect();
    SkillConfigLayerStack::new(layers)
}

pub async fn remote_installed_plugins_to_config(
    plugins: &[RemoteInstalledPlugin],
    store: &PluginStore,
) -> HashMap<String, PluginConfig> {
    let mut configs = HashMap::new();
    for plugin in plugins {
        let plugin_id = match PluginId::new(plugin.name.clone(), plugin.marketplace_name.clone()) {
            Ok(plugin_id) => plugin_id,
            Err(err) => {
                warn!(
                    plugin = %plugin.name,
                    remote_id = %plugin.id,
                    error = %err,
                    "ignoring invalid remote installed plugin name"
                );
                continue;
            }
        };
        // TODO(remote plugins): download or update missing local bundles during remote
        // installed reconciliation. Until then, only publish remote installed state for
        // bundles already present in the local plugin cache.
        if store.active_plugin_root_async(&plugin_id).await.is_none() {
            continue;
        }
        configs.insert(
            plugin_id.as_key(),
            PluginConfig {
                enabled: plugin.enabled,
                mcp_servers: HashMap::new(),
            },
        );
    }
    configs
}

pub fn refresh_curated_plugin_cache(
    codex_home: &Path,
    plugin_version: &str,
    configured_curated_plugin_ids: &[PluginId],
) -> Result<bool, String> {
    let cache_plugin_version = curated_plugin_cache_version(plugin_version);
    let store = PluginStore::try_new(codex_home.to_path_buf()).map_err(|err| err.to_string())?;
    let curated_marketplace_path = AbsolutePathBuf::try_from(
        codex_home
            .join(".tmp/plugins")
            .join(PERSONAL_MARKETPLACE_RELATIVE_PATH),
    )
    .map_err(|_| "local curated marketplace is not available".to_string())?;
    let curated_marketplace = load_marketplace(&curated_marketplace_path)
        .map_err(|err| format!("failed to load curated marketplace for cache refresh: {err}"))?;

    let mut plugin_sources = HashMap::<String, AbsolutePathBuf>::new();
    for plugin in curated_marketplace.plugins {
        let plugin_name = plugin.name;
        if plugin_sources.contains_key(&plugin_name) {
            warn!(
                plugin = plugin_name,
                marketplace = OPENAI_CURATED_MARKETPLACE_NAME,
                "ignoring duplicate curated plugin entry during cache refresh"
            );
            continue;
        }
        let source_path = match plugin.source {
            MarketplacePluginSource::Local { path } => path,
            MarketplacePluginSource::Git { .. } => {
                warn!(
                    plugin = plugin_name,
                    marketplace = OPENAI_CURATED_MARKETPLACE_NAME,
                    "skipping remote curated plugin source during cache refresh"
                );
                continue;
            }
        };
        plugin_sources.insert(plugin_name, source_path);
    }

    let mut cache_refreshed = false;
    for plugin_id in configured_curated_plugin_ids {
        if store.active_plugin_version(plugin_id).as_deref() == Some(cache_plugin_version.as_str())
        {
            continue;
        }

        let Some(source_path) = plugin_sources.get(&plugin_id.plugin_name).cloned() else {
            warn!(
                plugin = plugin_id.plugin_name,
                marketplace = OPENAI_CURATED_MARKETPLACE_NAME,
                "configured curated plugin no longer exists in curated marketplace during cache refresh"
            );
            continue;
        };

        store
            .install_with_version(source_path, plugin_id.clone(), cache_plugin_version.clone())
            .map_err(|err| {
                format!(
                    "failed to refresh curated plugin cache for {}: {err}",
                    plugin_id.as_key()
                )
            })?;
        cache_refreshed = true;
    }

    Ok(cache_refreshed)
}

pub fn curated_plugin_cache_version(plugin_version: &str) -> String {
    if is_full_git_sha(plugin_version) {
        plugin_version[..CURATED_PLUGIN_CACHE_VERSION_SHA_PREFIX_LEN].to_string()
    } else {
        plugin_version.to_string()
    }
}

pub fn refresh_non_curated_plugin_cache(
    codex_home: &Path,
    additional_roots: &[AbsolutePathBuf],
) -> Result<bool, String> {
    refresh_non_curated_plugin_cache_with_mode(
        codex_home,
        additional_roots,
        NonCuratedCacheRefreshMode::IfVersionChanged,
    )
}

pub fn refresh_non_curated_plugin_cache_force_reinstall(
    codex_home: &Path,
    additional_roots: &[AbsolutePathBuf],
) -> Result<bool, String> {
    refresh_non_curated_plugin_cache_with_mode(
        codex_home,
        additional_roots,
        NonCuratedCacheRefreshMode::ForceReinstall,
    )
}

fn refresh_non_curated_plugin_cache_with_mode(
    codex_home: &Path,
    additional_roots: &[AbsolutePathBuf],
    mode: NonCuratedCacheRefreshMode,
) -> Result<bool, String> {
    let configured_non_curated_plugin_ids =
        non_curated_plugin_ids_from_config_keys(configured_plugins_from_codex_home(
            codex_home,
            "failed to read user config while refreshing non-curated plugin cache",
            "failed to parse user config while refreshing non-curated plugin cache",
        ));
    if configured_non_curated_plugin_ids.is_empty() {
        return Ok(false);
    }
    let configured_non_curated_plugin_keys = configured_non_curated_plugin_ids
        .iter()
        .map(PluginId::as_key)
        .collect::<HashSet<_>>();

    let store = PluginStore::try_new(codex_home.to_path_buf()).map_err(|err| err.to_string())?;
    let marketplace_outcome = list_marketplaces(additional_roots)
        .map_err(|err| format!("failed to discover marketplaces for cache refresh: {err}"))?;
    let mut plugin_sources = HashMap::<String, MarketplacePluginSource>::new();

    for marketplace in marketplace_outcome.marketplaces {
        if marketplace.name == OPENAI_CURATED_MARKETPLACE_NAME {
            continue;
        }

        for plugin in marketplace.plugins {
            let plugin_id =
                PluginId::new(plugin.name.clone(), marketplace.name.clone()).map_err(|err| {
                    match err {
                        PluginIdError::Invalid(message) => {
                            format!("failed to prepare non-curated plugin cache refresh: {message}")
                        }
                    }
                })?;
            let plugin_key = plugin_id.as_key();
            if !configured_non_curated_plugin_keys.contains(&plugin_key) {
                continue;
            }
            if plugin_sources.contains_key(&plugin_key) {
                warn!(
                    plugin = plugin.name,
                    marketplace = marketplace.name,
                    "ignoring duplicate non-curated plugin entry during cache refresh"
                );
                continue;
            }

            plugin_sources.insert(plugin_key, plugin.source);
        }
    }

    let mut cache_refreshed = false;
    for plugin_id in configured_non_curated_plugin_ids {
        let plugin_key = plugin_id.as_key();
        let Some(source) = plugin_sources.get(&plugin_key).cloned() else {
            warn!(
                plugin = plugin_id.plugin_name,
                marketplace = plugin_id.marketplace_name,
                "configured non-curated plugin no longer exists in discovered marketplaces during cache refresh"
            );
            continue;
        };
        let materialized =
            materialize_marketplace_plugin_source(codex_home, &source).map_err(|err| {
                format!("failed to materialize plugin source for {plugin_key}: {err}")
            })?;
        let source_path = materialized.path;
        let plugin_version = plugin_version_for_source(source_path.as_path())
            .map_err(|err| format!("failed to read plugin version for {plugin_key}: {err}"))?;

        if mode == NonCuratedCacheRefreshMode::IfVersionChanged
            && store.active_plugin_version(&plugin_id).as_deref() == Some(plugin_version.as_str())
        {
            continue;
        }

        store
            .install_with_version(source_path, plugin_id, plugin_version)
            .map_err(|err| format!("failed to refresh plugin cache for {plugin_key}: {err}"))?;
        cache_refreshed = true;
    }

    Ok(cache_refreshed)
}

fn configured_plugins_from_stack(
    config_layer_stack: &PluginConfigLayerStack,
) -> HashMap<String, PluginConfig> {
    let Some(user_config) = config_layer_stack.effective_user_config() else {
        return HashMap::new();
    };
    configured_plugins_from_user_config_value(&user_config)
}

fn is_full_git_sha(value: &str) -> bool {
    value.len() == 40 && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub(crate) fn configured_plugins_from_user_config_value(
    user_config: &toml::Value,
) -> HashMap<String, PluginConfig> {
    let Some(plugins_value) = user_config.get("plugins") else {
        return HashMap::new();
    };
    match plugins_value.clone().try_into() {
        Ok(plugins) => plugins,
        Err(err) => {
            warn!("invalid plugins config: {err}");
            HashMap::new()
        }
    }
}

/// Content projection of the config that `load_plugins_from_layer_stack` reads.
///
/// Plugin loading depends on exactly three config inputs: the merged `plugins`
/// table from the user layer(s), the `skills.config` rules from the user and
/// session-flags layers, and `plugin_hooks_enabled` (carried separately in the
/// cache key). Everything else in the effective config — model,
/// `developer_instructions`, approval/sandbox settings, `skills` fields other
/// than `config` — is never read, so hashing it only forces needless reloads
/// (measured: ~26ms per spawn when a per-session session-flags layer changed
/// the full-config fingerprint).
///
/// The projection is built from *parsed* values: plugins as `PluginConfig` and
/// skills as the exact [`SkillConfigRules`] the loader derives (including its
/// path canonicalization). Config that deserializes to the same load input
/// therefore shares a key. Invalid input is projected raw so an edit still
/// misses and re-runs the loader's warning path.
pub(crate) fn plugin_outcome_config_projection(
    config_layer_stack: &PluginConfigLayerStack,
) -> toml::Value {
    let mut projection = toml::map::Map::new();
    projection.insert(
        "plugins".to_string(),
        projected_user_plugins(config_layer_stack),
    );
    projection.insert(
        "skill_rules".to_string(),
        projected_skill_config_rules(config_layer_stack),
    );
    toml::Value::Table(projection)
}

fn projected_user_plugins(config_layer_stack: &PluginConfigLayerStack) -> toml::Value {
    let Some(user_config) = config_layer_stack.effective_user_config() else {
        return toml::Value::Table(toml::map::Map::new());
    };
    let Some(plugins_value) = user_config.get("plugins") else {
        return toml::Value::Table(toml::map::Map::new());
    };
    let Ok(plugins) = plugins_value
        .clone()
        .try_into::<HashMap<String, PluginConfig>>()
    else {
        // The loader warns and treats invalid plugin config as empty; project
        // the raw value so any edit misses and re-runs that path.
        return plugins_value.clone();
    };
    let mut plugins = plugins.into_iter().collect::<Vec<_>>();
    plugins.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    let mut table = toml::map::Map::new();
    for (key, plugin) in plugins {
        let Ok(value) = toml::Value::try_from(&plugin) else {
            // Unreachable for `PluginConfig`, but a silent placeholder here
            // could alias two different configs onto one key. Fall back to the
            // raw value, which can only cause extra misses, never false hits.
            return plugins_value.clone();
        };
        table.insert(key, value);
    }
    toml::Value::Table(table)
}

fn projected_skill_config_rules(config_layer_stack: &PluginConfigLayerStack) -> toml::Value {
    // Mirrors `skill_config_rules_from_stack` exactly: user and session-flags
    // layers (disabled layers included), lowest precedence first, one rule per
    // selector where a later layer/entry replaces an earlier one. Deliberately
    // avoids that function so key computation emits no warnings; only the real
    // load reports malformed entries.
    let mut rules: Vec<(String, String, bool)> = Vec::new();
    for layer in config_layer_stack.get_layers(
        PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
        /*include_disabled*/ true,
    ) {
        if !matches!(
            layer.name,
            ConfigLayerSource::User { .. } | ConfigLayerSource::SessionFlags
        ) {
            continue;
        }
        let Some(skills_value) = layer.config.get("skills") else {
            continue;
        };
        let Ok(skills) = skills_value.clone().try_into::<SkillsConfig>() else {
            // The loader warns and skips this layer; keep the raw value so an
            // edit to invalid config still misses.
            let raw = toml::to_string(skills_value)
                .unwrap_or_else(|_| format!("{skills_value:?}"));
            rules.push(("invalid-layer".to_string(), raw, false));
            continue;
        };
        for entry in skills.config {
            let Some((selector_kind, selector_value)) = projected_skill_selector(&entry) else {
                // Dropped by the loader too (empty name, both selectors, or
                // neither), so it cannot change the loaded outcome.
                continue;
            };
            // Later definitions replace earlier ones for the same selector.
            rules.retain(|(kind, value, _)| kind != &selector_kind || value != &selector_value);
            rules.push((selector_kind, selector_value, entry.enabled));
        }
    }
    toml::Value::Array(
        rules
            .into_iter()
            .map(|(kind, value, enabled)| {
                let mut table = toml::map::Map::new();
                table.insert(kind, toml::Value::String(value));
                table.insert("enabled".to_string(), toml::Value::Boolean(enabled));
                toml::Value::Table(table)
            })
            .collect(),
    )
}

/// Selector identity as the loader resolves it, or `None` when the loader drops
/// the entry.
fn projected_skill_selector(entry: &config_types::SkillConfig) -> Option<(String, String)> {
    match (entry.path.as_ref(), entry.name.as_deref()) {
        (Some(path), None) => {
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            Some(("path".to_string(), canonical.display().to_string()))
        }
        (None, Some(name)) => {
            let name = name.trim();
            (!name.is_empty()).then(|| ("name".to_string(), name.to_string()))
        }
        (Some(_), Some(_)) | (None, None) => None,
    }
}

fn configured_plugins_from_codex_home(
    codex_home: &Path,
    read_error_message: &str,
    parse_error_message: &str,
) -> HashMap<String, PluginConfig> {
    let config_path = codex_home.join(CONFIG_TOML_FILE);
    let user_config = match fs::read_to_string(&config_path) {
        Ok(user_config) => user_config,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return HashMap::new(),
        Err(err) => {
            warn!(
                path = %config_path.display(),
                error = %err,
                "{read_error_message}"
            );
            return HashMap::new();
        }
    };

    let user_config = match toml::from_str::<toml::Value>(&user_config) {
        Ok(user_config) => user_config,
        Err(err) => {
            warn!(
                path = %config_path.display(),
                error = %err,
                "{parse_error_message}"
            );
            return HashMap::new();
        }
    };

    configured_plugins_from_user_config_value(&user_config)
}

fn configured_plugin_ids(
    configured_plugins: HashMap<String, PluginConfig>,
    invalid_plugin_key_message: &str,
) -> Vec<PluginId> {
    configured_plugins
        .into_keys()
        .filter_map(|plugin_key| match PluginId::parse(&plugin_key) {
            Ok(plugin_id) => Some(plugin_id),
            Err(err) => {
                warn!(
                    plugin_key,
                    error = %err,
                    "{invalid_plugin_key_message}"
                );
                None
            }
        })
        .collect()
}

fn curated_plugin_ids_from_config_keys(
    configured_plugins: HashMap<String, PluginConfig>,
) -> Vec<PluginId> {
    let mut configured_curated_plugin_ids = configured_plugin_ids(
        configured_plugins,
        "ignoring invalid configured plugin key during curated sync setup",
    )
    .into_iter()
    .filter(|plugin_id| plugin_id.marketplace_name == OPENAI_CURATED_MARKETPLACE_NAME)
    .collect::<Vec<_>>();
    configured_curated_plugin_ids.sort_unstable_by_key(PluginId::as_key);
    configured_curated_plugin_ids
}

fn non_curated_plugin_ids_from_config_keys(
    configured_plugins: HashMap<String, PluginConfig>,
) -> Vec<PluginId> {
    let mut configured_non_curated_plugin_ids = configured_plugin_ids(
        configured_plugins,
        "ignoring invalid plugin key during non-curated cache refresh setup",
    )
    .into_iter()
    .filter(|plugin_id| plugin_id.marketplace_name != OPENAI_CURATED_MARKETPLACE_NAME)
    .collect::<Vec<_>>();
    configured_non_curated_plugin_ids.sort_unstable_by_key(PluginId::as_key);
    configured_non_curated_plugin_ids
}

pub fn configured_curated_plugin_ids_from_codex_home(codex_home: &Path) -> Vec<PluginId> {
    curated_plugin_ids_from_config_keys(configured_plugins_from_codex_home(
        codex_home,
        "failed to read user config while refreshing curated plugin cache",
        "failed to parse user config while refreshing curated plugin cache",
    ))
}

async fn load_plugin(
    config_name: String,
    plugin: &PluginConfig,
    store: &PluginStore,
    restriction_product: Option<Product>,
    skill_config_rules: &SkillConfigRules,
    plugin_hooks_enabled: bool,
) -> LoadedPlugin<McpServerConfig> {
    let plugin_id = PluginId::parse(&config_name);
    let active_plugin_root = match plugin_id.as_ref() {
        Ok(plugin_id) => store.active_plugin_root_async(plugin_id).await,
        Err(_) => None,
    };
    let has_active_plugin_root = active_plugin_root.is_some();
    let root = active_plugin_root.unwrap_or_else(|| match &plugin_id {
        Ok(plugin_id) => store.plugin_base_root(plugin_id),
        Err(_) => store.root().clone(),
    });
    let mut loaded_plugin = LoadedPlugin {
        config_name,
        manifest_name: None,
        manifest_description: None,
        root,
        enabled: plugin.enabled,
        skill_roots: Vec::new(),
        disabled_skill_paths: HashSet::new(),
        has_enabled_skills: false,
        mcp_servers: HashMap::new(),
        apps: Vec::new(),
        hook_sources: Vec::new(),
        hook_load_warnings: Vec::new(),
        error: None,
    };

    if !plugin.enabled {
        return loaded_plugin;
    }

    let loaded_plugin_id = match plugin_id {
        Ok(plugin_id) => {
            if !has_active_plugin_root {
                loaded_plugin.error = Some(NOT_INSTALLED_ERROR.to_string());
                return loaded_plugin;
            }
            plugin_id
        }
        Err(err) => {
            loaded_plugin.error = Some(err.to_string());
            return loaded_plugin;
        }
    };
    let plugin_root = &loaded_plugin.root;

    if !tokio::fs::metadata(plugin_root.as_path())
        .await
        .is_ok_and(|metadata| metadata.is_dir())
    {
        loaded_plugin.error = Some("path does not exist or is not a directory".to_string());
        return loaded_plugin;
    }

    let Some(manifest) = load_plugin_manifest_async(plugin_root.as_path()).await else {
        loaded_plugin.error = Some("missing or invalid plugin.json".to_string());
        return loaded_plugin;
    };

    let manifest_paths = &manifest.paths;
    loaded_plugin.manifest_name = manifest
        .interface
        .as_ref()
        .and_then(|interface| interface.display_name.as_deref())
        .map(str::trim)
        .filter(|display_name| !display_name.is_empty())
        .map(str::to_string)
        .or(Some(manifest.name));
    loaded_plugin.manifest_description = manifest.description;
    loaded_plugin.skill_roots = plugin_skill_roots(plugin_root, manifest_paths).await;
    let resolved_skills = load_plugin_skills(
        plugin_root,
        &loaded_plugin_id,
        manifest_paths,
        restriction_product,
        skill_config_rules,
    )
    .await;
    let has_enabled_skills = resolved_skills.has_enabled_skills();
    loaded_plugin.disabled_skill_paths = resolved_skills.disabled_skill_paths;
    loaded_plugin.has_enabled_skills = has_enabled_skills;
    let mut mcp_servers = HashMap::new();
    for mcp_config_path in plugin_mcp_config_paths(plugin_root.as_path(), manifest_paths).await {
        let plugin_mcp = load_mcp_servers_from_file(plugin_root.as_path(), &mcp_config_path).await;
        for (name, mut config) in plugin_mcp.mcp_servers {
            if let Some(policy) = plugin.mcp_servers.get(&name) {
                apply_plugin_mcp_server_policy(&mut config, policy);
            }
            if mcp_servers.insert(name.clone(), config).is_some() {
                warn!(
                    plugin = %plugin_root.display(),
                    path = %mcp_config_path.display(),
                    server = name,
                    "plugin MCP file overwrote an earlier server definition"
                );
            }
        }
    }
    loaded_plugin.mcp_servers = mcp_servers;
    loaded_plugin.apps = load_plugin_apps(plugin_root.as_path()).await;
    if plugin_hooks_enabled {
        let (hook_sources, hook_load_warnings) = load_plugin_hooks(
            plugin_root,
            &loaded_plugin_id,
            &store.plugin_data_root(&loaded_plugin_id),
            manifest_paths,
        )
        .await;
        loaded_plugin.hook_sources = hook_sources;
        loaded_plugin.hook_load_warnings = hook_load_warnings;
    }
    loaded_plugin
}

fn apply_plugin_mcp_server_policy(config: &mut McpServerConfig, policy: &PluginMcpServerConfig) {
    config.enabled = policy.enabled;
    if let Some(approval_mode) = policy.default_tools_approval_mode {
        config.default_tools_approval_mode = Some(approval_mode);
    }
    if let Some(enabled_tools) = &policy.enabled_tools {
        config.enabled_tools = Some(enabled_tools.clone());
    }
    if let Some(disabled_tools) = &policy.disabled_tools {
        config.disabled_tools = Some(disabled_tools.clone());
    }
    for (tool_name, tool_policy) in &policy.tools {
        let tool_config = config.tools.entry(tool_name.clone()).or_default();
        if let Some(approval_mode) = tool_policy.approval_mode {
            tool_config.approval_mode = Some(approval_mode);
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedPluginSkills {
    pub skills: Vec<SkillMetadata>,
    pub disabled_skill_paths: HashSet<AbsolutePathBuf>,
    pub had_errors: bool,
}

impl ResolvedPluginSkills {
    pub fn has_enabled_skills(&self) -> bool {
        self.had_errors
            || self
                .skills
                .iter()
                .any(|skill| !self.disabled_skill_paths.contains(&skill.path_to_skills_md))
    }
}

pub async fn load_plugin_skills(
    plugin_root: &AbsolutePathBuf,
    plugin_id: &PluginId,
    manifest_paths: &PluginManifestPaths,
    restriction_product: Option<Product>,
    skill_config_rules: &SkillConfigRules,
) -> ResolvedPluginSkills {
    let roots = plugin_skill_roots(plugin_root, manifest_paths)
        .await
        .into_iter()
        .map(|path| SkillRoot {
            path,
            scope: SkillScope::User,
            file_system: Arc::clone(&LOCAL_FS),
            plugin_id: Some(plugin_id.as_key()),
        })
        .collect::<Vec<_>>();
    let outcome = load_skills_from_roots(roots).await;
    let had_errors = !outcome.errors.is_empty();
    let skills = outcome
        .skills
        .into_iter()
        .filter(|skill| skill.matches_product_restriction_for_product(restriction_product))
        .collect::<Vec<_>>();
    let disabled_skill_paths = resolve_disabled_skill_paths(&skills, skill_config_rules);

    ResolvedPluginSkills {
        skills,
        disabled_skill_paths,
        had_errors,
    }
}

async fn plugin_skill_roots(
    plugin_root: &AbsolutePathBuf,
    manifest_paths: &PluginManifestPaths,
) -> Vec<AbsolutePathBuf> {
    let mut paths = default_skill_roots(plugin_root).await;
    if let Some(path) = &manifest_paths.skills {
        paths.push(path.clone());
    }
    paths.sort_unstable();
    paths.dedup();
    paths
}

async fn default_skill_roots(plugin_root: &AbsolutePathBuf) -> Vec<AbsolutePathBuf> {
    let skills_dir = plugin_root.join(DEFAULT_SKILLS_DIR_NAME);
    if tokio::fs::metadata(skills_dir.as_path())
        .await
        .is_ok_and(|metadata| metadata.is_dir())
    {
        vec![skills_dir]
    } else {
        Vec::new()
    }
}

async fn plugin_mcp_config_paths(
    plugin_root: &Path,
    manifest_paths: &PluginManifestPaths,
) -> Vec<AbsolutePathBuf> {
    if let Some(path) = &manifest_paths.mcp_servers {
        return vec![path.clone()];
    }
    default_mcp_config_paths(plugin_root).await
}

async fn default_mcp_config_paths(plugin_root: &Path) -> Vec<AbsolutePathBuf> {
    let mut paths = Vec::new();
    let default_path = plugin_root.join(DEFAULT_MCP_CONFIG_FILE);
    if tokio::fs::metadata(&default_path)
        .await
        .is_ok_and(|metadata| metadata.is_file())
        && let Ok(default_path) = AbsolutePathBuf::try_from(default_path)
    {
        paths.push(default_path);
    }
    paths.sort_unstable_by(|left, right| left.as_path().cmp(right.as_path()));
    paths.dedup_by(|left, right| left.as_path() == right.as_path());
    paths
}

pub async fn load_plugin_apps(plugin_root: &Path) -> Vec<AppConnectorId> {
    if let Some(manifest) = load_plugin_manifest_async(plugin_root).await {
        return load_apps_from_paths(
            plugin_root,
            plugin_app_config_paths(plugin_root, &manifest.paths).await,
        )
        .await;
    }
    load_apps_from_paths(plugin_root, default_app_config_paths(plugin_root).await).await
}

async fn plugin_app_config_paths(
    plugin_root: &Path,
    manifest_paths: &PluginManifestPaths,
) -> Vec<AbsolutePathBuf> {
    if let Some(path) = &manifest_paths.apps {
        return vec![path.clone()];
    }
    default_app_config_paths(plugin_root).await
}

async fn default_app_config_paths(plugin_root: &Path) -> Vec<AbsolutePathBuf> {
    let mut paths = Vec::new();
    let default_path = plugin_root.join(DEFAULT_APP_CONFIG_FILE);
    if tokio::fs::metadata(&default_path)
        .await
        .is_ok_and(|metadata| metadata.is_file())
        && let Ok(default_path) = AbsolutePathBuf::try_from(default_path)
    {
        paths.push(default_path);
    }
    paths.sort_unstable_by(|left, right| left.as_path().cmp(right.as_path()));
    paths.dedup_by(|left, right| left.as_path() == right.as_path());
    paths
}

// Discover plugin-bundled hooks from manifest `hooks` entries when present
// (path, paths, inline object, or inline objects), otherwise from the default
// `hooks/hooks.json` file.
pub async fn load_plugin_hooks(
    plugin_root: &AbsolutePathBuf,
    plugin_id: &PluginId,
    plugin_data_root: &AbsolutePathBuf,
    manifest_paths: &PluginManifestPaths,
) -> (Vec<PluginHookSource>, Vec<String>) {
    let mut sources = Vec::new();
    let mut warnings = Vec::new();
    match &manifest_paths.hooks {
        Some(PluginManifestHooks::Paths(paths)) => {
            for path in paths {
                append_plugin_hook_file(
                    plugin_root,
                    plugin_id,
                    plugin_data_root,
                    path,
                    &mut sources,
                    &mut warnings,
                )
                .await;
            }
        }
        Some(PluginManifestHooks::Inline(hooks_files)) => {
            let manifest_path = find_plugin_manifest_path_async(plugin_root.as_path())
                .await
                .and_then(|path| AbsolutePathBuf::try_from(path).ok())
                .unwrap_or_else(|| plugin_root.join(CODEX_PLUGIN_MANIFEST_RELATIVE_PATH));
            for (index, hooks_file) in hooks_files.iter().enumerate() {
                if hooks_file.hooks.is_empty() {
                    continue;
                }
                sources.push(PluginHookSource {
                    plugin_id: plugin_id.clone(),
                    plugin_root: plugin_root.clone(),
                    plugin_data_root: plugin_data_root.clone(),
                    source_path: manifest_path.clone(),
                    source_relative_path: format!("plugin.json#hooks[{index}]"),
                    hooks: hooks_file.hooks.clone(),
                });
            }
        }
        None => {
            let default_path = plugin_root.join(DEFAULT_HOOKS_CONFIG_FILE);
            if tokio::fs::metadata(default_path.as_path())
                .await
                .is_ok_and(|metadata| metadata.is_file())
            {
                append_plugin_hook_file(
                    plugin_root,
                    plugin_id,
                    plugin_data_root,
                    &default_path,
                    &mut sources,
                    &mut warnings,
                )
                .await;
            }
        }
    }
    (sources, warnings)
}

// Append one resolved plugin hook file, keeping source metadata for runtime
// reporting and collecting load warnings for startup surfacing.
async fn append_plugin_hook_file(
    plugin_root: &AbsolutePathBuf,
    plugin_id: &PluginId,
    plugin_data_root: &AbsolutePathBuf,
    path: &AbsolutePathBuf,
    sources: &mut Vec<PluginHookSource>,
    warnings: &mut Vec<String>,
) {
    let contents = match read_plugin_hook_file(plugin_root, path).await {
        Ok(contents) => contents,
        Err(err) => {
            warnings.push(format!(
                "failed to read plugin hooks config {}: {err}",
                path.display()
            ));
            return;
        }
    };
    // Parse per-handler: an unsupported handler (for example an upstream
    // `mcp_tool`) must not drop the supported handlers in the same file. Only a
    // JSON syntax error fails the whole file.
    let parsed = match config_types::HooksFileLenient::parse(&contents) {
        Ok(parsed) => parsed,
        Err(err) => {
            warnings.push(format!(
                "failed to parse plugin hooks config {}: {err}",
                path.display()
            ));
            return;
        }
    };
    for skipped in &parsed.skipped {
        // Deduplicate process-wide: the same plugin hooks file is re-read on
        // every plugin load, and a per-session warning here would repeat for
        // every session that loads the plugin.
        let key = format!(
            "{}|{}|{}",
            path.display(),
            skipped.event,
            skipped.handler_type
        );
        // `mcp_tool` is a known, host-owned handler type (the Desktop app owns
        // the `node_repl` / `cua_repl` MCP connection), so skipping it is
        // correct, not a missing implementation. Log it quietly at DEBUG and
        // keep it out of the surfaced warnings; only genuinely unknown types
        // warn. See `config_types::is_host_owned_skipped_hook_handler`.
        if config_types::is_host_owned_skipped_hook_handler(&skipped.handler_type) {
            config_types::debug_skipped_hook_handler_once(&key, || {
                format!(
                    "skipping host-owned {} hook handler in {} (event {}): {}",
                    skipped.handler_type,
                    path.display(),
                    skipped.event,
                    skipped.reason
                )
            });
            continue;
        }
        let message = || {
            format!(
                "skipping unsupported hook handler {} in {} (event {}): {}",
                skipped.handler_type,
                path.display(),
                skipped.event,
                skipped.reason
            )
        };
        if config_types::warn_skipped_hook_handler_once(&key, message.clone()) {
            warnings.push(message());
        }
    }
    let parsed = parsed.file;
    if parsed.hooks.is_empty() {
        return;
    }

    let source_relative_path = path
        .as_path()
        .strip_prefix(plugin_root.as_path())
        .unwrap_or(path.as_path())
        .to_string_lossy()
        .replace('\\', "/");

    sources.push(PluginHookSource {
        plugin_id: plugin_id.clone(),
        plugin_root: plugin_root.clone(),
        plugin_data_root: plugin_data_root.clone(),
        source_path: path.clone(),
        source_relative_path,
        hooks: parsed.hooks,
    });
}

/// Read one plugin hook file, counting the read on the awaited path.
///
/// The counter lives here rather than at the call site so a revert to
/// `std::fs::read_to_string` cannot keep counting as awaited.
async fn read_plugin_hook_file(
    plugin_root: &AbsolutePathBuf,
    path: &AbsolutePathBuf,
) -> std::io::Result<String> {
    #[cfg(test)]
    crate::manifest::tests_support::record_awaited_hook_read(plugin_root.as_path());
    #[cfg(not(test))]
    let _ = plugin_root;
    tokio::fs::read_to_string(path.as_path()).await
}

async fn load_apps_from_paths(
    plugin_root: &Path,
    app_config_paths: Vec<AbsolutePathBuf>,
) -> Vec<AppConnectorId> {
    let mut connector_ids = Vec::new();
    for app_config_path in app_config_paths {
        let Ok(contents) = tokio::fs::read_to_string(app_config_path.as_path()).await else {
            continue;
        };
        let parsed = match serde_json::from_str::<PluginAppFile>(&contents) {
            Ok(parsed) => parsed,
            Err(err) => {
                warn!(
                    path = %app_config_path.display(),
                    "failed to parse plugin app config: {err}"
                );
                continue;
            }
        };

        let mut apps: Vec<PluginAppConfig> = parsed.apps.into_values().collect();
        apps.sort_unstable_by(|left, right| left.id.cmp(&right.id));

        connector_ids.extend(apps.into_iter().filter_map(|app| {
            if app.id.trim().is_empty() {
                warn!(
                    plugin = %plugin_root.display(),
                    "plugin app config is missing an app id"
                );
                None
            } else {
                Some(AppConnectorId(app.id))
            }
        }));
    }
    connector_ids.dedup();
    connector_ids
}

pub async fn plugin_telemetry_metadata_from_root(
    plugin_id: &PluginId,
    plugin_root: &AbsolutePathBuf,
) -> PluginTelemetryMetadata {
    let Some(manifest) = load_plugin_manifest_async(plugin_root.as_path()).await else {
        return PluginTelemetryMetadata::from_plugin_id(plugin_id);
    };

    let manifest_paths = &manifest.paths;
    let has_skills = !plugin_skill_roots(plugin_root, manifest_paths)
        .await
        .is_empty();
    let mut mcp_server_names = Vec::new();
    for path in plugin_mcp_config_paths(plugin_root.as_path(), manifest_paths).await {
        mcp_server_names.extend(
            load_mcp_servers_from_file(plugin_root.as_path(), &path)
                .await
                .mcp_servers
                .into_keys(),
        );
    }
    mcp_server_names.sort_unstable();
    mcp_server_names.dedup();

    PluginTelemetryMetadata {
        plugin_id: plugin_id.clone(),
        remote_plugin_id: None,
        capability_summary: Some(PluginCapabilitySummary {
            config_name: plugin_id.as_key(),
            display_name: plugin_id.plugin_name.clone(),
            description: None,
            has_skills,
            mcp_server_names,
            app_connector_ids: load_apps_from_paths(
                plugin_root.as_path(),
                plugin_app_config_paths(plugin_root.as_path(), manifest_paths).await,
            )
            .await,
        }),
    }
}

pub async fn load_plugin_mcp_servers(plugin_root: &Path) -> HashMap<String, McpServerConfig> {
    let Some(manifest) = load_plugin_manifest_async(plugin_root).await else {
        return HashMap::new();
    };

    let mut mcp_servers = HashMap::new();
    for mcp_config_path in plugin_mcp_config_paths(plugin_root, &manifest.paths).await {
        let plugin_mcp = load_mcp_servers_from_file(plugin_root, &mcp_config_path).await;
        for (name, config) in plugin_mcp.mcp_servers {
            mcp_servers.entry(name).or_insert(config);
        }
    }

    mcp_servers
}

pub async fn installed_plugin_telemetry_metadata(
    codex_home: &Path,
    plugin_id: &PluginId,
) -> PluginTelemetryMetadata {
    let store = match PluginStore::try_new(codex_home.to_path_buf()) {
        Ok(store) => store,
        Err(err) => {
            warn!("failed to resolve plugin cache root: {err}");
            return PluginTelemetryMetadata::from_plugin_id(plugin_id);
        }
    };
    let Some(plugin_root) = store.active_plugin_root(plugin_id) else {
        return PluginTelemetryMetadata::from_plugin_id(plugin_id);
    };

    plugin_telemetry_metadata_from_root(plugin_id, &plugin_root).await
}

async fn load_mcp_servers_from_file(
    plugin_root: &Path,
    mcp_config_path: &AbsolutePathBuf,
) -> PluginMcpDiscovery {
    let Ok(contents) = tokio::fs::read_to_string(mcp_config_path.as_path()).await else {
        return PluginMcpDiscovery::default();
    };
    let parsed = match serde_json::from_str::<PluginMcpFile>(&contents) {
        Ok(parsed) => parsed,
        Err(err) => {
            warn!(
                path = %mcp_config_path.display(),
                "failed to parse plugin MCP config: {err}"
            );
            return PluginMcpDiscovery::default();
        }
    };
    normalize_plugin_mcp_servers(
        plugin_root,
        parsed.into_mcp_servers(),
        mcp_config_path.to_string_lossy().as_ref(),
    )
}

fn normalize_plugin_mcp_servers(
    plugin_root: &Path,
    plugin_mcp_servers: HashMap<String, JsonValue>,
    source: &str,
) -> PluginMcpDiscovery {
    let mut mcp_servers = HashMap::new();

    for (name, config_value) in plugin_mcp_servers {
        let normalized = normalize_plugin_mcp_server_value(plugin_root, config_value);
        match serde_json::from_value::<McpServerConfig>(JsonValue::Object(normalized)) {
            Ok(config) => {
                mcp_servers.insert(name, config);
            }
            Err(err) => {
                warn!(
                    plugin = %plugin_root.display(),
                    server = name,
                    "failed to parse plugin MCP server from {source}: {err}"
                );
            }
        }
    }

    PluginMcpDiscovery { mcp_servers }
}

fn normalize_plugin_mcp_server_value(
    plugin_root: &Path,
    value: JsonValue,
) -> JsonMap<String, JsonValue> {
    let mut object = match value {
        JsonValue::Object(object) => object,
        _ => return JsonMap::new(),
    };

    if let Some(JsonValue::String(transport_type)) = object.remove("type") {
        match transport_type.as_str() {
            "http" | "streamable_http" | "streamable-http" => {}
            "stdio" => {}
            other => {
                warn!(
                    plugin = %plugin_root.display(),
                    transport = other,
                    "plugin MCP server uses an unknown transport type"
                );
            }
        }
    }

    if let Some(JsonValue::Object(mut oauth)) = object.remove("oauth") {
        if oauth.remove("callbackPort").is_some() {
            warn!(
                plugin = %plugin_root.display(),
                "plugin MCP server OAuth callbackPort is ignored; Codex uses global MCP OAuth callback settings"
            );
        }

        if let Some(client_id) = oauth.remove("clientId") {
            oauth.entry("client_id".to_string()).or_insert(client_id);
        }

        if !oauth.is_empty() {
            object.insert("oauth".to_string(), JsonValue::Object(oauth));
        }
    }

    if let Some(JsonValue::String(cwd)) = object.get("cwd")
        && !Path::new(cwd).is_absolute()
    {
        object.insert(
            "cwd".to_string(),
            JsonValue::String(plugin_root.join(cwd).display().to_string()),
        );
    }

    object
}

#[derive(Debug, Default)]
struct PluginMcpDiscovery {
    mcp_servers: HashMap<String, McpServerConfig>,
}

#[derive(Debug)]
pub struct MaterializedMarketplacePluginSource {
    pub path: AbsolutePathBuf,
    _tempdir: Option<TempDir>,
}

pub fn materialize_marketplace_plugin_source(
    codex_home: &Path,
    source: &MarketplacePluginSource,
) -> Result<MaterializedMarketplacePluginSource, String> {
    match source {
        MarketplacePluginSource::Local { path } => Ok(MaterializedMarketplacePluginSource {
            path: path.clone(),
            _tempdir: None,
        }),
        MarketplacePluginSource::Git {
            url,
            path,
            ref_name,
            sha,
        } => {
            let staging_root = codex_home.join("plugins/.marketplace-plugin-source-staging");
            fs::create_dir_all(&staging_root).map_err(|err| {
                format!(
                    "failed to create marketplace plugin source staging directory {}: {err}",
                    staging_root.display()
                )
            })?;
            let tempdir = tempfile::Builder::new()
                .prefix("marketplace-plugin-source-")
                .tempdir_in(&staging_root)
                .map_err(|err| {
                    format!(
                        "failed to create marketplace plugin source staging directory in {}: {err}",
                        staging_root.display()
                    )
                })?;
            clone_git_plugin_source(
                url,
                ref_name.as_deref(),
                sha.as_deref(),
                path.as_deref(),
                tempdir.path(),
            )?;
            let path = if let Some(path) = path {
                AbsolutePathBuf::try_from(tempdir.path().join(path)).map_err(|err| {
                    format!("failed to resolve materialized plugin source path: {err}")
                })?
            } else {
                AbsolutePathBuf::try_from(tempdir.path().to_path_buf()).map_err(|err| {
                    format!("failed to resolve materialized plugin source path: {err}")
                })?
            };
            Ok(MaterializedMarketplacePluginSource {
                path,
                _tempdir: Some(tempdir),
            })
        }
    }
}

fn clone_git_plugin_source(
    url: &str,
    ref_name: Option<&str>,
    sha: Option<&str>,
    sparse_checkout_path: Option<&str>,
    destination: &Path,
) -> Result<(), String> {
    if let Some(sparse_checkout_path) = sparse_checkout_path {
        run_git(
            &[
                "clone",
                "--filter=blob:none",
                "--sparse",
                "--no-checkout",
                url,
                destination.to_string_lossy().as_ref(),
            ],
            /*cwd*/ None,
        )?;
        run_git(
            &[
                "sparse-checkout",
                "set",
                "--no-cone",
                "--",
                sparse_checkout_path,
            ],
            Some(destination),
        )?;
    } else {
        run_git(
            &["clone", url, destination.to_string_lossy().as_ref()],
            /*cwd*/ None,
        )?;
    }
    if let Some(target) = sha.or(ref_name) {
        run_git(&["checkout", target], Some(destination))?;
    } else if sparse_checkout_path.is_some() {
        run_git(&["checkout"], Some(destination))?;
    }
    Ok(())
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> Result<(), String> {
    let mut command = Command::new("git");
    command.args(args);
    command.env("GIT_TERMINAL_PROMPT", "0");
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }

    let output = command
        .output()
        .map_err(|err| format!("failed to run git {}: {err}", args.join(" ")))?;
    if output.status.success() {
        return Ok(());
    }

    Err(format!(
        "git {} failed with status {}\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

#[cfg(test)]
#[path = "loader_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "loader_projection_tests.rs"]
mod projection_tests;

#[cfg(test)]
mod configured_plugin_value_tests {
    use super::configured_plugins_from_user_config_value;
    use config_types::PluginConfig;
    use config_types::PluginMcpServerConfig;
    use std::collections::HashMap;

    #[test]
    fn absent_and_empty_plugins_are_empty() {
        for source in ["", "[plugins]"] {
            let value = toml::from_str(source).expect("valid TOML");
            assert!(configured_plugins_from_user_config_value(&value).is_empty());
        }
    }

    #[test]
    fn plugin_defaults_disabled_and_mcp_overlay_are_preserved() {
        let value = toml::from_str(
            r#"
[plugins.default]
[plugins.disabled]
enabled = false
[plugins.overlay.mcp_servers.server]
enabled = false
enabled_tools = ["read"]
"#,
        )
        .expect("valid TOML");
        assert_eq!(
            configured_plugins_from_user_config_value(&value),
            HashMap::from([
                (
                    "default".to_owned(),
                    PluginConfig {
                        enabled: true,
                        mcp_servers: HashMap::new(),
                    },
                ),
                (
                    "disabled".to_owned(),
                    PluginConfig {
                        enabled: false,
                        mcp_servers: HashMap::new(),
                    },
                ),
                (
                    "overlay".to_owned(),
                    PluginConfig {
                        enabled: true,
                        mcp_servers: HashMap::from([(
                            "server".to_owned(),
                            PluginMcpServerConfig {
                                enabled: false,
                                enabled_tools: Some(vec!["read".to_owned()]),
                                ..Default::default()
                            },
                        )]),
                    },
                ),
            ])
        );
    }

    #[test]
    fn invalid_plugins_discard_the_entire_map() {
        for source in [
            "plugins = 1",
            "[plugins]\nbad = true",
            "[plugins.good]\nenabled = true\n[plugins.bad]\nenabled = 'invalid'",
        ] {
            let value = toml::from_str(source).expect("valid TOML");
            assert!(configured_plugins_from_user_config_value(&value).is_empty());
        }
    }

    #[test]
    fn schema_unknown_field_restrictions_do_not_change_serde_acceptance() {
        // The types have schemars(deny_unknown_fields), not serde's equivalent.
        let value = toml::from_str(
            r#"
[plugins.example]
unknown = "ignored"
[plugins.example.mcp_servers.server]
unknown = "also ignored"
"#,
        )
        .expect("valid TOML");
        assert_eq!(
            configured_plugins_from_user_config_value(&value),
            HashMap::from([(
                "example".to_owned(),
                PluginConfig {
                    enabled: true,
                    mcp_servers: HashMap::from([(
                        "server".to_owned(),
                        PluginMcpServerConfig::default(),
                    )]),
                },
            )])
        );
    }
}
