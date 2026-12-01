use super::*;
use crate::config_layers::PluginConfigLayerEntry;
use crate::manifest::load_plugin_manifest;
use crate::test_support::plugin_config_layer_stack_from_config;
use config_service::ConfigLayerEntry;
use config_service::ConfigLayerSource;
use config_service::ConfigLayerStack;
use config_service::ConfigRequirements;
use config_service::ConfigRequirementsToml;
use plugin_service_api::PluginId;
use pretty_assertions::assert_eq;
use tempfile::TempDir;

fn user_config_path(temp_dir: &TempDir, file_name: &str) -> AbsolutePathBuf {
    AbsolutePathBuf::from_absolute_path(temp_dir.path().join(file_name))
        .expect("test user config path should be absolute")
}

fn user_layer(path: AbsolutePathBuf, config: &str) -> ConfigLayerEntry {
    ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: path,
            profile: None,
        },
        toml::from_str(config).expect("user config toml"),
    )
}

#[test]
fn configured_plugins_from_stack_merges_user_layers() {
    let temp_dir = TempDir::new().expect("tempdir");
    let stack = ConfigLayerStack::new(
        vec![
            user_layer(
                user_config_path(&temp_dir, "config.toml"),
                "[plugins.base]\nenabled = true\n",
            ),
            user_layer(
                user_config_path(&temp_dir, "work.config.toml"),
                "[plugins.profile]\nenabled = false\n",
            ),
        ],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");
    let stack = plugin_config_layer_stack_from_config(&stack);

    let plugins = configured_plugins_from_stack(&stack);

    assert_eq!(
        plugins,
        HashMap::from([
            (
                "base".to_string(),
                PluginConfig {
                    enabled: true,
                    mcp_servers: HashMap::new(),
                },
            ),
            (
                "profile".to_string(),
                PluginConfig {
                    enabled: false,
                    mcp_servers: HashMap::new(),
                },
            ),
        ])
    );
}

#[test]
fn plugin_mcp_file_supports_mcp_servers_object_format() {
    let parsed = serde_json::from_str::<PluginMcpFile>(
        r#"{
  "mcpServers": {
    "sample": {
      "command": "sample-mcp"
    }
  }
}"#,
    )
    .expect("parse wrapped plugin mcp config")
    .into_mcp_servers();

    assert_eq!(
        parsed,
        HashMap::from([(
            "sample".to_string(),
            serde_json::json!({
                "command": "sample-mcp"
            }),
        )])
    );
}

#[test]
fn plugin_mcp_file_supports_mcp_servers_object_format_with_metadata() {
    let parsed = serde_json::from_str::<PluginMcpFile>(
        r#"{
  "$schema": "https://example.com/plugin-mcp.schema.json",
  "mcpServers": {
    "sample": {
      "command": "sample-mcp"
    }
  }
}"#,
    )
    .expect("parse plugin mcp config with metadata")
    .into_mcp_servers();

    assert_eq!(
        parsed,
        HashMap::from([(
            "sample".to_string(),
            serde_json::json!({
                "command": "sample-mcp"
            }),
        )])
    );
}

#[test]
fn plugin_mcp_file_supports_top_level_server_map_format() {
    let parsed = serde_json::from_str::<PluginMcpFile>(
        r#"{
  "linear": {
    "type": "http",
    "url": "https://mcp.linear.app/mcp"
  }
}"#,
    )
    .expect("parse flat plugin mcp config")
    .into_mcp_servers();

    assert_eq!(
        parsed,
        HashMap::from([(
            "linear".to_string(),
            serde_json::json!({
                "type": "http",
                "url": "https://mcp.linear.app/mcp"
            }),
        )])
    );
}

#[test]
fn curated_plugin_cache_version_shortens_full_git_sha() {
    assert_eq!(
        curated_plugin_cache_version("0123456789abcdef0123456789abcdef01234567"),
        "01234567"
    );
}

#[test]
fn curated_plugin_cache_version_preserves_non_git_sha_versions() {
    assert_eq!(
        curated_plugin_cache_version("export-backup"),
        "export-backup"
    );
    assert_eq!(curated_plugin_cache_version("0123456"), "0123456");
}

fn plugin_id() -> PluginId {
    PluginId::parse("demo-plugin@test-marketplace").expect("plugin id")
}

fn plugin_root() -> (tempfile::TempDir, AbsolutePathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let plugin_root =
        AbsolutePathBuf::try_from(tmp.path().join("demo-plugin")).expect("plugin root");
    fs::create_dir_all(plugin_root.join(".codex-plugin")).expect("create manifest dir");
    fs::create_dir_all(plugin_root.join("hooks")).expect("create hooks dir");
    (tmp, plugin_root)
}

fn write_manifest(plugin_root: &AbsolutePathBuf, manifest: &str) {
    fs::write(plugin_root.join(".codex-plugin/plugin.json"), manifest).expect("write manifest");
}

fn write_hook_file(plugin_root: &AbsolutePathBuf, relative_path: &str, event: &str, command: &str) {
    fs::write(
        plugin_root.join(relative_path),
        format!(
            r#"{{
  "hooks": {{
    "{event}": [
      {{
        "hooks": [{{ "type": "command", "command": "{command}" }}]
      }}
    ]
  }}
}}"#
        ),
    )
    .expect("write hooks");
}

fn load_sources(plugin_root: &AbsolutePathBuf) -> (Vec<PluginHookSource>, Vec<String>) {
    let manifest = load_plugin_manifest(plugin_root.as_path()).expect("manifest");
    let plugin_data_root = AbsolutePathBuf::try_from(
        plugin_root
            .as_path()
            .parent()
            .expect("plugin root parent")
            .join("plugin-data"),
    )
    .expect("plugin data root");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(load_plugin_hooks(
            plugin_root,
            &plugin_id(),
            &plugin_data_root,
            &manifest.paths,
        ))
}

fn assert_sources(sources: &[PluginHookSource], expected_relative_paths: &[&str]) {
    assert_eq!(
        sources
            .iter()
            .map(|source| source.plugin_id.clone())
            .collect::<Vec<_>>(),
        vec![plugin_id(); expected_relative_paths.len()]
    );
    assert_eq!(
        sources
            .iter()
            .map(|source| source.source_relative_path.as_str())
            .collect::<Vec<_>>(),
        expected_relative_paths
    );
    assert_eq!(
        sources
            .iter()
            .map(|source| source.hooks.handler_count())
            .collect::<Vec<_>>(),
        vec![1; expected_relative_paths.len()]
    );
}

#[test]
fn load_plugin_hooks_discovers_default_hooks_file() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(&plugin_root, r#"{ "name": "demo-plugin" }"#);
    fs::write(
        plugin_root.join("hooks/hooks.json"),
        r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [{ "type": "command", "command": "echo default" }]
      }
    ]
  }
}"#,
    )
    .expect("write hooks");

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(warnings, Vec::<String>::new());
    assert_sources(&sources, &["hooks/hooks.json"]);
}

#[test]
fn load_plugin_hooks_supports_manifest_hook_path() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(
        &plugin_root,
        r#"{
  "name": "demo-plugin",
  "hooks": "./hooks/one.json"
}"#,
    );
    write_hook_file(&plugin_root, "hooks/one.json", "PreToolUse", "echo one");

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(warnings, Vec::<String>::new());
    assert_sources(&sources, &["hooks/one.json"]);
}

#[test]
fn load_plugin_hooks_manifest_paths_replace_default_hooks_file() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(
        &plugin_root,
        r#"{
  "name": "demo-plugin",
  "hooks": ["./hooks/one.json", "./hooks/two.json"]
}"#,
    );
    write_hook_file(
        &plugin_root,
        "hooks/hooks.json",
        "PreToolUse",
        "echo ignored",
    );
    write_hook_file(&plugin_root, "hooks/one.json", "PreToolUse", "echo one");
    write_hook_file(&plugin_root, "hooks/two.json", "PostToolUse", "echo two");

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(warnings, Vec::<String>::new());
    assert_sources(&sources, &["hooks/one.json", "hooks/two.json"]);
}

#[test]
fn load_plugin_hooks_supports_inline_manifest_hooks() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(
        &plugin_root,
        r#"{
  "name": "demo-plugin",
  "hooks": {
    "hooks": {
      "SessionStart": [
        {
          "matcher": "startup",
          "hooks": [{ "type": "command", "command": "echo inline" }]
        }
      ]
    }
  }
}"#,
    );

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(warnings, Vec::<String>::new());
    assert_sources(&sources, &["plugin.json#hooks[0]"]);
}

#[test]
fn load_plugin_hooks_reports_invalid_hook_file() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(&plugin_root, r#"{ "name": "demo-plugin" }"#);
    fs::write(plugin_root.join("hooks/hooks.json"), "{ not-json").expect("write invalid hooks");

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(sources, Vec::<PluginHookSource>::new());
    assert_eq!(
        warnings,
        vec![format!(
            "failed to parse plugin hooks config {}: key must be a string at line 1 column 3",
            plugin_root.join("hooks/hooks.json").display()
        )]
    );
}

#[test]
fn load_plugin_hooks_supports_inline_manifest_hook_list() {
    let (_tmp, plugin_root) = plugin_root();
    write_manifest(
        &plugin_root,
        r#"{
  "name": "demo-plugin",
  "hooks": [
    {
      "hooks": {
        "SessionStart": [
          {
            "hooks": [{ "type": "command", "command": "echo inline one" }]
          }
        ]
      }
    },
    {
      "hooks": {
        "Stop": [
          {
            "hooks": [{ "type": "command", "command": "echo inline two" }]
          }
        ]
      }
    }
  ]
}"#,
    );

    let (sources, warnings) = load_sources(&plugin_root);

    assert_eq!(warnings, Vec::<String>::new());
    assert_sources(&sources, &["plugin.json#hooks[0]", "plugin.json#hooks[1]"]);
}

#[test]
fn materialize_git_subdir_uses_sparse_checkout() {
    let codex_home = tempfile::tempdir().expect("create codex home");
    let repo = tempfile::tempdir().expect("create git repo");
    let plugin_dir = repo.path().join("plugins/toolkit");
    fs::create_dir_all(&plugin_dir).expect("create plugin directory");
    fs::create_dir_all(repo.path().join("plugins/other")).expect("create other plugin");
    fs::write(plugin_dir.join("marker.txt"), "toolkit").expect("write plugin marker");
    fs::write(repo.path().join("plugins/other/marker.txt"), "other").expect("write other marker");
    fs::write(repo.path().join("root.txt"), "root").expect("write root marker");

    run_git(&["init"], Some(repo.path())).expect("init git repo");
    run_git(
        &["config", "user.email", "test@example.com"],
        Some(repo.path()),
    )
    .expect("configure git email");
    run_git(&["config", "user.name", "Test User"], Some(repo.path())).expect("configure git name");
    run_git(&["add", "."], Some(repo.path())).expect("stage git repo");
    run_git(&["commit", "-m", "init"], Some(repo.path())).expect("commit git repo");

    let materialized = materialize_marketplace_plugin_source(
        codex_home.path(),
        &MarketplacePluginSource::Git {
            url: repo.path().display().to_string(),
            path: Some("plugins/toolkit".to_string()),
            ref_name: None,
            sha: None,
        },
    )
    .expect("materialize git source");

    assert_eq!(
        plugin_dir.file_name(),
        materialized.path.as_path().file_name()
    );
    assert!(materialized.path.as_path().join("marker.txt").is_file());
    let checkout_root = materialized
        .path
        .as_path()
        .parent()
        .and_then(Path::parent)
        .expect("materialized path should be nested under checkout root");
    assert!(!checkout_root.join("root.txt").exists());
    assert!(!checkout_root.join("plugins/other/marker.txt").exists());
}

/// The async load path must not read manifests with blocking `std::fs`.
///
/// A blocking `read_to_string` inside `async fn load_plugin` parks a runtime
/// worker for the whole read; on a cold page cache that is the wall-time cost
/// we measured. This pins the real load path to the awaited variant. Reverting
/// `load_plugin` to `load_plugin_manifest` makes it fail.
#[test]
fn async_plugin_load_uses_awaited_manifest_reads() {
    let temp_dir = TempDir::new().expect("tempdir");
    let codex_home = temp_dir.path().join("codex-home");
    let cwd = temp_dir.path().join("cwd");
    let plugins_root = codex_home.join("plugins");
    fs::create_dir_all(cwd.as_path()).expect("cwd");
    fs::create_dir_all(plugins_root.as_path()).expect("plugins root");
    for index in 0..4 {
        crate::test_support::write_plugin(
            plugins_root.as_path(),
            &format!("plugin-{index}"),
            &format!("plugin-{index}"),
        );
    }
    let plugins = (0..4)
        .map(|index| format!("plugin-{index}@test-marketplace"))
        .collect::<Vec<_>>();
    fs::write(
        codex_home.join("config.toml"),
        format!(
            "[plugins]\n{}",
            plugins
                .iter()
                .map(|plugin| format!("\"{plugin}\" = {{ enabled = true }}"))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    )
    .expect("write config");

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let loaded = runtime.block_on(async {
        let store = PluginStore::new(codex_home.clone());
        for index in 0..4 {
            let plugin_id =
                PluginId::parse(&format!("plugin-{index}@test-marketplace")).expect("plugin id");
            store
                .install(
                    AbsolutePathBuf::try_from(plugins_root.join(format!("plugin-{index}")))
                        .expect("absolute source path"),
                    plugin_id,
                )
                .expect("install plugin");
        }
        let config =
            crate::test_support::load_plugins_config(codex_home.as_path(), cwd.as_path()).await;
        let outcome = load_plugins_from_layer_stack(
            &config.config_layer_stack,
            HashMap::new(),
            &store,
            /*restriction_product*/ None,
            /*plugin_hooks_enabled*/ true,
        )
        .await;
        assert_eq!(
            outcome.plugins().len(),
            4,
            "all installed plugins must be loaded"
        );
        assert!(
            outcome
                .plugins()
                .iter()
                .all(|plugin| plugin.error.is_none()),
            "fixture plugins must load cleanly: {:?}",
            outcome
                .plugins()
                .iter()
                .map(|plugin| plugin.error.clone())
                .collect::<Vec<_>>()
        );
        outcome
    });
    let _ = loaded;

    // The loader reads manifests from the installed cache roots (the store's
    // active root), not from the source tree, so assert on those.
    let store = PluginStore::new(codex_home);
    let mut counts = crate::manifest::tests_support::ReadCounts::default();
    for index in 0..4 {
        let plugin_id =
            PluginId::parse(&format!("plugin-{index}@test-marketplace")).expect("plugin id");
        let root = store
            .active_plugin_root(&plugin_id)
            .expect("installed root");
        let c = crate::manifest::tests_support::take_read_counts(root.as_path());
        counts.sync += c.sync;
        counts.awaited += c.awaited;
    }
    assert!(
        counts.awaited >= 4,
        "the load path must read every manifest through the awaited variant, got {}",
        counts.awaited
    );
    assert_eq!(
        counts.sync, 0,
        "the load path must not fall back to blocking manifest reads"
    );
}

/// Hook files must be read through the awaited path, not blocking `std::fs`.
///
/// The manifest regression test only counts manifest reads, so a revert of
/// `append_plugin_hook_file` to `fs::read_to_string` would slip through. This
/// pins the hook read itself: the awaited counter must move and no blocking
/// manifest read may appear on the same root.
#[test]
fn hook_file_reads_use_the_awaited_path() {
    let temp_dir = TempDir::new().expect("tempdir");
    let plugin_root = temp_dir.path().join("plugin");
    let hooks_dir = plugin_root.join(".codex-plugin");
    fs::create_dir_all(hooks_dir.as_path()).expect("hooks dir");
    let hooks_path = hooks_dir.join("hooks.json");
    fs::write(&hooks_path, r#"{"hooks":{"sessionStart":[]}}"#).expect("write hooks");

    let plugin_root = AbsolutePathBuf::try_from(plugin_root).expect("absolute plugin root");
    let plugin_data_root =
        AbsolutePathBuf::try_from(temp_dir.path().join("plugin-data")).expect("data root");
    let hooks_path = AbsolutePathBuf::try_from(hooks_path).expect("absolute hooks path");
    let manifest_paths = PluginManifestPaths {
        skills: None,
        mcp_servers: None,
        apps: None,
        hooks: Some(PluginManifestHooks::Paths(vec![hooks_path])),
    };

    let plugin_id = plugin_id();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(load_plugin_hooks(
            &plugin_root,
            &plugin_id,
            &plugin_data_root,
            &manifest_paths,
        ));

    let counts = crate::manifest::tests_support::take_read_counts(plugin_root.as_path());
    assert_eq!(
        counts.awaited_hook_reads, 1,
        "the hook file must be read through the awaited path"
    );
    assert_eq!(
        counts.sync, 0,
        "the hook read must not fall back to blocking std::fs"
    );
}

fn loaded_plugin_with_error(
    config_name: &str,
    error: Option<&str>,
) -> LoadedPlugin<McpServerConfig> {
    LoadedPlugin {
        config_name: config_name.to_string(),
        manifest_name: None,
        manifest_description: None,
        root: AbsolutePathBuf::from_absolute_path_checked(std::env::temp_dir())
            .expect("absolute temp dir"),
        enabled: true,
        skill_roots: Vec::new(),
        disabled_skill_paths: HashSet::new(),
        has_enabled_skills: false,
        mcp_servers: HashMap::new(),
        apps: Vec::new(),
        hook_sources: Vec::new(),
        hook_load_warnings: Vec::new(),
        error: error.map(str::to_string),
    }
}

fn capture_plugin_load_logs(outcome: &PluginLoadOutcome) -> String {
    capture_logs_for(|| log_plugin_load_errors(outcome))
}

fn capture_logs_for(run: impl FnOnce()) -> String {
    use tracing::Level;
    use tracing_subscriber::fmt::format::FmtSpan;
    use tracing_test::internal::MockWriter;

    let buffer: &'static std::sync::Mutex<Vec<u8>> =
        Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
    let subscriber = tracing_subscriber::fmt()
        .with_level(true)
        .with_ansi(false)
        .with_max_level(Level::INFO)
        .with_span_events(FmtSpan::NONE)
        .with_writer(MockWriter::new(buffer))
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    run();
    drop(guard);
    String::from_utf8(buffer.lock().expect("buffer lock").clone()).expect("utf8 logs")
}

/// Configured-but-unmaterialized plugins are a steady state for clients that
/// never call `plugin/list`. They must not produce one log line per plugin on
/// every spawn; a single summary naming all of them is the whole diagnostic.
///
/// The summary must stay visible in the default install, where the log DB drops
/// non-allow-listed INFO and stderr shows INFO only under `RUST_LOG`. That means
/// one WARN, not INFO — an invisible summary is the silence this diagnostic
/// exists to break.
#[test]
fn not_materialized_plugins_are_summarized_in_one_visible_line() {
    let outcome = PluginLoadOutcome::from_plugins(vec![
        loaded_plugin_with_error("browser@openai-bundled", Some(NOT_INSTALLED_ERROR)),
        loaded_plugin_with_error("computer-use@openai-bundled", Some(NOT_INSTALLED_ERROR)),
        loaded_plugin_with_error("documents@openai-primary-runtime", None),
    ]);

    let logs = capture_plugin_load_logs(&outcome);

    assert_eq!(
        logs.matches("WARN").count(),
        1,
        "the steady state must be exactly one visible line, not one per plugin: {logs}"
    );
    assert!(
        logs.contains("not materialized in the plugin cache"),
        "the summary must explain the cache-miss state: {logs}"
    );
    assert!(
        logs.contains("browser@openai-bundled") && logs.contains("computer-use@openai-bundled"),
        "the summary must name the skipped plugins: {logs}"
    );
    assert!(
        !logs.contains("documents@openai-primary-runtime"),
        "installed plugins must not appear in the summary: {logs}"
    );
}

/// The cache-miss summary must not be conflated with a real load failure: the
/// two states read differently in the log so an operator can tell "never
/// materialized" from "present but broken".
#[test]
fn not_materialized_summary_is_distinct_from_load_failures() {
    let outcome = PluginLoadOutcome::from_plugins(vec![
        loaded_plugin_with_error("browser@openai-bundled", Some(NOT_INSTALLED_ERROR)),
        loaded_plugin_with_error(
            "broken@openai-bundled",
            Some("missing or invalid plugin.json"),
        ),
    ]);

    let logs = capture_plugin_load_logs(&outcome);

    assert_eq!(
        logs.matches("WARN").count(),
        2,
        "one line for the summary and one for the real failure: {logs}"
    );
    assert!(
        logs.contains("not materialized in the plugin cache"),
        "the cache-miss state must have its own message: {logs}"
    );
    assert!(
        logs.contains("failed to load plugin: missing or invalid plugin.json"),
        "the real failure must keep its own message: {logs}"
    );
}

/// A configured `local` marketplace whose source directory lost its manifest
/// silently drops every plugin configured against it. Loading plugins must
/// surface that at WARN, naming the marketplace and path, exactly once per
/// (marketplace, path) even though a plugin load runs on several hot paths.
#[test]
fn load_reports_configured_local_marketplace_whose_source_lost_its_manifest() {
    let temp_dir = TempDir::new().expect("tempdir");
    let missing_source = temp_dir.path().join("gone-marketplace");
    let warmup_source = temp_dir.path().join("warmup-marketplace");
    let stack_for = |marketplace: &str, source: &std::path::Path| {
        PluginConfigLayerStack::new(vec![PluginConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::User {
                file: user_config_path(&temp_dir, "config.toml"),
                profile: None,
            },
            toml::from_str(&format!(
                r#"[marketplaces.{marketplace}]
source_type = "local"
source = "{}"
"#,
                source.display()
            ))
            .expect("user config toml"),
            None,
            /*is_disabled*/ false,
        )])
    };

    // The warn-once helper's `warn!` callsite has a process-global interest
    // computed once. A sibling test that hits it while a non-WARN subscriber is
    // active could cache it as disabled, and a thread-local `set_default`
    // subscriber does not participate in interest rebuilds. Force registration
    // through the same callsite with a throwaway key before measuring (see the
    // same pattern in `manifest.rs`); the key is distinct, so the real key is
    // untouched.
    let warmup = stack_for("warmup", &warmup_source);
    capture_logs_for(|| log_unavailable_marketplace_sources(&warmup));
    tracing::callsite::rebuild_interest_cache();

    let stack = stack_for("gone", &missing_source);

    let logs = capture_logs_for(|| log_unavailable_marketplace_sources(&stack));
    let second = capture_logs_for(|| log_unavailable_marketplace_sources(&stack));

    assert!(
        logs.contains("WARN") && logs.contains("`gone`"),
        "the missing source must be reported by name at WARN: {logs}"
    );
    assert!(
        logs.contains(&missing_source.display().to_string()),
        "the report must include the configured path: {logs}"
    );
    assert!(
        !second.contains("`gone`"),
        "the report must be deduplicated per process: {second}"
    );
}
