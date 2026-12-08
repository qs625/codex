//! Auth status for a thread's bound app.
//!
//! Creating a new app lives in [`crate::create`]; this module only reads the
//! bot/user readiness of an app that is already bound.

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;

use crate::cli::auth_status_argv;

#[derive(Debug, Clone)]
pub struct AuthSummary {
    pub app_id: String,
    pub bot_ready: bool,
    pub user_ready: bool,
    pub user_open_id: Option<String>,
    pub expires_at: Option<String>,
}

/// Read the auth summary for `app_id`.
pub async fn status(app_id: &str) -> Result<AuthSummary> {
    let argv = auth_status_argv(app_id);
    let value = crate::cli::run_json(&argv)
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
