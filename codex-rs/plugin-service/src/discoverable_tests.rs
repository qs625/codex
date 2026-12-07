use super::*;
use crate::OPENAI_BUNDLED_MARKETPLACE_NAME;
use crate::PluginInstallRequest;
use crate::PluginsManager;
use crate::startup_sync::curated_plugins_repo_path;
use crate::test_support::load_plugins_config;
use crate::test_support::load_tool_suggest_plugin_ids;
use crate::test_support::write_curated_plugin;
use crate::test_support::write_curated_plugin_sha_with as write_curated_plugin_sha;
use crate::test_support::write_file;
use crate::test_support::write_openai_curated_marketplace;
use plugin_service_api::TOOL_SUGGEST_DISCOVERABLE_PLUGIN_ALLOWLIST;
use pretty_assertions::assert_eq;
use tempfile::tempdir;
use tool_service_api::DiscoverablePluginInfo;
use tracing::Level;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_test::internal::MockWriter;
use utils_absolute_path::AbsolutePathBuf;

async fn list_discoverable_plugins_for_test(
    codex_home: &std::path::Path,
) -> anyhow::Result<Vec<DiscoverablePluginInfo>> {
    let plugins_manager = PluginsManager::new(codex_home.to_path_buf());
    let config = load_plugins_config(codex_home, codex_home).await;
    let (configured_plugin_ids, disabled_plugin_ids) =
        load_tool_suggest_plugin_ids(codex_home, codex_home).await;
    list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_returns_uninstalled_curated_plugins() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["sample", "slack", "openai-developers"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(
        discoverable_plugins,
        vec![
            DiscoverablePluginInfo {
                id: "openai-developers@openai-curated".to_string(),
                name: "openai-developers".to_string(),
                description: Some(
                    "Plugin that includes skills, MCP servers, and app connectors".to_string(),
                ),
                has_skills: true,
                mcp_server_names: vec!["sample-docs".to_string()],
                app_connector_ids: vec!["connector_calendar".to_string()],
            },
            DiscoverablePluginInfo {
                id: "slack@openai-curated".to_string(),
                name: "slack".to_string(),
                description: Some(
                    "Plugin that includes skills, MCP servers, and app connectors".to_string(),
                ),
                has_skills: true,
                mcp_server_names: vec!["sample-docs".to_string()],
                app_connector_ids: vec!["connector_calendar".to_string()],
            },
        ]
    );
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_returns_microsoft_curated_plugins() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(
        &curated_root,
        &["teams", "sharepoint", "outlook-email", "outlook-calendar"],
    );
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(
        discoverable_plugins
            .into_iter()
            .map(|plugin| plugin.id)
            .collect::<Vec<_>>(),
        vec![
            "outlook-calendar@openai-curated".to_string(),
            "outlook-email@openai-curated".to_string(),
            "sharepoint@openai-curated".to_string(),
            "teams@openai-curated".to_string(),
        ]
    );
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_deduplicates_allowlisted_configured_plugin() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let plugin_id = TOOL_SUGGEST_DISCOVERABLE_PLUGIN_ALLOWLIST
        .iter()
        .copied()
        .find(|plugin_id| {
            plugin_id
                .rsplit_once('@')
                .is_some_and(|(_plugin_name, marketplace_name)| {
                    marketplace_name == OPENAI_BUNDLED_MARKETPLACE_NAME
                })
        })
        .expect("allowlist should include a bundled plugin");
    let (plugin_name, marketplace_name) = plugin_id
        .rsplit_once('@')
        .expect("plugin id should include a marketplace");
    let marketplace_root = codex_home
        .path()
        .join(format!(".tmp/marketplaces/{marketplace_name}"));
    write_file(
        &marketplace_root.join(".agents/plugins/marketplace.json"),
        &format!(
            r#"{{
  "name": "{marketplace_name}",
  "plugins": [
    {{"name": "{plugin_name}", "source": {{"source": "local", "path": "./plugins/{plugin_name}"}}}}
  ]
}}
"#
        ),
    );
    write_curated_plugin(&marketplace_root, plugin_name);
    write_file(
        &codex_home.path().join("config.toml"),
        &format!(
            r#"[features]
plugins = true

[marketplaces.{marketplace_name}]
source_type = "git"
source = "/tmp/{marketplace_name}"

[tool_suggest]
discoverables = [{{ type = "plugin", id = "{plugin_id}" }}]
"#
        ),
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins.len(), 1);
    assert_eq!(discoverable_plugins[0].id, plugin_id);
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_ignores_missing_allowlisted_plugin() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    let marketplace_name = TOOL_SUGGEST_DISCOVERABLE_PLUGIN_ALLOWLIST
        .iter()
        .copied()
        .filter_map(|plugin_id| plugin_id.rsplit_once('@'))
        .find(|(_plugin_name, marketplace_name)| {
            *marketplace_name == OPENAI_BUNDLED_MARKETPLACE_NAME
        })
        .map(|(_plugin_name, marketplace_name)| marketplace_name)
        .expect("allowlist should include a bundled plugin");
    let marketplace_root = codex_home
        .path()
        .join(format!(".tmp/marketplaces/{marketplace_name}"));
    write_file(
        &marketplace_root.join(".agents/plugins/marketplace.json"),
        &format!(
            r#"{{
  "name": "{marketplace_name}",
  "plugins": [
    {{"name": "sample", "source": {{"source": "local", "path": "./plugins/sample"}}}}
  ]
}}
"#
        ),
    );
    write_file(
        &codex_home.path().join("config.toml"),
        &format!(
            r#"[features]
plugins = true

[marketplaces.{marketplace_name}]
source_type = "git"
source = "/tmp/{marketplace_name}"
"#
        ),
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins.len(), 1);
    assert_eq!(discoverable_plugins[0].id, "slack@openai-curated");
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_returns_empty_when_plugins_feature_disabled() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = false
"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins, Vec::<DiscoverablePluginInfo>::new());
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_normalizes_description() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );
    write_file(
        &curated_root.join("plugins/slack/.codex-plugin/plugin.json"),
        r#"{
  "name": "slack",
  "description": "  Plugin\n   with   extra   spacing  "
}"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(
        discoverable_plugins,
        vec![DiscoverablePluginInfo {
            id: "slack@openai-curated".to_string(),
            name: "slack".to_string(),
            description: Some("Plugin with extra spacing".to_string()),
            has_skills: true,
            mcp_server_names: vec!["sample-docs".to_string()],
            app_connector_ids: vec!["connector_calendar".to_string()],
        }]
    );
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_omits_installed_curated_plugins() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_curated_plugin_sha(
        codex_home.path(),
        crate::test_support::TEST_CURATED_PLUGIN_SHA,
    );
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    PluginsManager::new(codex_home.path().to_path_buf())
        .install_plugin(PluginInstallRequest {
            plugin_name: "slack".to_string(),
            marketplace_path: AbsolutePathBuf::try_from(
                curated_root.join(".agents/plugins/marketplace.json"),
            )
            .expect("marketplace path"),
        })
        .await
        .expect("plugin should install");

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins, Vec::<DiscoverablePluginInfo>::new());
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_omits_disabled_tool_suggestions() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true

[tool_suggest]
disabled_tools = [
  { type = "plugin", id = "slack@openai-curated" }
]
"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins, Vec::<DiscoverablePluginInfo>::new());
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_includes_configured_plugin_ids() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["sample"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true

[tool_suggest]
discoverables = [{ type = "plugin", id = "sample@openai-curated" }]
"#,
    );

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(
        discoverable_plugins,
        vec![DiscoverablePluginInfo {
            id: "sample@openai-curated".to_string(),
            name: "sample".to_string(),
            description: Some(
                "Plugin that includes skills, MCP servers, and app connectors".to_string(),
            ),
            has_skills: true,
            mcp_server_names: vec!["sample-docs".to_string()],
            app_connector_ids: vec!["connector_calendar".to_string()],
        }]
    );
}

#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_does_not_reload_marketplace_per_plugin() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(
        &curated_root,
        &["slack", "build-ios-apps", "life-science-research"],
    );
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let too_long_prompt = "x".repeat(129);
    for plugin_name in ["build-ios-apps", "life-science-research"] {
        write_file(
            &curated_root.join(format!("plugins/{plugin_name}/.codex-plugin/plugin.json")),
            &format!(
                r#"{{
  "name": "{plugin_name}",
  "description": "Plugin that includes skills, MCP servers, and app connectors",
  "interface": {{
    "defaultPrompt": "{too_long_prompt}"
  }}
}}"#
            ),
        );
    }

    let buffer: &'static std::sync::Mutex<Vec<u8>> =
        Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
    let subscriber = tracing_subscriber::fmt()
        .with_level(true)
        .with_ansi(false)
        // INFO so the (now INFO-level) per-manifest defaultPrompt diagnostics
        // are captured; the assertions below count them per manifest path.
        .with_max_level(Level::INFO)
        .with_span_events(FmtSpan::NONE)
        .with_writer(MockWriter::new(buffer))
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let discoverable_plugins = list_discoverable_plugins_for_test(codex_home.path())
        .await
        .unwrap();

    assert_eq!(discoverable_plugins.len(), 1);
    assert_eq!(discoverable_plugins[0].id, "slack@openai-curated");

    let logs = String::from_utf8(buffer.lock().expect("buffer lock").clone())
        .expect("utf8 logs")
        .replace('\\', "/");
    assert_eq!(logs.matches("ignoring interface.defaultPrompt").count(), 2);
    let normalized_logs = logs.replace('\\', "/");
    assert_eq!(
        normalized_logs
            .matches("build-ios-apps/.codex-plugin/plugin.json")
            .count(),
        1
    );
    assert_eq!(
        normalized_logs
            .matches("life-science-research/.codex-plugin/plugin.json")
            .count(),
        1
    );
}

/// Repeated turns reuse one scan: the manager is the only piece that holds
/// state across calls, so calling twice on the same config must hit the cache
/// and skip the per-plugin disk reads the second time.
#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_reuses_scan_for_same_key() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack", "github"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let plugins_manager = PluginsManager::new(codex_home.path().to_path_buf());
    let config = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let (configured_plugin_ids, disabled_plugin_ids) =
        load_tool_suggest_plugin_ids(codex_home.path(), codex_home.path()).await;

    let first = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();
    let reads_after_first = plugins_manager.plugin_detail_read_count();
    assert_eq!(
        reads_after_first, 2,
        "both allowlisted plugins are scanned once"
    );
    assert_eq!(first.len(), 2);

    let second = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();

    assert_eq!(second, first);
    assert_eq!(
        plugins_manager.plugin_detail_read_count(),
        reads_after_first,
        "a cache hit must not re-read plugin details"
    );
}

/// A config edit changes the fingerprint, so the cached list must be dropped
/// and the new candidate set returned.
#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_rescans_after_config_change() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let plugins_manager = PluginsManager::new(codex_home.path().to_path_buf());
    let config = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let (configured_plugin_ids, disabled_plugin_ids) =
        load_tool_suggest_plugin_ids(codex_home.path(), codex_home.path()).await;
    let first = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();
    assert_eq!(first.len(), 1);
    let reads_after_first = plugins_manager.plugin_detail_read_count();

    // Disabling plugins in config flips `plugins_enabled`, which must miss.
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = false
"#,
    );
    let config_after = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let second = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config_after,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();

    assert!(second.is_empty(), "plugins disabled returns an empty list");
    assert!(config_after.plugins_enabled != config.plugins_enabled);
    assert_eq!(
        plugins_manager.plugin_detail_read_count(),
        reads_after_first,
        "plugins_enabled=false short-circuits before any plugin scan"
    );
}

/// Changing `disabled_plugin_ids` changes the answer, so the cache key must
/// include it even when the config fingerprint is unchanged.
#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_rescans_after_id_set_change() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack", "github"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let plugins_manager = PluginsManager::new(codex_home.path().to_path_buf());
    let config = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let configured_plugin_ids = std::collections::HashSet::new();
    let disabled_plugin_ids = std::collections::HashSet::new();
    let first = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();
    assert_eq!(first.len(), 2);

    let disabled_plugin_ids = std::collections::HashSet::from(["slack@openai-curated".to_string()]);
    let second = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();

    assert_eq!(second.len(), 1);
    assert_eq!(second[0].id, "github@openai-curated");
}

/// A failed scan is not cached: the next call retries and can succeed.
#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_retries_after_failure() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let plugins_manager = PluginsManager::new(codex_home.path().to_path_buf());
    let config = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let (configured_plugin_ids, disabled_plugin_ids) =
        load_tool_suggest_plugin_ids(codex_home.path(), codex_home.path()).await;

    // Break the plugin manifest so the detail read fails for this turn.
    let manifest = curated_root.join("plugins/slack/.codex-plugin/plugin.json");
    let good_manifest = std::fs::read_to_string(&manifest).unwrap();
    write_file(&manifest, "not json");
    let failed = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();
    assert!(failed.is_empty(), "a broken manifest yields no suggestion");

    // Repair it: a cached empty list would keep returning empty forever.
    write_file(&manifest, &good_manifest);
    let retried = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();

    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].id, "slack@openai-curated");
}

/// A marketplace that fails to load leaves its plugins out of the scan, so the
/// partial list must not be cached: once the marketplace is fixed the very
/// next call has to see the new plugin.
#[tokio::test]
async fn list_tool_suggest_discoverable_plugins_does_not_cache_partial_marketplace_scan() {
    let codex_home = tempdir().expect("tempdir should succeed");
    let curated_root = curated_plugins_repo_path(codex_home.path());
    write_openai_curated_marketplace(&curated_root, &["slack"]);
    write_file(
        &codex_home.path().join("config.toml"),
        r#"[features]
plugins = true
"#,
    );

    let plugins_manager = PluginsManager::new(codex_home.path().to_path_buf());
    let config = load_plugins_config(codex_home.path(), codex_home.path()).await;
    let (configured_plugin_ids, disabled_plugin_ids) =
        load_tool_suggest_plugin_ids(codex_home.path(), codex_home.path()).await;

    // A broken marketplace manifest makes listing report an error while still
    // returning the other marketplaces, i.e. a partial scan.
    let marketplace_manifest = curated_root.join(".agents/plugins/marketplace.json");
    let good_marketplace = std::fs::read_to_string(&marketplace_manifest).unwrap();
    write_file(&marketplace_manifest, "not json");
    let partial = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();
    assert!(
        partial.is_empty(),
        "a broken marketplace contributes nothing"
    );

    write_file(&marketplace_manifest, &good_marketplace);
    let retried = list_tool_suggest_discoverable_plugins(
        &plugins_manager,
        &config,
        &configured_plugin_ids,
        &disabled_plugin_ids,
    )
    .await
    .unwrap();

    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].id, "slack@openai-curated");
}
