use super::*;
use super::stream::response_event_is_metadata;
use crate::responses_websocket_client::is_websocket_request_send_closed_error;
use crate::responses_websocket_client::is_websocket_stream_disconnect_error;
use model_service_api::ProviderRequestCompression;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

static NEXT_LOGICAL_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_logical_request_id() -> u64 {
    NEXT_LOGICAL_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

fn apply_chatgpt_responses_compatibility_headers(
    headers: &mut ApiHeaderMap,
    is_openai_provider: bool,
    auth: Option<&auth_types::RequestAuthSnapshot>,
) {
    if !is_openai_provider
        || !auth.is_some_and(auth_types::RequestAuthSnapshot::uses_codex_backend)
    {
        return;
    }
    if let Some(user_agent) = crate::chatgpt_responses_user_agent() {
        headers.insert(http::header::USER_AGENT, user_agent);
    }
    headers.insert(
        "version",
        HeaderValue::from_static(crate::CHATGPT_RESPONSES_COMPATIBILITY_VERSION),
    );
}

struct ModelLogicalRequestScope {
    state: Arc<StdMutex<LogicalRequestState>>,
    id: u64,
}

impl model_service_api::LogicalRequestScope for ModelLogicalRequestScope {}

impl Drop for ModelLogicalRequestScope {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock()
            && state.id == Some(self.id)
        {
            state.id = None;
            state.next_send_ordinal = 0;
        }
    }
}

fn same_prepared_transport(current: &CurrentClientSetup, replacement: &CurrentClientSetup) -> bool {
    let current_provider = &current.api_provider;
    let replacement_provider = &replacement.api_provider;
    current.auth_source != model_service_api::ModelProviderRequestAuthSource::ProviderConfigured
        && current.auth_source == replacement.auth_source
        && current.auth == replacement.auth
        && current_provider.name == replacement_provider.name
        && current_provider.base_url == replacement_provider.base_url
        && current_provider.query_params == replacement_provider.query_params
        && current_provider.headers == replacement_provider.headers
        && current_provider.retry.max_attempts == replacement_provider.retry.max_attempts
        && current_provider.retry.base_delay == replacement_provider.retry.base_delay
        && current_provider.retry.max_delay == replacement_provider.retry.max_delay
        && current_provider.retry.retry_429 == replacement_provider.retry.retry_429
        && current_provider.retry.retry_5xx == replacement_provider.retry.retry_5xx
        && current_provider.retry.retry_transport == replacement_provider.retry.retry_transport
        && current_provider.stream_idle_timeout == replacement_provider.stream_idle_timeout
}

fn provider_capabilities_cover(
    available: ProviderCapabilities,
    planned: ProviderCapabilities,
) -> bool {
    let hosted_web_search_covers = matches!(
        (available.hosted_web_search, planned.hosted_web_search),
        (
            HostedWebSearchCapability::Available,
            HostedWebSearchCapability::Available | HostedWebSearchCapability::Unavailable
        ) | (
            HostedWebSearchCapability::Unavailable,
            HostedWebSearchCapability::Unavailable
        )
    );
    let web_search_covers = matches!(
        (available.web_search_content, planned.web_search_content),
        (
            WebSearchContentCapability::TextAndImage,
            WebSearchContentCapability::TextAndImage
                | WebSearchContentCapability::Text
                | WebSearchContentCapability::Disabled
        ) | (
            WebSearchContentCapability::Text,
            WebSearchContentCapability::Text | WebSearchContentCapability::Disabled
        ) | (
            WebSearchContentCapability::Disabled,
            WebSearchContentCapability::Disabled
        )
    );
    (!planned.namespace_tools || available.namespace_tools)
        && (!planned.freeform_exec_tool || available.freeform_exec_tool)
        && (!planned.replay_reasoning_content || available.replay_reasoning_content)
        && (!planned.requires_full_history || available.requires_full_history)
        && (!planned.image_generation || available.image_generation)
        && (!planned.standalone_image_generation || available.standalone_image_generation)
        && hosted_web_search_covers
        && web_search_covers
}

impl Drop for ModelClientSession {
    fn drop(&mut self) {
        if let Some(hint) = self.ark_response.take() {
            self.client.state.cached_ark_response.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert(hint);
        }
        let mut websocket_session = std::mem::take(&mut self.websocket_session);
        websocket_session.last_request = None;
        websocket_session.last_response_rx = None;
        self.client
            .store_cached_websocket_session(websocket_session);
    }
}

impl ModelClientSession {
    pub(super) fn attempt_invocation_context(
        &self,
        backend: AttemptInvocationBackend,
        visible_images: model_service_api::ModelVisibleImageIndex,
    ) -> Arc<AttemptInvocationContext> {
        Arc::new(AttemptInvocationContext {
            api_runtime_factory: Arc::clone(&self.client.state.api_runtime_factory),
            backend,
            image_provider: self.client.state.image_provider.clone(),
            visible_images,
        })
    }

    pub fn begin_logical_request(&mut self) -> Box<dyn model_service_api::LogicalRequestScope> {
        let id = next_logical_request_id();
        let mut state = self
            .logical_request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        debug_assert!(state.id.is_none(), "logical request lifecycle overlaps");
        state.id = Some(id);
        state.next_send_ordinal = 0;
        drop(state);
        Box::new(ModelLogicalRequestScope {
            state: Arc::clone(&self.logical_request),
            id,
        })
    }

    pub fn approved_note_retry_backoff(&mut self, retry_ordinal: u64, planned_delay: Duration) {
        let logical_request_id = self
            .logical_request
            .lock()
            .ok()
            .map(|mut state| {
                state.id.unwrap_or_else(|| {
                    let id = next_logical_request_id();
                    state.id = Some(id);
                    id
                })
            })
            .unwrap_or_else(next_logical_request_id);
        tracing::trace!(
            target: "codex_otel.trace_safe",
            event = "provider_retry_backoff",
            logical_request_id,
            retry_ordinal,
            planned_delay_ms = planned_delay.as_millis() as u64,
        );
    }

    fn direct_logical_request_scope(
        &mut self,
    ) -> Option<Box<dyn model_service_api::LogicalRequestScope>> {
        self.logical_request
            .lock()
            .ok()
            .is_some_and(|state| state.id.is_none())
            .then(|| self.begin_logical_request())
    }

    fn next_provider_attempt_context(&mut self) -> model_service_api::ProviderAttemptContext {
        // Direct model-service consumers that do not use thread-service still
        // receive a well-formed single-request correlation.
        let mut state = self
            .logical_request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let logical_request_id = state.id.unwrap_or_else(|| {
            let id = next_logical_request_id();
            state.id = Some(id);
            id
        });
        state.next_send_ordinal = state.next_send_ordinal.saturating_add(1);
        let send_ordinal = state.next_send_ordinal;
        model_service_api::ProviderAttemptContext {
            logical_request_id,
            send_ordinal,
        }
    }
    pub fn replace_prepared_request(
        &mut self,
        prepared_request: model_service_api::PreparedModelProviderRequest,
    ) {
        self.turn_provider_capabilities = Some(prepared_request.capabilities);
        self.settle_active_probe_unhealthy();
        self.request_transport_phase = RequestTransportPhase::Uninitialized;
        self.request_transport_binding = None;
        match prepared_request.setup {
            Ok(setup) => {
                let client_setup = CurrentClientSetup {
                    auth: setup.auth,
                    auth_source: setup.auth_source,
                    api_provider: setup.api_provider,
                    api_auth: setup.api_auth,
                };
                let can_reuse_prewarmed_transport = self
                    .turn_client_setup
                    .as_ref()
                    .is_some_and(|current| same_prepared_transport(current, &client_setup));
                if !can_reuse_prewarmed_transport {
                    self.reset_websocket_session_local();
                    self.websocket_transport_state = None;
                    self.turn_state_identity = None;
                    self.turn_state = Arc::new(OnceLock::new());
                }
                self.turn_client_setup = Some(client_setup.clone());
                self.turn_client_setup_error = None;
                self.request_client_setup = Some(client_setup);
            }
            Err(error) => {
                self.ark_response = None;
                self.reset_websocket_session_local();
                self.websocket_transport_state = None;
                self.turn_state_identity = None;
                self.turn_state = Arc::new(OnceLock::new());
                self.turn_client_setup = None;
                self.turn_client_setup_error = Some(error);
                self.request_client_setup = None;
            }
        }
    }

    pub fn begin_request_transport(&mut self) {
        self.settle_active_probe_unhealthy();
        self.request_transport_phase = RequestTransportPhase::Uninitialized;
        self.request_client_setup = self.turn_client_setup.clone();
        self.request_transport_binding = None;
    }

    pub fn fallback_transport_active(&self) -> bool {
        matches!(
            self.request_transport_phase,
            RequestTransportPhase::HttpFallback
        )
    }

    pub fn websocket_probe_active(&self) -> bool {
        matches!(
            self.request_transport_phase,
            RequestTransportPhase::WebSocketProbe { .. }
        )
    }

    pub fn reset_websocket_session(&mut self) {
        self.settle_active_probe_unhealthy();
        self.reset_websocket_session_local();
    }

    pub(super) fn reset_websocket_session_local(&mut self) {
        self.websocket_session.connection = None;
        self.websocket_session.connection_transport_state = None;
        self.websocket_session.transport_identity = None;
        self.websocket_session.last_request = None;
        self.websocket_session.last_response_rx = None;
        self.websocket_session
            .set_connection_reused(/*connection_reused*/ false);
    }

    fn settle_active_probe_unhealthy(&self) {
        if let RequestTransportPhase::WebSocketProbe { lease, .. } = &self.request_transport_phase {
            lease.mark_unhealthy();
        }
    }

    fn bind_websocket_transport(
        &mut self,
        identity: &ProviderTransportIdentity,
        state: Arc<ResponsesTransportState>,
    ) {
        if self.websocket_session.connection.is_some()
            && self
                .websocket_session
                .transport_identity
                .as_ref()
                .is_none_or(|connected_identity| connected_identity != identity)
        {
            self.reset_websocket_session_local();
        }
        self.websocket_transport_state = Some(state);
    }

    fn initialize_request_transport(&mut self, client_setup: CurrentClientSetup) {
        if !matches!(
            self.request_transport_phase,
            RequestTransportPhase::Uninitialized
        ) {
            return;
        }
        let binding = self
            .client
            .responses_transport_binding_for(client_setup.auth.as_ref());
        if self
            .turn_state_identity
            .as_ref()
            .is_some_and(|identity| identity != &binding.identity)
        {
            self.reset_websocket_session_local();
            self.turn_state = Arc::new(OnceLock::new());
        }
        self.turn_state_identity = Some(binding.identity.clone());
        self.request_transport_binding = Some(binding.clone());
        self.request_client_setup = Some(client_setup);
        if !self.client.responses_websocket_enabled() {
            self.request_transport_phase = RequestTransportPhase::NonWebSocket;
            return;
        }

        let ResponsesTransportBinding {
            identity,
            state,
            auth_owner_id: _,
        } = binding;
        match state.admit_request() {
            ResponsesTransportAdmission::WebSocket => {
                self.bind_websocket_transport(&identity, Arc::clone(&state));
                self.request_transport_phase = RequestTransportPhase::WebSocket { state };
            }
            ResponsesTransportAdmission::WebSocketProbe { lease } => {
                self.bind_websocket_transport(&identity, Arc::clone(&state));
                self.request_transport_phase = RequestTransportPhase::WebSocketProbe {
                    state: Arc::clone(&state),
                    lease: Arc::new(RequestProbeLease::new(state, lease)),
                };
            }
            ResponsesTransportAdmission::Http => {
                self.websocket_transport_state = None;
                self.websocket_session = WebsocketSession::default();
                self.request_transport_phase = RequestTransportPhase::HttpFallback;
            }
        }
        let phase = crate::ProviderPhase::start("request_transport_selected");
        phase.finish(match self.request_transport_phase {
            RequestTransportPhase::WebSocket { .. } => "websocket",
            RequestTransportPhase::WebSocketProbe { .. } => "websocket_probe",
            RequestTransportPhase::HttpFallback => "http_fallback",
            _ => "non_websocket",
        });
    }

    pub(super) async fn ensure_request_client_setup(&mut self) -> Result<CurrentClientSetup> {
        if let Some(error) = self.turn_client_setup_error.as_ref() {
            return Err(ProtocolErr::Fatal(format!(
                "provider request setup failed during turn planning: {error}"
            )));
        }
        if let Some(client_setup) = self.request_client_setup.clone() {
            if matches!(
                self.request_transport_phase,
                RequestTransportPhase::Uninitialized
            ) {
                self.initialize_request_transport(client_setup.clone());
            }
            return Ok(client_setup);
        }
        let client_setup = self.client.current_client_setup().await?;
        self.turn_provider_capabilities =
            Some(self.client.capabilities_for_client_setup(&client_setup));
        self.initialize_request_transport(client_setup.clone());
        Ok(client_setup)
    }

    pub(super) async fn refresh_request_client_setup(&mut self) -> Result<CurrentClientSetup> {
        let prepared_turn_setup = self.turn_client_setup.is_some();
        let client_setup = self.client.current_client_setup().await?;
        let refreshed_capabilities = self.client.capabilities_for_client_setup(&client_setup);
        if self
            .turn_provider_capabilities
            .is_some_and(|planned| !provider_capabilities_cover(refreshed_capabilities, planned))
        {
            self.settle_active_probe_unhealthy();
            return Err(ProtocolErr::Fatal(
                "provider capabilities changed incompatibly during authentication recovery"
                    .to_string(),
            ));
        }
        let refreshed_binding = self
            .client
            .responses_transport_binding_for(client_setup.auth.as_ref());
        let Some(current_binding) = self.request_transport_binding.clone() else {
            self.settle_active_probe_unhealthy();
            return Err(ProtocolErr::Fatal(
                "model request transport binding was lost during authentication recovery"
                    .to_string(),
            ));
        };
        let same_identity = current_binding.identity == refreshed_binding.identity;
        if !current_binding.is_same_identity_or_owner_upgrade(&refreshed_binding) {
            self.settle_active_probe_unhealthy();
            return Err(ProtocolErr::Fatal(
                "authentication owner changed while a model request was in flight".to_string(),
            ));
        }
        if !same_identity {
            if self.websocket_session.transport_identity.as_ref() == Some(&current_binding.identity)
            {
                self.websocket_session.transport_identity =
                    Some(refreshed_binding.identity.clone());
            }
            if self.turn_state_identity.as_ref() == Some(&current_binding.identity) {
                self.turn_state_identity = Some(refreshed_binding.identity.clone());
            }
        }
        self.request_transport_binding = Some(refreshed_binding);
        if prepared_turn_setup {
            self.turn_client_setup = Some(client_setup.clone());
        }
        self.request_client_setup = Some(client_setup.clone());
        Ok(client_setup)
    }

    fn active_probe_lease(&self) -> Option<Arc<RequestProbeLease>> {
        match &self.request_transport_phase {
            RequestTransportPhase::WebSocketProbe { lease, .. } => Some(Arc::clone(lease)),
            _ => None,
        }
    }

    pub async fn send_response_processed(&self, response_id: &str) {
        let Some(connection) = self.websocket_session.connection.as_ref() else {
            return;
        };
        if let Err(err) = connection
            .send_response_processed(response_id.to_string())
            .await
        {
            debug!("failed to send response.processed websocket request: {err}");
        }
    }

    async fn build_responses_options(
        &self,
        turn_metadata_header: Option<&str>,
        compression: Compression,
        auth: Option<&auth_types::RequestAuthSnapshot>,
        max_request_bytes: Option<usize>,
    ) -> ApiResponsesOptions {
        let turn_metadata_header = parse_turn_metadata_header(turn_metadata_header);
        let session_id = self.client.state.session_id.to_string();
        let thread_id = self.client.state.thread_id.to_string();
        ApiResponsesOptions {
            session_id: Some(session_id),
            thread_id: Some(thread_id),
            session_source: Some(self.client.state.session_source.clone()),
            extra_headers: {
                let mut headers = build_responses_headers(
                    self.client.state.beta_features_header.as_deref(),
                    Some(&self.turn_state),
                    turn_metadata_header.as_ref(),
                );
                headers.extend(self.client.build_responses_identity_headers());
                if let Some(header_value) = self.client.generate_attestation_header_for().await {
                    headers.insert(X_OAI_ATTESTATION_HEADER, header_value);
                }
                apply_chatgpt_responses_compatibility_headers(
                    &mut headers,
                    self.client.state.provider.info().is_openai(),
                    auth,
                );
                headers
            },
            compression,
            turn_state: Some(Arc::clone(&self.turn_state)),
            max_request_bytes,
        }
    }

    fn responses_request_compression(
        &self,
        auth: Option<&auth_types::RequestAuthSnapshot>,
    ) -> Compression {
        if !self.client.state.enable_request_compression {
            return Compression::None;
        }
        let provider = self.client.state.provider.info();
        // OpenAI / codex backend: always compress (unchanged behavior).
        let openai_or_codex_backend = provider.is_openai()
            && auth.is_some_and(auth_types::RequestAuthSnapshot::uses_codex_backend);
        // Any other provider: compress only when its endpoint explicitly
        // declares it can decode `Content-Encoding: zstd`. Default is off, so a
        // server that does not decompress never receives a body it can't parse.
        let provider_declares_zstd =
            provider.request_compression == ProviderRequestCompression::Zstd;
        if openai_or_codex_backend || provider_declares_zstd {
            Compression::Zstd
        } else {
            Compression::None
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[instrument(
        name = "model_client.stream_responses_api",
        level = "info",
        skip_all,
        fields(
            model = %model_info.slug,
            wire_api = %self.client.state.provider.info().wire_api,
            transport = "responses_http",
            http.method = "POST",
            api.path = "responses",
            turn.has_metadata_header = turn_metadata_header.is_some()
        )
    )]
    async fn stream_responses_api(
        &mut self,
        prompt: &Prompt,
        prepared_tools_json: Option<&[serde_json::Value]>,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        inference_trace: &InferenceTraceContext,
        client_setup: CurrentClientSetup,
        usage_invocation: Option<&Arc<dyn model_service_api::ModelUsageInvocation>>,
        request_retry_observer: Option<&model_service_api::SharedRequestRetryObserver>,
    ) -> Result<(
        ResponseStream,
        model_service_api::SharedModelAttemptInvocationContext,
    )> {
        let auth_manager = self.client.state.provider.auth_manager();
        let mut auth_recovery = auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.unauthorized_recovery());
        let mut pending_retry = PendingUnauthorizedRetry::default();
        let mut client_setup = client_setup;
        let mut ark_predecessor_rebuilt = false;
        loop {
            let request_auth_context = AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                pending_retry,
            );
            let (http_telemetry, request_telemetry, sse_telemetry) =
                Self::build_streaming_telemetry(
                    session_telemetry,
                    request_auth_context,
                    RequestRouteTelemetry::for_endpoint(RESPONSES_ENDPOINT),
                    self.client.state.auth_env_telemetry.clone(),
                    Some(Arc::clone(&self.logical_request)),
                    usage_invocation.cloned(),
                    request_retry_observer.cloned(),
                );
            let compression = self.responses_request_compression(client_setup.auth.as_ref());
            let mut options = self
                .build_responses_options(
                    turn_metadata_header,
                    compression,
                    client_setup.auth.as_ref(),
                    model_info.max_request_bytes(),
                )
                .await;

            let request = self.client.build_responses_request(
                &client_setup.api_provider,
                prompt,
                prepared_tools_json,
                model_info,
                effort.clone(),
                summary,
                service_tier.clone(),
            )?;
            let request = FinalizedResponsesApiRequest::finalize_with_provider_capabilities(
                request,
                self.client.capabilities_for_client_setup(&client_setup),
            );
            let ark_request = self.prepare_ark_http_request(&request, &client_setup.api_provider).await;
            let request = ark_request.as_ref().map_or(request, |ark| ark.request.clone());
            let visible_images = model_visible_image_index(request.input());
            let input_sources = request.input_sources().to_vec();
            let inference_trace_attempt = inference_trace.start_attempt();
            inference_trace_attempt.add_request_headers(&mut options.extra_headers);
            inference_trace_attempt.record_started(&request);
            let client = self.client.state.api_runtime_factory.responses_client(
                client_setup.api_provider.clone(),
                Arc::clone(&client_setup.api_auth),
            );
            let stream_result = client
                .stream_request(ResponsesStreamRuntimeRequest {
                    request,
                    options,
                    request_telemetry: Some(request_telemetry),
                    sse_telemetry: Some(sse_telemetry),
                })
                .await;

            match stream_result {
                Ok(stream) => {
                    let (mut stream, completed) = map_response_stream(
                        stream,
                        session_telemetry.clone(),
                        inference_trace_attempt,
                        None,
                        http_telemetry.latest_http_attempt_context(),
                        false,
                        http_telemetry.latest_http_usage_attempt(),
                    );
                    if let Some(ark) = ark_request {
                        stream.ark_cache_completion = Some(
                            super::ark_cache::ArkCompletionReceipt::new(completed, ark.accepted),
                        );
                        self.ark_response = Some(ark.hint);
                    }
                    let attempt_context = self.attempt_invocation_context(
                        AttemptInvocationBackend::Bound {
                            api_provider: client_setup.api_provider.clone(),
                            api_auth: Arc::clone(&client_setup.api_auth),
                        },
                        visible_images,
                    );
                    return Ok((stream, attempt_context));
                }
                Err(ref err) if !ark_predecessor_rebuilt
                    && ark_request.as_ref().is_some_and(|ark| ark.rejects_missing_predecessor(err)) =>
                {
                    // Opening failed before any stream/model output was
                    // delivered. The next iteration rebuilds from canonical
                    // history, including already executed tool outputs.
                    self.ark_response = None;
                    ark_predecessor_rebuilt = true;
                    inference_trace_attempt.record_failed(
                        "Ark cached predecessor unavailable",
                        None,
                        &[],
                    );
                    continue;
                }
                Err(ApiError::Transport(
                    unauthorized_transport @ TransportError::Http { status, .. },
                )) if status == HttpStatusCode::UNAUTHORIZED => {
                    let response_debug_context =
                        extract_response_debug_context(&unauthorized_transport);
                    inference_trace_attempt.record_failed(
                        &unauthorized_transport,
                        response_debug_context.request_id.as_deref(),
                        /*output_items*/ &[],
                    );
                    pending_retry = PendingUnauthorizedRetry::from_recovery(
                        handle_unauthorized(
                            unauthorized_transport,
                            &mut auth_recovery,
                            session_telemetry,
                        )
                        .await?,
                    );
                    client_setup = self.refresh_request_client_setup().await?;
                    continue;
                }
                Err(err) => {
                    let response_debug_context =
                        extract_response_debug_context_from_api_error(&err);
                    let mut err = map_api_error(err);
                    if let ProtocolErr::InvalidModelInput(details) = &mut err {
                        model_service_api::attach_invalid_model_input_source(
                            details,
                            &input_sources,
                        );
                    }
                    inference_trace_attempt.record_failed(
                        &err,
                        response_debug_context.request_id.as_deref(),
                        /*output_items*/ &[],
                    );
                    return Err(err);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[instrument(
        name = "model_client.stream_responses_websocket",
        level = "info",
        skip_all,
        fields(
            model = %model_info.slug,
            wire_api = %self.client.state.provider.info().wire_api,
            transport = "responses_websocket",
            api.path = "responses",
            turn.has_metadata_header = turn_metadata_header.is_some(),
            websocket.warmup = warmup
        )
    )]
    async fn stream_responses_websocket(
        &mut self,
        prompt: &Prompt,
        prepared_tools_json: Option<&[serde_json::Value]>,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        warmup: bool,
        request_trace: Option<W3cTraceContext>,
        inference_trace: &InferenceTraceContext,
        client_setup: CurrentClientSetup,
        usage_invocation: Option<&Arc<dyn model_service_api::ModelUsageInvocation>>,
    ) -> Result<WebsocketStreamOutcome> {
        self.ark_response = None;
        let auth_manager = self.client.state.provider.auth_manager();
        let mut probe_attempt = ProbeAttemptGuard::new(self.active_probe_lease());

        let mut auth_recovery = auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.unauthorized_recovery());
        let mut pending_retry = PendingUnauthorizedRetry::default();
        let mut stale_reused_send_retry_used = false;
        let mut client_setup = client_setup;
        loop {
            let request_auth_context = AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                pending_retry,
            );
            let compression = self.responses_request_compression(client_setup.auth.as_ref());

            let options = self
                .build_responses_options(
                    turn_metadata_header,
                    compression,
                    client_setup.auth.as_ref(),
                    model_info.max_request_bytes(),
                )
                .await;
            let request = self.client.build_responses_request(
                &client_setup.api_provider,
                prompt,
                prepared_tools_json,
                model_info,
                effort.clone(),
                summary,
                service_tier.clone(),
            )?;
            let request = FinalizedResponsesApiRequest::finalize_with_provider_capabilities(
                request,
                self.client.capabilities_for_client_setup(&client_setup),
            );
            let visible_images = model_visible_image_index(request.input());
            let client_metadata = response_create_client_metadata(
                Some(self.client.build_ws_client_metadata(turn_metadata_header)),
                request_trace.as_ref(),
            );
            let generate = warmup.then_some(false);

            match self
                .websocket_connection(WebsocketConnectParams {
                    session_telemetry,
                    api_provider: client_setup.api_provider.clone(),
                    api_auth: Arc::clone(&client_setup.api_auth),
                    turn_metadata_header,
                    options: &options,
                    auth_context: request_auth_context,
                    request_route_telemetry: RequestRouteTelemetry::for_endpoint(
                        RESPONSES_ENDPOINT,
                    ),
                })
                .await
            {
                Ok(_) => {}
                Err(ApiError::Transport(TransportError::Http { status, .. }))
                    if status == HttpStatusCode::UPGRADE_REQUIRED =>
                {
                    return Ok(WebsocketStreamOutcome::FallbackToHttp);
                }
                Err(ApiError::Transport(
                    unauthorized_transport @ TransportError::Http { status, .. },
                )) if status == HttpStatusCode::UNAUTHORIZED => {
                    pending_retry = PendingUnauthorizedRetry::from_recovery(
                        handle_unauthorized(
                            unauthorized_transport,
                            &mut auth_recovery,
                            session_telemetry,
                        )
                        .await?,
                    );
                    client_setup = self.refresh_request_client_setup().await?;
                    continue;
                }
                Err(err) => {
                    self.settle_active_probe_unhealthy();
                    return Err(map_api_error(err));
                }
            }

            let mut ws_request =
                self.prepare_websocket_request(&request, client_metadata, generate);
            self.websocket_session.last_request = Some(request);
            // Stamp the client-metadata timestamp first so the byte guard below
            // measures exactly the frame that will be sent.
            stamp_ws_stream_request_start_ms(&mut ws_request);
            // The HTTP path measures the finalized body before sending; the
            // WebSocket path serializes independently, so apply the same
            // configured byte guard here. This is what the provider actually
            // receives as a text frame, so it is not a conservative estimate.
            // Checked before the inference trace starts so a rejected request
            // never leaves a started-but-unterminated trace attempt.
            if let Some(limit) = model_info.max_request_bytes() {
                let bytes = crate::responses_client::measure_json_len(&ws_request)
                    .map_err(|error| {
                        map_api_error(ApiError::Stream(format!(
                            "failed to measure websocket request: {error}"
                        )))
                    })?;
                if bytes > limit {
                    return Err(map_api_error(ApiError::RequestBodyTooLarge { bytes, limit }));
                }
            }
            let inference_trace_attempt = if warmup {
                InferenceTraceAttempt::disabled()
            } else {
                inference_trace.start_attempt()
            };
            inference_trace_attempt.record_started(&ws_request);
            let input_sources = ws_request.input_sources().to_vec();
            if self.websocket_session.connection.is_none() {
                return Err(map_api_error(ApiError::Stream(
                    "websocket connection is unavailable".to_string(),
                )));
            }
            // Allocate after request preparation and connection availability
            // are known. Each concrete send, including a stale retry, gets a
            // fresh ordinal under the current logical request.
            let context = self.next_provider_attempt_context();
            let usage_attempt = usage_invocation.map(|invocation| {
                invocation.begin_attempt(context, model_service_api::ModelUsageTransport::Websocket)
            });
            let websocket_connection =
                self.websocket_session.connection.as_ref().ok_or_else(|| {
                    map_api_error(ApiError::Stream(
                        "websocket connection is unavailable".to_string(),
                    ))
                })?;
            let connection_reused = self.websocket_session.connection_reused();
            let send_started = Instant::now();
            let stream_result = websocket_connection
                .stream_request(ws_request, connection_reused, context, usage_attempt.clone())
                .await;
            let stream_result = match stream_result {
                Ok(stream) => stream,
                Err(err)
                    if connection_reused
                        && !stale_reused_send_retry_used
                        && is_websocket_request_send_closed_error(&err) =>
                {
                    stale_reused_send_retry_used = true;
                    self.reset_websocket_session_local();
                    debug!(
                        "discarded stale reused responses websocket after request send close; reconnecting once"
                    );
                    continue;
                }
                Err(err) => {
                    let response_debug_context =
                        extract_response_debug_context_from_api_error(&err);
                    let mut err = map_api_error(err);
                    if let ProtocolErr::InvalidModelInput(details) = &mut err {
                        model_service_api::attach_invalid_model_input_source(
                            details,
                            &input_sources,
                        );
                    }
                    inference_trace_attempt.record_failed(
                        &err,
                        response_debug_context.request_id.as_deref(),
                        /*output_items*/ &[],
                    );
                    self.settle_active_probe_unhealthy();
                    return Err(err);
                }
            };
            let attempt_timing = ProviderAttemptTiming {
                context,
                send_started,
                transport_ready: Instant::now(),
                transport: "websocket",
            };
            let stream_result = match preflight_websocket_stream(stream_result, attempt_timing)
                .await
            {
                WebsocketPreflightOutcome::Stream(stream) => stream,
                WebsocketPreflightOutcome::DisconnectedBeforeEvent(err) => {
                    self.reset_websocket_session_local();
                    let mapped = map_api_error(err);
                    inference_trace_attempt.record_failed(
                        &mapped,
                        /*upstream_request_id*/ None,
                        /*output_items*/ &[],
                    );
                    debug!(
                        error = %mapped,
                        "discarded responses websocket after stream disconnected before first event"
                    );
                    self.settle_active_probe_unhealthy();
                    return Err(mapped);
                }
            };
            let (stream, last_request_rx) = map_response_stream(
                stream_result,
                session_telemetry.clone(),
                inference_trace_attempt,
                probe_attempt.handoff(),
                Some(attempt_timing),
                true,
                usage_attempt,
            );
            self.websocket_session.last_response_rx = Some(last_request_rx);
            let attempt_context = self.attempt_invocation_context(
                AttemptInvocationBackend::Bound {
                    api_provider: client_setup.api_provider.clone(),
                    api_auth: Arc::clone(&client_setup.api_auth),
                },
                visible_images,
            );
            return Ok(WebsocketStreamOutcome::Stream {
                stream,
                attempt_context,
            });
        }
    }

    pub(super) fn build_streaming_telemetry(
        session_telemetry: &SharedSessionTelemetry,
        auth_context: AuthRequestTelemetryContext,
        request_route_telemetry: RequestRouteTelemetry,
        auth_env_telemetry: AuthEnvTelemetry,
        logical_request: Option<Arc<StdMutex<LogicalRequestState>>>,
        usage_invocation: Option<Arc<dyn model_service_api::ModelUsageInvocation>>,
        request_retry_observer: Option<model_service_api::SharedRequestRetryObserver>,
    ) -> (
        Arc<ApiTelemetry>,
        Arc<dyn RequestTelemetry>,
        Arc<dyn SseTelemetry>,
    ) {
        let telemetry = Arc::new(
            ApiTelemetry::new(
                session_telemetry.clone(),
                auth_context,
                request_route_telemetry,
                auth_env_telemetry,
                logical_request,
                usage_invocation,
            )
            .with_request_retry_observer(request_retry_observer),
        );
        let request_telemetry: Arc<dyn RequestTelemetry> = telemetry.clone();
        let sse_telemetry: Arc<dyn SseTelemetry> = telemetry.clone();
        (telemetry, request_telemetry, sse_telemetry)
    }

    pub(super) fn build_websocket_telemetry(
        session_telemetry: &SharedSessionTelemetry,
        auth_context: AuthRequestTelemetryContext,
        request_route_telemetry: RequestRouteTelemetry,
        auth_env_telemetry: AuthEnvTelemetry,
    ) -> Arc<dyn WebsocketTelemetry> {
        let telemetry = Arc::new(ApiTelemetry::new(
            session_telemetry.clone(),
            auth_context,
            request_route_telemetry,
            auth_env_telemetry,
            None,
            None,
        ));
        let websocket_telemetry: Arc<dyn WebsocketTelemetry> = telemetry;
        websocket_telemetry
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn prewarm_websocket(
        &mut self,
        prompt: &Prompt,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
    ) -> Result<()> {
        if !self.client.responses_websocket_enabled() {
            return Ok(());
        }
        if self.websocket_session.last_request.is_some() {
            return Ok(());
        }

        let client_setup = self.ensure_request_client_setup().await?;
        let ResponsesTransportBinding {
            identity,
            state: transport_state,
            auth_owner_id: _,
        } = self
            .client
            .responses_transport_binding_for(client_setup.auth.as_ref());
        if !transport_state.websocket_prewarm_allowed() {
            self.websocket_transport_state = None;
            self.websocket_session = WebsocketSession::default();
            return Ok(());
        }
        if self
            .turn_state_identity
            .as_ref()
            .is_some_and(|current| current != &identity)
        {
            self.reset_websocket_session_local();
            self.turn_state = Arc::new(OnceLock::new());
        }
        self.turn_state_identity = Some(identity.clone());
        self.bind_websocket_transport(&identity, Arc::clone(&transport_state));

        let disabled_trace = InferenceTraceContext::disabled();
        match self
            .stream_responses_websocket(
                prompt,
                None,
                model_info,
                session_telemetry,
                effort,
                summary,
                service_tier,
                turn_metadata_header,
                /*warmup*/ true,
                current_span_w3c_trace_context(),
                &disabled_trace,
                client_setup,
                None,
            )
            .await
        {
            Ok(WebsocketStreamOutcome::Stream { mut stream, .. }) => {
                let mut completed = false;
                while let Some(event) = stream.next().await {
                    match event {
                        Ok(ResponseEvent::Completed { .. }) => {
                            completed = true;
                            break;
                        }
                        Err(err) => return Err(err),
                        _ => {}
                    }
                }
                if !completed {
                    // An early EOF before `response.completed` means the
                    // prewarmed socket did not carry a complete response;
                    // treat it like any other websocket failure instead of
                    // keeping a possibly unusable connection as warmed up.
                    transport_state.mark_websocket_unhealthy();
                    self.websocket_transport_state = None;
                    self.websocket_session = WebsocketSession::default();
                    return Err(ProtocolErr::Stream(
                        "websocket prewarm ended before response.completed".into(),
                        None,
                    ));
                }
                Ok(())
            }
            Ok(WebsocketStreamOutcome::FallbackToHttp) => {
                transport_state.mark_websocket_unhealthy();
                self.websocket_transport_state = None;
                self.websocket_session = WebsocketSession::default();
                session_telemetry.counter(
                    "codex.transport.fallback_to_http",
                    /*inc*/ 1,
                    &[("from_wire_api", "responses_websocket")],
                );
                Ok(())
            }
            Err(err) => Err(err),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn stream(
        &mut self,
        prompt: &Prompt,
        prepared_tools_json: Option<&[serde_json::Value]>,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        inference_trace: &InferenceTraceContext,
    ) -> Result<(
        ResponseStream,
        model_service_api::SharedModelAttemptInvocationContext,
    )> {
        self.stream_observed(
            prompt, prepared_tools_json, model_info, session_telemetry, effort,
            summary, service_tier, turn_metadata_header, inference_trace, None, None,
        ).await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn stream_observed(
        &mut self,
        prompt: &Prompt,
        prepared_tools_json: Option<&[serde_json::Value]>,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        inference_trace: &InferenceTraceContext,
        usage_invocation: Option<Arc<dyn model_service_api::ModelUsageInvocation>>,
        request_retry_observer: Option<model_service_api::SharedRequestRetryObserver>,
    ) -> Result<(
        ResponseStream,
        model_service_api::SharedModelAttemptInvocationContext,
    )> {
        // Direct model-service consumers do not have thread-service's outer
        // scope; give each call an owned scope which clears on every return.
        let _direct_logical_request = self.direct_logical_request_scope();
        let wire_api = self.client.state.provider.info().wire_api;
        match wire_api {
            WireApi::Responses => {
                let client_setup = self.ensure_request_client_setup().await?;
                if matches!(
                    self.request_transport_phase,
                    RequestTransportPhase::WebSocket { .. }
                        | RequestTransportPhase::WebSocketProbe { .. }
                ) {
                    let request_trace = current_span_w3c_trace_context();
                    match self
                        .stream_responses_websocket(
                            prompt,
                            prepared_tools_json,
                            model_info,
                            session_telemetry,
                            effort.clone(),
                            summary,
                            service_tier.clone(),
                            turn_metadata_header,
                            /*warmup*/ false,
                            request_trace,
                            inference_trace,
                            client_setup.clone(),
                            usage_invocation.as_ref(),
                        )
                        .await?
                    {
                        WebsocketStreamOutcome::Stream {
                            stream,
                            attempt_context,
                        } => return Ok((stream, attempt_context)),
                        WebsocketStreamOutcome::FallbackToHttp => {
                            self.try_switch_fallback_transport(session_telemetry, model_info);
                        }
                    }
                } else {
                    return self
                        .stream_responses_api(
                            prompt,
                            prepared_tools_json,
                            model_info,
                            session_telemetry,
                            effort,
                            summary,
                            service_tier,
                            turn_metadata_header,
                            inference_trace,
                            client_setup,
                            usage_invocation.as_ref(),
                            request_retry_observer.as_ref(),
                        )
                        .await;
                }

                self.stream_responses_api(
                    prompt,
                    prepared_tools_json,
                    model_info,
                    session_telemetry,
                    effort,
                    summary,
                    service_tier,
                    turn_metadata_header,
                    inference_trace,
                    self.request_client_setup
                        .as_ref()
                        .cloned()
                        .unwrap_or(client_setup),
                    usage_invocation.as_ref(),
                    request_retry_observer.as_ref(),
                )
                .await
            }
            WireApi::ChatCompletions => {
                self.ark_response = None;
                let stream = self
                    .stream_chat_completions_api(
                        prompt,
                        prepared_tools_json,
                        model_info,
                        session_telemetry,
                        effort,
                        summary,
                        service_tier,
                        turn_metadata_header,
                        inference_trace,
                        ApiChatCompletionsPath::AppendChatCompletions,
                        usage_invocation.as_ref(),
                        request_retry_observer.as_ref(),
                    )
                    .await?;
                Ok((
                    stream,
                    self.attempt_invocation_context(
                        AttemptInvocationBackend::Unavailable,
                        model_service_api::ModelVisibleImageIndex::default(),
                    ),
                ))
            }
            WireApi::AzureChatCompletions => {
                self.ark_response = None;
                let stream = self
                    .stream_chat_completions_api(
                        prompt,
                        prepared_tools_json,
                        model_info,
                        session_telemetry,
                        effort,
                        summary,
                        service_tier,
                        turn_metadata_header,
                        inference_trace,
                        ApiChatCompletionsPath::FullEndpoint,
                        usage_invocation.as_ref(),
                        request_retry_observer.as_ref(),
                    )
                    .await?;
                Ok((
                    stream,
                    self.attempt_invocation_context(
                        AttemptInvocationBackend::Unavailable,
                        model_service_api::ModelVisibleImageIndex::default(),
                    ),
                ))
            }
        }
    }

    pub fn try_switch_fallback_transport(
        &mut self,
        session_telemetry: &SharedSessionTelemetry,
        _model_info: &ModelInfo,
    ) -> bool {
        let state = match &self.request_transport_phase {
            RequestTransportPhase::WebSocket { state }
            | RequestTransportPhase::WebSocketProbe { state, .. } => Arc::clone(state),
            RequestTransportPhase::Uninitialized
            | RequestTransportPhase::NonWebSocket
            | RequestTransportPhase::HttpFallback => return false,
        };
        if let RequestTransportPhase::WebSocketProbe { lease, .. } = &self.request_transport_phase {
            lease.mark_unhealthy();
        } else {
            state.mark_websocket_unhealthy();
        }
        self.request_transport_phase = RequestTransportPhase::HttpFallback;
        self.websocket_transport_state = None;
        self.websocket_session = WebsocketSession::default();
        let logical_request_id = self
            .logical_request
            .lock()
            .ok()
            .map(|mut state| {
                state.id.unwrap_or_else(|| {
                    let id = next_logical_request_id();
                    state.id = Some(id);
                    id
                })
            })
            .unwrap_or_else(next_logical_request_id);
        session_telemetry.counter(
            "codex.transport.fallback_to_http",
            /*inc*/ 1,
            &[("from_wire_api", "responses_websocket")],
        );
        tracing::trace!(
            target: "codex_otel.trace_safe",
            event = "transport_fallback",
            from_transport = "websocket",
            to_transport = "http",
            logical_request_id,
        );
        true
    }
}

enum WebsocketPreflightOutcome {
    Stream(ApiResponseStream),
    DisconnectedBeforeEvent(ApiError),
}

async fn preflight_websocket_stream(
    mut stream: ApiResponseStream,
    attempt_timing: ProviderAttemptTiming,
) -> WebsocketPreflightOutcome {
    let phase = crate::ProviderPhase::start("ws_preflight");
    let upstream_request_id = stream.upstream_request_id().map(str::to_string);
    let mut buffered_metadata = Vec::new();
    loop {
        match stream.next().await {
            Some(Ok(event)) if response_event_is_metadata(&event) => {
                buffered_metadata.push(Ok(event));
            }
            Some(Err(err)) if is_websocket_stream_disconnect_error(&err) => {
                phase.finish("failed");
                tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_terminal", logical_request_id = attempt_timing.context.logical_request_id, send_ordinal = attempt_timing.context.send_ordinal, outcome = "provider_failure");
                return WebsocketPreflightOutcome::DisconnectedBeforeEvent(err);
            }
            Some(first) => {
                phase.finish(if first.is_ok() { "first_business_event" } else { "failed" });
                crate::ProviderPhase::attempt_event(
                    "ws_preflight",
                    if first.is_ok() { "first_business_event" } else { "failed" },
                    attempt_timing.context,
                );
                if first
                    .as_ref()
                    .is_ok_and(|event| !response_event_is_metadata(event))
                {
                    let now = Instant::now();
                    tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_first_event", logical_request_id = attempt_timing.context.logical_request_id, send_ordinal = attempt_timing.context.send_ordinal, total_first_event_ms = now.saturating_duration_since(attempt_timing.send_started).as_millis() as u64, post_send_first_event_ms = now.saturating_duration_since(attempt_timing.transport_ready).as_millis() as u64);
                }
                let stream = futures::stream::iter(buffered_metadata.into_iter().chain([first]))
                    .chain(stream);
                return WebsocketPreflightOutcome::Stream(ApiResponseStream::new(
                    stream,
                    upstream_request_id,
                ));
            }
            None => {
                phase.finish("eof");
                tracing::trace!(target: "codex_otel.trace_safe", event = "provider_stream_terminal", logical_request_id = attempt_timing.context.logical_request_id, send_ordinal = attempt_timing.context.send_ordinal, outcome = "provider_eof");
                return WebsocketPreflightOutcome::DisconnectedBeforeEvent(ApiError::Stream(
                    "responses websocket stream ended before first event".to_string(),
                ));
            }
        }
    }
}

fn model_visible_image_index(input: &[ResponseItem]) -> model_service_api::ModelVisibleImageIndex {
    use protocol::models::ContentItem;
    use protocol::models::FunctionCallOutputContentItem;
    use protocol::models::FunctionCallOutputPayload;

    let mut images = Vec::new();
    for item in input {
        match item {
            ResponseItem::Message { content, .. } => {
                for (index, content_item) in content.iter().enumerate() {
                    let ContentItem::InputImage { image_url, .. } = content_item else {
                        continue;
                    };
                    let attachment_id = index.checked_sub(1).and_then(|previous| {
                        let ContentItem::InputText { text } = &content[previous] else {
                            return None;
                        };
                        protocol::models::image_attachment_id_from_open_tag_text(text)
                            .map(str::to_string)
                    });
                    images.push(model_service_api::ModelVisibleImage {
                        attachment_id,
                        image_url: image_url.starts_with("data:").then(|| image_url.clone()),
                    });
                }
            }
            ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. } => {
                let FunctionCallOutputPayload {
                    body: protocol::models::FunctionCallOutputBody::ContentItems(content),
                    ..
                } = output
                else {
                    continue;
                };
                for (index, content_item) in content.iter().enumerate() {
                    if let FunctionCallOutputContentItem::InputImage { image_url, .. } =
                        content_item
                    {
                        let attachment_id = index.checked_sub(1).and_then(|previous| {
                            let FunctionCallOutputContentItem::InputText { text } =
                                &content[previous]
                            else {
                                return None;
                            };
                            protocol::models::image_attachment_id_from_open_tag_text(text)
                                .map(str::to_string)
                        });
                        images.push(model_service_api::ModelVisibleImage {
                            attachment_id,
                            image_url: image_url.starts_with("data:").then(|| image_url.clone()),
                        });
                    }
                }
            }
            ResponseItem::ImageGenerationCall { result, .. } if !result.is_empty() => {
                images.push(model_service_api::ModelVisibleImage {
                    attachment_id: None,
                    image_url: Some(format!("data:image/png;base64,{result}")),
                });
            }
            _ => {}
        }
    }
    model_service_api::ModelVisibleImageIndex::new(images)
}

#[cfg(test)]
mod probe_lease_tests {
    use std::time::Duration;

    use super::*;

    #[test]
    #[ignore = "isolated synthetic last-request owning-capacity measurement"]
    fn websocket_last_request_ownership_measurement() {
        let client = ModelClient::new_with_transport_registry(
            None, SessionId::new(), ThreadId::new(), "ownership-fixture".into(),
            Arc::new(model_service_api::DisabledApiRuntimeFactory),
            Arc::new(crate::DefaultModelProviderFactory),
            ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".into())),
            None,
            SessionSource::Exec, None, HashMap::new(), false, false, None, None,
            Arc::new(ModelTransportStateRegistry::default()),
            model_service_api::OPENAI_PROVIDER_ID.into(),
        );
        let request = |bytes| ResponsesApiRequest {
            model: "synthetic".into(), instructions: "x".repeat(bytes),
            input: Vec::new(), input_sources: Vec::new(), tools: Vec::new(),
            tool_choice: "auto".into(), parallel_tool_calls: false, reasoning: None,
            store: false, stream: true, include: Vec::new(), service_tier: None,
            prompt_cache_key: None, text: None, client_metadata: None,
            chat_completions_max_tokens: None,
        };
        let mut session = client.new_session();
        assert!(session.websocket_session.last_request.is_none());
        // Same owned slot assignment as the send path; no transport is opened.
        session.websocket_session.last_request = Some(FinalizedResponsesApiRequest::finalize(request(1024 * 1024)));
        let first = session.websocket_session.last_request.as_ref().unwrap().as_request();
        println!("ownership owner=ws_last_request phase=first len={} cap={}",
            first.instructions.len(), first.instructions.capacity());
        session.websocket_session.last_request = Some(FinalizedResponsesApiRequest::finalize(request(256 * 1024)));
        let second = session.websocket_session.last_request.as_ref().unwrap().as_request();
        assert_eq!(second.instructions.len(), 256 * 1024);
        println!("ownership owner=ws_last_request phase=replaced len={} cap={}",
            second.instructions.len(), second.instructions.capacity());
        drop(session);
        assert!(client.state.cached_websocket_session.lock().unwrap().last_request.is_none());
        println!("ownership owner=ws_last_request phase=actual_turn_drop counted_payload_cap=0");
    }

    fn bearer_auth(mode: AuthMode) -> auth_types::RequestAuthSnapshot {
        auth_types::RequestAuthSnapshot::Bearer(auth_types::BearerRequestAuthSnapshot {
            auth_mode: mode,
            token: Some("token".to_string()),
            account_id: Some("account".to_string()),
            chatgpt_user_id: Some("user".to_string()),
            is_workspace_account: false,
            is_fedramp_account: false,
        })
    }

    #[test]
    fn chatgpt_openai_requests_override_source_build_identity_headers() {
        let mut headers = ApiHeaderMap::new();
        headers.insert("version", HeaderValue::from_static("0.0.0"));
        headers.insert("chatgpt-account-id", HeaderValue::from_static("account"));
        let auth = bearer_auth(AuthMode::Chatgpt);

        apply_chatgpt_responses_compatibility_headers(&mut headers, true, Some(&auth));

        assert_eq!(
            headers.get("version"),
            Some(&HeaderValue::from_static(
                crate::CHATGPT_RESPONSES_COMPATIBILITY_VERSION
            ))
        );
        assert!(
            headers
                .get(http::header::USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains(&format!(
                    "/{} ",
                    crate::CHATGPT_RESPONSES_COMPATIBILITY_VERSION
                )))
        );
        assert_eq!(
            headers.get("chatgpt-account-id"),
            Some(&HeaderValue::from_static("account"))
        );
    }

    #[test]
    fn api_key_and_non_openai_requests_keep_provider_identity_headers() {
        for (is_openai_provider, auth_mode) in
            [(true, AuthMode::ApiKey), (false, AuthMode::Chatgpt)]
        {
            let mut headers = ApiHeaderMap::new();
            headers.insert("version", HeaderValue::from_static("0.0.0"));
            let auth = bearer_auth(auth_mode);

            apply_chatgpt_responses_compatibility_headers(
                &mut headers,
                is_openai_provider,
                Some(&auth),
            );

            assert_eq!(
                headers.get("version"),
                Some(&HeaderValue::from_static("0.0.0"))
            );
            assert!(!headers.contains_key(http::header::USER_AGENT));
        }
    }

    #[test]
    fn auth_recovery_cannot_reduce_planned_web_search_capability() {
        let planned = ProviderCapabilities {
            web_search_content: WebSearchContentCapability::TextAndImage,
            ..ProviderCapabilities::default()
        };
        let refreshed = ProviderCapabilities {
            web_search_content: WebSearchContentCapability::Text,
            ..ProviderCapabilities::default()
        };

        assert!(!provider_capabilities_cover(refreshed, planned));
        assert!(provider_capabilities_cover(planned, refreshed));

        let planned = ProviderCapabilities {
            replay_reasoning_content: true,
            ..ProviderCapabilities::default()
        };
        let refreshed = ProviderCapabilities {
            replay_reasoning_content: false,
            ..ProviderCapabilities::default()
        };
        assert!(!provider_capabilities_cover(refreshed, planned));
        assert!(provider_capabilities_cover(planned, refreshed));

        let planned = ProviderCapabilities {
            requires_full_history: true,
            ..ProviderCapabilities::default()
        };
        let refreshed = ProviderCapabilities {
            requires_full_history: false,
            ..ProviderCapabilities::default()
        };
        assert!(!provider_capabilities_cover(refreshed, planned));
        assert!(provider_capabilities_cover(planned, refreshed));

        let planned = ProviderCapabilities::default();
        let refreshed = ProviderCapabilities {
            hosted_web_search: HostedWebSearchCapability::Unavailable,
            ..ProviderCapabilities::default()
        };
        assert!(!provider_capabilities_cover(refreshed, planned));
        assert!(provider_capabilities_cover(planned, refreshed));

        let planned = ProviderCapabilities::default();
        let refreshed = ProviderCapabilities {
            freeform_exec_tool: false,
            ..ProviderCapabilities::default()
        };
        assert!(!provider_capabilities_cover(refreshed, planned));
        assert!(provider_capabilities_cover(planned, refreshed));
    }

    #[tokio::test]
    async fn provider_configured_credentials_do_not_reuse_prewarmed_transport() {
        let mut provider_info = ModelProviderInfo::create_openai_provider(/*base_url*/ None);
        provider_info.experimental_bearer_token = Some("provider-token".to_string());
        let provider = crate::create_model_provider_for_id(
            model_service_api::OPENAI_PROVIDER_ID,
            provider_info,
            /*auth_manager*/ None,
        );
        let setup = provider
            .request_setup()
            .await
            .expect("provider-configured setup should resolve");
        let current = CurrentClientSetup {
            auth: setup.auth.clone(),
            auth_source: setup.auth_source,
            api_provider: setup.api_provider.clone(),
            api_auth: Arc::clone(&setup.api_auth),
        };
        let replacement = CurrentClientSetup {
            auth: setup.auth,
            auth_source: setup.auth_source,
            api_provider: setup.api_provider,
            api_auth: setup.api_auth,
        };

        assert!(!same_prepared_transport(&current, &replacement));
    }

    #[tokio::test]
    async fn unprepared_text_route_can_refresh_without_false_capability_downgrade() {
        let client = ModelClient::new_with_transport_registry(
            /*provider_auth_manager*/ None,
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(model_service_api::DisabledApiRuntimeFactory),
            Arc::new(crate::DefaultModelProviderFactory),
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
            .expect("initial unprepared setup should resolve");
        session
            .refresh_request_client_setup()
            .await
            .expect("same text-only route should remain recoverable");

        assert_eq!(
            session
                .turn_provider_capabilities
                .map(|capabilities| capabilities.web_search_content),
            Some(WebSearchContentCapability::Text)
        );
    }

    fn active_probe(state: &Arc<ResponsesTransportState>) -> (u64, Arc<RequestProbeLease>) {
        state.mark_websocket_unhealthy();
        let ResponsesTransportAdmission::WebSocketProbe { lease } = state.admit_request() else {
            panic!("zero-duration cooldown should admit a probe");
        };
        (
            lease,
            Arc::new(RequestProbeLease::new(Arc::clone(state), lease)),
        )
    }

    #[test]
    fn dropping_attempt_guard_releases_half_open_even_when_phase_retains_lease() {
        let state = Arc::new(ResponsesTransportState::with_cooldown(Duration::ZERO));
        let (_, lease) = active_probe(&state);
        let phase_lease = Arc::clone(&lease);
        let guard = ProbeAttemptGuard::new(Some(lease));

        drop(guard);

        assert!(matches!(
            state.admit_request(),
            ResponsesTransportAdmission::WebSocketProbe { .. }
        ));
        drop(phase_lease);
    }

    #[test]
    fn completed_probe_closes_state_without_later_drop_regression() {
        let state = Arc::new(ResponsesTransportState::with_cooldown(Duration::ZERO));
        let (_, lease) = active_probe(&state);

        assert!(lease.mark_healthy());
        drop(lease);

        assert_eq!(
            state.admit_request(),
            ResponsesTransportAdmission::WebSocket
        );
    }
}

#[cfg(test)]
mod request_compression_gate_tests {
    use super::*;
    use auth_types::AuthMode;

    fn client(provider: ModelProviderInfo, enable_request_compression: bool) -> ModelClient {
        ModelClient::new(
            /*provider_auth_manager*/ None,
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(model_service_api::DisabledApiRuntimeFactory),
            Arc::new(crate::DefaultModelProviderFactory),
            provider,
            SessionSource::Exec,
            None,
            HashMap::new(),
            enable_request_compression,
            false,
            None,
            None,
        )
    }

    fn bearer(mode: AuthMode) -> auth_types::RequestAuthSnapshot {
        auth_types::RequestAuthSnapshot::Bearer(
            auth_types::BearerRequestAuthSnapshot {
                auth_mode: mode,
                token: Some("token".to_string()),
                account_id: Some("account".to_string()),
                chatgpt_user_id: Some("user".to_string()),
                is_workspace_account: false,
                is_fedramp_account: false,
            },
        )
    }

    fn non_openai_provider(compression: ProviderRequestCompression) -> ModelProviderInfo {
        let mut provider = ModelProviderInfo {
            name: "Local".into(),
            base_url: Some("https://example.test/v1".into()),
            wire_api: WireApi::Responses,
            ..ModelProviderInfo::default()
        };
        provider.request_compression = compression;
        provider
    }

    fn compression(
        provider: ModelProviderInfo,
        enable_request_compression: bool,
        auth: Option<&auth_types::RequestAuthSnapshot>,
    ) -> Compression {
        client(provider, enable_request_compression)
            .new_session()
            .responses_request_compression(auth)
    }

    #[test]
    fn non_openai_provider_defaults_to_no_compression() {
        assert_eq!(
            compression(non_openai_provider(ProviderRequestCompression::None), true, None),
            Compression::None
        );
    }

    #[test]
    fn non_openai_provider_compresses_only_when_capability_declared() {
        assert_eq!(
            compression(non_openai_provider(ProviderRequestCompression::Zstd), true, None),
            Compression::Zstd
        );
    }

    #[test]
    fn feature_off_disables_declared_capability() {
        assert_eq!(
            compression(non_openai_provider(ProviderRequestCompression::Zstd), false, None),
            Compression::None
        );
    }

    #[test]
    fn openai_codex_backend_still_compresses_without_capability() {
        let provider = ModelProviderInfo::create_openai_provider(Some(
            "https://example.test/v1".to_string(),
        ));
        assert_eq!(provider.request_compression, ProviderRequestCompression::None);
        let chatgpt = bearer(AuthMode::Chatgpt);
        assert_eq!(
            compression(provider, true, Some(&chatgpt)),
            Compression::Zstd
        );
    }

    #[test]
    fn openai_api_key_auth_does_not_compress() {
        let provider = ModelProviderInfo::create_openai_provider(Some(
            "https://example.test/v1".to_string(),
        ));
        let api_key = bearer(AuthMode::ApiKey);
        assert_eq!(
            compression(provider, true, Some(&api_key)),
            Compression::None
        );
    }
}
