use codex_login::AuthManager;
use codex_login::CodexAuth;
use codex_login::model_provider_auth_manager;
use model_service_api::ModelProviderInfo;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::auth_provider_from_auth_snapshot;
pub(crate) use model_service_api::resolve_provider_auth;

/// Returns the provider-scoped auth manager when this provider uses command-backed auth.
///
/// Providers without custom auth continue using the caller-supplied base manager, when present.
pub(crate) fn auth_manager_for_provider(
    auth_manager: Option<SharedModelProviderAuthManager>,
    provider: &ModelProviderInfo,
) -> Option<SharedModelProviderAuthManager> {
    match provider.auth.clone() {
        Some(config) => {
            model_provider_auth_manager(Some(AuthManager::external_bearer_only(config)))
        }
        None => auth_manager,
    }
}

pub fn auth_provider_from_auth(auth: &CodexAuth) -> model_service_api::SharedAuthProvider {
    auth_provider_from_auth_snapshot(&auth.request_auth_snapshot())
}

#[cfg(test)]
mod tests {
    use model_service_api::WireApi;
    use model_service_api::create_oss_provider_with_base_url;

    use super::*;

    #[test]
    fn unauthenticated_auth_provider_adds_no_headers() {
        let provider =
            create_oss_provider_with_base_url("http://localhost:11434/v1", WireApi::Responses);
        let auth = resolve_provider_auth(/*auth*/ None, &provider).expect("auth should resolve");

        assert!(auth.to_auth_headers().is_empty());
    }
}
