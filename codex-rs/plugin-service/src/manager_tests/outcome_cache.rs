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

/// Build a config whose plugin table gains one extra (disabled) plugin entry.
///
/// Plugin-table content is a real cache-key input, so variants built this way
/// are genuinely distinct keys. Session-flag-only variants are NOT distinct
/// keys any more: the key projects only config plugin loading reads.
fn with_extra_plugin(mut config: PluginsConfigInput, plugin_name: &str) -> PluginsConfigInput {
    let mut layers = config
        .config_layer_stack
        .get_layers(
            crate::config_layers::PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
            true,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let plugins_toml: toml::Value = toml::from_str(&format!(
        "[plugins.\"{plugin_name}@test\"]\nenabled = false"
    ))
    .unwrap();
    let user_index = layers
        .iter()
        .position(|layer| matches!(layer.name, ConfigLayerSource::User { .. }))
        .expect("base config must have a user layer");
    let merged = merge_toml_for_test(layers[user_index].config.clone(), plugins_toml);
    layers[user_index] = plugin_service_api::PluginConfigLayerEntry::new_with_config_folder(
        layers[user_index].name.clone(),
        merged,
        layers[user_index].config_folder(),
        layers[user_index].is_disabled(),
    );
    config.config_layer_stack = plugin_service_api::PluginConfigLayerStack::new(layers);
    config
}

/// Rebuild `config`'s `plugins` table to enable one plugin named `plugin_name`,
/// installing a matching plugin into the store, so the two configs load
/// observably different outcomes.
fn with_distinct_plugin(
    codex_home: &Path,
    mut config: PluginsConfigInput,
    plugin_name: &str,
) -> PluginsConfigInput {
    let plugin_root = config_plugin_root(codex_home, plugin_name);
    write_file(
        &plugin_root.join(".codex-plugin/plugin.json"),
        &format!(r#"{{"name":"{plugin_name}"}}"#),
    );
    write_file(
        &plugin_root.join("skills/sample-search/SKILL.md"),
        "---\nname: sample-search\ndescription: search sample data\n---\n",
    );
    let mut layers = config
        .config_layer_stack
        .get_layers(
            crate::config_layers::PluginConfigLayerStackOrdering::LowestPrecedenceFirst,
            true,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let plugins_toml: toml::Value =
        toml::from_str(&format!("[plugins.\"{plugin_name}@test\"]\nenabled = true")).unwrap();
    // Merge into the existing user layer rather than appending a second
    // `User` layer for the same file, which never occurs in production.
    let user_index = layers
        .iter()
        .position(|layer| matches!(layer.name, ConfigLayerSource::User { .. }))
        .expect("base config must have a user layer");
    let merged = merge_toml_for_test(layers[user_index].config.clone(), plugins_toml);
    layers[user_index] = plugin_service_api::PluginConfigLayerEntry::new_with_config_folder(
        layers[user_index].name.clone(),
        merged,
        layers[user_index].config_folder(),
        // Preserve the original layer's disabled state instead of silently
        // enabling it (a disabled layer is filtered out of the effective config).
        layers[user_index].is_disabled(),
    );
    config.config_layer_stack = plugin_service_api::PluginConfigLayerStack::new(layers);
    config
}

/// Deep merge for tests, mirroring the production `merge_toml_values`
/// (`plugin-service-api/src/config_layers.rs`): tables merge recursively and
/// every non-table leaf is replaced by the overlay value. Named `_for_test` to
/// keep it distinct from that production helper.
fn merge_toml_for_test(mut base: toml::Value, overlay: toml::Value) -> toml::Value {
    match (base.as_table_mut(), overlay.as_table()) {
        (Some(base_table), Some(overlay_table)) => {
            for (key, value) in overlay_table {
                match base_table.get_mut(key) {
                    Some(existing) => {
                        *existing = merge_toml_for_test(existing.clone(), value.clone());
                    }
                    None => {
                        base_table.insert(key.clone(), value.clone());
                    }
                }
            }
            base
        }
        // Either side is not a table: the overlay wins, matching production.
        _ => overlay,
    }
}

fn config_plugin_root(codex_home: &Path, plugin_name: &str) -> std::path::PathBuf {
    codex_home
        .join("plugins/cache/test")
        .join(plugin_name)
        .join("local")
}

/// Stable, comparable view of the plugins a load returned.
fn plugin_names(outcome: &PluginLoadOutcome) -> Vec<String> {
    let mut names = outcome
        .plugins()
        .iter()
        .filter(|plugin| plugin.enabled && plugin.error.is_none())
        .map(|plugin| plugin.config_name.clone())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn alternating_distinct_keys_each_load_once() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_extra_plugin(base.clone(), "extra-a");
    let b = with_extra_plugin(base.clone(), "extra-b");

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

#[test]
fn capacity_is_eight() {
    // The brief pins the bound at 8; assert the constant rather than deriving
    // the test from it, so shrinking/growing the cache cannot silently pass.
    assert_eq!(EnabledOutcomeCache::CAPACITY, 8);
}

/// The non-table branch is the one the helper previously got wrong (it kept
/// `base` and dropped the overlay). Pin it so a regression is caught: the
/// plugin-loading tests only exercise the table/table path.
#[test]
fn merge_toml_for_test_overlay_wins_when_either_side_is_not_a_table() {
    use toml::Value;

    // Both non-table: overlay wins.
    assert_eq!(
        merge_toml_for_test(Value::Boolean(true), Value::Boolean(false)),
        Value::Boolean(false)
    );

    // Base non-table, overlay table: overlay wins wholesale.
    let overlay: Value = toml::from_str("[plugins.\"alpha@test\"]\nenabled = true").unwrap();
    assert_eq!(
        merge_toml_for_test(Value::Integer(1), overlay.clone()),
        overlay
    );

    // Base table, overlay non-table: overlay wins wholesale.
    let base: Value = toml::from_str("[plugins.\"sample@test\"]\nenabled = true").unwrap();
    assert_eq!(
        merge_toml_for_test(base, Value::Boolean(false)),
        Value::Boolean(false)
    );
}

/// The table/table branch must merge recursively: base-only keys survive and
/// overlay values replace conflicting ones. This is the path the plugin-loading
/// tests use, so pin it directly too.
#[test]
fn merge_toml_for_test_merges_tables_recursively() {
    let base: toml::Value = toml::from_str("a = 1\nb = 2\n[t]\nkeep = true\nreplace = 1").unwrap();
    let overlay: toml::Value = toml::from_str("b = 3\n[t]\nreplace = 2\nadded = 4").unwrap();
    let merged = merge_toml_for_test(base, overlay);

    let expected: toml::Value =
        toml::from_str("a = 1\nb = 3\n[t]\nkeep = true\nreplace = 2\nadded = 4").unwrap();
    assert_eq!(merged, expected);
}

/// A cached key must not suppress a forced reload.
///
/// This only covers the "bypass the cache" half. The other half — a forced
/// reload must not *join* an in-flight load — lives in
/// `single_flight::force_reload_does_not_join_an_in_flight_load`; the two
/// together pin the whole `force_reload` contract.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn warm_cache_force_reload_still_runs_a_real_load() {
    let codex_home = TempDir::new().unwrap();
    let (manager, config) = manager_and_config(codex_home.path()).await;

    manager.plugins_for_config(&config).await;
    assert_eq!(manager.enabled_load_count(), 1, "warm the cache");

    // A cached key must not suppress a forced reload.
    manager
        .plugins_for_config_with_force_reload(&config, /*force_reload*/ true)
        .await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "force_reload must run a real load even on a warm cache"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cache_hit_returns_the_entry_for_that_key() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    // Distinguishable outcomes: each config enables a differently named plugin,
    // so a wrong-entry hit would return the other plugin's name.
    let a = with_distinct_plugin(codex_home.path(), base.clone(), "alpha");
    let b = with_distinct_plugin(codex_home.path(), base.clone(), "beta");

    let a_first = manager.plugins_for_config(&a).await;
    let b_first = manager.plugins_for_config(&b).await;
    assert_ne!(
        plugin_names(&a_first),
        plugin_names(&b_first),
        "the two keys must load different outcomes for this test to mean anything"
    );

    // Hits must return each key's own outcome, not whichever is most recent.
    assert_eq!(
        plugin_names(&manager.plugins_for_config(&a).await),
        plugin_names(&a_first)
    );
    assert_eq!(
        plugin_names(&manager.plugins_for_config(&b).await),
        plugin_names(&b_first)
    );
    assert_eq!(manager.enabled_load_count(), 2, "hits must not reload");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reinserting_a_cached_key_does_not_evict_others() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let capacity = EnabledOutcomeCache::CAPACITY;
    let configs: Vec<PluginsConfigInput> = (0..capacity)
        .map(|i| with_extra_plugin(base.clone(), &format!("extra-k{i}")))
        .collect();
    for config in &configs {
        manager.plugins_for_config(config).await;
    }
    assert_eq!(manager.enabled_load_count(), capacity, "fill the cache");

    // Force a reload of the most-recently-used key (the last one inserted).
    // `insert` must replace it in place rather than append a duplicate: a
    // duplicate would push the list past capacity and evict the oldest key
    // (`k0`), even though nothing new was actually added.
    manager
        .plugins_for_config_with_force_reload(&configs[capacity - 1], /*force_reload*/ true)
        .await;
    assert_eq!(manager.enabled_load_count(), capacity + 1);

    // Every original key — including the oldest, `k0` — must still be cached.
    for config in &configs {
        manager.plugins_for_config(config).await;
    }
    assert_eq!(
        manager.enabled_load_count(),
        capacity + 1,
        "re-inserting an existing key must not evict another key"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_key_still_hits_after_other_keys_loaded() {
    let codex_home = TempDir::new().unwrap();
    let (manager, base) = manager_and_config(codex_home.path()).await;
    let a = with_extra_plugin(base.clone(), "extra-a");
    let b = with_extra_plugin(base.clone(), "extra-b");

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
        .map(|i| with_extra_plugin(base.clone(), &format!("extra-k{i}")))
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
    let overflow = with_extra_plugin(base.clone(), "extra-overflow");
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
    let a = with_extra_plugin(base.clone(), "extra-a");
    let b = with_extra_plugin(base.clone(), "extra-b");

    manager.plugins_for_config(&a).await;
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 2);

    manager.clear_cache();

    manager.plugins_for_config(&a).await;
    assert_eq!(manager.enabled_load_count(), 3, "a must reload after clear");
    manager.plugins_for_config(&b).await;
    assert_eq!(manager.enabled_load_count(), 4, "b must reload after clear");
}
