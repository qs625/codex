use super::*;

#[derive(Default)]
pub(super) struct WebsocketSession {
    pub(super) connection: Option<ApiWebSocketConnection>,
    pub(super) connection_transport_state: Option<Arc<ResponsesTransportState>>,
    pub(super) transport_identity: Option<ProviderTransportIdentity>,
    pub(super) last_request: Option<ResponsesApiRequest>,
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
        request: &ResponsesApiRequest,
        last_response: Option<&LastResponse>,
        allow_empty_delta: bool,
    ) -> Option<(
        Vec<ResponseItem>,
        Vec<Option<protocol::error::ModelInputItemReference>>,
    )> {
        let previous_request = self.websocket_session.last_request.as_ref()?;
        let mut previous_without_input = previous_request.clone();
        previous_without_input.input.clear();
        previous_without_input.input_sources.clear();
        let mut request_without_input = request.clone();
        request_without_input.input.clear();
        request_without_input.input_sources.clear();
        if previous_without_input != request_without_input {
            trace!(
                "incremental request failed, properties didn't match {previous_without_input:?} != {request_without_input:?}"
            );
            return None;
        }

        let mut baseline = previous_request.input.clone();
        if let Some(last_response) = last_response {
            baseline.extend(last_response.items_added.clone());
        }
        let incremental = incremental_input_and_sources(request, &baseline, allow_empty_delta);
        if incremental.is_none() {
            trace!("incremental request failed, items didn't match");
        }
        incremental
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
        payload: ResponseCreateWsRequest,
        request: &ResponsesApiRequest,
    ) -> ResponsesWsRequest {
        let Some(last_response) = self.get_last_response() else {
            return ResponsesWsRequest::ResponseCreate(payload);
        };
        let Some((incremental_items, incremental_sources)) = self.get_incremental_items(
            request,
            Some(&last_response),
            /*allow_empty_delta*/ true,
        ) else {
            return ResponsesWsRequest::ResponseCreate(payload);
        };

        if last_response.response_id.is_empty() {
            trace!("incremental request failed, no previous response id");
            return ResponsesWsRequest::ResponseCreate(payload);
        }

        ResponsesWsRequest::ResponseCreate(ResponseCreateWsRequest {
            previous_response_id: Some(last_response.response_id),
            input: incremental_items,
            input_sources: incremental_sources,
            ..payload
        })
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
        let needs_new = match self.websocket_session.connection.as_ref() {
            Some(conn) => conn.is_closed().await,
            None => true,
        };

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

fn incremental_input_and_sources(
    request: &ResponsesApiRequest,
    baseline: &[ResponseItem],
    allow_empty_delta: bool,
) -> Option<(
    Vec<ResponseItem>,
    Vec<Option<protocol::error::ModelInputItemReference>>,
)> {
    let baseline_len = baseline.len();
    if request.input_sources.len() != request.input.len()
        || !request.input.starts_with(baseline)
        || (!allow_empty_delta && baseline_len == request.input.len())
    {
        return None;
    }
    Some((
        request.input[baseline_len..].to_vec(),
        request.input_sources[baseline_len..].to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::error::ModelInputItemKind;
    use protocol::error::ModelInputItemReference;
    use protocol::models::ContentItem;

    #[test]
    fn websocket_incremental_suffix_slices_sources_with_actual_sent_items() {
        let baseline = vec![ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "before".to_string(),
            }],
            phase: None,
        }];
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
            input: vec![baseline[0].clone(), call.clone()],
            input_sources: vec![None, Some(target.clone())],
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

        let (items, sources) =
            incremental_input_and_sources(&request, &baseline, true).expect("valid suffix");

        assert_eq!(items, vec![call]);
        assert_eq!(sources, vec![Some(target)]);
    }
}
