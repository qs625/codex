use super::*;
use crate::responses_websocket_client::is_websocket_request_send_closed_error;
use crate::responses_websocket_client::is_websocket_stream_disconnect_error;

impl Drop for ModelClientSession {
    fn drop(&mut self) {
        let websocket_session = std::mem::take(&mut self.websocket_session);
        self.client
            .store_cached_websocket_session(websocket_session);
    }
}

impl ModelClientSession {
    pub fn begin_request_transport(&mut self) {
        self.settle_active_probe_unhealthy();
        self.request_transport_phase = RequestTransportPhase::Uninitialized;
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

    fn reset_websocket_session_local(&mut self) {
        self.websocket_session.connection = None;
        self.websocket_session.connection_transport_state = None;
        self.websocket_session.last_request = None;
        self.websocket_session.last_response_rx = None;
        self.websocket_session
            .set_connection_reused(/*connection_reused*/ false);
    }

    fn settle_active_probe_unhealthy(&self) {
        if let RequestTransportPhase::WebSocketProbe { lease, .. } =
            &self.request_transport_phase
        {
            lease.mark_unhealthy();
        }
    }

    fn bind_websocket_transport_state(&mut self, state: Arc<ResponsesTransportState>) {
        if self.websocket_session.connection.is_some()
            && self
                .websocket_session
                .connection_transport_state
                .as_ref()
                .is_none_or(|connected_state| !Arc::ptr_eq(connected_state, &state))
        {
            self.reset_websocket_session_local();
        }
        self.websocket_transport_state = Some(state);
    }

    fn initialize_request_transport(
        &mut self,
        auth: Option<&codex_auth_types::RequestAuthSnapshot>,
    ) {
        if !matches!(
            self.request_transport_phase,
            RequestTransportPhase::Uninitialized
        ) {
            return;
        }
        if !self.client.responses_websocket_enabled() {
            self.request_transport_phase = RequestTransportPhase::NonWebSocket;
            return;
        }

        let state = self.client.responses_transport_state_for(auth);
        match state.admit_request() {
            ResponsesTransportAdmission::WebSocket => {
                self.bind_websocket_transport_state(Arc::clone(&state));
                self.request_transport_phase = RequestTransportPhase::WebSocket { state };
            }
            ResponsesTransportAdmission::WebSocketProbe { lease } => {
                self.bind_websocket_transport_state(Arc::clone(&state));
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

    #[allow(clippy::too_many_arguments)]
    async fn build_responses_options(
        &self,
        turn_metadata_header: Option<&str>,
        compression: Compression,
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
                headers
            },
            compression,
            turn_state: Some(Arc::clone(&self.turn_state)),
        }
    }

    fn responses_request_compression(
        &self,
        auth: Option<&codex_auth_types::RequestAuthSnapshot>,
    ) -> Compression {
        if self.client.state.enable_request_compression
            && auth.is_some_and(codex_auth_types::RequestAuthSnapshot::uses_codex_backend)
            && self.client.state.provider.info().is_openai()
        {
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
        &self,
        prompt: &Prompt,
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        inference_trace: &InferenceTraceContext,
        initial_client_setup: Option<CurrentClientSetup>,
    ) -> Result<ResponseStream> {
        let auth_manager = self.client.state.provider.auth_manager();
        let mut auth_recovery = auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.unauthorized_recovery());
        let mut pending_retry = PendingUnauthorizedRetry::default();
        let mut initial_client_setup = initial_client_setup;
        loop {
            let client_setup = match initial_client_setup.take() {
                Some(client_setup) => client_setup,
                None => self.client.current_client_setup().await?,
            };
            let request_auth_context = AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(codex_auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                pending_retry,
            );
            let (request_telemetry, sse_telemetry) = Self::build_streaming_telemetry(
                session_telemetry,
                request_auth_context,
                RequestRouteTelemetry::for_endpoint(RESPONSES_ENDPOINT),
                self.client.state.auth_env_telemetry.clone(),
            );
            let compression = self.responses_request_compression(client_setup.auth.as_ref());
            let mut options = self
                .build_responses_options(turn_metadata_header, compression)
                .await;

            let request = self.client.build_responses_request(
                &client_setup.api_provider,
                prompt,
                model_info,
                effort,
                summary,
                service_tier.clone(),
            )?;
            let input_sources = request.input_sources.clone();
            let inference_trace_attempt = inference_trace.start_attempt();
            inference_trace_attempt.add_request_headers(&mut options.extra_headers);
            inference_trace_attempt.record_started(&request);
            let client = self
                .client
                .state
                .api_runtime_factory
                .responses_client(client_setup.api_provider, client_setup.api_auth);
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
                    let (stream, _) = map_response_stream(
                        stream,
                        session_telemetry.clone(),
                        inference_trace_attempt,
                        None,
                    );
                    return Ok(stream);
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
                    continue;
                }
                Err(err) => {
                    let response_debug_context =
                        extract_response_debug_context_from_api_error(&err);
                    let mut err = map_api_error(err);
                    if let CodexErr::InvalidModelInput(details) = &mut err {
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
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        warmup: bool,
        request_trace: Option<W3cTraceContext>,
        inference_trace: &InferenceTraceContext,
        initial_client_setup: Option<CurrentClientSetup>,
    ) -> Result<WebsocketStreamOutcome> {
        let auth_manager = self.client.state.provider.auth_manager();

        let mut auth_recovery = auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.unauthorized_recovery());
        let mut pending_retry = PendingUnauthorizedRetry::default();
        let mut stale_reused_send_retry_used = false;
        let mut initial_client_setup = initial_client_setup;
        loop {
            let client_setup = match initial_client_setup.take() {
                Some(client_setup) => client_setup,
                None => self.client.current_client_setup().await?,
            };
            let request_auth_context = AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(codex_auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                pending_retry,
            );
            let compression = self.responses_request_compression(client_setup.auth.as_ref());

            let options = self
                .build_responses_options(turn_metadata_header, compression)
                .await;
            let request = self.client.build_responses_request(
                &client_setup.api_provider,
                prompt,
                model_info,
                effort,
                summary,
                service_tier.clone(),
            )?;
            let mut ws_payload = ResponseCreateWsRequest {
                client_metadata: response_create_client_metadata(
                    Some(self.client.build_ws_client_metadata(turn_metadata_header)),
                    request_trace.as_ref(),
                ),
                ..ResponseCreateWsRequest::from(&request)
            };
            if warmup {
                ws_payload.generate = Some(false);
            }

            match self
                .websocket_connection(WebsocketConnectParams {
                    session_telemetry,
                    api_provider: client_setup.api_provider,
                    api_auth: client_setup.api_auth,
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
                    continue;
                }
                Err(err) => return Err(map_api_error(err)),
            }

            let mut ws_request = self.prepare_websocket_request(ws_payload, &request);
            self.websocket_session.last_request = Some(request);
            let inference_trace_attempt = if warmup {
                InferenceTraceAttempt::disabled()
            } else {
                inference_trace.start_attempt()
            };
            stamp_ws_stream_request_start_ms(&mut ws_request);
            inference_trace_attempt.record_started(&ws_request);
            let input_sources = match &ws_request {
                ResponsesWsRequest::ResponseCreate(payload) => payload.input_sources.clone(),
                ResponsesWsRequest::ResponseProcessed(_) => Vec::new(),
            };
            let websocket_connection =
                self.websocket_session.connection.as_ref().ok_or_else(|| {
                    map_api_error(ApiError::Stream(
                        "websocket connection is unavailable".to_string(),
                    ))
                })?;
            let connection_reused = self.websocket_session.connection_reused();
            let stream_result = websocket_connection
                .stream_request(ws_request, connection_reused)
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
                    if let CodexErr::InvalidModelInput(details) = &mut err {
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
            };
            let stream_result = match preflight_websocket_stream(stream_result).await {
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
                    return Err(mapped);
                }
            };
            let (stream, last_request_rx) = map_response_stream(
                stream_result,
                session_telemetry.clone(),
                inference_trace_attempt,
                self.active_probe_lease(),
            );
            self.websocket_session.last_response_rx = Some(last_request_rx);
            return Ok(WebsocketStreamOutcome::Stream(stream));
        }
    }

    fn build_streaming_telemetry(
        session_telemetry: &SharedSessionTelemetry,
        auth_context: AuthRequestTelemetryContext,
        request_route_telemetry: RequestRouteTelemetry,
        auth_env_telemetry: AuthEnvTelemetry,
    ) -> (Arc<dyn RequestTelemetry>, Arc<dyn SseTelemetry>) {
        let telemetry = Arc::new(ApiTelemetry::new(
            session_telemetry.clone(),
            auth_context,
            request_route_telemetry,
            auth_env_telemetry,
        ));
        let request_telemetry: Arc<dyn RequestTelemetry> = telemetry.clone();
        let sse_telemetry: Arc<dyn SseTelemetry> = telemetry;
        (request_telemetry, sse_telemetry)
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

        let client_setup = self.client.current_client_setup().await?;
        let transport_state = self
            .client
            .responses_transport_state_for(client_setup.auth.as_ref());
        if !transport_state.websocket_prewarm_allowed() {
            self.websocket_transport_state = None;
            self.websocket_session = WebsocketSession::default();
            return Ok(());
        }
        self.bind_websocket_transport_state(Arc::clone(&transport_state));

        let disabled_trace = InferenceTraceContext::disabled();
        match self
            .stream_responses_websocket(
                prompt,
                model_info,
                session_telemetry,
                effort,
                summary,
                service_tier,
                turn_metadata_header,
                /*warmup*/ true,
                current_span_w3c_trace_context(),
                &disabled_trace,
                Some(client_setup),
            )
            .await
        {
            Ok(WebsocketStreamOutcome::Stream(mut stream)) => {
                while let Some(event) = stream.next().await {
                    match event {
                        Ok(ResponseEvent::Completed { .. }) => break,
                        Err(err) => return Err(err),
                        _ => {}
                    }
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
        model_info: &ModelInfo,
        session_telemetry: &SharedSessionTelemetry,
        effort: Option<ReasoningEffortConfig>,
        summary: ReasoningSummaryConfig,
        service_tier: Option<String>,
        turn_metadata_header: Option<&str>,
        inference_trace: &InferenceTraceContext,
    ) -> Result<ResponseStream> {
        let wire_api = self.client.state.provider.info().wire_api;
        match wire_api {
            WireApi::Responses => {
                let client_setup = self.client.current_client_setup().await?;
                self.initialize_request_transport(client_setup.auth.as_ref());
                if matches!(
                    self.request_transport_phase,
                    RequestTransportPhase::WebSocket { .. }
                        | RequestTransportPhase::WebSocketProbe { .. }
                ) {
                    let request_trace = current_span_w3c_trace_context();
                    match self
                        .stream_responses_websocket(
                            prompt,
                            model_info,
                            session_telemetry,
                            effort,
                            summary,
                            service_tier.clone(),
                            turn_metadata_header,
                            /*warmup*/ false,
                            request_trace,
                            inference_trace,
                            Some(client_setup),
                        )
                        .await?
                    {
                        WebsocketStreamOutcome::Stream(stream) => return Ok(stream),
                        WebsocketStreamOutcome::FallbackToHttp => {
                            self.try_switch_fallback_transport(session_telemetry, model_info);
                        }
                    }
                } else {
                    return self
                        .stream_responses_api(
                            prompt,
                            model_info,
                            session_telemetry,
                            effort,
                            summary,
                            service_tier,
                            turn_metadata_header,
                            inference_trace,
                            Some(client_setup),
                        )
                        .await;
                }

                self.stream_responses_api(
                    prompt,
                    model_info,
                    session_telemetry,
                    effort,
                    summary,
                    service_tier,
                    turn_metadata_header,
                    inference_trace,
                    None,
                )
                .await
            }
            WireApi::ChatCompletions => {
                self.stream_chat_completions_api(
                    prompt,
                    model_info,
                    session_telemetry,
                    effort,
                    summary,
                    service_tier,
                    turn_metadata_header,
                    inference_trace,
                    ApiChatCompletionsPath::AppendChatCompletions,
                )
                .await
            }
            WireApi::AzureChatCompletions => {
                self.stream_chat_completions_api(
                    prompt,
                    model_info,
                    session_telemetry,
                    effort,
                    summary,
                    service_tier,
                    turn_metadata_header,
                    inference_trace,
                    ApiChatCompletionsPath::FullEndpoint,
                )
                .await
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
        if let RequestTransportPhase::WebSocketProbe { lease, .. } =
            &self.request_transport_phase
        {
            lease.mark_unhealthy();
        } else {
            state.mark_websocket_unhealthy();
        }
        self.request_transport_phase = RequestTransportPhase::HttpFallback;
        self.websocket_transport_state = None;
        self.websocket_session = WebsocketSession::default();
        session_telemetry.counter(
            "codex.transport.fallback_to_http",
            /*inc*/ 1,
            &[("from_wire_api", "responses_websocket")],
        );
        true
    }
}

enum WebsocketPreflightOutcome {
    Stream(ApiResponseStream),
    DisconnectedBeforeEvent(ApiError),
}

async fn preflight_websocket_stream(mut stream: ApiResponseStream) -> WebsocketPreflightOutcome {
    let upstream_request_id = stream.upstream_request_id().map(str::to_string);
    let mut buffered_metadata = Vec::new();
    loop {
        match stream.next().await {
            Some(Ok(event)) if websocket_preflight_event_is_metadata(&event) => {
                buffered_metadata.push(Ok(event));
            }
            Some(Err(err)) if is_websocket_stream_disconnect_error(&err) => {
                return WebsocketPreflightOutcome::DisconnectedBeforeEvent(err);
            }
            Some(first) => {
                let stream = futures::stream::iter(buffered_metadata.into_iter().chain([first]))
                    .chain(stream);
                return WebsocketPreflightOutcome::Stream(ApiResponseStream::new(
                    stream,
                    upstream_request_id,
                ));
            }
            None => {
                return WebsocketPreflightOutcome::DisconnectedBeforeEvent(ApiError::Stream(
                    "responses websocket stream ended before first event".to_string(),
                ));
            }
        }
    }
}

fn websocket_preflight_event_is_metadata(event: &ResponseEvent) -> bool {
    matches!(
        event,
        ResponseEvent::ServerModel(_)
            | ResponseEvent::ModelsEtag(_)
            | ResponseEvent::ServerReasoningIncluded(_)
            | ResponseEvent::RateLimits(_)
    )
}
