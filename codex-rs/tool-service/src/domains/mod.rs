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
    // When `exec` is available, every direct (i.e. already loaded) MCP tool
    // moves out of the top-level Responses tool list and is documented inside
    // the `exec` description instead, so no `mcp__*` schema is injected at the
    // top level. Deferred MCP tools are never top-level; the model discovers
    // them through `tool_search`'s server catalog and they only become direct
    // (and thus land in `exec`) after the server is loaded.
    let mut documented_nested_specs = if exec_tool_available(&request) {
        take_mcp_tools_out_of_top_level(&mut merged_specs)
    } else {
        Vec::new()
    };
    if request.config.code_mode_only_enabled {
        // Legacy `code_mode_only` behavior documents every remaining nested
        // tool inside `exec`. MCP namespaces are skipped here: direct MCP tools
        // were already moved into `exec` above, and deferred MCP tools are not
        // rendered at all.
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

/// Removes every `mcp__*` namespace from the top-level specs and returns them so
/// the `exec` description can document them.
///
/// Only direct (already loaded) MCP tools are ever rendered as top-level
/// namespaces; deferred tools are surfaced solely through `tool_search` and are
/// not present here. With `exec` available, all of them move into `exec` so no
/// `mcp__*` schema is injected at the top level. Image blocks are still
/// reachable: the script re-emits them with `image(result.content[i])`.
fn take_mcp_tools_out_of_top_level(specs: &mut Vec<ToolSpec>) -> Vec<ToolSpec> {
    let mut documented = Vec::new();
    let mut index = 0;
    while index < specs.len() {
        let ToolSpec::Namespace(namespace) = &mut specs[index] else {
            index += 1;
            continue;
        };
        if !namespace.name.starts_with("mcp__") {
            index += 1;
            continue;
        }

        let namespace = specs.remove(index);
        documented.push(namespace);
    }
    documented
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
