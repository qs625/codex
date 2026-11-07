use std::sync::Arc;

use codex_extension_api::ExtensionToolOutput;
use codex_extension_api::FunctionCallError;
use codex_extension_api::JsonToolOutput;
use codex_extension_api::ToolCall;
use codex_extension_api::ToolExecutor;
use codex_extension_api::ToolName;
use codex_extension_api::ToolSpec;
use protocol::ThreadId;
use protocol::subscriptions::ScheduleSpec;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::registry::FsSubscriptionRegistry;

use super::schedule::CompiledSchedule;
use super::subscription_function_tool;

const TOOL_NAME: &str = "schedule_subscribe";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScheduleSubscribeArgs {
    /// Structured schedule rule describing when the reminder should fire.
    schedule: ScheduleSpec,
    /// Optional short label included in future schedule notifications.
    label: Option<String>,
    /// Optional natural-language task instructions injected when the schedule fires.
    message: Option<String>,
}

#[derive(Serialize)]
struct ScheduleSubscribeResult {
    subscription_id: String,
    next_fire_at: String,
    schedule_summary: String,
}

pub(crate) struct ScheduleSubscribeTool {
    pub(crate) thread_id: ThreadId,
    pub(crate) registry: Arc<FsSubscriptionRegistry>,
}

impl ToolExecutor<ToolCall> for ScheduleSubscribeTool {
    type Output = ExtensionToolOutput;

    fn tool_name(&self) -> ToolName {
        ToolName::plain(TOOL_NAME)
    }

    fn spec(&self) -> Option<ToolSpec> {
        Some(subscription_function_tool::<ScheduleSubscribeArgs>(
            TOOL_NAME,
            "Subscribe to a structured schedule and inject a notification when it fires. \
             Use this for one-time reminders, recurring fixed intervals, daily reminders, or \
             weekly reminders on specific weekdays.\n\n\
             Parameters:\n\
             - `schedule`: the scheduling rule. Use `once_after` for a one-time relative delay, \
             `once_at` for a one-time absolute timestamp, `every_interval` for repeating fixed \
             intervals, `every_day_at` for a daily wall-clock reminder, or `every_week_at` for \
             weekly reminders on one or more weekdays.\n\
             - `label`: optional name included in future notifications so you can distinguish \
             multiple active schedules.\n\
             - `message`: optional natural-language task instructions to inject for the model \
             when the schedule fires. Use this for semantic recurring work; keep `label` as a \
             short identifier rather than an instruction.\n\n\
             Use this when:\n\
             - The user asks for a reminder in a fixed amount of time, such as \"remind me in \
             two minutes\".\n\
             - The user asks for a one-time reminder at a specific future timestamp.\n\
             - The user asks for a repeating daily or weekly reminder at a wall-clock time.\n\
             - The user asks to poll or revisit something on a fixed interval.\n\n\
             Example requests:\n\
             - \"Remind me once in 2 minutes.\"\n\
             - \"Remind me next Wednesday at 3pm.\"\n\
             - \"Check this every 5 minutes.\"\n\
             - \"Trigger this every Tuesday at 09:00 Asia/Shanghai.\"\n\n\
             Use `schedule_unsubscribe` when a recurring schedule is no longer needed. \
             One-shot schedules end automatically after they fire once.",
        ))
    }

    fn handle<'a>(
        &'a self,
        call: ToolCall,
    ) -> codex_extension_api::ToolExecutorFuture<'a, Self::Output>
    where
        Self: 'a,
    {
        Box::pin(async move {
            let args: ScheduleSubscribeArgs = call.parse_json_arguments()?;
            let compiled = CompiledSchedule::compile(args.schedule.clone())
                .map_err(FunctionCallError::RespondToModel)?;
            let next_fire_at = compiled
                .next_fire_at(chrono::Utc::now())
                .map_err(FunctionCallError::RespondToModel)?;
            let schedule_summary = compiled.summary();
            let subscription_id = Uuid::now_v7().to_string();
            self.registry
                .subscribe_schedule(
                    self.thread_id,
                    args.schedule,
                    compiled,
                    args.label,
                    args.message,
                    subscription_id.clone(),
                )
                .await;
            Ok(JsonToolOutput::new(json!(ScheduleSubscribeResult {
                subscription_id,
                next_fire_at: next_fire_at.to_rfc3339(),
                schedule_summary,
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use codex_extension_api::ResponsesApiTool;
    use codex_extension_api::ToolPayload;
    use pretty_assertions::assert_eq;
    use serde_json::Value;

    use super::*;

    fn tool_call(arguments: Value) -> ToolCall {
        ToolCall {
            call_id: "call-schedule".to_string(),
            tool_name: ToolName::plain(TOOL_NAME),
            payload: ToolPayload::Function {
                arguments: arguments.to_string(),
            },
        }
    }

    fn parse_schedule(arguments: Value) -> Result<ScheduleSpec, FunctionCallError> {
        tool_call(arguments)
            .parse_json_arguments::<ScheduleSubscribeArgs>()
            .map(|args| args.schedule)
    }

    #[test]
    fn emitted_schema_preserves_all_structured_schedule_variants() {
        let spec = subscription_function_tool::<ScheduleSubscribeArgs>(TOOL_NAME, "schedule");
        let ToolSpec::Function(ResponsesApiTool { parameters, .. }) = spec else {
            panic!("expected function tool");
        };
        let parameters_value =
            serde_json::to_value(&parameters).expect("parameters should serialize");
        let variants = parameters_value
            .pointer("/properties/schedule/anyOf")
            .and_then(Value::as_array)
            .expect("schedule anyOf");
        assert_eq!(variants.len(), 5);

        let expected_fields = BTreeMap::from([
            (
                "every_day_at",
                vec![
                    "kind".to_string(),
                    "time".to_string(),
                    "timezone".to_string(),
                ],
            ),
            (
                "every_interval",
                vec!["interval_ms".to_string(), "kind".to_string()],
            ),
            (
                "every_week_at",
                vec![
                    "kind".to_string(),
                    "time".to_string(),
                    "timezone".to_string(),
                    "weekdays".to_string(),
                ],
            ),
            (
                "once_after",
                vec!["delay_ms".to_string(), "kind".to_string()],
            ),
            ("once_at", vec!["kind".to_string(), "run_at".to_string()]),
        ]);
        let actual_fields = variants
            .iter()
            .map(|variant| {
                assert_eq!(
                    variant.get("type"),
                    Some(&Value::String("object".to_string()))
                );
                let properties = variant
                    .get("properties")
                    .and_then(Value::as_object)
                    .expect("variant properties");
                let kind = properties
                    .get("kind")
                    .and_then(|schema| schema.get("enum"))
                    .and_then(Value::as_array)
                    .and_then(|values| values.first())
                    .and_then(Value::as_str)
                    .expect("variant kind");
                let mut required = variant
                    .get("required")
                    .and_then(Value::as_array)
                    .expect("variant required")
                    .iter()
                    .map(|value| value.as_str().expect("required field").to_string())
                    .collect::<Vec<_>>();
                required.sort();
                (kind, required)
            })
            .collect::<BTreeMap<_, _>>();

        assert_eq!(actual_fields, expected_fields);
        assert_eq!(parameters_value.get("required"), Some(&json!(["schedule"])));
        let serialized_parameters = parameters_value.to_string();
        assert!(!serialized_parameters.contains("\"$ref\""));
        assert!(!serialized_parameters.contains("\"$defs\""));

        let serialized = serde_json::to_value(ToolSpec::Function(ResponsesApiTool {
            name: TOOL_NAME.to_string(),
            description: "schedule".to_string(),
            strict: false,
            defer_loading: None,
            parameters,
            output_schema: None,
        }))
        .expect("tool spec should serialize");
        assert!(
            serialized
                .pointer("/parameters/properties/schedule/anyOf")
                .is_some()
        );
        assert!(
            serialized
                .pointer("/parameters/properties/schedule/oneOf")
                .is_none()
        );
        assert_ne!(
            serialized.pointer("/parameters/properties/schedule/type"),
            Some(&Value::String("string".to_string()))
        );
    }

    #[test]
    fn structured_schedule_variants_deserialize_and_compile() {
        let cases = [
            json!({"schedule": {"kind": "once_after", "delay_ms": 1}}),
            json!({"schedule": {"kind": "once_at", "run_at": "2099-01-01T00:00:00Z"}}),
            json!({"schedule": {"kind": "every_interval", "interval_ms": 1000}}),
            json!({
                "schedule": {
                    "kind": "every_day_at",
                    "time": "09:30",
                    "timezone": "Asia/Shanghai"
                }
            }),
            json!({
                "schedule": {
                    "kind": "every_week_at",
                    "weekdays": ["tue", "thu"],
                    "time": "09:30",
                    "timezone": "Asia/Shanghai"
                }
            }),
        ];

        for arguments in cases {
            let schedule = parse_schedule(arguments).expect("schedule should deserialize");
            CompiledSchedule::compile(schedule).expect("schedule should compile");
        }
    }

    #[test]
    fn invalid_schedule_shapes_remain_typed_errors() {
        for arguments in [
            json!({"schedule": "every day"}),
            json!({"schedule": {"kind": "unknown", "time": "09:30"}}),
            json!({"schedule": {"kind": "once_after"}}),
            json!({
                "schedule": {"kind": "every_interval", "interval_ms": 1000},
                "unexpected": true
            }),
        ] {
            let error = parse_schedule(arguments).expect_err("invalid schedule should fail");
            assert!(
                matches!(error, FunctionCallError::RespondToModel(_)),
                "expected typed model error, got {error:?}"
            );
        }
    }

    #[test]
    fn schedule_variant_extra_fields_preserve_existing_serde_behavior() {
        assert_eq!(
            parse_schedule(json!({
                "schedule": {
                    "kind": "once_after",
                    "delay_ms": 1,
                    "unexpected": true
                }
            }))
            .expect("variant-level extra fields remain accepted"),
            ScheduleSpec::OnceAfter { delay_ms: 1 }
        );
    }
}
