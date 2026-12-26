use super::*;
use chrono::Utc;
use auth_types::AuthMode;
use login::AuthCredentialsStoreMode;
use login::AuthManager;
use login::AuthMethod;
use login::ExternalAuth;
use login::ExternalAuthRefreshContext;
use login::ExternalAuthRefreshError;
use login::ExternalAuthTokens;
use login::TokenData;
use model_service_api::ModelProviderAuthFuture;
use model_service_api::ModelProviderAuthManager;
use model_service_api::ModelProviderUnauthorizedRecovery;
use model_service_api::ModelsManagerConfig;
use model_service_api::ProviderAccountError;
use model_service_api::SharedModelProviderAuthManager;
use pretty_assertions::assert_eq;
use protocol::openai_models::ModelsResponse;
use protocol::openai_models::ReasoningEffort;
use serde_json::json;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use tempfile::tempdir;

#[path = "model_info_overrides_tests.rs"]
mod model_info_overrides_tests;

fn model_provider_auth_manager(
    auth_manager: Option<Arc<AuthManager>>,
) -> Option<SharedModelProviderAuthManager> {
    auth_manager.map(|auth_manager| {
        Arc::new(TestModelProviderAuthManager { auth_manager }) as SharedModelProviderAuthManager
    })
}

#[derive(Debug)]
struct TestModelProviderAuthManager {
    auth_manager: Arc<AuthManager>,
}

impl ModelProviderAuthManager for TestModelProviderAuthManager {
    fn auth(&self) -> ModelProviderAuthFuture<'_, Option<auth_types::RequestAuthSnapshot>> {
        Box::pin(async move {
            self.auth_manager
                .auth()
                .await
                .as_ref()
                .map(AuthMethod::request_auth_snapshot)
        })
    }

    fn auth_cached(&self) -> Option<auth_types::RequestAuthSnapshot> {
        self.auth_manager
            .auth_cached()
            .as_ref()
            .map(AuthMethod::request_auth_snapshot)
    }

    fn account(&self) -> Result<Option<protocol::account::ProviderAccount>, ProviderAccountError> {
        Ok(None)
    }

    fn codex_api_key_env_enabled(&self) -> bool {
        self.auth_manager.codex_api_key_env_enabled()
    }

    fn current_auth_uses_codex_backend(&self) -> bool {
        self.auth_manager.current_auth_uses_codex_backend()
    }

    fn unauthorized_recovery(&self) -> Option<Box<dyn ModelProviderUnauthorizedRecovery>> {
        None
    }
}

fn remote_model(slug: &str, display: &str, priority: i32) -> ModelInfo {
    remote_model_with_visibility(slug, display, priority, "list")
}

fn remote_model_with_visibility(
    slug: &str,
    display: &str,
    priority: i32,
    visibility: &str,
) -> ModelInfo {
    serde_json::from_value(json!({
            "slug": slug,
            "display_name": display,
            "description": format!("{display} desc"),
            "default_reasoning_level": "medium",
            "supported_reasoning_levels": [{"effort": "low", "description": "low"}, {"effort": "medium", "description": "medium"}],
            "shell_type": "shell_command",
            "visibility": visibility,
            "minimal_client_version": [0, 1, 0],
            "supported_in_api": true,
            "priority": priority,
            "upgrade": null,
            "base_instructions": "base instructions",
            "supports_reasoning_summaries": false,
            "support_verbosity": false,
            "default_verbosity": null,
            "apply_patch_tool_type": null,
            "truncation_policy": {"mode": "bytes", "limit": 10_000},
            "supports_parallel_tool_calls": false,
            "supports_image_detail_original": false,
            "context_window": 272_000,
            "max_context_window": 272_000,
            "experimental_supported_tools": [],
        }))
        .expect("valid model")
}

fn assert_models_contain(actual: &[ModelInfo], expected: &[ModelInfo]) {
    for model in expected {
        assert!(
            actual.iter().any(|candidate| candidate.slug == model.slug),
            "expected model {} in cached list",
            model.slug
        );
    }
}

#[derive(Debug)]
struct TestModelsEndpoint {
    has_command_auth: bool,
    uses_codex_backend: bool,
    responses: Mutex<VecDeque<Vec<ModelInfo>>>,
    fetch_count: AtomicUsize,
    requested_versions: Mutex<Vec<Option<String>>>,
    fetch_gate: Option<Arc<tokio::sync::Semaphore>>,
    fail: bool,
    etag: Option<String>,
}

impl TestModelsEndpoint {
    fn new(responses: Vec<Vec<ModelInfo>>) -> Arc<Self> {
        Arc::new(Self {
            has_command_auth: false,
            uses_codex_backend: true,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
            requested_versions: Mutex::new(Vec::new()),
            fetch_gate: None,
            fail: false,
            etag: None,
        })
    }

    fn without_refresh(responses: Vec<Vec<ModelInfo>>) -> Arc<Self> {
        Arc::new(Self {
            has_command_auth: false,
            uses_codex_backend: false,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
            requested_versions: Mutex::new(Vec::new()),
            fetch_gate: None,
            fail: false,
            etag: None,
        })
    }

    /// Hold every fetch open until the returned gate is released, so a test can
    /// observe a refresh that is genuinely still in flight.
    fn gated(responses: Vec<Vec<ModelInfo>>) -> (Arc<Self>, Arc<tokio::sync::Semaphore>) {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let endpoint = Arc::new(Self {
            has_command_auth: false,
            uses_codex_backend: true,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
            requested_versions: Mutex::new(Vec::new()),
            fetch_gate: Some(Arc::clone(&gate)),
            fail: false,
            etag: None,
        });
        (endpoint, gate)
    }

    /// Gated fetch that also reports an ETag, for refresh/etag interplay tests.
    fn gated_with_etag(
        responses: Vec<Vec<ModelInfo>>,
        etag: &str,
    ) -> (Arc<Self>, Arc<tokio::sync::Semaphore>) {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let endpoint = Arc::new(Self {
            has_command_auth: false,
            uses_codex_backend: true,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
            requested_versions: Mutex::new(Vec::new()),
            fetch_gate: Some(Arc::clone(&gate)),
            fail: false,
            etag: Some(etag.to_string()),
        });
        (endpoint, gate)
    }

    /// Always fail the fetch so the failure path can be exercised.
    fn failing(responses: Vec<Vec<ModelInfo>>) -> Arc<Self> {
        Arc::new(Self {
            has_command_auth: false,
            uses_codex_backend: true,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
            requested_versions: Mutex::new(Vec::new()),
            fetch_gate: None,
            fail: true,
            etag: None,
        })
    }

    fn fetch_count(&self) -> usize {
        self.fetch_count.load(Ordering::SeqCst)
    }

    fn requested_versions(&self) -> Vec<Option<String>> {
        self.requested_versions
            .lock()
            .expect("requested versions lock should not be poisoned")
            .clone()
    }
}

#[derive(Debug)]
struct TestExternalApiKeyAuth;

#[async_trait]
impl ExternalAuth for TestExternalApiKeyAuth {
    fn auth_mode(&self) -> AuthMode {
        AuthMode::ApiKey
    }

    async fn resolve(&self) -> std::io::Result<Option<ExternalAuthTokens>> {
        Ok(Some(ExternalAuthTokens::access_token_only(
            "test-external-api-key",
        )))
    }

    async fn refresh(
        &self,
        _context: ExternalAuthRefreshContext,
    ) -> Result<ExternalAuthTokens, ExternalAuthRefreshError> {
        Ok(ExternalAuthTokens::access_token_only(
            "test-external-api-key",
        ))
    }
}

#[derive(Debug)]
struct TestUnresolvedExternalApiKeyAuth;

#[async_trait]
impl ExternalAuth for TestUnresolvedExternalApiKeyAuth {
    fn auth_mode(&self) -> AuthMode {
        AuthMode::ApiKey
    }

    async fn refresh(
        &self,
        _context: ExternalAuthRefreshContext,
    ) -> Result<ExternalAuthTokens, ExternalAuthRefreshError> {
        Err(ExternalAuthRefreshError::transient(std::io::Error::other(
            "unresolved test auth",
        )))
    }
}

#[async_trait]
impl ModelsEndpointClient for TestModelsEndpoint {
    fn has_command_auth(&self) -> bool {
        self.has_command_auth
    }

    async fn uses_codex_backend(&self) -> bool {
        self.uses_codex_backend
    }

    async fn list_models(
        &self,
        client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)> {
        self.fetch_count.fetch_add(1, Ordering::SeqCst);
        self.requested_versions
            .lock()
            .expect("requested versions lock should not be poisoned")
            .push(client_version.map(str::to_string));
        if let Some(gate) = &self.fetch_gate {
            // A permit is stored until acquired, so releasing before the fetch starts
            // cannot be lost.
            let _permit = gate
                .acquire()
                .await
                .expect("test fetch gate should stay open");
        }
        if self.fail {
            return Err(protocol::error::ProtocolErr::UnsupportedOperation(
                "test endpoint failure".to_string(),
            ));
        }
        let models = self
            .responses
            .lock()
            .expect("responses lock should not be poisoned")
            .pop_front()
            .unwrap_or_default();
        Ok((models, self.etag.clone()))
    }
}

#[derive(Debug)]
struct FailingModelsEndpoint;

#[async_trait]
impl ModelsEndpointClient for FailingModelsEndpoint {
    fn has_command_auth(&self) -> bool {
        false
    }

    async fn uses_codex_backend(&self) -> bool {
        true
    }

    async fn list_models(
        &self,
        _client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)> {
        Err(protocol::error::ProtocolErr::UnsupportedOperation(
            "models endpoint unavailable".to_string(),
        ))
    }
}

#[derive(Debug)]
struct StaticEtagModelsEndpoint {
    models: Vec<ModelInfo>,
    etag: String,
    fetch_count: AtomicUsize,
}

#[async_trait]
impl ModelsEndpointClient for StaticEtagModelsEndpoint {
    fn has_command_auth(&self) -> bool {
        true
    }

    async fn uses_codex_backend(&self) -> bool {
        false
    }

    async fn list_models(
        &self,
        _client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)> {
        self.fetch_count.fetch_add(1, Ordering::SeqCst);
        Ok((self.models.clone(), Some(self.etag.clone())))
    }
}

fn openai_manager_for_tests(
    codex_home: std::path::PathBuf,
    endpoint_client: Arc<dyn ModelsEndpointClient>,
) -> OpenAiModelsManager {
    openai_manager_for_tests_with_auth(
        codex_home,
        endpoint_client,
        Some(AuthManager::from_auth_for_testing(
            AuthMethod::create_dummy_chatgpt_auth_for_testing(),
        )),
    )
}

fn openai_manager_for_tests_with_auth(
    codex_home: std::path::PathBuf,
    endpoint_client: Arc<dyn ModelsEndpointClient>,
    auth_manager: Option<Arc<AuthManager>>,
) -> OpenAiModelsManager {
    OpenAiModelsManager::new(
        codex_home,
        endpoint_client,
        model_provider_auth_manager(auth_manager),
    )
}

#[test]
fn remote_model_without_prompt_keeps_bundled_prompt() {
    let fallback = remote_model("gpt-6.1-sol", "GPT-6.1-Sol", /*priority*/ 0);
    let mut remote = fallback.clone();
    remote.base_instructions = String::new();
    remote.model_messages = None;
    remote.supports_reasoning_summaries = true;

    let merged = with_fallback_prompt(remote, &fallback);

    assert_eq!(merged.base_instructions, fallback.base_instructions);
    assert!(merged.supports_reasoning_summaries);
}

fn static_manager_for_tests(model_catalog: ModelsResponse) -> StaticModelsManager {
    StaticModelsManager::new(/*auth_manager*/ None, model_catalog)
}

async fn chatgpt_auth_tokens_for_tests(codex_home: &Path) -> AuthMethod {
    let auth_dot_json = login::AuthDotJson {
        auth_mode: Some(AuthMode::ChatgptAuthTokens),
        openai_api_key: None,
        tokens: Some(TokenData {
            id_token: login::token_data::parse_chatgpt_jwt_claims(
                "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.\
eyJlbWFpbCI6InVzZXJAZXhhbXBsZS5jb20iLCJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOnsiY2hhdGdwdF9wbGFuX3R5cGUiOiJwcm8iLCJjaGF0Z3B0X3VzZXJfaWQiOiJ1c2VyLWlkIiwiY2hhdGdwdF9hY2NvdW50X2lkIjoiYWNjb3VudC1pZCJ9fQ.\
c2ln",
            )
            .expect("fake id token should parse"),
            access_token: "Access Token".to_string(),
            refresh_token: "test".to_string(),
            account_id: Some("account_id".to_string()),
        }),
        last_refresh: Some(Utc::now()),
        agent_identity: None,
    };
    std::fs::create_dir_all(codex_home).expect("codex home should be created");
    std::fs::write(
        codex_home.join("auth.json"),
        serde_json::to_string(&auth_dot_json).expect("auth should serialize"),
    )
    .expect("auth.json should be written");

    AuthMethod::from_auth_storage(
        codex_home,
        AuthCredentialsStoreMode::File,
        /*chatgpt_base_url*/ None,
    )
    .await
    .expect("auth should load")
    .expect("auth should be present")
}

#[tokio::test]
async fn get_model_info_tracks_fallback_usage() {
    let codex_home = tempdir().expect("temp dir");
    let config = ModelsManagerConfig::default();
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );
    let known_slug = manager
        .get_remote_models()
        .await
        .first()
        .expect("bundled models should include at least one model")
        .slug
        .clone();

    let known = manager.get_model_info(known_slug.as_str(), &config).await;
    assert!(!known.used_fallback_model_metadata);
    assert_eq!(known.slug, known_slug);

    let unknown = manager
        .get_model_info("model-that-does-not-exist", &config)
        .await;
    assert!(unknown.used_fallback_model_metadata);
    assert_eq!(unknown.slug, "model-that-does-not-exist");
}

#[tokio::test]
async fn get_model_info_uses_custom_catalog() {
    let config = ModelsManagerConfig::default();
    let mut overlay = remote_model("gpt-overlay", "Overlay", /*priority*/ 0);
    overlay.supports_image_detail_original = true;

    let manager = static_manager_for_tests(ModelsResponse {
        models: vec![overlay],
    });

    let model_info = manager
        .get_model_info("gpt-overlay-experiment", &config)
        .await;

    assert_eq!(model_info.slug, "gpt-overlay-experiment");
    assert_eq!(model_info.display_name, "Overlay");
    assert_eq!(model_info.context_window, Some(272_000));
    assert!(model_info.supports_image_detail_original);
    assert!(!model_info.supports_parallel_tool_calls);
    assert!(!model_info.used_fallback_model_metadata);
}

#[tokio::test]
async fn get_model_info_matches_namespaced_suffix() {
    let config = ModelsManagerConfig::default();
    let mut remote = remote_model("gpt-image", "Image", /*priority*/ 0);
    remote.supports_image_detail_original = true;
    let manager = static_manager_for_tests(ModelsResponse {
        models: vec![remote],
    });
    let namespaced_model = "custom/gpt-image".to_string();

    let model_info = manager.get_model_info(&namespaced_model, &config).await;

    assert_eq!(model_info.slug, namespaced_model);
    assert!(model_info.supports_image_detail_original);
    assert!(!model_info.used_fallback_model_metadata);
}

#[tokio::test]
async fn get_model_info_matches_hyphenated_provider_namespace_suffix() {
    let config = ModelsManagerConfig::default();
    let remote = remote_model("gpt-image", "Image", /*priority*/ 0);
    let manager = static_manager_for_tests(ModelsResponse {
        models: vec![remote],
    });
    let namespaced_model = "openai-codex/gpt-image".to_string();

    let model_info = manager.get_model_info(&namespaced_model, &config).await;

    assert_eq!(model_info.slug, namespaced_model);
    assert!(!model_info.used_fallback_model_metadata);
}

#[tokio::test]
async fn get_model_info_rejects_multi_segment_namespace_suffix_matching() {
    let codex_home = tempdir().expect("temp dir");
    let config = ModelsManagerConfig::default();
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );
    let known_slug = manager
        .get_remote_models()
        .await
        .first()
        .expect("bundled models should include at least one model")
        .slug
        .clone();
    let namespaced_model = format!("ns1/ns2/{known_slug}");

    let model_info = manager.get_model_info(&namespaced_model, &config).await;

    assert_eq!(model_info.slug, namespaced_model);
    assert!(model_info.used_fallback_model_metadata);
}

#[tokio::test]
async fn refresh_available_models_sorts_by_priority() {
    let remote_models = vec![
        remote_model("priority-low", "Low", /*priority*/ 1),
        remote_model("priority-high", "High", /*priority*/ 0),
    ];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");
    let cached_remote = manager.get_remote_models().await;
    assert_models_contain(&cached_remote, &remote_models);

    let available = manager.list_models(RefreshStrategy::OnlineIfUncached).await;
    let high_idx = available
        .iter()
        .position(|model| model.model == "priority-high")
        .expect("priority-high should be listed");
    let low_idx = available
        .iter()
        .position(|model| model.model == "priority-low")
        .expect("priority-low should be listed");
    assert!(
        high_idx < low_idx,
        "higher priority should be listed before lower priority"
    );
    assert_eq!(endpoint.fetch_count(), 1, "expected a single model fetch");
}

#[tokio::test]
async fn openai_catalog_requests_use_validated_compatibility_version() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "compat-version-model",
        "Compat Version",
        /*priority*/ 0,
    )]]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(
        endpoint.requested_versions(),
        vec![Some(crate::OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION.to_string())]
    );
}

#[tokio::test]
async fn non_openai_catalog_requests_do_not_use_openai_compatibility_version() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = Arc::new(TestModelsEndpoint {
        has_command_auth: true,
        uses_codex_backend: false,
        responses: Mutex::new(
            vec![vec![remote_model(
                "provider-model",
                "Provider Model",
                /*priority*/ 0,
            )]]
            .into(),
        ),
        fetch_count: AtomicUsize::new(0),
        requested_versions: Mutex::new(Vec::new()),
        fetch_gate: None,
        fail: false,
        etag: None,
    });
    let manager = OpenAiModelsManager::new_with_fallback_models(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        /*auth_manager*/ None,
        Vec::new(),
        ModelCachePolicy::Disabled,
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(endpoint.requested_versions(), vec![None]);
}

#[tokio::test]
async fn non_openai_etag_match_does_not_renew_shared_openai_cache() {
    let codex_home = tempdir().expect("temp dir");
    let writer_endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "openai-cached",
        "OpenAI Cached",
        /*priority*/ 0,
    )]]);
    let writer = openai_manager_for_tests(codex_home.path().to_path_buf(), writer_endpoint.clone());
    writer
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("OpenAI cache write succeeds");
    writer
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache timestamp mutation succeeds");

    let cache_path = codex_home.path().join("models_cache.json");
    let cache_before = std::fs::read(&cache_path).expect("OpenAI cache should exist");
    let endpoint = Arc::new(StaticEtagModelsEndpoint {
        models: vec![remote_model(
            "custom-provider-model",
            "Custom Provider",
            /*priority*/ 0,
        )],
        etag: "custom-etag".to_string(),
        fetch_count: AtomicUsize::new(0),
    });
    let manager = OpenAiModelsManager::new_with_fallback_models(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        /*auth_manager*/ None,
        Vec::new(),
        ModelCachePolicy::Disabled,
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("custom provider refresh succeeds");
    manager.refresh_if_new_etag("custom-etag".to_string()).await;

    assert_eq!(endpoint.fetch_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        std::fs::read(cache_path).expect("OpenAI cache should remain readable"),
        cache_before,
        "custom provider ETag matches must not renew or rewrite the shared OpenAI cache"
    );
}

#[tokio::test]
async fn openai_etag_match_does_not_renew_legacy_version_cache() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = Arc::new(StaticEtagModelsEndpoint {
        models: vec![remote_model(
            "openai-current",
            "OpenAI Current",
            /*priority*/ 0,
        )],
        etag: "openai-etag".to_string(),
        fetch_count: AtomicUsize::new(0),
    });
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("OpenAI cache write succeeds");
    manager
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| {
            cache.client_version = Some("0.0.0".to_string());
            cache.fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("legacy cache mutation succeeds");

    let cache_path = codex_home.path().join("models_cache.json");
    let cache_before = std::fs::read(&cache_path).expect("legacy cache should exist");

    manager.refresh_if_new_etag("openai-etag".to_string()).await;

    assert_eq!(endpoint.fetch_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        std::fs::read(cache_path).expect("legacy cache should remain readable"),
        cache_before,
        "same ETag must not renew a cache written for an incompatible client version"
    );
}

#[tokio::test]
async fn openai_catalog_fetch_failure_preserves_bundled_fallback() {
    let codex_home = tempdir().expect("temp dir");
    let expected = load_remote_models_from_file().expect("bundled models should parse");
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        Arc::new(FailingModelsEndpoint),
    );

    let catalog = manager.raw_model_catalog(RefreshStrategy::Online).await;

    assert_eq!(catalog.models, expected);
}

#[tokio::test]
async fn refresh_available_models_uses_remote_only_catalog_for_chatgpt_auth() {
    let remote_models = vec![remote_model(
        "chatgpt-visible-source-of-truth",
        "ChatGPT Visible",
        /*priority*/ 0,
    )];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(manager.get_remote_models().await, remote_models);
    assert_eq!(endpoint.fetch_count(), 1, "expected a single model fetch");
}

#[tokio::test]
async fn refresh_available_models_uses_cached_remote_only_catalog_for_chatgpt_auth() {
    let mut first = remote_model(
        "chatgpt-cached-source-of-truth",
        "ChatGPT Cached",
        /*priority*/ 0,
    );
    first.base_instructions = "cached base instructions ".repeat(512);
    first.additional_speed_tiers = vec!["priority".repeat(128)];
    first.service_tiers = vec![protocol::openai_models::ModelServiceTier {
        id: "priority".to_string(),
        name: "Priority".repeat(64),
        description: "priority tier ".repeat(256),
    }];
    first.model_messages = Some(protocol::openai_models::ModelMessages {
        instructions_template: Some("Use {{ personality }} ".repeat(256)),
        instructions_variables: Some(protocol::openai_models::ModelInstructionsVariables {
            personality_default: Some("default".repeat(128)),
            personality_friendly: Some("friendly".repeat(128)),
            personality_pragmatic: Some("pragmatic".repeat(128)),
        }),
    });
    let mut second = remote_model(
        "chatgpt-cached-second",
        "ChatGPT Cached Second",
        /*priority*/ 1,
    );
    second.base_instructions = "second cached instructions ".repeat(256);
    second.experimental_supported_tools = vec!["tool".repeat(256)];
    let remote_models = vec![first, second];
    let codex_home = tempdir().expect("temp dir");
    let fetch_endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let fetch_manager =
        openai_manager_for_tests(codex_home.path().to_path_buf(), fetch_endpoint.clone());

    fetch_manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");
    fetch_manager
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| cache.etag = Some("cached-etag".to_string()))
        .await
        .expect("cache etag should update");

    let cache_endpoint = TestModelsEndpoint::new(Vec::new());
    let cache_manager =
        openai_manager_for_tests(codex_home.path().to_path_buf(), cache_endpoint.clone());

    cache_manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("cached refresh succeeds");

    assert_eq!(cache_manager.get_remote_models().await, remote_models);
    assert_eq!(
        cache_manager.get_etag().await.as_deref(),
        Some("cached-etag")
    );
    assert_eq!(
        cache_endpoint.fetch_count(),
        0,
        "fresh cache should avoid a model fetch"
    );
}

#[tokio::test]
async fn get_model_info_uses_fallback_for_bundled_models_when_chatgpt_remote_is_authoritative() {
    let remote_models = vec![remote_model(
        "chatgpt-authoritative-model-info",
        "ChatGPT Model Info",
        /*priority*/ 0,
    )];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint);
    let bundled_slug = load_remote_models_from_file()
        .expect("bundled models should parse")
        .first()
        .expect("bundled models should contain at least one model")
        .slug
        .clone();

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    let model_info = manager
        .get_model_info(&bundled_slug, &ModelsManagerConfig::default())
        .await;

    assert_eq!(model_info.slug, bundled_slug);
    assert!(model_info.used_fallback_model_metadata);
}

#[tokio::test]
async fn refresh_available_models_preserves_bundled_catalog_for_empty_chatgpt_remote() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![Vec::new()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint);
    let expected = load_remote_models_from_file().expect("bundled models should parse");

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(manager.get_remote_models().await, expected);
}

#[tokio::test]
async fn refresh_available_models_merges_hidden_only_chatgpt_remote_with_bundled_catalog() {
    let hidden_remote = remote_model_with_visibility(
        "chatgpt-hidden-only",
        "ChatGPT Hidden",
        /*priority*/ 0,
        "hide",
    );
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![vec![hidden_remote.clone()]]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint);
    let mut expected = load_remote_models_from_file().expect("bundled models should parse");
    expected.push(hidden_remote);

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(manager.get_remote_models().await, expected);
}

#[tokio::test]
async fn refresh_available_models_keeps_merging_for_api_auth() {
    let remote_models = vec![remote_model(
        "api-auth-visible-remote",
        "API Auth Visible",
        /*priority*/ 0,
    )];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = Arc::new(TestModelsEndpoint {
        has_command_auth: true,
        uses_codex_backend: false,
        responses: Mutex::new(vec![remote_models.clone()].into()),
        fetch_count: AtomicUsize::new(0),
        requested_versions: Mutex::new(Vec::new()),
        fetch_gate: None,
        fail: false,
        etag: None,
    });
    let manager = openai_manager_for_tests_with_auth(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        Some(AuthManager::from_auth_for_testing(AuthMethod::from_api_key(
            "test-api-key",
        ))),
    );
    let mut expected = load_remote_models_from_file().expect("bundled models should parse");
    expected.extend(remote_models);

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    assert_eq!(manager.get_remote_models().await, expected);
    assert_eq!(endpoint.fetch_count(), 1, "expected a single model fetch");
}

#[tokio::test]
async fn refresh_available_models_uses_cache_when_fresh() {
    let remote_models = vec![remote_model("cached", "Cached", /*priority*/ 5)];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("first refresh succeeds");
    assert_models_contain(&manager.get_remote_models().await, &remote_models);

    // Second call should read from cache and avoid the network.
    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("cached refresh succeeds");
    assert_models_contain(&manager.get_remote_models().await, &remote_models);
    assert_eq!(
        endpoint.fetch_count(),
        1,
        "cache hit should avoid a second model fetch"
    );
}

#[tokio::test]
async fn refresh_available_models_refetches_when_cache_stale() {
    let initial_models = vec![remote_model("stale", "Stale", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let updated_models = vec![remote_model("fresh", "Fresh", /*priority*/ 9)];
    let endpoint = TestModelsEndpoint::new(vec![initial_models.clone(), updated_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");

    // Rewrite cache with an old timestamp so it is treated as stale.
    manager
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache manipulation succeeds");

    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("second refresh succeeds");
    manager.wait_for_background_refresh().await;
    assert_models_contain(&manager.get_remote_models().await, &updated_models);
    assert_eq!(
        endpoint.fetch_count(),
        2,
        "stale cache refresh should fetch models again"
    );
}

#[tokio::test]
async fn stale_cache_is_served_and_still_refreshed_when_remote_fails() {
    let cached_models = vec![remote_model("cached-astra", "Cached Astra", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let writer_endpoint = TestModelsEndpoint::new(vec![cached_models.clone()]);
    let writer = openai_manager_for_tests(codex_home.path().to_path_buf(), writer_endpoint);
    writer
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");

    // Expire the cache so only the stale fallback can serve it.
    writer
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache manipulation succeeds");

    // The remote catalog endpoint is down for every refresh.
    let failing_endpoint = TestModelsEndpoint::failing(Vec::new());
    let manager =
        openai_manager_for_tests(codex_home.path().to_path_buf(), failing_endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("stale fallback refresh succeeds");

    // The cached catalog is served immediately, including a model that only
    // exists in the cache (never in the bundled fallback).
    assert_models_contain(&manager.get_remote_models().await, &cached_models);

    // Serving stale data must still schedule a background refresh.
    wait_until(|| failing_endpoint.fetch_count() >= 1).await;
    manager.wait_for_background_refresh().await;
    assert!(
        failing_endpoint.fetch_count() >= 1,
        "a stale cache hit must still trigger a background refresh"
    );
    // The failed refresh must not drop the served stale catalog.
    assert_models_contain(&manager.get_remote_models().await, &cached_models);
}

#[tokio::test]
async fn stale_cache_with_mismatched_client_version_falls_back_to_bundled() {
    let cached_models = vec![remote_model("stale-version", "Stale Version", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let writer_endpoint = TestModelsEndpoint::new(vec![cached_models]);
    let writer = openai_manager_for_tests(codex_home.path().to_path_buf(), writer_endpoint);
    writer
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");
    writer
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| {
            cache.client_version = Some("0.0.1".to_string());
        })
        .await
        .expect("cache mutation succeeds");
    writer
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache manipulation succeeds");

    // Non-empty fallback keeps the miss on the background-refresh path.
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );
    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("refresh succeeds");

    assert!(
        !manager
            .get_remote_models()
            .await
            .iter()
            .any(|model| model.slug == "stale-version"),
        "a version-mismatched cache must not be served as stale"
    );
}

#[tokio::test]
async fn offline_serves_stale_cache_without_fetching() {
    let cached_models = vec![remote_model("offline-stale", "Offline Stale", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let writer_endpoint = TestModelsEndpoint::new(vec![cached_models.clone()]);
    let writer = openai_manager_for_tests(codex_home.path().to_path_buf(), writer_endpoint);
    writer
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");
    writer
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache manipulation succeeds");

    // A new manager over the same home sees the expired cache. `Offline` must
    // serve it without ever hitting the network.
    let offline_endpoint = TestModelsEndpoint::new(Vec::new());
    let offline =
        openai_manager_for_tests(codex_home.path().to_path_buf(), offline_endpoint.clone());
    let catalog = offline.raw_model_catalog(RefreshStrategy::Offline).await;

    assert_models_contain(&catalog.models, &cached_models);
    // Give any erroneously scheduled background refresh a chance to start.
    tokio::task::yield_now().await;
    assert_eq!(
        offline_endpoint.fetch_count(),
        0,
        "Offline must serve stale cache without fetching"
    );
}

#[tokio::test]
async fn missing_cache_falls_back_to_bundled_catalog() {
    let codex_home = tempdir().expect("temp dir");
    // No prior refresh, so no cache file exists on disk.
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );
    let expected = load_remote_models_from_file().expect("bundled models should parse");

    let catalog = manager.raw_model_catalog(RefreshStrategy::Offline).await;

    assert_eq!(
        catalog.models, expected,
        "a missing cache must fall back to the bundled catalog"
    );
}

#[tokio::test]
async fn stale_cache_with_mismatched_schema_falls_back_to_bundled() {
    let cached_models = vec![remote_model("stale-schema", "Stale Schema", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![cached_models]);
    let manager = provider_manager_for_tests(
        codex_home.path(),
        endpoint,
        Vec::new(),
        "traex",
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");
    manager
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| {
            cache.schema_version = Some(0);
        })
        .await
        .expect("cache mutation succeeds");
    manager
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache manipulation succeeds");

    // A fresh manager over the same home must reject the stale, mismatched entry.
    let reopened = provider_manager_for_tests(
        codex_home.path(),
        TestModelsEndpoint::new(Vec::new()),
        Vec::new(),
        "traex",
    );
    reopened
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("refresh succeeds");

    assert!(
        !reopened
            .get_remote_models()
            .await
            .iter()
            .any(|model| model.slug == "stale-schema"),
        "a schema-mismatched cache must not be served as stale"
    );
}

#[tokio::test]
async fn refresh_available_models_refetches_when_0_159_catalog_is_cached() {
    let initial_models = vec![remote_model("old", "Old", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let updated_models = vec![remote_model("new", "New", /*priority*/ 2)];
    let endpoint = TestModelsEndpoint::new(vec![initial_models.clone(), updated_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");

    manager
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| {
            cache.client_version = Some("0.159.1".to_string());
        })
        .await
        .expect("cache mutation succeeds");

    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("second refresh succeeds");
    manager.wait_for_background_refresh().await;
    assert_models_contain(&manager.get_remote_models().await, &updated_models);
    assert_eq!(
        endpoint.fetch_count(),
        2,
        "an older catalog must be refetched under the current compatibility contract"
    );
    assert_eq!(
        endpoint.requested_versions(),
        vec![
            Some(crate::OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION.to_string()),
            Some(crate::OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION.to_string()),
        ],
        "both initial and refreshed requests should use the catalog compatibility version"
    );
}

#[tokio::test]
async fn offline_refresh_rejects_0_159_catalog_without_fetching() {
    let cached_models = vec![remote_model("legacy", "Legacy", /*priority*/ 1)];
    let codex_home = tempdir().expect("temp dir");
    let writer_endpoint = TestModelsEndpoint::new(vec![cached_models]);
    let writer = openai_manager_for_tests(codex_home.path().to_path_buf(), writer_endpoint.clone());

    writer
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");
    writer
        .inner
        .cache_manager
        .mutate_cache_for_test(|cache| {
            cache.client_version = Some("0.159.1".to_string());
        })
        .await
        .expect("cache mutation succeeds");

    let offline_endpoint = TestModelsEndpoint::new(Vec::new());
    let offline =
        openai_manager_for_tests(codex_home.path().to_path_buf(), offline_endpoint.clone());
    let expected = load_remote_models_from_file().expect("bundled models should parse");

    let catalog = offline.raw_model_catalog(RefreshStrategy::Offline).await;

    assert_eq!(catalog.models, expected);
    assert_eq!(
        offline_endpoint.fetch_count(),
        0,
        "offline refresh must not fetch after rejecting a legacy cache"
    );
}

#[tokio::test]
async fn refresh_available_models_drops_removed_remote_models() {
    let initial_models = vec![remote_model(
        "remote-old",
        "Remote Old",
        /*priority*/ 1,
    )];
    let codex_home = tempdir().expect("temp dir");
    let refreshed_models = vec![remote_model(
        "remote-new",
        "Remote New",
        /*priority*/ 1,
    )];
    let endpoint = TestModelsEndpoint::new(vec![initial_models, refreshed_models]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("initial refresh succeeds");

    // Make the freshly written cache stale so the next lookup refreshes again.
    manager
        .inner
        .cache_manager
        .manipulate_cache_for_test(|fetched_at| {
            *fetched_at = Utc::now() - chrono::Duration::hours(1);
        })
        .await
        .expect("cache timestamp mutation succeeds");

    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("second refresh succeeds");
    manager.wait_for_background_refresh().await;

    let available = manager
        .try_list_models()
        .expect("models should be available");
    assert!(
        available.iter().any(|preset| preset.model == "remote-new"),
        "new remote model should be listed"
    );
    assert!(
        !available.iter().any(|preset| preset.model == "remote-old"),
        "removed remote model should not be listed"
    );
    assert_eq!(
        endpoint.fetch_count(),
        2,
        "second refresh should fetch models again"
    );
}

#[tokio::test]
async fn refresh_available_models_skips_network_without_chatgpt_auth() {
    let dynamic_slug = "dynamic-model-only-for-test-noauth";
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::without_refresh(vec![vec![remote_model(
        dynamic_slug,
        "No Auth",
        /*priority*/ 1,
    )]]);
    let manager = openai_manager_for_tests_with_auth(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        /*auth_manager*/ None,
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh should no-op without chatgpt auth");
    let cached_remote = manager.get_remote_models().await;
    assert!(
        !cached_remote
            .iter()
            .any(|candidate| candidate.slug == dynamic_slug),
        "remote refresh should be skipped without chatgpt auth"
    );
    assert_eq!(
        endpoint.fetch_count(),
        0,
        "endpoint that cannot refresh should avoid model fetches"
    );
}

#[derive(Debug)]
struct TestAuthAwareModelsEndpoint {
    auth_manager: Option<Arc<AuthManager>>,
    responses: Mutex<VecDeque<Vec<ModelInfo>>>,
    fetch_count: AtomicUsize,
}

impl TestAuthAwareModelsEndpoint {
    fn new(auth_manager: Option<Arc<AuthManager>>, responses: Vec<Vec<ModelInfo>>) -> Arc<Self> {
        Arc::new(Self {
            auth_manager,
            responses: Mutex::new(responses.into()),
            fetch_count: AtomicUsize::new(0),
        })
    }

    fn fetch_count(&self) -> usize {
        self.fetch_count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl ModelsEndpointClient for TestAuthAwareModelsEndpoint {
    fn has_command_auth(&self) -> bool {
        false
    }

    async fn uses_codex_backend(&self) -> bool {
        match self.auth_manager.as_ref() {
            Some(auth_manager) => auth_manager
                .auth()
                .await
                .as_ref()
                .is_some_and(AuthMethod::uses_codex_backend),
            None => false,
        }
    }

    async fn list_models(
        &self,
        _client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)> {
        self.fetch_count.fetch_add(1, Ordering::SeqCst);
        let models = self
            .responses
            .lock()
            .expect("responses lock should not be poisoned")
            .pop_front()
            .unwrap_or_default();
        Ok((models, None))
    }
}

#[tokio::test]
async fn refresh_available_models_skips_network_when_external_api_key_overrides_chatgpt_auth() {
    let dynamic_slug = "dynamic-model-only-for-test-external-api-key";
    let codex_home = tempdir().expect("temp dir");
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    auth_manager.set_external_auth(Arc::new(TestExternalApiKeyAuth));
    let endpoint = TestAuthAwareModelsEndpoint::new(
        Some(Arc::clone(&auth_manager)),
        vec![vec![remote_model(
            dynamic_slug,
            "External API Key",
            /*priority*/ 1,
        )]],
    );
    let manager = openai_manager_for_tests_with_auth(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        Some(auth_manager),
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh should no-op with API key auth");
    let cached_remote = manager.get_remote_models().await;

    assert!(
        !cached_remote
            .iter()
            .any(|candidate| candidate.slug == dynamic_slug),
        "remote refresh should be skipped when external API key auth is active"
    );
    assert_eq!(
        endpoint.fetch_count(),
        0,
        "endpoint should avoid model fetches when external API key auth is active"
    );
}

#[tokio::test]
async fn refresh_available_models_uses_cached_chatgpt_when_external_api_key_is_unresolved() {
    let dynamic_slug = "dynamic-model-only-for-test-unresolved-external-api-key";
    let codex_home = tempdir().expect("temp dir");
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    auth_manager.set_external_auth(Arc::new(TestUnresolvedExternalApiKeyAuth));
    let endpoint = TestAuthAwareModelsEndpoint::new(
        Some(Arc::clone(&auth_manager)),
        vec![vec![remote_model(
            dynamic_slug,
            "Unresolved External API Key",
            /*priority*/ 1,
        )]],
    );
    let manager = openai_manager_for_tests_with_auth(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        Some(auth_manager),
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh should fall back to cached ChatGPT auth");

    assert!(
        manager
            .get_remote_models()
            .await
            .iter()
            .any(|candidate| candidate.slug == dynamic_slug),
        "remote refresh should include models fetched with cached ChatGPT auth"
    );
    assert_eq!(
        endpoint.fetch_count(),
        1,
        "endpoint should fetch models when unresolved external API key falls back to ChatGPT auth"
    );
}

#[tokio::test]
async fn refresh_available_models_fetches_with_chatgpt_auth_tokens() {
    let dynamic_slug = "dynamic-model-only-for-test-chatgpt-auth-tokens";
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        dynamic_slug,
        "ChatGPT Auth Tokens",
        /*priority*/ 1,
    )]]);
    let auth = chatgpt_auth_tokens_for_tests(codex_home.path()).await;
    let manager = openai_manager_for_tests_with_auth(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        Some(AuthManager::from_auth_for_testing(auth)),
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh should fetch with ChatGPT auth tokens");

    assert!(
        manager
            .get_remote_models()
            .await
            .iter()
            .any(|candidate| candidate.slug == dynamic_slug),
        "remote refresh should include models fetched with ChatGPT auth tokens"
    );
    assert_eq!(
        endpoint.fetch_count(),
        1,
        "endpoint should fetch models with ChatGPT auth tokens"
    );
}

#[test]
fn build_available_models_picks_default_after_hiding_hidden_models() {
    let manager = static_manager_for_tests(ModelsResponse { models: Vec::new() });

    let hidden_model =
        remote_model_with_visibility("hidden", "Hidden", /*priority*/ 0, "hide");
    let visible_model =
        remote_model_with_visibility("visible", "Visible", /*priority*/ 1, "list");

    let expected_hidden = ModelPreset::from(hidden_model.clone());
    let mut expected_visible = ModelPreset::from(visible_model.clone());
    expected_visible.is_default = true;

    let available = manager.build_available_models(vec![hidden_model, visible_model]);

    assert_eq!(available, vec![expected_hidden, expected_visible]);
}

#[tokio::test]
async fn static_manager_reads_latest_auth_mode() {
    let auth_manager =
        AuthManager::from_auth_for_testing(AuthMethod::create_dummy_chatgpt_auth_for_testing());
    let chatgpt_only_model = {
        let mut model = remote_model("chatgpt-only", "ChatGPT Only", /*priority*/ 0);
        model.supported_in_api = false;
        model
    };
    let api_model = remote_model("api-model", "API Model", /*priority*/ 1);
    let manager = StaticModelsManager::new(
        model_provider_auth_manager(Some(Arc::clone(&auth_manager))),
        ModelsResponse {
            models: vec![chatgpt_only_model, api_model],
        },
    );

    let chatgpt_models = manager.list_models(RefreshStrategy::Online).await;
    assert_eq!(
        chatgpt_models
            .iter()
            .map(|model| model.model.as_str())
            .collect::<Vec<_>>(),
        vec!["chatgpt-only", "api-model"]
    );

    auth_manager.set_external_auth(Arc::new(TestExternalApiKeyAuth));
    let api_models = manager.list_models(RefreshStrategy::Online).await;

    assert_eq!(
        api_models
            .iter()
            .map(|model| model.model.as_str())
            .collect::<Vec<_>>(),
        vec!["api-model"]
    );
}

#[test]
fn bundled_models_json_roundtrips() {
    let response = crate::bundled_models_response()
        .unwrap_or_else(|err| panic!("bundled models.json should parse: {err}"));

    let serialized =
        serde_json::to_string(&response).expect("bundled models.json should serialize");
    let roundtripped: ModelsResponse =
        serde_json::from_str(&serialized).expect("serialized models.json should deserialize");

    assert_eq!(
        response, roundtripped,
        "bundled models.json should round trip through serde"
    );
    assert!(
        !response.models.is_empty(),
        "bundled models.json should contain at least one model"
    );

    let visible_models = response
        .models
        .iter()
        .filter(|model| model.visibility == ModelVisibility::List)
        .collect::<Vec<_>>();
    let visible_slugs = visible_models
        .iter()
        .map(|model| model.slug.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        &visible_slugs[..4],
        ["gpt-6-astra", "gpt-6.1-sol", "gpt-6-sol", "gpt-6-luna"]
    );

    let available = build_available_models(response.models, /*uses_codex_backend*/ true);
    assert_eq!(
        available.first().map(|model| model.model.as_str()),
        Some("gpt-6.1-sol"),
        "official priority should make GPT-6.1 Sol the bundled default"
    );
    let gpt_6_1 = available
        .iter()
        .find(|model| model.model == "gpt-6.1-sol")
        .expect("bundled catalog should list GPT-6.1 Sol");
    assert!(gpt_6_1.show_in_picker);
    assert!(gpt_6_1.supported_in_api);
    assert!(gpt_6_1.is_default);
    assert_eq!(gpt_6_1.default_reasoning_effort, ReasoningEffort::LOW);
    assert_eq!(
        gpt_6_1
            .supported_reasoning_efforts
            .iter()
            .map(|preset| preset.effort.clone())
            .collect::<Vec<_>>(),
        vec![
            ReasoningEffort::LOW,
            ReasoningEffort::MEDIUM,
            ReasoningEffort::HIGH,
            ReasoningEffort::XHIGH,
            ReasoningEffort::MAX,
            ReasoningEffort::ULTRA,
        ]
    );
    for legacy_slug in ["gpt-6-astra", "gpt-6-sol", "gpt-6-luna"] {
        assert!(
            available.iter().any(|model| model.model == legacy_slug),
            "bundled catalog should preserve {legacy_slug}"
        );
    }
}

/// Poll until `condition` holds, yielding so a spawned refresh can make progress.
async fn wait_until(mut condition: impl FnMut() -> bool) {
    for _ in 0..2_000 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("condition was not met before the deadline");
}

#[tokio::test]
async fn online_if_uncached_serves_catalog_without_waiting_for_the_network() {
    let remote_models = vec![remote_model("served-from-memory", "Served", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let (endpoint, gate) = TestModelsEndpoint::gated(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    // With a bundled fallback already in memory the lookup must not block on a fetch
    // that we deliberately keep open.
    let available = tokio::time::timeout(
        Duration::from_secs(5),
        manager.list_models(RefreshStrategy::OnlineIfUncached),
    )
    .await
    .expect("lookup must not block on the network");
    assert!(!available.is_empty(), "bundled catalog should be servable");

    // The refresh still happens in the background once the network returns. Wait
    // for the spawned task to actually issue its fetch before releasing the gate.
    wait_until(|| endpoint.fetch_count() == 1).await;
    gate.add_permits(1);
    manager.wait_for_background_refresh().await;
    assert_models_contain(&manager.get_remote_models().await, &remote_models);
    assert_eq!(endpoint.fetch_count(), 1, "background refresh should fetch once");
}

#[tokio::test]
async fn concurrent_online_if_uncached_lookups_share_one_refresh() {
    let remote_models = vec![remote_model("single-flight", "Single Flight", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let (endpoint, gate) = TestModelsEndpoint::gated(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    for _ in 0..8 {
        manager
            .list_models(RefreshStrategy::OnlineIfUncached)
            .await;
    }
    wait_until(|| endpoint.fetch_count() == 1).await;

    gate.add_permits(1);
    manager.wait_for_background_refresh().await;

    assert_eq!(
        endpoint.fetch_count(),
        1,
        "concurrent lookups must coalesce into a single network refresh"
    );
    assert_models_contain(&manager.get_remote_models().await, &remote_models);
}

#[tokio::test]
async fn refresh_failure_keeps_serving_the_bundled_catalog() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::failing(Vec::new());
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());
    let expected = load_remote_models_from_file().expect("bundled models should parse");

    let available = manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;
    manager.wait_for_background_refresh().await;

    assert_eq!(endpoint.fetch_count(), 1, "a failing refresh is still attempted once");
    assert!(!available.is_empty(), "lookup must succeed despite the failed refresh");
    assert_eq!(
        manager.get_remote_models().await,
        expected,
        "a failed refresh must not clear the bundled catalog"
    );

    // The next lookup retries instead of assuming the catalog is current.
    manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;
    wait_until(|| endpoint.fetch_count() == 2).await;
}

#[tokio::test]
async fn empty_catalog_still_fetches_inline_for_online_if_uncached() {
    let remote_models = vec![remote_model("only-after-fetch", "Only After Fetch", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let manager = OpenAiModelsManager::new_with_fallback_models(
        codex_home.path().to_path_buf(),
        endpoint.clone(),
        /*auth_manager*/ None,
        Vec::new(),
        ModelCachePolicy::Disabled,
    );

    manager
        .refresh_available_models(RefreshStrategy::OnlineIfUncached)
        .await
        .expect("refresh succeeds");

    assert_eq!(
        manager.get_remote_models().await,
        remote_models,
        "an empty catalog has nothing to serve, so the fetch must be awaited"
    );
    assert_eq!(endpoint.fetch_count(), 1);
}

#[tokio::test]
async fn successful_remote_refresh_records_slugs_for_provider() {
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![vec![
        remote_model("fresh-a", "Fresh A", /*priority*/ 0),
        remote_model("fresh-b", "Fresh B", /*priority*/ 1),
    ]]);
    let manager = provider_manager_for_tests(
        codex_home.path(),
        endpoint.clone(),
        Vec::new(),
        "traex",
    );

    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    let snapshot = crate::remote_catalog::take_remote_model_catalog(codex_home.path(), "traex")
        .expect("successful remote refresh must be recorded");
    assert_eq!(snapshot.slugs, vec!["fresh-a", "fresh-b"]);
    assert!(
        crate::remote_catalog::take_remote_model_catalog(codex_home.path(), "other").is_none()
    );
}

#[tokio::test]
async fn failed_or_empty_remote_refresh_does_not_record_slugs() {
    let codex_home = tempdir().expect("temp dir");
    let failing = TestModelsEndpoint::failing(vec![]);
    let failing_manager = provider_manager_for_tests(
        codex_home.path(),
        failing,
        Vec::new(),
        "traex",
    );
    failing_manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect_err("failing endpoint must not record a catalog");
    assert!(
        crate::remote_catalog::take_remote_model_catalog(codex_home.path(), "traex").is_none()
    );

    let empty = TestModelsEndpoint::new(vec![vec![]]);
    let empty_manager = provider_manager_for_tests(
        codex_home.path(),
        empty,
        Vec::new(),
        "traex",
    );
    empty_manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("empty response is still a successful refresh");
    assert!(
        crate::remote_catalog::take_remote_model_catalog(codex_home.path(), "traex").is_none(),
        "an empty remote list is not proof that every configured model disappeared"
    );
}

fn provider_manager_for_tests(
    codex_home: &std::path::Path,
    endpoint: Arc<dyn ModelsEndpointClient>,
    fallback_models: Vec<ModelInfo>,
    provider: &str,
) -> OpenAiModelsManager {
    provider_manager_for_tests_with_capability_catalog(
        codex_home,
        endpoint,
        fallback_models,
        provider,
        // Tests here model sparse-default providers (traex/deepseek), whose
        // catalogs carry the capability bits the cache schema describes.
        /*capability_bearing_catalog*/
        true,
    )
}

fn provider_manager_for_tests_with_capability_catalog(
    codex_home: &std::path::Path,
    endpoint: Arc<dyn ModelsEndpointClient>,
    fallback_models: Vec<ModelInfo>,
    provider: &str,
    capability_bearing_catalog: bool,
) -> OpenAiModelsManager {
    OpenAiModelsManager::new_for_provider(
        codex_home.to_path_buf(),
        endpoint,
        /*auth_manager*/ None,
        fallback_models,
        ModelCachePolicy::Enabled,
        Some(provider),
        capability_bearing_catalog,
    )
}

#[tokio::test]
async fn provider_scoped_cache_is_not_shared_between_providers() {
    let codex_home = tempdir().expect("temp dir");
    let traex_endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "traex-only",
        "Traex",
        /*priority*/ 0,
    )]]);
    let traex = provider_manager_for_tests(
        codex_home.path(),
        traex_endpoint.clone(),
        Vec::new(),
        "traex",
    );
    traex
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("traex refresh succeeds");

    // A different provider must neither read nor be poisoned by traex's cache.
    let deepseek_endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "deepseek-only",
        "DeepSeek",
        /*priority*/ 0,
    )]]);
    // Non-empty fallback keeps the lookup off the inline-fetch path, so the
    // fetch count below proves the cache really missed.
    let deepseek = provider_manager_for_tests(
        codex_home.path(),
        deepseek_endpoint.clone(),
        vec![remote_model(
            "deepseek-configured",
            "Configured",
            /*priority*/ 0,
        )],
        "deepseek",
    );
    let served = deepseek
        .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
        .await;

    // The fallback made this a background refresh, so wait for it to land.
    wait_until(|| deepseek_endpoint.fetch_count() == 1).await;
    // `fetch_count` only proves the request was issued; the cache file is
    // written after the response is applied.
    deepseek.wait_for_background_refresh().await;
    assert_eq!(
        deepseek_endpoint.fetch_count(),
        1,
        "deepseek must not be satisfied by traex's cache entry"
    );
    assert!(
        served.models.iter().all(|model| model.slug != "traex-only"),
        "traex models must never be served to deepseek"
    );

    // Each provider keeps its own file.
    assert!(codex_home.path().join("models_cache.traex.json").exists());
    assert!(
        codex_home
            .path()
            .join("models_cache.deepseek.json")
            .exists()
    );
    assert!(
        !codex_home.path().join("models_cache.json").exists(),
        "scoped providers must not write the shared OpenAI cache"
    );

    // The persisted entry must carry its provider identity, not just the file name.
    let traex_cache: serde_json::Value = serde_json::from_slice(
        &std::fs::read(codex_home.path().join("models_cache.traex.json")).expect("traex cache"),
    )
    .expect("traex cache json");
    assert_eq!(traex_cache["provider"], serde_json::json!("traex"));
}

#[tokio::test]
async fn scoped_provider_ignores_legacy_unscoped_cache_file() {
    let codex_home = tempdir().expect("temp dir");
    // Legacy OpenAI-shaped cache written before provider scoping: no provider field.
    let legacy = serde_json::json!({
        "fetched_at": Utc::now(),
        "client_version": "0.169.0",
        "models": [remote_model("openai-only", "OpenAI", /*priority*/ 0)],
    });
    std::fs::write(
        codex_home.path().join("models_cache.json"),
        serde_json::to_vec(&legacy).expect("legacy cache json"),
    )
    .expect("write legacy cache");

    let endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "provider-model",
        "Provider",
        /*priority*/ 0,
    )]]);
    let manager =
        provider_manager_for_tests(codex_home.path(), endpoint.clone(), Vec::new(), "traex");
    let catalog = manager
        .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
        .await;

    assert!(
        catalog
            .models
            .iter()
            .all(|model| model.slug != "openai-only"),
        "a legacy unscoped cache must never be served to a scoped provider"
    );
    assert_eq!(
        endpoint.fetch_count(),
        1,
        "scoped provider must fetch instead"
    );
}

/// An upgrade must not keep serving a cache entry written before capability
/// bits were persisted. Such an entry says `supports_reasoning_summaries =
/// false`, which would silently drop the user's configured reasoning effort on
/// the first turn again.
#[tokio::test]
async fn scoped_provider_discards_pre_capability_cache_schema() {
    let codex_home = tempdir().expect("temp dir");
    // Shape written by the previous release: provider-scoped, still fresh, but
    // with no schema version and capability bits disabled.
    let mut stale_model = remote_model("DeepSeek-V4.1-Flash", "Stale", /*priority*/ 0);
    stale_model.supports_reasoning_summaries = false;
    stale_model.supports_parallel_tool_calls = false;
    let legacy = serde_json::json!({
        "fetched_at": Utc::now(),
        "provider": "deepseek",
        "models": [stale_model],
    });
    std::fs::write(
        codex_home.path().join("models_cache.deepseek.json"),
        serde_json::to_vec(&legacy).expect("legacy provider cache json"),
    )
    .expect("write legacy provider cache");

    // The refetched catalog must advertise reasoning support, so the test can
    // prove the upgrade path actually restores the capability bit.
    let mut refetched = remote_model("deepseek-flash", "DeepSeek", /*priority*/ 0);
    refetched.supports_reasoning_summaries = true;
    refetched.supports_parallel_tool_calls = true;
    let endpoint = TestModelsEndpoint::new(vec![vec![refetched]]);
    let manager =
        provider_manager_for_tests(codex_home.path(), endpoint.clone(), Vec::new(), "deepseek");
    let catalog = manager
        .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
        .await;

    assert_eq!(
        endpoint.fetch_count(),
        1,
        "a pre-schema cache entry must be treated as a miss and refetched"
    );
    // Exactly the refetched catalog, never the stale entry.
    assert_eq!(
        catalog
            .models
            .iter()
            .map(|model| model.slug.as_str())
            .collect::<Vec<_>>(),
        vec!["deepseek-flash"],
        "the stale entry must be replaced by the refetched catalog"
    );
    let served = &catalog.models[0];
    assert!(
        served.supports_reasoning_summaries,
        "an upgrade must restore reasoning support on the first turn"
    );
    assert!(served.supports_parallel_tool_calls);
}

/// Providers whose catalog does not carry these capability bits must not lose
/// their cache on upgrade: the schema requirement is scoped, not global.
#[tokio::test]
async fn non_capability_provider_keeps_pre_schema_cache() {
    let codex_home = tempdir().expect("temp dir");
    let legacy = serde_json::json!({
        "fetched_at": Utc::now(),
        "provider": "ark",
        "models": [remote_model("ark-cached", "Ark", /*priority*/ 0)],
    });
    std::fs::write(
        codex_home.path().join("models_cache.ark.json"),
        serde_json::to_vec(&legacy).expect("legacy provider cache json"),
    )
    .expect("write legacy provider cache");

    let endpoint = TestModelsEndpoint::new(Vec::new());
    let manager = provider_manager_for_tests_with_capability_catalog(
        codex_home.path(),
        endpoint.clone(),
        Vec::new(),
        "ark",
        /*capability_bearing_catalog*/ false,
    );
    let catalog = manager
        .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
        .await;

    assert_eq!(
        endpoint.fetch_count(),
        0,
        "a provider without capability-bearing catalogs must keep its cache"
    );
    assert!(
        catalog
            .models
            .iter()
            .any(|model| model.slug == "ark-cached"),
        "the pre-schema cache must still be served"
    );
}

#[tokio::test]
async fn scoped_provider_cache_is_visible_to_the_next_session() {
    let codex_home = tempdir().expect("temp dir");
    let first_endpoint = TestModelsEndpoint::new(vec![vec![remote_model(
        "cached-for-next-session",
        "Cached",
        /*priority*/ 0,
    )]]);
    let first = provider_manager_for_tests(
        codex_home.path(),
        first_endpoint.clone(),
        Vec::new(),
        "traex",
    );
    first
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("first refresh succeeds");

    // The next session builds a fresh manager from the same codex home.
    let next_endpoint = TestModelsEndpoint::new(Vec::new());
    let next = provider_manager_for_tests(
        codex_home.path(),
        next_endpoint.clone(),
        Vec::new(),
        "traex",
    );
    let catalog = next
        .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
        .await;

    assert_eq!(
        next_endpoint.fetch_count(),
        0,
        "a fresh session must serve the persisted provider cache without a fetch"
    );
    assert!(
        catalog
            .models
            .iter()
            .any(|model| model.slug == "cached-for-next-session")
    );
}

#[tokio::test]
async fn scoped_provider_with_fallback_does_not_block_and_retries_after_failure() {
    let codex_home = tempdir().expect("temp dir");
    let fallback = vec![remote_model(
        "configured",
        "Configured",
        /*priority*/ 0,
    )];
    let endpoint = TestModelsEndpoint::failing(Vec::new());
    let manager = provider_manager_for_tests(
        codex_home.path(),
        endpoint.clone(),
        fallback.clone(),
        "traex",
    );

    let served = tokio::time::timeout(
        Duration::from_secs(2),
        manager.list_models(RefreshStrategy::OnlineIfUncached),
    )
    .await
    .expect("fallback must be served without waiting");
    assert!(served.iter().any(|preset| preset.model == "configured"));

    manager.wait_for_background_refresh().await;
    assert_eq!(
        endpoint.fetch_count(),
        1,
        "a failed refresh is still attempted"
    );
    assert_eq!(
        manager.get_remote_models().await,
        fallback,
        "a failed refresh must not clear the configured fallback"
    );

    // The next lookup retries instead of assuming the catalog is current.
    manager.list_models(RefreshStrategy::OnlineIfUncached).await;
    wait_until(|| endpoint.fetch_count() == 2).await;
}

#[tokio::test]
async fn scoped_provider_concurrent_lookups_share_one_refresh() {
    let codex_home = tempdir().expect("temp dir");
    let fallback = vec![remote_model(
        "configured",
        "Configured",
        /*priority*/ 0,
    )];
    let (endpoint, gate) = TestModelsEndpoint::gated(vec![vec![remote_model(
        "remote", "Remote", /*priority*/ 0,
    )]]);
    let manager =
        provider_manager_for_tests(codex_home.path(), endpoint.clone(), fallback, "traex");

    for _ in 0..8 {
        manager.list_models(RefreshStrategy::OnlineIfUncached).await;
    }
    wait_until(|| endpoint.fetch_count() == 1).await;
    gate.add_permits(1);
    manager.wait_for_background_refresh().await;

    assert_eq!(
        endpoint.fetch_count(),
        1,
        "concurrent new sessions must coalesce into one provider refresh"
    );
}

#[test]
fn provider_cache_path_sanitizes_provider_identity() {
    let home = PathBuf::from("/tmp/codex-home");

    // OpenAI keeps the historical unscoped file.
    assert_eq!(
        model_cache_path(&home, None),
        home.join("models_cache.json")
    );
    assert_eq!(
        model_cache_path(&home, Some("traex")),
        home.join("models_cache.traex.json")
    );

    // Path separators and traversal segments must not escape the home dir.
    for hostile in ["../escape", "a/b", "..", "a b:c"] {
        let path = model_cache_path(&home, Some(hostile));
        assert_eq!(
            path.parent(),
            Some(home.as_path()),
            "path escaped for {hostile}"
        );
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("models_cache.") && name.ends_with(".json")),
            "unexpected cache file name for {hostile}"
        );
    }

    // Providers that only differ by a sanitized character must not collide.
    assert_ne!(
        model_cache_path(&home, Some("a.b")),
        model_cache_path(&home, Some("a_b"))
    );
}

#[tokio::test]
async fn remote_catalog_metadata_wins_over_fallback_metadata() {
    let codex_home = tempdir().expect("temp dir");
    // The fallback claims 500K, but the provider reports 200K for the same slug.
    let mut fallback = remote_model("shared-slug", "Fallback", /*priority*/ 0);
    fallback.context_window = Some(500_000);
    fallback.max_context_window = Some(500_000);
    let mut remote = remote_model("shared-slug", "Remote", /*priority*/ 0);
    remote.context_window = Some(200_000);
    remote.max_context_window = Some(200_000);

    let endpoint = TestModelsEndpoint::new(vec![vec![remote]]);
    let manager =
        provider_manager_for_tests(codex_home.path(), endpoint.clone(), vec![fallback], "traex");
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("refresh succeeds");

    let models = manager.get_remote_models().await;
    let shared = models
        .iter()
        .find(|model| model.slug == "shared-slug")
        .expect("shared slug present");
    assert_eq!(
        shared.context_window,
        Some(200_000),
        "fallback metadata must never overwrite the provider's real context window"
    );
    assert_eq!(shared.max_context_window, Some(200_000));
}

fn provider_info_for_tests() -> model_service_api::ModelProviderInfo {
    model_service_api::ModelProviderInfo {
        name: "mock".into(),
        base_url: Some("https://example.invalid/v1".into()),
        env_key: None,
        env_key_instructions: None,
        experimental_bearer_token: None,
        auth: None,
        aws: None,
        wire_api: model_service_api::WireApi::Responses,
        query_params: None,
        http_headers: None,
        env_http_headers: None,
        request_max_retries: Some(0),
        request_retry_base_delay_ms: None,
        request_retry_max_delay_ms: None,
        stream_max_retries: Some(0),
        stream_idle_timeout_ms: Some(5_000),
        websocket_connect_timeout_ms: None,
        requires_openai_auth: false,
        supports_websockets: false,
        request_compression: Default::default(),
    }
}

fn model_service_for_tests(
    _codex_home: &Path,
    models_manager: OpenAiModelsManager,
) -> crate::ModelService {
    model_service_with_overrides_for_tests(models_manager, Vec::new())
}

fn model_service_with_overrides_for_tests(
    models_manager: OpenAiModelsManager,
    model_metadata_overrides: Vec<model_service_api::ModelMetadataOverride>,
) -> crate::ModelService {
    model_service_with_overrides_and_context_window_for_tests(
        models_manager,
        model_metadata_overrides,
        /*model_context_window*/ None,
    )
}

fn model_service_with_overrides_and_context_window_for_tests(
    models_manager: OpenAiModelsManager,
    model_metadata_overrides: Vec<model_service_api::ModelMetadataOverride>,
    model_context_window: Option<i64>,
) -> crate::ModelService {
    let provider = provider_info_for_tests();
    crate::ModelService::new(crate::deps::ModelServiceDeps {
        models_manager: Arc::new(models_manager),
        model_catalog_provider_id: provider.name.clone(),
        api_runtime_factory: Arc::new(crate::DefaultApiRuntimeFactory::default()),
        provider_auth_manager: None,
        model_provider_factory: Arc::new(crate::DefaultModelProviderFactory),
        default_provider: Some(provider.clone()),
        providers_by_id: std::collections::HashMap::from([(provider.name.clone(), provider)]),
        model_context_window,
        tool_output_token_limit: None,
        base_instructions: None,
        personality_enabled: false,
        model_metadata_overrides,
        model_supports_reasoning_summaries: None,
        attestation_provider: None,
    })
}

/// The global `model_context_window` config override must reach the runtime
/// catalog path: a catalog model with a smaller advertised window resolves to
/// the configured value, and an over-limit value still clamps to the catalog
/// `max_context_window`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_model_info_applies_global_model_context_window_override() {
    use model_service_api::ModelServiceApi;

    let codex_home = tempdir().expect("temp dir");
    let mut catalog = remote_model("shared-model", "Shared", /*priority*/ 0);
    catalog.context_window = Some(200_000);
    catalog.max_context_window = Some(1_000_000);
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(vec![vec![catalog]]),
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("catalog refresh succeeds");

    let service = model_service_with_overrides_and_context_window_for_tests(
        manager.clone(),
        Vec::new(),
        Some(500_000),
    );
    let model_info = service
        .get_model_info("shared-model")
        .await
        .expect("global override must resolve");
    assert_eq!(model_info.context_window, Some(500_000));
    assert_eq!(model_info.max_context_window, Some(1_000_000));
    assert_eq!(model_info.resolved_context_window(), Some(500_000));

    let over_limit = model_service_with_overrides_and_context_window_for_tests(
        manager,
        Vec::new(),
        Some(2_000_000),
    );
    let clamped = over_limit
        .get_model_info("shared-model")
        .await
        .expect("global override above the limit clamps instead of failing");
    assert_eq!(clamped.context_window, Some(1_000_000));
    assert_eq!(clamped.resolved_context_window(), Some(1_000_000));
}

/// The runtime path must scope the configured window by provider: the same slug
/// can be configured under two providers, and this service only serves one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_model_info_ignores_another_providers_override_for_the_same_model() {
    use model_service_api::ModelMetadataOverride;
    use model_service_api::ModelServiceApi;

    let codex_home = tempdir().expect("temp dir");
    let mut catalog = remote_model("shared-model", "Shared", /*priority*/ 0);
    catalog.max_context_window = Some(1_048_576);
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(vec![vec![catalog]]),
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("catalog refresh succeeds");

    // Provider "other" configured the same slug above the limit; this service's
    // provider ("mock") configured a legal value.
    let service = model_service_with_overrides_for_tests(
        manager,
        vec![
            ModelMetadataOverride {
                model: "shared-model".to_string(),
                provider: Some("other".to_string()),
                context_window: Some(2_000_000),
                ..Default::default()
            },
            ModelMetadataOverride {
                model: "shared-model".to_string(),
                provider: Some("mock".to_string()),
                context_window: Some(500_000),
                ..Default::default()
            },
        ],
    );

    let model_info = service
        .get_model_info("shared-model")
        .await
        .expect("the other provider's over-limit window must not fail this provider");
    assert_eq!(model_info.context_window, Some(500_000));
    assert_eq!(model_info.max_context_window, Some(1_048_576));
}

/// And this provider's own over-limit value is still rejected.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_model_info_rejects_this_providers_over_limit_window() {
    use model_service_api::ModelMetadataOverride;
    use model_service_api::ModelServiceApi;

    let codex_home = tempdir().expect("temp dir");
    let mut catalog = remote_model("shared-model", "Shared", /*priority*/ 0);
    catalog.max_context_window = Some(1_048_576);
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(vec![vec![catalog]]),
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("catalog refresh succeeds");

    let service = model_service_with_overrides_for_tests(
        manager,
        vec![ModelMetadataOverride {
            model: "shared-model".to_string(),
            provider: Some("mock".to_string()),
            context_window: Some(2_000_000),
            ..Default::default()
        }],
    );

    let error = service
        .get_model_info("shared-model")
        .await
        .expect_err("an over-limit window must be rejected");
    assert!(
        error
            .to_string()
            .contains("context_window 2000000 exceeds max_context_window 1048576"),
        "unexpected error: {error}"
    );
}

/// A provider with no catalog (`ark`, `modelhub`) never learns a model's real
/// limit, so a configured window must pass through instead of being judged
/// against the 272K placeholder in the fallback metadata.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_model_info_passes_configured_window_when_the_model_has_no_catalog_entry() {
    use model_service_api::ModelMetadataOverride;
    use model_service_api::ModelServiceApi;

    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::without_refresh(Vec::new());
    let manager = OpenAiModelsManager::new_with_fallback_models(
        codex_home.path().to_path_buf(),
        endpoint,
        /*auth_manager*/ None,
        Vec::new(),
        ModelCachePolicy::Disabled,
    );
    let service = model_service_with_overrides_for_tests(
        manager,
        vec![ModelMetadataOverride {
            model: "ark-unknown".to_string(),
            provider: Some("mock".to_string()),
            context_window: Some(500_000),
            ..Default::default()
        }],
    );

    let model_info = service
        .get_model_info("ark-unknown")
        .await
        .expect("an unknown limit must not reject a configured window");
    assert!(model_info.used_fallback_model_metadata);
    assert_eq!(model_info.context_window, Some(500_000));
}

/// The mirror case: when the limit *is* authoritative — here a sparse-default
/// provider's configured fallback catalog — an over-limit window is still
/// rejected. Guards against the unknown-limit exemption swallowing real limits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_model_info_rejects_over_limit_window_from_sparse_fallback_catalog() {
    use model_service_api::ModelMetadataOverride;
    use model_service_api::ModelServiceApi;

    let codex_home = tempdir().expect("temp dir");
    let overrides = vec![ModelMetadataOverride {
        model: "deepseek-flash".to_string(),
        provider: Some("mock".to_string()),
        context_window: Some(2_000_000),
        ..Default::default()
    }];
    let fallback = crate::provider_runtime::configured_fallback_models(
        "deepseek",
        crate::provider_runtime::sparse_model_defaults_for_tests("deepseek").as_ref(),
        &[ModelMetadataOverride {
            model: "deepseek-flash".to_string(),
            provider: Some("deepseek".to_string()),
            context_window: None,
            ..Default::default()
        }],
    );
    assert!(!fallback[0].used_fallback_model_metadata);

    let manager = OpenAiModelsManager::new_with_fallback_models(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::without_refresh(Vec::new()),
        /*auth_manager*/ None,
        fallback,
        ModelCachePolicy::Disabled,
    );
    let service = model_service_with_overrides_for_tests(manager, overrides);

    let error = service
        .get_model_info("deepseek-flash")
        .await
        .expect_err("an authoritative sparse limit must still reject an over-limit window");
    assert!(
        error
            .to_string()
            .contains("context_window 2000000 exceeds max_context_window 1048576"),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn resolve_default_model_without_config_model_uses_bundled_catalog_on_cold_cache() {
    use model_service_api::ModelSelectionPolicy;
    use model_service_api::ModelServiceApi;
    use model_service_api::ResolveDefaultModelRequest;

    let remote_models = vec![remote_model("resolved-after-refresh", "Resolved", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let (endpoint, gate) = TestModelsEndpoint::gated(vec![remote_models]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());
    let service = model_service_for_tests(codex_home.path(), manager);

    let resolved = tokio::time::timeout(
        Duration::from_secs(5),
        service.resolve_default_model(ResolveDefaultModelRequest {
            selection: ModelSelectionPolicy {
                requested_model: None,
                provider_hint: None,
                allow_default_fallback: true,
                refresh: model_service_api::ModelCatalogRefresh::OnlineIfUncached,
            },
        }),
    )
    .await
    .expect("default resolution must not block on the network")
    .expect("default resolution should succeed");

    let resolved = resolved.expect("a bundled default model must resolve with an empty config model");
    assert!(
        !resolved.model.is_empty(),
        "resolved default model must not be empty"
    );

    gate.add_permits(1);
}

#[tokio::test]
async fn background_refresh_persists_catalog_for_the_next_manager() {
    // `/models` builds a short-lived manager per call, so the only channel from a
    // background refresh to the next lookup is the on-disk cache. Prove the refresh
    // writes it and a fresh manager then serves the new models without another fetch.
    let remote_models = vec![remote_model("persisted-model", "Persisted", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let endpoint = TestModelsEndpoint::new(vec![remote_models.clone()]);
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;
    wait_until(|| endpoint.fetch_count() == 1).await;
    manager.wait_for_background_refresh().await;

    let next_endpoint = TestModelsEndpoint::new(Vec::new());
    let next_manager =
        openai_manager_for_tests(codex_home.path().to_path_buf(), next_endpoint.clone());
    let available = next_manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;

    assert!(
        available.iter().any(|preset| preset.model == "persisted-model"),
        "the next manager should serve the persisted background result"
    );
    assert_eq!(
        next_endpoint.fetch_count(),
        0,
        "a fresh cache written by the background refresh must avoid another fetch"
    );
}

#[tokio::test]
async fn refresh_if_new_etag_reuses_a_just_completed_background_refresh() {
    // The bootstrap background refresh and the first ModelsEtag event can overlap.
    // Once the background refresh applies this ETag, the etag path must not wait on
    // the lock and then fetch a second time.
    let remote_models = vec![remote_model("etag-model", "Etag", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let (endpoint, gate) = TestModelsEndpoint::gated_with_etag(vec![remote_models.clone()], "etag-1");
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;
    wait_until(|| endpoint.fetch_count() == 1).await;
    gate.add_permits(1);
    manager.wait_for_background_refresh().await;

    manager.refresh_if_new_etag("etag-1".to_string()).await;

    assert_eq!(
        endpoint.fetch_count(),
        1,
        "a matching ETag from the finished background refresh must not trigger another fetch"
    );
}

#[tokio::test]
async fn refresh_if_new_etag_waits_for_an_in_flight_refresh_instead_of_refetching() {
    // Call the etag path while the bootstrap refresh still holds the lock and has not
    // applied its ETag yet. It must block on the lock, observe the applied ETag, and
    // return without a second fetch.
    let remote_models = vec![remote_model("etag-inflight", "Etag Inflight", /*priority*/ 0)];
    let codex_home = tempdir().expect("temp dir");
    let (endpoint, gate) = TestModelsEndpoint::gated_with_etag(vec![remote_models], "etag-2");
    let manager = openai_manager_for_tests(codex_home.path().to_path_buf(), endpoint.clone());

    manager
        .list_models(RefreshStrategy::OnlineIfUncached)
        .await;
    wait_until(|| endpoint.fetch_count() == 1).await;

    let etag_manager = manager.clone();
    let etag_task = tokio::spawn(async move {
        etag_manager.refresh_if_new_etag("etag-2".to_string()).await;
    });
    tokio::task::yield_now().await;

    gate.add_permits(1);
    etag_task.await.expect("etag task should finish");
    manager.wait_for_background_refresh().await;

    assert_eq!(
        endpoint.fetch_count(),
        1,
        "the etag path must reuse the in-flight refresh's result instead of fetching again"
    );
}
