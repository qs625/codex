use serde_json::Value as JsonValue;
use sha2::Digest;
use sha2::Sha256;
use toml::Value as TomlValue;

/// Computes a stable content fingerprint for a TOML config layer.
///
/// Converting a `toml::Value` to a `serde_json::Value` and serializing the
/// canonical form cannot fail: TOML tables only have string keys, datetimes
/// serialize to the documented private-tag object, and non-finite floats are
/// represented as JSON null by `serde_json`. Failing loudly keeps a broken
/// encoding from silently collapsing distinct values onto the same digest.
#[expect(clippy::expect_used)]
pub fn version_for_toml(value: &TomlValue) -> String {
    let json = serde_json::to_value(value).expect("toml value should convert to JSON");
    let canonical = canonical_json(&json);
    let serialized = serde_json::to_vec(&canonical).expect("JSON value should serialize");
    let mut hasher = Sha256::new();
    hasher.update(serialized);
    let hash = hasher.finalize();
    let hex = hash
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("sha256:{hex}")
}

fn canonical_json(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Object(map) => {
            let mut sorted = serde_json::Map::new();
            let mut keys = map.keys().cloned().collect::<Vec<_>>();
            keys.sort();
            for key in keys {
                if let Some(val) = map.get(&key) {
                    sorted.insert(key, canonical_json(val));
                }
            }
            JsonValue::Object(sorted)
        }
        JsonValue::Array(items) => JsonValue::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_fingerprint_literal_goldens() {
        // Independently computed with Python json.dumps(ensure_ascii=False,
        // sort_keys=True, separators=(',', ':')) and hashlib.sha256 over UTF-8.
        let cases = [
            (
                TomlValue::Table(toml::Table::new()),
                "sha256:44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a",
            ),
            (
                TomlValue::Array(vec![TomlValue::Integer(1), TomlValue::Integer(2)]),
                "sha256:49a64717d5d4cb19952e6eac2946415cf6879adacf9908e7d872332d32c6e684",
            ),
            (
                TomlValue::Array(vec![TomlValue::Integer(2), TomlValue::Integer(1)]),
                "sha256:af1a1fc110b6094c48582b0ef83553cb7908d7a4365424eef28e76ef6c88d630",
            ),
            (
                TomlValue::Boolean(true),
                "sha256:b5bea41b6c623f7c09f1bf24dcae58ebab3c0cdd90ad966bc43a45b44867e12b",
            ),
            (
                TomlValue::Integer(42),
                "sha256:73475cb40a568e8da8a045ced110137e159f890ac4da883b6b17dc651b3a8049",
            ),
            (
                TomlValue::Float(1.5),
                "sha256:9f29a130438b81170b92a42650f9a94291ecad60bd47af2a3886e75f7f728725",
            ),
            (
                TomlValue::String("雪é".to_owned()),
                "sha256:483949924d8c4e5f2bd04b7cd0cf59e59d8b356e7b7e28bd831ba267128f4d85",
            ),
            (
                // Datetime serializes to a TOML private marker object in JSON.
                TomlValue::Datetime("1979-05-27".parse().unwrap()),
                "sha256:6f6c1ee508cc9494f6adfbbc247a4d710b1cce5ea2514932d30675458f58f620",
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(version_for_toml(&value), expected, "{value:?}");
        }
    }

    #[test]
    fn nested_key_order_has_the_same_literal_fingerprint() {
        for source in [
            "z = 2\n[a]\nz = false\na = 1",
            "a = { a = 1, z = false }\nz = 2",
        ] {
            let value = toml::from_str::<TomlValue>(source).unwrap();
            assert_eq!(
                version_for_toml(&value),
                "sha256:598be29fb2c84a325193ff2be5396aac01856048a5baad36639df736713bce64"
            );
        }
    }

    #[test]
    fn non_finite_floats_follow_serde_json_null_encoding() {
        // `toml::Value::Float(NaN)` serializes through `serde_json::to_value`,
        // which encodes non-finite floats as JSON null rather than failing.
        assert_eq!(
            version_for_toml(&TomlValue::Float(f64::NAN)),
            // sha256 of the JSON text `null`.
            "sha256:74234e98afe7498fb5daf1f36ac2d78acc339464f950703b8c019892f982b90b"
        );
    }

    #[test]
    fn canonical_json_preserves_null_and_array_order_and_sorts_nested_objects() {
        let mut nested = serde_json::Map::new();
        nested.insert("z".to_owned(), JsonValue::Bool(false));
        nested.insert("a".to_owned(), JsonValue::Null);
        let value = JsonValue::Array(vec![JsonValue::Object(nested), JsonValue::Null]);
        assert_eq!(
            serde_json::to_string(&canonical_json(&value)).unwrap(),
            r#"[{"a":null,"z":false},null]"#
        );
        assert_eq!(canonical_json(&JsonValue::Null), JsonValue::Null);
    }
}
