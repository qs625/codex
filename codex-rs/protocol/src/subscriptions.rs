use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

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
    /// Legacy schedule subscription.
    ///
    /// Schedule moved to the client-owned `morpheus_browser` MCP server, so it
    /// is never written again. The variant is kept solely so old rollouts whose
    /// `session_meta.subscriptions` still contain a `{"type":"schedule", ...}`
    /// entry keep deserializing: dropping it would make the whole `session_meta`
    /// line fail to parse, lose the snapshot, and let an older snapshot's
    /// cancelled `EventCommand` be revived on resume. The `schedule` payload is
    /// intentionally not modeled; serde ignores the unknown field.
    #[serde(skip_serializing)]
    Schedule {
        subscription_id: String,
        label: Option<String>,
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

    use super::PersistedSubscription;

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
        // Legacy schedule entries must still parse (with the unmodeled
        // `schedule`/`message` payload ignored) so an old `session_meta` line is
        // not dropped wholesale on read.
        let schedule = serde_json::from_value::<PersistedSubscription>(serde_json::json!({
            "type": "schedule",
            "subscription_id": "sub-schedule",
            "schedule": { "kind": "every_interval", "interval_ms": 60_000 },
            "label": "standup",
            "message": "Run standup checks"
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
        assert_eq!(
            schedule,
            PersistedSubscription::Schedule {
                subscription_id: "sub-schedule".to_string(),
                label: Some("standup".to_string()),
            }
        );
        // Legacy schedule is read-only: like `Fs`/`ProcessExit`, serializing it
        // back out is refused rather than written.
        assert!(serde_json::to_value(&schedule).is_err());
    }
}
