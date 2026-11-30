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
pub struct RuntimeRestartPrepareParams {}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct RuntimeRestartPrepareReport {
    pub status: RuntimeRestartPrepareStatus,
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

/// Typed projection of an upcoming automatic retry, forwarded verbatim from the
/// thread-service `RetryAttempt` event. The client retry card is driven solely
/// by these fields.
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct RetryAttemptNotification {
    pub thread_id: String,
    pub turn_id: String,
    /// 1-based ordinal of the upcoming retry.
    pub attempt: u64,
    /// Planned wait before the next attempt, in milliseconds.
    pub delay_ms: u64,
    /// Unix timestamp (milliseconds) at which the next attempt will fire.
    pub next_attempt_at_ms: i64,
    /// `backoff` or `retryAfter`.
    pub source: String,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    /// Configured retry limit; absent means no retry limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ServerRequestResolvedNotification {
    pub thread_id: String,
    pub request_id: RequestId,
}
