use super::*;

impl ModelClientSession {
    #[allow(clippy::too_many_arguments)]
    #[instrument(
        name = "model_client.stream_chat_completions_api",
        level = "info",
        skip_all,
        fields(
            model = %model_info.slug,
            wire_api = %self.client.state.provider.info().wire_api,
            transport = "chat_completions_http",
            http.method = "POST",
            api.path = CHAT_COMPLETIONS_ENDPOINT,
            turn.has_metadata_header = turn_metadata_header.is_some()
        )
    )]
    pub(super) async fn stream_chat_completions_api(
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
        path: ApiChatCompletionsPath,
        usage_invocation: Option<&Arc<dyn model_service_api::ModelUsageInvocation>>,
        request_retry_observer: Option<&model_service_api::SharedRequestRetryObserver>,
    ) -> Result<ResponseStream> {
        let auth_manager = self.client.state.provider.auth_manager();
        let mut auth_recovery = auth_manager
            .as_ref()
            .and_then(|auth_manager| auth_manager.unauthorized_recovery());
        let mut pending_retry = PendingUnauthorizedRetry::default();
        let mut client_setup = self.ensure_request_client_setup().await?;
        loop {
            let request_auth_context = AuthRequestTelemetryContext::new(
                client_setup
                    .auth
                    .as_ref()
                    .map(auth_types::RequestAuthSnapshot::auth_mode),
                client_setup.api_auth.as_ref(),
                pending_retry,
            );
            let (http_telemetry, request_telemetry, _) = Self::build_streaming_telemetry(
                session_telemetry,
                request_auth_context,
                RequestRouteTelemetry::for_endpoint(CHAT_COMPLETIONS_ENDPOINT),
                self.client.state.auth_env_telemetry.clone(),
                Some(Arc::clone(&self.logical_request)),
                usage_invocation.cloned(),
                request_retry_observer.cloned(),
            );
            let mut extra_headers = self
                .build_chat_completions_headers(turn_metadata_header)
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
            let inference_trace_attempt = inference_trace.start_attempt();
            inference_trace_attempt.add_request_headers(&mut extra_headers);
            inference_trace_attempt.record_started(&request);
            let client = self
                .client
                .state
                .api_runtime_factory
                .chat_completions_client(
                    client_setup.api_provider.clone(),
                    Arc::clone(&client_setup.api_auth),
                );
            let stream_result = client
                .create(ChatCompletionsRuntimeRequest {
                    request,
                    extra_headers,
                    path,
                    request_telemetry: Some(request_telemetry),
                    max_request_bytes: model_info.max_request_bytes(),
                })
                .await;

            match stream_result {
                Ok(stream) => {
                    let (stream, _) = map_response_stream(
                        stream,
                        session_telemetry.clone(),
                        inference_trace_attempt,
                        None,
                        None,
                        false,
                        http_telemetry.latest_http_usage_attempt(),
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
                    client_setup = self.refresh_request_client_setup().await?;
                    continue;
                }
                Err(err) => {
                    let response_debug_context =
                        extract_response_debug_context_from_api_error(&err);
                    let err = map_api_error(err);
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

    async fn build_chat_completions_headers(
        &self,
        turn_metadata_header: Option<&str>,
    ) -> ApiHeaderMap {
        let turn_metadata_header = parse_turn_metadata_header(turn_metadata_header);
        let session_id = self.client.state.session_id.to_string();
        let thread_id = self.client.state.thread_id.to_string();
        let mut headers = build_responses_headers(
            self.client.state.beta_features_header.as_deref(),
            Some(&self.turn_state),
            turn_metadata_header.as_ref(),
        );
        headers.extend(self.client.build_responses_identity_headers());
        headers.extend(build_session_headers(Some(session_id), Some(thread_id)));
        if let Some(header_value) = self.client.generate_attestation_header_for().await {
            headers.insert(X_OAI_ATTESTATION_HEADER, header_value);
        }
        headers
    }
}
