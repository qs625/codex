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
/// Returns `true` when the file was written (or already had the key set) and
/// `false` when this is not a cloud instance or the operator opted out. Idempotent.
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
    Ok(true)
}

fn is_cloud_instance() -> bool {
    matches!(
        std::env::var(CLOUD_INSTANCE_ENV).as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes") | Ok("YES")
    )
}

fn collab_tools_enabled() -> bool {
    matches!(
        std::env::var(COLLAB_OVERRIDE_ENV).as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes") | Ok("YES")
    )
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
    if doc.get("features").is_none() {
        doc["features"] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    let features = doc["features"]
        .as_table_mut()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "features is not a table"))?;
    features[key] = toml_edit::value(enabled);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, doc.to_string())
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
}
