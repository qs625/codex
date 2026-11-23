use super::*;
use serde_json::json;

fn tool(server: &str, name: &str, schema: Value) -> ToolInfo {
    ToolInfo {
        server_name: server.to_string(),
        supports_parallel_tool_calls: false,
        server_origin: None,
        callable_name: name.to_string(),
        callable_namespace: format!("mcp__{server}__"),
        namespace_description: None,
        tool: mcp_types::McpTool::new(name, format!("{server} tool {name}"), schema),
        connector_id: None,
        connector_name: None,
        plugin_display_names: Vec::new(),
    }
}

fn unsupported_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "oneOf": [
            {"required": ["action"]},
            {"required": ["actions"]}
        ]
    })
}

#[test]
fn cap_evicts_oldest_rejection_instead_of_warning_on_every_build() {
    reset_registry_for_test();

    // Fill past the cap, then revisit an evicted tool and a fresh tool.
    let total = MAX_REMEMBERED_REJECTIONS + 2;
    for index in 0..total {
        let info = tool(
            "cap-server",
            &format!("cap_tool_{index}"),
            unsupported_schema(),
        );
        assert!(convert_mcp_tool_for_spec(&info, false, "cap test").is_none());
        assert!(convert_mcp_tool_for_spec(&info, false, "cap test").is_none());
    }
    let stats = take_schema_conversion_stats();
    assert_eq!(
        stats.warnings, total,
        "every distinct tool must warn exactly once, including past the cap"
    );
    assert_eq!(stats.attempted, total, "each tool converts once");
    assert_eq!(
        stats.skipped, total,
        "each tool's second build is skipped, cap or not"
    );

    // The oldest entries were evicted, so they convert (and warn) again rather
    // than being permanently mis-skipped; the newest are still remembered.
    let oldest = tool("cap-server", "cap_tool_0", unsupported_schema());
    assert!(convert_mcp_tool_for_spec(&oldest, false, "cap test").is_none());
    let newest = tool(
        "cap-server",
        &format!("cap_tool_{}", total - 1),
        unsupported_schema(),
    );
    assert!(convert_mcp_tool_for_spec(&newest, false, "cap test").is_none());
    let after = take_schema_conversion_stats();
    assert_eq!(after.warnings, 1, "only the evicted tool warns again");
    assert_eq!(after.attempted, 1);
    assert_eq!(after.skipped, 1, "the newest tool is still remembered");
}

#[test]
fn fingerprint_is_order_independent_for_schema_objects() {
    let a = json!({"type": "object", "properties": {"x": {"type": "string"}}});
    let b = json!({"properties": {"x": {"type": "string"}}, "type": "object"});
    assert_eq!(schema_fingerprint(&a), schema_fingerprint(&b));

    let different = json!({"type": "object", "properties": {"x": {"type": "number"}}});
    assert_ne!(schema_fingerprint(&a), schema_fingerprint(&different));
}
