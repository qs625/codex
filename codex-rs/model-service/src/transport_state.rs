use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use auth_types::AuthMode;
use auth_types::RequestAuthSnapshot;
use model_service_api::ModelProvider;
use sha2::Digest;
use sha2::Sha256;

const DEFAULT_RESPONSES_WEBSOCKET_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Clone, Eq, Hash, PartialEq)]
pub(crate) struct ProviderTransportIdentity {
    base: ProviderTransportBaseIdentity,
    auth_identity: Option<ProviderAuthIdentity>,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ProviderTransportBaseIdentity {
    provider_id: String,
    provider_config_fingerprint: [u8; 32],
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ProviderAuthIdentity {
    auth_kind: String,
    account_id: Option<String>,
    user_id: Option<String>,
    workspace_account: bool,
    fedramp_account: bool,
}

impl ProviderAuthIdentity {
    fn from_snapshot(auth: &RequestAuthSnapshot) -> Self {
        match auth {
            RequestAuthSnapshot::Bearer(auth) => Self {
                auth_kind: auth.auth_mode.to_string(),
                account_id: auth.account_id.clone(),
                user_id: auth.chatgpt_user_id.clone(),
                workspace_account: auth.is_workspace_account,
                fedramp_account: auth.is_fedramp_account,
            },
            RequestAuthSnapshot::AgentIdentity(auth) => Self {
                auth_kind: AuthMode::AgentIdentity.to_string(),
                account_id: Some(auth.account_id.clone()),
                user_id: Some(auth.chatgpt_user_id.clone()),
                workspace_account: auth.is_workspace_account,
                fedramp_account: auth.is_fedramp_account,
            },
        }
    }

    fn configured(source: &str) -> Self {
        Self {
            auth_kind: source.to_string(),
            account_id: None,
            user_id: None,
            workspace_account: false,
            fedramp_account: false,
        }
    }
}

fn effective_auth_identity(
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> Option<ProviderAuthIdentity> {
    let info = provider.info();
    if info.env_key.is_some() {
        return Some(ProviderAuthIdentity::configured("env_api_key"));
    }
    if info.experimental_bearer_token.is_some() {
        return Some(ProviderAuthIdentity::configured("experimental_bearer"));
    }
    if info.auth.is_some() {
        return Some(ProviderAuthIdentity::configured("command_bearer"));
    }
    match (provider.auth_manager().is_some(), auth) {
        (_, Some(auth)) => Some(ProviderAuthIdentity::from_snapshot(auth)),
        (true, None) => None,
        (false, None) => Some(ProviderAuthIdentity::configured("unauthenticated")),
    }
}

pub(crate) fn transport_identity(
    provider_id: &str,
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> ProviderTransportIdentity {
    ProviderTransportIdentity {
        base: ProviderTransportBaseIdentity {
            provider_id: provider_id.to_string(),
            provider_config_fingerprint: provider_config_fingerprint(provider, auth),
        },
        auth_identity: effective_auth_identity(provider, auth),
    }
}

fn provider_config_fingerprint(
    provider: &dyn ModelProvider,
    _auth: Option<&RequestAuthSnapshot>,
) -> [u8; 32] {
    let info = provider.info();
    let mut digest = Sha256::new();
    hash_length_prefixed(
        info.base_url.as_deref().unwrap_or("<default>").as_bytes(),
        &mut digest,
    );
    hash_sorted_map(info.query_params.as_ref(), &mut digest);
    hash_sorted_map(info.http_headers.as_ref(), &mut digest);
    hash_sorted_config_map(info.env_http_headers.as_ref(), &mut digest);
    hash_length_prefixed(
        info.env_key.as_deref().unwrap_or_default().as_bytes(),
        &mut digest,
    );
    hash_length_prefixed(info.wire_api.to_string().as_bytes(), &mut digest);
    digest.update([u8::from(info.supports_websockets)]);
    digest.finalize().into()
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
        if !is_credential_key(key) {
            hash_length_prefixed(value.as_bytes(), digest);
        }
    }
}

fn hash_sorted_config_map(values: Option<&HashMap<String, String>>, digest: &mut Sha256) {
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

fn is_credential_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase();
    normalized == "ak"
        || normalized.contains("authorization")
        || normalized.contains("api-key")
        || normalized.contains("api_key")
        || normalized.contains("token")
        || normalized.contains("secret")
}

fn hash_length_prefixed(value: &[u8], digest: &mut Sha256) {
    digest.update(value.len().to_le_bytes());
    digest.update(value);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResponsesTransportAdmission {
    WebSocket,
    WebSocketProbe { lease: u64 },
    Http,
}

#[derive(Debug)]
enum ResponsesTransportHealth {
    Closed,
    Cooldown { until: Instant },
    HalfOpen { probe_lease: u64 },
}

#[derive(Debug)]
pub(crate) struct ResponsesTransportState {
    cooldown: Duration,
    inner: Mutex<ResponsesTransportStateInner>,
}

#[derive(Debug)]
struct ResponsesTransportStateInner {
    health: ResponsesTransportHealth,
    next_probe_lease: u64,
}

impl Default for ResponsesTransportState {
    fn default() -> Self {
        Self::with_cooldown(DEFAULT_RESPONSES_WEBSOCKET_COOLDOWN)
    }
}

impl ResponsesTransportState {
    pub(crate) fn with_cooldown(cooldown: Duration) -> Self {
        Self {
            cooldown,
            inner: Mutex::new(ResponsesTransportStateInner {
                health: ResponsesTransportHealth::Closed,
                next_probe_lease: 1,
            }),
        }
    }

    pub(crate) fn admit_request(&self) -> ResponsesTransportAdmission {
        self.admit_request_at(Instant::now())
    }

    fn admit_request_at(&self, now: Instant) -> ResponsesTransportAdmission {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match inner.health {
            ResponsesTransportHealth::Closed => ResponsesTransportAdmission::WebSocket,
            ResponsesTransportHealth::Cooldown { until } if now < until => {
                ResponsesTransportAdmission::Http
            }
            ResponsesTransportHealth::Cooldown { .. } => {
                let lease = inner.next_probe_lease;
                inner.next_probe_lease = inner.next_probe_lease.wrapping_add(1).max(1);
                inner.health = ResponsesTransportHealth::HalfOpen { probe_lease: lease };
                ResponsesTransportAdmission::WebSocketProbe { lease }
            }
            ResponsesTransportHealth::HalfOpen { .. } => ResponsesTransportAdmission::Http,
        }
    }

    pub(crate) fn mark_websocket_unhealthy(&self) {
        self.mark_websocket_unhealthy_at(Instant::now());
    }

    fn mark_websocket_unhealthy_at(&self, now: Instant) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.health = ResponsesTransportHealth::Cooldown {
            until: now + self.cooldown,
        };
    }

    pub(crate) fn mark_probe_healthy(&self, lease: u64) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(
            inner.health,
            ResponsesTransportHealth::HalfOpen { probe_lease } if probe_lease == lease
        ) {
            inner.health = ResponsesTransportHealth::Closed;
            return true;
        }
        false
    }

    pub(crate) fn mark_probe_unhealthy(&self, lease: u64) -> bool {
        self.mark_probe_unhealthy_at(lease, Instant::now())
    }

    fn mark_probe_unhealthy_at(&self, lease: u64, now: Instant) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(
            inner.health,
            ResponsesTransportHealth::HalfOpen { probe_lease } if probe_lease == lease
        ) {
            inner.health = ResponsesTransportHealth::Cooldown {
                until: now + self.cooldown,
            };
            return true;
        }
        false
    }

    pub(crate) fn websocket_prewarm_allowed(&self) -> bool {
        matches!(
            self.inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .health,
            ResponsesTransportHealth::Closed
        )
    }
}

/// Runtime-scoped admission state keyed by effective provider and auth identity.
#[derive(Default)]
pub struct ModelTransportStateRegistry {
    inner: Mutex<ModelTransportStateRegistryInner>,
}

#[derive(Default)]
struct ModelTransportStateRegistryInner {
    states: HashMap<ProviderTransportIdentity, Arc<ResponsesTransportState>>,
    unresolved_states: HashMap<(ProviderTransportBaseIdentity, u64), Arc<ResponsesTransportState>>,
    resolved_by_owner: HashMap<(ProviderTransportBaseIdentity, u64), ProviderAuthIdentity>,
    auth_owners: Vec<AuthOwnerEntry>,
    next_auth_owner_id: u64,
}

struct AuthOwnerEntry {
    id: u64,
    manager: model_service_api::SharedModelProviderAuthManager,
}

#[derive(Clone)]
pub(crate) struct ResponsesTransportBinding {
    pub(crate) identity: ProviderTransportIdentity,
    pub(crate) state: Arc<ResponsesTransportState>,
    pub(crate) auth_owner_id: Option<u64>,
}

impl ResponsesTransportBinding {
    pub(crate) fn is_same_identity_or_owner_upgrade(&self, refreshed: &Self) -> bool {
        self.identity == refreshed.identity
            || (self.identity.auth_identity.is_none()
                && refreshed.identity.auth_identity.is_some()
                && self.auth_owner_id.is_some()
                && self.auth_owner_id == refreshed.auth_owner_id
                && Arc::ptr_eq(&self.state, &refreshed.state))
    }
}

impl std::fmt::Debug for ModelTransportStateRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f.debug_struct("ModelTransportStateRegistry")
            .field("state_count", &inner.states.len())
            .field("unresolved_state_count", &inner.unresolved_states.len())
            .field("auth_owner_count", &inner.auth_owners.len())
            .finish()
    }
}

impl ModelTransportStateRegistry {
    pub(crate) fn binding_for_auth(
        &self,
        provider_id: &str,
        provider: &dyn ModelProvider,
        auth: Option<&RequestAuthSnapshot>,
    ) -> ResponsesTransportBinding {
        let identity = transport_identity(provider_id, provider, auth);
        let auth_manager = provider.auth_manager();
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let auth_owner_id = auth_manager
            .as_ref()
            .map(|manager| auth_owner_id(&mut inner, manager));

        if let Some(auth_identity) = identity.auth_identity.as_ref() {
            if let Some(state) = inner.states.get(&identity).cloned() {
                if let Some(auth_owner_id) = auth_owner_id {
                    inner.resolved_by_owner.insert(
                        (identity.base.clone(), auth_owner_id),
                        auth_identity.clone(),
                    );
                }
                return ResponsesTransportBinding {
                    identity,
                    state,
                    auth_owner_id,
                };
            }

            let state = auth_owner_id
                .and_then(|owner_id| {
                    inner
                        .unresolved_states
                        .remove(&(identity.base.clone(), owner_id))
                })
                .unwrap_or_else(|| Arc::new(ResponsesTransportState::default()));
            inner.states.insert(identity.clone(), Arc::clone(&state));
            if let Some(auth_owner_id) = auth_owner_id {
                inner.resolved_by_owner.insert(
                    (identity.base.clone(), auth_owner_id),
                    auth_identity.clone(),
                );
            }
            return ResponsesTransportBinding {
                identity,
                state,
                auth_owner_id,
            };
        }

        let auth_owner_id =
            auth_owner_id.expect("an unresolved auth snapshot must have an auth manager");
        let owner_key = (identity.base.clone(), auth_owner_id);
        if let Some(resolved_auth) = inner.resolved_by_owner.get(&owner_key).cloned() {
            let resolved_identity = ProviderTransportIdentity {
                base: identity.base.clone(),
                auth_identity: Some(resolved_auth),
            };
            if let Some(state) = inner.states.get(&resolved_identity) {
                return ResponsesTransportBinding {
                    identity: resolved_identity,
                    state: Arc::clone(state),
                    auth_owner_id: Some(auth_owner_id),
                };
            }
        }
        let state = Arc::clone(
            inner
                .unresolved_states
                .entry(owner_key)
                .or_insert_with(|| Arc::new(ResponsesTransportState::default())),
        );
        ResponsesTransportBinding {
            identity,
            state,
            auth_owner_id: Some(auth_owner_id),
        }
    }
}

fn auth_owner_id(
    inner: &mut ModelTransportStateRegistryInner,
    manager: &model_service_api::SharedModelProviderAuthManager,
) -> u64 {
    if let Some(owner) = inner
        .auth_owners
        .iter()
        .find(|owner| Arc::ptr_eq(&owner.manager, manager))
    {
        return owner.id;
    }
    let id = inner.next_auth_owner_id.wrapping_add(1).max(1);
    inner.next_auth_owner_id = id;
    inner.auth_owners.push(AuthOwnerEntry {
        id,
        manager: Arc::clone(manager),
    });
    id
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::sync::Mutex;
    use std::thread;

    use auth_types::AgentIdentityRequestAuthSnapshot;
    use auth_types::BearerRequestAuthSnapshot;
    use model_service_api::ModelProviderAuthFuture;
    use model_service_api::ModelProviderAuthManager;
    use model_service_api::ModelProviderFactory;
    use model_service_api::ModelProviderInfo;
    use model_service_api::ModelProviderUnauthorizedRecovery;
    use model_service_api::ProviderAccountError;
    use model_service_api::SharedModelProviderAuthManager;
    use protocol::account::ProviderAccount;

    use crate::DefaultModelProviderFactory;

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

    fn provider_with_auth(
        base_url: &str,
        auth_manager: SharedModelProviderAuthManager,
    ) -> model_service_api::SharedModelProvider {
        let mut info = ModelProviderInfo::create_openai_provider(Some(base_url.to_string()));
        info.supports_websockets = true;
        DefaultModelProviderFactory.create_model_provider(info, Some(auth_manager))
    }

    fn chatgpt_auth(account: &str, user: &str, token: &str) -> RequestAuthSnapshot {
        RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some(token.to_string()),
            account_id: Some(account.to_string()),
            chatgpt_user_id: Some(user.to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        })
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

    #[test]
    fn cooldown_then_single_probe_admission() {
        let state = Arc::new(ResponsesTransportState::with_cooldown(Duration::from_secs(
            60,
        )));
        let now = Instant::now();
        state.mark_websocket_unhealthy_at(now);

        assert_eq!(
            state.admit_request_at(now + Duration::from_secs(59)),
            ResponsesTransportAdmission::Http
        );

        let request_count = 10;
        let barrier = Arc::new(Barrier::new(request_count + 1));
        #[expect(
            clippy::needless_collect,
            reason = "handles must be collected so all threads are spawned before the barrier releases"
        )]
        let handles = (0..request_count)
            .map(|_| {
                let state = Arc::clone(&state);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    state.admit_request_at(now + Duration::from_secs(60))
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        let admissions = handles
            .into_iter()
            .map(|handle| handle.join().expect("admission thread should finish"))
            .collect::<Vec<_>>();

        assert_eq!(
            admissions
                .iter()
                .filter(|admission| {
                    matches!(
                        admission,
                        ResponsesTransportAdmission::WebSocketProbe { .. }
                    )
                })
                .count(),
            1
        );
        assert_eq!(
            admissions
                .iter()
                .filter(|admission| matches!(admission, ResponsesTransportAdmission::Http))
                .count(),
            request_count - 1
        );
    }

    #[test]
    fn successful_probe_closes_recovery_state() {
        let state = ResponsesTransportState::with_cooldown(Duration::from_secs(1));
        let now = Instant::now();
        state.mark_websocket_unhealthy_at(now);
        let ResponsesTransportAdmission::WebSocketProbe { lease } =
            state.admit_request_at(now + Duration::from_secs(1))
        else {
            panic!("request should own the probe");
        };

        assert!(state.mark_probe_healthy(lease));
        assert_eq!(
            state.admit_request_at(now + Duration::from_secs(1)),
            ResponsesTransportAdmission::WebSocket
        );
    }

    #[test]
    fn failed_probe_restarts_cooldown() {
        let state = ResponsesTransportState::with_cooldown(Duration::from_secs(10));
        let now = Instant::now();
        state.mark_websocket_unhealthy_at(now);
        assert!(matches!(
            state.admit_request_at(now + Duration::from_secs(10)),
            ResponsesTransportAdmission::WebSocketProbe { .. }
        ));

        state.mark_websocket_unhealthy_at(now + Duration::from_secs(11));

        assert_eq!(
            state.admit_request_at(now + Duration::from_secs(20)),
            ResponsesTransportAdmission::Http
        );
    }

    #[test]
    fn stale_probe_failure_does_not_clobber_newer_half_open_probe() {
        let state = ResponsesTransportState::with_cooldown(Duration::ZERO);
        let first_failure = Instant::now();
        state.mark_websocket_unhealthy_at(first_failure);
        let ResponsesTransportAdmission::WebSocketProbe { lease: stale_lease } =
            state.admit_request_at(first_failure)
        else {
            panic!("first cooldown expiry should admit a probe");
        };

        let later_failure = first_failure + Duration::from_secs(1);
        state.mark_websocket_unhealthy_at(later_failure);
        let ResponsesTransportAdmission::WebSocketProbe {
            lease: current_lease,
        } = state.admit_request_at(later_failure)
        else {
            panic!("second cooldown expiry should admit a newer probe");
        };

        assert!(!state.mark_probe_unhealthy_at(stale_lease, later_failure));
        assert!(state.mark_probe_healthy(current_lease));
        assert_eq!(
            state.admit_request_at(later_failure),
            ResponsesTransportAdmission::WebSocket
        );
    }

    #[test]
    fn rotating_token_and_agent_material_keep_the_same_account_state() {
        let registry = ModelTransportStateRegistry::default();
        let manager = Arc::new(TestAuthManager::default());
        let shared: SharedModelProviderAuthManager = manager;
        let provider = provider_with_auth("https://example.test/v1", shared);

        let first_auth = chatgpt_auth("account-a", "user-a", "token-a");
        let first = registry.binding_for_auth("provider-a", provider.as_ref(), Some(&first_auth));
        first.state.mark_websocket_unhealthy();
        let refreshed_auth = chatgpt_auth("account-a", "user-a", "token-b");
        let refreshed =
            registry.binding_for_auth("provider-a", provider.as_ref(), Some(&refreshed_auth));
        assert!(Arc::ptr_eq(&first.state, &refreshed.state));

        let agent_a = RequestAuthSnapshot::AgentIdentity(AgentIdentityRequestAuthSnapshot {
            agent_runtime_id: "runtime-a".to_string(),
            private_key_pkcs8_base64: "key-a".to_string(),
            task_id: "task-a".to_string(),
            account_id: "account-b".to_string(),
            chatgpt_user_id: "user-b".to_string(),
            is_workspace_account: true,
            is_fedramp_account: false,
        });
        let agent_b = RequestAuthSnapshot::AgentIdentity(AgentIdentityRequestAuthSnapshot {
            agent_runtime_id: "runtime-b".to_string(),
            private_key_pkcs8_base64: "key-b".to_string(),
            task_id: "task-b".to_string(),
            account_id: "account-b".to_string(),
            chatgpt_user_id: "user-b".to_string(),
            is_workspace_account: true,
            is_fedramp_account: false,
        });
        let agent_first =
            registry.binding_for_auth("provider-a", provider.as_ref(), Some(&agent_a));
        let agent_rotated =
            registry.binding_for_auth("provider-a", provider.as_ref(), Some(&agent_b));
        assert!(Arc::ptr_eq(&agent_first.state, &agent_rotated.state));
    }

    #[test]
    fn different_accounts_are_isolated_but_same_account_wrappers_share_state() {
        let registry = ModelTransportStateRegistry::default();
        let manager_a = Arc::new(TestAuthManager::default());
        let manager_b = Arc::new(TestAuthManager::default());
        let shared_a: SharedModelProviderAuthManager = manager_a;
        let shared_b: SharedModelProviderAuthManager = manager_b;
        let provider_a = provider_with_auth("https://example.test/v1", shared_a);
        let provider_b = provider_with_auth("https://example.test/v1", shared_b);
        let account_a = chatgpt_auth("account-a", "user-a", "token-a");
        let account_b = chatgpt_auth("account-b", "user-b", "token-b");
        let state_a =
            registry.binding_for_auth("provider-a", provider_a.as_ref(), Some(&account_a));
        let other_account =
            registry.binding_for_auth("provider-a", provider_a.as_ref(), Some(&account_b));
        let same_account_other_owner =
            registry.binding_for_auth("provider-a", provider_b.as_ref(), Some(&account_a));

        assert!(!Arc::ptr_eq(&state_a.state, &other_account.state));
        assert!(Arc::ptr_eq(&state_a.state, &same_account_other_owner.state));
    }

    #[test]
    fn accountless_api_key_wrappers_share_provider_fault_domain() {
        let registry = ModelTransportStateRegistry::default();
        let manager_a = Arc::new(TestAuthManager::default());
        let manager_b = Arc::new(TestAuthManager::default());
        let shared_a: SharedModelProviderAuthManager = manager_a;
        let shared_b: SharedModelProviderAuthManager = manager_b;
        let provider_a = provider_with_auth("https://example.test/v1", shared_a);
        let provider_b = provider_with_auth("https://example.test/v1", shared_b);

        let first = registry.binding_for_auth(
            "provider-a",
            provider_a.as_ref(),
            Some(&api_key_auth("key-a")),
        );
        let second = registry.binding_for_auth(
            "provider-a",
            provider_b.as_ref(),
            Some(&api_key_auth("key-b")),
        );

        assert!(Arc::ptr_eq(&first.state, &second.state));
    }

    #[test]
    fn rotating_model_option_ak_does_not_change_transport_fault_domain() {
        let registry = ModelTransportStateRegistry::default();
        let manager_a = Arc::new(TestAuthManager::default());
        let manager_b = Arc::new(TestAuthManager::default());
        let shared_a: SharedModelProviderAuthManager = manager_a;
        let shared_b: SharedModelProviderAuthManager = manager_b;
        let mut provider_a_info =
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string()));
        provider_a_info.supports_websockets = true;
        provider_a_info.query_params =
            Some(HashMap::from([("ak".to_string(), "key-a".to_string())]));
        let mut provider_b_info = provider_a_info.clone();
        provider_b_info.query_params =
            Some(HashMap::from([("ak".to_string(), "key-b".to_string())]));
        let provider_a =
            DefaultModelProviderFactory.create_model_provider(provider_a_info, Some(shared_a));
        let provider_b =
            DefaultModelProviderFactory.create_model_provider(provider_b_info, Some(shared_b));
        let auth_a = api_key_auth("key-a");
        let auth_b = api_key_auth("key-b");

        let first = registry.binding_for_auth("provider-a", provider_a.as_ref(), Some(&auth_a));
        let second = registry.binding_for_auth("provider-a", provider_b.as_ref(), Some(&auth_b));

        assert!(first.identity == second.identity);
        assert!(Arc::ptr_eq(&first.state, &second.state));
    }

    #[test]
    fn same_account_wrappers_share_one_half_open_probe() {
        let registry = ModelTransportStateRegistry::default();
        let manager_a = Arc::new(TestAuthManager::default());
        let manager_b = Arc::new(TestAuthManager::default());
        let shared_a: SharedModelProviderAuthManager = manager_a;
        let shared_b: SharedModelProviderAuthManager = manager_b;
        let provider_a = provider_with_auth("https://example.test/v1", shared_a);
        let provider_b = provider_with_auth("https://example.test/v1", shared_b);
        let account = chatgpt_auth("account-a", "user-a", "token-a");
        let first = registry.binding_for_auth("provider-a", provider_a.as_ref(), Some(&account));
        let second = registry.binding_for_auth("provider-a", provider_b.as_ref(), Some(&account));
        assert!(Arc::ptr_eq(&first.state, &second.state));

        let now = Instant::now();
        first.state.mark_websocket_unhealthy_at(now);
        assert!(matches!(
            first
                .state
                .admit_request_at(now + DEFAULT_RESPONSES_WEBSOCKET_COOLDOWN),
            ResponsesTransportAdmission::WebSocketProbe { .. }
        ));
        assert_eq!(
            second
                .state
                .admit_request_at(now + DEFAULT_RESPONSES_WEBSOCKET_COOLDOWN),
            ResponsesTransportAdmission::Http
        );
    }

    #[test]
    fn command_auth_provider_reuses_one_auth_owner_across_rebuilds() {
        let registry = ModelTransportStateRegistry::default();
        let info = crate::test_support::provider_info_with_command_auth();

        let mut first_owner = None;
        for _ in 0..8 {
            let provider = DefaultModelProviderFactory.create_model_provider(info.clone(), None);
            let binding = registry.binding_for_auth("provider-a", provider.as_ref(), None);
            let owner = binding.auth_owner_id.expect("command auth owner id");
            match first_owner {
                None => first_owner = Some(owner),
                Some(first) => assert_eq!(
                    owner, first,
                    "rebuilt command-auth providers must share one owner identity"
                ),
            }
        }

        let debug = format!("{registry:?}");
        assert!(
            debug.contains("auth_owner_count: 1"),
            "owner list must not grow with turns: {debug}"
        );
    }

    #[test]
    fn registry_retains_auth_owner_identity_to_prevent_generation_reuse() {
        let registry = ModelTransportStateRegistry::default();
        let manager = Arc::new(TestAuthManager::default());
        let weak_manager = Arc::downgrade(&manager);
        let shared: SharedModelProviderAuthManager = manager.clone();
        let provider = provider_with_auth("https://example.test/v1", shared);

        let binding = registry.binding_for_auth("provider-a", provider.as_ref(), None);
        let owner_id = binding.auth_owner_id.expect("unresolved binding owner");
        drop(provider);
        drop(manager);

        assert!(
            weak_manager.upgrade().is_some(),
            "registry must retain the owner allocation while its generation id is live"
        );

        let replacement = Arc::new(TestAuthManager::default());
        let replacement_shared: SharedModelProviderAuthManager = replacement;
        let replacement_provider =
            provider_with_auth("https://example.test/v1", replacement_shared);
        let replacement_binding =
            registry.binding_for_auth("provider-a", replacement_provider.as_ref(), None);
        assert_ne!(replacement_binding.auth_owner_id, Some(owner_id));
    }

    #[test]
    fn unresolved_auth_migrates_and_reuses_unique_resolved_owner() {
        let registry = ModelTransportStateRegistry::default();
        let manager = Arc::new(TestAuthManager::default());
        let shared: SharedModelProviderAuthManager = manager.clone();
        let provider = provider_with_auth("https://example.test/v1", shared);

        let unresolved = registry.binding_for_auth("provider-a", provider.as_ref(), None);
        unresolved.state.mark_websocket_unhealthy();
        let resolved_auth = chatgpt_auth("account-a", "user-a", "token-a");
        let resolved =
            registry.binding_for_auth("provider-a", provider.as_ref(), Some(&resolved_auth));
        assert!(Arc::ptr_eq(&unresolved.state, &resolved.state));

        manager.set_auth(resolved_auth);
        manager.clear_auth();
        let temporarily_unresolved =
            registry.binding_for_auth("provider-a", provider.as_ref(), None);
        assert!(Arc::ptr_eq(&resolved.state, &temporarily_unresolved.state));

        let other_auth = chatgpt_auth("account-b", "user-b", "token-b");
        let other = registry.binding_for_auth("provider-a", provider.as_ref(), Some(&other_auth));
        assert!(!Arc::ptr_eq(&resolved.state, &other.state));
    }
}
