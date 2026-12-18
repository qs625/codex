use super::*;
use tracing::warn;

#[cfg(test)]
mod service_tier_tests {
    use super::*;

    #[test]
    fn responses_request_preserves_supported_tier_and_filters_unsupported_tier() {
        let provider_info = ModelProviderInfo::create_openai_provider(None);
        let provider = crate::model_provider_info_to_api_provider(&provider_info, None).unwrap();
        let client = ModelClient::new(
            None,
            SessionId::new(),
            ThreadId::new(),
            "tier-test".to_string(),
            Arc::new(crate::DefaultApiRuntimeFactory::default()),
            Arc::new(crate::DefaultModelProviderFactory),
            provider_info,
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
        );
        let mut model = crate::bundled_models_response()
            .unwrap()
            .models
            .into_iter()
            .find(|model| model.slug == "gpt-6.1-sol")
            .unwrap();
        let prompt = Prompt::default();
        let build = |model: &ModelInfo, tier: Option<&str>| {
            client
                .build_responses_request(
                    &provider,
                    &prompt,
                    None,
                    model,
                    None,
                    ReasoningSummaryConfig::Auto,
                    tier.map(str::to_string),
                )
                .unwrap()
                .service_tier
        };
        assert!(model.supports_service_tier("priority"));
        assert_eq!(build(&model, Some("priority")), Some("priority".to_string()));
        assert_eq!(build(&model, None), None);
        // Display's "fast" is not a provider capability ID.
        assert_eq!(build(&model, Some("fast")), None);
        model.service_tiers.clear();
        assert_eq!(build(&model, Some("priority")), None);
    }
}

impl ModelClient {
    #[allow(clippy::too_many_arguments)]
    /// Creates a new session-scoped `ModelClient`.
    ///
    /// All arguments are expected to be stable for the lifetime of a Codex session. Per-turn values
    /// are passed to [`ModelClientSession::stream`] (and other turn-scoped methods) explicitly.
    pub fn new(
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        session_id: SessionId,
        thread_id: ThreadId,
        installation_id: String,
        api_runtime_factory: SharedApiRuntimeFactory,
        model_provider_factory: SharedModelProviderFactory,
        provider_info: ModelProviderInfo,
        session_source: SessionSource,
        model_verbosity: Option<VerbosityConfig>,
        chat_completions_max_tokens_by_model: HashMap<String, u64>,
        enable_request_compression: bool,
        include_timing_metrics: bool,
        beta_features_header: Option<String>,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
    ) -> Self {
        Self::new_with_transport_registry(
            provider_auth_manager,
            session_id,
            thread_id,
            installation_id,
            api_runtime_factory,
            model_provider_factory,
            provider_info,
            /*image_provider*/ None,
            session_source,
            model_verbosity,
            chat_completions_max_tokens_by_model,
            enable_request_compression,
            include_timing_metrics,
            beta_features_header,
            attestation_provider,
            Arc::new(ModelTransportStateRegistry::default()),
            "standalone".to_string(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_with_transport_registry(
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        session_id: SessionId,
        thread_id: ThreadId,
        installation_id: String,
        api_runtime_factory: SharedApiRuntimeFactory,
        model_provider_factory: SharedModelProviderFactory,
        provider_info: ModelProviderInfo,
        image_provider_info: Option<ModelProviderInfo>,
        session_source: SessionSource,
        model_verbosity: Option<VerbosityConfig>,
        chat_completions_max_tokens_by_model: HashMap<String, u64>,
        enable_request_compression: bool,
        include_timing_metrics: bool,
        beta_features_header: Option<String>,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
        provider_transport_states: Arc<ModelTransportStateRegistry>,
        provider_identity: String,
    ) -> Self {
        let model_provider = model_provider_factory.create_model_provider_for_id(
            &provider_identity,
            provider_info,
            provider_auth_manager.clone(),
        );
        let image_provider = image_provider_info.map(|image_provider_info| {
            model_provider_factory.create_model_provider(
                image_provider_info,
                provider_auth_manager.clone(),
            )
        });
        let codex_api_key_env_enabled = model_provider
            .auth_manager()
            .as_ref()
            .is_some_and(|manager| manager.codex_api_key_env_enabled());
        let auth_env_telemetry = collect_auth_env_telemetry(AuthEnvTelemetryInput {
            provider_env_key: model_provider.info().env_key.as_deref(),
            codex_api_key_env_enabled,
        });
        let include_attestation = model_provider.supports_attestation();
        Self {
            state: Arc::new(ModelClientState {
                session_id,
                thread_id,
                window_generation: AtomicU64::new(0),
                installation_id,
                api_runtime_factory,
                model_provider_factory,
                provider: model_provider,
                image_provider,
                provider_identity,
                auth_env_telemetry,
                session_source,
                model_verbosity,
                chat_completions_max_tokens_by_model,
                enable_request_compression,
                include_timing_metrics,
                beta_features_header,
                include_attestation,
                attestation_provider,
                provider_transport_states,
                cached_websocket_session: StdMutex::new(WebsocketSession::default()),
                cached_ark_response: StdMutex::new(None),
            }),
        }
    }

    /// Creates a fresh turn-scoped streaming session.
    ///
    /// This constructor does not perform network I/O itself; the session opens a websocket lazily
    /// when the first stream request is issued.
    pub fn new_session(&self) -> ModelClientSession {
        ModelClientSession {
            client: self.clone(),
            ark_response: self.state.cached_ark_response.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner).take(),
            websocket_session: self.take_cached_websocket_session(),
            websocket_transport_state: None,
            request_transport_phase: RequestTransportPhase::Uninitialized,
            turn_provider_capabilities: None,
            turn_client_setup: None,
            turn_client_setup_error: None,
            request_client_setup: None,
            request_transport_binding: None,
            turn_state_identity: None,
            turn_state: Arc::new(OnceLock::new()),
            logical_request: Arc::new(StdMutex::new(LogicalRequestState::default())),
        }
    }

    pub fn new_session_with_setup(
        &self,
        setup: model_service_api::ModelProviderRequestSetup,
        capabilities: ProviderCapabilities,
    ) -> ModelClientSession {
        let client_setup = CurrentClientSetup {
            auth: setup.auth,
            auth_source: setup.auth_source,
            api_provider: setup.api_provider,
            api_auth: setup.api_auth,
        };
        let mut session = self.new_session();
        session.turn_provider_capabilities = Some(capabilities);
        session.turn_client_setup = Some(client_setup.clone());
        session.request_client_setup = Some(client_setup);
        session
    }

    pub fn new_session_with_setup_error(
        &self,
        error: model_service_api::ModelServiceError,
        capabilities: ProviderCapabilities,
    ) -> ModelClientSession {
        let mut session = self.new_session();
        session.turn_provider_capabilities = Some(capabilities);
        session.turn_client_setup_error = Some(error);
        session
    }

    pub fn new_session_for_provider(
        &self,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        provider_info: ModelProviderInfo,
    ) -> ModelClientSession {
        if self.state.provider.info() == &provider_info {
            return self.new_session();
        }

        self.clone_with_provider(provider_auth_manager, provider_info)
            .new_session()
    }

    fn clone_with_provider(
        &self,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        provider_info: ModelProviderInfo,
    ) -> Self {
        let provider_identity = provider_info.name.clone();
        let model_provider = self
            .state
            .model_provider_factory
            .create_model_provider(provider_info, provider_auth_manager);
        let codex_api_key_env_enabled = model_provider
            .auth_manager()
            .as_ref()
            .is_some_and(|manager| manager.codex_api_key_env_enabled());
        let auth_env_telemetry = collect_auth_env_telemetry(AuthEnvTelemetryInput {
            provider_env_key: model_provider.info().env_key.as_deref(),
            codex_api_key_env_enabled,
        });
        let include_attestation = model_provider.supports_attestation();
        Self {
            state: Arc::new(ModelClientState {
                session_id: self.state.session_id,
                thread_id: self.state.thread_id,
                window_generation: AtomicU64::new(
                    self.state.window_generation.load(Ordering::Relaxed),
                ),
                installation_id: self.state.installation_id.clone(),
                api_runtime_factory: Arc::clone(&self.state.api_runtime_factory),
                model_provider_factory: Arc::clone(&self.state.model_provider_factory),
                provider: model_provider,
                image_provider: self.state.image_provider.clone(),
                provider_identity,
                auth_env_telemetry,
                session_source: self.state.session_source.clone(),
                model_verbosity: self.state.model_verbosity,
                chat_completions_max_tokens_by_model: self
                    .state
                    .chat_completions_max_tokens_by_model
                    .clone(),
                enable_request_compression: self.state.enable_request_compression,
                include_timing_metrics: self.state.include_timing_metrics,
                beta_features_header: self.state.beta_features_header.clone(),
                include_attestation,
                attestation_provider: self.state.attestation_provider.clone(),
                provider_transport_states: Arc::clone(&self.state.provider_transport_states),
                cached_websocket_session: StdMutex::new(WebsocketSession::default()),
                cached_ark_response: StdMutex::new(None),
            }),
        }
    }

    pub fn auth_manager(&self) -> Option<SharedModelProviderAuthManager> {
        self.state.provider.auth_manager()
    }

    pub fn provider_info(&self) -> &ModelProviderInfo {
        self.state.provider.info()
    }

    pub fn set_window_generation(&self, window_generation: u64) {
        self.state
            .window_generation
            .store(window_generation, Ordering::Relaxed);
        self.store_cached_websocket_session(WebsocketSession::default());
        self.state.cached_ark_response.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner).take();
    }

    pub fn advance_window_generation(&self) {
        self.state.window_generation.fetch_add(1, Ordering::Relaxed);
        self.store_cached_websocket_session(WebsocketSession::default());
        self.state.cached_ark_response.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner).take();
    }

    pub(super) fn current_window_id(&self) -> String {
        let thread_id = self.state.thread_id;
        let window_generation = self.state.window_generation.load(Ordering::Relaxed);
        format!("{thread_id}:{window_generation}")
    }

    fn take_cached_websocket_session(&self) -> WebsocketSession {
        let mut cached_websocket_session = self
            .state
            .cached_websocket_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut *cached_websocket_session)
    }

    pub(super) fn store_cached_websocket_session(&self, websocket_session: WebsocketSession) {
        *self
            .state
            .cached_websocket_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = websocket_session;
    }

    /// Compacts the current conversation history using the Compact endpoint.
    ///
    /// This is a unary call (no streaming) that returns a new list of
    /// `ResponseItem`s representing the compacted transcript.
    ///
    /// The model selection and telemetry context are passed explicitly to keep `ModelClient`
    /// session-scoped.
    pub async fn compact_conversation_history(
        &self,
        prompt: &Prompt,
        model_info: &ModelInfo,
        settings: CompactConversationRequestSettings,
        session_telemetry: &SharedSessionTelemetry,
        compaction_trace: &CompactionTraceContext,
    ) -> Result<model_service_api::CompactionOutput> {
        if prompt.input.is_empty() {
            return Ok(model_service_api::CompactionOutput {
                output: Vec::new(),
                source_usage: Default::default(),
            });
        }
        let client_setup = self.current_client_setup().await?;
        let request_telemetry: Arc<dyn RequestTelemetry> = Self::build_request_telemetry(
            session_telemetry,
            AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                PendingUnauthorizedRetry::default(),
            ),
            RequestRouteTelemetry::for_endpoint(RESPONSES_COMPACT_ENDPOINT),
            self.state.auth_env_telemetry.clone(),
        );
        let request = self.build_responses_request(
            &client_setup.api_provider,
            prompt,
            None,
            model_info,
            settings.effort,
            settings.summary,
            settings.service_tier,
        )?;
        let ResponsesApiRequest {
            model,
            instructions,
            input,
            tools,
            parallel_tool_calls,
            reasoning,
            service_tier,
            prompt_cache_key,
            text,
            ..
        } = request;
        let payload = ApiCompactionInput {
            model: &model,
            input: &input,
            instructions: &instructions,
            tools,
            parallel_tool_calls,
            reasoning,
            service_tier: service_tier.as_deref(),
            prompt_cache_key: prompt_cache_key.as_deref(),
            text,
        };

        let mut extra_headers = ApiHeaderMap::new();
        if let Ok(header_value) = HeaderValue::from_str(&self.state.installation_id) {
            extra_headers.insert(X_CODEX_INSTALLATION_ID_HEADER, header_value);
        }
        extra_headers.extend(build_responses_headers(
            self.state.beta_features_header.as_deref(),
            /*turn_state*/ None,
            /*turn_metadata_header*/ None,
        ));
        extra_headers.extend(self.build_responses_identity_headers());
        extra_headers.extend(build_session_headers(
            Some(self.state.session_id.to_string()),
            Some(self.state.thread_id.to_string()),
        ));
        if let Some(header_value) = self.generate_attestation_header_for().await {
            extra_headers.insert(X_OAI_ATTESTATION_HEADER, header_value);
        }
        let client = self
            .state
            .api_runtime_factory
            .compact_client(client_setup.api_provider, client_setup.api_auth);
        let trace_attempt = compaction_trace.start_attempt(&payload);
        let result = client
            .compact_input(CompactInputRuntimeRequest {
                input: &payload,
                extra_headers,
                request_telemetry: Some(request_telemetry),
            })
            .await
            .map_err(map_api_error);
        trace_attempt.record_result(result.as_ref().map(|value| value.output.as_slice()));
        result
    }

    pub async fn summarize_memories(
        &self,
        raw_memories: Vec<ApiRawMemory>,
        model_info: &ModelInfo,
        effort: Option<ReasoningEffortConfig>,
        session_telemetry: &SharedSessionTelemetry,
    ) -> Result<Vec<ApiMemorySummarizeOutput>> {
        if raw_memories.is_empty() {
            return Ok(Vec::new());
        }

        let client_setup = self.current_client_setup().await?;
        let request_telemetry: Arc<dyn RequestTelemetry> = Self::build_request_telemetry(
            session_telemetry,
            AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                PendingUnauthorizedRetry::default(),
            ),
            RequestRouteTelemetry::for_endpoint(MEMORIES_SUMMARIZE_ENDPOINT),
            self.state.auth_env_telemetry.clone(),
        );
        let client = self
            .state
            .api_runtime_factory
            .memories_client(client_setup.api_provider, client_setup.api_auth);

        let payload = ApiMemorySummarizeInput {
            model: model_info.slug.clone(),
            raw_memories,
            reasoning: effort.map(|effort| Reasoning {
                effort: Some(effort),
                summary: None,
            }),
        };

        client
            .summarize_input(MemorySummarizeRuntimeRequest {
                input: &payload,
                extra_headers: self.build_subagent_headers(),
                request_telemetry: Some(request_telemetry),
            })
            .await
            .map_err(map_api_error)
    }

    pub(super) fn build_request_telemetry(
        session_telemetry: &SharedSessionTelemetry,
        auth_context: AuthRequestTelemetryContext,
        request_route_telemetry: RequestRouteTelemetry,
        auth_env_telemetry: AuthEnvTelemetry,
    ) -> Arc<ApiTelemetry> {
        // Compact and memory-summary endpoints have no turn-scoped sampling
        // lifecycle, but per-send diagnostics still need attempt correlation.
        // Give the request its own logical id and ordinal sequence.
        Arc::new(ApiTelemetry::new(
            session_telemetry.clone(),
            auth_context,
            request_route_telemetry,
            auth_env_telemetry,
            Some(Arc::new(StdMutex::new(LogicalRequestState::default()))),
            None,
        ))
    }

    fn build_reasoning(
        model_info: &ModelInfo,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
    ) -> Option<Reasoning> {
        if model_info.supports_reasoning_summaries {
            Some(Reasoning {
                effort: effort.or_else(|| model_info.default_reasoning_level.clone()),
                summary: if summary == ReasoningSummaryConfig::None {
                    None
                } else {
                    Some(summary)
                },
            })
        } else {
            None
        }
    }

    pub(super) fn build_responses_request(
        &self,
        provider: &ApiProvider,
        prompt: &Prompt,
        prepared_tools_json: Option<&[serde_json::Value]>,
        model_info: &ModelInfo,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
    ) -> Result<ResponsesApiRequest> {
        let instructions = &prompt.base_instructions.text;
        let prepared_input = prompt.get_formatted_responses_input();
        let tools = match prepared_tools_json {
            Some(tools) => tools.to_vec(),
            None => create_tools_json_for_responses_api(&prompt.tools)?,
        };
        let reasoning = Self::build_reasoning(model_info, effort, summary);
        let include = if reasoning.is_some() {
            vec!["reasoning.encrypted_content".to_string()]
        } else {
            Vec::new()
        };
        let verbosity = if model_info.support_verbosity {
            self.state.model_verbosity.or(model_info.default_verbosity)
        } else {
            if self.state.model_verbosity.is_some() {
                warn!(
                    "model_verbosity is set but ignored as the model does not support verbosity: {}",
                    model_info.slug
                );
            }
            None
        };
        let text = create_text_param_for_request(
            verbosity,
            &prompt.output_schema,
            prompt.output_schema_strict,
        );
        let prompt_cache_key = Some(self.state.thread_id.to_string());
        let service_tier =
            service_tier.filter(|service_tier| model_info.supports_service_tier(service_tier));
        let request = ResponsesApiRequest {
            model: model_info.slug.clone(),
            instructions: instructions.clone(),
            input: prepared_input.items,
            input_sources: prepared_input.sources,
            tools,
            tool_choice: "auto".to_string(),
            parallel_tool_calls: prompt.parallel_tool_calls,
            reasoning,
            store: provider.is_azure_responses_endpoint(),
            stream: true,
            include,
            service_tier,
            prompt_cache_key,
            text,
            client_metadata: Some(HashMap::from([(
                X_CODEX_INSTALLATION_ID_HEADER.to_string(),
                self.state.installation_id.clone(),
            )])),
            chat_completions_max_tokens: self
                .state
                .chat_completions_max_tokens_by_model
                .get(&model_info.slug)
                .copied(),
        };
        Ok(request)
    }

    pub fn responses_websocket_enabled(&self) -> bool {
        self.state.provider.info().supports_websockets
    }

    pub(super) fn responses_transport_binding_for(
        &self,
        auth: Option<&auth_types::RequestAuthSnapshot>,
    ) -> ResponsesTransportBinding {
        self.state.provider_transport_states.binding_for_auth(
            &self.state.provider_identity,
            self.state.provider.as_ref(),
            auth,
        )
    }

    pub(super) async fn current_client_setup(&self) -> Result<CurrentClientSetup> {
        let phase = crate::ProviderPhase::start("auth_prepare");
        let result = self.state.provider.request_setup().await;
        phase.finish(if result.is_ok() { "end" } else { "failed" });
        let model_service_api::ModelProviderRequestSetup {
            auth,
            auth_source,
            api_provider,
            api_auth,
        } = result?;
        Ok(CurrentClientSetup {
            auth,
            auth_source,
            api_provider,
            api_auth,
        })
    }

    pub(super) fn capabilities_for_client_setup(
        &self,
        setup: &CurrentClientSetup,
    ) -> ProviderCapabilities {
        self.state.provider.capabilities_for_request_setup(
            &model_service_api::ModelProviderRequestSetup {
                auth: setup.auth.clone(),
                auth_source: setup.auth_source,
                api_provider: setup.api_provider.clone(),
                api_auth: Arc::clone(&setup.api_auth),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    use async_trait::async_trait;
    use auth_types::AuthMode;
    use auth_types::BearerRequestAuthSnapshot;
    use auth_types::RequestAuthSnapshot;
    use login::AuthMethod;
    use login::ExternalAuth;
    use login::ExternalAuthRefreshContext;
    use login::ExternalAuthRefreshError;
    use login::ExternalAuthTokens;
    use model_service_api::DisabledApiRuntimeFactory;
    use model_service_api::ModelProviderAuthFuture;
    use model_service_api::ModelProviderAuthManager;
    use model_service_api::ModelProviderUnauthorizedRecovery;
    use model_service_api::ProviderAccountError;
    use protocol::account::ProviderAccount;
    use protocol::protocol::SessionSource;

    use crate::DefaultModelProviderFactory;

    use super::*;

    #[derive(Debug)]
    struct CountingAuthManager {
        auth: Mutex<RequestAuthSnapshot>,
        auth_calls: AtomicUsize,
    }

    impl CountingAuthManager {
        fn new(auth: RequestAuthSnapshot) -> Self {
            Self {
                auth: Mutex::new(auth),
                auth_calls: AtomicUsize::new(0),
            }
        }
    }

    impl ModelProviderAuthManager for CountingAuthManager {
        fn auth(&self) -> ModelProviderAuthFuture<'_, Option<RequestAuthSnapshot>> {
            self.auth_calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move { self.auth_cached() })
        }

        fn auth_cached(&self) -> Option<RequestAuthSnapshot> {
            Some(
                self.auth
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
            )
        }

        fn account(&self) -> std::result::Result<Option<ProviderAccount>, ProviderAccountError> {
            Ok(None)
        }

        fn codex_api_key_env_enabled(&self) -> bool {
            false
        }

        fn unauthorized_recovery(&self) -> Option<Box<dyn ModelProviderUnauthorizedRecovery>> {
            None
        }
    }

    #[derive(Debug)]
    struct ApiKeyThenUnavailableExternalAuth {
        resolve_calls: AtomicUsize,
    }

    #[async_trait]
    impl ExternalAuth for ApiKeyThenUnavailableExternalAuth {
        fn auth_mode(&self) -> AuthMode {
            AuthMode::ApiKey
        }

        async fn resolve(&self) -> std::io::Result<Option<ExternalAuthTokens>> {
            let call = self.resolve_calls.fetch_add(1, Ordering::Relaxed);
            if call == 0 {
                Ok(Some(ExternalAuthTokens::access_token_only(
                    "external-api-key",
                )))
            } else {
                Ok(None)
            }
        }

        async fn refresh(
            &self,
            _context: ExternalAuthRefreshContext,
        ) -> std::result::Result<ExternalAuthTokens, ExternalAuthRefreshError> {
            Err(ExternalAuthRefreshError::transient(std::io::Error::other(
                "external auth became unavailable",
            )))
        }
    }

    #[tokio::test]
    async fn prepared_turn_session_reuses_one_auth_snapshot() {
        let auth = RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("token-a".to_string()),
            account_id: Some("account-a".to_string()),
            chatgpt_user_id: Some("user-a".to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        });
        let auth_manager = Arc::new(CountingAuthManager::new(auth.clone()));
        let mut provider =
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string()));
        provider.supports_websockets = true;
        let client = ModelClient::new(
            Some(auth_manager.clone()),
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(DisabledApiRuntimeFactory),
            Arc::new(DefaultModelProviderFactory),
            provider,
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
        );

        let setup = client
            .current_client_setup()
            .await
            .expect("request setup should resolve");

        assert_eq!(auth_manager.auth_calls.load(Ordering::Relaxed), 1);
        assert_eq!(setup.auth.as_ref(), Some(&auth));
        let mut headers = ApiHeaderMap::new();
        setup.api_auth.add_auth_headers(&mut headers);
        assert_eq!(
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer token-a")
        );
        assert_eq!(
            headers
                .get("ChatGPT-Account-ID")
                .and_then(|value| value.to_str().ok()),
            Some("account-a")
        );

        let mut session = client.new_session_with_setup(
            model_service_api::ModelProviderRequestSetup {
                auth: setup.auth,
                auth_source: setup.auth_source,
                api_provider: setup.api_provider,
                api_auth: setup.api_auth,
            },
            ProviderCapabilities::default(),
        );
        session.begin_request_transport();
        let first_request_setup = session
            .ensure_request_client_setup()
            .await
            .expect("prepared setup should initialize the first request");
        session.begin_request_transport();
        let second_request_setup = session
            .ensure_request_client_setup()
            .await
            .expect("prepared setup should initialize the next request");

        assert_eq!(auth_manager.auth_calls.load(Ordering::Relaxed), 1);
        assert_eq!(first_request_setup.auth.as_ref(), Some(&auth));
        assert_eq!(second_request_setup.auth.as_ref(), Some(&auth));
    }

    #[tokio::test]
    async fn unprepared_turn_session_records_capabilities_from_first_request_setup() {
        let auth = RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("token-a".to_string()),
            account_id: Some("account-a".to_string()),
            chatgpt_user_id: Some("user-a".to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        });
        let auth_manager = Arc::new(CountingAuthManager::new(auth));
        let client = ModelClient::new_with_transport_registry(
            Some(auth_manager.clone()),
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(DisabledApiRuntimeFactory),
            Arc::new(DefaultModelProviderFactory),
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string())),
            /*image_provider*/ None,
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
            Arc::new(ModelTransportStateRegistry::default()),
            model_service_api::OPENAI_PROVIDER_ID.to_string(),
        );
        let mut session = client.new_session();

        session.begin_request_transport();
        session
            .ensure_request_client_setup()
            .await
            .expect("first unprepared request setup should resolve");

        assert_eq!(auth_manager.auth_calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            session
                .turn_provider_capabilities
                .map(|capabilities| capabilities.web_search_content),
            Some(model_service_api::WebSearchContentCapability::Text)
        );
    }

    #[tokio::test]
    async fn failed_prepared_setup_is_replayed_without_auth_reresolution() {
        let auth = RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode: AuthMode::Chatgpt,
            token: Some("token-a".to_string()),
            account_id: Some("account-a".to_string()),
            chatgpt_user_id: Some("user-a".to_string()),
            is_workspace_account: true,
            is_fedramp_account: false,
        });
        let auth_manager = Arc::new(CountingAuthManager::new(auth));
        let client = ModelClient::new(
            Some(auth_manager.clone()),
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(DisabledApiRuntimeFactory),
            Arc::new(DefaultModelProviderFactory),
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string())),
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
        );
        let mut session = client.new_session_with_setup_error(
            model_service_api::ModelServiceError::new("planned setup failure"),
            ProviderCapabilities::default(),
        );

        session.begin_request_transport();
        let error = session
            .ensure_request_client_setup()
            .await
            .err()
            .expect("prepared setup failure should stop before request resolution");

        assert!(
            error
                .to_string()
                .contains("provider request setup failed during turn planning")
        );
        assert_eq!(auth_manager.auth_calls.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn prepared_external_api_key_drives_schema_and_first_request_from_one_snapshot() {
        let auth_manager = login::AuthManager::from_auth_for_testing(
            AuthMethod::create_dummy_chatgpt_auth_for_testing(),
        );
        let external_auth = Arc::new(ApiKeyThenUnavailableExternalAuth {
            resolve_calls: AtomicUsize::new(0),
        });
        auth_manager.set_external_auth(external_auth.clone());
        let provider_info =
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string()));
        let provider = crate::create_model_provider_for_id(
            model_service_api::OPENAI_PROVIDER_ID,
            provider_info.clone(),
            Some(auth_manager.clone()),
        );
        let prepared_setup = provider
            .request_setup()
            .await
            .expect("external API key request setup should resolve");
        let capabilities = provider.capabilities_for_request_setup(&prepared_setup);

        assert_eq!(
            capabilities.web_search_content,
            model_service_api::WebSearchContentCapability::TextAndImage
        );
        assert_eq!(
            capabilities
                .web_search_content
                .negotiate(protocol::openai_models::WebSearchToolType::TextAndImage),
            Some(protocol::openai_models::WebSearchToolType::TextAndImage)
        );
        assert_eq!(external_auth.resolve_calls.load(Ordering::Relaxed), 1);

        let model_provider_auth_manager =
            login::model_provider_auth_manager(Some(auth_manager.clone()));
        let client = ModelClient::new(
            model_provider_auth_manager,
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(DisabledApiRuntimeFactory),
            Arc::new(DefaultModelProviderFactory),
            provider_info,
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
        );
        let mut session = client.new_session_with_setup(
            model_service_api::ModelProviderRequestSetup {
                auth: prepared_setup.auth,
                auth_source: prepared_setup.auth_source,
                api_provider: prepared_setup.api_provider,
                api_auth: prepared_setup.api_auth,
            },
            capabilities,
        );

        session.begin_request_transport();
        let actual_first_request = session
            .ensure_request_client_setup()
            .await
            .expect("first request should reuse prepared setup");

        assert_eq!(external_auth.resolve_calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            actual_first_request
                .auth
                .as_ref()
                .map(RequestAuthSnapshot::auth_mode),
            Some(AuthMode::ApiKey)
        );
        let mut headers = ApiHeaderMap::new();
        actual_first_request.api_auth.add_auth_headers(&mut headers);
        assert_eq!(
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer external-api-key")
        );

        let later_auth = auth_manager
            .auth()
            .await
            .expect("cached ChatGPT auth should remain available");
        assert_eq!(external_auth.resolve_calls.load(Ordering::Relaxed), 2);
        assert_eq!(later_auth.auth_mode(), AuthMode::Chatgpt);
    }

    /// The request body only carries a `reasoning` object when the model
    /// advertises reasoning-summary support. The configured fallback catalog
    /// must therefore set that bit, or the first turn silently drops the
    /// user's configured effort.
    #[test]
    fn build_reasoning_matches_fallback_capability_bits() {
        use model_service_api::DEEPSEEK_PROVIDER_ID;
        use model_service_api::ModelMetadataOverride;
        use model_service_api::TRAEX_PROVIDER_ID;
        use protocol::openai_models::ReasoningEffort;

        for provider_id in [TRAEX_PROVIDER_ID, DEEPSEEK_PROVIDER_ID] {
            let overrides = vec![ModelMetadataOverride {
                model: "configured-model".to_string(),
                provider: Some(provider_id.to_string()),
                context_window: None,
            }];
            let fallback =
                crate::test_support::configured_fallback_models_for_tests(provider_id, &overrides);
            let model_info = fallback.first().expect("configured fallback model");

            let reasoning = ModelClient::build_reasoning(
                model_info,
                Some(ReasoningEffort::LOW),
                ReasoningSummaryConfig::Auto,
            )
            .unwrap_or_else(|| panic!("{provider_id}: first turn must send a reasoning object"));

            assert_eq!(reasoning.effort, Some(ReasoningEffort::LOW));
        }
    }
}

#[cfg(test)]
mod body_size_telemetry_tests {
    use super::*;

    struct NoAuth;
    impl model_service_api::AuthProvider for NoAuth {
        fn add_auth_headers(&self, _: &mut http::HeaderMap) {}
    }

    fn session_telemetry() -> SharedSessionTelemetry {
        use session_telemetry_api::SessionTelemetryFactory;
        session_telemetry_api::DisabledSessionTelemetryFactory.create(
            session_telemetry_api::SessionTelemetryCreateParams {
                conversation_id: protocol::ThreadId::new(),
                model: "fixture".into(),
                slug: "fixture".into(),
                account_id: None,
                account_email: None,
                auth_mode: None,
                auth_env: Default::default(),
                originator: "body-size-fixture".into(),
                log_user_prompts: false,
                terminal_type: "test".into(),
                session_source: protocol::protocol::SessionSource::Exec,
                metrics_service_name: None,
            },
        )
    }

    #[test]
    fn compact_telemetry_correlates_attempts_without_a_turn_lifecycle() {
        // `/responses/compact` has no turn-scoped sampling lifecycle. The
        // per-request logical request that `build_request_telemetry` installs is
        // what lets attempt lookup succeed, and attempt lookup is the
        // precondition for attaching the body-size probe.
        let auth = NoAuth;
        let telemetry = ModelClient::build_request_telemetry(
            &session_telemetry(),
            AuthRequestTelemetryContext::new(None, &auth, PendingUnauthorizedRetry::default()),
            RequestRouteTelemetry::for_endpoint("compact"),
            AuthEnvTelemetry::default(),
        );
        telemetry.on_request_send_started(1);
        assert!(
            telemetry.has_recorded_attempt_for_test(1),
            "a compact attempt must have a correlated ProviderAttemptContext"
        );
    }

    #[test]
    fn telemetry_without_a_logical_request_records_no_attempt() {
        // Guard the regression: this is the pre-fix behavior that made the
        // body-size probe silently no-op on compact/memories endpoints.
        let auth = NoAuth;
        let telemetry = ApiTelemetry::new(
            session_telemetry(),
            AuthRequestTelemetryContext::new(None, &auth, PendingUnauthorizedRetry::default()),
            RequestRouteTelemetry::for_endpoint("compact"),
            AuthEnvTelemetry::default(),
            None,
            None,
        );
        telemetry.on_request_send_started(1);
        assert!(!telemetry.has_recorded_attempt_for_test(1));
    }
}
