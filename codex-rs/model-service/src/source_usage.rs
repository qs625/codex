use protocol::protocol::SourceTokenCount;
use serde_json::Value;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

pub(crate) fn response_input(body: &[u8]) -> SourceTokenCount {
    count_from_body(body, &["usage", "input_tokens"])
}

pub(crate) fn response_cache(body: &[u8]) -> SourceTokenCount {
    count_from_body(body, &["usage", "input_tokens_details", "cached_tokens"])
}

pub(crate) fn chat_cache(body: &[u8]) -> SourceTokenCount {
    count_from_body(body, &["usage", "prompt_tokens_details", "cached_tokens"])
}

/// Statistics are best effort and run only after the original response decoder.
/// Ignore unrelated fields exactly as a response struct does, including large
/// numbers. Duplicate keys on the selected path cannot prove a unique count.
fn count_from_body(body: &[u8], path: &[&str]) -> SourceTokenCount {
    struct CountPath<'a>(&'a [&'a str]);

    impl<'de> DeserializeSeed<'de> for CountPath<'_> {
        type Value = SourceTokenCount;

        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
            if self.0.is_empty() {
                return Ok(match Value::deserialize(deserializer)? {
                    Value::Null => SourceTokenCount::Missing,
                    Value::Number(number) => number.as_i64().map_or(
                        SourceTokenCount::Invalid,
                        |value| SourceTokenCount::Integer { value },
                    ),
                    _ => SourceTokenCount::Invalid,
                });
            }
            deserializer.deserialize_option(self)
        }
    }

    impl<'de> Visitor<'de> for CountPath<'_> {
        type Value = SourceTokenCount;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("an optional count object")
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(SourceTokenCount::Missing)
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(SourceTokenCount::Missing)
        }

        fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
            deserializer.deserialize_map(self)
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut result = None;
            while let Some(key) = map.next_key::<String>()? {
                if key == self.0[0] {
                    if result.is_some() {
                        return Err(serde::de::Error::custom("duplicate source count field"));
                    }
                    result = Some(map.next_value_seed(CountPath(&self.0[1..]))?);
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(result.unwrap_or(SourceTokenCount::Missing))
        }
    }
    let mut decoder = serde_json::Deserializer::from_slice(body);
    CountPath(path).deserialize(&mut decoder).unwrap_or(SourceTokenCount::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn optional_count_preserves_raw_values_and_invalid_shapes() {
        use SourceTokenCount::*;
        let cases = [
            (json!(null), Missing),
            (json!({}), Missing),
            (json!({"details": null}), Missing),
            (json!({"details": {}}), Missing),
            (json!({"details": {"count": null}}), Missing),
            (json!({"details": {"count": 0}}), Integer { value: 0 }),
            (json!({"details": {"count": -3}}), Integer { value: -3 }),
            (json!({"details": {"count": 42}}), Integer { value: 42 }),
            (json!({"details": {"count": i64::MAX}}), Integer { value: i64::MAX }),
            (json!({"details": {"count": i64::MIN}}), Integer { value: i64::MIN }),
            (json!({"details": {"count": 1.0}}), Invalid),
            (json!({"details": {"count": u64::MAX}}), Invalid),
            (json!({"details": {"count": "1"}}), Invalid),
            (json!({"details": {"count": true}}), Invalid),
            (json!({"details": {"count": []}}), Invalid),
            (json!({"details": {"count": {}}}), Invalid),
            (json!({"details": false}), Invalid),
            (json!([]), Invalid),
        ];
        for (value, expected) in cases {
            assert_eq!(count_from_body(&serde_json::to_vec(&value).unwrap(), &["details", "count"]), expected, "{value}");
        }
    }
}
