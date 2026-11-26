use super::*;

/// Fixture with one installed plugin carrying skills, an MCP server, an app,
/// and a hook file, so a load has every observable surface to compare.
async fn manager_and_config(codex_home: &Path) -> (Arc<PluginsManager>, PluginsConfigInput) {
    let plugin_root = codex_home.join("plugins/cache/test/sample/local");
    write_file(
        &plugin_root.join(".codex-plugin/plugin.json"),
        r#"{"name":"sample"}"#,
    );
    write_file(
        &plugin_root.join("skills/sample-search/SKILL.md"),
        "---\nname: sample-search\ndescription: search sample data\n---\n",
    );
    write_file(
        &plugin_root.join("skills/other-skill/SKILL.md"),
        "---\nname: other-skill\ndescription: another skill\n---\n",
    );
    write_file(
        &plugin_root.join(".mcp.json"),
        r#"{"mcpServers":{"sample-docs":{"type":"http","url":"https://sample.example/mcp"}}}"#,
    );
    write_file(
        &plugin_root.join(".app.json"),
        r#"{"apps":{"calendar":{"id":"connector_calendar"}}}"#,
    );
    write_file(
        &plugin_root.join("hooks/hooks.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo hi"}]}]}}"#,
    );
    let config_toml = plugin_config_toml_with_plugin_key(
        /*enabled*/ true, /*plugins_feature_enabled*/ true, "sample",
    );
    write_file(&codex_home.join(CONFIG_TOML_FILE), &config_toml);
    let config = load_config(codex_home, codex_home).await;
    (
        Arc::new(PluginsManager::new(codex_home.to_path_buf())),
        config,
    )
}

fn layers_of(config: &PluginsConfigInput) -> Vec<plugin_service_api::PluginConfigLayerEntry> {
    config
        .config_layer_stack
        .get_layers(
            crate::config_layers::PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
            true,
        )
        .into_iter()
        .cloned()
        .collect()
}

fn rebuild(
    config: &PluginsConfigInput,
    layers: Vec<plugin_service_api::PluginConfigLayerEntry>,
) -> PluginsConfigInput {
    let mut next = config.clone();
    next.config_layer_stack = plugin_service_api::PluginConfigLayerStack::new(layers);
    next
}

/// Append a `SessionFlags` layer, the shape every spawn produces.
fn with_session_flags(config: &PluginsConfigInput, toml_src: &str) -> PluginsConfigInput {
    let mut layers = layers_of(config);
    let value: toml::Value = toml::from_str(toml_src).expect("session flags toml");
    layers.push(
        plugin_service_api::PluginConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::SessionFlags,
            value,
            None,
            false,
        ),
    );
    rebuild(config, layers)
}

/// Replace the single user layer's TOML wholesale.
fn with_user_config(config: &PluginsConfigInput, toml_src: &str) -> PluginsConfigInput {
    let mut layers = layers_of(config);
    let index = layers
        .iter()
        .position(|layer| matches!(layer.name, ConfigLayerSource::User { .. }))
        .expect("fixture must have a user layer");
    let value: toml::Value = toml::from_str(toml_src).expect("user toml");
    layers[index] = plugin_service_api::PluginConfigLayerEntry::new_with_config_folder(
        layers[index].name.clone(),
        value,
        layers[index].config_folder(),
        layers[index].is_disabled(),
    );
    rebuild(config, layers)
}

/// The pre-change behavior: one real load through the uncached layer-stack API.
async fn fresh_load(manager: &PluginsManager, config: &PluginsConfigInput) -> PluginLoadOutcome {
    manager
        .plugins_for_layer_stack(
            &config.config_layer_stack,
            config,
            config.plugin_hooks_enabled,
        )
        .await
}

fn sample_user_toml(skills_rules: &str) -> String {
    let mut toml_src =
        String::from("[features]\nplugins = true\n\n[plugins.\"sample@test\"]\nenabled = true\n");
    toml_src.push_str(skills_rules);
    toml_src
}

/// A. Cached hit must equal an uncached full load element by element.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn projection_hit_matches_uncached_load_element_by_element() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let mut config = with_user_config(
        &base,
        &sample_user_toml("\n[[skills.config]]\nname = \"sample:other-skill\"\nenabled = false\n"),
    );
    // Enable hooks so the equivalence check covers hook_sources too.
    config.plugin_hooks_enabled = true;

    let cached = manager.plugins_for_config(&config).await;
    let reference = fresh_load(&manager, &config).await;

    assert_eq!(cached, reference);
    assert_eq!(cached.plugins().len(), 1);
    assert!(!cached.plugins()[0].disabled_skill_paths.is_empty());
    assert!(!cached.plugins()[0].hook_sources.is_empty());
}

/// B. Session-flag fields plugin loading never reads must keep hitting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn session_flag_only_changes_hit_the_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;

    manager.plugins_for_config(&base).await;
    assert_eq!(manager.enabled_load_count(), 1);

    for (i, toml_src) in [
        "developer_instructions = \"role:owner-1\"",
        "model = \"gpt-5.5\"",
        "model_reasoning_effort = \"high\"",
        "approval_policy = \"never\"",
        "sandbox_mode = \"read-only\"",
    ]
    .iter()
    .enumerate()
    {
        let config = with_session_flags(&base, toml_src);
        let cached = manager.plugins_for_config(&config).await;
        assert_eq!(
            manager.enabled_load_count(),
            1,
            "session-flag field {i} must not reload"
        );
        assert_eq!(cached.plugins().len(), 1);
    }
}

/// C. A real plugin-table change must reload.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plugin_table_change_misses_the_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;

    let enabled = manager.plugins_for_config(&base).await;
    assert_eq!(manager.enabled_load_count(), 1);
    assert!(enabled.plugins()[0].enabled);

    let mut disabled_toml =
        String::from("[features]\nplugins = true\n\n[plugins.\"sample@test\"]\n");
    disabled_toml.push_str("enabled = false\n");
    let disabled = with_user_config(&base, &disabled_toml);
    let outcome = manager.plugins_for_config(&disabled).await;
    assert_eq!(manager.enabled_load_count(), 2, "plugin flip must reload");
    assert!(!outcome.plugins()[0].enabled);

    let mut added_toml = String::from(
        "[features]\nplugins = true\n\n[plugins.\"sample@test\"]\nenabled = true\n\n[plugins.\"extra@test\"]\n",
    );
    added_toml.push_str("enabled = true\n");
    let added = with_user_config(&base, &added_toml);
    let outcome = manager.plugins_for_config(&added).await;
    assert_eq!(manager.enabled_load_count(), 3, "added plugin must reload");
    assert!(outcome.plugins().len() >= 2);
}

/// D. A skills-rule change must reload and be reflected in the outcome.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn skill_rule_change_misses_the_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;

    let before = manager.plugins_for_config(&base).await;
    assert_eq!(manager.enabled_load_count(), 1);
    assert!(before.plugins()[0].disabled_skill_paths.is_empty());

    let disabled = with_user_config(
        &base,
        &sample_user_toml("\n[[skills.config]]\nname = \"sample:other-skill\"\nenabled = false\n"),
    );
    let after = manager.plugins_for_config(&disabled).await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "skill rule change must reload"
    );
    assert_eq!(after.plugins()[0].disabled_skill_paths.len(), 1);

    let reenabled = with_user_config(
        &disabled,
        &sample_user_toml("\n[[skills.config]]\nname = \"sample:other-skill\"\nenabled = true\n"),
    );
    let after = manager.plugins_for_config(&reenabled).await;
    assert_eq!(manager.enabled_load_count(), 3);
    assert!(after.plugins()[0].disabled_skill_paths.is_empty());
}

/// Skills rules in a `SessionFlags` layer are read by the loader, so they must
/// key the cache even though other session-flag fields do not.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn session_flag_skill_rule_change_misses_the_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;

    let before = manager.plugins_for_config(&base).await;
    assert_eq!(manager.enabled_load_count(), 1);
    assert!(before.plugins()[0].disabled_skill_paths.is_empty());

    let disabled = with_session_flags(
        &base,
        "[[skills.config]]\nname = \"sample:other-skill\"\nenabled = false\n",
    );
    let after = manager.plugins_for_config(&disabled).await;
    assert_eq!(manager.enabled_load_count(), 2);
    assert_eq!(after.plugins()[0].disabled_skill_paths.len(), 1);
}

/// E. Flipping `plugin_hooks_enabled` must miss.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plugin_hooks_flag_change_misses_the_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;

    let without_hooks = manager.plugins_for_config(&base).await;
    assert_eq!(manager.enabled_load_count(), 1);
    assert!(without_hooks.plugins()[0].hook_sources.is_empty());

    let mut with_hooks = base.clone();
    with_hooks.plugin_hooks_enabled = true;
    let loaded = manager.plugins_for_config(&with_hooks).await;
    assert_eq!(manager.enabled_load_count(), 2, "hooks flag must reload");
    assert!(!loaded.plugins()[0].hook_sources.is_empty());
}

/// F. `force_reload` always runs a real load, even on a warm projection key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn force_reload_bypasses_the_projection_cache() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let config = with_session_flags(&base, "developer_instructions = \"role:owner\"");

    manager.plugins_for_config(&config).await;
    assert_eq!(manager.enabled_load_count(), 1);

    manager
        .plugins_for_config_with_force_reload(&config, /*force_reload*/ true)
        .await;
    assert_eq!(manager.enabled_load_count(), 2, "force_reload must load");
}

/// Two different configs that share the same plugin projection must share one
/// load (the whole point of the narrowed key).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn distinct_session_flags_with_same_plugin_config_share_one_load() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_session_flags(&base, "developer_instructions = \"cwd:a\"");
    let b = with_session_flags(&base, "developer_instructions = \"cwd:b\"");

    let a_outcome = manager.plugins_for_config(&a).await;
    let b_outcome = manager.plugins_for_config(&b).await;
    assert_eq!(
        manager.enabled_load_count(),
        1,
        "shared projection loads once"
    );
    assert_eq!(a_outcome, b_outcome);
}

/// An invalid `skills` layer is skipped by the loader with a warning. Editing
/// one invalid value to another must miss and re-run that load (and its
/// warning), not serve the earlier outcome.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_skills_layer_edit_misses_and_reloads() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_session_flags(
        &base,
        "[skills]\nconfig = 1\n",
    );
    let b = with_session_flags(
        &base,
        "[skills]\nconfig = 2\n",
    );

    manager.plugins_for_config(&a).await;
    assert_eq!(manager.enabled_load_count(), 1);
    manager.plugins_for_config(&a).await;
    assert_eq!(manager.enabled_load_count(), 1, "same invalid config must hit");

    manager.plugins_for_config(&b).await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "editing invalid skills config must reload"
    );
}
