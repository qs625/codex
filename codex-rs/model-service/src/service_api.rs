use super::*;
use crate::adapters::LegacyModelClientAdapter;
use crate::client::ModelClient;
use model_service_api::CreateModelClientRequest;
use model_service_api::ListModelsRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelFuture;
use model_service_api::ModelServiceApi;
use model_service_api::ModelServiceError;
use model_service_api::ProviderHttpRequest;
use model_service_api::ResolveDefaultModelRequest;
use model_service_api::SharedHttpClientApi;
use model_service_api::SharedModelClientApi;
use transport_client_types::Response;

impl ModelServiceApi for ModelService {
    fn model_catalog_provider_id(&self) -> &str {
        &self.deps.model_catalog_provider_id
    }

    fn list_models(
        &self,
        request: ListModelsRequest,
    ) -> ModelFuture<'_, Result<Vec<ModelPreset>, ModelServiceError>> {
        let manager = self.deps.models_manager.clone();
        Box::pin(async move {
            let models = manager.list_models(request.refresh.into()).await;
            Ok(if request.include_hidden {
                models
            } else {
                models
                    .into_iter()
                    .filter(|preset| preset.show_in_picker)
                    .collect()
            })
        })
    }

    fn raw_model_catalog(
        &self,
        refresh: ModelCatalogRefresh,
    ) -> ModelFuture<'_, Result<ModelsResponse, ModelServiceError>> {
        let manager = self.deps.models_manager.clone();
        Box::pin(async move { Ok(manager.raw_model_catalog(refresh.into()).await) })
    }

    fn list_collaboration_modes(&self) -> Vec<protocol::config_types::CollaborationModeMask> {
        self.deps.models_manager.list_collaboration_modes()
    }

    fn get_model_info<'a>(
        &'a self,
        model: &'a str,
    ) -> ModelFuture<'a, Result<ModelInfo, ModelServiceError>> {
        let manager = self.deps.models_manager.clone();
        let provider_id = self.deps.model_catalog_provider_id.clone();
        let config = self.models_manager_config();
        Box::pin(async move {
            let model_info = manager.get_model_info(model, &config).await;
            // The catalog limit and the user's configured window only meet after
            // the merge above, so this is where an over-limit value is caught on
            // the runtime path (the catalog path is checked in app-server).
            // Only a value the user configured is judged: a catalog default that
            // happens to exceed its own limit is the provider's data, not input.
            // Scope by provider: the same model slug can be configured under
            // several providers, and `model_info.max_context_window` belongs to
            // this service's provider. An unscoped override keeps its historical
            // wildcard meaning.
            let model_override = model_service_api::configured_model_override(
                &config.model_metadata_overrides,
                Some(&provider_id),
                model,
            );
            let configured_context_window =
                model_override.and_then(|model_override| model_override.context_window);
            // Only an authoritative limit may reject a configured window: the
            // catalog limit for a model the provider actually advertises. A
            // model the catalog does not know carries fallback metadata whose
            // limit is a placeholder (272K), and judging against it would reject
            // a legitimate window on catalog-less providers, so an unknown limit
            // stays unknown.
            let authoritative_max = if model_info.used_fallback_model_metadata {
                None
            } else {
                model_info.max_context_window
            };
            model_service_api::validate_configured_context_window(
                model,
                configured_context_window,
                authoritative_max,
            )?;
            Ok(model_info)
        })
    }

    fn resolve_default_model(
        &self,
        request: ResolveDefaultModelRequest,
    ) -> ModelFuture<'_, Result<Option<ModelPreset>, ModelServiceError>> {
        let manager = self.deps.models_manager.clone();
        Box::pin(async move {
            let presets = manager.list_models(request.selection.refresh.into()).await;
            // Derive the default from the presets already fetched above: a second
            // `get_default_model` call would re-enter the refresh path for nothing.
            let selected_model = match request.selection.requested_model.as_ref() {
                Some(model) => model.clone(),
                None => crate::manager::default_model_from_available(&presets),
            };
            Ok(presets
                .into_iter()
                .find(|preset| preset.model == selected_model || preset.id == selected_model))
        })
    }

    fn create_client(
        &self,
        request: CreateModelClientRequest,
    ) -> ModelFuture<'_, Result<SharedModelClientApi, ModelServiceError>> {
        let this = self.clone();
        Box::pin(async move {
            let effective_model = if let Some(requested_model) = request.selection.requested_model {
                requested_model
            } else {
                this.deps
                    .models_manager
                    .get_default_model(&None, request.selection.refresh.into())
                    .await
            };
            let provider_info =
                this.resolve_provider_for_selection(request.selection.provider_hint.as_deref())?;
            let provider_identity = request
                .selection
                .provider_hint
                .clone()
                .unwrap_or_else(|| provider_info.name.clone());
            let image_provider_info = match request.image_provider.as_deref() {
                Some(image_provider_id) => Some(
                    request
                        .image_provider_info
                        .clone()
                        .or_else(|| this.deps.providers_by_id.get(image_provider_id).cloned())
                        .ok_or_else(|| {
                            ModelServiceError::new(format!(
                                "unknown image provider `{image_provider_id}`"
                            ))
                        })?,
                ),
                None => None,
            };
            let telemetry_factory = DisabledSessionTelemetryFactory;
            let session_telemetry = telemetry_factory.create(SessionTelemetryCreateParams {
                conversation_id: request.thread_id,
                model: effective_model.clone(),
                slug: effective_model.clone(),
                account_id: None,
                account_email: None,
                auth_mode: None,
                auth_env: Default::default(),
                originator: "model_service".to_string(),
                log_user_prompts: false,
                terminal_type: "unknown".to_string(),
                session_source: request.session_source.clone(),
                metrics_service_name: None,
            });
            let descriptor = ModelClientDescriptor {
                model: effective_model,
                provider: request.selection.provider_hint.or_else(|| {
                    this.deps
                        .default_provider
                        .as_ref()
                        .map(|provider| provider.name.clone())
                }),
                image_provider: request.image_provider.clone(),
                default_reasoning_effort: request.reasoning_effort,
                default_service_tier: request.service_tier,
                default_verbosity: request.verbosity,
            };
            let client = ModelClient::new_with_transport_registry(
                this.deps.provider_auth_manager.clone(),
                request.session_id,
                request.thread_id,
                request.installation_id,
                Arc::clone(&this.deps.api_runtime_factory),
                Arc::clone(&this.deps.model_provider_factory),
                provider_info,
                image_provider_info,
                request.session_source,
                request.verbosity,
                request.chat_completions_max_tokens_by_model,
                request.enable_request_compression,
                request.include_timing_metrics,
                request.beta_features_header,
                this.deps.attestation_provider.clone(),
                Arc::clone(&this.provider_transport_states),
                provider_identity,
            );
            Ok(Arc::new(LegacyModelClientAdapter {
                descriptor,
                client,
                models_manager: this.deps.models_manager.clone(),
                model_context_window: this.deps.model_context_window,
                tool_output_token_limit: this.deps.tool_output_token_limit,
                base_instructions: this.deps.base_instructions.clone(),
                personality_enabled: this.deps.personality_enabled,
                model_metadata_overrides: this.deps.model_metadata_overrides.clone(),
                session_telemetry,
            }) as SharedModelClientApi)
        })
    }

    fn execute_provider_http(
        &self,
        request: ProviderHttpRequest,
    ) -> ModelFuture<'_, Result<Response, ModelRequestError>> {
        let this = self.clone();
        Box::pin(async move { this.execute_provider_http_request(request).await })
    }

    fn http_client(&self) -> SharedHttpClientApi {
        Arc::clone(&self.http_client)
    }

    fn refresh_if_new_etag(&self, etag: String) -> ModelFuture<'_, Result<(), ModelServiceError>> {
        let manager = self.deps.models_manager.clone();
        Box::pin(async move {
            manager.refresh_if_new_etag(etag).await;
            Ok(())
        })
    }
}
