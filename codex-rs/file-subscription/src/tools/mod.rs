use std::sync::Arc;

use codex_extension_api::ExtensionToolExecutor;
use codex_extension_api::ResponsesApiTool;
use codex_extension_api::ToolSpec;
use codex_extension_api::parse_tool_input_schema;
use protocol::ThreadId;
use schemars::JsonSchema;

use crate::registry::FsSubscriptionRegistry;
use crate::schema::input_schema_for;

pub(crate) mod schedule;
mod schedule_subscribe;
mod schedule_unsubscribe;

pub(crate) fn subscription_tools(
    thread_id: ThreadId,
    registry: Arc<FsSubscriptionRegistry>,
) -> Vec<Arc<dyn ExtensionToolExecutor>> {
    let shared_registry = Arc::clone(&registry);
    vec![
        Arc::new(schedule_subscribe::ScheduleSubscribeTool {
            thread_id,
            registry: Arc::clone(&shared_registry),
        }),
        Arc::new(schedule_unsubscribe::ScheduleUnsubscribeTool {
            thread_id,
            registry: Arc::clone(&shared_registry),
        }),
    ]
}

pub(super) fn subscription_function_tool<I: JsonSchema>(name: &str, description: &str) -> ToolSpec {
    let parameters = parse_tool_input_schema(&input_schema_for::<I>())
        .unwrap_or_else(|err| panic!("generated input schema for {name} should parse: {err}"));
    ToolSpec::Function(ResponsesApiTool {
        name: name.to_string(),
        description: description.to_string(),
        strict: false,
        defer_loading: None,
        parameters,
        output_schema: None,
    })
}
