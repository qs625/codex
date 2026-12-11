use crate::JsonSchema;
use crate::ResponsesApiTool;
use crate::ToolSpec;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;

pub fn create_poll_event_tool() -> ToolSpec {
    ToolSpec::Function(ResponsesApiTool {
        name: "poll_event".to_string(),
        description: "Wait for the next new thread input that reaches the active turn runtime, such as user input, child completion or other inter-agent updates, command output or exit notifications, or other queued model-consumable input. This returns wake or timeout metadata plus bounded source category and hint; full event content arrives through normal pending input/history paths.".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(BTreeMap::new(), Some(Vec::new()), Some(false.into())),
        output_schema: Some(poll_event_output_schema()),
    })
}

pub fn create_agent_role_load_tool() -> ToolSpec {
    let properties = BTreeMap::from([(
        "agent_type".to_string(),
        JsonSchema::string(Some(
            "Agent role/type to load into the current Morpheus native thread. Must be one of the configured or built-in agent types visible to this session.".to_string(),
        )),
    )]);

    ToolSpec::Function(ResponsesApiTool {
        name: "agent_role_load".to_string(),
        description: "Load an agent role into the current Morpheus native thread. The requested role is resolved from the session's configured and built-in agent types, then applied to the live runtime and persisted thread metadata for subsequent turns, thread reads, lists, resumes, and compaction.".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(
            properties,
            Some(vec!["agent_type".to_string()]),
            Some(false.into()),
        ),
        output_schema: Some(agent_role_load_output_schema()),
    })
}

fn agent_role_load_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "agentRole": {
                "type": "string",
                "description": "The loaded agent role."
            },
            "effective": {
                "type": "string",
                "enum": ["next_turn"],
                "description": "When the loaded role becomes part of model-visible turn context."
            },
            "model": {
                "type": "string",
                "description": "The effective session model after applying the role."
            },
            "reasoningEffort": {
                "type": ["string", "null"],
                "description": "The effective reasoning effort after applying the role."
            }
        },
        "required": ["agentRole", "effective", "model", "reasoningEffort"],
        "additionalProperties": false
    })
}

fn poll_event_output_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "timedOut": {
                "type": "boolean",
                "description": "Whether the wait window elapsed without a new thread input."
            },
            "sourceHint": {
                "type": ["string", "null"],
                "description": "Best-effort hint for the source that woke the wait, such as user_input, child_completion, inter_agent, command_output, command_exit, queued_input, or async_input."
            },
            "sourceCategory": {
                "type": ["string", "null"],
                "enum": [
                    "command",
                    "subagent",
                    "user_input",
                    "queued_input",
                    "async_input",
                    null
                ],
                "description": "Coarse source category for the wake signal. Full event payloads are not returned by poll_event."
            },
            "waitedMs": {
                "type": "number",
                "description": "Elapsed wall-clock wait time in milliseconds."
            },
            "initialTimeoutMs": {
                "type": "number",
                "description": "Configured initial wait window in milliseconds."
            },
            "currentTimeoutMs": {
                "type": "number",
                "description": "Current backoff-adjusted wait window in milliseconds."
            },
            "hardCapTimeoutMs": {
                "type": "number",
                "description": "Maximum backoff-adjusted wait window in milliseconds."
            }
        },
        "required": [
            "timedOut",
            "sourceHint",
            "sourceCategory",
            "waitedMs",
            "initialTimeoutMs",
            "currentTimeoutMs",
            "hardCapTimeoutMs"
        ],
        "additionalProperties": false
    })
}

#[cfg(test)]
#[path = "multi_agents_tests.rs"]
mod tests;
