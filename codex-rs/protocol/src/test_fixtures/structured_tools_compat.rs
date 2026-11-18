// Included by both private consumer test modules; oracle is the prechange helper.
fn legacy_structured<'de, D>(deserializer: D) -> Result<Option<InitContextStructured>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(tag) = value.get("type").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    const KNOWN: &[&str] = &[
        "tools", "permissions", "apps", "skills", "workflows", "agents", "plugins",
        "agentRole", "environment", "multiAgentContext", "runtimeActivity",
    ];
    if !KNOWN.contains(&tag) {
        return Ok(None);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[derive(serde::Deserialize)]
struct LegacySection {
    #[serde(default, deserialize_with = "legacy_structured")]
    structured: Option<InitContextStructured>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "wrapper")]
enum ActualParent {
    Section(InjectedContextSection),
}

#[derive(serde::Deserialize)]
#[serde(tag = "wrapper")]
enum LegacyParent {
    Section(LegacySection),
}

#[derive(serde::Deserialize)]
struct ActualFlatten {
    #[serde(flatten)]
    parent: ActualParent,
}

#[derive(serde::Deserialize)]
struct LegacyFlatten {
    #[serde(flatten)]
    parent: LegacyParent,
}

fn compare(
    actual: serde_json::Result<InjectedContextSection>,
    expected: serde_json::Result<LegacySection>,
    raw: &str,
) {
    match (actual, expected) {
        (Ok(actual), Ok(expected)) => {
            assert_eq!(actual.structured, expected.structured, "{raw}");
            assert_eq!(
                serde_json::to_string(&actual.structured).unwrap(),
                serde_json::to_string(&expected.structured).unwrap(),
                "{raw}"
            );
            assert_eq!(actual.label, "Fixture", "{raw}");
            assert_eq!(actual.text, "exact", "{raw}");
        }
        (Err(actual), Err(expected)) => {
            // Raw line/column can differ after custom error wrapping.
            let actual = actual.to_string();
            let expected = expected.to_string();
            assert_eq!(
                actual.split(" at line ").next(),
                expected.split(" at line ").next(),
                "{raw}"
            );
        }
        _ => panic!("current/legacy acceptance differs: {raw}"),
    }
}

#[test]
fn tools_payload_matches_prechange_helper() {
    let mut cases: Vec<String> = include_str!("structured_tools.jsonl")
        .lines()
        .filter(|line| !line.is_empty())
        .map(|structured| {
            format!(r#"{{"label":"Fixture","text":"exact","structured":{structured}}}"#)
        })
        .collect();
    cases.push(r#"{"label":"Fixture","text":"exact"}"#.into());
    cases.push(r#"{"label":"Fixture","text":"exact","structured":null,"structured":{"type":"tools","tools":[]}}"#.into());
    cases.push(r#"{"label":"Fixture","text":"exact","structured":{"type":"tools","tools":[]},"structured":null}"#.into());
    for tag in [
        "permissions", "apps", "skills", "workflows", "agents", "plugins",
        "agentRole", "environment", "multiAgentContext", "runtimeActivity",
    ] {
        cases.push(format!(r#"{{"label":"Fixture","text":"exact","structured":{{"type":"{tag}"}}}}"#));
    }
    for raw in cases {
        compare(
            serde_json::from_str(&raw),
            serde_json::from_str(&raw),
            &raw,
        );
        compare(
            serde_json::from_slice(raw.as_bytes()),
            serde_json::from_slice(raw.as_bytes()),
            &raw,
        );
        let nested = raw.replacen('{', r#"{"wrapper":"Section","#, 1);
        compare(
            serde_json::from_str::<ActualFlatten>(&nested).map(|outer| match outer.parent {
                ActualParent::Section(section) => section,
            }),
            serde_json::from_str::<LegacyFlatten>(&nested).map(|outer| match outer.parent {
                LegacyParent::Section(section) => section,
            }),
            &nested,
        );
        // This entry starts after JSON has already collapsed duplicate keys.
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
            compare(
                serde_json::from_value(value.clone()),
                serde_json::from_value(value),
                &raw,
            );
        }
    }
}
