use std::path::PathBuf;
use std::sync::Arc;

use crate::manager::ModelCachePolicy;
use crate::manager::OpenAiModelsManager;
use crate::manager::StaticModelsManager;
use codex_auth_types::AuthMode;
use codex_login::AuthManager;
use codex_login::model_provider_auth_manager;
use model_service_api::DEEPSEEK_PROVIDER_ID;
use model_service_api::HostedWebSearchCapability;
use model_service_api::TRAEX_PROVIDER_ID;
use model_service_api::ModelProvider;
use model_service_api::ModelProviderFactory;
use model_service_api::ModelProviderFuture;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelProviderRequestAuthSource;
use model_service_api::ModelProviderRequestSetup;
use model_service_api::OPENAI_PROVIDER_ID;
use model_service_api::Provider;
use model_service_api::ProviderAccountResult;
use model_service_api::ProviderAccountState;
use model_service_api::ProviderCapabilities;
use model_service_api::SharedModelProvider;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelsManager;
use model_service_api::WebSearchContentCapability;
use protocol::error::Result as CodexResult;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelVisibility;
use protocol::openai_models::ModelsResponse;
use protocol::openai_models::ReasoningEffort;
use protocol::openai_models::ReasoningEffortPreset;
use protocol::openai_models::TruncationPolicyConfig;

use crate::amazon_bedrock::AmazonBedrockModelProvider;
use crate::provider_auth_support::auth_manager_for_provider;
use crate::provider_models_endpoint::OpenAiModelsEndpoint;
use crate::provider_models_endpoint::SparseModelDefaults;

/// Adapts serializable provider metadata into API-client provider configuration.
pub fn model_provider_info_to_api_provider(
    provider: &ModelProviderInfo,
    auth_mode: Option<AuthMode>,
) -> CodexResult<Provider> {
    Ok(model_service_api::model_provider_info_to_api_provider(
        provider, auth_mode,
    ))
}

/// Creates the default runtime model provider for configured provider metadata.
pub fn create_model_provider(
    provider_info: ModelProviderInfo,
    auth_manager: Option<Arc<AuthManager>>,
) -> SharedModelProvider {
    create_model_provider_with_auth_manager(
        /*provider_id*/ None,
        provider_info,
        model_provider_auth_manager(auth_manager),
    )
}

/// Creates a runtime model provider while preserving its registry identity.
pub fn create_model_provider_for_id(
    provider_id: &str,
    provider_info: ModelProviderInfo,
    auth_manager: Option<Arc<AuthManager>>,
) -> SharedModelProvider {
    create_model_provider_with_auth_manager(
        Some(provider_id),
        provider_info,
        model_provider_auth_manager(auth_manager),
    )
}

fn create_model_provider_with_auth_manager(
    provider_id: Option<&str>,
    provider_info: ModelProviderInfo,
    auth_manager: Option<SharedModelProviderAuthManager>,
) -> SharedModelProvider {
    if provider_info.is_amazon_bedrock() {
        Arc::new(AmazonBedrockModelProvider::new(provider_info))
    } else {
        Arc::new(ConfiguredModelProvider::new(
            provider_id,
            provider_info,
            auth_manager,
        ))
    }
}

/// Default runtime factory for configured model providers.
#[derive(Debug, Default)]
pub struct DefaultModelProviderFactory;

impl ModelProviderFactory for DefaultModelProviderFactory {
    fn create_model_provider(
        &self,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider {
        create_model_provider_with_auth_manager(
            /*provider_id*/ None,
            provider_info,
            auth_manager,
        )
    }

    fn create_model_provider_for_id(
        &self,
        provider_id: &str,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider {
        create_model_provider_with_auth_manager(Some(provider_id), provider_info, auth_manager)
    }
}

/// Runtime model provider backed by configured `ModelProviderInfo`.
#[derive(Clone, Debug)]
struct ConfiguredModelProvider {
    provider_id: Option<String>,
    info: ModelProviderInfo,
    auth_manager: Option<SharedModelProviderAuthManager>,
}

impl ConfiguredModelProvider {
    fn new(
        provider_id: Option<&str>,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> Self {
        let auth_manager = auth_manager_for_provider(auth_manager, &provider_info);
        Self {
            provider_id: provider_id.map(str::to_string),
            info: provider_info,
            auth_manager,
        }
    }
}

impl ModelProvider for ConfiguredModelProvider {
    fn info(&self) -> &ModelProviderInfo {
        &self.info
    }

    fn capabilities(&self) -> ProviderCapabilities {
        let replays_reasoning = replays_reasoning_content(self.provider_id.as_deref());
        let requires_full_history =
            self.provider_id.as_deref() == Some(DEEPSEEK_PROVIDER_ID);
        let freeform_exec_tool = self.provider_id.as_deref() != Some(DEEPSEEK_PROVIDER_ID);
        let standalone_image_generation = self.info.is_openai()
            || self.info.requires_openai_auth
            || self.info.uses_openai_actor_authorization();
        let provider_bearer_configured = self.info.api_key().ok().flatten().is_some()
            || self.info.experimental_bearer_token.is_some();
        if self.provider_id.as_deref() == Some(OPENAI_PROVIDER_ID) && !provider_bearer_configured {
            ProviderCapabilities {
                freeform_exec_tool,
                replay_reasoning_content: replays_reasoning,
                requires_full_history,
                image_generation: false,
                standalone_image_generation,
                hosted_web_search: HostedWebSearchCapability::Unavailable,
                web_search_content: WebSearchContentCapability::Text,
                ..ProviderCapabilities::default()
            }
        } else {
            ProviderCapabilities {
                freeform_exec_tool,
                replay_reasoning_content: replays_reasoning,
                requires_full_history,
                standalone_image_generation,
                ..ProviderCapabilities::default()
            }
        }
    }

    fn capabilities_for_request_setup(
        &self,
        setup: &ModelProviderRequestSetup,
    ) -> ProviderCapabilities {
        let replays_reasoning = replays_reasoning_content(self.provider_id.as_deref());
        let requires_full_history =
            self.provider_id.as_deref() == Some(DEEPSEEK_PROVIDER_ID);
        let freeform_exec_tool = self.provider_id.as_deref() != Some(DEEPSEEK_PROVIDER_ID);
        let standalone_image_generation = self.info.is_openai()
            || self.info.requires_openai_auth
            || self.info.uses_openai_actor_authorization();
        if self.provider_id.as_deref() != Some(OPENAI_PROVIDER_ID) {
            return ProviderCapabilities {
                freeform_exec_tool,
                replay_reasoning_content: replays_reasoning,
                requires_full_history,
                standalone_image_generation,
                ..ProviderCapabilities::default()
            };
        }
        let (image_generation, hosted_web_search, web_search_content) = match setup.auth_source {
            ModelProviderRequestAuthSource::ProviderConfigured => (
                true,
                HostedWebSearchCapability::Available,
                WebSearchContentCapability::TextAndImage,
            ),
            ModelProviderRequestAuthSource::Snapshot => match setup.auth.as_ref() {
                Some(auth) if auth.uses_codex_backend() => {
                    // The built-in OpenAI route is served by rustponsesapi,
                    // which does not support the authorization and metering
                    // contracts for hosted web_search or image_generation.
                    // It still accepts text-only web search content on
                    // non-hosted paths.
                    (
                        false,
                        HostedWebSearchCapability::Unavailable,
                        WebSearchContentCapability::Text,
                    )
                }
                Some(_) => (
                    true,
                    HostedWebSearchCapability::Available,
                    WebSearchContentCapability::TextAndImage,
                ),
                None => (
                    false,
                    HostedWebSearchCapability::Unavailable,
                    WebSearchContentCapability::Text,
                ),
            },
            ModelProviderRequestAuthSource::Unauthenticated => (
                false,
                HostedWebSearchCapability::Unavailable,
                WebSearchContentCapability::Text,
            ),
        };
        ProviderCapabilities {
            freeform_exec_tool,
            replay_reasoning_content: replays_reasoning,
            requires_full_history,
            image_generation,
            standalone_image_generation,
            hosted_web_search,
            web_search_content,
            ..ProviderCapabilities::default()
        }
    }

    fn auth_manager(&self) -> Option<SharedModelProviderAuthManager> {
        self.auth_manager.clone()
    }

    fn supports_attestation(&self) -> bool {
        self.auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.auth_cached())
            .is_some_and(|auth| auth.is_chatgpt_auth())
    }

    fn auth(&self) -> ModelProviderFuture<'_, Option<codex_auth_types::RequestAuthSnapshot>> {
        Box::pin(async move {
            match self.auth_manager.as_ref() {
                Some(auth_manager) => auth_manager.auth().await,
                None => None,
            }
        })
    }

    fn account_state(&self) -> ProviderAccountResult {
        let account = if self.info.requires_openai_auth {
            self.auth_manager
                .as_ref()
                .map(|auth_manager| auth_manager.account())
                .transpose()?
                .flatten()
        } else {
            None
        };

        Ok(ProviderAccountState {
            account,
            requires_openai_auth: self.info.requires_openai_auth,
        })
    }

    fn models_manager(
        &self,
        provider_id: &str,
        codex_home: PathBuf,
        config_model_catalog: Option<ModelsResponse>,
        model_metadata_overrides: &[model_service_api::ModelMetadataOverride],
    ) -> SharedModelsManager {
        match config_model_catalog {
            Some(model_catalog) => Arc::new(StaticModelsManager::new(
                self.auth_manager.clone(),
                model_catalog,
            )),
            None => {
                let defaults = sparse_model_defaults(provider_id);
                let endpoint = Arc::new(OpenAiModelsEndpoint::new(
                    self.info.clone(),
                    self.auth_manager.clone(),
                    defaults.clone(),
                ));
                if provider_id == OPENAI_PROVIDER_ID {
                    Arc::new(OpenAiModelsManager::new(
                        codex_home,
                        endpoint,
                        self.auth_manager.clone(),
                    ))
                } else if refreshes_provider_catalog(
                    defaults.as_ref(),
                    &self.info,
                    self.auth_manager.as_deref(),
                ) {
                    // Mirror `should_refresh_models`: sparse-default providers,
                    // command-auth providers, and providers riding ambient Codex
                    // backend auth all refresh `/models`. Serve configured models
                    // immediately so a new session never waits on the network;
                    // the background refresh still replaces them with the
                    // provider's full catalog, and a provider-scoped cache makes
                    // it visible to later sessions.
                    Arc::new(OpenAiModelsManager::new_for_provider(
                        codex_home,
                        endpoint,
                        self.auth_manager.clone(),
                        configured_fallback_models(
                            provider_id,
                            defaults.as_ref(),
                            model_metadata_overrides,
                        ),
                        ModelCachePolicy::Enabled,
                        Some(provider_id),
                        // Only providers with sparse defaults get capability
                        // bits from our decode, so only they need the cache
                        // schema migration.
                        defaults.is_some(),
                    ))
                } else {
                    // Providers that never fetch `/models` keep the unchanged
                    // empty, uncached manager.
                    Arc::new(OpenAiModelsManager::new_with_fallback_models(
                        codex_home,
                        endpoint,
                        self.auth_manager.clone(),
                        Vec::new(),
                        ModelCachePolicy::Disabled,
                    ))
                }
            }
        }
    }
}

/// Build a servable fallback catalog from `model_options` entries that belong
/// to this provider, filling provider-specific metadata from sparse defaults so
/// a fallback never downgrades a known context window.
///
/// The fallback is derived from `model_options`, so a provider with no
/// configured models still starts empty and fetches inline.
fn refreshes_provider_catalog(
    defaults: Option<&SparseModelDefaults>,
    info: &ModelProviderInfo,
    auth_manager: Option<&dyn model_service_api::ModelProviderAuthManager>,
) -> bool {
    // Mirror `OpenAiModelsManager::should_refresh_models`, which is the only
    // reason a provider would ever hit `/models`.
    defaults.is_some()
        || info.has_command_auth()
        || auth_manager.is_some_and(model_service_api::ModelProviderAuthManager::current_auth_uses_codex_backend)
}

pub(crate) fn configured_fallback_models(
    provider_id: &str,
    defaults: Option<&SparseModelDefaults>,
    model_metadata_overrides: &[model_service_api::ModelMetadataOverride],
) -> Vec<ModelInfo> {
    let mut models: Vec<ModelInfo> = Vec::new();
    for model_override in model_metadata_overrides {
        if model_override.provider.as_deref() != Some(provider_id) {
            continue;
        }
        if models
            .iter()
            .any(|model| model.slug == model_override.model)
        {
            continue;
        }
        // The slug comes from explicit user config, so this is not an unknown
        // model and must not warn.
        let mut model = crate::model_info::model_info_stub(&model_override.model);
        model.used_fallback_model_metadata = false;
        model.visibility = ModelVisibility::List;
        // The stub's limit is a placeholder for an unknown model, and this
        // fallback may be served before `/models` lands. Only a real source
        // (sparse defaults or an explicit TOML max) may supply the limit;
        // otherwise it stays unknown so it never rejects a configured window.
        model.max_context_window = None;
        if let Some(defaults) = defaults {
            model.default_reasoning_level = Some(defaults.default_reasoning_level);
            model.supported_reasoning_levels = defaults.supported_reasoning_levels.clone();
            model.context_window = Some(defaults.context_window);
            model.max_context_window = Some(defaults.max_context_window);
            model.supports_reasoning_summaries = defaults.supports_reasoning_summaries;
            model.supports_parallel_tool_calls = defaults.supports_parallel_tool_calls;
            if let Some(truncation_policy) = defaults.truncation_policy {
                model.truncation_policy = truncation_policy;
            }
        }
        if let Some(max_context_window) = model_override.max_context_window {
            model.max_context_window = Some(max_context_window);
        }
        if let Some(context_window) = model_override.context_window {
            // Verbatim: config validation rejects an over-limit value instead of
            // quietly shrinking it to the model's max.
            model.context_window = Some(context_window);
        }
        if let Some(auto_compact_token_limit) = model_override.auto_compact_token_limit {
            model.auto_compact_token_limit = Some(auto_compact_token_limit);
        }
        if let Some(auto_compact_byte_limit) = model_override.auto_compact_byte_limit {
            model.auto_compact_byte_limit = Some(auto_compact_byte_limit);
        }
        if let Some(max_request_bytes) = model_override.max_request_bytes {
            model.max_request_bytes = Some(max_request_bytes);
        }
        models.push(model);
    }
    models
}

pub(crate) fn sparse_model_defaults_for_tests(provider_id: &str) -> Option<SparseModelDefaults> {
    sparse_model_defaults(provider_id)
}

fn sparse_model_defaults(provider_id: &str) -> Option<SparseModelDefaults> {
    match provider_id {
        DEEPSEEK_PROVIDER_ID => Some(SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: vec![
                ReasoningEffortPreset {
                    effort: ReasoningEffort::Low,
                    description: "Fast responses with lighter reasoning".to_string(),
                },
                ReasoningEffortPreset {
                    effort: ReasoningEffort::High,
                    description: "Greater reasoning depth for complex problems".to_string(),
                },
                ReasoningEffortPreset {
                    effort: ReasoningEffort::Max,
                    description: "Maximum reasoning depth for the hardest problems".to_string(),
                },
            ],
            context_window: 500_000,
            max_context_window: 1_048_576,
            // Verified against the live endpoint: a Responses request with
            // `reasoning.effort`/`reasoning.summary` and `parallel_tool_calls`
            // is accepted and returns reasoning content.
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            // The sparse `/models` payload carries no truncation policy, so the
            // generic stub policy is what both the fallback and the refreshed
            // catalog already use. Do not invent a provider-specific one.
            truncation_policy: None,
        }),
        // Enables provider catalog refresh so reasoning/context metadata comes
        // from the provider instead of fallback defaults.
        TRAEX_PROVIDER_ID => Some(SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: vec![
                ReasoningEffortPreset {
                    effort: ReasoningEffort::Low,
                    description: "Fast responses with lighter reasoning".to_string(),
                },
                ReasoningEffortPreset {
                    effort: ReasoningEffort::Medium,
                    description: "Balances speed and reasoning depth".to_string(),
                },
                ReasoningEffortPreset {
                    effort: ReasoningEffort::High,
                    description: "Greater reasoning depth for complex problems".to_string(),
                },
            ],
            context_window: 475_000,
            max_context_window: 500_000,
            // The provider advertises a full `models` payload, but the sparse
            // shape (ids only) must describe the same request contract.
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            // Matches the provider's own full catalog (`tokens`, 10_000).
            truncation_policy: Some(TruncationPolicyConfig::tokens(10_000)),
        }),
        _ => None,
    }
}

/// Providers that accept the assistant `reasoning_content` field on replay.
fn replays_reasoning_content(provider_id: Option<&str>) -> bool {
    matches!(
        provider_id,
        Some(DEEPSEEK_PROVIDER_ID | TRAEX_PROVIDER_ID)
    )
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use async_trait::async_trait;
    use codex_login::CodexAuth;
    use codex_login::ExternalAuth;
    use codex_login::ExternalAuthRefreshContext;
    use codex_login::ExternalAuthRefreshError;
    use codex_login::ExternalAuthTokens;
    use model_service_api::DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL;
    use model_service_api::ModelProviderAwsAuthInfo;
    use model_service_api::ProviderCapabilities;
    use model_service_api::WireApi;
    use pretty_assertions::assert_eq;
    use protocol::account::ProviderAccount;
    use protocol::config_types::ModelProviderAuthInfo;
    use protocol::openai_models::ModelInfo;
    use protocol::openai_models::ModelsResponse;
    use serde_json::json;
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;
    use wiremock::matchers::header_regex;
    use wiremock::matchers::method;
    use wiremock::matchers::path;

    use super::*;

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

    fn provider_info_with_command_auth() -> ModelProviderInfo {
        ModelProviderInfo {
            auth: Some(ModelProviderAuthInfo {
                command: "print-token".to_string(),
                args: Vec::new(),
                timeout_ms: NonZeroU64::new(5_000).expect("timeout should be non-zero"),
                refresh_interval_ms: 300_000,
                cwd: std::env::current_dir()
                    .expect("current dir should be available")
                    .try_into()
                    .expect("current dir should be absolute"),
            }),
            requires_openai_auth: false,
            ..ModelProviderInfo::create_openai_provider(/*base_url*/ None)
        }
    }

    fn test_codex_home() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("model-service-test-{}", std::process::id()))
    }

    fn provider_for(base_url: String) -> ModelProviderInfo {
        ModelProviderInfo {
            name: "mock".into(),
            base_url: Some(base_url),
            env_key: None,
            env_key_instructions: None,
            experimental_bearer_token: None,
            auth: None,
            aws: None,
            wire_api: WireApi::Responses,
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

    async fn prepared_capabilities(provider: &SharedModelProvider) -> ProviderCapabilities {
        let setup = provider
            .request_setup()
            .await
            .expect("provider request setup should resolve");
        provider.capabilities_for_request_setup(&setup)
    }

    fn remote_model(slug: &str) -> ModelInfo {
        serde_json::from_value(json!({
            "slug": slug,
            "display_name": slug,
            "description": null,
            "default_reasoning_level": "medium",
            "supported_reasoning_levels": [],
            "shell_type": "shell_command",
            "visibility": "list",
            "supported_in_api": true,
            "priority": 0,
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

    #[test]
    fn configured_openai_provider_exposes_standalone_image_generation() {
        let provider = create_model_provider(
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider.capabilities(),
            ProviderCapabilities {
                standalone_image_generation: true,
                ..ProviderCapabilities::default()
            }
        );
    }

    #[tokio::test]
    async fn standalone_image_generation_uses_exact_provider_predicate() {
        let plain = create_model_provider_for_id(
            "custom",
            provider_for("https://example.test/v1".to_string()),
            None,
        );
        assert!(
            !prepared_capabilities(&plain)
                .await
                .standalone_image_generation
        );

        let mut requires_openai_auth = provider_for("https://example.test/v1".to_string());
        requires_openai_auth.requires_openai_auth = true;
        let requires_openai_auth =
            create_model_provider_for_id("custom", requires_openai_auth, None);
        assert!(
            prepared_capabilities(&requires_openai_auth)
                .await
                .standalone_image_generation
        );

        let mut actor_authorization = provider_for("https://example.test/v1".to_string());
        actor_authorization.http_headers = Some(
            [(
                "x-openai-actor-authorization".to_string(),
                "actor-token".to_string(),
            )]
            .into_iter()
            .collect(),
        );
        let actor_authorization = create_model_provider_for_id("custom", actor_authorization, None);
        assert!(
            prepared_capabilities(&actor_authorization)
                .await
                .standalone_image_generation
        );
    }

    #[tokio::test]
    async fn deepseek_provider_disables_only_freeform_exec_capability() {
        let deepseek = create_model_provider_for_id(
            DEEPSEEK_PROVIDER_ID,
            provider_for("https://api.deepseek.com/".to_string()),
            None,
        );
        let custom = create_model_provider_for_id(
            "custom",
            provider_for("https://example.test/v1".to_string()),
            None,
        );
        let openai = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            None,
        );

        assert!(deepseek.capabilities().requires_full_history);
        let deepseek_capabilities = prepared_capabilities(&deepseek).await;
        assert!(!deepseek_capabilities.freeform_exec_tool);
        assert!(deepseek_capabilities.replay_reasoning_content);
        assert!(deepseek_capabilities.requires_full_history);
        assert!(deepseek_capabilities.namespace_tools);

        let custom_capabilities = prepared_capabilities(&custom).await;
        assert!(custom_capabilities.freeform_exec_tool);
        assert!(!custom_capabilities.replay_reasoning_content);
        assert!(!custom_capabilities.requires_full_history);
        assert!(!prepared_capabilities(&openai).await.requires_full_history);
    }

    #[tokio::test]
    async fn traex_replays_reasoning_without_requiring_full_history() {
        let traex = create_model_provider_for_id(
            TRAEX_PROVIDER_ID,
            provider_for("http://127.0.0.1:8766/v1".to_string()),
            None,
        );

        let capabilities = traex.capabilities();
        assert!(capabilities.replay_reasoning_content);
        assert!(!capabilities.requires_full_history);
        let prepared = prepared_capabilities(&traex).await;
        assert!(prepared.replay_reasoning_content);
        assert!(!prepared.requires_full_history);
    }

    #[test]
    fn traex_enables_provider_catalog_refresh() {
        let traex = sparse_model_defaults(TRAEX_PROVIDER_ID)
            .expect("traex must expose a provider-owned model catalog");
        assert_eq!(traex.default_reasoning_level, ReasoningEffort::High);
        assert!(sparse_model_defaults(OPENAI_PROVIDER_ID).is_none());
    }

    #[tokio::test]
    async fn built_in_openai_codex_backend_limits_web_search_to_text() {
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            Some(AuthManager::from_auth_for_testing(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
            )),
        );

        let setup = provider
            .request_setup()
            .await
            .expect("provider request setup should resolve");
        let capabilities = provider.capabilities_for_request_setup(&setup);
        assert_eq!(
            capabilities.hosted_web_search,
            HostedWebSearchCapability::Unavailable
        );
        assert!(!capabilities.image_generation);
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::Text
        );
    }

    #[tokio::test]
    async fn built_in_openai_api_backend_preserves_image_web_search() {
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            Some(AuthManager::from_auth_for_testing(CodexAuth::from_api_key(
                "openai-api-key",
            ))),
        );

        let setup = provider
            .request_setup()
            .await
            .expect("provider request setup should resolve");
        let capabilities = provider.capabilities_for_request_setup(&setup);
        assert_eq!(
            capabilities.hosted_web_search,
            HostedWebSearchCapability::Available
        );
        assert!(capabilities.image_generation);
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::TextAndImage
        );
    }

    #[tokio::test]
    async fn built_in_openai_unauthenticated_route_limits_web_search_to_text() {
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            /*auth_manager*/ None,
        );

        let setup = provider
            .request_setup()
            .await
            .expect("provider request setup should resolve");
        let capabilities = provider.capabilities_for_request_setup(&setup);
        assert_eq!(
            capabilities.hosted_web_search,
            HostedWebSearchCapability::Unavailable
        );
        assert!(!capabilities.image_generation);
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::Text
        );
    }

    #[tokio::test]
    async fn built_in_openai_provider_bearer_preserves_image_web_search() {
        let mut provider_info = ModelProviderInfo::create_openai_provider(/*base_url*/ None);
        provider_info.experimental_bearer_token = Some("provider-token".to_string());
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            provider_info,
            /*auth_manager*/ None,
        );

        let setup = provider
            .request_setup()
            .await
            .expect("provider bearer setup should resolve");
        assert_eq!(
            setup.auth_source,
            ModelProviderRequestAuthSource::ProviderConfigured
        );
        assert_eq!(
            provider
                .capabilities_for_request_setup(&setup)
                .hosted_web_search,
            HostedWebSearchCapability::Available
        );
        assert!(
            provider
                .capabilities_for_request_setup(&setup)
                .image_generation
        );
        assert_eq!(
            provider
                .capabilities_for_request_setup(&setup)
                .web_search_content,
            WebSearchContentCapability::TextAndImage
        );
    }

    #[tokio::test]
    async fn built_in_openai_provider_bearer_overrides_chatgpt_snapshot_for_web_search() {
        let mut provider_info = ModelProviderInfo::create_openai_provider(/*base_url*/ None);
        provider_info.experimental_bearer_token = Some("provider-token".to_string());
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            provider_info,
            Some(AuthManager::from_auth_for_testing(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
            )),
        );

        let setup = provider
            .request_setup()
            .await
            .expect("provider bearer setup should resolve");
        assert_eq!(
            setup.auth_source,
            ModelProviderRequestAuthSource::ProviderConfigured
        );
        assert!(
            setup
                .auth
                .as_ref()
                .is_some_and(codex_auth_types::RequestAuthSnapshot::uses_codex_backend),
            "the request setup should retain the independent ChatGPT snapshot"
        );
        let capabilities = provider.capabilities_for_request_setup(&setup);
        assert_eq!(
            capabilities.hosted_web_search,
            HostedWebSearchCapability::Available
        );
        assert!(capabilities.image_generation);
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::TextAndImage
        );
    }

    #[tokio::test]
    async fn external_api_key_override_preserves_image_web_search() {
        let auth_manager =
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
        auth_manager.set_external_auth(Arc::new(TestExternalApiKeyAuth));
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            Some(auth_manager),
        );

        let capabilities = prepared_capabilities(&provider).await;
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::TextAndImage
        );
        assert!(capabilities.image_generation);
    }

    #[tokio::test]
    async fn unresolved_external_api_key_falls_back_to_text_web_search() {
        let auth_manager =
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing());
        auth_manager.set_external_auth(Arc::new(TestUnresolvedExternalApiKeyAuth));
        let provider = create_model_provider_for_id(
            OPENAI_PROVIDER_ID,
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            Some(auth_manager),
        );

        let capabilities = prepared_capabilities(&provider).await;
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::Text
        );
        assert!(!capabilities.image_generation);
    }

    #[tokio::test]
    async fn custom_provider_named_openai_does_not_inherit_openai_search_limit() {
        let mut provider_info = provider_for("https://example.test/v1".to_string());
        provider_info.name = "OpenAI".to_string();
        provider_info.requires_openai_auth = true;
        let provider = create_model_provider_for_id(
            "custom-openai",
            provider_info,
            Some(AuthManager::from_auth_for_testing(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
            )),
        );

        let capabilities = prepared_capabilities(&provider).await;
        assert_eq!(
            capabilities.web_search_content,
            WebSearchContentCapability::TextAndImage
        );
        assert!(capabilities.image_generation);
    }

    #[test]
    fn configured_provider_uses_default_approval_review_preferred_model() {
        let provider = create_model_provider(
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider.approval_review_preferred_model(),
            DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL
        );
    }

    #[tokio::test]
    async fn configured_provider_runtime_base_url_uses_configured_base_url() {
        let provider = create_model_provider(
            provider_for("https://example.test/v1".to_string()),
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider
                .runtime_base_url()
                .await
                .expect("runtime base URL should resolve"),
            Some("https://example.test/v1".to_string())
        );
    }

    #[test]
    fn create_model_provider_builds_command_auth_manager_without_base_manager() {
        let provider = create_model_provider(
            provider_info_with_command_auth(),
            /*auth_manager*/ None,
        );

        let auth_manager = provider
            .auth_manager()
            .expect("command auth provider should have an auth manager");

        assert!(auth_manager.unauthorized_recovery().is_some());
    }

    #[test]
    fn create_model_provider_does_not_use_openai_auth_manager_for_amazon_bedrock_provider() {
        let provider = create_model_provider(
            ModelProviderInfo::create_amazon_bedrock_provider(Some(ModelProviderAwsAuthInfo {
                profile: Some("codex-bedrock".to_string()),
                region: None,
            })),
            Some(AuthManager::from_auth_for_testing(CodexAuth::from_api_key(
                "openai-api-key",
            ))),
        );

        assert!(provider.auth_manager().is_none());
    }

    #[test]
    fn openai_provider_returns_unauthenticated_openai_account_state() {
        let provider = create_model_provider(
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider.account_state(),
            Ok(ProviderAccountState {
                account: None,
                requires_openai_auth: true,
            })
        );
    }

    #[test]
    fn openai_provider_returns_api_key_account_state() {
        let provider = create_model_provider(
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            Some(AuthManager::from_auth_for_testing(CodexAuth::from_api_key(
                "openai-api-key",
            ))),
        );

        assert_eq!(
            provider.account_state(),
            Ok(ProviderAccountState {
                account: Some(ProviderAccount::ApiKey),
                requires_openai_auth: true,
            })
        );
    }

    #[test]
    fn custom_non_openai_provider_returns_no_account_state() {
        let provider = create_model_provider(
            ModelProviderInfo {
                name: "Custom".to_string(),
                base_url: Some("http://localhost:1234/v1".to_string()),
                wire_api: WireApi::Responses,
                requires_openai_auth: false,
                ..Default::default()
            },
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider.account_state(),
            Ok(ProviderAccountState {
                account: None,
                requires_openai_auth: false,
            })
        );
    }

    #[test]
    fn amazon_bedrock_provider_returns_bedrock_account_state() {
        let provider = create_model_provider(
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None),
            /*auth_manager*/ None,
        );

        assert_eq!(
            provider.account_state(),
            Ok(ProviderAccountState {
                account: Some(ProviderAccount::AmazonBedrock),
                requires_openai_auth: false,
            })
        );
    }

    #[tokio::test]
    async fn amazon_bedrock_provider_creates_static_models_manager() {
        let provider = create_model_provider(
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None),
            /*auth_manager*/ None,
        );
        let manager = provider.models_manager(
            model_service_api::AMAZON_BEDROCK_PROVIDER_ID,
            test_codex_home(),
            /*config_model_catalog*/ None,
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager.raw_model_catalog(RefreshStrategy::Online).await;
        let model_ids = catalog
            .models
            .iter()
            .map(|model| model.slug.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            model_ids,
            vec![
                "openai.gpt-5.4",
                "openai.gpt-oss-120b",
                "openai.gpt-oss-20b"
            ]
        );

        let default_model = manager
            .list_models(RefreshStrategy::Online)
            .await
            .into_iter()
            .find(|preset| preset.is_default)
            .expect("Bedrock catalog should have a default model");

        assert_eq!(default_model.model, "openai.gpt-5.4");
    }

    #[tokio::test]
    async fn amazon_bedrock_provider_uses_configured_static_catalog_when_present() {
        let custom_model = crate::model_info::model_info_from_slug("custom-bedrock-model");

        let provider = create_model_provider(
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None),
            /*auth_manager*/ None,
        );
        let manager = provider.models_manager(
            model_service_api::AMAZON_BEDROCK_PROVIDER_ID,
            test_codex_home(),
            Some(ModelsResponse {
                models: vec![custom_model],
            }),
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager.raw_model_catalog(RefreshStrategy::Online).await;

        assert_eq!(catalog.models.len(), 1);
        assert_eq!(catalog.models[0].slug, "custom-bedrock-model");
    }

    #[tokio::test]
    async fn configured_provider_without_catalog_does_not_use_openai_fallback_models() {
        let provider = create_model_provider(
            provider_for("https://example.invalid/v1".to_string()),
            /*auth_manager*/ None,
        );
        let manager = provider.models_manager(
            "custom",
            test_codex_home(),
            /*config_model_catalog*/ None,
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager.raw_model_catalog(RefreshStrategy::Offline).await;

        assert_eq!(catalog.models, Vec::new());
    }

    /// An over-limit per-model window is rejected when the config loads, so the
    /// fallback catalog must carry it unchanged instead of clamping it to max.
    #[test]
    fn configured_fallback_models_keep_context_window_verbatim() {
        let defaults = sparse_model_defaults(DEEPSEEK_PROVIDER_ID).expect("deepseek defaults");
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "deepseek-flash".to_string(),
            provider: Some(DEEPSEEK_PROVIDER_ID.to_string()),
            context_window: Some(2_000_000),
            max_context_window: Some(1_048_576),
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];

        let models = configured_fallback_models(DEEPSEEK_PROVIDER_ID, Some(&defaults), &overrides);

        assert_eq!(models[0].context_window, Some(2_000_000));
        assert_eq!(models[0].max_context_window, Some(1_048_576));
    }

    #[test]
    fn configured_fallback_models_use_sparse_defaults_and_config_overrides() {
        let defaults = sparse_model_defaults(TRAEX_PROVIDER_ID).expect("traex sparse defaults");
        let overrides = vec![
            model_service_api::ModelMetadataOverride {
                model: "DeepSeek-V4.1-Flash".to_string(),
                provider: Some(TRAEX_PROVIDER_ID.to_string()),
                context_window: Some(500_000),
                max_context_window: Some(500_000),
                auto_compact_token_limit: Some(475_000),
                auto_compact_byte_limit: None,
                max_request_bytes: None,
            },
            model_service_api::ModelMetadataOverride {
                model: "Other-Provider-Model".to_string(),
                provider: Some("deepseek".to_string()),
                context_window: None,
                max_context_window: None,
                auto_compact_token_limit: None,
                auto_compact_byte_limit: None,
                max_request_bytes: None,
            },
        ];

        let models = configured_fallback_models(TRAEX_PROVIDER_ID, Some(&defaults), &overrides);

        // Only this provider's configured models are served as fallback.
        assert_eq!(models.len(), 1);
        let model = &models[0];
        assert_eq!(model.slug, "DeepSeek-V4.1-Flash");
        assert_eq!(model.context_window, Some(500_000));
        assert_eq!(model.max_context_window, Some(500_000));
        assert_eq!(model.auto_compact_token_limit, Some(475_000));
        assert_eq!(
            model.default_reasoning_level,
            Some(defaults.default_reasoning_level)
        );
        assert_eq!(
            model.supported_reasoning_levels,
            defaults.supported_reasoning_levels
        );
        // A servable fallback must not warn users that metadata is missing.
        assert!(!model.used_fallback_model_metadata);
    }

    #[test]
    fn configured_fallback_models_keep_sparse_context_when_config_omits_it() {
        let defaults = sparse_model_defaults(DEEPSEEK_PROVIDER_ID).expect("deepseek defaults");
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "deepseek-flash".to_string(),
            provider: Some(DEEPSEEK_PROVIDER_ID.to_string()),
            context_window: None,
            max_context_window: None,
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];

        let models = configured_fallback_models(DEEPSEEK_PROVIDER_ID, Some(&defaults), &overrides);

        assert_eq!(models.len(), 1);
        // The 500K/1M sparse defaults must survive an override-less config entry
        // instead of collapsing to the generic 272K fallback.
        assert_eq!(models[0].context_window, Some(500_000));
        assert_eq!(models[0].max_context_window, Some(1_048_576));
    }

    /// A provider with no sparse defaults has no source for a model's limit, so
    /// the fallback entry must report no limit instead of the stub's 272K
    /// placeholder — otherwise a configured window would be judged against a
    /// number that is not the model's real limit.
    #[test]
    fn configured_fallback_models_without_defaults_leave_limit_unknown() {
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "ark-unknown".to_string(),
            provider: Some("ark".to_string()),
            context_window: Some(500_000),
            max_context_window: None,
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];

        let models = configured_fallback_models("ark", /*defaults*/ None, &overrides);

        assert_eq!(models.len(), 1);
        assert_eq!(models[0].context_window, Some(500_000));
        assert_eq!(models[0].max_context_window, None);
    }

    /// A configured fallback is the first turn's only `model_info`, so it must
    /// carry the same capability bits the sparse `/models` decode would set.
    /// Otherwise `TurnContext::effective_reasoning_effort` returns `None` and the
    /// first turn silently drops the user's configured reasoning effort.
    #[test]
    fn configured_fallback_models_carry_sparse_capability_bits() {
        for provider_id in [TRAEX_PROVIDER_ID, DEEPSEEK_PROVIDER_ID] {
            let defaults = sparse_model_defaults(provider_id).expect("sparse defaults");
            let overrides = vec![model_service_api::ModelMetadataOverride {
                model: "configured-model".to_string(),
                provider: Some(provider_id.to_string()),
                context_window: None,
                max_context_window: None,
                auto_compact_token_limit: None,
                auto_compact_byte_limit: None,
                max_request_bytes: None,
            }];

            let models = configured_fallback_models(provider_id, Some(&defaults), &overrides);
            let model = &models[0];

            assert!(
                model.supports_reasoning_summaries,
                "{provider_id} fallback must allow reasoning effort/summary"
            );
            assert!(
                model.supports_parallel_tool_calls,
                "{provider_id} fallback must match the provider request contract"
            );
            match defaults.truncation_policy {
                Some(truncation_policy) => assert_eq!(model.truncation_policy, truncation_policy),
                // No provider-specific policy: the stub policy must survive.
                None => assert_eq!(
                    model.truncation_policy,
                    crate::model_info::model_info_stub(&model.slug).truncation_policy,
                    "{provider_id} fallback must not invent a truncation policy"
                ),
            }
        }
    }

    #[tokio::test]
    async fn traex_new_session_serves_configured_models_without_waiting_for_models_endpoint() {
        let server = MockServer::start().await;
        // `/models` is deliberately slow: a new session must not wait for it.
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_secs(5))
                    .set_body_json(ModelsResponse {
                        models: vec![remote_model("Seed-Evolving")],
                    }),
            )
            .mount(&server)
            .await;

        let provider = create_model_provider_for_id(
            TRAEX_PROVIDER_ID,
            provider_for(server.uri()),
            /*auth_manager*/ None,
        );
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "DeepSeek-V4.1-Flash".to_string(),
            provider: Some(TRAEX_PROVIDER_ID.to_string()),
            context_window: Some(500_000),
            max_context_window: Some(500_000),
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];
        let codex_home = tempfile::tempdir().expect("temp dir");
        let manager = provider.models_manager(
            TRAEX_PROVIDER_ID,
            codex_home.path().to_path_buf(),
            /*config_model_catalog*/ None,
            &overrides,
        );

        let available = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            manager.list_models(RefreshStrategy::OnlineIfUncached),
        )
        .await
        .expect("new session lookup must not block on /models");

        assert!(
            available
                .iter()
                .any(|preset| preset.model == "DeepSeek-V4.1-Flash"),
            "configured models must be servable before the network returns"
        );
    }

    #[tokio::test]
    async fn command_auth_provider_without_sparse_defaults_serves_configured_fallback() {
        // A command-auth provider also refreshes `/models`, so it must get the
        // non-blocking fallback path even without sparse defaults.
        let mut provider_info = provider_for("https://example.invalid/v1".to_string());
        provider_info.auth = Some(protocol::config_types::ModelProviderAuthInfo {
            command: "print-token".to_string(),
            args: Vec::new(),
            timeout_ms: std::num::NonZeroU64::new(5_000).expect("non-zero"),
            refresh_interval_ms: 300_000,
            cwd: std::env::current_dir()
                .expect("current dir")
                .try_into()
                .expect("absolute"),
        });
        let provider = create_model_provider_for_id(
            "custom-command-auth",
            provider_info,
            /*auth_manager*/ None,
        );
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "custom-model".to_string(),
            provider: Some("custom-command-auth".to_string()),
            context_window: Some(128_000),
            max_context_window: Some(256_000),
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];
        let manager = provider.models_manager(
            "custom-command-auth",
            test_codex_home(),
            /*config_model_catalog*/ None,
            &overrides,
        );

        let catalog = manager
            .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
            .await;

        assert_eq!(
            catalog.models.len(),
            1,
            "configured models must be servable without waiting on the network"
        );
        assert_eq!(catalog.models[0].slug, "custom-model");
        assert_eq!(catalog.models[0].context_window, Some(128_000));
    }

    #[test]
    fn refresh_predicate_matches_every_catalog_refresh_trigger() {
        let plain = provider_for("https://example.invalid/v1".to_string());
        let traex_defaults = sparse_model_defaults(TRAEX_PROVIDER_ID);

        // Sparse defaults alone trigger a refresh.
        assert!(refreshes_provider_catalog(
            traex_defaults.as_ref(),
            &plain,
            /*auth_manager*/ None
        ));
        // Command auth alone triggers a refresh.
        let mut command_auth = provider_for("https://example.invalid/v1".to_string());
        command_auth.auth = Some(protocol::config_types::ModelProviderAuthInfo {
            command: "print-token".to_string(),
            args: Vec::new(),
            timeout_ms: std::num::NonZeroU64::new(5_000).expect("non-zero"),
            refresh_interval_ms: 300_000,
            cwd: std::env::current_dir()
                .expect("current dir")
                .try_into()
                .expect("absolute"),
        });
        assert!(refreshes_provider_catalog(
            /*defaults*/ None,
            &command_auth,
            /*auth_manager*/ None
        ));
        // Ambient Codex backend auth alone triggers a refresh.
        let ambient = codex_login::model_provider_auth_manager(Some(
            AuthManager::from_auth_for_testing(CodexAuth::create_dummy_chatgpt_auth_for_testing()),
        ));
        assert!(refreshes_provider_catalog(
            /*defaults*/ None,
            &plain,
            ambient.as_deref()
        ));
        // An API-key auth manager exists but is not Codex backend auth, so it
        // must not be mistaken for "ambient Codex auth is present".
        let api_key = codex_login::model_provider_auth_manager(Some(
            AuthManager::from_auth_for_testing(CodexAuth::from_api_key("sk-test")),
        ));
        assert!(!refreshes_provider_catalog(
            /*defaults*/ None,
            &plain,
            api_key.as_deref()
        ));
        // Nothing triggers it: this is the case that must keep the legacy manager.
        assert!(!refreshes_provider_catalog(
            /*defaults*/ None, &plain, /*auth_manager*/ None
        ));
    }

    #[tokio::test]
    async fn provider_without_sparse_defaults_keeps_uncached_empty_manager() {
        // Without sparse defaults, command auth, or ambient Codex backend auth,
        // nothing triggers a `/models` refresh, so the provider keeps the
        // pre-existing empty, uncached manager instead of gaining a scoped cache.
        let provider = create_model_provider_for_id(
            "ark",
            provider_for("https://example.invalid/v1".to_string()),
            /*auth_manager*/ None,
        );
        let manager = provider.models_manager(
            "ark",
            test_codex_home(),
            /*config_model_catalog*/ None,
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager
            .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
            .await;

        assert!(catalog.models.is_empty());
    }

    #[tokio::test]
    async fn ambient_codex_auth_provider_without_sparse_defaults_serves_configured_fallback() {
        // A custom provider with no command auth still refreshes `/models` when it
        // rides ambient ChatGPT auth, so it must not be left on the blocking path.
        let provider = create_model_provider_for_id(
            "custom-ambient-auth",
            provider_for("https://example.invalid/v1".to_string()),
            Some(AuthManager::from_auth_for_testing(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
            )),
        );
        let overrides = vec![model_service_api::ModelMetadataOverride {
            model: "ambient-model".to_string(),
            provider: Some("custom-ambient-auth".to_string()),
            context_window: Some(128_000),
            max_context_window: Some(128_000),
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }];
        let manager = provider.models_manager(
            "custom-ambient-auth",
            test_codex_home(),
            /*config_model_catalog*/ None,
            &overrides,
        );

        let catalog = manager
            .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
            .await;

        assert_eq!(
            catalog
                .models
                .iter()
                .map(|model| model.slug.as_str())
                .collect::<Vec<_>>(),
            vec!["ambient-model"],
            "ambient-auth providers must serve configured models without blocking"
        );
    }

    #[tokio::test]
    async fn sparse_defaults_provider_without_configured_models_stays_empty() {
        // A provider with sparse defaults but no matching `model_options` has
        // nothing to serve, so it keeps the documented empty-fallback behavior
        // and still fetches inline on a cold catalog.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(ModelsResponse {
                models: vec![remote_model("Seed-Evolving")],
            }))
            .mount(&server)
            .await;

        let provider = create_model_provider_for_id(
            TRAEX_PROVIDER_ID,
            provider_for(server.uri()),
            /*auth_manager*/ None,
        );
        let codex_home = tempfile::tempdir().expect("temp dir");
        let manager = provider.models_manager(
            TRAEX_PROVIDER_ID,
            codex_home.path().to_path_buf(),
            /*config_model_catalog*/ None,
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager
            .raw_model_catalog(RefreshStrategy::OnlineIfUncached)
            .await;

        assert_eq!(
            catalog
                .models
                .iter()
                .map(|model| model.slug.as_str())
                .collect::<Vec<_>>(),
            vec!["Seed-Evolving"],
            "with no configured models the empty catalog must still fetch inline"
        );
    }

    #[tokio::test]
    async fn configured_provider_uses_configured_static_catalog_when_present() {
        let custom_model = crate::model_info::model_info_from_slug("custom-provider-model");

        let provider = create_model_provider(
            provider_for("https://example.invalid/v1".to_string()),
            /*auth_manager*/ None,
        );
        let manager = provider.models_manager(
            "custom",
            test_codex_home(),
            Some(ModelsResponse {
                models: vec![custom_model],
            }),
            /*model_metadata_overrides*/ &[],
        );

        let catalog = manager.raw_model_catalog(RefreshStrategy::Online).await;

        assert_eq!(catalog.models.len(), 1);
        assert_eq!(catalog.models[0].slug, "custom-provider-model");
    }

    #[tokio::test]
    async fn custom_provider_named_openai_does_not_use_openai_catalog_contract() {
        let server = MockServer::start().await;
        let remote_models = vec![remote_model("provider-model")];

        Mock::given(method("GET"))
            .and(path("/models"))
            .and(header_regex("Authorization", "Bearer provider-token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/json")
                    .set_body_json(ModelsResponse {
                        models: remote_models.clone(),
                    }),
            )
            .expect(1)
            .mount(&server)
            .await;

        let mut provider_info = provider_for(server.uri());
        provider_info.name = "OpenAI".to_string();
        provider_info.experimental_bearer_token = Some("provider-token".to_string());
        let provider = create_model_provider(
            provider_info,
            Some(AuthManager::from_auth_for_testing(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
            )),
        );

        let manager = provider.models_manager(
            "openai-custom",
            test_codex_home(),
            /*config_model_catalog*/ None,
            /*model_metadata_overrides*/ &[],
        );
        let catalog = manager.raw_model_catalog(RefreshStrategy::Online).await;

        assert!(
            catalog
                .models
                .iter()
                .any(|model| model.slug == "provider-model")
        );
        let requests = server
            .received_requests()
            .await
            .expect("provider models request should be captured");
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .url
                .query_pairs()
                .all(|(key, _)| key != "client_version"),
            "non-OpenAI providers must not receive the OpenAI catalog compatibility version"
        );
    }
}
#[cfg(test)]
use model_service_api::RefreshStrategy;
