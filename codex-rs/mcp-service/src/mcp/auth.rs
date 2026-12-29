use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::Mutex as StdMutex;
use std::time::Duration;
use std::time::Instant;

use anyhow::Result;
use config_types::McpServerConfig;
use config_types::McpServerTransportConfig;
use config_types::OAuthCredentialsStoreMode;
use rmcp_client::OAuthProviderError;
use rmcp_client::determine_streamable_http_auth_status;
use rmcp_client::discover_streamable_http_oauth;
use futures::future::BoxFuture;
use futures::future::join_all;
use futures::future::FutureExt;
use futures::future::Shared;
use mcp_service_api::McpAuthFuture;
use mcp_service_api::McpAuthRuntime;
use mcp_service_api::McpOAuthLoginRequest;
use mcp_types::EffectiveMcpServer;
use mcp_types::McpAuthStatusEntry;
use mcp_types::McpOAuthLoginConfig;
use mcp_types::McpOAuthLoginSupport;
use mcp_types::McpOAuthScopesSource;
use mcp_types::ResolvedMcpOAuthScopes;
use protocol::protocol::McpAuthStatus;
use sha1::Digest;
use sha1::Sha1;
use tracing::warn;

/// How long a computed auth status stays cached in this process.
///
/// The status depends on out-of-process state (OAuth credentials on disk/keyring
/// and whether the remote server currently advertises OAuth discovery), so the
/// cache is deliberately short. Credential changes (login/logout/refresh) bump
/// the rmcp-client credentials generation and invalidate the key immediately;
/// remote discovery changes are picked up once the TTL elapses.
pub(crate) const AUTH_STATUS_CACHE_TTL: Duration = Duration::from_secs(10);

/// Upper bound on cached entries before expired ones are pruned on insert.
const AUTH_STATUS_CACHE_MAX_ENTRIES: usize = 64;

type SharedAuthStatusFuture =
    Shared<BoxFuture<'static, std::result::Result<McpAuthStatus, String>>>;

/// Everything that influences `determine_streamable_http_auth_status` for one
/// effective server: the server name (part of the OAuth credential store key),
/// transport URL, bearer env var name, static headers, env-backed header values
/// (hashed so secrets are not kept in the key), the credential store mode, and
/// the process-wide OAuth credential generation (bumped on login/logout/token
/// refresh, so credential changes invalidate cached entries immediately).
///
/// The effective server config already reflects the caller's auth snapshot, so
/// a different snapshot that changes a server's config produces a different key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct AuthStatusCacheKey {
    server_name: String,
    url: String,
    bearer_token_env_var: Option<String>,
    http_headers: Vec<(String, String)>,
    env_http_headers: Vec<(String, String, Option<String>)>,
    store_mode: u8,
    credentials_generation: u64,
}

#[derive(Clone, Copy)]
struct CachedAuthStatus {
    status: McpAuthStatus,
    computed_at: Instant,
}

#[derive(Default)]
struct AuthStatusCacheState {
    entries: HashMap<AuthStatusCacheKey, CachedAuthStatus>,
    inflight: HashMap<AuthStatusCacheKey, (u64, SharedAuthStatusFuture)>,
    next_inflight_id: u64,
}

static AUTH_STATUS_CACHE: LazyLock<StdMutex<AuthStatusCacheState>> =
    LazyLock::new(|| StdMutex::new(AuthStatusCacheState::default()));

fn lock_auth_status_cache() -> std::sync::MutexGuard<'static, AuthStatusCacheState> {
    AUTH_STATUS_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn store_mode_tag(store_mode: OAuthCredentialsStoreMode) -> u8 {
    match store_mode {
        OAuthCredentialsStoreMode::Auto => 0,
        OAuthCredentialsStoreMode::File => 1,
        OAuthCredentialsStoreMode::Keyring => 2,
    }
}

fn hash_env_header_value(value: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(value.as_bytes());
    let digest = hasher.finalize();
    let hex = format!("{digest:x}");
    hex[..16].to_string()
}

fn auth_status_cache_key(
    server_name: &str,
    config: &McpServerConfig,
    store_mode: OAuthCredentialsStoreMode,
) -> Option<AuthStatusCacheKey> {
    let McpServerTransportConfig::StreamableHttp {
        url,
        bearer_token_env_var,
        http_headers,
        env_http_headers,
    } = &config.transport
    else {
        return None;
    };

    let mut headers = http_headers
        .iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect::<Vec<_>>();
    headers.sort();

    let mut env_headers = env_http_headers
        .iter()
        .flatten()
        .map(|(name, env_var)| {
            // `build_default_headers` skips unset or blank env vars, so the
            // key only records a hash for values that actually produce a header.
            let value = std::env::var(env_var)
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(|value| hash_env_header_value(&value));
            (name.clone(), env_var.clone(), value)
        })
        .collect::<Vec<_>>();
    env_headers.sort();

    Some(AuthStatusCacheKey {
        server_name: server_name.to_string(),
        url: url.clone(),
        bearer_token_env_var: bearer_token_env_var.clone(),
        http_headers: headers,
        env_http_headers: env_headers,
        store_mode: store_mode_tag(store_mode),
        credentials_generation: rmcp_client::oauth_credentials_generation(),
    })
}

/// Clear the whole process-wide auth-status cache (used by tests).
#[cfg(test)]
pub(crate) fn reset_auth_status_cache() {
    let mut state = lock_auth_status_cache();
    state.entries.clear();
    state.inflight.clear();
}

struct InflightGuard {
    key: AuthStatusCacheKey,
    id: u64,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        let mut state = lock_auth_status_cache();
        remove_inflight_if_current(&mut state, &self.key, self.id);
    }
}

fn remove_inflight_if_current(
    state: &mut AuthStatusCacheState,
    key: &AuthStatusCacheKey,
    id: u64,
) {
    if state
        .inflight
        .get(key)
        .is_some_and(|(current_id, _)| *current_id == id)
    {
        state.inflight.remove(key);
    }
}

async fn run_cached_auth_status(
    _guard: InflightGuard,
    key: AuthStatusCacheKey,
    id: u64,
    ttl: Duration,
    server_name: String,
    config: McpServerConfig,
    store_mode: OAuthCredentialsStoreMode,
    tx: tokio::sync::oneshot::Sender<std::result::Result<McpAuthStatus, String>>,
) {
    let result = compute_auth_status(&server_name, &config, store_mode)
        .await
        .map_err(|error| error.to_string());
    {
        let mut state = lock_auth_status_cache();
        if let Ok(status) = &result {
            if state.entries.len() >= AUTH_STATUS_CACHE_MAX_ENTRIES {
                state.entries.retain(|_, entry| entry.computed_at.elapsed() < ttl);
                if state.entries.len() >= AUTH_STATUS_CACHE_MAX_ENTRIES
                    && let Some(oldest) = state
                        .entries
                        .iter()
                        .min_by_key(|(_, entry)| entry.computed_at)
                        .map(|(key, _)| key.clone())
                {
                    state.entries.remove(&oldest);
                }
            }
            state.entries.insert(
                key.clone(),
                CachedAuthStatus {
                    status: *status,
                    computed_at: Instant::now(),
                },
            );
        }
        remove_inflight_if_current(&mut state, &key, id);
    }
    let _ = tx.send(result);
}

async fn cached_streamable_http_auth_status(
    key: AuthStatusCacheKey,
    ttl: Duration,
    server_name: String,
    config: McpServerConfig,
    store_mode: OAuthCredentialsStoreMode,
) -> Result<McpAuthStatus> {
    let shared = {
        let mut state = lock_auth_status_cache();
        if let Some(entry) = state.entries.get(&key)
            && entry.computed_at.elapsed() < ttl
        {
            return Ok(entry.status);
        }
        if let Some(existing) = state.inflight.get(&key) {
            existing.1.clone()
        } else {
            let id = state.next_inflight_id;
            state.next_inflight_id = state.next_inflight_id.wrapping_add(1);
            let (tx, rx) = tokio::sync::oneshot::channel();
            let future = async move {
                rx.await
                    .unwrap_or_else(|_| Err("auth status computation was cancelled".to_string()))
            }
            .boxed()
            .shared();
            state
                .inflight
                .insert(key.clone(), (id, future.clone()));
            // The guard is captured by the spawned future so the inflight
            // entry is removed even if the task is dropped before polling.
            let guard = InflightGuard {
                key: key.clone(),
                id,
            };
            tokio::spawn(run_cached_auth_status(
                guard,
                key,
                id,
                ttl,
                server_name,
                config,
                store_mode,
                tx,
            ));
            future
        }
    };
    match shared.await {
        Ok(status) => Ok(status),
        Err(message) => Err(anyhow::anyhow!(message)),
    }
}

#[derive(Debug, Default)]
pub struct DefaultMcpAuthRuntime;

impl McpAuthRuntime for DefaultMcpAuthRuntime {
    fn oauth_login_support<'a>(
        &'a self,
        transport: &'a McpServerTransportConfig,
    ) -> McpAuthFuture<'a, McpOAuthLoginSupport> {
        Box::pin(oauth_login_support(transport))
    }

    fn perform_oauth_login<'a>(
        &'a self,
        request: McpOAuthLoginRequest,
    ) -> McpAuthFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            rmcp_client::perform_oauth_login(
                &request.server_name,
                &request.server_url,
                request.store_mode,
                request.http_headers,
                request.env_http_headers,
                &request.scopes,
                request.oauth_client_id.as_deref(),
                request.oauth_resource.as_deref(),
                request.callback_port,
                request.callback_url.as_deref(),
            )
            .await
        })
    }

    fn should_retry_without_scopes(
        &self,
        scopes: &ResolvedMcpOAuthScopes,
        error: &anyhow::Error,
    ) -> bool {
        self::should_retry_without_scopes(scopes, error)
    }

    fn compute_auth_statuses<'a>(
        &'a self,
        servers: Vec<(String, EffectiveMcpServer)>,
        store_mode: OAuthCredentialsStoreMode,
    ) -> McpAuthFuture<'a, HashMap<String, McpAuthStatusEntry>> {
        Box::pin(async move {
            compute_auth_statuses(
                servers.iter().map(|(name, server)| (name, server)),
                store_mode,
            )
            .await
        })
    }
}

pub async fn oauth_login_support(transport: &McpServerTransportConfig) -> McpOAuthLoginSupport {
    let McpServerTransportConfig::StreamableHttp {
        url,
        bearer_token_env_var,
        http_headers,
        env_http_headers,
    } = transport
    else {
        return McpOAuthLoginSupport::Unsupported;
    };

    if bearer_token_env_var.is_some() {
        return McpOAuthLoginSupport::Unsupported;
    }

    match discover_streamable_http_oauth(url, http_headers.clone(), env_http_headers.clone()).await
    {
        Ok(Some(discovery)) => McpOAuthLoginSupport::Supported(McpOAuthLoginConfig {
            url: url.clone(),
            http_headers: http_headers.clone(),
            env_http_headers: env_http_headers.clone(),
            discovered_scopes: discovery.scopes_supported,
        }),
        Ok(None) => McpOAuthLoginSupport::Unsupported,
        Err(err) => McpOAuthLoginSupport::Unknown(err),
    }
}

pub async fn discover_supported_scopes(
    transport: &McpServerTransportConfig,
) -> Option<Vec<String>> {
    match oauth_login_support(transport).await {
        McpOAuthLoginSupport::Supported(config) => config.discovered_scopes,
        McpOAuthLoginSupport::Unsupported | McpOAuthLoginSupport::Unknown(_) => None,
    }
}

pub fn should_retry_without_scopes(scopes: &ResolvedMcpOAuthScopes, error: &anyhow::Error) -> bool {
    scopes.source == McpOAuthScopesSource::Discovered
        && error.downcast_ref::<OAuthProviderError>().is_some()
}

pub async fn compute_auth_statuses<'a, I>(
    servers: I,
    store_mode: OAuthCredentialsStoreMode,
) -> HashMap<String, McpAuthStatusEntry>
where
    I: IntoIterator<Item = (&'a String, &'a EffectiveMcpServer)>,
{
    compute_auth_statuses_with_ttl(servers, store_mode, AUTH_STATUS_CACHE_TTL).await
}

async fn compute_auth_statuses_with_ttl<'a, I>(
    servers: I,
    store_mode: OAuthCredentialsStoreMode,
    ttl: Duration,
) -> HashMap<String, McpAuthStatusEntry>
where
    I: IntoIterator<Item = (&'a String, &'a EffectiveMcpServer)>,
{
    let futures = servers.into_iter().map(|(name, server)| {
        let name = name.clone();
        let config = server.configured_config().cloned();
        async move {
            let auth_status = match config.as_ref() {
                Some(config) => match compute_auth_status_cached(&name, config, store_mode, ttl).await
                {
                    Ok(status) => status,
                    Err(error) => {
                        warn!(
                            "failed to determine auth status for MCP server `{name}`: {error:?}"
                        );
                        McpAuthStatus::Unsupported
                    }
                },
                None => McpAuthStatus::Unsupported,
            };
            let entry = McpAuthStatusEntry {
                config,
                auth_status,
            };
            (name, entry)
        }
    });

    join_all(futures).await.into_iter().collect()
}

async fn compute_auth_status_cached(
    server_name: &str,
    config: &McpServerConfig,
    store_mode: OAuthCredentialsStoreMode,
    ttl: Duration,
) -> Result<McpAuthStatus> {
    if !config.enabled {
        return Ok(McpAuthStatus::Unsupported);
    }
    let Some(key) = auth_status_cache_key(server_name, config, store_mode) else {
        // Stdio transports have no HTTP auth status to cache.
        return Ok(McpAuthStatus::Unsupported);
    };
    cached_streamable_http_auth_status(
        key,
        ttl,
        server_name.to_string(),
        config.clone(),
        store_mode,
    )
    .await
}

async fn compute_auth_status(
    server_name: &str,
    config: &McpServerConfig,
    store_mode: OAuthCredentialsStoreMode,
) -> Result<McpAuthStatus> {
    if !config.enabled {
        return Ok(McpAuthStatus::Unsupported);
    }

    match &config.transport {
        McpServerTransportConfig::Stdio { .. } => Ok(McpAuthStatus::Unsupported),
        McpServerTransportConfig::StreamableHttp {
            url,
            bearer_token_env_var,
            http_headers,
            env_http_headers,
        } => {
            determine_streamable_http_auth_status(
                server_name,
                url,
                bearer_token_env_var.as_deref(),
                http_headers.clone(),
                env_http_headers.clone(),
                store_mode,
            )
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::time::Duration;

    use anyhow::anyhow;
    use config_types::McpServerConfig;
    use config_types::McpServerTransportConfig;
    use config_types::OAuthCredentialsStoreMode;
    use futures::future::join_all;
    use mcp_types::EffectiveMcpServer;
    use pretty_assertions::assert_eq;
    use protocol::protocol::McpAuthStatus;
    use serial_test::serial;
    use tempfile::TempDir;
    use tempfile::tempdir;
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;
    use wiremock::matchers::method;
    use wiremock::matchers::path;

    use super::AUTH_STATUS_CACHE_TTL;
    use super::OAuthProviderError;
    use super::compute_auth_statuses_with_ttl;
    use super::reset_auth_status_cache;
    use super::should_retry_without_scopes;
    use mcp_types::McpOAuthScopesSource;
    use mcp_types::ResolvedMcpOAuthScopes;

    const TEST_ENV_HEADER: &str = "MCP_AUTH_STATUS_CACHE_TEST_HEADER";

    fn streamable_http_config(
        url: &str,
        bearer_token_env_var: Option<&str>,
        http_headers: Option<HashMap<String, String>>,
        env_http_headers: Option<HashMap<String, String>>,
    ) -> McpServerConfig {
        McpServerConfig {
            transport: McpServerTransportConfig::StreamableHttp {
                url: url.to_string(),
                bearer_token_env_var: bearer_token_env_var.map(str::to_string),
                http_headers,
                env_http_headers,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        }
    }

    fn stdio_config() -> McpServerConfig {
        McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                command: "echo".to_string(),
                args: Vec::new(),
                env: None,
                env_vars: Vec::new(),
                cwd: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        }
    }

    async fn compute_one(
        name: &str,
        config: McpServerConfig,
        store_mode: OAuthCredentialsStoreMode,
        ttl: Duration,
    ) -> McpAuthStatus {
        let servers: HashMap<String, EffectiveMcpServer> =
            HashMap::from([(name.to_string(), EffectiveMcpServer::configured(config))]);
        let statuses = compute_auth_statuses_with_ttl(servers.iter(), store_mode, ttl).await;
        statuses
            .get(name)
            .expect("auth status entry should exist")
            .auth_status
    }

    /// Points MORPHEUS_HOME at a temp dir so OAuth file-store tests never touch
    /// the real `~/.morpheus/.credentials.json`, and restores the old value.
    struct TempMorpheusHome {
        _dir: TempDir,
        previous: Option<OsString>,
    }

    impl TempMorpheusHome {
        fn new() -> Self {
            let dir = tempdir().expect("create MORPHEUS_HOME temp dir");
            let previous = std::env::var_os("MORPHEUS_HOME");
            // SAFETY: tests using this helper are serialized by the
            // `auth_status_cache` serial_test key.
            unsafe {
                std::env::set_var("MORPHEUS_HOME", dir.path());
            }
            Self {
                _dir: dir,
                previous,
            }
        }
    }

    impl Drop for TempMorpheusHome {
        fn drop(&mut self) {
            unsafe {
                match &self.previous {
                    Some(value) => std::env::set_var("MORPHEUS_HOME", value),
                    None => std::env::remove_var("MORPHEUS_HOME"),
                }
            }
        }
    }

    async fn mount_oauth_discovery(server: &MockServer, base_path: &str) {
        let trimmed = base_path.trim_start_matches('/');
        let discovery_path = format!("/.well-known/oauth-authorization-server/{trimmed}");
        Mock::given(method("GET"))
            .and(path(discovery_path))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "authorization_endpoint": "https://example.com/authorize",
                "token_endpoint": "https://example.com/token",
            })))
            .mount(server)
            .await;
    }

    async fn discovery_server() -> (MockServer, String) {
        let server = MockServer::start().await;
        mount_oauth_discovery(&server, "mcp").await;
        let url = format!("{}/mcp", server.uri());
        (server, url)
    }

    async fn request_count(server: &MockServer) -> usize {
        server
            .received_requests()
            .await
            .map(|requests| requests.len())
            .unwrap_or(0)
    }

    fn stored_oauth_tokens(server_name: &str, url: &str) -> rmcp_client::StoredOAuthTokens {
        serde_json::from_value(serde_json::json!({
            "server_name": server_name,
            "url": url,
            "client_id": "test-client",
            "token_response": {
                "access_token": "test-access-token",
                "token_type": "bearer",
            },
        }))
        .expect("stored OAuth tokens JSON should deserialize")
    }

    fn save_tokens(server_name: &str, url: &str) {
        let tokens = stored_oauth_tokens(server_name, url);
        rmcp_client::save_oauth_tokens(server_name, &tokens, OAuthCredentialsStoreMode::File)
            .expect("save OAuth tokens to file store");
    }

    #[test]
    fn should_retry_without_scopes_only_for_discovered_provider_errors() {
        let discovered = ResolvedMcpOAuthScopes {
            scopes: vec!["scope".to_string()],
            source: McpOAuthScopesSource::Discovered,
        };
        let provider_error = anyhow!(OAuthProviderError::new(
            Some("invalid_scope".to_string()),
            Some("scope rejected".to_string()),
        ));

        assert!(should_retry_without_scopes(&discovered, &provider_error));

        let configured = ResolvedMcpOAuthScopes {
            scopes: vec!["scope".to_string()],
            source: McpOAuthScopesSource::Configured,
        };
        assert!(!should_retry_without_scopes(&configured, &provider_error));
        assert!(!should_retry_without_scopes(
            &discovered,
            &anyhow!("timed out waiting for OAuth callback"),
        ));
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn bearer_token_env_var_is_bearer_token_without_network() {
        reset_auth_status_cache();
        let config = streamable_http_config(
            "http://127.0.0.1:9/mcp",
            Some("MCP_AUTH_STATUS_CACHE_TEST_BEARER"),
            None,
            None,
        );
        assert_eq!(
            compute_one(
                "bearer-env",
                config,
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL
            )
            .await,
            McpAuthStatus::BearerToken
        );
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn authorization_header_is_bearer_token_without_network() {
        reset_auth_status_cache();
        let config = streamable_http_config(
            "http://127.0.0.1:9/mcp",
            None,
            Some(HashMap::from([(
                "Authorization".to_string(),
                "Bearer static-token".to_string(),
            )])),
            None,
        );
        assert_eq!(
            compute_one(
                "bearer-header",
                config,
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL
            )
            .await,
            McpAuthStatus::BearerToken
        );
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn stored_oauth_tokens_report_oauth() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;
        save_tokens("oauth-stored", &url);

        assert_eq!(
            compute_one(
                "oauth-stored",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::OAuth
        );
        // Stored credentials short-circuit discovery.
        assert_eq!(request_count(&server).await, 0);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn missing_token_with_discovery_success_is_not_logged_in() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;

        assert_eq!(
            compute_one(
                "discovery-ok",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        assert_eq!(request_count(&server).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn missing_token_with_discovery_failure_is_unsupported() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        // No mocks mounted: every discovery candidate answers 404.
        let server = MockServer::start().await;
        let url = format!("{}/mcp", server.uri());

        assert_eq!(
            compute_one(
                "discovery-fail",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::Unsupported
        );
        assert_eq!(request_count(&server).await, 3);
    }

    #[tokio::test(start_paused = true)]
    #[serial(auth_status_cache)]
    async fn missing_token_with_discovery_timeout_is_unsupported() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200).set_delay(Duration::from_secs(600)),
            )
            .mount(&server)
            .await;
        let url = format!("{}/mcp", server.uri());

        assert_eq!(
            compute_one(
                "discovery-timeout",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::Unsupported
        );
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn cache_reuses_status_within_ttl() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;

        for _ in 0..3 {
            assert_eq!(
                compute_one(
                    "cached",
                    streamable_http_config(&url, None, None, None),
                    OAuthCredentialsStoreMode::File,
                    AUTH_STATUS_CACHE_TTL,
                )
                .await,
                McpAuthStatus::NotLoggedIn
            );
        }
        assert_eq!(request_count(&server).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn ttl_expiry_recomputes_status() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;
        let ttl = Duration::from_millis(40);

        assert_eq!(
            compute_one(
                "ttl",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                ttl,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(
            compute_one(
                "ttl",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                ttl,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        assert_eq!(request_count(&server).await, 2);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn concurrent_cold_reads_share_one_computation() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-authorization-server/mcp"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(200))
                    .set_body_json(serde_json::json!({
                        "authorization_endpoint": "https://example.com/authorize",
                        "token_endpoint": "https://example.com/token",
                    })),
            )
            .mount(&server)
            .await;
        let url = format!("{}/mcp", server.uri());

        let tasks = (0..8).map(|_| {
            let url = url.clone();
            tokio::spawn(async move {
                compute_one(
                    "concurrent",
                    streamable_http_config(&url, None, None, None),
                    OAuthCredentialsStoreMode::File,
                    AUTH_STATUS_CACHE_TTL,
                )
                .await
            })
        });
        let statuses = join_all(tasks)
            .await
            .into_iter()
            .map(|result| result.expect("task should not panic"))
            .collect::<Vec<_>>();

        assert!(statuses.iter().all(|status| *status == McpAuthStatus::NotLoggedIn));
        assert_eq!(request_count(&server).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn url_change_uses_a_different_cache_key() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server_a, url_a) = discovery_server().await;
        let (server_b, url_b) = discovery_server().await;

        assert_eq!(
            compute_one(
                "url-a",
                streamable_http_config(&url_a, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        assert_eq!(
            compute_one(
                "url-b",
                streamable_http_config(&url_b, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        assert_eq!(request_count(&server_a).await, 1);
        assert_eq!(request_count(&server_b).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn http_header_change_uses_a_different_cache_key() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;

        for header_value in ["one", "two"] {
            assert_eq!(
                compute_one(
                    "headers",
                    streamable_http_config(
                        &url,
                        None,
                        Some(HashMap::from([(
                            "X-Test-Header".to_string(),
                            header_value.to_string(),
                        )])),
                        None,
                    ),
                    OAuthCredentialsStoreMode::File,
                    AUTH_STATUS_CACHE_TTL,
                )
                .await,
                McpAuthStatus::NotLoggedIn
            );
        }
        assert_eq!(request_count(&server).await, 2);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn env_http_header_change_uses_a_different_cache_key() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;
        let previous = std::env::var_os(TEST_ENV_HEADER);
        let config = || {
            streamable_http_config(
                &url,
                None,
                None,
                Some(HashMap::from([(
                    "X-Env-Header".to_string(),
                    TEST_ENV_HEADER.to_string(),
                )])),
            )
        };

        unsafe {
            std::env::set_var(TEST_ENV_HEADER, "value-one");
        }
        let first = compute_one(
            "env-headers",
            config(),
            OAuthCredentialsStoreMode::File,
            AUTH_STATUS_CACHE_TTL,
        )
        .await;
        unsafe {
            std::env::set_var(TEST_ENV_HEADER, "value-two");
        }
        let second = compute_one(
            "env-headers",
            config(),
            OAuthCredentialsStoreMode::File,
            AUTH_STATUS_CACHE_TTL,
        )
        .await;
        unsafe {
            match &previous {
                Some(value) => std::env::set_var(TEST_ENV_HEADER, value),
                None => std::env::remove_var(TEST_ENV_HEADER),
            }
        }

        assert_eq!(first, McpAuthStatus::NotLoggedIn);
        assert_eq!(second, McpAuthStatus::NotLoggedIn);
        assert_eq!(request_count(&server).await, 2);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn oauth_login_invalidates_cached_not_logged_in_status() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;

        assert_eq!(
            compute_one(
                "login-invalidates",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        // Storing credentials bumps the credentials generation, so the very
        // next read sees OAuth without waiting for the TTL to elapse.
        save_tokens("login-invalidates", &url);
        assert_eq!(
            compute_one(
                "login-invalidates",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::OAuth
        );
        assert_eq!(request_count(&server).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn oauth_logout_invalidates_cached_oauth_status() {
        reset_auth_status_cache();
        let _home = TempMorpheusHome::new();
        let (server, url) = discovery_server().await;
        save_tokens("logout-invalidates", &url);

        assert_eq!(
            compute_one(
                "logout-invalidates",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::OAuth
        );
        let removed = rmcp_client::delete_oauth_tokens(
            "logout-invalidates",
            &url,
            OAuthCredentialsStoreMode::File,
        )
        .expect("delete OAuth tokens");
        assert!(removed);
        assert_eq!(
            compute_one(
                "logout-invalidates",
                streamable_http_config(&url, None, None, None),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::NotLoggedIn
        );
        assert_eq!(request_count(&server).await, 1);
    }

    #[tokio::test]
    #[serial(auth_status_cache)]
    async fn stdio_transport_is_unsupported() {
        reset_auth_status_cache();
        assert_eq!(
            compute_one(
                "stdio",
                stdio_config(),
                OAuthCredentialsStoreMode::File,
                AUTH_STATUS_CACHE_TTL,
            )
            .await,
            McpAuthStatus::Unsupported
        );
    }
}
