use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use codex_auth_types::AuthMode;
use codex_auth_types::AuthRuntime;
use codex_auth_types::AuthRuntimeFuture;
use codex_auth_types::BearerRequestAuthSnapshot;
use codex_auth_types::RequestAuthSnapshot;
use codex_auth_types::SharedAuthRuntime;
use mcp_service_api::McpAuthHeaderProvider;
use pretty_assertions::assert_eq;

use crate::LiveMcpAuthHeaderProvider;

/// Minimal `AuthRuntime` whose cached token/mode can be swapped, and which
/// counts how many times `auth()` (refresh) was invoked so a test can assert
/// `to_auth_headers()` never triggers a refresh.
#[derive(Debug)]
struct MutableAuthRuntime {
    token: Mutex<Option<String>>,
    auth_mode: Mutex<AuthMode>,
    refresh_calls: AtomicUsize,
    api_key_env_enabled: AtomicBool,
}

impl MutableAuthRuntime {
    fn new(token: &str, auth_mode: AuthMode) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            token: Mutex::new(Some(token.to_string())),
            auth_mode: Mutex::new(auth_mode),
            refresh_calls: AtomicUsize::new(0),
            api_key_env_enabled: AtomicBool::new(false),
        })
    }

    fn set_token(&self, token: &str) {
        *self.token.lock().expect("token lock") = Some(token.to_string());
    }

    fn refresh_calls(&self) -> usize {
        self.refresh_calls.load(Ordering::Acquire)
    }
}

impl AuthRuntime for MutableAuthRuntime {
    fn auth(&self) -> AuthRuntimeFuture<'_, Option<RequestAuthSnapshot>> {
        self.refresh_calls.fetch_add(1, Ordering::AcqRel);
        Box::pin(async move { self.auth_cached() })
    }

    fn auth_cached(&self) -> Option<RequestAuthSnapshot> {
        let token = self.token.lock().expect("token lock").clone();
        let auth_mode = *self.auth_mode.lock().expect("mode lock");
        token.map(|token| {
            RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
                auth_mode,
                token: Some(token),
                account_id: None,
                chatgpt_user_id: None,
                is_workspace_account: false,
                is_fedramp_account: false,
            })
        })
    }

    fn codex_api_key_env_enabled(&self) -> bool {
        self.api_key_env_enabled.load(Ordering::Acquire)
    }
}

fn bearer_of(headers: &http::HeaderMap) -> String {
    headers
        .get(http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// Unit test 1: the live provider reflects the current token on each call
/// (A -> B), and reading it never triggers a refresh (no await, no network).
#[test]
fn live_provider_reads_current_token_without_refreshing() {
    let runtime = MutableAuthRuntime::new("token-A", AuthMode::Chatgpt);
    let provider = LiveMcpAuthHeaderProvider::shared(runtime.clone() as SharedAuthRuntime);

    assert_eq!(bearer_of(&provider.to_auth_headers()), "Bearer token-A");

    runtime.set_token("token-B");
    assert_eq!(
        bearer_of(&provider.to_auth_headers()),
        "Bearer token-B",
        "the live provider must read the current token, not a build-time snapshot"
    );

    assert_eq!(
        runtime.refresh_calls(),
        0,
        "to_auth_headers must never trigger auth()/refresh; it only reads the cache"
    );
}

/// A non-codex-backend (API-key) session yields no auth headers, matching the
/// static provider's gating so codex_apps is not attached an empty credential.
#[test]
fn live_provider_is_empty_for_api_key_auth() {
    let runtime = MutableAuthRuntime::new("sk-test", AuthMode::ApiKey);
    let provider = LiveMcpAuthHeaderProvider::shared(runtime as SharedAuthRuntime);
    assert!(
        provider.to_auth_headers().is_empty(),
        "API-key auth must not attach codex_apps bearer headers"
    );
}

/// Compile-time assertion that the provider is usable as the trait object the
/// transport stores.
fn _assert_trait_object(_: &dyn McpAuthHeaderProvider) {}
