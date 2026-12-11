//! Cloud-instance config seeding.
//!
//! A sandbox is created with a plain image and an empty `MORPHEUS_HOME`, so
//! there is no operator-written `config.toml` to edit. The control plane cannot
//! push arbitrary config through the TAE create request either (it only carries
//! the model provider wiring), so the instance seeds the parts it must control
//! itself before config is loaded.
//!
//! v1 disables inter-agent tools on cloud instances: `[features] collab = false`.
//! `collab` is the legacy alias for `Feature::Collab` (see
//! `features/src/legacy.rs`), and that feature gates spawn_agent/followup_task/
//! list_agents/read_agent/close_agent in tool-service. The sandbox still has
//! local file access, so an operator can override the file for a one-off
//! instance; the env switch only decides the default for managed instances.

use std::io;
use std::path::Path;

use config_types::CONFIG_TOML_FILE;

/// Env var that turns on the cloud default (inter-agent tools off).
pub const CLOUD_INSTANCE_ENV: &str = "MORPHEUS_CLOUD_INSTANCE";

/// Env var to opt back in to inter-agent tools even on a cloud instance.
pub const COLLAB_OVERRIDE_ENV: &str = "MORPHEUS_ENABLE_COLLAB_TOOLS";

/// Seeds `config.toml` in `codex_home` with cloud defaults.
///
/// Returns `true` when the cloud default was applied (the file is rewritten
/// idempotently) and `false` when this is not a cloud instance or the operator
/// opted out.
pub fn seed_cloud_config(codex_home: &Path) -> io::Result<bool> {
    seed_cloud_config_with(codex_home, is_cloud_instance(), collab_tools_enabled())
}

/// Same as [`seed_cloud_config`] but with explicit switches, so tests do not
/// have to mutate process environment variables.
pub fn seed_cloud_config_with(
    codex_home: &Path,
    is_cloud_instance: bool,
    collab_tools_enabled: bool,
) -> io::Result<bool> {
    if !is_cloud_instance {
        return Ok(false);
    }
    if collab_tools_enabled {
        return Ok(false);
    }
    let path = codex_home.join(CONFIG_TOML_FILE);
    upsert_feature(&path, "collab", false)?;
    // Also pin the canonical key and the fanout switch: `collab` is only a
    // legacy alias, and `enable_fanout = true` makes `normalize_dependencies`
    // re-enable Collab. These are defaults only; the post-load enforcement in
    // `config_manager::apply_cloud_feature_policy` is what actually guarantees
    // the tools stay off.
    upsert_feature(&path, "multi_agent", false)?;
    upsert_feature(&path, "enable_fanout", false)?;
    Ok(true)
}

pub fn is_cloud_instance() -> bool {
    matches!(
        std::env::var(CLOUD_INSTANCE_ENV).as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes") | Ok("YES")
    )
}

pub fn collab_tools_enabled() -> bool {
    matches!(
        std::env::var(COLLAB_OVERRIDE_ENV).as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes") | Ok("YES")
    )
}

/// Enforces the cloud default on the effective feature set. Runs after config
/// load, so it overrides project/session layers, the canonical `multi_agent`
/// key, profiles, and `normalize_dependencies`.
pub fn enforce_collab_disabled(
    features: &mut config_service::ManagedFeatures,
    is_cloud_instance: bool,
    collab_tools_enabled: bool,
) {
    if !is_cloud_instance || collab_tools_enabled {
        return;
    }
    if let Err(err) = features.disable(features::Feature::Collab) {
        tracing::warn!(error = %err, "failed to disable collab on a cloud instance");
    }
}

/// Sets `[features] <key> = <enabled>` in the TOML file, creating it if needed.
///
/// Uses `toml_edit` so unrelated formatting and comments are preserved.
pub fn upsert_feature(path: &Path, key: &str, enabled: bool) -> io::Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    let mut doc = existing
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    normalize_features_table(&mut doc)?;
    let features = doc["features"]
        .as_table_mut()
        .expect("features normalized to a table above");
    features[key] = toml_edit::value(enabled);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Write via a sibling temp file + rename so a crash cannot leave a
    // truncated config.toml behind (which would then fail closed forever).
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())?;
    std::fs::rename(&tmp, path)
}

/// Ensures `features` is a standard table. An inline table (`features = { .. }`)
/// is legal TOML and common, so convert it instead of rejecting it.
fn normalize_features_table(doc: &mut toml_edit::DocumentMut) -> io::Result<()> {
    let Some(item) = doc.get_mut("features") else {
        doc["features"] = toml_edit::Item::Table(toml_edit::Table::new());
        return Ok(());
    };
    if item.is_table() {
        return Ok(());
    }
    if let Some(inline) = item.as_inline_table() {
        let mut table = toml_edit::Table::new();
        for (key, value) in inline.iter() {
            table[key] = toml_edit::Item::Value(value.clone());
        }
        *item = toml_edit::Item::Table(table);
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "features is neither a table nor an inline table",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use features::Feature;
    use features::Features;
    use features::FeaturesToml;
    use features::feature_for_key;

    fn write_temp(contents: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(CONFIG_TOML_FILE), contents).expect("write");
        dir
    }

    fn parse_features(dir: &Path) -> FeaturesToml {
        let text = std::fs::read_to_string(dir.join(CONFIG_TOML_FILE)).expect("read");
        let value: toml::Value = toml::from_str(&text).expect("toml");
        value
            .get("features")
            .cloned()
            .map(|features| features.try_into().expect("features"))
            .unwrap_or_default()
    }

    #[test]
    fn collab_key_is_the_collab_feature() {
        assert_eq!(feature_for_key("collab"), Some(Feature::Collab));
    }

    #[test]
    fn upsert_creates_features_table_and_disables_collab() {
        let dir = write_temp("model = \"gpt\"\n");
        upsert_feature(&dir.path().join(CONFIG_TOML_FILE), "collab", false).expect("upsert");

        let text = std::fs::read_to_string(dir.path().join(CONFIG_TOML_FILE)).expect("read");
        assert!(text.contains("model = \"gpt\""), "unrelated keys preserved");

        let features = Features::from_sources(
            features::FeatureConfigSource {
                features: Some(&parse_features(dir.path())),
                experimental_use_unified_exec_tool: None,
            },
            features::FeatureConfigSource::default(),
            features::FeatureOverrides::default(),
        );
        assert!(!features.enabled(Feature::Collab));
    }

    #[test]
    fn upsert_preserves_existing_feature_entries() {
        let dir = write_temp("[features]\ntool_search = true\ncollab = true\n");
        upsert_feature(&dir.path().join(CONFIG_TOML_FILE), "collab", false).expect("upsert");

        let features = Features::from_sources(
            features::FeatureConfigSource {
                features: Some(&parse_features(dir.path())),
                experimental_use_unified_exec_tool: None,
            },
            features::FeatureConfigSource::default(),
            features::FeatureOverrides::default(),
        );
        assert!(!features.enabled(Feature::Collab));
        assert!(features.enabled(Feature::ToolSearch));
    }

    #[test]
    fn creates_file_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(CONFIG_TOML_FILE);
        upsert_feature(&path, "collab", false).expect("upsert");
        let features = Features::from_sources(
            features::FeatureConfigSource {
                features: Some(&parse_features(dir.path())),
                experimental_use_unified_exec_tool: None,
            },
            features::FeatureConfigSource::default(),
            features::FeatureOverrides::default(),
        );
        assert!(!features.enabled(Feature::Collab));
    }

    #[test]
    fn seed_writes_collab_false_only_for_cloud_instances() {
        let dir = tempfile::tempdir().expect("tempdir");

        assert!(!seed_cloud_config_with(dir.path(), false, false).expect("seed"));
        assert!(!dir.path().join(CONFIG_TOML_FILE).exists());

        assert!(seed_cloud_config_with(dir.path(), true, false).expect("seed"));
        let text = std::fs::read_to_string(dir.path().join(CONFIG_TOML_FILE)).expect("read");
        assert!(text.contains("collab = false"), "{text}");
        assert!(text.contains("multi_agent = false"), "{text}");
        assert!(text.contains("enable_fanout = false"), "{text}");
        let features = Features::from_sources(
            features::FeatureConfigSource {
                features: Some(&parse_features(dir.path())),
                experimental_use_unified_exec_tool: None,
            },
            features::FeatureConfigSource::default(),
            features::FeatureOverrides::default(),
        );
        assert!(!features.enabled(Feature::Collab));
    }

    #[test]
    fn collab_override_keeps_tools_enabled_on_cloud_instances() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!seed_cloud_config_with(dir.path(), true, true).expect("seed"));
        assert!(!dir.path().join(CONFIG_TOML_FILE).exists());
    }

    #[test]
    fn upsert_handles_inline_features_table() {
        let dir = write_temp("features = { tool_search = true, collab = true }\n");
        upsert_feature(&dir.path().join(CONFIG_TOML_FILE), "collab", false).expect("upsert");

        let features = Features::from_sources(
            features::FeatureConfigSource {
                features: Some(&parse_features(dir.path())),
                experimental_use_unified_exec_tool: None,
            },
            features::FeatureConfigSource::default(),
            features::FeatureOverrides::default(),
        );
        assert!(!features.enabled(Feature::Collab));
        assert!(features.enabled(Feature::ToolSearch));
    }

    fn enabled_collab() -> Features {
        let mut features = Features::default();
        features.enable(Feature::Collab);
        features.enable(Feature::ToolSearch);
        features
    }

    #[test]
    fn enforce_overrides_higher_layer_and_canonical_keys() {
        // Simulates a profile/project layer or canonical `multi_agent = true`
        // that re-enabled Collab after the user-layer seed ran.
        let mut features = config_service::ManagedFeatures::from(enabled_collab());
        enforce_collab_disabled(&mut features, true, false);
        assert!(!features.get().enabled(Feature::Collab));
        assert!(features.get().enabled(Feature::ToolSearch));
    }

    #[test]
    fn enforce_respects_override_and_non_cloud_instances() {
        let mut cloud_with_override = config_service::ManagedFeatures::from(enabled_collab());
        enforce_collab_disabled(&mut cloud_with_override, true, true);
        assert!(cloud_with_override.get().enabled(Feature::Collab));

        let mut non_cloud = config_service::ManagedFeatures::from(enabled_collab());
        enforce_collab_disabled(&mut non_cloud, false, false);
        assert!(non_cloud.get().enabled(Feature::Collab));
    }
}
