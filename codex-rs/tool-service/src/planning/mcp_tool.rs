use crate::ToolDefinition;
use crate::parse_tool_input_schema;
use mcp_types::McpTool;
use serde_json::Value as JsonValue;
use serde_json::json;

pub fn parse_mcp_tool(tool: &McpTool) -> Result<ToolDefinition, serde_json::Error> {
    // OpenAI models mandate the "properties" field in the schema. Some MCP
    // servers omit it (or set it to null), so we insert an empty object to
    // match the behavior of the Agents SDK.
    let normalized_input_schema = if let JsonValue::Object(obj) = &tool.input_schema
        && obj.get("properties").is_none_or(serde_json::Value::is_null)
    {
        let mut obj = obj.clone();
        obj.insert(
            "properties".to_string(),
            serde_json::Value::Object(serde_json::Map::new()),
        );
        Some(JsonValue::Object(obj))
    } else {
        None
    };

    let input_schema =
        parse_tool_input_schema(normalized_input_schema.as_ref().unwrap_or(&tool.input_schema))?;
    let structured_content_schema = tool
        .output_schema
        .clone()
        .unwrap_or_else(|| JsonValue::Object(serde_json::Map::new()));

    Ok(ToolDefinition {
        name: tool.name.clone(),
        description: tool.description.clone().unwrap_or_default(),
        input_schema,
        output_schema: Some(mcp_call_tool_result_output_schema(
            structured_content_schema,
        )),
        defer_loading: false,
    })
}

pub fn mcp_call_tool_result_output_schema(structured_content_schema: JsonValue) -> JsonValue {
    json!({
        "type": "object",
        "properties": {
            "content": {
                "type": "array",
                "items": {
                    "type": "object"
                }
            },
            "structuredContent": structured_content_schema,
            "isError": {
                "type": "boolean"
            },
            "_meta": {
                "type": "object"
            }
        },
        "required": ["content"],
        "additionalProperties": false
    })
}

#[cfg(test)]
#[path = "mcp_tool_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mcp_tool_measure.rs"]
mod measure;
