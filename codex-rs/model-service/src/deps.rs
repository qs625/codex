use super::*;
use model_service_api::HttpClientApi;
use model_service_api::ModelFuture;
use model_service_api::ModelServiceError;
use model_service_api::ProviderHttpRequest;
use model_service_api::SharedHttpClientApi;
use std::path::PathBuf;
use transport_client::HttpTransport;
use transport_client::ReqwestTransport;
use transport_client_types::Request;
use transport_client_types::Response;

use crate::transport_state::ModelTransportStateRegistry;

/// Construction parameters for `ModelService`.
#[derive(Clone)]
pub struct ModelServiceDeps {
    pub models_manager: SharedModelsManager,
    pub model_catalog_provider_id: String,
    pub api_runtime_factory: SharedApiRuntimeFactory,
    pub provider_auth_manager: Option<SharedModelProviderAuthManager>,
    pub model_provider_factory: SharedModelProviderFactory,
    pub default_provider: Option<ModelProviderInfo>,
    pub providers_by_id: std::collections::HashMap<String, ModelProviderInfo>,
    pub model_context_window: Option<i64>,
    pub tool_output_token_limit: Option<usize>,
    pub base_instructions: Option<String>,
    pub personality_enabled: bool,
    pub model_metadata_overrides: Vec<ModelMetadataOverride>,
    pub model_supports_reasoning_summaries: Option<bool>,
    pub attestation_provider: Option<Arc<dyn AttestationProvider>>,
}

/// Construction parameters for building a `ModelService` from configured
/// provider/runtime inputs instead of a pre-built models manager.
#[derive(Clone)]
pub struct ModelServiceRuntimeDeps {
    pub codex_home: PathBuf,
    pub config_model_catalog: Option<ModelsResponse>,
    pub api_runtime_factory: SharedApiRuntimeFactory,
    pub provider_auth_manager: Option<SharedModelProviderAuthManager>,
    pub model_provider_factory: SharedModelProviderFactory,
    pub default_provider_id: Option<String>,
    pub default_provider: Option<ModelProviderInfo>,
    pub providers_by_id: std::collections::HashMap<String, ModelProviderInfo>,
    pub model_context_window: Option<i64>,
    pub tool_output_token_limit: Option<usize>,
    pub base_instructions: Option<String>,
    pub personality_enabled: bool,
    pub model_metadata_overrides: Vec<ModelMetadataOverride>,
    pub model_supports_reasoning_summaries: Option<bool>,
    pub attestation_provider: Option<Arc<dyn AttestationProvider>>,
}

impl fmt::Debug for ModelServiceDeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelServiceDeps")
            .field("models_manager", &"<models manager>")
            .field("model_catalog_provider_id", &self.model_catalog_provider_id)
            .field("api_runtime_factory", &"<api runtime factory>")
            .field(
                "provider_auth_manager",
                &self
                    .provider_auth_manager
                    .as_ref()
                    .map(|_| "<auth manager>"),
            )
            .field("model_provider_factory", &"<provider factory>")
            .field("default_provider", &self.default_provider)
            .field(
                "providers_by_id",
                &self.providers_by_id.keys().collect::<Vec<_>>(),
            )
            .field("model_context_window", &self.model_context_window)
            .field("tool_output_token_limit", &self.tool_output_token_limit)
            .field(
                "base_instructions_len",
                &self.base_instructions.as_ref().map(String::len),
            )
            .field("personality_enabled", &self.personality_enabled)
            .field("model_metadata_overrides", &self.model_metadata_overrides)
            .field(
                "model_supports_reasoning_summaries",
                &self.model_supports_reasoning_summaries,
            )
            .field(
                "attestation_provider",
                &self
                    .attestation_provider
                    .as_ref()
                    .map(|_| "<attestation provider>"),
            )
            .finish()
    }
}

/// Concrete owner for model catalog, provider resolution, and model-client construction.
#[derive(Clone)]
pub struct ModelService {
    pub(crate) deps: Arc<ModelServiceDeps>,
    pub(crate) http_client: SharedHttpClientApi,
    pub(crate) provider_transport_states: Arc<ModelTransportStateRegistry>,
}

impl fmt::Debug for ModelService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelService")
            .field("deps", &self.deps)
            .finish()
    }
}

fn resolve_default_provider(
    default_provider_id: Option<&str>,
    default_provider: Option<ModelProviderInfo>,
    providers_by_id: &std::collections::HashMap<String, ModelProviderInfo>,
) -> (String, ModelProviderInfo) {
    let (provider_id, provider) = match (default_provider_id, default_provider) {
        (Some(provider_id), Some(provider)) => (provider_id.to_string(), provider),
        _ => providers_by_id
            .iter()
            .next()
            .map(|(provider_id, provider)| (provider_id.clone(), provider.clone()))
            .unwrap_or_else(|| panic!("model service requires at least one model provider")),
    };
    if let Some(configured_provider) = providers_by_id.get(&provider_id) {
        assert_eq!(
            &provider, configured_provider,
            "default provider ID and provider metadata must identify the same provider"
        );
    }
    (provider_id, provider)
}

impl ModelService {
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(deps: ModelServiceDeps) -> Self {
        Self::new_with_transport_state(deps, Arc::new(ModelTransportStateRegistry::default()))
    }

    fn new_with_transport_state(
        deps: ModelServiceDeps,
        provider_transport_states: Arc<ModelTransportStateRegistry>,
    ) -> Self {
        Self {
            deps: Arc::new(deps),
            http_client: Arc::new(DefaultHttpClient::new()),
            provider_transport_states,
        }
    }

    pub fn from_runtime_deps(deps: ModelServiceRuntimeDeps) -> Self {
        Self::from_runtime_deps_with_transport_state(
            deps,
            Arc::new(ModelTransportStateRegistry::default()),
        )
    }

    pub fn from_runtime_deps_with_transport_state(
        deps: ModelServiceRuntimeDeps,
        provider_transport_states: Arc<ModelTransportStateRegistry>,
    ) -> Self {
        let (provider_id, provider) = resolve_default_provider(
            deps.default_provider_id.as_deref(),
            deps.default_provider.clone(),
            &deps.providers_by_id,
        );
        let models_manager = deps
            .model_provider_factory
            .create_model_provider_for_id(
                &provider_id,
                provider,
                deps.provider_auth_manager.clone(),
            )
            .models_manager(
                &provider_id,
                deps.codex_home,
                deps.config_model_catalog,
                &deps.model_metadata_overrides,
            );
        Self::new_with_transport_state(
            ModelServiceDeps {
                models_manager,
                model_catalog_provider_id: provider_id,
                api_runtime_factory: deps.api_runtime_factory,
                provider_auth_manager: deps.provider_auth_manager,
                model_provider_factory: deps.model_provider_factory,
                default_provider: deps.default_provider,
                providers_by_id: deps.providers_by_id,
                model_context_window: deps.model_context_window,
                tool_output_token_limit: deps.tool_output_token_limit,
                base_instructions: deps.base_instructions,
                personality_enabled: deps.personality_enabled,
                model_metadata_overrides: deps.model_metadata_overrides,
                model_supports_reasoning_summaries: deps.model_supports_reasoning_summaries,
                attestation_provider: deps.attestation_provider,
            },
            provider_transport_states,
        )
    }

    pub(crate) fn models_manager_config(&self) -> ModelsManagerConfig {
        models_manager_config_from(
            self.deps.model_metadata_overrides.clone(),
            self.deps.model_supports_reasoning_summaries,
            self.deps.model_context_window,
            self.deps.tool_output_token_limit,
            self.deps.base_instructions.clone(),
            self.deps.personality_enabled,
            Some(self.deps.model_catalog_provider_id.clone()),
        )
    }

    pub(crate) fn resolve_provider_for_selection(
        &self,
        requested_provider: Option<&str>,
    ) -> Result<ModelProviderInfo, ModelServiceError> {
        if let Some(provider_id) = requested_provider {
            if let Some(provider) = self.deps.providers_by_id.get(provider_id) {
                return Ok(provider.clone());
            }
            return Err(ModelServiceError::new(format!(
                "unknown model provider `{provider_id}`"
            )));
        }

        self.deps
            .default_provider
            .clone()
            .ok_or_else(|| ModelServiceError::new("no default model provider configured"))
    }

    pub(crate) async fn execute_provider_http_request(
        &self,
        request: ProviderHttpRequest,
    ) -> Result<Response, ModelRequestError> {
        let ProviderHttpRequest {
            selection,
            auth,
            request,
        } = request;
        let provider_info = self
            .resolve_provider_for_selection(selection.provider_hint.as_deref())
            .map_err(|error| ModelRequestError::new(error.message))?;
        let provider = self
            .deps
            .model_provider_factory
            .create_model_provider(provider_info, self.deps.provider_auth_manager.clone());
        let api_provider = provider
            .api_provider()
            .await
            .map_err(|error| ModelRequestError::new(error.to_string()))?;
        let auth = if let Some(auth) = auth {
            model_service_api::auth_provider_from_auth_snapshot(&auth)
        } else {
            provider
                .api_auth()
                .await
                .map_err(|error| ModelRequestError::new(error.to_string()))?
        };
        let mut request = request_with_provider_defaults(request, &api_provider);
        request.headers =
            crate::api_runtime_factory::with_fresh_identity_headers(request.headers);
        let request = auth
            .apply_auth(request)
            .await
            .map_err(|error| ModelRequestError::new(error.to_string()))?;
        let transport = ReqwestTransport::new(crate::shared_reqwest_client());
        transport
            .execute(request)
            .await
            .map_err(|error| ModelRequestError::new(error.to_string()))
    }
}

fn models_manager_config_from(
    model_metadata_overrides: Vec<ModelMetadataOverride>,
    model_supports_reasoning_summaries: Option<bool>,
    model_context_window: Option<i64>,
    tool_output_token_limit: Option<usize>,
    base_instructions: Option<String>,
    personality_enabled: bool,
    model_provider_id: Option<String>,
) -> ModelsManagerConfig {
    ModelsManagerConfig {
        model_context_window,
        tool_output_token_limit,
        base_instructions,
        personality_enabled,
        model_metadata_overrides,
        model_supports_reasoning_summaries,
        model_provider_id,
        ..Default::default()
    }
}

#[derive(Debug)]
struct DefaultHttpClient {
    transport: ReqwestTransport,
}

impl DefaultHttpClient {
    fn new() -> Self {
        Self {
            transport: ReqwestTransport::new(crate::shared_reqwest_client()),
        }
    }
}

impl HttpClientApi for DefaultHttpClient {
    fn execute(&self, request: Request) -> ModelFuture<'_, Result<Response, ModelRequestError>> {
        Box::pin(async move {
            self.transport
                .execute(request)
                .await
                .map_err(|error| ModelRequestError::new(error.to_string()))
        })
    }
}

fn request_with_provider_defaults(
    mut request: Request,
    provider: &model_service_api::Provider,
) -> Request {
    if !request.url.contains("://") {
        request.url = provider.url_for_path(&request.url);
    }
    for (header_name, header_value) in &provider.headers {
        if !request.headers.contains_key(header_name) {
            request
                .headers
                .insert(header_name.clone(), header_value.clone());
        }
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_provider_identity_accepts_matching_pair() {
        let provider = ModelProviderInfo::create_openai_provider(None);
        let providers_by_id =
            std::collections::HashMap::from([("openai".to_string(), provider.clone())]);

        assert_eq!(
            resolve_default_provider(Some("openai"), Some(provider.clone()), &providers_by_id),
            ("openai".to_string(), provider)
        );
    }

    #[test]
    #[should_panic(
        expected = "default provider ID and provider metadata must identify the same provider"
    )]
    fn default_provider_identity_rejects_mismatched_pair() {
        let provider = ModelProviderInfo::create_openai_provider(None);
        let configured =
            ModelProviderInfo::create_openai_provider(Some("https://example.invalid".to_string()));
        let providers_by_id = std::collections::HashMap::from([("openai".to_string(), configured)]);

        let _ = resolve_default_provider(Some("openai"), Some(provider), &providers_by_id);
    }

    #[test]
    fn default_provider_identity_allows_explicit_provider_absent_from_catalog() {
        let provider = ModelProviderInfo::create_openai_provider(None);

        assert_eq!(
            resolve_default_provider(
                Some("openai"),
                Some(provider.clone()),
                &std::collections::HashMap::new(),
            ),
            ("openai".to_string(), provider)
        );
    }

    #[test]
    fn models_manager_config_keeps_reasoning_summary_override() {
        let config = models_manager_config_from(
            Vec::new(),
            Some(true),
            Some(500_000),
            Some(10_000),
            Some("custom base".to_string()),
            true,
            Some("mock".into()),
        );

        assert_eq!(config.model_supports_reasoning_summaries, Some(true));
        assert_eq!(config.model_context_window, Some(500_000));
        assert_eq!(config.tool_output_token_limit, Some(10_000));
        assert_eq!(config.base_instructions.as_deref(), Some("custom base"));
        assert!(config.personality_enabled);
        assert_eq!(config.model_provider_id.as_deref(), Some("mock"));
    }
}
