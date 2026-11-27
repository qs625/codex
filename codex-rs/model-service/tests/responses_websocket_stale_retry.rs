use std::collections::HashMap;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use codex_auth_types::AuthMode;
use codex_auth_types::BearerRequestAuthSnapshot;
use codex_auth_types::RequestAuthSnapshot;
use futures::StreamExt;
use model_service::DefaultModelProviderFactory;
use model_service::ModelClient;
use model_service::ModelClientSession;
use model_service::Prompt;
use model_service_api::ApiError;
use model_service_api::ApiRuntimeFactory;
use model_service_api::ArcMonitorClientRuntime;
use model_service_api::ChatCompletionsClientRuntime;
use model_service_api::CompactClientRuntime;
use model_service_api::DisabledApiRuntimeFactory;
use model_service_api::FinalizedResponsesWsRequest;
use model_service_api::ImageGenerationClientRuntime;
use model_service_api::MemoriesClientRuntime;
use model_service_api::ModelProvider;
use model_service_api::ModelProviderAuthFuture;
use model_service_api::ModelProviderAuthManager;
use model_service_api::ModelProviderAuthRecoveryError;
use model_service_api::ModelProviderFactory;
use model_service_api::ModelProviderFuture;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelProviderRequestSetup;
use model_service_api::ModelProviderUnauthorizedRecovery;
use model_service_api::ModelProviderUnauthorizedRecoveryStepResult;
use model_service_api::Provider;
use model_service_api::ProviderAccountResult;
use model_service_api::ProviderAttemptContext;
use model_service_api::ProviderCapabilities;
use model_service_api::RealtimeCallClientRuntime;
use model_service_api::RealtimeWebsocketClientRuntime;
use model_service_api::ResponseEvent;
use model_service_api::ResponseStream as ApiResponseStream;
use model_service_api::ResponsesClientRuntime;
use model_service_api::ResponsesStreamRuntimeRequest;
use model_service_api::ResponsesWebsocketConnectRequest;
use model_service_api::ResponsesWebsocketConnectionRuntime;
use model_service_api::ResponsesWebsocketConnectorRuntime;
use model_service_api::SharedAuthProvider;
use model_service_api::SharedModelProvider;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelsManager;
use model_service_api::WireApi;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::account::ProviderAccount;
use protocol::models::BaseInstructions;
use protocol::models::ContentItem;
use protocol::models::ReasoningItemContent;
use protocol::models::ResponseItem;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelsResponse;
use protocol::protocol::SessionSource;
use rollout_trace_api::InferenceTraceContext;
use serde_json::json;
use session_telemetry_api::DisabledSessionTelemetryFactory;
use session_telemetry_api::SessionTelemetryCreateParams;
use session_telemetry_api::SessionTelemetryFactory;
use session_telemetry_api::SharedSessionTelemetry;
use transport_client_types::TransportError;

#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedWebsocketRequest {
    connection_id: usize,
    connection_reused: bool,
    previous_response_id: Option<String>,
}

#[derive(Debug, Default)]
struct FakeWebsocketState {
    next_connection_id: AtomicUsize,
    http_requests: AtomicUsize,
    http_failures_remaining: AtomicUsize,
    upgrade_required_connections_remaining: AtomicUsize,
    unauthorized_connections_remaining: AtomicUsize,
    fail_first_reused_send: AtomicBool,
    requests: Mutex<Vec<RecordedWebsocketRequest>>,
    request_inputs: Mutex<Vec<Vec<ResponseItem>>>,
    logical_request_ids: Mutex<Vec<u64>>,
    send_contexts: Mutex<Vec<ProviderAttemptContext>>,
    connect_turn_states: Mutex<Vec<Option<String>>>,
    auth_headers: Mutex<Vec<(String, Option<String>)>>,
    stream_responses: Mutex<VecDeque<Vec<Result<ResponseEvent, ApiError>>>>,
}

impl FakeWebsocketState {
    fn new(stream_responses: Vec<Vec<Result<ResponseEvent, ApiError>>>) -> Arc<Self> {
        Arc::new(Self {
            stream_responses: Mutex::new(stream_responses.into()),
            ..Default::default()
        })
    }

    fn record_request(
        &self,
        connection_id: usize,
        connection_reused: bool,
        previous_response_id: Option<String>,
        input: Vec<ResponseItem>,
        context: model_service_api::ProviderAttemptContext,
    ) {
        self.requests
            .lock()
            .expect("requests mutex")
            .push(RecordedWebsocketRequest {
                connection_id,
                connection_reused,
                previous_response_id,
            });
        self.request_inputs
            .lock()
            .expect("request inputs mutex")
            .push(input);
        self.logical_request_ids
            .lock()
            .expect("logical request ids mutex")
            .push(context.logical_request_id);
        self.send_contexts
            .lock()
            .expect("send contexts mutex")
            .push(context);
    }

    fn requests(&self) -> Vec<RecordedWebsocketRequest> {
        self.requests.lock().expect("requests mutex").clone()
    }

    fn request_inputs(&self) -> Vec<Vec<ResponseItem>> {
        self.request_inputs
            .lock()
            .expect("request inputs mutex")
            .clone()
    }

    fn logical_request_ids(&self) -> Vec<u64> {
        self.logical_request_ids
            .lock()
            .expect("logical request ids mutex")
            .clone()
    }

    fn send_contexts(&self) -> Vec<ProviderAttemptContext> {
        self.send_contexts
            .lock()
            .expect("send contexts mutex")
            .clone()
    }

    fn connect_count(&self) -> usize {
        self.next_connection_id.load(Ordering::SeqCst)
    }

    fn connect_turn_states(&self) -> Vec<Option<String>> {
        self.connect_turn_states
            .lock()
            .expect("connect turn states mutex")
            .clone()
    }

    fn record_http_request(&self) {
        self.http_requests.fetch_add(1, Ordering::SeqCst);
    }

    fn http_request_count(&self) -> usize {
        self.http_requests.load(Ordering::SeqCst)
    }

    fn fail_next_http_requests(&self, count: usize) {
        self.http_failures_remaining.store(count, Ordering::SeqCst);
    }

    fn fail_next_websocket_connections_with_upgrade_required(&self, count: usize) {
        self.upgrade_required_connections_remaining
            .store(count, Ordering::SeqCst);
    }

    fn fail_next_websocket_connections_with_unauthorized(&self, count: usize) {
        self.unauthorized_connections_remaining
            .store(count, Ordering::SeqCst);
    }

    fn fail_first_reused_websocket_send(&self) {
        self.fail_first_reused_send.store(true, Ordering::SeqCst);
    }

    fn record_auth(&self, transport: &str, auth: &dyn model_service_api::AuthProvider) {
        let mut headers = http::HeaderMap::new();
        auth.add_auth_headers(&mut headers);
        self.auth_headers.lock().expect("auth headers mutex").push((
            transport.to_string(),
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
        ));
    }

    fn auth_headers(&self) -> Vec<(String, Option<String>)> {
        self.auth_headers
            .lock()
            .expect("auth headers mutex")
            .clone()
    }
}

struct FakeApiRuntimeFactory {
    websocket: Arc<FakeWebsocketState>,
    rotate_auth_on_websocket_connect: Option<Arc<TestAuthManager>>,
}

impl ApiRuntimeFactory for FakeApiRuntimeFactory {
    fn responses_websocket_connector(
        &self,
        _provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ResponsesWebsocketConnectorRuntime> {
        self.websocket.record_auth("ws", auth.as_ref());
        Box::new(FakeWebsocketConnector {
            state: Arc::clone(&self.websocket),
            rotate_auth_on_connect: self.rotate_auth_on_websocket_connect.clone(),
        })
    }

    fn compact_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn CompactClientRuntime> {
        DisabledApiRuntimeFactory.compact_client(provider, auth)
    }

    fn memories_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn MemoriesClientRuntime> {
        DisabledApiRuntimeFactory.memories_client(provider, auth)
    }

    fn chat_completions_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ChatCompletionsClientRuntime> {
        DisabledApiRuntimeFactory.chat_completions_client(provider, auth)
    }

    fn realtime_call_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn RealtimeCallClientRuntime> {
        DisabledApiRuntimeFactory.realtime_call_client(provider, auth)
    }

    fn realtime_websocket_client(
        &self,
        provider: Provider,
    ) -> Box<dyn RealtimeWebsocketClientRuntime> {
        DisabledApiRuntimeFactory.realtime_websocket_client(provider)
    }

    fn responses_client(
        &self,
        _provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ResponsesClientRuntime> {
        self.websocket.record_auth("http", auth.as_ref());
        Box::new(FakeResponsesClient {
            state: Arc::clone(&self.websocket),
        })
    }

    fn image_generation_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ImageGenerationClientRuntime> {
        DisabledApiRuntimeFactory.image_generation_client(provider, auth)
    }

    fn arc_monitor_client(&self) -> Box<dyn ArcMonitorClientRuntime> {
        DisabledApiRuntimeFactory.arc_monitor_client()
    }
}

struct FakeResponsesClient {
    state: Arc<FakeWebsocketState>,
}

impl ResponsesClientRuntime for FakeResponsesClient {
    fn stream_request(
        &self,
        _request: ResponsesStreamRuntimeRequest,
    ) -> model_service_api::ApiRuntimeFuture<'_, Result<ApiResponseStream, ApiError>> {
        Box::pin(async move {
            self.state.record_http_request();
            if self
                .state
                .http_failures_remaining
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_ok()
            {
                return Err(ApiError::Stream("scripted HTTP failure".to_string()));
            }
            Ok(completed_response_stream())
        })
    }
}

struct FakeWebsocketConnector {
    state: Arc<FakeWebsocketState>,
    rotate_auth_on_connect: Option<Arc<TestAuthManager>>,
}

impl ResponsesWebsocketConnectorRuntime for FakeWebsocketConnector {
    fn connect(
        &self,
        request: ResponsesWebsocketConnectRequest,
    ) -> model_service_api::ApiRuntimeFuture<
        '_,
        Result<Box<dyn ResponsesWebsocketConnectionRuntime>, ApiError>,
    > {
        Box::pin(async move {
            if let Some(auth_manager) = self.rotate_auth_on_connect.as_ref() {
                auth_manager.set_auth(bearer_auth("account-a", "token-b"));
            }
            let connection_id = self.state.next_connection_id.fetch_add(1, Ordering::SeqCst);
            self.state
                .connect_turn_states
                .lock()
                .expect("connect turn states mutex")
                .push(
                    request
                        .extra_headers
                        .get("x-codex-turn-state")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string),
                );
            if self
                .state
                .upgrade_required_connections_remaining
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_ok()
            {
                return Err(ApiError::Transport(TransportError::Http {
                    status: http::StatusCode::UPGRADE_REQUIRED,
                    url: None,
                    headers: None,
                    body: None,
                }));
            }
            if self
                .state
                .unauthorized_connections_remaining
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_ok()
            {
                return Err(ApiError::Transport(TransportError::Http {
                    status: http::StatusCode::UNAUTHORIZED,
                    url: None,
                    headers: None,
                    body: None,
                }));
            }
            if connection_id == 0
                && let Some(turn_state) = request.turn_state.as_ref()
            {
                let _ = turn_state.set("protected-turn-state".to_string());
            }
            Ok(Box::new(FakeWebsocketConnection {
                state: Arc::clone(&self.state),
                connection_id,
            })
                as Box<dyn ResponsesWebsocketConnectionRuntime>)
        })
    }
}

#[derive(Debug)]
struct TestAuthManager {
    auth: Arc<Mutex<Option<RequestAuthSnapshot>>>,
    recovery_auth: Arc<Mutex<Option<RequestAuthSnapshot>>>,
}

impl TestAuthManager {
    fn new(auth: RequestAuthSnapshot) -> Self {
        Self {
            auth: Arc::new(Mutex::new(Some(auth))),
            recovery_auth: Arc::new(Mutex::new(None)),
        }
    }

    fn unresolved_then(auth: RequestAuthSnapshot) -> Self {
        Self {
            auth: Arc::new(Mutex::new(None)),
            recovery_auth: Arc::new(Mutex::new(Some(auth))),
        }
    }

    fn set_auth(&self, auth: RequestAuthSnapshot) {
        *self.auth.lock().expect("auth mutex") = Some(auth);
    }
}

impl ModelProviderAuthManager for TestAuthManager {
    fn auth(&self) -> ModelProviderAuthFuture<'_, Option<RequestAuthSnapshot>> {
        Box::pin(async move { self.auth_cached() })
    }

    fn auth_cached(&self) -> Option<RequestAuthSnapshot> {
        self.auth.lock().expect("auth mutex").clone()
    }

    fn account(&self) -> Result<Option<ProviderAccount>, model_service_api::ProviderAccountError> {
        Ok(None)
    }

    fn codex_api_key_env_enabled(&self) -> bool {
        false
    }

    fn unauthorized_recovery(&self) -> Option<Box<dyn ModelProviderUnauthorizedRecovery>> {
        Some(Box::new(TestUnauthorizedRecovery {
            auth: Arc::clone(&self.auth),
            recovery_auth: Arc::clone(&self.recovery_auth),
            used: false,
        }))
    }
}

struct TestUnauthorizedRecovery {
    auth: Arc<Mutex<Option<RequestAuthSnapshot>>>,
    recovery_auth: Arc<Mutex<Option<RequestAuthSnapshot>>>,
    used: bool,
}

impl ModelProviderUnauthorizedRecovery for TestUnauthorizedRecovery {
    fn has_next(&self) -> bool {
        !self.used
            && self
                .recovery_auth
                .lock()
                .expect("recovery auth mutex")
                .is_some()
    }

    fn unavailable_reason(&self) -> &'static str {
        "no scripted auth recovery remains"
    }

    fn mode_name(&self) -> &'static str {
        "test"
    }

    fn step_name(&self) -> &'static str {
        "install scripted auth"
    }

    fn next(
        &mut self,
    ) -> ModelProviderAuthFuture<
        '_,
        Result<ModelProviderUnauthorizedRecoveryStepResult, ModelProviderAuthRecoveryError>,
    > {
        Box::pin(async move {
            self.used = true;
            let recovered = self
                .recovery_auth
                .lock()
                .expect("recovery auth mutex")
                .take();
            *self.auth.lock().expect("auth mutex") = recovered;
            Ok(ModelProviderUnauthorizedRecoveryStepResult::new(Some(true)))
        })
    }
}

fn bearer_auth(account_id: &str, token: &str) -> RequestAuthSnapshot {
    RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
        auth_mode: AuthMode::Chatgpt,
        token: Some(token.to_string()),
        account_id: Some(account_id.to_string()),
        chatgpt_user_id: Some("user-a".to_string()),
        is_workspace_account: true,
        is_fedramp_account: false,
    })
}

struct FakeWebsocketConnection {
    state: Arc<FakeWebsocketState>,
    connection_id: usize,
}

impl ResponsesWebsocketConnectionRuntime for FakeWebsocketConnection {
    fn is_closed(&self) -> model_service_api::ApiRuntimeFuture<'_, bool> {
        Box::pin(async { false })
    }

    fn send_response_processed(
        &self,
        _response_id: String,
    ) -> model_service_api::ApiRuntimeFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn stream_request(
        &self,
        request: FinalizedResponsesWsRequest,
        connection_reused: bool,
        context: ProviderAttemptContext,
        _usage_attempt: Option<Arc<dyn model_service_api::ModelUsageAttempt>>,
    ) -> model_service_api::ApiRuntimeFuture<'_, Result<ApiResponseStream, ApiError>> {
        Box::pin(async move {
            let previous_response_id = request.previous_response_id().map(str::to_owned);
            self.state.record_request(
                self.connection_id,
                connection_reused,
                previous_response_id,
                request.input().to_vec(),
                context,
            );
            if connection_reused
                && self
                    .state
                    .fail_first_reused_send
                    .swap(false, Ordering::SeqCst)
            {
                return Err(ApiError::Stream(
                    "failed to send websocket request: websocket closed".to_string(),
                ));
            }
            let stream_items = self
                .state
                .stream_responses
                .lock()
                .expect("stream responses mutex")
                .pop_front()
                .unwrap_or_else(completed_response_items);
            Ok(response_stream(stream_items))
        })
    }
}

fn completed_response_items() -> Vec<Result<ResponseEvent, ApiError>> {
    vec![Ok(ResponseEvent::Completed {
        source_usage: Default::default(),
        response_id: "resp_1".to_string(),
        token_usage: None,
        end_turn: Some(true),
    })]
}

fn completed_response_stream() -> ApiResponseStream {
    response_stream(completed_response_items())
}

fn response_stream(items: Vec<Result<ResponseEvent, ApiError>>) -> ApiResponseStream {
    ApiResponseStream::new(futures::stream::iter(items), None)
}

fn test_provider_info() -> ModelProviderInfo {
    ModelProviderInfo {
        name: "openai".to_string(),
        base_url: Some("https://example.test".to_string()),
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
        supports_websockets: true,
        request_compression: Default::default(),
    }
}

#[derive(Debug)]
struct FullHistoryReasoningProvider {
    inner: SharedModelProvider,
}

impl ModelProvider for FullHistoryReasoningProvider {
    fn info(&self) -> &ModelProviderInfo {
        self.inner.info()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            replay_reasoning_content: true,
            requires_full_history: true,
            ..self.inner.capabilities()
        }
    }

    fn capabilities_for_request_setup(
        &self,
        setup: &ModelProviderRequestSetup,
    ) -> ProviderCapabilities {
        ProviderCapabilities {
            replay_reasoning_content: true,
            requires_full_history: true,
            ..self.inner.capabilities_for_request_setup(setup)
        }
    }

    fn auth_manager(&self) -> Option<SharedModelProviderAuthManager> {
        self.inner.auth_manager()
    }

    fn auth(&self) -> ModelProviderFuture<'_, Option<RequestAuthSnapshot>> {
        self.inner.auth()
    }

    fn account_state(&self) -> ProviderAccountResult {
        self.inner.account_state()
    }

    fn models_manager(
        &self,
        provider_id: &str,
        codex_home: PathBuf,
        config_model_catalog: Option<ModelsResponse>,
        model_metadata_overrides: &[model_service_api::ModelMetadataOverride],
    ) -> SharedModelsManager {
        self.inner.models_manager(
            provider_id,
            codex_home,
            config_model_catalog,
            model_metadata_overrides,
        )
    }
}

#[derive(Debug, Default)]
struct FullHistoryReasoningProviderFactory {
    inner: DefaultModelProviderFactory,
}

impl ModelProviderFactory for FullHistoryReasoningProviderFactory {
    fn create_model_provider(
        &self,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider {
        Arc::new(FullHistoryReasoningProvider {
            inner: self
                .inner
                .create_model_provider(provider_info, auth_manager),
        })
    }

    fn create_model_provider_for_id(
        &self,
        provider_id: &str,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider {
        Arc::new(FullHistoryReasoningProvider {
            inner: self.inner.create_model_provider_for_id(
                provider_id,
                provider_info,
                auth_manager,
            ),
        })
    }
}

fn test_model_info() -> ModelInfo {
    serde_json::from_value(json!({
        "slug": "gpt-test",
        "display_name": "gpt-test",
        "description": null,
        "default_reasoning_level": "medium",
        "supported_reasoning_levels": [],
        "shell_type": "shell_command",
        "visibility": "list",
        "supported_in_api": true,
        "priority": 0,
        "availability_nux": null,
        "upgrade": null,
        "base_instructions": "base instructions",
        "supports_reasoning_summaries": false,
        "support_verbosity": false,
        "default_verbosity": null,
        "apply_patch_tool_type": null,
        "truncation_policy": {"mode": "bytes", "limit": 10000},
        "supports_parallel_tool_calls": false,
        "supports_image_detail_original": false,
        "context_window": 272000,
        "max_context_window": 272000,
        "auto_compact_token_limit": null,
        "experimental_supported_tools": []
    }))
    .expect("model info")
}

fn test_client(websocket: Arc<FakeWebsocketState>) -> ModelClient {
    test_client_with_auth(websocket, None, None)
}

fn full_history_reasoning_test_client(websocket: Arc<FakeWebsocketState>) -> ModelClient {
    ModelClient::new(
        None,
        SessionId::new(),
        ThreadId::new(),
        "test-installation".to_string(),
        Arc::new(FakeApiRuntimeFactory {
            websocket,
            rotate_auth_on_websocket_connect: None,
        }),
        Arc::new(FullHistoryReasoningProviderFactory::default()),
        test_provider_info(),
        SessionSource::Exec,
        None,
        HashMap::new(),
        false,
        false,
        None,
        None,
    )
}

fn test_client_with_auth(
    websocket: Arc<FakeWebsocketState>,
    auth_manager: Option<SharedModelProviderAuthManager>,
    rotate_auth_on_websocket_connect: Option<Arc<TestAuthManager>>,
) -> ModelClient {
    ModelClient::new(
        auth_manager,
        SessionId::new(),
        ThreadId::new(),
        "test-installation".to_string(),
        Arc::new(FakeApiRuntimeFactory {
            websocket,
            rotate_auth_on_websocket_connect,
        }),
        Arc::new(DefaultModelProviderFactory),
        test_provider_info(),
        SessionSource::Exec,
        None,
        HashMap::new(),
        false,
        false,
        None,
        None,
    )
}

fn test_telemetry() -> SharedSessionTelemetry {
    DisabledSessionTelemetryFactory.create(SessionTelemetryCreateParams {
        conversation_id: ThreadId::new(),
        model: "gpt-test".to_string(),
        slug: "gpt-test".to_string(),
        account_id: None,
        account_email: None,
        auth_mode: None,
        auth_env: Default::default(),
        originator: "model-service-test".to_string(),
        log_user_prompts: false,
        terminal_type: "test".to_string(),
        session_source: SessionSource::Exec,
        metrics_service_name: None,
    })
}

async fn stream_once(
    session: &mut ModelClientSession,
    model_info: &ModelInfo,
    telemetry: &SharedSessionTelemetry,
) -> anyhow::Result<()> {
    let (mut stream, _attempt_context) = session
        .stream(
            &test_prompt(),
            None,
            model_info,
            telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;
    while let Some(item) = stream.next().await {
        item?;
    }
    Ok(())
}

fn test_prompt() -> Prompt {
    Prompt {
        base_instructions: BaseInstructions {
            text: "base instructions".to_string(),
        },
        ..Default::default()
    }
}

async fn drain_stream(mut stream: model_service::ResponseStream) -> anyhow::Result<()> {
    while let Some(item) = stream.next().await {
        item?;
    }
    Ok(())
}

fn user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

async fn stream_with_input(
    session: &mut ModelClientSession,
    model_info: &ModelInfo,
    telemetry: &SharedSessionTelemetry,
    input: Vec<ResponseItem>,
) -> anyhow::Result<()> {
    let mut prompt = test_prompt();
    prompt.input = input;
    let (stream, _attempt_context) = session
        .stream(
            &prompt,
            None,
            model_info,
            telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;
    drain_stream(stream).await
}

#[tokio::test]
async fn non_prefix_history_replacement_uses_full_create_on_same_connection() -> anyhow::Result<()>
{
    let websocket =
        FakeWebsocketState::new(vec![completed_response_items(), completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    stream_with_input(
        &mut session,
        &model_info,
        &telemetry,
        vec![user_message("before compact")],
    )
    .await?;
    session.begin_request_transport();
    stream_with_input(
        &mut session,
        &model_info,
        &telemetry,
        vec![user_message("replacement history")],
    )
    .await?;

    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: true,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn prefix_extension_reuses_previous_response_id() -> anyhow::Result<()> {
    let websocket =
        FakeWebsocketState::new(vec![completed_response_items(), completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();
    let first = user_message("first");

    stream_with_input(&mut session, &model_info, &telemetry, vec![first.clone()]).await?;
    session.begin_request_transport();
    stream_with_input(
        &mut session,
        &model_info,
        &telemetry,
        vec![first, user_message("continued")],
    )
    .await?;

    assert_eq!(
        websocket.requests()[1],
        RecordedWebsocketRequest {
            connection_id: 0,
            connection_reused: true,
            previous_response_id: Some("resp_1".to_string()),
        }
    );
    Ok(())
}

#[tokio::test]
async fn openai_tool_round_keeps_previous_response_incremental_suffix() -> anyhow::Result<()> {
    let reasoning = ResponseItem::Reasoning {
        id: "reasoning-1".to_string(),
        summary: Vec::new(),
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: "openai reasoning must not be replayed".to_string(),
        }]),
        encrypted_content: Some("encrypted-reasoning".to_string()),
    };
    let call = ResponseItem::FunctionCall {
        id: Some("function-1".to_string()),
        name: "lookup".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-1".to_string(),
    };
    let output = ResponseItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: protocol::models::FunctionCallOutputPayload::from_text("result".to_string()),
    };
    let first_response = vec![
        Ok(ResponseEvent::OutputItemDone(reasoning.clone())),
        Ok(ResponseEvent::OutputItemDone(call.clone())),
        Ok(ResponseEvent::Completed {
            source_usage: Default::default(),
            response_id: "resp_1".to_string(),
            token_usage: None,
            end_turn: Some(false),
        }),
    ];
    let websocket = FakeWebsocketState::new(vec![first_response, completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();
    let first = user_message("first");

    stream_with_input(&mut session, &model_info, &telemetry, vec![first.clone()]).await?;
    session.begin_request_transport();
    stream_with_input(
        &mut session,
        &model_info,
        &telemetry,
        vec![first, reasoning, call, output.clone()],
    )
    .await?;

    assert_eq!(
        websocket.requests()[1].previous_response_id.as_deref(),
        Some("resp_1")
    );
    assert_eq!(websocket.request_inputs()[1], vec![output]);
    Ok(())
}

#[tokio::test]
async fn full_history_provider_keeps_all_tool_rounds_and_stale_retry() -> anyhow::Result<()> {
    let reasoning_1 = ResponseItem::Reasoning {
        id: "reasoning-1".to_string(),
        summary: Vec::new(),
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: "think before first tool".to_string(),
        }]),
        encrypted_content: Some("encrypted-reasoning-1".to_string()),
    };
    let call_1 = ResponseItem::FunctionCall {
        id: Some("function-1".to_string()),
        name: "lookup".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-1".to_string(),
    };
    let output_1 = ResponseItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: protocol::models::FunctionCallOutputPayload::from_text("first result".to_string()),
    };
    let reasoning_2 = ResponseItem::Reasoning {
        id: "reasoning-2".to_string(),
        summary: Vec::new(),
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: "think before second tool".to_string(),
        }]),
        encrypted_content: Some("encrypted-reasoning-2".to_string()),
    };
    let call_2 = ResponseItem::FunctionCall {
        id: Some("function-2".to_string()),
        name: "lookup".to_string(),
        namespace: None,
        arguments: "{\"second\":true}".to_string(),
        call_id: "call-2".to_string(),
    };
    let output_2 = ResponseItem::FunctionCallOutput {
        call_id: "call-2".to_string(),
        output: protocol::models::FunctionCallOutputPayload::from_text("second result".to_string()),
    };
    let first_response = vec![
        Ok(ResponseEvent::OutputItemDone(reasoning_1.clone())),
        Ok(ResponseEvent::OutputItemDone(call_1.clone())),
        Ok(ResponseEvent::Completed {
            source_usage: Default::default(),
            response_id: "resp_1".to_string(),
            token_usage: None,
            end_turn: Some(false),
        }),
    ];
    let second_response = vec![
        Ok(ResponseEvent::OutputItemDone(reasoning_2.clone())),
        Ok(ResponseEvent::OutputItemDone(call_2.clone())),
        Ok(ResponseEvent::Completed {
            source_usage: Default::default(),
            response_id: "resp_2".to_string(),
            token_usage: None,
            end_turn: Some(false),
        }),
    ];
    let websocket = FakeWebsocketState::new(vec![
        first_response,
        second_response,
        completed_response_items(),
    ]);
    websocket.fail_first_reused_websocket_send();
    let client = full_history_reasoning_test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();
    let first = user_message("first");

    stream_with_input(&mut session, &model_info, &telemetry, vec![first.clone()]).await?;
    session.begin_request_transport();
    let second_input = vec![
        first.clone(),
        reasoning_1.clone(),
        call_1.clone(),
        output_1.clone(),
    ];
    stream_with_input(&mut session, &model_info, &telemetry, second_input.clone()).await?;
    session.begin_request_transport();
    let third_input = vec![
        first,
        reasoning_1,
        call_1,
        output_1,
        reasoning_2,
        call_2,
        output_2,
    ];
    stream_with_input(&mut session, &model_info, &telemetry, third_input.clone()).await?;

    let requests = websocket.requests();
    let inputs = websocket.request_inputs();
    assert_eq!(requests.len(), 4);
    assert!(
        requests
            .iter()
            .all(|request| request.previous_response_id.is_none())
    );
    assert_eq!(inputs[0], vec![user_message("first")]);
    assert_eq!(inputs[1], second_input);
    assert_eq!(
        inputs[2], second_input,
        "stale websocket retry must rebuild the same full request"
    );
    assert_eq!(
        inputs[3], third_input,
        "later tool rounds must retain every prior reasoning/call/output item"
    );
    Ok(())
}

#[tokio::test]
async fn direct_prewarm_then_stream_reuses_websocket_after_request_admission() -> anyhow::Result<()>
{
    let websocket =
        FakeWebsocketState::new(vec![completed_response_items(), completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    session
        .prewarm_websocket(
            &test_prompt(),
            &model_info,
            &telemetry,
            None,
            Default::default(),
            None,
            None,
        )
        .await?;
    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: true,
                previous_response_id: Some("resp_1".to_string()),
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn fresh_session_reused_websocket_send_closed_reconnects_with_full_create()
-> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(Vec::new());
    websocket.fail_first_reused_websocket_send();
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();

    {
        let mut first_session = client.new_session();
        stream_once(&mut first_session, &model_info, &telemetry).await?;
    }

    let mut reused_session = client.new_session();
    stream_once(&mut reused_session, &model_info, &telemetry).await?;

    assert_eq!(websocket.connect_count(), 2);
    assert_eq!(websocket.http_request_count(), 0);
    let logical_request_ids = websocket.logical_request_ids();
    assert_eq!(logical_request_ids.len(), 3);
    assert_ne!(logical_request_ids[0], logical_request_ids[1]);
    assert_eq!(logical_request_ids[1], logical_request_ids[2]);
    let send_contexts = websocket.send_contexts();
    assert_eq!(send_contexts[0].send_ordinal, 1);
    assert_eq!(send_contexts[1].send_ordinal, 1);
    assert!(send_contexts[1].send_ordinal < send_contexts[2].send_ordinal);
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: true,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 1,
                connection_reused: false,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn strict_prefix_send_closed_reconnects_same_request_with_full_create() -> anyhow::Result<()>
{
    let websocket = FakeWebsocketState::new(Vec::new());
    websocket.fail_first_reused_websocket_send();
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();
    let first = user_message("first");

    stream_with_input(&mut session, &model_info, &telemetry, vec![first.clone()]).await?;
    session.begin_request_transport();
    stream_with_input(
        &mut session,
        &model_info,
        &telemetry,
        vec![first, user_message("continued")],
    )
    .await?;

    assert_eq!(websocket.connect_count(), 2);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: true,
                previous_response_id: Some("resp_1".to_string()),
            },
            RecordedWebsocketRequest {
                connection_id: 1,
                connection_reused: false,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn reset_preserves_turn_state_without_reusing_previous_response_id() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(Vec::new());
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut owning_session = client.new_session();

    stream_once(&mut owning_session, &model_info, &telemetry).await?;
    owning_session.reset_websocket_session();
    owning_session.begin_request_transport();
    stream_once(&mut owning_session, &model_info, &telemetry).await?;

    let mut independent_session = client.new_session();
    stream_once(&mut independent_session, &model_info, &telemetry).await?;

    assert_eq!(
        websocket.connect_turn_states(),
        vec![None, Some("protected-turn-state".to_string()), None,]
    );
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 1,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 2,
                connection_reused: false,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn websocket_disconnect_before_first_event_remains_retryable_without_http_fallback()
-> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(vec![
        vec![
            Ok(ResponseEvent::ServerModel("gpt-test-routed".to_string())),
            Err(ApiError::Stream(
                "WebSocket protocol error: Connection reset without closing handshake".to_string(),
            )),
        ],
        completed_response_items(),
    ]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();

    let mut session = client.new_session();
    let err = stream_once(&mut session, &model_info, &telemetry)
        .await
        .expect_err("preflight disconnect should be returned to the retry owner");
    assert!(err.to_string().contains("Connection reset"));
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.http_request_count(), 0);

    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.connect_count(), 2);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 1,
                connection_reused: false,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn request_local_http_fallback_does_not_change_another_session() -> anyhow::Result<()> {
    let websocket =
        FakeWebsocketState::new(vec![completed_response_items(), completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session_a = client.new_session();
    let mut session_b = client.new_session();

    let (stream_a, _attempt_context_a) = session_a
        .stream(
            &test_prompt(),
            None,
            &model_info,
            &telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;
    let (stream_b, _attempt_context_b) = session_b
        .stream(
            &test_prompt(),
            None,
            &model_info,
            &telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;

    assert!(session_a.try_switch_fallback_transport(&telemetry, &model_info));
    assert!(!session_a.try_switch_fallback_transport(&telemetry, &model_info));
    drain_stream(stream_a).await?;
    drain_stream(stream_b).await?;

    stream_once(&mut session_a, &model_info, &telemetry).await?;

    assert_eq!(websocket.http_request_count(), 1);
    assert_eq!(websocket.requests().len(), 2);
    Ok(())
}

#[tokio::test]
async fn next_request_uses_shared_http_cooldown_after_request_local_fallback() -> anyhow::Result<()>
{
    let websocket = FakeWebsocketState::new(vec![completed_response_items()]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    let initial_stream = session
        .stream(
            &test_prompt(),
            None,
            &model_info,
            &telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;
    assert!(session.try_switch_fallback_transport(&telemetry, &model_info));
    drop(initial_stream);
    stream_once(&mut session, &model_info, &telemetry).await?;
    session.begin_request_transport();
    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.http_request_count(), 2);
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(
        websocket.requests(),
        vec![RecordedWebsocketRequest {
            connection_id: 0,
            connection_reused: false,
            previous_response_id: None,
        }]
    );
    Ok(())
}

#[tokio::test]
async fn http_fallback_failure_does_not_return_to_websocket() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(vec![completed_response_items()]);
    websocket.fail_next_http_requests(1);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    let initial_stream = session
        .stream(
            &test_prompt(),
            None,
            &model_info,
            &telemetry,
            None,
            Default::default(),
            None,
            None,
            &InferenceTraceContext::disabled(),
        )
        .await?;
    assert!(session.try_switch_fallback_transport(&telemetry, &model_info));
    drop(initial_stream);
    let err = stream_once(&mut session, &model_info, &telemetry)
        .await
        .expect_err("first HTTP request should fail");
    assert!(err.to_string().contains("scripted HTTP failure"));

    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.http_request_count(), 2);
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.requests().len(), 1);
    Ok(())
}

#[tokio::test]
async fn websocket_upgrade_required_marks_hidden_http_fallback_phase() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(Vec::new());
    websocket.fail_next_websocket_connections_with_upgrade_required(1);
    websocket.fail_next_http_requests(1);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    session.begin_request_transport();
    let err = stream_once(&mut session, &model_info, &telemetry)
        .await
        .expect_err("hidden HTTP fallback should propagate its failure");

    assert!(err.to_string().contains("scripted HTTP failure"));
    assert!(session.fallback_transport_active());
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.http_request_count(), 1);
    assert!(websocket.requests().is_empty());
    Ok(())
}

#[tokio::test]
async fn websocket_to_http_fallback_keeps_the_request_auth_snapshot() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(Vec::new());
    websocket.fail_next_websocket_connections_with_upgrade_required(1);
    let auth_manager = Arc::new(TestAuthManager::new(bearer_auth("account-a", "token-a")));
    let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
    let client = test_client_with_auth(
        Arc::clone(&websocket),
        Some(shared_auth_manager),
        Some(Arc::clone(&auth_manager)),
    );
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(
        websocket.auth_headers(),
        vec![
            ("ws".to_string(), Some("Bearer token-a".to_string())),
            ("http".to_string(), Some("Bearer token-a".to_string())),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn unresolved_auth_can_upgrade_after_unauthorized_within_the_same_request()
-> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(vec![completed_response_items()]);
    websocket.fail_next_websocket_connections_with_unauthorized(1);
    let auth_manager = Arc::new(TestAuthManager::unresolved_then(bearer_auth(
        "account-a",
        "token-a",
    )));
    let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
    let client = test_client_with_auth(Arc::clone(&websocket), Some(shared_auth_manager), None);
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.connect_count(), 2);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.auth_headers(),
        vec![
            ("ws".to_string(), None),
            ("ws".to_string(), Some("Bearer token-a".to_string())),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn auth_owner_change_resets_connection_state_but_token_refresh_does_not() -> anyhow::Result<()>
{
    let websocket = FakeWebsocketState::new(vec![
        completed_response_items(),
        completed_response_items(),
        completed_response_items(),
    ]);
    let auth_manager = Arc::new(TestAuthManager::new(bearer_auth("account-a", "token-a")));
    let shared_auth_manager: SharedModelProviderAuthManager = auth_manager.clone();
    let client = test_client_with_auth(Arc::clone(&websocket), Some(shared_auth_manager), None);
    let model_info = test_model_info();
    let telemetry = test_telemetry();
    let mut session = client.new_session();

    stream_once(&mut session, &model_info, &telemetry).await?;

    auth_manager.set_auth(bearer_auth("account-a", "token-refreshed"));
    session.begin_request_transport();
    stream_once(&mut session, &model_info, &telemetry).await?;

    auth_manager.set_auth(bearer_auth("account-b", "token-b"));
    session.begin_request_transport();
    stream_once(&mut session, &model_info, &telemetry).await?;

    assert_eq!(websocket.connect_count(), 2);
    assert_eq!(
        websocket.connect_turn_states(),
        vec![None, None],
        "a new account must not receive the previous account's turn state"
    );
    assert_eq!(
        websocket.requests(),
        vec![
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: false,
                previous_response_id: None,
            },
            RecordedWebsocketRequest {
                connection_id: 0,
                connection_reused: true,
                previous_response_id: Some("resp_1".to_string()),
            },
            RecordedWebsocketRequest {
                connection_id: 1,
                connection_reused: false,
                previous_response_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn websocket_disconnect_after_partial_event_does_not_replay_request() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(vec![vec![
        Ok(ResponseEvent::OutputTextDelta { delta: "hel".to_string(), item_id: None }),
        Err(ApiError::Stream(
            "websocket closed by server before response.completed".to_string(),
        )),
    ]]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();

    let mut session = client.new_session();
    let err = stream_once(&mut session, &model_info, &telemetry)
        .await
        .expect_err("post-output websocket close should propagate");

    assert!(err.to_string().contains("websocket closed by server"));
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.requests(),
        vec![RecordedWebsocketRequest {
            connection_id: 0,
            connection_reused: false,
            previous_response_id: None,
        }]
    );
    Ok(())
}

#[tokio::test]
async fn websocket_non_disconnect_error_after_metadata_does_not_fallback() -> anyhow::Result<()> {
    let websocket = FakeWebsocketState::new(vec![vec![
        Ok(ResponseEvent::ServerModel("gpt-test-routed".to_string())),
        Err(ApiError::Stream("malformed websocket event".to_string())),
    ]]);
    let client = test_client(Arc::clone(&websocket));
    let model_info = test_model_info();
    let telemetry = test_telemetry();

    let mut session = client.new_session();
    let err = stream_once(&mut session, &model_info, &telemetry)
        .await
        .expect_err("non-disconnect stream errors should propagate");

    assert!(err.to_string().contains("malformed websocket event"));
    assert_eq!(websocket.connect_count(), 1);
    assert_eq!(websocket.http_request_count(), 0);
    assert_eq!(
        websocket.requests(),
        vec![RecordedWebsocketRequest {
            connection_id: 0,
            connection_reused: false,
            previous_response_id: None,
        }]
    );
    Ok(())
}
