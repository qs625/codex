use crate::FreeformTool;
use crate::FreeformToolFormat;
use crate::ToolSpec;
use codex_code_mode_api::ToolDefinition as CodeModeToolDefinition;
use std::collections::BTreeMap;

pub fn create_code_mode_tool(
    enabled_tools: &[CodeModeToolDefinition],
    namespace_descriptions: &BTreeMap<String, codex_code_mode_api::ToolNamespaceDescription>,
    code_mode_only: bool,
    deferred_tools_available: bool,
) -> ToolSpec {
    const CODE_MODE_FREEFORM_GRAMMAR: &str = r#"
start: pragma_source | plain_source
pragma_source: PRAGMA_LINE NEWLINE SOURCE
plain_source: SOURCE

PRAGMA_LINE: /[ \t]*\/\/ @exec:[^\r\n]*/
NEWLINE: /\r?\n/
SOURCE: /[\s\S]+/
"#;

    ToolSpec::Freeform(FreeformTool {
        name: codex_code_mode_api::PUBLIC_TOOL_NAME.to_string(),
        description: codex_code_mode_api::build_exec_tool_description(
            enabled_tools,
            namespace_descriptions,
            code_mode_only,
            deferred_tools_available,
        ),
        format: FreeformToolFormat {
            r#type: "grammar".to_string(),
            syntax: "lark".to_string(),
            definition: CODE_MODE_FREEFORM_GRAMMAR.to_string(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolName;
    use pretty_assertions::assert_eq;

    #[test]
    fn create_code_mode_tool_matches_expected_spec() {
        let enabled_tools = vec![codex_code_mode_api::ToolDefinition {
            name: "test_sync_tool".to_string(),
            tool_name: ToolName::plain("test_sync_tool"),
            description: "Synchronize test work".to_string(),
            kind: codex_code_mode_api::CodeModeToolKind::Function,
            input_schema: None,
            output_schema: None,
        }];

        assert_eq!(
            create_code_mode_tool(
                &enabled_tools,
                &BTreeMap::new(),
                /*code_mode_only*/ true,
                /*deferred_tools_available*/ false,
            ),
            ToolSpec::Freeform(FreeformTool {
                name: codex_code_mode_api::PUBLIC_TOOL_NAME.to_string(),
                description: codex_code_mode_api::build_exec_tool_description(
                    &enabled_tools,
                    &BTreeMap::new(),
                    /*code_mode_only*/ true,
                    /*deferred_tools_available*/ false
                ),
                format: FreeformToolFormat {
                    r#type: "grammar".to_string(),
                    syntax: "lark".to_string(),
                    definition: r#"
start: pragma_source | plain_source
pragma_source: PRAGMA_LINE NEWLINE SOURCE
plain_source: SOURCE

PRAGMA_LINE: /[ \t]*\/\/ @exec:[^\r\n]*/
NEWLINE: /\r?\n/
SOURCE: /[\s\S]+/
"#
                    .to_string(),
                },
            })
        );
    }
}
