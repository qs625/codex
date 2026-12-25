use crate::ThreadId;
use crate::auth::KnownPlan;
use crate::auth::PlanType;
pub use crate::auth::RefreshTokenFailedError;
pub use crate::auth::RefreshTokenFailedReason;
use crate::exec_output::ExecToolCallOutput;
use crate::network_policy::NetworkPolicyDecisionPayload;
use crate::protocol::ErrorInfo;
use crate::protocol::ErrorEvent;
use crate::protocol::RateLimitSnapshot;
#[cfg(test)]
use crate::protocol::TruncationPolicy;
use chrono::DateTime;
use chrono::Datelike;
use chrono::Local;
use chrono::Utc;
#[cfg(test)]
use utils_string::truncate_middle_chars;
#[cfg(test)]
use utils_string::truncate_middle_with_token_budget;
use http::StatusCode;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json;
use std::io;
use std::time::Duration;
use thiserror::Error;
use ts_rs::TS;

pub type ProtocolResult<T> = std::result::Result<T, ProtocolErr>;

/// Limit UI error messages to a reasonable size while keeping useful context.
#[cfg(test)]
const ERROR_MESSAGE_UI_MAX_BYTES: usize = 2 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum ModelInputItemKind {
    FunctionCall,
    ToolSearchCall,
    CustomToolCall,
    LocalShellCall,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelInputItemReference {
    pub kind: ModelInputItemKind,
    pub call_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "reference_type", rename_all = "snake_case")]
#[ts(tag = "reference_type", rename_all = "snake_case")]
pub enum ModelContextQuarantineReference {
    ToolTransaction {
        kind: ModelInputItemKind,
        call_id: String,
    },
    ModelItem {
        kind: ModelInputItemKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        call_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        item_id: Option<String>,
        fingerprint: String,
    },
}

impl From<ModelInputItemReference> for ModelContextQuarantineReference {
    fn from(reference: ModelInputItemReference) -> Self {
        Self::ToolTransaction {
            kind: reference.kind,
            call_id: reference.call_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvalidModelInputError {
    pub message: String,
    pub error_type: Option<String>,
    pub code: Option<String>,
    pub param: Option<String>,
    pub input_index: Option<usize>,
    pub source: Option<ModelInputItemReference>,
}

impl std::fmt::Display for InvalidModelInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Error, Debug)]
pub enum SandboxErr {
    /// Error from sandbox execution
    #[error(
        "sandbox denied exec error, exit code: {}, stdout: {}, stderr: {}",
        .output.exit_code, .output.stdout.text, .output.stderr.text
    )]
    Denied {
        output: Box<ExecToolCallOutput>,
        network_policy_decision: Option<NetworkPolicyDecisionPayload>,
    },

    /// Error from linux seccomp filter setup
    #[cfg(target_os = "linux")]
    #[error("seccomp setup error")]
    SeccompInstall(#[from] seccompiler::Error),

    /// Error from linux seccomp backend
    #[cfg(target_os = "linux")]
    #[error("seccomp backend error")]
    SeccompBackend(#[from] seccompiler::BackendError),

    /// Command timed out
    #[error("command timed out")]
    Timeout { output: Box<ExecToolCallOutput> },

    /// Command was killed by a signal
    #[error("command was killed by a signal")]
    Signal(i32),

    /// Error from linux landlock
    #[error("Landlock was not able to fully enforce all sandbox rules")]
    LandlockRestrict,
}

#[derive(Error, Debug)]
pub enum ProtocolErr {
    #[error("turn aborted. Something went wrong? Hit `/feedback` to report the issue.")]
    TurnAborted,

    /// Returned by ResponsesClient when the SSE stream disconnects or errors out **after** the HTTP
    /// handshake has succeeded but **before** it finished emitting `response.completed`.
    ///
    /// The Session loop treats this as a transient error and will automatically retry the turn.
    ///
    /// Optionally includes the requested delay before retrying the turn.
    #[error("stream disconnected before completion: {0}")]
    Stream(String, Option<Duration>),
    /// The provider stream failed after output had already been exposed to the
    /// caller. Replaying the request could duplicate output or tool effects.
    #[error("stream disconnected after partial output: {0}")]
    StreamAfterPartialOutput(String),
    #[error("tool execution outcome is ambiguous for call {call_id}: {reason}")]
    AmbiguousToolExecution { call_id: String, reason: String },
    #[error("durable model checkpoint failed: {0}")]
    DurableCheckpointFailed(String),
    #[error(
        "Codex ran out of room in the model's context window. Start a new thread or clear earlier history before retrying."
    )]
    ContextWindowExceeded,
    /// The serialized request body exceeded the model's configured byte limit.
    ///
    /// This is recoverable: the turn loop compacts and retries, mirroring the
    /// context-window recovery path. Only sizes are carried, never content.
    #[error("request body is {bytes} bytes, over the configured {limit} byte limit")]
    RequestBodyTooLarge { bytes: usize, limit: usize },
    /// A 413 raised by the local proxy's request-body buffer limit rather than
    /// by the provider's context window or a configured byte limit.
    ///
    /// This is recoverable for the same reason as `RequestBodyTooLarge`: the
    /// turn loop compacts and retries with a smaller body instead of ending the
    /// turn. Carries the original response so the existing local-proxy message
    /// is preserved verbatim.
    #[error("{0}")]
    LocalProxyBodyLimit(UnexpectedResponseError),
    #[error("no thread with id: {0}")]
    ThreadNotFound(ThreadId),
    #[error("agent thread limit reached")]
    AgentLimitReached { max_threads: usize },
    #[error("agent path `{agent_path}` is ambiguous across persisted threads: {thread_ids:?}")]
    AgentPathAmbiguous {
        agent_path: String,
        thread_ids: Vec<ThreadId>,
    },
    #[error("session configured event was not the first event in the stream")]
    SessionConfiguredNotFirstEvent,
    /// Returned by run_command_stream when the spawned child process timed out (10s).
    #[error("timeout waiting for child process to exit")]
    Timeout,
    /// Returned by run_command_stream when the child could not be spawned (its stdout/stderr pipes
    /// could not be captured). Analogous to the previous `CodexError::Spawn` variant.
    #[error("spawn failed: child stdout/stderr not captured")]
    Spawn,
    /// Returned by run_command_stream when the user pressed Ctrl-C (SIGINT). Session uses this to
    /// surface a polite FunctionCallOutput back to the model instead of crashing the CLI.
    #[error("interrupted (Ctrl-C). Something went wrong? Hit `/feedback` to report the issue.")]
    Interrupted,
    /// Unexpected HTTP status code.
    #[error("{0}")]
    UnexpectedStatus(UnexpectedResponseError),
    /// Invalid request.
    #[error("{0}")]
    InvalidRequest(String),
    /// Provider rejected one exact model input item before sampling.
    #[error("{0}")]
    InvalidModelInput(InvalidModelInputError),
    /// Invalid image.
    #[error("Image poisoning")]
    InvalidImageRequest(),
    #[error("{0}")]
    UsageLimitReached(UsageLimitReachedError),
    #[error("Selected model is at capacity. Please try a different model.")]
    ServerOverloaded,
    #[error("{message}")]
    CyberPolicy { message: String },
    #[error("{0}")]
    ResponseStreamFailed(ResponseStreamFailed),
    #[error("{0}")]
    ConnectionFailed(ConnectionFailedError),
    #[error("Quota exceeded. Check your plan and billing details.")]
    QuotaExceeded,
    #[error(
        "To use Codex with your ChatGPT plan, upgrade to Plus: https://chatgpt.com/explore/plus."
    )]
    UsageNotIncluded,
    #[error("We're currently experiencing high demand, which may cause temporary errors.")]
    InternalServerError,
    /// Retry limit exceeded.
    #[error("{0}")]
    RetryLimit(RetryLimitReachedError),
    /// Agent loop died unexpectedly
    #[error("internal error; agent loop died unexpectedly")]
    InternalAgentDied,
    /// Sandbox error
    #[error("sandbox error: {0}")]
    Sandbox(#[from] SandboxErr),
    #[error("codex-linux-sandbox was required but not provided")]
    LandlockSandboxExecutableNotProvided,
    #[error("unsupported operation: {0}")]
    UnsupportedOperation(String),
    #[error("{0}")]
    RefreshTokenFailed(RefreshTokenFailedError),
    #[error("Fatal error: {0}")]
    Fatal(String),
    #[error("task join failed: {0}")]
    TaskJoin(String),
    // -----------------------------------------------------------------
    // Automatic conversions for common external error types
    // -----------------------------------------------------------------
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[cfg(target_os = "linux")]
    #[error(transparent)]
    LandlockRuleset(#[from] landlock::RulesetError),
    #[cfg(target_os = "linux")]
    #[error(transparent)]
    LandlockPathFd(#[from] landlock::PathFdError),
    #[error("{0}")]
    EnvVar(EnvVarError),
}

impl ProtocolErr {
    pub fn is_retryable(&self) -> bool {
        match self {
            ProtocolErr::TurnAborted
            | ProtocolErr::Interrupted
            | ProtocolErr::EnvVar(_)
            | ProtocolErr::Fatal(_)
            | ProtocolErr::UsageNotIncluded
            | ProtocolErr::QuotaExceeded
            | ProtocolErr::InvalidImageRequest()
            | ProtocolErr::InvalidRequest(_)
            | ProtocolErr::InvalidModelInput(_)
            | ProtocolErr::RefreshTokenFailed(_)
            | ProtocolErr::UnsupportedOperation(_)
            | ProtocolErr::Sandbox(_)
            | ProtocolErr::LandlockSandboxExecutableNotProvided
            | ProtocolErr::RetryLimit(_)
            | ProtocolErr::ContextWindowExceeded
            | ProtocolErr::RequestBodyTooLarge { .. }
            | ProtocolErr::LocalProxyBodyLimit(_)
            | ProtocolErr::ThreadNotFound(_)
            | ProtocolErr::AgentLimitReached { .. }
            | ProtocolErr::AgentPathAmbiguous { .. }
            | ProtocolErr::Spawn
            | ProtocolErr::SessionConfiguredNotFirstEvent
            | ProtocolErr::StreamAfterPartialOutput(_)
            | ProtocolErr::AmbiguousToolExecution { .. }
            | ProtocolErr::DurableCheckpointFailed(_)
            | ProtocolErr::UsageLimitReached(_)
            | ProtocolErr::ServerOverloaded
            | ProtocolErr::CyberPolicy { .. } => false,
            ProtocolErr::Stream(..)
            | ProtocolErr::Timeout
            | ProtocolErr::ResponseStreamFailed(_)
            | ProtocolErr::ConnectionFailed(_)
            | ProtocolErr::InternalServerError
            | ProtocolErr::InternalAgentDied
            | ProtocolErr::TaskJoin(_)
            | ProtocolErr::Io(_)
            | ProtocolErr::Json(_) => true,
            // An unexpected HTTP status is only transient when the server says
            // "try again later". Permanent client errors such as 413, 401, 403,
            // 404, 409 and 422 will never succeed on replay, so retrying them
            // only burns quota and stalls the turn.
            ProtocolErr::UnexpectedStatus(error) => {
                error.status.is_server_error()
                    || error.status == StatusCode::REQUEST_TIMEOUT
            }
            #[cfg(target_os = "linux")]
            ProtocolErr::LandlockRuleset(_) | ProtocolErr::LandlockPathFd(_) => false,
        }
    }

    /// Minimal shim so that existing `e.downcast_ref::<ProtocolErr>()` checks continue to compile
    /// after replacing `anyhow::Error` in the return signature. This mirrors the behavior of
    /// `anyhow::Error::downcast_ref` but works directly on our concrete enum.
    pub fn downcast_ref<T: std::any::Any>(&self) -> Option<&T> {
        (self as &dyn std::any::Any).downcast_ref::<T>()
    }

    /// Translate core error to client-facing protocol error.
    pub fn to_codex_protocol_error(&self) -> ErrorInfo {
        match self {
            ProtocolErr::ContextWindowExceeded => ErrorInfo::ContextWindowExceeded,
            ProtocolErr::RequestBodyTooLarge { .. } | ProtocolErr::LocalProxyBodyLimit(_) => {
                ErrorInfo::BadRequest
            }
            ProtocolErr::UsageLimitReached(_)
            | ProtocolErr::QuotaExceeded
            | ProtocolErr::UsageNotIncluded => ErrorInfo::UsageLimitExceeded,
            ProtocolErr::ServerOverloaded => ErrorInfo::ServerOverloaded,
            ProtocolErr::CyberPolicy { .. } => ErrorInfo::CyberPolicy,
            ProtocolErr::RetryLimit(_) => ErrorInfo::ResponseTooManyFailedAttempts {
                http_status_code: self.http_status_code_value(),
            },
            ProtocolErr::ConnectionFailed(_) => ErrorInfo::HttpConnectionFailed {
                http_status_code: self.http_status_code_value(),
            },
            ProtocolErr::ResponseStreamFailed(_) => ErrorInfo::ResponseStreamConnectionFailed {
                http_status_code: self.http_status_code_value(),
            },
            // The response stream dropped before completion, or after partial
            // output had already been exposed. Clients key retry/display
            // behavior off this variant, so don't fold it into `Other`.
            ProtocolErr::Stream(..) | ProtocolErr::StreamAfterPartialOutput(_) => {
                ErrorInfo::ResponseStreamDisconnected {
                    http_status_code: self.http_status_code_value(),
                }
            }
            ProtocolErr::RefreshTokenFailed(_) => ErrorInfo::Unauthorized,
            ProtocolErr::SessionConfiguredNotFirstEvent
            | ProtocolErr::InternalServerError
            | ProtocolErr::InternalAgentDied => ErrorInfo::InternalServerError,
            ProtocolErr::UnsupportedOperation(_)
            | ProtocolErr::ThreadNotFound(_)
            | ProtocolErr::AgentLimitReached { .. } => ErrorInfo::BadRequest,
            ProtocolErr::Sandbox(_) => ErrorInfo::SandboxError,
            _ => ErrorInfo::Other,
        }
    }

    pub fn to_error_event(&self, message_prefix: Option<String>) -> ErrorEvent {
        let error_message = self.to_string();
        let message: String = match message_prefix {
            Some(prefix) => format!("{prefix}: {error_message}"),
            None => error_message,
        };
        ErrorEvent {
            message,
            codex_error_info: Some(self.to_codex_protocol_error()),
        }
    }

    pub fn http_status_code_value(&self) -> Option<u16> {
        self.http_status_code().map(|status| status.as_u16())
    }

    /// The HTTP status this error carries, when it came from an HTTP response.
    pub fn http_status_code(&self) -> Option<StatusCode> {
        let http_status_code = match self {
            ProtocolErr::RetryLimit(err) => Some(err.status),
            ProtocolErr::UnexpectedStatus(err) => Some(err.status),
            ProtocolErr::LocalProxyBodyLimit(err) => Some(err.status),
            ProtocolErr::ConnectionFailed(err) => err.status,
            ProtocolErr::ResponseStreamFailed(err) => err.status,
            _ => None,
        };
        http_status_code
    }
}

#[derive(Debug)]
pub struct ConnectionFailedError {
    pub message: String,
    pub status: Option<StatusCode>,
}

impl std::fmt::Display for ConnectionFailedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Connection failed: {}", self.message)
    }
}

#[derive(Debug)]
pub struct ResponseStreamFailed {
    pub message: String,
    pub status: Option<StatusCode>,
    pub request_id: Option<String>,
}

impl std::fmt::Display for ResponseStreamFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Error while reading the server response: {}{}",
            self.message,
            self.request_id
                .as_ref()
                .map(|id| format!(", request id: {id}"))
                .unwrap_or_default()
        )
    }
}

#[derive(Debug)]
pub struct UnexpectedResponseError {
    pub status: StatusCode,
    pub body: String,
    pub url: Option<String>,
    pub cf_ray: Option<String>,
    pub request_id: Option<String>,
    pub identity_authorization_error: Option<String>,
    pub identity_error_code: Option<String>,
}

const CLOUDFLARE_BLOCKED_MESSAGE: &str =
    "Access blocked by Cloudflare. This usually happens when connecting from a restricted region";
const UNEXPECTED_RESPONSE_BODY_MAX_BYTES: usize = 1000;

impl UnexpectedResponseError {
    fn display_body(&self) -> String {
        if let Some(message) = self.extract_error_message() {
            return message;
        }

        let trimmed_body = self.body.trim();
        if trimmed_body.is_empty() {
            return "Unknown error".to_string();
        }

        truncate_with_ellipsis(trimmed_body, UNEXPECTED_RESPONSE_BODY_MAX_BYTES)
    }

    fn extract_error_message(&self) -> Option<String> {
        let json = serde_json::from_str::<serde_json::Value>(&self.body).ok()?;
        let message = json
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(serde_json::Value::as_str)?;
        let message = message.trim();
        if message.is_empty() {
            None
        } else {
            Some(message.to_string())
        }
    }

    fn friendly_message(&self) -> Option<String> {
        if self.status == StatusCode::PAYLOAD_TOO_LARGE {
            let body = self.display_body();
            // The local proxy rejects oversized request bodies before the
            // provider sees them, e.g. "unexpected status 413 Payload Too
            // Large: Failed to buffer the request body: length limit exceeded,
            // url http://127.0.0.1:8766/v1/responses". That is a payload-size
            // problem, not a context-window overflow, so the advice differs.
            let mut message = if is_local_proxy_body_limit(&body) {
                format!(
                    "request body exceeds the local proxy limit (status {}): {body}. \
                     Reduce the request size: shorten the input, remove or shrink \
                     attachments, and trim large duplicated context sections.",
                    self.status
                )
            } else {
                format!(
                    "request body too large (status {}): {body}. \
                     Shorten the input, remove or shrink attachments, or switch to a \
                     model with a larger context window.",
                    self.status
                )
            };
            if let Some(id) = &self.request_id {
                message.push_str(&format!(", request id: {id}"));
            }
            return Some(message);
        }
        if self.status != StatusCode::FORBIDDEN {
            return None;
        }

        if !self.body.contains("Cloudflare") || !self.body.contains("blocked") {
            return None;
        }

        let status = self.status;
        let mut message = format!("{CLOUDFLARE_BLOCKED_MESSAGE} (status {status})");
        self.append_response_details(&mut message);

        Some(message)
    }

    fn append_response_details(&self, message: &mut String) {
        if let Some(url) = &self.url {
            message.push_str(&format!(", url: {url}"));
        }
        if let Some(cf_ray) = &self.cf_ray {
            message.push_str(&format!(", cf-ray: {cf_ray}"));
        }
        if let Some(id) = &self.request_id {
            message.push_str(&format!(", request id: {id}"));
        }
        if let Some(auth_error) = &self.identity_authorization_error {
            message.push_str(&format!(", auth error: {auth_error}"));
        }
        if let Some(error_code) = &self.identity_error_code {
            message.push_str(&format!(", auth error code: {error_code}"));
        }
    }
}

impl std::fmt::Display for UnexpectedResponseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(friendly) = self.friendly_message() {
            write!(f, "{friendly}")
        } else {
            let status = self.status;
            let body = self.display_body();
            let mut message = format!("unexpected status {status}: {body}");
            self.append_response_details(&mut message);
            write!(f, "{message}")
        }
    }
}

impl std::error::Error for UnexpectedResponseError {}

/// Whether a 413 body came from the local proxy's request-body buffer limit
/// rather than from a provider's context window.
pub fn is_local_proxy_body_limit(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    body.contains("failed to buffer the request body") || body.contains("length limit exceeded")
}

fn truncate_with_ellipsis(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    let mut cut = max_bytes;
    while !text.is_char_boundary(cut) {
        cut = cut.saturating_sub(1);
    }
    let mut truncated = text[..cut].to_string();
    truncated.push_str("...");
    truncated
}

#[cfg(test)]
fn truncate_text(content: &str, policy: TruncationPolicy) -> String {
    match policy {
        TruncationPolicy::Bytes(bytes) => truncate_middle_chars(content, bytes),
        TruncationPolicy::Tokens(tokens) => truncate_middle_with_token_budget(content, tokens).0,
    }
}

#[derive(Debug)]
pub struct RetryLimitReachedError {
    pub status: StatusCode,
    pub request_id: Option<String>,
}

impl std::fmt::Display for RetryLimitReachedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exceeded retry limit, last status: {}{}",
            self.status,
            self.request_id
                .as_ref()
                .map(|id| format!(", request id: {id}"))
                .unwrap_or_default()
        )
    }
}

#[derive(Debug)]
pub struct UsageLimitReachedError {
    pub plan_type: Option<PlanType>,
    pub resets_at: Option<DateTime<Utc>>,
    pub rate_limits: Option<Box<RateLimitSnapshot>>,
    pub promo_message: Option<String>,
}

impl std::fmt::Display for UsageLimitReachedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(limit_name) = self
            .rate_limits
            .as_ref()
            .and_then(|snapshot| snapshot.limit_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            && !limit_name.eq_ignore_ascii_case("codex")
        {
            return write!(
                f,
                "You've hit your usage limit for {limit_name}. Switch to another model now,{}",
                retry_suffix_after_or(self.resets_at.as_ref())
            );
        }

        if let Some(promo_message) = &self.promo_message {
            return write!(
                f,
                "You've hit your usage limit. {promo_message},{}",
                retry_suffix_after_or(self.resets_at.as_ref())
            );
        }

        let message = match self.plan_type.as_ref() {
            Some(PlanType::Known(KnownPlan::Plus)) => format!(
                "You've hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/codex/settings/usage to purchase more credits{}",
                retry_suffix_after_or(self.resets_at.as_ref())
            ),
            Some(PlanType::Known(
                KnownPlan::Team
                | KnownPlan::SelfServeBusinessUsageBased
                | KnownPlan::Business
                | KnownPlan::EnterpriseCbpUsageBased,
            )) => {
                format!(
                    "You've hit your usage limit. To get more access now, send a request to your admin{}",
                    retry_suffix_after_or(self.resets_at.as_ref())
                )
            }
            Some(PlanType::Known(KnownPlan::Free)) | Some(PlanType::Known(KnownPlan::Go)) => {
                format!(
                    "You've hit your usage limit. Upgrade to Plus to continue using Codex (https://chatgpt.com/explore/plus),{}",
                    retry_suffix_after_or(self.resets_at.as_ref())
                )
            }
            Some(PlanType::Known(KnownPlan::Pro | KnownPlan::ProLite)) => format!(
                "You've hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits{}",
                retry_suffix_after_or(self.resets_at.as_ref())
            ),
            Some(PlanType::Known(KnownPlan::Enterprise))
            | Some(PlanType::Known(KnownPlan::Edu)) => format!(
                "You've hit your usage limit.{}",
                retry_suffix(self.resets_at.as_ref())
            ),
            Some(PlanType::Unknown(_)) | None => format!(
                "You've hit your usage limit.{}",
                retry_suffix(self.resets_at.as_ref())
            ),
        };

        write!(f, "{message}")
    }
}

fn retry_suffix(resets_at: Option<&DateTime<Utc>>) -> String {
    if let Some(resets_at) = resets_at {
        let formatted = format_retry_timestamp(resets_at);
        format!(" Try again at {formatted}.")
    } else {
        " Try again later.".to_string()
    }
}

fn retry_suffix_after_or(resets_at: Option<&DateTime<Utc>>) -> String {
    if let Some(resets_at) = resets_at {
        let formatted = format_retry_timestamp(resets_at);
        format!(" or try again at {formatted}.")
    } else {
        " or try again later.".to_string()
    }
}

fn format_retry_timestamp(resets_at: &DateTime<Utc>) -> String {
    let local_reset = resets_at.with_timezone(&Local);
    let local_now = now_for_retry().with_timezone(&Local);
    if local_reset.date_naive() == local_now.date_naive() {
        local_reset.format("%-I:%M %p").to_string()
    } else {
        let suffix = day_suffix(local_reset.day());
        local_reset
            .format(&format!("%b %-d{suffix}, %Y %-I:%M %p"))
            .to_string()
    }
}

fn day_suffix(day: u32) -> &'static str {
    match day {
        11..=13 => "th",
        _ => match day % 10 {
            1 => "st",
            2 => "nd", // codespell:ignore
            3 => "rd",
            _ => "th",
        },
    }
}

#[cfg(test)]
thread_local! {
    static NOW_OVERRIDE: std::cell::RefCell<Option<DateTime<Utc>>> =
        const { std::cell::RefCell::new(None) };
}

fn now_for_retry() -> DateTime<Utc> {
    #[cfg(test)]
    {
        if let Some(now) = NOW_OVERRIDE.with(|cell| *cell.borrow()) {
            return now;
        }
    }
    Utc::now()
}

#[derive(Debug)]
pub struct EnvVarError {
    /// Name of the environment variable that is missing.
    pub var: String,
    /// Optional instructions to help the user get a valid value for the
    /// variable and set it.
    pub instructions: Option<String>,
}

impl std::fmt::Display for EnvVarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Missing environment variable: `{}`.", self.var)?;
        if let Some(instructions) = &self.instructions {
            write!(f, " {instructions}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
fn get_error_message_ui(e: &ProtocolErr) -> String {
    let message = match e {
        ProtocolErr::Sandbox(SandboxErr::Denied { output, .. }) => {
            let aggregated = output.aggregated_output.text.trim();
            if !aggregated.is_empty() {
                output.aggregated_output.text.clone()
            } else {
                let stderr = output.stderr.text.trim();
                let stdout = output.stdout.text.trim();
                match (stderr.is_empty(), stdout.is_empty()) {
                    (false, false) => format!("{stderr}\n{stdout}"),
                    (false, true) => output.stderr.text.clone(),
                    (true, false) => output.stdout.text.clone(),
                    (true, true) => format!(
                        "command failed inside sandbox with exit code {}",
                        output.exit_code
                    ),
                }
            }
        }
        // Timeouts are not sandbox errors from a UX perspective; present them plainly.
        ProtocolErr::Sandbox(SandboxErr::Timeout { output }) => {
            format!(
                "error: command timed out after {} ms",
                output.duration.as_millis()
            )
        }
        _ => e.to_string(),
    };

    truncate_text(
        &message,
        TruncationPolicy::Bytes(ERROR_MESSAGE_UI_MAX_BYTES),
    )
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
