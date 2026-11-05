use super::TurnError;
use crate::RequestId;
#[cfg(feature = "schema-export")]
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
#[cfg(feature = "schema-export")]
use ts_rs::TS;

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct DeprecationNoticeNotification {
    /// Concise summary of what is deprecated.
    pub summary: String,
    /// Optional extra guidance, such as migration steps or rationale.
    pub details: Option<String>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct WarningNotification {
    /// Optional thread target when the warning applies to a specific thread.
    pub thread_id: Option<String>,
    /// Concise warning message for the user.
    pub message: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct GuardianWarningNotification {
    /// Thread target for the guardian warning.
    pub thread_id: String,
    /// Concise guardian warning message for the user.
    pub message: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientRelaunchRequestParams {
    /// Correlation identifier for this lifecycle operation.
    pub request_id: String,
    /// Optional human-readable reason supplied by the runtime tool caller.
    pub reason: Option<String>,
    /// Thread that requested the client relaunch, when the request originated from a thread turn.
    pub requested_by_thread_id: Option<String>,
    /// Reminder that post-relaunch continuation is handled by client bootstrap autoresume.
    pub resume_strategy: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientRelaunchRequestResponse {
    /// True only after the Host durably records the expected candidate and owns its executor.
    pub accepted: bool,
    /// Whether the accepted executor will complete a supervised Runtime Capsule restart.
    pub restarting: bool,
    /// Typed unsupported result for Hosts that cannot produce a Runtime Capsule candidate.
    pub unsupported: bool,
    /// Human-readable handoff or failure summary.
    pub message: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientLifecycleRegisterParams {
    /// Stable identifier for the Electron Host instance owning this connection.
    pub host_id: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientLifecycleRegisterResponse {
    pub registered: bool,
    pub host_id: String,
    pub reason: Option<String>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientLifecycleShutdownParams {
    /// Optional human-readable reason supplied by the trusted Electron Host.
    pub reason: Option<String>,
    /// Present only for a Runtime Capsule handoff. Ordinary shutdown leaves this unset.
    pub runtime_restart: Option<RuntimeRestartPrepareParams>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct RuntimeRestartPrepareParams {
    pub occurrence_id: String,
    pub activation_id: String,
    pub release_id: String,
    /// Canonical JSON for the exact Launcher source generation.
    pub source_generation: String,
}

#[cfg(test)]
mod runtime_restart_prepare_params_tests {
    use super::ClientLifecycleShutdownParams;

    #[test]
    fn shutdown_params_require_and_preserve_source_generation() {
        let source_generation = r#"{"releaseId":"release-old","pid":41,"startIdentity":9}"#;
        let params: ClientLifecycleShutdownParams = serde_json::from_value(serde_json::json!({
            "reason": "capsule switch",
            "runtimeRestart": {
                "occurrenceId": "restart-1",
                "activationId": "activation-1",
                "releaseId": "release-new",
                "sourceGeneration": source_generation,
            }
        }))
        .expect("source generation is part of the restart prepare protocol");

        assert_eq!(
            params
                .runtime_restart
                .expect("runtime restart params")
                .source_generation,
            source_generation
        );

        let missing = serde_json::from_value::<ClientLifecycleShutdownParams>(serde_json::json!({
            "reason": "capsule switch",
            "runtimeRestart": {
                "occurrenceId": "restart-1",
                "activationId": "activation-1",
                "releaseId": "release-new",
            }
        }));
        assert!(
            missing.is_err(),
            "missing sourceGeneration must be rejected"
        );
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct RuntimeRestartPrepareReport {
    pub status: RuntimeRestartPrepareStatus,
    pub sealed: bool,
    pub threads: Vec<RuntimeRestartThreadOutcome>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum RuntimeRestartPrepareStatus {
    Prepared,
    Blocked,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum RuntimeRestartThreadOutcome {
    Interrupted {
        thread_id: String,
        provider: String,
        turn_id: String,
    },
    NoActiveTurn {
        thread_id: String,
        provider: String,
    },
    UnsupportedExternal {
        thread_id: String,
        provider: String,
    },
    Failed {
        thread_id: String,
        provider: String,
        message: String,
    },
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ClientLifecycleShutdownResponse {
    pub shutdown: bool,
    pub reason: Option<String>,
    pub runtime_restart: Option<RuntimeRestartPrepareReport>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ErrorNotification {
    pub error: TurnError,
    // Set to true if the error is transient and the app-server process will automatically retry.
    // If true, this will not interrupt a turn.
    pub will_retry: bool,
    pub thread_id: String,
    pub turn_id: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ServerRequestResolvedNotification {
    pub thread_id: String,
    pub request_id: RequestId,
}
