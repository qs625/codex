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
    /// is no longer started by the backend. The variant must still round-trip:
    /// old rollouts whose `session_meta.subscriptions` contain a
    /// `{"type":"schedule", ...}` entry are read back and then re-serialized
    /// whenever the snapshot is written again (metadata upsert, rollout
    /// segmenting/compaction, durability flush). If the variant could not be
    /// serialized, any such write-back would fail and lose the whole snapshot.
    /// The `schedule`/`message` payload is preserved so the entry round-trips
    /// without losing its data; other unknown fields are still dropped and the
    /// restore path ignores the entry.
    Schedule {
        subscription_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        schedule: Option<serde_json::Value>,
        label: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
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
        // Legacy schedule entries must still parse, preserving the modeled
        // `schedule`/`message` payload, so an old `session_meta` line is not
        // dropped wholesale on read.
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
                schedule: Some(serde_json::json!({
                    "kind": "every_interval",
                    "interval_ms": 60_000
                })),
                label: Some("standup".to_string()),
                message: Some("Run standup checks".to_string()),
            }
        );
        // Legacy schedule must round-trip: it is read back from old rollouts and
        // re-serialized whenever the snapshot is written again.
        let serialized = serde_json::to_value(&schedule).expect("schedule must serialize");
        let round_tripped = serde_json::from_value::<PersistedSubscription>(serialized)
            .expect("schedule must deserialize again");
        assert_eq!(round_tripped, schedule);
    }
}
