use super::*;

/// Build a manager plus a real plugins config from `codex_home`, with one
/// cached plugin so a real cold load has work to do.
async fn manager_and_config(codex_home: &Path) -> (Arc<PluginsManager>, PluginsConfigInput) {
    manager_and_config_named(codex_home, "sample").await
}

/// Like [`manager_and_config`] but with a configurable plugin key, so callers
/// can build two configs whose `config_version` differs.
async fn manager_and_config_named(
    codex_home: &Path,
    plugin_name: &str,
) -> (Arc<PluginsManager>, PluginsConfigInput) {
    let plugin_root = codex_home
        .join("plugins/cache/test")
        .join(plugin_name)
        .join("local");
    write_file(
        &plugin_root.join(".codex-plugin/plugin.json"),
        &format!(r#"{{"name":"{plugin_name}"}}"#),
    );
    write_file(
        &plugin_root.join("skills/sample-search/SKILL.md"),
        "---\nname: sample-search\ndescription: search sample data\n---\n",
    );
    let config_toml = plugin_config_toml_with_plugin_key(
        /*enabled*/ true,
        /*plugins_feature_enabled*/ true,
        plugin_name,
    );
    write_file(
        &codex_home.join(CONFIG_TOML_FILE),
        &config_toml,
    );
    let config = load_config(codex_home, codex_home).await;
    (
        Arc::new(PluginsManager::new(codex_home.to_path_buf())),
        config,
    )
}

/// Open the gate so any loads blocked on it proceed, then drop it.
fn open_gate(tx: tokio::sync::watch::Sender<bool>) {
    let _ = tx.send(true);
}

/// Give spawned callers time to reach the cache miss and block on the closed
/// gate / in-flight slot. The gate makes progress deterministic: a real load
/// cannot finish until [`open_gate`], so this only waits for the callers to
/// arrive, not for loads to complete.
async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_same_key_cold_load_runs_once() {
    let codex_home = TempDir::new().unwrap();
    let (manager, config) = manager_and_config(codex_home.path()).await;
    let gate = manager.install_test_load_gate();

    // All eight callers start before any load can finish because the gate is
    // closed, so exactly one becomes the leader and the rest wait.
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let manager = Arc::clone(&manager);
            let config = config.clone();
            tokio::spawn(async move { manager.plugins_for_config(&config).await })
        })
        .collect();

    // Let every caller reach the cache miss and register/wait.
    settle().await;
    assert_eq!(
        manager.enabled_load_count(),
        1,
        "exactly one leader must enter the load while others wait"
    );

    open_gate(gate);

    let mut outcomes = Vec::new();
    for handle in handles {
        outcomes.push(handle.await.expect("caller joins"));
    }
    assert_eq!(
        manager.enabled_load_count(),
        1,
        "the shared load must not run again"
    );
    let first = outcomes.first().expect("at least one outcome");
    assert!(
        outcomes.iter().all(|outcome| outcome == first),
        "every caller must observe the same result"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn different_config_versions_load_independently() {
    let codex_home_a = TempDir::new().unwrap();
    let codex_home_b = TempDir::new().unwrap();
    let (manager, config_a) = manager_and_config(codex_home_a.path()).await;
    // A different plugin key yields a different `config_version`, so the two
    // calls must not coalesce.
    let config_b = manager_and_config_named(codex_home_b.path(), "other")
        .await
        .1;
    // The two configs differ, so they hash to different keys and must not
    // coalesce even though they load through the same manager.
    let gate = manager.install_test_load_gate();

    let a = {
        let manager = Arc::clone(&manager);
        let config = config_a.clone();
        tokio::spawn(async move { manager.plugins_for_config(&config).await })
    };
    let b = {
        let manager = Arc::clone(&manager);
        let config = config_b.clone();
        tokio::spawn(async move { manager.plugins_for_config(&config).await })
    };
    settle().await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "two distinct keys must each run their own load"
    );

    open_gate(gate);
    a.await.expect("a joins");
    b.await.expect("b joins");
    assert_eq!(manager.enabled_load_count(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn force_reload_does_not_join_an_in_flight_load() {
    let codex_home = TempDir::new().unwrap();
    let (manager, config) = manager_and_config(codex_home.path()).await;
    let gate = manager.install_test_load_gate();

    let shared = {
        let manager = Arc::clone(&manager);
        let config = config.clone();
        tokio::spawn(async move { manager.plugins_for_config(&config).await })
    };
    settle().await;
    // A forced reload must run its own load instead of attaching to the
    // in-flight one.
    let forced = {
        let manager = Arc::clone(&manager);
        let config = config.clone();
        tokio::spawn(async move {
            manager
                .plugins_for_config_with_force_reload(&config, /*force_reload*/ true)
                .await
        })
    };
    settle().await;
    assert_eq!(
        manager.enabled_load_count(),
        2,
        "force_reload runs a separate load rather than joining the shared one"
    );

    open_gate(gate);
    shared.await.expect("shared joins");
    forced.await.expect("forced joins");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cache_hit_after_load_is_fast_and_does_not_reload() {
    let codex_home = TempDir::new().unwrap();
    let (manager, config) = manager_and_config(codex_home.path()).await;
    // First call is a real load.
    manager.plugins_for_config(&config).await;
    assert_eq!(manager.enabled_load_count(), 1);
    // Subsequent concurrent calls hit the cache and must not load again.
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let manager = Arc::clone(&manager);
            let config = config.clone();
            tokio::spawn(async move { manager.plugins_for_config(&config).await })
        })
        .collect();
    for handle in handles {
        handle.await.expect("caller joins");
    }
    assert_eq!(
        manager.enabled_load_count(),
        1,
        "cache hits must not trigger another load"
    );
}
