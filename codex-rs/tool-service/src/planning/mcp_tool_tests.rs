use super::mcp_call_tool_result_output_schema;
use super::parse_mcp_tool;
use crate::JsonSchema;
use crate::ToolDefinition;
use mcp_types::McpTool;
use pretty_assertions::assert_eq;
use std::collections::BTreeMap;

fn mcp_tool(name: &str, description: &str, input_schema: serde_json::Value) -> McpTool {
    McpTool {
        name: name.to_string(),
        title: None,
        description: Some(description.to_string()),
        input_schema,
        output_schema: None,
        annotations: None,
        execution: None,
        icons: None,
        meta: None,
    }
}

#[test]
fn parse_mcp_tool_inserts_empty_properties() {
    for input_schema in [
        serde_json::json!({"type": "object"}),
        serde_json::json!({"type": "object", "properties": null}),
    ] {
        let tool = mcp_tool("no_props", "No properties", input_schema.clone());

        assert_eq!(
            parse_mcp_tool(&tool).expect("parse MCP tool"),
            ToolDefinition {
                name: "no_props".to_string(),
                description: "No properties".to_string(),
                input_schema: JsonSchema::object(
                    BTreeMap::new(),
                    /*required*/ None,
                    /*additional_properties*/ None
                ),
                output_schema: Some(mcp_call_tool_result_output_schema(serde_json::json!({}))),
                defer_loading: false,
            }
        );
        assert_eq!(tool.input_schema, input_schema);
    }
}

#[test]
fn parse_mcp_tool_preserves_borrowed_schema_during_sanitization() {
    let input_schema = serde_json::json!({
        "type": "object",
        "properties": {"state": {"type": "string", "const": "ready"}},
        "required": ["state"],
    });
    let tool = mcp_tool("state", "State", input_schema.clone());
    let parsed = parse_mcp_tool(&tool).expect("parse populated MCP schema");
    assert_eq!(
        serde_json::to_value(parsed.input_schema).unwrap()["properties"]["state"]["enum"],
        serde_json::json!(["ready"]),
    );
    assert_eq!(tool.input_schema, input_schema);
}

#[test]
fn parse_mcp_tool_preserves_top_level_output_schema() {
    let mut tool = mcp_tool(
        "with_output",
        "Has output schema",
        serde_json::json!({
            "type": "object"
        }),
    );
    tool.output_schema = Some(serde_json::json!({
        "properties": {
            "result": {
                "properties": {
                    "nested": {}
                }
            }
        },
        "required": ["result"]
    }));

    assert_eq!(
        parse_mcp_tool(&tool).expect("parse MCP tool"),
        ToolDefinition {
            name: "with_output".to_string(),
            description: "Has output schema".to_string(),
            input_schema: JsonSchema::object(
                BTreeMap::new(),
                /*required*/ None,
                /*additional_properties*/ None
            ),
            output_schema: Some(mcp_call_tool_result_output_schema(serde_json::json!({
                "properties": {
                    "result": {
                        "properties": {
                            "nested": {}
                        }
                    }
                },
                "required": ["result"]
            }))),
            defer_loading: false,
        }
    );
}

#[test]
fn parse_mcp_tool_preserves_output_schema_without_inferred_type() {
    let mut tool = mcp_tool(
        "with_enum_output",
        "Has enum output schema",
        serde_json::json!({
            "type": "object"
        }),
    );
    tool.output_schema = Some(serde_json::json!({
        "enum": ["ok", "error"]
    }));

    assert_eq!(
        parse_mcp_tool(&tool).expect("parse MCP tool"),
        ToolDefinition {
            name: "with_enum_output".to_string(),
            description: "Has enum output schema".to_string(),
            input_schema: JsonSchema::object(
                BTreeMap::new(),
                /*required*/ None,
                /*additional_properties*/ None
            ),
            output_schema: Some(mcp_call_tool_result_output_schema(serde_json::json!({
                "enum": ["ok", "error"]
            }))),
            defer_loading: false,
        }
    );
}
