pub(crate) mod agent;
pub(crate) mod apply_patch;
pub(crate) mod code_mode;
pub(crate) mod command_interaction;
pub(crate) mod discovery;
pub(crate) mod exec_command;
pub(crate) mod extension;
pub(crate) mod function;
pub(crate) mod goal;
pub(crate) mod host_lifecycle;
pub(crate) mod image_generation;
pub(crate) mod mcp;
pub(crate) mod runtime_state;
pub(crate) mod workflow;

use crate::planning::merge_tool_specs_into_namespaces;
use crate::planning::ResponsesApiNamespace;
use crate::planning::ResponsesApiNamespaceTool;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolSpec;

use crate::ToolService;
use crate::context::TypedToolSpecRequest;

/// `ToolService` 内部的按-domain 直分发骨架。
///
/// 目标边界：
/// - `ToolService` 对外仍然只有四个固定入口。
/// - 各个 domain 在这里按 tool name 注册自己的 specs / parallel / dispatch。
/// - 不再引入新的通用 handler trait；每个 domain 只是普通模块函数。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ToolDomain {
    Agent,
    ApplyPatch,
    CodeMode,
    CommandInteraction,
    Discovery,
    ExecCommand,
    Extension,
    Function,
    Goal,
    HostLifecycle,
    ImageGeneration,
    Mcp,
    RuntimeState,
    Workflow,
    Legacy,
}

pub(crate) fn classify_tool_name(
    request: &TypedToolSpecRequest<'_>,
    tool_name: &ToolName,
) -> ToolDomain {
    if workflow::owns_tool_name(tool_name) {
        ToolDomain::Workflow
    } else if goal::owns_tool_name(request, tool_name) {
        ToolDomain::Goal
    } else if host_lifecycle::owns_tool_name(request, tool_name) {
        ToolDomain::HostLifecycle
    } else if image_generation::owns_tool_name(request, tool_name) {
        ToolDomain::ImageGeneration
    } else if mcp::owns_tool_name(request, tool_name) {
        ToolDomain::Mcp
    } else if agent::owns_tool_name(request, tool_name) {
        ToolDomain::Agent
    } else if exec_command::owns_tool_name(request, tool_name) {
        ToolDomain::ExecCommand
    } else if runtime_state::owns_tool_name(request, tool_name) {
        ToolDomain::RuntimeState
    } else if command_interaction::owns_tool_name(request, tool_name) {
        ToolDomain::CommandInteraction
    } else if apply_patch::owns_tool_name(request, tool_name) {
        ToolDomain::ApplyPatch
    } else if code_mode::owns_tool_name(request, tool_name) {
        ToolDomain::CodeMode
    } else if discovery::owns_tool_name(request, tool_name) {
        ToolDomain::Discovery
    } else if function::owns_tool_name(request, tool_name) {
        ToolDomain::Function
    } else if extension::owns_tool_name(request, tool_name) {
        ToolDomain::Extension
    } else {
        ToolDomain::Legacy
    }
}

pub(crate) fn model_visible_specs(
    _service: &ToolService,
    request: TypedToolSpecRequest<'_>,
) -> Vec<ToolSpec> {
    model_visible_specs_for_request(request)
}

pub(crate) fn model_visible_specs_for_request(request: TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    let mut merged_specs = model_visible_nested_specs(&request);
    // When `exec` is available, direct MCP tools move out of the top-level
    // Responses tool list and are documented inside the `exec` description
    // instead, so each tool is described exactly once. Deferred MCP tools stay
    // top-level (with `defer_loading`) so `tool_search` can still discover them,
    // and every MCP tool remains callable through `exec`.
    let mut documented_nested_specs = if exec_tool_available(&request) {
        take_direct_mcp_tools_out_of_top_level(&mut merged_specs, &request)
    } else {
        Vec::new()
    };
    if request.config.code_mode_only_enabled {
        // Legacy `code_mode_only` behavior documents every remaining nested
        // tool inside `exec`. MCP namespaces are skipped here: direct MCP tools
        // are already documented above, and deferred MCP stubs stay top-level
        // for `tool_search`, so documenting them again would duplicate them.
        documented_nested_specs.extend(merged_specs.iter().filter(|spec| {
            !matches!(spec, ToolSpec::Namespace(namespace) if namespace.name.starts_with("mcp__"))
        }).cloned());
    }
    let code_mode_specs = code_mode::specs(&request, &documented_nested_specs);
    merged_specs.extend(code_mode_specs);
    merged_specs
}

/// `exec` is only emitted when an environment exists (see `code_mode::specs`)
/// and the active provider accepts the grammar-backed free-form tool.
fn exec_tool_available(request: &TypedToolSpecRequest<'_>) -> bool {
    request.config.environment_mode.has_environment() && request.config.freeform_exec_tool
}

/// Removes directly exposed MCP tools (i.e. not marked `defer_loading`) from the
/// top-level specs and returns them so the `exec` description can document them.
///
/// Deferred MCP tools stay in the top-level list as lightweight `defer_loading`
/// stubs so `tool_search` keeps discovering them; they are not rendered into the
/// `exec` description (the `ALL_TOOLS` guidance covers them) and remain callable
/// through `exec`. Only direct full schemas are removed from the top level, so no
/// tool is exposed twice as a full top-level schema.
///
/// Image-returning MCP servers (computer-use, browser) are deliberately left
/// top-level: the direct MCP path auto-forwards `content[]` image blocks to the
/// model, while an `exec` nested call only returns JSON and would require the
/// script to re-emit images via `image(...)`. Keeping them direct preserves
/// screenshot behavior.
fn take_direct_mcp_tools_out_of_top_level(
    specs: &mut Vec<ToolSpec>,
    request: &TypedToolSpecRequest<'_>,
) -> Vec<ToolSpec> {
    let mcp_namespaces = mcp_namespaces_with_direct_tools(request);
    let mut documented = Vec::new();
    let mut index = 0;
    while index < specs.len() {
        let ToolSpec::Namespace(namespace) = &mut specs[index] else {
            index += 1;
            continue;
        };
        if !mcp_namespaces.contains(&namespace.name) {
            index += 1;
            continue;
        }

        let mut deferred_tools = Vec::new();
        let mut direct_tools = Vec::new();
        for tool in namespace.tools.drain(..) {
            let ResponsesApiNamespaceTool::Function(function) = &tool;
            if function.defer_loading == Some(true) {
                deferred_tools.push(tool);
            } else {
                direct_tools.push(tool);
            }
        }

        if !direct_tools.is_empty() {
            documented.push(ToolSpec::Namespace(ResponsesApiNamespace {
                name: namespace.name.clone(),
                description: namespace.description.clone(),
                tools: direct_tools,
            }));
        }

        if deferred_tools.is_empty() {
            specs.remove(index);
        } else {
            namespace.tools = deferred_tools;
            index += 1;
        }
    }
    documented
}

/// Namespaces that contain at least one directly exposed (non-deferred) MCP
/// tool. Only these have full schemas to move into the `exec` description.
fn mcp_namespaces_with_direct_tools(
    request: &TypedToolSpecRequest<'_>,
) -> std::collections::HashSet<String> {
    request
        .params
        .mcp_tools
        .into_iter()
        .flatten()
        .filter(|tool| !is_image_returning_mcp_server(&tool.server_name))
        .filter_map(|tool| tool.canonical_tool_name().namespace)
        .collect()
}

/// MCP servers whose results can carry `content[]` image blocks that the direct
/// path auto-forwards to the model. They must stay top-level: an `exec` nested
/// call only returns JSON, so the model would see base64 text instead of images.
fn is_image_returning_mcp_server(server_name: &str) -> bool {
    matches!(
        server_name,
        mcp_types::COMPUTER_USE_MCP_SERVER_NAME | mcp_types::BROWSER_MCP_SERVER_NAME
    )
}

pub(crate) fn model_visible_nested_specs(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    let mut specs = Vec::new();
    let dynamic_projection = function::project_dynamic_specs(request.params.dynamic_tools);
    let has_valid_dynamic_specs = dynamic_projection.has_valid_specs;
    specs.extend(agent::specs(request));
    specs.extend(apply_patch::specs(request));
    specs.extend(command_interaction::specs(request));
    specs.extend(discovery::specs(request, has_valid_dynamic_specs));
    specs.extend(exec_command::specs(request));
    specs.extend(runtime_state::specs(request));
    specs.extend(extension::specs(request));
    specs.extend(function::specs(request, dynamic_projection));
    specs.extend(goal::specs(request));
    specs.extend(host_lifecycle::specs(request));
    specs.extend(image_generation::specs(request));
    specs.extend(mcp::specs(request));
    specs.extend(workflow::specs());

    merge_tool_specs_into_namespaces(specs)
}

pub(crate) fn create_diff_consumer(
    _service: &ToolService,
    request: TypedToolSpecRequest<'_>,
    tool_name: &ToolName,
) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
    match classify_tool_name(&request, tool_name) {
        ToolDomain::Agent => agent::create_diff_consumer(&request, tool_name),
        ToolDomain::ApplyPatch => apply_patch::create_diff_consumer(&request, tool_name),
        ToolDomain::CodeMode => code_mode::create_diff_consumer(&request, tool_name),
        ToolDomain::CommandInteraction => {
            command_interaction::create_diff_consumer(&request, tool_name)
        }
        ToolDomain::Discovery => discovery::create_diff_consumer(&request, tool_name),
        ToolDomain::ExecCommand => exec_command::create_diff_consumer(&request, tool_name),
        ToolDomain::Extension => extension::create_diff_consumer(&request, tool_name),
        ToolDomain::Function => function::create_diff_consumer(&request, tool_name),
        ToolDomain::Goal => goal::create_diff_consumer(&request, tool_name),
        ToolDomain::HostLifecycle => host_lifecycle::create_diff_consumer(&request, tool_name),
        ToolDomain::ImageGeneration => image_generation::create_diff_consumer(&request, tool_name),
        ToolDomain::Mcp => mcp::create_diff_consumer(&request, tool_name),
        ToolDomain::RuntimeState => runtime_state::create_diff_consumer(&request, tool_name),
        ToolDomain::Workflow => workflow::create_diff_consumer(tool_name),
        ToolDomain::Legacy => None,
    }
}

pub(crate) fn supports_parallel(
    _service: &ToolService,
    request: TypedToolSpecRequest<'_>,
    call: &ToolCall,
) -> bool {
    match classify_tool_name(&request, &call.tool_name) {
        ToolDomain::Agent => agent::supports_parallel(&request, call),
        ToolDomain::ApplyPatch => apply_patch::supports_parallel(&request, call),
        ToolDomain::CodeMode => code_mode::supports_parallel(&request, call),
        ToolDomain::CommandInteraction => command_interaction::supports_parallel(&request, call),
        ToolDomain::Discovery => discovery::supports_parallel(&request, call),
        ToolDomain::ExecCommand => exec_command::supports_parallel(&request, call),
        ToolDomain::Extension => extension::supports_parallel(&request, call),
        ToolDomain::Function => function::supports_parallel(&request, call),
        ToolDomain::Goal => goal::supports_parallel(&request, call),
        ToolDomain::HostLifecycle => host_lifecycle::supports_parallel(&request, call),
        ToolDomain::ImageGeneration => image_generation::supports_parallel(&request, call),
        ToolDomain::Mcp => mcp::supports_parallel(&request, call),
        ToolDomain::RuntimeState => runtime_state::supports_parallel(&request, call),
        ToolDomain::Workflow => workflow::supports_parallel(call),
        ToolDomain::Legacy => false,
    }
}
