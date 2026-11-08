use serde_json::Value as JsonValue;
use std::collections::BTreeMap;

pub fn collect_plugin_enabled_candidates<'a>(
    edits: impl Iterator<Item = (&'a String, &'a JsonValue)>,
) -> BTreeMap<String, bool> {
    let mut pending_changes = BTreeMap::new();
    for (key_path, value) in edits {
        let mut segments = key_path.split('.');
        match (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) {
            (Some("plugins"), Some(plugin_id), Some("enabled"), None) if value.is_boolean() => {
                if let Some(enabled) = value.as_bool() {
                    pending_changes.insert(plugin_id.to_string(), enabled);
                }
            }
            (Some("plugins"), Some(plugin_id), None, None) => {
                if let Some(enabled) = value.get("enabled").and_then(JsonValue::as_bool) {
                    pending_changes.insert(plugin_id.to_string(), enabled);
                }
            }
            (Some("plugins"), None, None, None) => {
                let Some(entries) = value.as_object() else {
                    continue;
                };
                for (plugin_id, plugin_value) in entries {
                    let Some(enabled) = plugin_value.get("enabled").and_then(JsonValue::as_bool)
                    else {
                        continue;
                    };
                    pending_changes.insert(plugin_id.clone(), enabled);
                }
            }
            _ => {}
        }
    }

    pending_changes
}

#[cfg(test)]
mod tests {
    use super::collect_plugin_enabled_candidates;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn collect_plugin_enabled_candidates_tracks_direct_and_table_writes() {
        let candidates = collect_plugin_enabled_candidates(
            [
                (&"plugins.sample@test.enabled".to_string(), &json!(true)),
                (
                    &"plugins.other@test".to_string(),
                    &json!({ "enabled": false, "ignored": true }),
                ),
                (
                    &"plugins".to_string(),
                    &json!({
                        "nested@test": { "enabled": true },
                        "skip@test": { "name": "skip" },
                    }),
                ),
            ]
            .into_iter(),
        );

        assert_eq!(
            candidates,
            BTreeMap::from([
                ("nested@test".to_string(), true),
                ("other@test".to_string(), false),
                ("sample@test".to_string(), true),
            ])
        );
    }

    #[test]
    fn collect_plugin_enabled_candidates_uses_last_write_for_same_plugin() {
        let candidates = collect_plugin_enabled_candidates(
            [
                (&"plugins.sample@test.enabled".to_string(), &json!(true)),
                (
                    &"plugins.sample@test".to_string(),
                    &json!({ "enabled": false }),
                ),
            ]
            .into_iter(),
        );

        assert_eq!(
            candidates,
            BTreeMap::from([("sample@test".to_string(), false)])
        );
    }

    #[test]
    fn collect_plugin_enabled_candidates_preserves_raw_paths_and_last_valid_write() {
        let cases = [
            (
                vec![("plugins.sample@test.enabled.extra", json!(true))],
                BTreeMap::new(),
            ),
            (
                vec![("plugins.sample@test.enabled.", json!(true))],
                BTreeMap::new(),
            ),
            (vec![("plugins..enabled.", json!(true))], BTreeMap::new()),
            (
                vec![("plugins..enabled", json!(true))],
                BTreeMap::from([("".to_string(), true)]),
            ),
            (
                vec![("plugins.", json!({ "enabled": false }))],
                BTreeMap::from([("".to_string(), false)]),
            ),
            (
                vec![("plugins..", json!({ "enabled": true }))],
                BTreeMap::new(),
            ),
            (
                vec![
                    ("", json!(true)),
                    ("Plugins.sample@test.enabled", json!(true)),
                    (" plugins.sample@test.enabled", json!(true)),
                    ("plugins.sample@test.enabled ", json!(true)),
                ],
                BTreeMap::new(),
            ),
            (
                vec![("plugins. 插件@test .enabled", json!(false))],
                BTreeMap::from([(" 插件@test ".to_string(), false)]),
            ),
            (
                vec![
                    ("plugins.sample@test.enabled", json!("true")),
                    ("plugins.sample@test.enabled", json!(null)),
                    ("plugins.sample@test.enabled", json!({ "enabled": true })),
                    ("plugins.sample@test", json!(true)),
                    ("plugins.sample@test", json!({ "enabled": "false" })),
                    ("plugins.sample@test", json!([])),
                ],
                BTreeMap::new(),
            ),
            (
                vec![
                    ("plugins", json!(null)),
                    ("plugins", json!(true)),
                    ("plugins", json!([])),
                ],
                BTreeMap::new(),
            ),
            (
                vec![(
                    "plugins",
                    json!({
                        "a.b@test": { "enabled": true },
                        "": { "enabled": false },
                        "not-a-table": true,
                        "not-a-bool": { "enabled": "true" },
                    }),
                )],
                BTreeMap::from([("".to_string(), false), ("a.b@test".to_string(), true)]),
            ),
            (
                vec![
                    ("plugins.sample@test.enabled", json!(true)),
                    ("plugins.sample@test", json!({ "enabled": false })),
                    ("plugins", json!({ "sample@test": { "enabled": true } })),
                    ("plugins.sample@test.enabled", json!("false")),
                    ("plugins.sample@test.enabled.extra", json!(false)),
                    ("plugins.sample@test", json!({ "enabled": null })),
                    ("plugins", json!({ "sample@test": { "enabled": [] } })),
                ],
                BTreeMap::from([("sample@test".to_string(), true)]),
            ),
        ];

        for (edits, expected) in cases {
            let edits = edits
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect::<Vec<_>>();
            let candidates =
                collect_plugin_enabled_candidates(edits.iter().map(|(key, value)| (key, value)));
            assert_eq!(candidates, expected, "edits: {edits:?}");
        }
    }
}
