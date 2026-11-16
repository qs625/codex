use super::*;
use std::fmt;

#[derive(Default)]
pub(super) struct WebsocketSession {
    pub(super) connection: Option<ApiWebSocketConnection>,
    pub(super) connection_transport_state: Option<Arc<ResponsesTransportState>>,
    pub(super) transport_identity: Option<ProviderTransportIdentity>,
    pub(super) last_request: Option<FinalizedResponsesApiRequest>,
    pub(super) last_response_rx: Option<oneshot::Receiver<LastResponse>>,
    connection_reused: StdMutex<bool>,
}

impl std::fmt::Debug for WebsocketSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebsocketSession")
            .field("has_connection", &self.connection.is_some())
            .field(
                "has_connection_transport_state",
                &self.connection_transport_state.is_some(),
            )
            .field("has_transport_identity", &self.transport_identity.is_some())
            .field("last_request", &self.last_request)
            .field(
                "last_response_rx",
                &self.last_response_rx.as_ref().map(|_| "<receiver>"),
            )
            .field("connection_reused", &self.connection_reused())
            .finish()
    }
}

impl WebsocketSession {
    pub(super) fn set_connection_reused(&self, connection_reused: bool) {
        *self
            .connection_reused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = connection_reused;
    }

    pub(super) fn connection_reused(&self) -> bool {
        *self
            .connection_reused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub(super) enum WebsocketStreamOutcome {
    Stream {
        stream: ResponseStream,
        attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    },
    FallbackToHttp,
}

pub(super) struct WebsocketConnectParams<'a> {
    pub(super) session_telemetry: &'a SharedSessionTelemetry,
    pub(super) api_provider: ApiProvider,
    pub(super) api_auth: SharedAuthProvider,
    pub(super) turn_metadata_header: Option<&'a str>,
    pub(super) options: &'a ApiResponsesOptions,
    pub(super) auth_context: AuthRequestTelemetryContext,
    pub(super) request_route_telemetry: RequestRouteTelemetry,
}

impl ModelClientSession {
    fn get_incremental_items(
        &self,
        request: &FinalizedResponsesApiRequest,
        last_response: Option<&LastResponse>,
        allow_empty_delta: bool,
    ) -> Option<usize> {
        let previous_request = self.websocket_session.last_request.as_ref()?;
        if !responses_requests_match_for_incremental(
            previous_request.as_request(),
            request.as_request(),
        ) {
            trace!(
                "incremental request failed, properties didn't match {:?} != {:?}",
                ResponsesRequestWithoutInput(previous_request.as_request()),
                ResponsesRequestWithoutInput(request.as_request()),
            );
            return None;
        }

        let response_items = last_response
            .map(|response| response.items_added.as_slice())
            .unwrap_or_default();
        let incremental_start = incremental_input_start(
            request.as_request(),
            previous_request.input(),
            response_items,
            allow_empty_delta,
            request.replay_reasoning_content(),
        );
        if incremental_start.is_none() {
            trace!("incremental request failed, items didn't match");
        }
        incremental_start
    }

    fn get_last_response(&mut self) -> Option<LastResponse> {
        self.websocket_session
            .last_response_rx
            .take()
            .and_then(|mut receiver| match receiver.try_recv() {
                Ok(last_response) => Some(last_response),
                Err(TryRecvError::Closed) | Err(TryRecvError::Empty) => None,
            })
    }

    pub(super) fn prepare_websocket_request(
        &mut self,
        full_request: &FinalizedResponsesApiRequest,
        client_metadata: Option<HashMap<String, String>>,
        generate: Option<bool>,
    ) -> FinalizedResponsesWsRequest {
        let last_response = self.get_last_response();
        if full_request.requires_full_history() {
            return full_request.to_websocket_request(client_metadata, generate);
        }
        let Some(last_response) = last_response else {
            return full_request.to_websocket_request(client_metadata, generate);
        };
        let Some(incremental_start) = self.get_incremental_items(
            full_request,
            Some(&last_response),
            /*allow_empty_delta*/ true,
        ) else {
            return full_request.to_websocket_request(client_metadata, generate);
        };

        if last_response.response_id.is_empty() {
            trace!("incremental request failed, no previous response id");
            return full_request.to_websocket_request(client_metadata, generate);
        }

        match full_request.to_websocket_request_with_previous_response(
            client_metadata,
            generate,
            last_response.response_id,
            incremental_start,
        ) {
            Ok(request) => request,
            Err(error) => {
                trace!("incremental request failed, suffix was out of bounds");
                full_request.to_websocket_request(error.into_client_metadata(), generate)
            }
        }
    }

    #[instrument(
        name = "model_client.websocket_connection",
        level = "info",
        skip_all,
        fields(
            provider = %self.client.state.provider.info().name,
            wire_api = %self.client.state.provider.info().wire_api,
            transport = "responses_websocket",
            api.path = "responses",
            turn.has_metadata_header = params.turn_metadata_header.is_some()
        )
    )]
    pub(super) async fn websocket_connection(
        &mut self,
        params: WebsocketConnectParams<'_>,
    ) -> std::result::Result<&dyn ResponsesWebsocketConnectionRuntime, ApiError> {
        let WebsocketConnectParams {
            session_telemetry,
            api_provider,
            api_auth,
            turn_metadata_header,
            options,
            auth_context,
            request_route_telemetry,
        } = params;
        let phase = crate::ProviderPhase::start("ws_existing_check");
        let needs_new = match self.websocket_session.connection.as_ref() {
            Some(conn) => conn.is_closed().await,
            None => true,
        };
        phase.finish(if needs_new { "new_connection" } else { "reused_connection" });

        if needs_new {
            self.websocket_session.last_request = None;
            self.websocket_session.last_response_rx = None;
            let turn_state = options
                .turn_state
                .clone()
                .unwrap_or_else(|| Arc::clone(&self.turn_state));
            let new_conn = match self
                .client
                .connect_websocket(
                    session_telemetry,
                    api_provider,
                    api_auth,
                    Some(turn_state),
                    turn_metadata_header,
                    options.extra_headers.clone(),
                    auth_context,
                    request_route_telemetry,
                )
                .await
            {
                Ok(new_conn) => new_conn,
                Err(err) => {
                    if matches!(err, ApiError::Transport(TransportError::Timeout)) {
                        self.reset_websocket_session_local();
                    }
                    return Err(err);
                }
            };
            self.websocket_session.connection = Some(new_conn);
            self.websocket_session.connection_transport_state =
                self.websocket_transport_state.clone();
            self.websocket_session.transport_identity = self
                .request_transport_binding
                .as_ref()
                .map(|binding| binding.identity.clone())
                .or_else(|| self.turn_state_identity.clone());
            self.websocket_session
                .set_connection_reused(/*connection_reused*/ false);
        } else {
            self.websocket_session
                .set_connection_reused(/*connection_reused*/ true);
        }

        self.websocket_session
            .connection
            .as_deref()
            .ok_or(ApiError::Stream(
                "websocket connection is unavailable".to_string(),
            ))
    }
}

pub(super) fn responses_requests_match_for_incremental(
    previous: &ResponsesApiRequest,
    current: &ResponsesApiRequest,
) -> bool {
    let ResponsesApiRequest {
        model: previous_model,
        instructions: previous_instructions,
        input: _,
        input_sources: _,
        tools: previous_tools,
        tool_choice: previous_tool_choice,
        parallel_tool_calls: previous_parallel_tool_calls,
        reasoning: previous_reasoning,
        store: previous_store,
        stream: previous_stream,
        include: previous_include,
        service_tier: previous_service_tier,
        prompt_cache_key: previous_prompt_cache_key,
        text: previous_text,
        client_metadata: previous_client_metadata,
        chat_completions_max_tokens: previous_chat_completions_max_tokens,
    } = previous;
    let ResponsesApiRequest {
        model: current_model,
        instructions: current_instructions,
        input: _,
        input_sources: _,
        tools: current_tools,
        tool_choice: current_tool_choice,
        parallel_tool_calls: current_parallel_tool_calls,
        reasoning: current_reasoning,
        store: current_store,
        stream: current_stream,
        include: current_include,
        service_tier: current_service_tier,
        prompt_cache_key: current_prompt_cache_key,
        text: current_text,
        client_metadata: current_client_metadata,
        chat_completions_max_tokens: current_chat_completions_max_tokens,
    } = current;

    previous_model == current_model
        && previous_instructions == current_instructions
        && previous_tools == current_tools
        && previous_tool_choice == current_tool_choice
        && previous_parallel_tool_calls == current_parallel_tool_calls
        && previous_reasoning == current_reasoning
        && previous_store == current_store
        && previous_stream == current_stream
        && previous_include == current_include
        && previous_service_tier == current_service_tier
        && previous_prompt_cache_key == current_prompt_cache_key
        && previous_text == current_text
        && previous_client_metadata == current_client_metadata
        && previous_chat_completions_max_tokens == current_chat_completions_max_tokens
}

struct ResponsesRequestWithoutInput<'a>(&'a ResponsesApiRequest);

impl fmt::Debug for ResponsesRequestWithoutInput<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let request = self.0;
        let empty_input: &[ResponseItem] = &[];
        let empty_input_sources: &[Option<protocol::error::ModelInputItemReference>] = &[];
        formatter
            .debug_struct("ResponsesApiRequest")
            .field("model", &request.model)
            .field("instructions", &request.instructions)
            .field("input", &empty_input)
            .field("input_sources", &empty_input_sources)
            .field("tools", &request.tools)
            .field("tool_choice", &request.tool_choice)
            .field("parallel_tool_calls", &request.parallel_tool_calls)
            .field("reasoning", &request.reasoning)
            .field("store", &request.store)
            .field("stream", &request.stream)
            .field("include", &request.include)
            .field("service_tier", &request.service_tier)
            .field("prompt_cache_key", &request.prompt_cache_key)
            .field("text", &request.text)
            .field("client_metadata", &request.client_metadata)
            .field(
                "chat_completions_max_tokens",
                &request.chat_completions_max_tokens,
            )
            .finish()
    }
}

pub(super) fn incremental_input_start(
    request: &ResponsesApiRequest,
    previous_input: &[ResponseItem],
    response_items: &[ResponseItem],
    allow_empty_delta: bool,
    replay_response_items: bool,
) -> Option<usize> {
    if request.input_sources.len() != request.input.len() {
        return None;
    }
    let response_and_delta = request.input.strip_prefix(previous_input)?;
    let incremental = response_and_delta.strip_prefix(response_items)?;
    if !allow_empty_delta && incremental.is_empty() {
        return None;
    }
    let suffix = if replay_response_items {
        response_and_delta
    } else {
        incremental
    };
    let baseline_len = request.input.len() - suffix.len();
    Some(baseline_len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use model_service_api::Reasoning;
    use model_service_api::TextControls;
    use protocol::error::ModelInputItemKind;
    use protocol::error::ModelInputItemReference;
    use protocol::models::ContentItem;
    use serde_json::json;

    fn incremental_request() -> ResponsesApiRequest {
        ResponsesApiRequest {
            model: "gpt-test".to_string(),
            instructions: "instructions".to_string(),
            input: Vec::new(),
            input_sources: Vec::new(),
            tools: Vec::new(),
            tool_choice: "auto".to_string(),
            parallel_tool_calls: false,
            reasoning: None,
            store: false,
            stream: true,
            include: Vec::new(),
            service_tier: None,
            prompt_cache_key: None,
            text: None,
            client_metadata: None,
            chat_completions_max_tokens: None,
        }
    }

    fn input_text(text: &str) -> ResponseItem {
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: text.to_string(),
            }],
            phase: None,
        }
    }

    #[test]
    fn websocket_incremental_request_match_ignores_only_input_and_sources() {
        let previous = incremental_request();
        let mut current = previous.clone();
        current.input.push(ResponseItem::Other);
        current.input_sources.push(None);

        assert!(responses_requests_match_for_incremental(
            &previous, &current
        ));
    }

    #[test]
    fn websocket_incremental_request_match_covers_every_non_input_field() {
        let previous = incremental_request();
        let mut variants = Vec::new();

        let mut request = previous.clone();
        request.model = "gpt-other".to_string();
        variants.push(request);
        let mut request = previous.clone();
        request.instructions = "other".to_string();
        variants.push(request);
        let mut request = previous.clone();
        request.tools = vec![json!({"type": "function"})];
        variants.push(request);
        let mut request = previous.clone();
        request.tool_choice = "none".to_string();
        variants.push(request);
        let mut request = previous.clone();
        request.parallel_tool_calls = true;
        variants.push(request);
        let mut request = previous.clone();
        request.reasoning = Some(Reasoning {
            effort: None,
            summary: None,
        });
        variants.push(request);
        let mut request = previous.clone();
        request.store = true;
        variants.push(request);
        let mut request = previous.clone();
        request.stream = false;
        variants.push(request);
        let mut request = previous.clone();
        request.include = vec!["reasoning.encrypted_content".to_string()];
        variants.push(request);
        let mut request = previous.clone();
        request.service_tier = Some("priority".to_string());
        variants.push(request);
        let mut request = previous.clone();
        request.prompt_cache_key = Some("cache-key".to_string());
        variants.push(request);
        let mut request = previous.clone();
        request.text = Some(TextControls::default());
        variants.push(request);
        let mut request = previous.clone();
        request.client_metadata = Some(HashMap::from([(
            "installation_id".to_string(),
            "test".to_string(),
        )]));
        variants.push(request);
        let mut request = previous.clone();
        request.chat_completions_max_tokens = Some(42);
        variants.push(request);

        for current in variants {
            assert!(!responses_requests_match_for_incremental(
                &previous, &current
            ));
        }
    }

    #[test]
    fn websocket_incremental_mismatch_debug_redacts_input_and_sources() {
        let mut request = incremental_request();
        request.input.push(ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "secret input".to_string(),
            }],
            phase: None,
        });
        request.input_sources.push(Some(ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: "secret-source".to_string(),
        }));

        let debug = format!("{:?}", ResponsesRequestWithoutInput(&request));

        assert!(debug.contains("input: []"));
        assert!(debug.contains("input_sources: []"));
        assert!(!debug.contains("secret input"));
        assert!(!debug.contains("secret-source"));
    }

    #[test]
    fn websocket_incremental_suffix_slices_sources_with_actual_sent_items() {
        let previous_input = vec![input_text("before")];
        let response_items = vec![input_text("response")];
        let call = ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };
        let target = ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: "call-1".to_string(),
        };
        let request = ResponsesApiRequest {
            model: "gpt-test".to_string(),
            instructions: String::new(),
            input: vec![
                previous_input[0].clone(),
                response_items[0].clone(),
                call.clone(),
            ],
            input_sources: vec![None, None, Some(target.clone())],
            tools: Vec::new(),
            tool_choice: "auto".to_string(),
            parallel_tool_calls: false,
            reasoning: None,
            store: false,
            stream: true,
            include: Vec::new(),
            service_tier: None,
            prompt_cache_key: None,
            text: None,
            client_metadata: None,
            chat_completions_max_tokens: None,
        };

        let start =
            incremental_input_start(&request, &previous_input, &response_items, true, false)
                .expect("valid suffix");

        assert_eq!(&request.input[start..], &[call]);
        assert_eq!(&request.input_sources[start..], &[Some(target)]);
    }

    #[test]
    fn websocket_incremental_segmented_prefix_rejects_mismatches_and_short_inputs() {
        let previous_input = vec![input_text("previous-1"), input_text("previous-2")];
        let response_items = vec![input_text("response-1"), input_text("response-2")];
        let cases = [
            vec![input_text("wrong")],
            vec![input_text("previous-1")],
            vec![
                input_text("previous-1"),
                input_text("previous-2"),
                input_text("wrong"),
            ],
            vec![
                input_text("previous-1"),
                input_text("previous-2"),
                input_text("response-1"),
            ],
        ];

        for input in cases {
            let mut request = incremental_request();
            request.input_sources = vec![None; input.len()];
            request.input = input;
            assert!(
                incremental_input_start(&request, &previous_input, &response_items, true, false,)
                    .is_none()
            );
        }
    }

    #[test]
    fn websocket_incremental_segmented_prefix_preserves_empty_delta_policy() {
        let previous_input = vec![input_text("previous")];
        let response_items = vec![input_text("response")];
        let mut request = incremental_request();
        request.input = vec![previous_input[0].clone(), response_items[0].clone()];
        request.input_sources = vec![None, None];

        assert_eq!(
            incremental_input_start(&request, &previous_input, &response_items, true, false),
            Some(2)
        );
        assert!(
            incremental_input_start(&request, &previous_input, &response_items, false, false)
                .is_none()
        );
    }

    #[test]
    fn websocket_incremental_segmented_prefix_validates_source_alignment() {
        let previous_input = vec![input_text("previous")];
        let mut request = incremental_request();
        request.input = vec![previous_input[0].clone(), input_text("suffix")];
        request.input_sources = vec![None];

        assert!(incremental_input_start(&request, &previous_input, &[], true, false).is_none());
    }

    #[test]
    fn websocket_incremental_segmented_prefix_accepts_empty_response_segment() {
        let previous_input = vec![input_text("previous")];
        let suffix = input_text("suffix");
        let mut request = incremental_request();
        request.input = vec![previous_input[0].clone(), suffix.clone()];
        request.input_sources = vec![None, None];

        assert_eq!(
            incremental_input_start(&request, &previous_input, &[], true, false),
            Some(1)
        );
    }

    #[test]
    fn websocket_incremental_suffix_replays_response_items_when_provider_requires_it() {
        let previous_input = vec![input_text("previous")];
        let reasoning = input_text("reasoning");
        let call = input_text("function-call");
        let output = input_text("function-output");
        let response_items = vec![reasoning.clone(), call.clone()];
        let mut request = incremental_request();
        request.input = vec![
            previous_input[0].clone(),
            reasoning.clone(),
            call.clone(),
            output.clone(),
        ];
        request.input_sources = vec![None; request.input.len()];

        let start = incremental_input_start(&request, &previous_input, &response_items, true, true)
            .expect("valid replay suffix");

        assert_eq!(&request.input[start..], &[reasoning, call, output]);
    }
}
