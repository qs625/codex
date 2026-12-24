use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::Weak;

use login::AuthManager;
use login::model_provider_auth_manager;
use model_service_api::ModelProviderInfo;
use model_service_api::SharedModelProviderAuthManager;
pub(crate) use model_service_api::resolve_provider_auth;

/// Process-wide cache of command-auth managers keyed by the serialized auth
/// configuration.
///
/// A provider with `auth` (command-backed bearer) is rebuilt on every turn, and
/// each `ConfiguredModelProvider::new` used to allocate a fresh
/// `AuthManager`. `ModelTransportStateRegistry` keys auth owners by `Arc`
/// identity and never drops them, so fresh managers made `auth_owners` grow
/// linearly with turns. Reusing one manager per distinct auth config keeps the
/// identity stable (and lets the cached bearer token be reused).
///
/// Entries are weak so a config that is no longer used is reclaimed as soon as
/// the registry drops its owner entry.
type CommandAuthManagerCache =
    Mutex<HashMap<String, Weak<dyn model_service_api::ModelProviderAuthManager>>>;

fn command_auth_managers() -> &'static CommandAuthManagerCache {
    static CACHE: OnceLock<CommandAuthManagerCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached_command_auth_manager(
    config: &protocol::config_types::ModelProviderAuthInfo,
) -> SharedModelProviderAuthManager {
    let key = serde_json::to_string(config).unwrap_or_default();
    let mut cache = command_auth_managers()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = cache.get(&key).and_then(Weak::upgrade) {
        return existing;
    }
    // Drop dead entries so distinct, no-longer-used configs do not accumulate.
    cache.retain(|_, weak| weak.strong_count() > 0);
    let manager =
        model_provider_auth_manager(Some(AuthManager::external_bearer_only(config.clone())))
            .unwrap_or_else(|| unreachable!("command auth config always yields an auth manager"));
    cache.insert(key, Arc::downgrade(&manager));
    manager
}

/// Returns the provider-scoped auth manager when this provider uses command-backed auth.
///
/// Providers without custom auth continue using the caller-supplied base manager, when present.
pub(crate) fn auth_manager_for_provider(
    auth_manager: Option<SharedModelProviderAuthManager>,
    provider: &ModelProviderInfo,
) -> Option<SharedModelProviderAuthManager> {
    match provider.auth.as_ref() {
        Some(config) => Some(cached_command_auth_manager(config)),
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
