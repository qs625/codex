use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use codex_auth_types::AuthMode;
use codex_auth_types::RequestAuthSnapshot;
use model_service_api::ModelProvider;
use model_service_api::model_provider_info_to_api_provider;
use sha2::Digest;
use sha2::Sha256;

#[derive(Clone, Eq, Hash, PartialEq)]
struct ProviderTransportBaseIdentity {
    provider_id: String,
    provider_config_fingerprint: [u8; 32],
}

impl ProviderTransportBaseIdentity {
    fn new(provider_id: &str, provider: &dyn ModelProvider, auth_mode: Option<AuthMode>) -> Self {
        Self {
            provider_id: provider_id.to_string(),
            provider_config_fingerprint: provider_config_fingerprint(provider, auth_mode),
        }
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ProviderAuthIdentity {
    auth_kind: String,
    account_id: Option<String>,
    user_id: Option<String>,
    workspace_account: bool,
    fedramp_account: bool,
    agent_runtime_id: Option<String>,
    agent_task_id: Option<String>,
    credential_fingerprint: Option<[u8; 32]>,
}

impl ProviderAuthIdentity {
    fn from_snapshot(auth: &RequestAuthSnapshot) -> Self {
        let auth_mode = auth.auth_mode();
        Self {
            auth_kind: auth_mode.to_string(),
            account_id: auth.account_id().map(str::to_string),
            user_id: auth.chatgpt_user_id().map(str::to_string),
            workspace_account: auth.is_workspace_account(),
            fedramp_account: match auth {
                RequestAuthSnapshot::Bearer(auth) => auth.is_fedramp_account,
                RequestAuthSnapshot::AgentIdentity(auth) => auth.is_fedramp_account,
            },
            agent_runtime_id: match auth {
                RequestAuthSnapshot::AgentIdentity(auth) => Some(auth.agent_runtime_id.clone()),
                RequestAuthSnapshot::Bearer(_) => None,
            },
            agent_task_id: match auth {
                RequestAuthSnapshot::AgentIdentity(auth) => Some(auth.task_id.clone()),
                RequestAuthSnapshot::Bearer(_) => None,
            },
            credential_fingerprint: match auth {
                RequestAuthSnapshot::Bearer(auth) if auth_mode == AuthMode::ApiKey => {
                    auth.token.as_deref().map(fingerprint_bytes)
                }
                RequestAuthSnapshot::AgentIdentity(auth) => {
                    Some(fingerprint_bytes(&auth.private_key_pkcs8_base64))
                }
                _ => None,
            },
        }
    }

    fn bearer(source: &str, credential: Option<&str>) -> Self {
        Self {
            auth_kind: source.to_string(),
            account_id: None,
            user_id: None,
            workspace_account: false,
            fedramp_account: false,
            agent_runtime_id: None,
            agent_task_id: None,
            credential_fingerprint: credential.map(fingerprint_bytes),
        }
    }

    fn unauthenticated() -> Self {
        Self::bearer("unauthenticated", None)
    }
}

fn provider_config_fingerprint(
    provider: &dyn ModelProvider,
    auth_mode: Option<AuthMode>,
) -> [u8; 32] {
    let info = provider.info();
    let api_provider = model_provider_info_to_api_provider(info, auth_mode);
    let mut digest = Sha256::new();
    hash_length_prefixed(api_provider.base_url.as_bytes(), &mut digest);
    hash_sorted_map(api_provider.query_params.as_ref(), &mut digest);
    let mut headers = api_provider
        .headers
        .iter()
        .map(|(name, value)| (name.as_str().as_bytes(), value.as_bytes()))
        .collect::<Vec<_>>();
    headers.sort_unstable();
    for (name, value) in headers {
        hash_length_prefixed(name, &mut digest);
        hash_length_prefixed(value, &mut digest);
    }
    hash_length_prefixed(
        info.env_key.as_deref().unwrap_or_default().as_bytes(),
        &mut digest,
    );
    hash_sorted_map(info.env_http_headers.as_ref(), &mut digest);
    if let Some(auth) = info.auth.as_ref() {
        hash_length_prefixed(auth.command.as_bytes(), &mut digest);
        for arg in &auth.args {
            hash_length_prefixed(arg.as_bytes(), &mut digest);
        }
        digest.update(auth.timeout_ms.get().to_le_bytes());
        digest.update(auth.refresh_interval_ms.to_le_bytes());
        hash_length_prefixed(auth.cwd.as_path().to_string_lossy().as_bytes(), &mut digest);
    }
    hash_length_prefixed(info.wire_api.to_string().as_bytes(), &mut digest);
    digest.update(info.request_max_retries().to_le_bytes());
    digest.update(info.stream_max_retries().to_le_bytes());
    digest.update(info.stream_idle_timeout().as_millis().to_le_bytes());
    digest.update(info.websocket_connect_timeout().as_millis().to_le_bytes());
    digest.update([u8::from(info.requires_openai_auth)]);
    digest.update([u8::from(info.supports_websockets)]);
    digest.finalize().into()
}

fn fingerprint_bytes(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn effective_auth_identity(
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> Option<ProviderAuthIdentity> {
    let info = provider.info();
    if let Some(env_key) = info.env_key.as_deref() {
        let credential = std::env::var(env_key)
            .ok()
            .filter(|value| !value.trim().is_empty());
        return Some(ProviderAuthIdentity::bearer(
            "env_api_key",
            credential.as_deref(),
        ));
    }
    if let Some(token) = info.experimental_bearer_token.as_deref() {
        return Some(ProviderAuthIdentity::bearer(
            "experimental_bearer",
            Some(token),
        ));
    }
    if info.auth.is_some() {
        return Some(ProviderAuthIdentity::bearer("command_bearer", None));
    }

    match (provider.auth_manager().is_some(), auth) {
        (_, Some(auth)) => Some(ProviderAuthIdentity::from_snapshot(auth)),
        (true, None) => None,
        (false, None) => Some(ProviderAuthIdentity::unauthenticated()),
    }
}

fn effective_auth_mode(
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> Option<AuthMode> {
    let info = provider.info();
    if info.env_key.is_some() || info.experimental_bearer_token.is_some() || info.auth.is_some() {
        Some(AuthMode::ApiKey)
    } else {
        auth.map(RequestAuthSnapshot::auth_mode)
    }
}

fn hash_sorted_map(values: Option<&HashMap<String, String>>, digest: &mut Sha256) {
    let mut values = values
        .into_iter()
        .flat_map(HashMap::iter)
        .collect::<Vec<_>>();
    values.sort_unstable();
    digest.update(values.len().to_le_bytes());
    for (key, value) in values {
        hash_length_prefixed(key.as_bytes(), digest);
        hash_length_prefixed(value.as_bytes(), digest);
    }
}

fn hash_length_prefixed(value: &[u8], digest: &mut Sha256) {
    digest.update(value.len().to_le_bytes());
    digest.update(value);
}

const WEBSOCKET_FALLBACK_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct ResponsesTransportState {
    websocket_retry_after: Mutex<Option<Instant>>,
}

impl ResponsesTransportState {
    pub(crate) fn responses_websocket_enabled(&self) -> bool {
        self.responses_websocket_enabled_at(Instant::now())
    }

    pub(crate) fn activate_http_fallback(&self) -> bool {
        self.activate_http_fallback_at(Instant::now())
    }

    fn responses_websocket_enabled_at(&self, now: Instant) -> bool {
        self.websocket_retry_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none_or(|retry_after| retry_after <= now)
    }

    fn activate_http_fallback_at(&self, now: Instant) -> bool {
        let mut retry_after = self
            .websocket_retry_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if retry_after.is_some_and(|deadline| deadline > now) {
            return false;
        }
        *retry_after = Some(now + WEBSOCKET_FALLBACK_COOLDOWN);
        true
    }

    pub(crate) fn mark_websocket_healthy(&self) -> bool {
        self.websocket_retry_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .is_some()
    }
}

/// Runtime-scoped transport health keyed by effective provider configuration and auth identity.
///
/// Entries are intentionally held strongly until the owning runtime is dropped so a fallback
/// cooldown is shared by later clients for the same identity. Rotating ChatGPT and command-backed
/// bearer tokens do not create new identities; effective account, direct API-key, or Agent
/// Identity changes do.
#[derive(Default)]
pub struct ModelTransportStateRegistry {
    states: Mutex<
        HashMap<
            (ProviderTransportBaseIdentity, Option<ProviderAuthIdentity>),
            Arc<ResponsesTransportState>,
        >,
    >,
}

impl std::fmt::Debug for ModelTransportStateRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state_count = self
            .states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        f.debug_struct("ModelTransportStateRegistry")
            .field("state_count", &state_count)
            .finish()
    }
}

impl ModelTransportStateRegistry {
    pub(crate) fn state_for(
        &self,
        provider_id: &str,
        provider: &dyn ModelProvider,
    ) -> Arc<ResponsesTransportState> {
        let auth = provider
            .auth_manager()
            .and_then(|manager| manager.auth_cached());
        self.state_for_auth(provider_id, provider, auth.as_ref())
    }

    pub(crate) fn state_for_auth(
        &self,
        provider_id: &str,
        provider: &dyn ModelProvider,
        auth: Option<&RequestAuthSnapshot>,
    ) -> Arc<ResponsesTransportState> {
        let base_identity = ProviderTransportBaseIdentity::new(
            provider_id,
            provider,
            effective_auth_mode(provider, auth),
        );
        let auth_identity = effective_auth_identity(provider, auth);
        let mut states = self
            .states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let identity = (base_identity.clone(), auth_identity.clone());
        if let Some(state) = states.get(&identity) {
            return Arc::clone(state);
        }

        if auth_identity.is_none() {
            let mut matching_resolved_states = states
                .iter()
                .filter(|((candidate_base, candidate_auth), _)| {
                    candidate_base == &base_identity && candidate_auth.is_some()
                })
                .map(|(_, state)| Arc::clone(state));
            if let Some(state) = matching_resolved_states.next()
                && matching_resolved_states.next().is_none()
            {
                return state;
            }
        }

        // A client can be created before the shared auth manager has populated its cache.
        // Once auth becomes available, migrate that unresolved entry so existing and new clients
        // continue to observe the same transport health.
        if auth_identity.is_some()
            && let Some(state) = states.remove(&(base_identity.clone(), None))
        {
            states.insert(identity, Arc::clone(&state));
            return state;
        }

        let state = Arc::new(ResponsesTransportState::default());
        states.insert(identity, Arc::clone(&state));
        state
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::num::NonZeroU64;
    use std::sync::Barrier;
    use std::sync::Mutex;
    use std::thread;

    use codex_auth_types::AgentIdentityRequestAuthSnapshot;
    use codex_auth_types::BearerRequestAuthSnapshot;
    use model_service_api::ModelProviderAuthFuture;
    use model_service_api::ModelProviderAuthManager;
    use model_service_api::ModelProviderFactory;
    use model_service_api::ModelProviderInfo;
    use model_service_api::ModelProviderUnauthorizedRecovery;
    use model_service_api::ProviderAccountError;
    use model_service_api::SharedModelProviderAuthManager;
    use protocol::account::ProviderAccount;
    use protocol::config_types::ModelProviderAuthInfo;

    use crate::DefaultModelProviderFactory;
    use crate::provider_runtime::create_model_provider;

    use super::*;

    #[derive(Debug, Default)]
    struct TestAuthManager {
        auth: Mutex<Option<RequestAuthSnapshot>>,
    }

    impl TestAuthManager {
        fn set_auth(&self, auth: RequestAuthSnapshot) {
            *self
                .auth
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(auth);
        }

        fn clear_auth(&self) {
            *self
                .auth
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
    }

    impl ModelProviderAuthManager for TestAuthManager {
        fn auth(&self) -> ModelProviderAuthFuture<'_, Option<RequestAuthSnapshot>> {
            Box::pin(async move { self.auth_cached() })
        }

        fn auth_cached(&self) -> Option<RequestAuthSnapshot> {
            self.auth
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }

        fn account(&self) -> Result<Option<ProviderAccount>, ProviderAccountError> {
            Ok(None)
        }

        fn codex_api_key_env_enabled(&self) -> bool {
            false
        }

        fn unauthorized_recovery(&self) -> Option<Box<dyn ModelProviderUnauthorizedRecovery>> {
            None
        }
    }

    fn websocket_provider(base_url: &str) -> model_service_api::SharedModelProvider {
        create_model_provider(websocket_provider_info(base_url), None)
    }

    #[test]
    fn same_transport_identity_shares_fallback_state() {
        let registry = ModelTransportStateRegistry::default();
        let provider_a = websocket_provider("https://example.test/v1");
        let provider_b = websocket_provider("https://example.test/v1");

        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let state_b = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.responses_websocket_enabled());
        assert!(state_b.responses_websocket_enabled());
        assert!(state_a.activate_http_fallback());
        assert!(!state_b.responses_websocket_enabled());
    }

    #[test]
    fn fallback_cooldown_reenables_websocket_and_success_clears_state() {
        let state = ResponsesTransportState::default();
        let now = Instant::now();

        assert!(state.activate_http_fallback_at(now));
        assert!(!state.responses_websocket_enabled_at(now));
        assert!(state.responses_websocket_enabled_at(now + WEBSOCKET_FALLBACK_COOLDOWN));
        assert!(state.mark_websocket_healthy());
        assert!(state.responses_websocket_enabled_at(now));
    }

    #[test]
    fn provider_config_fingerprint_is_stable_across_map_insertion_order() {
        let mut provider_a =
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string()));
        provider_a.query_params = Some(HashMap::from([
            ("alpha".to_string(), "one".to_string()),
            ("beta".to_string(), "two".to_string()),
        ]));
        let mut provider_b = provider_a.clone();
        provider_b.query_params = Some(HashMap::from([
            ("beta".to_string(), "two".to_string()),
            ("alpha".to_string(), "one".to_string()),
        ]));
        let provider_a = create_model_provider(provider_a, None);
        let provider_b = create_model_provider(provider_b, None);

        assert_eq!(
            provider_config_fingerprint(provider_a.as_ref(), None),
            provider_config_fingerprint(provider_b.as_ref(), None)
        );
    }

    #[test]
    fn resolved_auth_migrates_unresolved_transport_state() {
        let registry = ModelTransportStateRegistry::default();
        let auth_manager = Arc::new(TestAuthManager::default());
        let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
        let provider_info = websocket_provider_info("https://example.test/v1");
        let provider_before_auth = DefaultModelProviderFactory
            .create_model_provider(provider_info.clone(), Some(shared_auth_manager.clone()));
        let unresolved = registry.state_for("provider-a", provider_before_auth.as_ref());
        assert!(unresolved.activate_http_fallback());

        auth_manager.set_auth(RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("rotating-token".to_string()),
            account_id: Some("account-a".to_string()),
            chatgpt_user_id: Some("user-a".to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        }));
        let provider_after_auth = DefaultModelProviderFactory
            .create_model_provider(provider_info, Some(shared_auth_manager));
        let resolved = registry.state_for("provider-a", provider_after_auth.as_ref());

        assert!(Arc::ptr_eq(&unresolved, &resolved));
        assert!(!resolved.responses_websocket_enabled());
    }

    #[test]
    fn api_key_credentials_have_isolated_transport_state() {
        let registry = ModelTransportStateRegistry::default();
        let provider_info = websocket_provider_info("https://example.test/v1");
        let auth_a = api_key_auth_manager("key-a");
        let auth_b = api_key_auth_manager("key-b");
        let provider_a =
            DefaultModelProviderFactory.create_model_provider(provider_info.clone(), Some(auth_a));
        let provider_b =
            DefaultModelProviderFactory.create_model_provider(provider_info, Some(auth_b));
        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let state_b = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.activate_http_fallback());
        assert!(state_b.responses_websocket_enabled());
    }

    #[test]
    fn agent_identity_task_and_fedramp_scope_are_isolated() {
        let registry = ModelTransportStateRegistry::default();
        let provider_info = websocket_provider_info("https://example.test/v1");
        let auth_a = static_auth_manager(RequestAuthSnapshot::AgentIdentity(
            AgentIdentityRequestAuthSnapshot {
                agent_runtime_id: "runtime-a".to_string(),
                private_key_pkcs8_base64: "private-key-a".to_string(),
                task_id: "task-a".to_string(),
                account_id: "account-a".to_string(),
                chatgpt_user_id: "user-a".to_string(),
                is_workspace_account: true,
                is_fedramp_account: false,
            },
        ));
        let auth_b = static_auth_manager(RequestAuthSnapshot::AgentIdentity(
            AgentIdentityRequestAuthSnapshot {
                agent_runtime_id: "runtime-a".to_string(),
                private_key_pkcs8_base64: "private-key-a".to_string(),
                task_id: "task-b".to_string(),
                account_id: "account-a".to_string(),
                chatgpt_user_id: "user-a".to_string(),
                is_workspace_account: true,
                is_fedramp_account: true,
            },
        ));
        let provider_a =
            DefaultModelProviderFactory.create_model_provider(provider_info.clone(), Some(auth_a));
        let provider_b =
            DefaultModelProviderFactory.create_model_provider(provider_info, Some(auth_b));
        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let state_b = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.activate_http_fallback());
        assert!(state_b.responses_websocket_enabled());
    }

    #[test]
    fn temporarily_unresolved_auth_reuses_the_only_resolved_identity() {
        let registry = ModelTransportStateRegistry::default();
        let auth_manager = Arc::new(TestAuthManager::default());
        auth_manager.set_auth(RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("rotating-token".to_string()),
            account_id: Some("account-a".to_string()),
            chatgpt_user_id: Some("user-a".to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        }));
        let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
        let provider_info = websocket_provider_info("https://example.test/v1");
        let resolved_provider = DefaultModelProviderFactory
            .create_model_provider(provider_info.clone(), Some(shared_auth_manager.clone()));
        let resolved = registry.state_for("provider-a", resolved_provider.as_ref());
        assert!(resolved.activate_http_fallback());

        auth_manager.clear_auth();
        let unresolved_provider = DefaultModelProviderFactory
            .create_model_provider(provider_info, Some(shared_auth_manager));
        let unresolved = registry.state_for("provider-a", unresolved_provider.as_ref());

        assert!(Arc::ptr_eq(&resolved, &unresolved));
        assert!(!unresolved.responses_websocket_enabled());
    }

    #[test]
    fn concurrent_fallback_activation_has_one_owner() {
        let state = Arc::new(ResponsesTransportState::default());
        let barrier = Arc::new(Barrier::new(3));
        let handles = (0..2)
            .map(|_| {
                let state = Arc::clone(&state);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    state.activate_http_fallback()
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();

        let activations = handles
            .into_iter()
            .map(|handle| handle.join().expect("activation thread should finish"))
            .filter(|activated| *activated)
            .count();

        assert_eq!(activations, 1);
        assert!(!state.responses_websocket_enabled());
    }

    #[test]
    fn provider_and_endpoint_identities_are_isolated() {
        let registry = ModelTransportStateRegistry::default();
        let provider_a = websocket_provider("https://a.example.test/v1");
        let provider_b = websocket_provider("https://b.example.test/v1");

        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let other_provider = registry.state_for("provider-b", provider_a.as_ref());
        let other_endpoint = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.activate_http_fallback());
        assert!(other_provider.responses_websocket_enabled());
        assert!(other_endpoint.responses_websocket_enabled());
    }

    #[test]
    fn inactive_fallback_state_survives_other_identity_access() {
        let registry = ModelTransportStateRegistry::default();
        let provider_a = websocket_provider("https://a.example.test/v1");
        let provider_b = websocket_provider("https://b.example.test/v1");
        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        assert!(state_a.activate_http_fallback());
        drop(state_a);

        let _other_endpoint = registry.state_for("provider-a", provider_b.as_ref());
        let restored_a = registry.state_for("provider-a", provider_a.as_ref());

        assert!(!restored_a.responses_websocket_enabled());
    }

    #[test]
    fn retry_configuration_is_part_of_transport_identity() {
        let registry = ModelTransportStateRegistry::default();
        let mut provider_a = websocket_provider_info("https://example.test/v1");
        provider_a.stream_max_retries = Some(0);
        let mut provider_b = provider_a.clone();
        provider_b.stream_max_retries = Some(5);
        let provider_a = create_model_provider(provider_a, None);
        let provider_b = create_model_provider(provider_b, None);
        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let state_b = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.activate_http_fallback());
        assert!(state_b.responses_websocket_enabled());
    }

    #[test]
    fn account_switch_rebinds_and_preserves_each_identity() {
        let registry = ModelTransportStateRegistry::default();
        let auth_manager = Arc::new(TestAuthManager::default());
        let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
        let provider_info = websocket_provider_info("https://example.test/v1");
        let provider = DefaultModelProviderFactory
            .create_model_provider(provider_info, Some(shared_auth_manager));

        auth_manager.set_auth(chatgpt_auth("account-a", "user-a", false));
        let state_a = registry.state_for("provider-a", provider.as_ref());
        assert!(state_a.activate_http_fallback());

        auth_manager.set_auth(chatgpt_auth("account-b", "user-b", true));
        let state_b = registry.state_for("provider-a", provider.as_ref());
        assert!(state_b.responses_websocket_enabled());
        assert!(!Arc::ptr_eq(&state_a, &state_b));

        auth_manager.set_auth(chatgpt_auth("account-a", "user-a", false));
        let restored_a = registry.state_for("provider-a", provider.as_ref());
        assert!(Arc::ptr_eq(&state_a, &restored_a));
        assert!(!restored_a.responses_websocket_enabled());
    }

    #[test]
    fn command_auth_token_rotation_reuses_transport_state() {
        let registry = ModelTransportStateRegistry::default();
        let auth_manager = Arc::new(TestAuthManager::default());
        auth_manager.set_auth(api_key_auth("short-lived-token-a"));
        let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
        let mut provider_info = websocket_provider_info("https://example.test/v1");
        provider_info.auth = Some(ModelProviderAuthInfo {
            command: "print-token".to_string(),
            args: vec!["--format=bearer".to_string()],
            timeout_ms: NonZeroU64::new(5_000).expect("timeout should be non-zero"),
            refresh_interval_ms: 300_000,
            cwd: std::env::current_dir()
                .expect("current dir should be available")
                .try_into()
                .expect("current dir should be absolute"),
        });
        let provider = DefaultModelProviderFactory
            .create_model_provider(provider_info, Some(shared_auth_manager));

        let initial = registry.state_for("provider-a", provider.as_ref());
        assert!(initial.activate_http_fallback());

        auth_manager.set_auth(api_key_auth("short-lived-token-b"));
        let refreshed = registry.state_for("provider-a", provider.as_ref());

        assert!(Arc::ptr_eq(&initial, &refreshed));
        assert!(!refreshed.responses_websocket_enabled());
        assert_eq!(
            registry
                .states
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len(),
            1
        );
    }

    #[test]
    fn command_auth_configurations_have_isolated_transport_state() {
        let registry = ModelTransportStateRegistry::default();
        let mut provider_a = websocket_provider_info("https://example.test/v1");
        provider_a.auth = Some(command_auth_info("tenant-a"));
        let mut provider_b = provider_a.clone();
        provider_b.auth = Some(command_auth_info("tenant-b"));
        let provider_a = create_model_provider(provider_a, None);
        let provider_b = create_model_provider(provider_b, None);

        let state_a = registry.state_for("provider-a", provider_a.as_ref());
        let state_b = registry.state_for("provider-a", provider_b.as_ref());

        assert!(state_a.activate_http_fallback());
        assert!(state_b.responses_websocket_enabled());
    }

    #[test]
    fn new_registry_restores_websocket_health() {
        let provider = websocket_provider("https://example.test/v1");
        let old_registry = ModelTransportStateRegistry::default();
        let old_state = old_registry.state_for("provider-a", provider.as_ref());
        assert!(old_state.activate_http_fallback());

        let new_registry = ModelTransportStateRegistry::default();
        let new_state = new_registry.state_for("provider-a", provider.as_ref());

        assert!(new_state.responses_websocket_enabled());
    }

    fn websocket_provider_info(base_url: &str) -> ModelProviderInfo {
        let mut provider = ModelProviderInfo::create_openai_provider(Some(base_url.to_string()));
        provider.supports_websockets = true;
        provider
    }

    fn api_key_auth_manager(token: &str) -> SharedModelProviderAuthManager {
        static_auth_manager(api_key_auth(token))
    }

    fn api_key_auth(token: &str) -> RequestAuthSnapshot {
        RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::ApiKey,
            token: Some(token.to_string()),
            account_id: None,
            chatgpt_user_id: None,
            is_workspace_account: false,
            is_fedramp_account: false,
        })
    }

    fn command_auth_info(tenant: &str) -> ModelProviderAuthInfo {
        ModelProviderAuthInfo {
            command: "print-token".to_string(),
            args: vec![format!("--tenant={tenant}")],
            timeout_ms: NonZeroU64::new(5_000).expect("timeout should be non-zero"),
            refresh_interval_ms: 300_000,
            cwd: std::env::current_dir()
                .expect("current dir should be available")
                .try_into()
                .expect("current dir should be absolute"),
        }
    }

    fn static_auth_manager(auth: RequestAuthSnapshot) -> SharedModelProviderAuthManager {
        let manager = Arc::new(TestAuthManager::default());
        manager.set_auth(auth);
        manager
    }

    fn chatgpt_auth(
        account_id: &str,
        user_id: &str,
        is_fedramp_account: bool,
    ) -> RequestAuthSnapshot {
        RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("rotating-token".to_string()),
            account_id: Some(account_id.to_string()),
            chatgpt_user_id: Some(user_id.to_string()),
            is_workspace_account: true,
            is_fedramp_account,
        })
    }
}
