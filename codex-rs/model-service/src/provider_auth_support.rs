use login::AuthManager;
use login::model_provider_auth_manager;
use model_service_api::ModelProviderInfo;
use model_service_api::SharedModelProviderAuthManager;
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

#[cfg(test)]
mod tests {
    use model_service_api::WireApi;

    use super::*;

    #[test]
    fn unauthenticated_auth_provider_adds_no_headers() {
        let provider = ModelProviderInfo {
            name: "Local".into(),
            base_url: Some("http://localhost:11434/v1".into()),
            wire_api: WireApi::Responses,
            ..ModelProviderInfo::default()
        };
        let auth = resolve_provider_auth(/*auth*/ None, &provider).expect("auth should resolve");

        assert!(auth.to_auth_headers().is_empty());
    }
}
