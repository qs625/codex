use super::*;
use serde_json::json;
use tool_service_api::JsonSchemaPrimitiveType;
use tool_service_api::JsonSchemaType;

fn function_tool(tool: ToolSpec, expected_name: &str) -> ResponsesApiTool {
    let ToolSpec::Function(tool) = tool else {
        panic!("{expected_name} should be a function tool");
    };
    assert_eq!(tool.name, expected_name);
    tool
}

fn required_params(tool: &ResponsesApiTool) -> Vec<String> {
    tool.parameters.required.clone().unwrap_or_default()
}

fn assert_object_params(tool: &ResponsesApiTool) {
    assert_eq!(
        tool.parameters.schema_type,
        Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::Object))
    );
}

#[test]
fn poll_event_output_schema_matches_thread_poll_event_result_json_keys() {
    let tool = function_tool(create_poll_event_tool(), "poll_event");
    let output_schema = tool.output_schema.expect("poll_event output schema");
    let serialized = serde_json::to_value(thread_service_api::ThreadPollEventResult {
        timed_out: false,
        source_hint: Some("inter_agent".to_string()),
        source_category: Some("subagent".to_string()),
        event: None,
        events: Vec::new(),
        waited_ms: 1,
        initial_timeout_ms: 10,
        current_timeout_ms: 10,
        hard_cap_timeout_ms: 20,
    })
    .expect("serialize poll event result");
    let mut schema_keys = output_schema["required"]
        .as_array()
        .expect("required keys")
        .iter()
        .map(|key| key.as_str().expect("string key"))
        .collect::<Vec<_>>();
    let mut serialized_keys = serialized
        .as_object()
        .expect("serialized object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    schema_keys.sort_unstable();
    serialized_keys.sort_unstable();

    assert_eq!(schema_keys, serialized_keys);
    assert!(serialized.get("event").is_none());
    assert!(serialized.get("events").is_none());
}

#[test]
fn poll_event_output_schema_does_not_expose_event_payloads() {
    let serialized = serde_json::to_value(
        thread_service_api::ThreadPollEvent::CommandExecutionNotification {
            command_item_id: "cmd-1".to_string(),
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            message: "Command exited.".to_string(),
            output: Some("done\n".to_string()),
            exit_code: Some(0),
            created_at_ms: 1234,
        },
    )
    .expect("serialize command poll event");

    assert_eq!(serialized["type"], "command_execution_notification");
    assert_eq!(serialized["commandItemId"], "cmd-1");
    assert_eq!(serialized["kind"], "exit");
    assert_eq!(serialized["message"], "Command exited.");
    assert_eq!(serialized["output"], "done\n");
    assert_eq!(serialized["exitCode"], 0);
    assert_eq!(serialized["createdAtMs"], 1234);

    let tool = function_tool(create_poll_event_tool(), "poll_event");
    let output_schema = tool.output_schema.expect("poll_event output schema");
    assert!(output_schema["properties"].get("sourceCategory").is_some());
    assert!(output_schema["properties"].get("event").is_none());
    assert!(output_schema["properties"].get("events").is_none());
}

#[test]
fn poll_event_tool_has_empty_object_params_and_bounded_wake_metadata() {
    let ToolSpec::Function(ResponsesApiTool {
        parameters,
        output_schema,
        ..
    }) = create_poll_event_tool()
    else {
        panic!("poll_event should be a function tool");
    };
    assert_eq!(
        parameters.schema_type,
        Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::Object))
    );
    assert_eq!(parameters.required.as_ref(), Some(&Vec::<String>::new()));
    let output_schema = output_schema.expect("poll_event output schema");
    assert_eq!(
        output_schema["required"],
        json!([
            "timedOut",
            "sourceHint",
            "sourceCategory",
            "waitedMs",
            "initialTimeoutMs",
            "currentTimeoutMs",
            "hardCapTimeoutMs"
        ])
    );
    assert!(
        output_schema["properties"]["sourceCategory"].is_object(),
        "poll_event should document its bounded source category"
    );
    assert!(output_schema["properties"].get("event").is_none());
    assert!(output_schema["properties"].get("events").is_none());
}

#[test]
fn update_role_tool_requires_description_and_instructions_and_reports_effective_boundary() {
    let tool = function_tool(create_update_role_tool(), "update_role");
    assert_object_params(&tool);
    assert_eq!(
        required_params(&tool),
        vec!["description".to_string(), "instructions".to_string()]
    );

    let properties = tool
        .parameters
        .properties
        .as_ref()
        .expect("update_role should define properties");
    assert!(properties.contains_key("description"));
    assert!(properties.contains_key("instructions"));
    assert_eq!(tool.parameters.additional_properties, Some(false.into()));

    let output_schema = tool.output_schema.expect("update_role output schema");
    assert_eq!(
        output_schema["required"],
        json!(["description", "instructions", "effective"])
    );
    assert_eq!(
        output_schema["properties"]["effective"]["enum"],
        json!(["next_compact"])
    );
}
