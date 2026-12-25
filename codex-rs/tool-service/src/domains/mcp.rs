use std::collections::HashMap;
use std::time::Instant;

use crate::planning::ToolSpec;
use crate::planning::create_list_mcp_resource_templates_tool;
use crate::planning::create_list_mcp_resources_tool;
use crate::planning::create_read_mcp_resource_tool;
use approval_service_api::ApprovalSessionCapability;
use mcp_service::McpServiceApi;
use mcp_types::ToolInfo;
use protocol::mcp::ListResourceTemplatesResult;
use protocol::mcp::ListResourcesResult;
use protocol::mcp::PaginatedRequestParams;
use protocol::mcp::ReadResourceRequestParams;
use protocol::mcp::ReadResourceResult;
use protocol::mcp::Resource;
use protocol::mcp::ResourceTemplate;
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadRuntimeCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::FunctionCallError;
use tool_service_api::HookToolName;
use tool_service_api::PostToolUsePayload;
use tool_service_api::PreToolUsePayload;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolOutput;
use tool_service_api::ToolPayload;

use crate::context::TypedToolSpecRequest;
use crate::output::FunctionToolOutput;
use crate::output::McpToolOutput;

const LIST_MCP_RESOURCES_TOOL_NAME: &str = "list_mcp_resources";
const LIST_MCP_RESOURCE_TEMPLATES_TOOL_NAME: &str = "list_mcp_resource_templates";
const READ_MCP_RESOURCE_TOOL_NAME: &str = "read_mcp_resource";

pub(crate) fn specs(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    let mut specs = Vec::new();
    if request.params.mcp_tools.is_some() {
        specs.push(create_list_mcp_resources_tool());
        specs.push(create_list_mcp_resource_templates_tool());
        specs.push(create_read_mcp_resource_tool());
    }

    specs.extend(
        request
            .params
            .mcp_tools
            .into_iter()
            .flatten()
            .filter_map(|tool| mcp_tool_info_to_spec(tool, /*deferred*/ false)),
    );
    // Deferred MCP tools are intentionally NOT rendered as per-tool specs. The
    // model learns about them only through `tool_search`'s server catalog and
    // loads them by name; once loaded they arrive as direct tools on the next
    // turn. This keeps the top level free of concrete deferred tool names.
    let _ = request.params.deferred_mcp_tools;
    specs
}

pub(crate) fn owns_tool_name(request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    let all = || {
        request
            .params
            .mcp_tools
            .into_iter()
            .flatten()
            .chain(request.params.deferred_mcp_tools.into_iter().flatten())
    };
    if all().any(|tool| tool.canonical_tool_name() == *tool_name) {
        return true;
    }
    // Narrow flat-name fallback: some providers surface a flattened
    // `mcp__server__tool` name with no namespace split. Accept it only when it
    // uniquely identifies one MCP tool.
    if matches!(resolve_flat_name_tool(all(), tool_name), Ok(Some(_))) {
        return true;
    }

    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            LIST_MCP_RESOURCES_TOOL_NAME
                | LIST_MCP_RESOURCE_TEMPLATES_TOOL_NAME
                | READ_MCP_RESOURCE_TOOL_NAME
        )
}

/// Resolve an MCP tool for a call.
///
/// Exact namespaced matches win. Only when none exist do we fall back to a
/// flattened-name match (`mcp__server__tool`), and that fallback must be
/// unambiguous: zero matches means the call is not an MCP tool here, and more
/// than one match is a hard error so we never guess which tool was meant.
fn resolve_mcp_tool<'a>(
    tools: impl Iterator<Item = &'a ToolInfo> + Clone,
    tool_name: &ToolName,
) -> Result<Option<&'a ToolInfo>, FunctionCallError> {
    if let Some(tool) = tools.clone().find(|tool| tool.canonical_tool_name() == *tool_name) {
        return Ok(Some(tool));
    }
    resolve_flat_name_tool(tools, tool_name)
}

fn resolve_flat_name_tool<'a>(
    tools: impl Iterator<Item = &'a ToolInfo>,
    tool_name: &ToolName,
) -> Result<Option<&'a ToolInfo>, FunctionCallError> {
    let flat = tool_name.to_flat_name();
    let mut matches = tools.filter(|tool| tool.canonical_tool_name().to_flat_name() == flat);
    let first = matches.next();
    match (first, matches.next()) {
        (None, _) => Ok(None),
        (Some(tool), None) => Ok(Some(tool)),
        (Some(a), Some(b)) => Err(FunctionCallError::RespondToModel(format!(
            "tool `{flat}` is ambiguous: it matches both `{}` and `{}`; call it with its namespace",
            a.canonical_tool_name().to_flat_name(),
            b.canonical_tool_name().to_flat_name(),
        ))),
    }
}

pub(crate) fn supports_parallel(request: &TypedToolSpecRequest<'_>, call: &ToolCall) -> bool {
    request
        .params
        .mcp_tools
        .into_iter()
        .flatten()
        .chain(request.params.deferred_mcp_tools.into_iter().flatten())
        .find(|tool| tool.canonical_tool_name() == call.tool_name)
        .is_some_and(|tool| tool.supports_parallel_tool_calls)
        || matches!(
            call.tool_name.name.as_str(),
            LIST_MCP_RESOURCES_TOOL_NAME
                | LIST_MCP_RESOURCE_TEMPLATES_TOOL_NAME
                | READ_MCP_RESOURCE_TOOL_NAME
        )
}

pub(crate) fn pre_tool_use_payload(call: &ToolCall) -> Option<PreToolUsePayload> {
    let ToolPayload::Function { arguments } = &call.payload else {
        return None;
    };
    Some(PreToolUsePayload {
        tool_name: HookToolName::new(call.tool_name.to_string()),
        tool_input: mcp_hook_tool_input(arguments),
    })
}

pub(crate) fn with_updated_hook_input(
    mut call: ToolCall,
    updated_input: serde_json::Value,
) -> Result<ToolCall, FunctionCallError> {
    if !matches!(&call.payload, ToolPayload::Function { .. }) {
        return Err(FunctionCallError::RespondToModel(format!(
            "tool {} does not support hook input rewriting for payload {:?}",
            call.tool_name, call.payload
        )));
    }
    let arguments = serde_json::to_string(&updated_input).map_err(|err| {
        FunctionCallError::RespondToModel(format!(
            "failed to serialize rewritten MCP arguments: {err}"
        ))
    })?;
    call.payload = ToolPayload::Function { arguments };
    Ok(call)
}

pub(crate) fn telemetry_tags(
    tool_name: &ToolName,
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
) -> Vec<(&'static str, String)> {
    let tool = mcp_tools
        .into_iter()
        .flatten()
        .chain(deferred_mcp_tools.into_iter().flatten())
        .find(|tool| tool.canonical_tool_name() == *tool_name);
    let Some(tool) = tool else {
        return Vec::new();
    };
    let mut tags = vec![("mcp_server", tool.server_name.clone())];
    if let Some(origin) = &tool.server_origin {
        tags.push(("mcp_server_origin", origin.clone()));
    }
    tags
}

fn mcp_hook_tool_input(raw_arguments: &str) -> Value {
    if raw_arguments.trim().is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str(raw_arguments)
        .unwrap_or_else(|_| Value::String(raw_arguments.to_string()))
}

pub(crate) async fn dispatch(
    session: Arc<dyn ApprovalSessionCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    mcp_service_api: Arc<dyn McpServiceApi>,
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let (result, post_tool_use_payload): (Box<dyn ToolOutput>, Option<PostToolUsePayload>) =
        match call.tool_name.name.as_str() {
            LIST_MCP_RESOURCES_TOOL_NAME => (
                Box::new(
                    dispatch_list_mcp_resources(
                        mcp_service_api.as_ref(),
                        Arc::clone(&session),
                        Arc::clone(&turn),
                        &call,
                    )
                    .await?,
                ),
                None,
            ),
            LIST_MCP_RESOURCE_TEMPLATES_TOOL_NAME => (
                Box::new(
                    dispatch_list_mcp_resource_templates(
                        mcp_service_api.as_ref(),
                        Arc::clone(&session),
                        Arc::clone(&turn),
                        &call,
                    )
                    .await?,
                ),
                None,
            ),
            READ_MCP_RESOURCE_TOOL_NAME => (
                Box::new(
                    dispatch_read_mcp_resource(
                        mcp_service_api.as_ref(),
                        Arc::clone(&session),
                        Arc::clone(&turn),
                        &call,
                    )
                    .await?,
                ),
                None,
            ),
            _ => {
                let output = dispatch_mcp_tool_call(
                    mcp_service_api.as_ref(),
                    session,
                    turn,
                    mcp_tools,
                    deferred_mcp_tools,
                    &call,
                )
                .await?;
                let tool_response = output.post_tool_use_response(&call.call_id, &call.payload);
                let post_tool_use_payload = tool_response.map(|tool_response| PostToolUsePayload {
                    tool_name: HookToolName::new(call.tool_name.to_string()),
                    tool_use_id: call.call_id.clone(),
                    tool_input: output.tool_input.clone(),
                    tool_response,
                });
                (Box::new(output), post_tool_use_payload)
            }
        };

    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result,
        post_tool_use_payload,
    })
}

fn mcp_tool_info_to_spec(tool: &ToolInfo, deferred: bool) -> Option<ToolSpec> {
    crate::planning::tool_info_to_spec(
        tool,
        deferred,
        "skipping MCP tool with an invalid input schema",
    )
}

async fn dispatch_mcp_tool_call(
    service: &dyn McpServiceApi,
    session: Arc<dyn ApprovalSessionCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    mcp_tools: Option<&[ToolInfo]>,
    deferred_mcp_tools: Option<&[ToolInfo]>,
    call: &ToolCall,
) -> Result<McpToolOutput, FunctionCallError> {
    let all_tools = || {
        mcp_tools
            .into_iter()
            .flatten()
            .chain(deferred_mcp_tools.into_iter().flatten())
    };
    let tool_info = resolve_mcp_tool(all_tools(), &call.tool_name)?
        .cloned()
        .ok_or_else(|| {
            FunctionCallError::Fatal(format!("unsupported MCP tool {}", call.tool_name))
        })?;

    let payload = match &call.payload {
        ToolPayload::Function { arguments } => arguments.clone(),
        _ => {
            return Err(FunctionCallError::RespondToModel(
                "mcp handler received unsupported payload".to_string(),
            ));
        }
    };

    let started = Instant::now();
    let outcome = service
        .call_tool(
            session.clone(),
            session,
            Arc::clone(&turn),
            call.call_id.clone(),
            tool_info.server_name.clone(),
            tool_info.tool.name.to_string(),
            call.tool_name.to_string(),
            payload,
        )
        .await;

    Ok(McpToolOutput {
        result: outcome.result,
        tool_input: outcome.tool_input,
        wall_time: started.elapsed(),
        original_image_detail_supported: turn.can_request_original_image_detail(),
        truncation_policy: turn.truncation_policy(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::computer_act_input_schema;
    use mcp_types::McpTool;
    use serde_json::json;

    fn rea_tool(name: &str, input_schema: Value) -> ToolInfo {
        ToolInfo {
            server_name: "rea".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: name.to_string(),
            callable_namespace: "mcp__rea__".to_string(),
            namespace_description: None,
            tool: McpTool::new(name, format!("rea tool: {name}"), input_schema),
            connector_id: None,
            connector_name: None,
        }
    }

    /// The ambiguous-`oneOf` shape `rea` publishes: every branch is required, so
    /// there is no single-string discriminator and the converter rejects it.
    fn unsupported_one_of_schema() -> Value {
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
    fn repeated_spec_builds_warn_once_and_convert_once_per_rejected_tool() {
        // Distinct tool names keep this test independent of other tests that
        // share the process-wide rejection registry.
        let rejected = rea_tool("dedup_repeated_rejected", unsupported_one_of_schema());
        let valid = rea_tool(
            "dedup_repeated_valid",
            json!({"type": "object", "properties": {}}),
        );
        let tools = [rejected, valid];

        crate::planning::reset_registry_for_test();

        let builds = (0..8)
            .map(|_| {
                tools
                    .iter()
                    .filter_map(|tool| mcp_tool_info_to_spec(tool, false))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();

        let stats = crate::planning::take_schema_conversion_stats();
        assert_eq!(
            stats.warnings, 1,
            "a statically rejected schema must warn exactly once across {builds:?}"
        );
        // Only rejections are remembered; a valid tool is converted on every
        // build (8 of the 9 attempts). The rejected tool is converted once and
        // skipped 7 times.
        assert_eq!(
            stats.attempted, 9,
            "one rejected conversion plus one per build for the valid tool"
        );
        assert_eq!(
            stats.skipped, 7,
            "the rejected tool must be skipped without re-converting on builds 2..=8"
        );

        // Behaviour is unchanged: the invalid tool is still absent, the valid
        // one still present, and every build is identical.
        for specs in &builds {
            assert_eq!(specs.len(), 1, "only the valid tool is exposed");
            assert_eq!(
                serde_json::to_value(&specs[0]).unwrap(),
                serde_json::to_value(&builds[0][0]).unwrap(),
                "every build must produce the same spec"
            );
        }
    }

    #[test]
    fn changed_schema_for_same_tool_is_retried_then_warns_again() {
        let tool_name = "dedup_changed_schema";
        crate::planning::reset_registry_for_test();

        let broken = rea_tool(tool_name, unsupported_one_of_schema());
        assert!(mcp_tool_info_to_spec(&broken, false).is_none());
        // Same identity and same schema: silent, no conversion.
        assert!(mcp_tool_info_to_spec(&broken, false).is_none());
        let after_repeat = crate::planning::take_schema_conversion_stats();
        assert_eq!(after_repeat.warnings, 1);
        assert_eq!(after_repeat.attempted, 1);
        assert_eq!(after_repeat.skipped, 1);

        // The server publishes a different (still invalid) schema: the guard
        // mismatches, so the conversion runs and reports again.
        let mut changed = broken.clone();
        changed.tool.input_schema = json!({
            "type": "object",
            "properties": {},
            "oneOf": [
                {"required": ["first"]},
                {"required": ["second"]}
            ]
        });
        assert!(mcp_tool_info_to_spec(&changed, false).is_none());
        let after_change = crate::planning::take_schema_conversion_stats();
        assert_eq!(after_change.warnings, 1);
        assert_eq!(after_change.attempted, 1);
        assert_eq!(after_change.skipped, 0);

        // A fixed schema converts, and the stale rejection is dropped.
        let mut fixed = broken;
        fixed.tool.input_schema = json!({"type": "object", "properties": {}});
        assert!(mcp_tool_info_to_spec(&fixed, false).is_some());
        let after_fix = crate::planning::take_schema_conversion_stats();
        assert_eq!(after_fix.warnings, 0);
        assert_eq!(after_fix.attempted, 1);
        assert_eq!(after_fix.skipped, 0);
    }

    #[test]
    fn direct_and_deferred_modes_share_one_rejection_per_tool() {
        crate::planning::reset_registry_for_test();

        // Both modes run the same schema validation, so a tool rejected in one
        // is rejected in the other; the memory must not report it twice.
        let tool = rea_tool("dedup_shared_modes", unsupported_one_of_schema());
        assert!(mcp_tool_info_to_spec(&tool, false).is_none());
        assert!(mcp_tool_info_to_spec(&tool, true).is_none());
        assert!(mcp_tool_info_to_spec(&tool, false).is_none());
        assert!(mcp_tool_info_to_spec(&tool, true).is_none());

        let stats = crate::planning::take_schema_conversion_stats();
        assert_eq!(stats.warnings, 1, "one warning per rejected tool");
        assert_eq!(stats.attempted, 1);
        assert_eq!(stats.skipped, 3);
    }

    fn computer_tool(name: &str, callable_name: &str, input_schema: Value) -> ToolInfo {
        ToolInfo {
            server_name: "computer-use".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: callable_name.to_string(),
            callable_namespace: "mcp__computer_use__".to_string(),
            namespace_description: None,
            tool: McpTool::new(name, format!("Computer Use tool: {name}"), input_schema),
            connector_id: None,
            connector_name: None,
        }
    }

    #[test]
    fn exposes_exact_five_computer_use_tools_with_scope_bound_act_schema() {
        let tools = [
            computer_tool(
                "computer.inventory",
                "computer_inventory",
                json!({"type": "object", "properties": {}}),
            ),
            computer_tool(
                "computer.observe",
                "computer_observe",
                json!({
                    "type": "object",
                    "properties": {
                        "targetRef": {"type": "string"},
                        "scopeRef": {"type": "string"}
                    },
                    "additionalProperties": false
                }),
            ),
            computer_tool(
                "computer.start",
                "computer_start",
                json!({
                    "type": "object",
                    "properties": {
                        "targetRef": {"type": "string"},
                        "prepareForeground": {"type": "boolean"}
                    },
                    "required": ["targetRef"],
                    "additionalProperties": false
                }),
            ),
            computer_tool(
                "computer.act",
                "computer_act",
                computer_act_input_schema(),
            ),
            computer_tool(
                "computer.stop",
                "computer_stop",
                json!({
                    "type": "object",
                    "properties": {"scopeRef": {"type": "string"}},
                    "required": ["scopeRef"],
                    "additionalProperties": false
                }),
            ),
        ];

        let specs = tools
            .iter()
            .map(|tool| {
                mcp_tool_info_to_spec(tool, false).unwrap_or_else(|| {
                    panic!("exact-5 fixture must expose {}", tool.tool.name)
                })
            })
            .collect::<Vec<_>>();

        assert_eq!(specs.len(), 5);
        assert!(
            specs
                .iter()
                .all(|spec| matches!(spec, ToolSpec::Namespace(_)))
        );
    }
}

async fn dispatch_list_mcp_resources(
    service: &dyn McpServiceApi,
    session: Arc<dyn ApprovalSessionCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    call: &ToolCall,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args: ListResourcesArgs = parse_optional_args(call)?;
    let server = normalize_optional_string(args.server);
    let cursor = normalize_optional_string(args.cursor);
    let payload_result: Result<ListResourcesPayload, FunctionCallError> = async {
        if let Some(server_name) = server.clone() {
            let session_api: Arc<dyn ThreadContextCapability> = session.clone();
            let params = cursor.clone().map(|value| PaginatedRequestParams {
                cursor: Some(value),
            });
            let result = service
                .list_resources(
                    session_api,
                    Arc::clone(&turn),
                    call.call_id.clone(),
                    &server_name,
                    params,
                )
                .await
                .map_err(|err| {
                    FunctionCallError::RespondToModel(format!("resources/list failed: {err}"))
                })?;
            Ok(ListResourcesPayload::from_single_server(
                server_name,
                result,
            ))
        } else {
            if cursor.is_some() {
                return Err(FunctionCallError::RespondToModel(
                    "cursor can only be used when a server is specified".to_string(),
                ));
            }
            let session_api: Arc<dyn ThreadContextCapability> = session.clone();
            Ok(ListResourcesPayload::from_all_servers(
                service
                    .list_all_resources(session_api, Arc::clone(&turn), call.call_id.clone())
                    .await,
            ))
        }
    }
    .await;

    finish_mcp_resource_call(payload_result)
}

async fn dispatch_list_mcp_resource_templates(
    service: &dyn McpServiceApi,
    session: Arc<dyn ApprovalSessionCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    call: &ToolCall,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args: ListResourceTemplatesArgs = parse_optional_args(call)?;
    let server = normalize_optional_string(args.server);
    let cursor = normalize_optional_string(args.cursor);
    let payload_result: Result<ListResourceTemplatesPayload, FunctionCallError> = async {
        if let Some(server_name) = server.clone() {
            let session_api: Arc<dyn ThreadContextCapability> = session.clone();
            let params = cursor.clone().map(|value| PaginatedRequestParams {
                cursor: Some(value),
            });
            let result = service
                .list_resource_templates(
                    session_api,
                    Arc::clone(&turn),
                    call.call_id.clone(),
                    &server_name,
                    params,
                )
                .await
                .map_err(|err| {
                    FunctionCallError::RespondToModel(format!(
                        "resources/templates/list failed: {err}"
                    ))
                })?;
            Ok(ListResourceTemplatesPayload::from_single_server(
                server_name,
                result,
            ))
        } else {
            if cursor.is_some() {
                return Err(FunctionCallError::RespondToModel(
                    "cursor can only be used when a server is specified".to_string(),
                ));
            }
            let session_api: Arc<dyn ThreadContextCapability> = session.clone();
            Ok(ListResourceTemplatesPayload::from_all_servers(
                service
                    .list_all_resource_templates(
                        session_api,
                        Arc::clone(&turn),
                        call.call_id.clone(),
                    )
                    .await,
            ))
        }
    }
    .await;

    finish_mcp_resource_call(payload_result)
}

async fn dispatch_read_mcp_resource(
    service: &dyn McpServiceApi,
    session: Arc<dyn ApprovalSessionCapability>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    call: &ToolCall,
) -> Result<FunctionToolOutput, FunctionCallError> {
    let args: ReadResourceArgs = parse_required_args(call)?;
    let server = normalize_required_string("server", args.server)?;
    let uri = normalize_required_string("uri", args.uri)?;
    let payload_result: Result<ReadResourcePayload, FunctionCallError> = async {
        let session_api: Arc<dyn ThreadContextCapability> = session.clone();
        let result = service
            .read_resource(
                session_api,
                Arc::clone(&turn),
                call.call_id.clone(),
                &server,
                ReadResourceRequestParams { uri: uri.clone() },
            )
            .await
            .map_err(|err| {
                FunctionCallError::RespondToModel(format!("resources/read failed: {err}"))
            })?;
        Ok(ReadResourcePayload {
            server,
            uri,
            result,
        })
    }
    .await;

    finish_mcp_resource_call(payload_result)
}

fn finish_mcp_resource_call<Payload>(
    payload_result: Result<Payload, FunctionCallError>,
) -> Result<FunctionToolOutput, FunctionCallError>
where
    Payload: Serialize,
{
    payload_result.and_then(serialize_function_output)
}

fn normalize_optional_string(input: Option<String>) -> Option<String> {
    input.and_then(|value| {
        let trimmed = value.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

fn normalize_required_string(field: &str, value: String) -> Result<String, FunctionCallError> {
    match normalize_optional_string(Some(value)) {
        Some(normalized) => Ok(normalized),
        None => Err(FunctionCallError::RespondToModel(format!(
            "{field} must be provided"
        ))),
    }
}

fn serialize_function_output<T>(payload: T) -> Result<FunctionToolOutput, FunctionCallError>
where
    T: Serialize,
{
    let content = serde_json::to_string(&payload).map_err(|err| {
        FunctionCallError::RespondToModel(format!(
            "failed to serialize MCP resource response: {err}"
        ))
    })?;
    Ok(FunctionToolOutput::from_text(content, Some(true)))
}

fn parse_arguments(raw_args: &str) -> Result<Option<Value>, FunctionCallError> {
    if raw_args.trim().is_empty() {
        Ok(None)
    } else {
        let value: Value = serde_json::from_str(raw_args).map_err(|err| {
            FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
        })?;
        if value.is_null() {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }
}

fn parse_required_args<T>(call: &ToolCall) -> Result<T, FunctionCallError>
where
    T: DeserializeOwned,
{
    match parse_arguments(call.function_arguments()?)? {
        Some(value) => serde_json::from_value(value).map_err(|err| {
            FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
        }),
        None => Err(FunctionCallError::RespondToModel(
            "failed to parse function arguments: expected value".to_string(),
        )),
    }
}

fn parse_optional_args<T>(call: &ToolCall) -> Result<T, FunctionCallError>
where
    T: DeserializeOwned + Default,
{
    match parse_arguments(call.function_arguments()?)? {
        Some(value) => serde_json::from_value(value).map_err(|err| {
            FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
        }),
        None => Ok(T::default()),
    }
}

#[derive(Debug, Deserialize, Default)]
struct ListResourcesArgs {
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ListResourceTemplatesArgs {
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ReadResourceArgs {
    server: String,
    uri: String,
}

#[derive(Debug, Serialize)]
struct ResourceWithServer {
    server: String,
    #[serde(flatten)]
    resource: Resource,
}

impl ResourceWithServer {
    fn new(server: String, resource: Resource) -> Self {
        Self { server, resource }
    }
}

#[derive(Debug, Serialize)]
struct ResourceTemplateWithServer {
    server: String,
    #[serde(flatten)]
    template: ResourceTemplate,
}

impl ResourceTemplateWithServer {
    fn new(server: String, template: ResourceTemplate) -> Self {
        Self { server, template }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListResourcesPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    resources: Vec<ResourceWithServer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

impl ListResourcesPayload {
    fn from_single_server(server: String, result: ListResourcesResult) -> Self {
        let resources = result
            .resources
            .into_iter()
            .map(|resource| ResourceWithServer::new(server.clone(), resource))
            .collect();
        Self {
            server: Some(server),
            resources,
            next_cursor: result.next_cursor,
        }
    }

    fn from_all_servers(resources_by_server: HashMap<String, Vec<Resource>>) -> Self {
        let mut entries: Vec<(String, Vec<Resource>)> = resources_by_server.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        let mut resources = Vec::new();
        for (server, server_resources) in entries {
            for resource in server_resources {
                resources.push(ResourceWithServer::new(server.clone(), resource));
            }
        }

        Self {
            server: None,
            resources,
            next_cursor: None,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListResourceTemplatesPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    resource_templates: Vec<ResourceTemplateWithServer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

impl ListResourceTemplatesPayload {
    fn from_single_server(server: String, result: ListResourceTemplatesResult) -> Self {
        let resource_templates = result
            .resource_templates
            .into_iter()
            .map(|template| ResourceTemplateWithServer::new(server.clone(), template))
            .collect();
        Self {
            server: Some(server),
            resource_templates,
            next_cursor: result.next_cursor,
        }
    }

    fn from_all_servers(templates_by_server: HashMap<String, Vec<ResourceTemplate>>) -> Self {
        let mut entries: Vec<(String, Vec<ResourceTemplate>)> =
            templates_by_server.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        let mut resource_templates = Vec::new();
        for (server, server_templates) in entries {
            for template in server_templates {
                resource_templates.push(ResourceTemplateWithServer::new(server.clone(), template));
            }
        }

        Self {
            server: None,
            resource_templates,
            next_cursor: None,
        }
    }
}

#[derive(Debug, Serialize)]
struct ReadResourcePayload {
    server: String,
    uri: String,
    #[serde(flatten)]
    result: ReadResourceResult,
}
