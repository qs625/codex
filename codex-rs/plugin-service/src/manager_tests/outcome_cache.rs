use super::*;

/// Build a manager plus a real plugins config from `codex_home`, with one
/// cached plugin so a real cold load has work to do.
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

/// Build a config that differs from another only in a key plugin loading never
/// reads — the shape a role-derived `SessionFlags` layer produces.
fn with_extra_session_layer(mut config: PluginsConfigInput, tag: &str) -> PluginsConfigInput {
    let mut layers = config
        .config_layer_stack
        .get_layers(
            crate::config_layers::PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
            true,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let role_toml: toml::Value =
        toml::from_str(&format!("developer_instructions = \"role:{tag}\"")).unwrap();
    layers.push(
        plugin_service_api::PluginConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::SessionFlags,
            role_toml,
            None,
            false,
        ),
    );
    config.config_layer_stack = plugin_service_api::PluginConfigLayerStack::new(layers);
    config
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn alternating_distinct_keys_each_load_once() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_extra_session_layer(base.clone(), "a");
    let b = with_extra_session_layer(base.clone(), "b");

    manager.plugins_for_config(&a).await;
    assert_eq!(manager.enabled_load_count(), 1, "first key loads");
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 2, "second key loads");

    // Alternating back and forth must be served from the cache for both keys.
    for _ in 0..3 {
        manager.plugins_for_config(&a).await;
        manager.plugins_for_config(&b).await;
    }
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "alternating keys must not reload once both are cached"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_key_still_hits_after_other_keys_loaded() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_extra_session_layer(base.clone(), "a");
    let b = with_extra_session_layer(base.clone(), "b");

    manager.plugins_for_config(&a).await;
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 2);

    manager.plugins_for_config(&a).await;
    manager.plugins_for_config(&a).await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "a cached key must keep hitting after other keys load"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lru_evicts_least_recently_used_beyond_capacity() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let capacity = EnabledOutcomeCache::CAPACITY;

    let configs: Vec<PluginsConfigInput> = (0..capacity)
        .map(|i| with_extra_session_layer(base.clone(), &format!("k{i}")))
        .collect();
    for config in &configs {
        manager.plugins_for_config(config).await;
    }
    assert_eq!(manager.enabled_load_count(), capacity, "fill the cache");

    // Touch the first key so it becomes most-recently-used.
    manager.plugins_for_config(&configs[0]).await;
    assert_eq!(
        manager.enabled_load_count(),
        capacity,
        "touching a cached key must not reload"
    );

    // Insert one more key: the least-recently-used entry (index 1) is evicted.
    let overflow = with_extra_session_layer(base.clone(), "overflow");
    manager.plugins_for_config(&overflow).await;
    assert_eq!(manager.enabled_load_count(), capacity + 1);

    // The touched key survives.
    manager.plugins_for_config(&configs[0]).await;
    assert_eq!(
        manager.enabled_load_count(),
        capacity + 1,
        "recently used key must survive eviction"
    );

    // The evicted key reloads.
    manager.plugins_for_config(&configs[1]).await;
    assert_eq!(
        manager.enabled_load_count(),
        capacity + 2,
        "least-recently-used key must have been evicted"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clear_cache_invalidates_every_key() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_extra_session_layer(base.clone(), "a");
    let b = with_extra_session_layer(base.clone(), "b");

    manager.plugins_for_config(&a).await;
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 2);

    manager.clear_cache();

    manager.plugins_for_config(&a).await;
    assert_eq!(manager.enabled_load_count(), 3, "a must reload after clear");
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 4, "b must reload after clear");
}
