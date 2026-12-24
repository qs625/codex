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

pub fn create_update_role_tool() -> ToolSpec {
    let properties = BTreeMap::from([
        (
            "description".to_string(),
            JsonSchema::string(Some(
                "One-line description of what this agent is for, shown to other agents.".to_string(),
            )),
        ),
        (
            "instructions".to_string(),
            JsonSchema::string(Some(
                "Standing instructions for how this agent should work, replacing the previous ones.".to_string(),
            )),
        ),
    ]);

    ToolSpec::Function(ResponsesApiTool {
        name: "update_role".to_string(),
        description: "Set or update this agent's role when you are given a standing way of working, such as being assigned to a specific duty or responsibilities for this conversation. Provide a one-line description and the instructions that define what you are for and how you should behave. Use it again when those responsibilities change.".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(
            properties,
            Some(vec![
                "description".to_string(),
                "instructions".to_string(),
            ]),
            Some(false.into()),
        ),
        output_schema: Some(update_role_output_schema()),
    })
}

fn update_role_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "description": {
                "type": "string",
                "description": "The one-line role description."
            },
            "instructions": {
                "type": "string",
                "description": "The role's standing instructions."
            },
            "effective": {
                "type": "string",
                "enum": ["next_compact"],
                "description": "When the updated role takes effect for subsequent work."
            }
        },
        "required": ["description", "instructions", "effective"],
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
