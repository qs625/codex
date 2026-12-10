use crate::ToolDefinition;
use crate::parse_tool_input_schema;
use crate::planning::ResponsesApiNamespace;
use crate::planning::ResponsesApiNamespaceTool;
use crate::planning::ToolSpec;
use crate::planning::convert_mcp_tool_for_spec;
use mcp_types::McpTool;
use mcp_types::ToolInfo;
use serde_json::Value as JsonValue;
use serde_json::json;

/// Builds a namespaced `ToolSpec` from an MCP `ToolInfo`.
///
/// Returns `None` when the tool has no namespace or its input schema cannot be
/// converted. `invalid_schema_message` is the caller-specific warning text used
/// when the schema is rejected, so each caller keeps its exact wording.
pub(crate) fn tool_info_to_spec(
    tool: &ToolInfo,
    deferred: bool,
    invalid_schema_message: &'static str,
) -> Option<ToolSpec> {
    let tool_name = tool.canonical_tool_name();
    tool_name.namespace.as_ref()?;
    let function = convert_mcp_tool_for_spec(tool, deferred, invalid_schema_message)?;
    let description = tool
        .namespace_description
        .as_deref()
        .map(str::trim)
        .filter(|value: &&str| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            tool.connector_name
                .as_deref()
                .map(str::trim)
                .filter(|value: &&str| !value.is_empty())
                .map(|value| format!("Tools for working with {value}."))
        })
        .unwrap_or_default();

    Some(ToolSpec::Namespace(ResponsesApiNamespace {
        name: tool_name.namespace?,
        description,
        tools: vec![ResponsesApiNamespaceTool::Function(function)],
    }))
}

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
