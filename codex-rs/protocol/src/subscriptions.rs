use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleWeekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind")]
pub enum ScheduleSpec {
    OnceAfter {
        /// Trigger once after this many milliseconds.
        delay_ms: u64,
    },
    OnceAt {
        /// Trigger once at this RFC 3339 timestamp.
        run_at: String,
    },
    EveryInterval {
        /// Trigger repeatedly at this fixed interval in milliseconds.
        interval_ms: u64,
    },
    EveryDayAt {
        /// Local wall-clock time in `HH:MM` or `HH:MM:SS` format.
        time: String,
        /// IANA timezone name such as `Asia/Shanghai` or `America/Los_Angeles`.
        timezone: String,
    },
    EveryWeekAt {
        /// One or more weekdays to trigger on.
        weekdays: Vec<ScheduleWeekday>,
        /// Local wall-clock time in `HH:MM` or `HH:MM:SS` format.
        time: String,
        /// IANA timezone name such as `Asia/Shanghai` or `America/Los_Angeles`.
        timezone: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(tag = "type")]
pub enum PersistedSubscription {
    #[serde(skip_serializing)]
    Fs {
        subscription_id: String,
        path: String,
        recursive: bool,
        label: Option<String>,
    },
    EventCommand {
        subscription_id: String,
        command: String,
        cwd: Option<String>,
        label: Option<String>,
    },
    Schedule {
        subscription_id: String,
        schedule: ScheduleSpec,
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    #[serde(skip_serializing)]
    ProcessExit {
        subscription_id: String,
        session_id: i32,
        label: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use super::PersistedSubscription;
    use super::ScheduleSpec;
    use super::ScheduleWeekday;

    #[test]
    fn schedule_spec_tagged_json_contract_round_trips_unchanged() {
        let cases = [
            (
                ScheduleSpec::OnceAfter { delay_ms: 1_000 },
                json!({"kind": "once_after", "delay_ms": 1000}),
            ),
            (
                ScheduleSpec::OnceAt {
                    run_at: "2099-01-01T00:00:00Z".to_string(),
                },
                json!({"kind": "once_at", "run_at": "2099-01-01T00:00:00Z"}),
            ),
            (
                ScheduleSpec::EveryInterval {
                    interval_ms: 60_000,
                },
                json!({"kind": "every_interval", "interval_ms": 60000}),
            ),
            (
                ScheduleSpec::EveryDayAt {
                    time: "09:30".to_string(),
                    timezone: "Asia/Shanghai".to_string(),
                },
                json!({
                    "kind": "every_day_at",
                    "time": "09:30",
                    "timezone": "Asia/Shanghai"
                }),
            ),
            (
                ScheduleSpec::EveryWeekAt {
                    weekdays: vec![ScheduleWeekday::Tue, ScheduleWeekday::Thu],
                    time: "09:30".to_string(),
                    timezone: "Asia/Shanghai".to_string(),
                },
                json!({
                    "kind": "every_week_at",
                    "weekdays": ["tue", "thu"],
                    "time": "09:30",
                    "timezone": "Asia/Shanghai"
                }),
            ),
        ];

        for (schedule, expected_json) in cases {
            assert_eq!(
                serde_json::to_value(&schedule).expect("schedule should serialize"),
                expected_json
            );
            assert_eq!(
                serde_json::from_value::<ScheduleSpec>(expected_json)
                    .expect("schedule should deserialize"),
                schedule
            );
        }
    }

    #[test]
    fn deserializes_legacy_persisted_subscription_variants() {
        let fs = serde_json::from_value::<PersistedSubscription>(serde_json::json!({
            "type": "fs",
            "subscription_id": "sub-fs",
            "path": "/tmp/out.log",
            "recursive": false,
            "label": null
        }))
        .unwrap();
        let process_exit = serde_json::from_value::<PersistedSubscription>(serde_json::json!({
            "type": "process_exit",
            "subscription_id": "sub-process",
            "session_id": 42,
            "label": "tests"
        }))
        .unwrap();

        assert_eq!(
            fs,
            PersistedSubscription::Fs {
                subscription_id: "sub-fs".to_string(),
                path: "/tmp/out.log".to_string(),
                recursive: false,
                label: None,
            }
        );
        assert_eq!(
            process_exit,
            PersistedSubscription::ProcessExit {
                subscription_id: "sub-process".to_string(),
                session_id: 42,
                label: Some("tests".to_string()),
            }
        );
    }

    #[test]
    fn deserializes_schedule_subscription_without_message() {
        let subscription =
            serde_json::from_value::<PersistedSubscription>(serde_json::json!({
                "type": "schedule",
                "subscription_id": "sub-schedule",
                "schedule": {
                    "kind": "every_interval",
                    "interval_ms": 60000
                },
                "label": "standup"
            }))
            .unwrap();

        assert_eq!(
            subscription,
            PersistedSubscription::Schedule {
                subscription_id: "sub-schedule".to_string(),
                schedule: super::ScheduleSpec::EveryInterval {
                    interval_ms: 60_000,
                },
                label: Some("standup".to_string()),
                message: None,
            }
        );
    }

    #[test]
    fn serializes_schedule_subscription_message_when_present() {
        let subscription = PersistedSubscription::Schedule {
            subscription_id: "sub-schedule".to_string(),
            schedule: super::ScheduleSpec::EveryInterval {
                interval_ms: 60_000,
            },
            label: Some("standup".to_string()),
            message: Some("Run the standup checklist".to_string()),
        };

        let value = serde_json::to_value(subscription).unwrap();

        assert_eq!(
            value,
            serde_json::json!({
                "type": "schedule",
                "subscription_id": "sub-schedule",
                "schedule": {
                    "kind": "every_interval",
                    "interval_ms": 60000
                },
                "label": "standup",
                "message": "Run the standup checklist"
            })
        );
    }
}
