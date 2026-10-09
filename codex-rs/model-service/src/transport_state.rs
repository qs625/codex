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

const DEFAULT_RESPONSES_WEBSOCKET_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Clone, Eq, Hash, PartialEq)]
struct ProviderTransportIdentity {
    provider_id: String,
    provider_config_fingerprint: [u8; 32],
    auth_identity: ProviderAuthIdentity,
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
    fn from_provider_and_auth(
        provider: &dyn ModelProvider,
        auth: Option<&RequestAuthSnapshot>,
    ) -> Self {
        let info = provider.info();
        if let Some(env_key) = info.env_key.as_deref() {
            let credential = std::env::var(env_key)
                .ok()
                .filter(|value| !value.trim().is_empty());
            return Self::bearer("env_api_key", credential.as_deref());
        }
        if let Some(token) = info.experimental_bearer_token.as_deref() {
            return Self::bearer("experimental_bearer", Some(token));
        }
        if info.auth.is_some() {
            return Self::bearer("command_bearer", None);
        }
        match auth {
            Some(RequestAuthSnapshot::Bearer(auth)) => Self {
                auth_kind: auth.auth_mode.to_string(),
                account_id: auth.account_id.clone(),
                user_id: auth.chatgpt_user_id.clone(),
                workspace_account: auth.is_workspace_account,
                fedramp_account: auth.is_fedramp_account,
                agent_runtime_id: None,
                agent_task_id: None,
                credential_fingerprint: (auth.auth_mode == AuthMode::ApiKey)
                    .then(|| auth.token.as_deref().map(fingerprint_bytes))
                    .flatten(),
            },
            Some(RequestAuthSnapshot::AgentIdentity(auth)) => Self {
                auth_kind: AuthMode::AgentIdentity.to_string(),
                account_id: Some(auth.account_id.clone()),
                user_id: Some(auth.chatgpt_user_id.clone()),
                workspace_account: auth.is_workspace_account,
                fedramp_account: auth.is_fedramp_account,
                agent_runtime_id: Some(auth.agent_runtime_id.clone()),
                agent_task_id: Some(auth.task_id.clone()),
                credential_fingerprint: Some(fingerprint_bytes(
                    &auth.private_key_pkcs8_base64,
                )),
            },
            None => Self::bearer("unauthenticated", None),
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
}

fn transport_identity(
    provider_id: &str,
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> ProviderTransportIdentity {
    ProviderTransportIdentity {
        provider_id: provider_id.to_string(),
        provider_config_fingerprint: provider_config_fingerprint(provider, auth),
        auth_identity: ProviderAuthIdentity::from_provider_and_auth(provider, auth),
    }
}

fn provider_config_fingerprint(
    provider: &dyn ModelProvider,
    auth: Option<&RequestAuthSnapshot>,
) -> [u8; 32] {
    let info = provider.info();
    let auth_mode = if info.env_key.is_some()
        || info.experimental_bearer_token.is_some()
        || info.auth.is_some()
    {
        Some(AuthMode::ApiKey)
    } else {
        auth.map(RequestAuthSnapshot::auth_mode)
    };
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
        hash_length_prefixed(value.as_bytes(), digest);
    }
}

fn hash_length_prefixed(value: &[u8], digest: &mut Sha256) {
    digest.update(value.len().to_le_bytes());
    digest.update(value);
}

fn fingerprint_bytes(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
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
    fn with_cooldown(cooldown: Duration) -> Self {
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
    states: Mutex<HashMap<ProviderTransportIdentity, Arc<ResponsesTransportState>>>,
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
    pub(crate) fn state_for_auth(
        &self,
        provider_id: &str,
        provider: &dyn ModelProvider,
        auth: Option<&RequestAuthSnapshot>,
    ) -> Arc<ResponsesTransportState> {
        let identity = transport_identity(provider_id, provider, auth);
        let mut states = self
            .states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(
            states
                .entry(identity)
                .or_insert_with(|| Arc::new(ResponsesTransportState::default())),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::thread;

    use super::*;

    #[test]
    fn cooldown_then_single_probe_admission() {
        let state = Arc::new(ResponsesTransportState::with_cooldown(
            Duration::from_secs(60),
        ));
        let now = Instant::now();
        state.mark_websocket_unhealthy_at(now);

        assert_eq!(
            state.admit_request_at(now + Duration::from_secs(59)),
            ResponsesTransportAdmission::Http
        );

        let barrier = Arc::new(Barrier::new(3));
        let handles = (0..2)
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
            1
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
}
