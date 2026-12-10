use login::AuthMethod;
use plugin_service::RemotePluginAuth;

/// Builds the remote plugin auth snapshot from an optional Codex auth method.
///
/// Returns `None` when there is no auth, matching every caller's expectation.
pub(crate) fn remote_plugin_auth_from_codex_auth(
    auth: Option<&AuthMethod>,
) -> Option<RemotePluginAuth> {
    auth.map(|auth| {
        RemotePluginAuth::new(
            auth.request_auth_snapshot(),
            auth.get_account_id(),
            auth.get_chatgpt_user_id(),
            auth.is_workspace_account(),
        )
    })
}
