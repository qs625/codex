//! Responses API tool definitions for this thread's own model catalog and run
//! configuration.
//!
//! Both tools act only on the calling thread/session; neither accepts a thread
//! id. `list_models` reads the existing catalog without a network refresh, and
//! `set_model` applies a validated run-config change to the current thread.

use crate::JsonSchema;
use crate::ResponsesApiTool;
use crate::ToolSpec;
use std::collections::BTreeMap;

pub(crate) const LIST_MODELS_TOOL_NAME: &str = "list_models";
pub(crate) const SET_MODEL_TOOL_NAME: &str = "set_model";

pub fn create_list_models_tool() -> ToolSpec {
    let properties = BTreeMap::from([(
        "includeHidden".to_string(),
        JsonSchema::boolean(Some(
            "When true, also include models hidden from the default picker list. Defaults to false."
                .to_string(),
        )),
    )]);
    ToolSpec::Function(ResponsesApiTool {
        name: LIST_MODELS_TOOL_NAME.to_string(),
        description: "List the models available to this thread's own session/provider configuration. Use it before `set_model` to discover exact `model` and `modelProvider` values, supported reasoning efforts, and context windows. Returns a trimmed catalog: model, modelProvider, displayName, description, contextWindow, defaultReasoningEffort, supportedReasoningEfforts (effort strings), and isDefault. This tool only reads this thread's catalog and does not accept a thread id.".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(
            properties,
            /*required*/ Some(Vec::new()),
            Some(false.into()),
        ),
        output_schema: None,
    })
}

pub fn create_set_model_tool() -> ToolSpec {
    let properties = BTreeMap::from([
        (
            "model".to_string(),
            JsonSchema::string(Some(
                "Model value to set (the catalog's `model` field, e.g. a model slug)."
                    .to_string(),
            )),
        ),
        (
            "modelProvider".to_string(),
            JsonSchema::string(Some(
                "Model provider id. Optional when exactly one provider offers `model`; call `list_models` to see providers."
                    .to_string(),
            )),
        ),
        (
            "reasoningEffort".to_string(),
            JsonSchema::string(Some(
                "Reasoning effort to set, or null/omitted to clear. Validated by the runtime."
                    .to_string(),
            )),
        ),
        (
            "serviceTier".to_string(),
            JsonSchema::string(Some(
                "Service tier to set, or null/omitted to clear. Validated by the runtime."
                    .to_string(),
            )),
        ),
    ]);
    ToolSpec::Function(ResponsesApiTool {
        name: SET_MODEL_TOOL_NAME.to_string(),
        description: "Change this thread's own model run configuration. This persists the new run config on the current thread, applies it to the live session for subsequent requests, and broadcasts the update. `model` is required. `modelProvider` is optional: when omitted it is resolved from the model catalog when exactly one provider offers that model; otherwise pass it explicitly (call `list_models` first). `reasoningEffort` and `serviceTier` clear the override when null or omitted. This tool only changes the calling thread and does not accept a thread id; to change another agent's model, ask that agent to call it.".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(
            properties,
            /*required*/ Some(vec!["model".to_string()]),
            Some(false.into()),
        ),
        output_schema: None,
    })
}
