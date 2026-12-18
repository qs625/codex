use crate::planning::ResponsesApiNamespace;
use crate::planning::ResponsesApiNamespaceTool;
use crate::planning::TOOL_SEARCH_DEFAULT_LIMIT;
use crate::planning::TOOL_SEARCH_TOOL_NAME;
use crate::planning::ToolSearchInfo;
use crate::planning::ToolSearchRuntime;
use crate::planning::ToolSearchSourceInfo;
use crate::planning::ToolSpec;
use crate::planning::create_tool_search_tool;
use crate::planning::dynamic_tool_to_responses_api_tool;
use mcp_types::ToolInfo;
use serde_json::json;
use std::sync::Arc;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;

use crate::context::TypedToolSpecRequest;
use crate::output::FunctionToolOutput;
use crate::support::parse_tool_arguments;

pub(crate) fn specs(
    request: &TypedToolSpecRequest<'_>,
    has_valid_dynamic_specs: bool,
) -> Vec<ToolSpec> {
    let mut specs = Vec::new();
    let search_infos = search_infos(request);
    if !search_infos.is_empty() {
        let source_infos = search_source_infos(&search_infos, has_valid_dynamic_specs);
        specs.push(create_tool_search_tool(
            &source_infos,
            TOOL_SEARCH_DEFAULT_LIMIT,
        ));
    } else if has_valid_dynamic_specs {
        specs.push(create_tool_search_tool(
            &[ToolSearchSourceInfo {
                name: "Dynamic tools".to_string(),
                description: Some("Tools provided by the current Codex thread.".to_string()),
                server: None,
            }],
            TOOL_SEARCH_DEFAULT_LIMIT,
        ));
    }

    specs
}

fn search_source_infos(
    search_infos: &[ToolSearchInfo],
    has_valid_dynamic_specs: bool,
) -> Vec<ToolSearchSourceInfo> {
    let mut source_infos = search_infos
        .iter()
        .filter_map(|info| info.source_info.clone())
        .collect::<Vec<_>>();
    if has_valid_dynamic_specs {
        source_infos.push(ToolSearchSourceInfo {
            name: "Dynamic tools".to_string(),
            description: Some("Tools provided by the current Codex thread.".to_string()),
            server: None,
        });
    }
    source_infos
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && tool_name.name.as_str() == TOOL_SEARCH_TOOL_NAME
}

pub(crate) fn create_diff_consumer(
    _request: &TypedToolSpecRequest<'_>,
    _tool_name: &ToolName,
) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
    None
}

pub(crate) fn supports_parallel(_request: &TypedToolSpecRequest<'_>, _call: &ToolCall) -> bool {
    true
}

pub(crate) async fn dispatch(
    dynamic_tools: &[protocol::dynamic_tools::DynamicToolSpec],
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    match call.tool_name.name.as_str() {
        TOOL_SEARCH_TOOL_NAME => {
            dispatch_tool_search(dynamic_tools, mcp_tools, deferred_mcp_tools, call)
        }
        _ => Err(FunctionCallError::Fatal(format!(
            "unsupported discovery tool {}",
            call.tool_name
        ))),
    }
}

fn dispatch_tool_search(
    dynamic_tools: &[protocol::dynamic_tools::DynamicToolSpec],
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let runtime = ToolSearchRuntime::new(search_infos_from_parts(
        dynamic_tools,
        mcp_tools,
        deferred_mcp_tools,
    ));
    let arguments = match &call.payload {
        tool_service_api::ToolPayload::ToolSearch { arguments } => arguments.clone(),
        _ => {
            return Err(FunctionCallError::Fatal(format!(
                "{TOOL_SEARCH_TOOL_NAME} handler received unsupported payload"
            )));
        }
    };
    let result = runtime.handle_search(arguments)?;
    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result: Box::new(result),
        post_tool_use_payload: None,
    })
}

fn search_infos(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSearchInfo> {
    let mut infos = Vec::new();

    for tool in request.params.mcp_tools.into_iter().flatten() {
        if let Some(info) = tool_info_to_search_info(tool, /*deferred*/ false) {
            infos.push(info);
        }
    }

    for tool in request.params.deferred_mcp_tools.into_iter().flatten() {
        if let Some(info) = tool_info_to_search_info(tool, /*deferred*/ true) {
            infos.push(info);
        }
    }

    infos
}

fn search_infos_from_parts(
    dynamic_tools: &[protocol::dynamic_tools::DynamicToolSpec],
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
) -> Vec<ToolSearchInfo> {
    let mut infos = Vec::new();

    for tool in dynamic_tools {
        let Some(spec) = dynamic_tool_to_spec(tool) else {
            continue;
        };
        if let Some(info) = ToolSearchInfo::from_spec(
            build_dynamic_search_text(tool),
            spec,
            Some(ToolSearchSourceInfo {
                name: "Dynamic tools".to_string(),
                description: Some("Tools provided by the current Codex thread.".to_string()),
                server: None,
            }),
        ) {
            infos.push(info);
        }
    }

    for tool in mcp_tools.into_iter().flatten() {
        if let Some(info) = tool_info_to_search_info(tool, /*deferred*/ false) {
            infos.push(info);
        }
    }

    for tool in deferred_mcp_tools.into_iter().flatten() {
        if let Some(info) = tool_info_to_search_info(tool, /*deferred*/ true) {
            infos.push(info);
        }
    }

    infos
}

fn dynamic_tool_to_spec(tool: &protocol::dynamic_tools::DynamicToolSpec) -> Option<ToolSpec> {
    let output_tool = dynamic_tool_to_responses_api_tool(tool).ok()?;
    Some(match tool.namespace.as_ref() {
        Some(namespace) => ToolSpec::Namespace(ResponsesApiNamespace {
            name: namespace.clone(),
            description: crate::planning::default_namespace_description(namespace),
            tools: vec![ResponsesApiNamespaceTool::Function(output_tool)],
        }),
        None => ToolSpec::Function(output_tool),
    })
}

fn build_dynamic_search_text(tool: &protocol::dynamic_tools::DynamicToolSpec) -> String {
    match tool.namespace.as_deref() {
        Some(namespace) => format!("{namespace} {} {}", tool.name, tool.description),
        None => format!("{} {}", tool.name, tool.description),
    }
}

fn tool_info_to_search_info(tool: &ToolInfo, deferred: bool) -> Option<ToolSearchInfo> {
    let spec = crate::planning::tool_info_to_spec(
        tool,
        deferred,
        "skipping discoverable MCP tool with an invalid input schema",
    )?;
    let source_name = tool
        .connector_name
        .as_deref()
        .map(str::trim)
        .filter(|name: &&str| !name.is_empty())
        .unwrap_or_else(|| tool.server_name.trim());
    let source_info = (!source_name.is_empty()).then(|| ToolSearchSourceInfo {
        name: source_name.to_string(),
        description: tool
            .namespace_description
            .as_deref()
            .map(str::trim)
            .filter(|description: &&str| !description.is_empty())
            .map(str::to_string),
        // Deferred MCP tools are loadable by server name; direct tools are only
        // reachable through query search, so they are not server-loadable.
        server: deferred.then(|| tool.server_name.trim().to_string()),
    });

    ToolSearchInfo::from_spec(build_mcp_search_text(tool), spec, source_info)
}

fn build_mcp_search_text(info: &ToolInfo) -> String {
    let description = info.tool.description.as_deref().unwrap_or_default();
    format!(
        "{} {}{} {} {}",
        info.server_name,
        info.callable_namespace,
        info.callable_name,
        info.tool.name,
        description
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_types::McpTool;

    #[test]
    fn dynamic_source_depends_only_on_projector_validity() {
        assert!(search_source_infos(&[], false).is_empty());
        assert_eq!(
            search_source_infos(&[], true),
            vec![ToolSearchSourceInfo {
                name: "Dynamic tools".to_string(),
                description: Some("Tools provided by the current Codex thread.".to_string()),
                server: None,
            }]
        );
    }

    #[test]
    fn tool_search_source_lists_server_name_without_instructions() {
        // After instructions moved to the `MCP Servers` init-context section,
        // `namespace_description` no longer carries them. The tool_search source
        // entry must therefore list only the server name, not synthesized text.
        let tool = ToolInfo {
            server_name: "notes".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: "search".to_string(),
            callable_namespace: "mcp__notes__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                "search",
                "Search notes.",
                json!({"type": "object", "properties": {}}),
            ),
            connector_id: None,
            connector_name: None,
        };
        let info = tool_info_to_search_info(&tool, /*deferred*/ true)
            .expect("valid tool must yield search info");
        let source = info
            .source_info
            .expect("deferred MCP tool must yield a source entry");
        assert_eq!(source.name, "notes");
        assert_eq!(source.description, None);
        assert_eq!(source.server.as_deref(), Some("notes"));
    }

    #[test]
    fn computer_act_is_discoverable_with_runtime_enforced_exclusivity() {
        let tool = ToolInfo {
            server_name: "computer-use".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: "computer_act".to_string(),
            callable_namespace: "mcp__computer_use__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                "computer.act",
                "Run one action or a bounded batch.",
                json!({
                    "type": "object",
                    "properties": {
                        "scopeRef": {"type": "string"},
                        "action": {"type": "object", "additionalProperties": true},
                        "actions": {
                            "type": "array",
                            "items": {"type": "object", "additionalProperties": true},
                            "minItems": 1,
                            "maxItems": 16
                        }
                    },
                    "required": ["scopeRef"],
                    "additionalProperties": false
                }),
            ),
            connector_id: None,
            connector_name: None,
        };

        assert!(tool_info_to_search_info(&tool, true).is_some());
    }

    #[test]
    fn invalid_mcp_schema_is_skipped_without_hiding_valid_tools() {
        let invalid = ToolInfo {
            server_name: "broken-server".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: "broken".to_string(),
            callable_namespace: "mcp__broken__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                "broken",
                "Invalid ambiguous schema.",
                json!({
                    "type": "object",
                    "properties": {},
                    "oneOf": [
                        {"required": ["action"]},
                        {"required": ["actions"]}
                    ]
                }),
            ),
            connector_id: None,
            connector_name: None,
        };
        let mut valid = invalid.clone();
        valid.callable_name = "valid".to_string();
        valid.tool = McpTool::new(
            "valid",
            "Valid schema.",
            json!({"type": "object", "properties": {}}),
        );

        let infos_len = [&invalid, &valid]
            .into_iter()
            .filter_map(|tool| tool_info_to_search_info(tool, true))
            .count();

        assert_eq!(infos_len, 1);
    }

    #[test]
    fn repeated_search_builds_warn_once_for_the_same_rejected_tool() {
        // Discovery shares the process-wide rejection memory with the MCP
        // domain, so a tool rejected during spec construction is not reported
        // again when search info is rebuilt.
        crate::planning::reset_registry_for_test();

        let tool = ToolInfo {
            server_name: "rea".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: "dedup_discovery_rejected".to_string(),
            callable_namespace: "mcp__rea__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                "dedup_discovery_rejected",
                "Ambiguous oneOf schema.",
                json!({
                    "type": "object",
                    "properties": {},
                    "oneOf": [
                        {"required": ["action"]},
                        {"required": ["actions"]}
                    ]
                }),
            ),
            connector_id: None,
            connector_name: None,
        };

        for _ in 0..5 {
            assert!(tool_info_to_search_info(&tool, true).is_none());
        }
        let stats = crate::planning::take_schema_conversion_stats();
        assert_eq!(stats.warnings, 1);
        assert_eq!(stats.attempted, 1);
        assert_eq!(stats.skipped, 4);
    }
}
