use std::path::Path;
use std::path::PathBuf;

use codex_utils_absolute_path::AbsolutePathBuf;
use plugin_service_api::validate_plugin_segment;
use tracing::warn;

use crate::config_layers::PluginConfigLayerStack;
use crate::marketplace::find_marketplace_manifest_path;

pub const INSTALLED_MARKETPLACES_DIR: &str = ".tmp/marketplaces";

pub fn marketplace_install_root(codex_home: &Path) -> PathBuf {
    codex_home.join(INSTALLED_MARKETPLACES_DIR)
}

pub fn installed_marketplace_roots_from_layer_stack(
    config_layer_stack: &PluginConfigLayerStack,
    codex_home: &Path,
) -> Vec<AbsolutePathBuf> {
    let default_install_root = marketplace_install_root(codex_home);
    let mut roots = configured_marketplace_table(config_layer_stack)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(marketplace_name, marketplace)| {
            warn_and_skip_invalid_marketplace(&marketplace_name, &marketplace)?;
            resolve_configured_marketplace_root(
                &marketplace_name,
                &marketplace,
                &default_install_root,
            )
        })
        .filter(|path| find_marketplace_manifest_path(path).is_some())
        .filter_map(|path| AbsolutePathBuf::try_from(path).ok())
        .collect::<Vec<_>>();
    roots.sort_unstable_by(|left, right| left.as_path().cmp(right.as_path()));
    roots
}

/// The `marketplaces` table from the effective user config, if it is a table.
fn configured_marketplace_table(
    config_layer_stack: &PluginConfigLayerStack,
) -> Option<toml::map::Map<String, toml::Value>> {
    let value = config_layer_stack
        .effective_user_config()
        .and_then(|config| config.get("marketplaces").cloned())?;
    match value {
        toml::Value::Table(table) => Some(table),
        _ => {
            warn!("invalid marketplaces config: expected table");
            None
        }
    }
}

/// Warn about (and reject) a configured marketplace entry that cannot be used.
fn warn_and_skip_invalid_marketplace(
    marketplace_name: &str,
    marketplace: &toml::Value,
) -> Option<()> {
    if !marketplace.is_table() {
        warn!(
            marketplace_name,
            "ignoring invalid configured marketplace entry"
        );
        return None;
    }
    if let Err(err) = validate_plugin_segment(marketplace_name, "marketplace name") {
        warn!(
            marketplace_name,
            error = %err,
            "ignoring invalid configured marketplace name"
        );
        return None;
    }
    Some(())
}

pub fn resolve_configured_marketplace_root(
    marketplace_name: &str,
    marketplace: &toml::Value,
    default_install_root: &Path,
) -> Option<PathBuf> {
    match marketplace.get("source_type").and_then(toml::Value::as_str) {
        Some("local") => marketplace
            .get("source")
            .and_then(toml::Value::as_str)
            .filter(|source| !source.is_empty())
            .map(PathBuf::from),
        _ => Some(default_install_root.join(marketplace_name)),
    }
}

/// Configured marketplaces whose user config points at an explicit `local`
/// source directory that no longer holds a marketplace manifest.
///
/// Such a marketplace contributes no plugins at all, so a plugin configured
/// against it never reaches the loader's cache-miss branch. Reporting these
/// separately is what distinguishes "source went away" from "source is fine but
/// the plugin was never materialized into the cache". Only explicit local
/// sources are reported: git-backed marketplaces live under the install root
/// and being absent there just means "not installed yet", which is expected.
pub fn unavailable_local_marketplace_sources_from_layer_stack(
    config_layer_stack: &PluginConfigLayerStack,
) -> Vec<(String, PathBuf)> {
    let mut unavailable = configured_marketplace_table(config_layer_stack)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(marketplace_name, marketplace)| {
            if marketplace.get("source_type").and_then(toml::Value::as_str) != Some("local") {
                return None;
            }
            let source = marketplace
                .get("source")
                .and_then(toml::Value::as_str)
                .filter(|source| !source.is_empty())?;
            let path = PathBuf::from(source);
            if find_marketplace_manifest_path(&path).is_some() {
                return None;
            }
            Some((marketplace_name, path))
        })
        .collect::<Vec<_>>();
    unavailable.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    unavailable
}
