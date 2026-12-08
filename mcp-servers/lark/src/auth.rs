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

/// Poll (complete) a device-flow login. `lark-cli` blocks until the user
/// authorizes or the window expires; the caller bounds it with a timeout.
pub async fn poll_login(app_id: &str, device_code: &str) -> Result<Value> {
    let argv = auth_poll_argv(app_id, device_code);
    run_json(&argv)
        .await
        .context("lark-cli auth login --device-code failed")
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
    let value = run_json(&argv).await.context("lark-cli profile list failed")?;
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
