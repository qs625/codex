//! Device-flow authorization against a specific `lark-cli` app (profile).
//!
//! The server initiates `auth login --no-wait`, returns the verification URL
//! and device code, and completes it later with `auth login --device-code`.
//! Nothing here is thread-shared: the pending device code is keyed by thread in
//! the store so a restart within the 10-minute window keeps it alive.

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;

use crate::cli::auth_login_argv;
use crate::cli::auth_poll_argv;
use crate::cli::auth_status_argv;
use crate::cli::run_json;

#[derive(Debug, Clone)]
pub struct LoginStart {
    pub device_code: String,
    pub verification_url: String,
    /// Absolute expiry (unix seconds) derived from `expires_in`.
    pub expires_at: i64,
}

#[derive(Debug, Clone)]
pub struct AuthSummary {
    pub app_id: String,
    pub bot_ready: bool,
    pub user_ready: bool,
    pub user_open_id: Option<String>,
    pub expires_at: Option<String>,
}

/// Begin a device-flow login for `app_id`.
pub async fn start_login(app_id: &str, now: i64) -> Result<LoginStart> {
    let argv = auth_login_argv(app_id);
    let value = run_json(&argv)
        .await
        .context("lark-cli auth login --no-wait failed")?;
    let device_code = value
        .get("device_code")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
        .context("auth login response missing device_code")?
        .to_string();
    let verification_url = value
        .get("verification_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .context("auth login response missing verification_url")?
        .to_string();
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(600);
    Ok(LoginStart {
        device_code,
        verification_url,
        expires_at: now + expires_in,
    })
}

/// Outcome of a device-flow poll.
#[derive(Debug)]
pub enum PollOutcome {
    /// Authorization completed; the payload carries the resulting identities.
    Authorized(Value),
    /// Still waiting for the user (device code not yet approved).
    Pending,
    /// The device code is invalid/expired/denied; the pending row must be dropped.
    Failed(String),
}

/// Poll (complete) a device-flow login. `lark-cli` exits 0 for both success and
/// a typed `{"ok":false,...}` failure, so the outcome must be read from the JSON
/// body, never from the process exit code alone.
pub async fn poll_login(app_id: &str, device_code: &str) -> Result<PollOutcome> {
    let argv = auth_poll_argv(app_id, device_code);
    match crate::cli::run_json_with_timeout(&argv, crate::cli::AUTH_POLL_TIMEOUT).await {
        Ok(value) => Ok(classify_poll(value)),
        // `--device-code` blocks until the user authorizes; a bounded poll that
        // times out means "still pending", not a failure.
        Err(err) if crate::cli::is_timeout(&err) => Ok(PollOutcome::Pending),
        Err(err) => Err(err).context("lark-cli auth login --device-code failed"),
    }
}

fn classify_poll(value: Value) -> PollOutcome {
    if value.get("ok").and_then(Value::as_bool) != Some(false) {
        return PollOutcome::Authorized(value);
    }
    let error = value.get("error");
    let error_type = error
        .and_then(|e| e.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let message = error
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("authorization failed")
        .to_string();
    // `authorization_pending`/`slow_down` keep waiting; everything else is a
    // terminal failure (invalid/expired device code, denied, etc.).
    if error_type.contains("pending") || error_type.contains("slow_down") {
        PollOutcome::Pending
    } else {
        PollOutcome::Failed(message)
    }
}

/// Read the auth summary for `app_id` (bot/user readiness, expiry).
pub async fn status(app_id: &str) -> Result<AuthSummary> {
    let argv = auth_status_argv(app_id);
    let value = run_json(&argv)
        .await
        .context("lark-cli auth status failed")?;
    let identities = value.get("identities");
    let bot_ready = identities
        .and_then(|i| i.get("bot"))
        .and_then(|b| b.get("status"))
        .and_then(Value::as_str)
        .is_some_and(|status| status == "ready");
    let user = identities.and_then(|i| i.get("user"));
    let user_ready = user
        .and_then(|u| u.get("status"))
        .and_then(Value::as_str)
        .is_some_and(|status| status == "ready");
    let user_open_id = user
        .and_then(|u| u.get("openId"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let expires_at = user
        .and_then(|u| u.get("expiresAt"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(AuthSummary {
        app_id: value
            .get("appId")
            .and_then(Value::as_str)
            .unwrap_or(app_id)
            .to_string(),
        bot_ready,
        user_ready,
        user_open_id,
        expires_at,
    })
}

/// List the apps (`profile list`) `lark-cli` knows about, so an unbound thread
/// can be told which `app_id` values are valid.
pub async fn list_apps() -> Result<Vec<String>> {
    let argv = crate::cli::profile_list_argv();
    let value = run_json(&argv)
        .await
        .context("lark-cli profile list failed")?;
    let mut apps = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(app_id) = item.get("appId").and_then(Value::as_str) {
                apps.push(app_id.to_string());
            }
        }
    }
    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn success_payload_is_authorized() {
        assert!(matches!(
            classify_poll(json!({"ok": true, "identities": {}})),
            PollOutcome::Authorized(_)
        ));
    }

    #[test]
    fn pending_and_invalid_are_classified_from_error_type() {
        assert!(matches!(
            classify_poll(
                json!({"ok": false, "error": {"type": "authorization_pending", "message": "wait"}})
            ),
            PollOutcome::Pending
        ));
        match classify_poll(
            json!({"ok": false, "error": {"type": "authentication", "subtype": "unknown", "message": "The device_code is invalid."}}),
        ) {
            PollOutcome::Failed(message) => assert!(message.contains("invalid")),
            other => panic!("expected Failed, got {other:?}"),
        }
    }
}
