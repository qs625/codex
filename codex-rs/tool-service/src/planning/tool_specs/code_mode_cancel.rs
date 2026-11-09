use crate::JsonSchema;
use crate::ResponsesApiTool;
use crate::ToolSpec;
use std::collections::BTreeMap;

pub fn create_cancel_tool() -> ToolSpec {
    ToolSpec::Function(ResponsesApiTool {
        name: codex_code_mode_api::CANCEL_TOOL_NAME.to_string(),
        description: codex_code_mode_api::build_cancel_tool_description(),
        strict: false,
        parameters: JsonSchema::object(
            BTreeMap::from([(
                "cell_id".to_string(),
                JsonSchema::string(Some("Identifier of the running exec cell.".to_string())),
            )]),
            Some(vec!["cell_id".to_string()]),
            Some(false.into()),
        ),
        output_schema: None,
        defer_loading: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_exposes_only_cell_identity() {
        let ToolSpec::Function(tool) = create_cancel_tool() else {
            panic!("cancel must be a function tool");
        };
        assert_eq!(tool.name, "cancel_exec");
        let schema = serde_json::to_value(tool.parameters).unwrap();
        assert_eq!(schema["required"], serde_json::json!(["cell_id"]));
        assert_eq!(schema["additionalProperties"], false);
        let properties = schema["properties"].as_object().unwrap();
        assert_eq!(properties.len(), 1);
        assert_eq!(properties["cell_id"]["type"], "string");
    }
}
