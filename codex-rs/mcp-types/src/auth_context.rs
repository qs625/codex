//! Protocol-neutral auth context shared by the MCP runtime.
//!
//! Historically this lived in `codex_apps.rs` alongside ChatGPT-app tool cache
//! helpers. The host-owned `codex_apps` server (and its cache) was removed in
//! 62b5e939, but the auth context type is still referenced by the remaining
//! session/connector plumbing, so it is kept here on its own.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppsAuthContext {
    pub uses_codex_backend: bool,
    pub account_id: Option<String>,
    pub chatgpt_user_id: Option<String>,
    pub is_workspace_account: bool,
}
