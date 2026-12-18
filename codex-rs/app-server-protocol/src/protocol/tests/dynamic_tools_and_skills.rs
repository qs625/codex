use super::*;

fn assert_dynamic_tool_spec_input(value: serde_json::Value, expected_defer_loading: bool) {
    let app: DynamicToolSpec = serde_json::from_value(value.clone()).expect("app deserialize");
    let core: protocol::dynamic_tools::DynamicToolSpec =
        serde_json::from_value(value.clone()).expect("core deserialize");
    assert_eq!(app.namespace, core.namespace);
    assert_eq!(app.name, core.name);
    assert_eq!(app.description, core.description);
    assert_eq!(app.input_schema, core.input_schema);
    assert_eq!(app.defer_loading, expected_defer_loading);
    assert_eq!(core.defer_loading, expected_defer_loading);
    assert_eq!(app.name, "lookup");
    assert_eq!(app.description, "description");
    assert_eq!(app.input_schema, json!({"type": "object"}));
    assert_eq!(
        app.namespace,
        value
            .get("namespace")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
    );
}

#[test]
fn dynamic_tool_spec_loading_compatibility_matrix() {
    // None represents an absent field; Some(Null) is an explicit null.
    let options = [
        None,
        Some(json!(null)),
        Some(json!(false)),
        Some(json!(true)),
    ];
    for (new_index, new) in options.iter().enumerate() {
        for (legacy_index, legacy) in options.iter().enumerate() {
            let mut value = json!({
                "name": "lookup",
                "description": "description",
                "inputSchema": {"type": "object"},
            });
            if let Some(new) = new {
                value["deferLoading"] = new.clone();
            }
            if let Some(legacy) = legacy {
                value["exposeToContext"] = legacy.clone();
            }
            let expected = [
                [false, false, true, false],
                [false, false, true, false],
                [false, false, false, false],
                [true, true, true, true],
            ][new_index][legacy_index];
            assert_dynamic_tool_spec_input(value, expected);
        }
    }
}

#[test]
fn dynamic_tool_spec_namespace_and_unknown_fields() {
    for namespace in [None, Some(json!(null)), Some(json!("tools"))] {
        let mut value = json!({
            "name": "lookup",
            "description": "description",
            "inputSchema": {"type": "object"},
            "unknown": {"ignored": true},
        });
        if let Some(namespace) = namespace {
            value["namespace"] = namespace;
        }
        assert_dynamic_tool_spec_input(value, false);
    }
}

#[test]
fn dynamic_tool_spec_errors_preserve_exact_messages() {
    let valid = json!({
        "name": "lookup",
        "description": "description",
        "inputSchema": {},
    });
    for field in ["name", "description", "inputSchema"] {
        let mut value = valid.clone();
        value.as_object_mut().unwrap().remove(field);
        let expected = format!("missing field `{field}`");
        assert_eq!(
            serde_json::from_value::<DynamicToolSpec>(value.clone())
                .unwrap_err()
                .to_string(),
            expected,
        );
        assert_eq!(
            serde_json::from_value::<protocol::dynamic_tools::DynamicToolSpec>(value)
                .unwrap_err()
                .to_string(),
            expected,
        );
    }
    for fields in [
        json!({"deferLoading": "bad"}),
        json!({"exposeToContext": "bad"}),
        json!({"deferLoading": false, "exposeToContext": "bad"}),
        json!({"deferLoading": true, "exposeToContext": "bad"}),
        json!({"deferLoading": "bad", "exposeToContext": true}),
    ] {
        let mut value = valid.clone();
        value
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let expected = "invalid type: string \"bad\", expected a boolean";
        assert_eq!(
            serde_json::from_value::<DynamicToolSpec>(value.clone())
                .unwrap_err()
                .to_string(),
            expected,
        );
        assert_eq!(
            serde_json::from_value::<protocol::dynamic_tools::DynamicToolSpec>(value)
                .unwrap_err()
                .to_string(),
            expected,
        );
    }
    let duplicate = r#"{"name":"a","name":"b","description":"d","inputSchema":{}}"#;
    let expected = "duplicate field `name` at line 1 column 18";
    assert_eq!(
        serde_json::from_str::<DynamicToolSpec>(duplicate)
            .unwrap_err()
            .to_string(),
        expected,
    );
    assert_eq!(
        serde_json::from_str::<protocol::dynamic_tools::DynamicToolSpec>(duplicate)
            .unwrap_err()
            .to_string(),
        expected,
    );
}

#[test]
fn dynamic_tool_spec_serialization_keeps_distinct_wire_contracts() {
    for defer_loading in [false, true] {
        let value = json!({
            "name": "lookup",
            "description": "description",
            "inputSchema": {},
            "deferLoading": defer_loading,
        });
        let app: DynamicToolSpec = serde_json::from_value(value.clone()).unwrap();
        let core: protocol::dynamic_tools::DynamicToolSpec = serde_json::from_value(value).unwrap();
        let mut expected_app = json!({
            "namespace": null,
            "name": "lookup",
            "description": "description",
            "inputSchema": {},
        });
        if defer_loading {
            expected_app["deferLoading"] = json!(true);
        }
        assert_eq!(serde_json::to_value(app).unwrap(), expected_app);
        assert_eq!(
            serde_json::to_value(core).unwrap(),
            json!({
                "name": "lookup",
                "description": "description",
                "inputSchema": {},
                "deferLoading": defer_loading,
            }),
        );
    }
}

#[test]
fn skills_list_params_serialization_uses_force_reload() {
    assert_eq!(
        serde_json::to_value(SkillsListParams {
            cwds: Vec::new(),
            force_reload: false,
        })
        .unwrap(),
        json!({}),
    );

    assert_eq!(
        serde_json::to_value(SkillsListParams {
            cwds: vec![PathBuf::from("/repo")],
            force_reload: true,
        })
        .unwrap(),
        json!({
            "cwds": ["/repo"],
            "forceReload": true,
        }),
    );
}

