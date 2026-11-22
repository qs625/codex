use super::*;

/// Write a plugin whose `.mcp.json` defines a shared server name plus one
/// plugin-unique server. The shared name is what exercises cross-plugin
/// duplicate detection.
fn write_plugin_with_mcp(
    codex_home: &TempDir,
    plugin_name: &str,
    shared_server: &str,
    unique_server: &str,
) {
    let plugin_root = codex_home
        .path()
        .join("plugins/cache")
        .join("test")
        .join(plugin_name)
        .join("local");
    write_file(
        &plugin_root.join(".codex-plugin/plugin.json"),
        &format!(r#"{{"name":"{plugin_name}"}}"#),
    );
    write_file(
        &plugin_root.join(".mcp.json"),
        &format!(
            r#"{{"mcpServers":{{"{shared_server}":{{"type":"http","url":"https://{plugin_name}.example/mcp"}},"{unique_server}":{{"type":"http","url":"https://{plugin_name}-unique.example/mcp"}}}}}}"#
        ),
    );
}

fn plugin_config_toml_for_keys(keys: &[&str]) -> String {
    let mut plugins = toml::map::Map::new();
    for key in keys {
        let mut plugin = toml::map::Map::new();
        plugin.insert("enabled".to_string(), Value::Boolean(true));
        plugins.insert(format!("{key}@test"), Value::Table(plugin));
    }
    let mut features = toml::map::Map::new();
    features.insert("plugins".to_string(), Value::Boolean(true));

    let mut root = toml::map::Map::new();
    root.insert("features".to_string(), Value::Table(features));
    root.insert("plugins".to_string(), Value::Table(plugins));
    toml::to_string(&Value::Table(root)).expect("plugin test config should serialize")
}

/// Loading is bounded-parallel but must fold back in configured order, so the
/// `config_name` sequence is exactly the sorted order the serial loop produced.
#[tokio::test]
async fn parallel_load_preserves_plugin_config_name_order() {
    let codex_home = TempDir::new().unwrap();
    let keys = ["zeta", "alpha", "mike", "bravo", "yankee", "charlie"];
    for key in keys {
        write_plugin_with_mcp(&codex_home, key, "shared", &format!("{key}-only"));
    }
    let outcome = load_plugins_from_config(
        &plugin_config_toml_for_keys(&keys),
        codex_home.path(),
    )
    .await;

    // The serial loop sorted configured plugins by key before loading, and
    // `buffered` preserves that order.
    let expected: Vec<String> = {
        let mut sorted = keys.to_vec();
        sorted.sort_unstable();
        sorted.into_iter().map(|key| format!("{key}@test")).collect()
    };
    let actual: Vec<String> = outcome
        .plugins()
        .iter()
        .map(|plugin| plugin.config_name.clone())
        .collect();
    assert_eq!(actual, expected);
}

/// Under parallel loading the duplicate MCP-server-name warning must still be
/// attributed to the same (earlier, later) plugin pair as the serial loop: the
/// first plugin in sorted order keeps the shared server, every later plugin is
/// warned with that first plugin as `previous_plugin`.
#[tokio::test]
async fn parallel_load_detects_duplicate_mcp_names_in_order() {
    use tracing::Level;
    use tracing_subscriber::fmt::format::FmtSpan;
    use tracing_test::internal::MockWriter;

    let codex_home = TempDir::new().unwrap();
    let keys = ["bravo", "alpha", "charlie", "delta"];
    for key in keys {
        write_plugin_with_mcp(&codex_home, key, "shared", &format!("{key}-only"));
    }
    let config_toml = plugin_config_toml_for_keys(&keys);

    let buffer: &'static std::sync::Mutex<Vec<u8>> =
        Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
    let subscriber = tracing_subscriber::fmt()
        .with_level(true)
        .with_ansi(false)
        .with_max_level(Level::WARN)
        .with_span_events(FmtSpan::NONE)
        .with_writer(MockWriter::new(buffer))
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let outcome = load_plugins_from_config(&config_toml, codex_home.path()).await;
    assert_eq!(outcome.plugins().len(), 4);

    // Sorted order is alpha, bravo, charlie, delta. The first plugin claims
    // `shared`; each later plugin warns against the immediately previous
    // claimant (the serial loop overwrites the map entry on every claim), so the
    // attribution chain is alpha<-bravo<-charlie<-delta exactly as serial.
    let logs = String::from_utf8(buffer.lock().expect("buffer lock").clone())
        .expect("utf8 logs");
    for (later, previous) in [
        ("bravo@test", "alpha@test"),
        ("charlie@test", "bravo@test"),
        ("delta@test", "charlie@test"),
    ] {
        assert!(
            logs.contains(&format!(r#"plugin="{later}""#))
                && logs.contains(&format!(r#"previous_plugin="{previous}""#)),
            "expected duplicate warning {later}<-{previous}; logs:\n{logs}"
        );
    }
    assert!(
        !logs.contains(r#"plugin="alpha@test" previous_plugin"#),
        "the first plugin must not be warned as a duplicate; logs:\n{logs}"
    );
}
