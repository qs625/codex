use super::*;
use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use model_service_api as api;
use protocol::models::{BaseInstructions, ContentItem, FunctionCallOutputPayload};
use protocol::openai_models::ModelInfo;
use protocol::{SessionId, ThreadId};
use serde_json::{Value, json};
use std::collections::VecDeque;
use transport_client::{HttpTransport, Request, RequestBody, Response, StreamResponse, TransportError};

#[derive(Default)]
struct Recording {
    requests: StdMutex<Vec<Value>>,
    replies: StdMutex<VecDeque<Reply>>,
}

enum Reply {
    Completed(&'static str, Vec<ResponseItem>),
    Rejected(http::StatusCode),
    Partial(Vec<ResponseItem>),
    RejectedBody(http::StatusCode, Value),
    StreamError(Vec<ResponseItem>, Value),
}

#[derive(Clone)]
struct RecordingTransport(Arc<Recording>);

#[async_trait]
impl HttpTransport for RecordingTransport {
    async fn execute(&self, _: Request) -> std::result::Result<Response, TransportError> {
        panic!("only HTTP Responses streaming is expected")
    }

    async fn stream(&self, request: Request) -> std::result::Result<StreamResponse, TransportError> {
        assert!(request.url.ends_with("/responses"));
        let Some(RequestBody::Json(body)) = request.body else {
            panic!("real Responses serializer must produce JSON")
        };
        self.0.requests.lock().unwrap().push(body);
        let reply = self.0.replies.lock().unwrap().pop_front().expect("scripted reply");
        let (items, completed, stream_error) = match reply {
            Reply::Completed(id, items) => (items, Some(id), None),
            Reply::Partial(items) => (items, None, None),
            Reply::StreamError(items, error) => (items, None, Some(error)),
            Reply::RejectedBody(status, body) => return Err(TransportError::Http {
                status, url: None, headers: None, body: Some(body.to_string()),
            }),
            Reply::Rejected(status) => return Err(TransportError::Http {
                status,
                url: None,
                headers: None,
                body: Some(r#"{"error":{"message":"fixture cache rejection"}}"#.to_string()),
            }),
        };
        let item_events = items.into_iter().map(|item|
            json!({"type":"response.output_item.done","item":item})
        );
        let completed_event = completed
            .into_iter()
            .map(|id| json!({"type":"response.completed","response":{"id":id}}));
        let error_event = stream_error
            .into_iter()
            .map(|error| json!({"type":"error","error":error}));
        let body = item_events
            .chain(completed_event)
            .chain(error_event)
            .map(|event|
                format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap())
            )
            .collect::<String>();
        Ok(StreamResponse {
            status: http::StatusCode::OK,
            headers: ApiHeaderMap::new(),
            bytes: Box::pin(futures::stream::iter([Ok(Bytes::from(body))])),
        })
    }
}

struct RecordingFactory(Arc<Recording>);
struct RecordingResponses {
    state: Arc<Recording>,
    provider: ApiProvider,
    auth: SharedAuthProvider,
}

impl api::ResponsesClientRuntime for RecordingResponses {
    fn stream_request(&self, request: api::ResponsesStreamRuntimeRequest)
        -> api::ApiRuntimeFuture<'_, std::result::Result<ApiResponseStream, ApiError>>
    {
        Box::pin(async move {
            crate::ResponsesClient::new(
                RecordingTransport(Arc::clone(&self.state)), self.provider.clone(), Arc::clone(&self.auth),
            ).with_telemetry(request.request_telemetry, request.sse_telemetry)
                .stream_finalized_request(request.request, request.options).await
        })
    }
}

impl api::ApiRuntimeFactory for RecordingFactory {
    fn responses_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::ResponsesClientRuntime> {
        Box::new(RecordingResponses { state: Arc::clone(&self.0), provider, auth })
    }
    fn responses_websocket_connector(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::ResponsesWebsocketConnectorRuntime> {
        api::DisabledApiRuntimeFactory.responses_websocket_connector(provider, auth)
    }
    fn compact_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::CompactClientRuntime> {
        api::DisabledApiRuntimeFactory.compact_client(provider, auth)
    }
    fn memories_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::MemoriesClientRuntime> {
        api::DisabledApiRuntimeFactory.memories_client(provider, auth)
    }
    fn chat_completions_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::ChatCompletionsClientRuntime> {
        api::DisabledApiRuntimeFactory.chat_completions_client(provider, auth)
    }
    fn realtime_call_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::RealtimeCallClientRuntime> {
        api::DisabledApiRuntimeFactory.realtime_call_client(provider, auth)
    }
    fn realtime_websocket_client(&self, provider: ApiProvider) -> Box<dyn api::RealtimeWebsocketClientRuntime> {
        api::DisabledApiRuntimeFactory.realtime_websocket_client(provider)
    }
    fn image_generation_client(&self, provider: ApiProvider, auth: SharedAuthProvider) -> Box<dyn api::ImageGenerationClientRuntime> {
        api::DisabledApiRuntimeFactory.image_generation_client(provider, auth)
    }
    fn arc_monitor_client(&self) -> Box<dyn api::ArcMonitorClientRuntime> {
        api::DisabledApiRuntimeFactory.arc_monitor_client()
    }
}

fn provider(url: &str) -> ModelProviderInfo {
    let mut provider = ModelProviderInfo::create_openai_provider(Some(url.to_string()));
    provider.name = "Ark fixture".to_string();
    provider.requires_openai_auth = false;
    provider.supports_websockets = false;
    provider.request_max_retries = Some(0);
    provider.stream_max_retries = Some(0);
    provider
}

fn client(state: &Arc<Recording>) -> ModelClient {
    ModelClient::new(
        None, SessionId::new(), ThreadId::new(), "fixture".to_string(),
        Arc::new(RecordingFactory(Arc::clone(state))),
        Arc::new(crate::DefaultModelProviderFactory),
        provider("https://ark-cn-beijing.bytedance.net/api/v3"), SessionSource::Exec,
        None, HashMap::new(), false, false, None, None,
    )
}

fn model() -> ModelInfo {
    serde_json::from_value(json!({
        "slug":"ep-fixture","display_name":"fixture","description":null,
        "default_reasoning_level":"medium","supported_reasoning_levels":[],
        "shell_type":"shell_command","visibility":"list","supported_in_api":true,
        "priority":0,"availability_nux":null,"upgrade":null,"base_instructions":"base",
        "supports_reasoning_summaries":true,"support_verbosity":false,"default_verbosity":null,
        "apply_patch_tool_type":null,"truncation_policy":{"mode":"bytes","limit":10000},
        "supports_parallel_tool_calls":false,"supports_image_detail_original":false,
        "context_window":272000,"max_context_window":272000,"auto_compact_token_limit":null,
        "experimental_supported_tools":[]
    })).unwrap()
}

fn message(role: &str, text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None, role: role.to_string(),
        content: vec![if role == "assistant" {
            ContentItem::OutputText { text: text.to_string() }
        } else {
            ContentItem::InputText { text: text.to_string() }
        }], phase: None,
    }
}

fn prompt() -> Prompt {
    Prompt {
        base_instructions: BaseInstructions { text: "highest priority".to_string() },
        input: vec![message("system", "existing system"), message("user", "question")],
        ..Default::default()
    }
}

fn telemetry() -> SharedSessionTelemetry {
    use session_telemetry_api::{SessionTelemetryFactory, SessionTelemetryCreateParams};
    session_telemetry_api::DisabledSessionTelemetryFactory.create(SessionTelemetryCreateParams {
        conversation_id: ThreadId::new(), model:"fixture".to_string(), slug:"fixture".to_string(),
        account_id:None, account_email:None, auth_mode:None, auth_env:Default::default(),
        originator:"fixture".to_string(), log_user_prompts:false, terminal_type:"test".to_string(),
        session_source:SessionSource::Exec, metrics_service_name:None,
    })
}

async fn open(session: &mut ModelClientSession, prompt: &Prompt) -> protocol::error::ProtocolResult<ResponseStream> {
    // Exercise the normal prepared-request replacement path, including its
    // ProviderConfigured WS reset, rather than assigning a hint in the test.
    let prepared = prepared(&session.client).await;
    session.replace_prepared_request(prepared);
    open_with_model(session, prompt, &model()).await
}

async fn prepared(client: &ModelClient) -> api::PreparedModelProviderRequest {
    let setup = client.current_client_setup().await.unwrap();
    let capabilities = client.capabilities_for_client_setup(&setup);
    api::PreparedModelProviderRequest {
        capabilities,
        setup: Ok(api::ModelProviderRequestSetup {
            auth: setup.auth, auth_source: setup.auth_source,
            api_provider: setup.api_provider, api_auth: setup.api_auth,
        }),
    }
}

async fn open_with_model(session: &mut ModelClientSession, prompt: &Prompt, model: &ModelInfo) -> protocol::error::ProtocolResult<ResponseStream> {
    let tools = [json!({"type":"function","name":"lookup","parameters":{"type":"object"}})];
    session.stream(
        prompt, Some(&tools), model, &telemetry(),
        Some(ReasoningEffortConfig::Medium), ReasoningSummaryConfig::None, None, None,
        &rollout_trace_api::InferenceTraceContext::disabled(),
    ).await.map(|(stream, _)| stream)
}

async fn consume(session: &mut ModelClientSession, prompt: &Prompt) -> protocol::error::ProtocolResult<Vec<ResponseItem>> {
    let mut stream = open(session, prompt).await?;
    let mut items = Vec::new();
    while let Some(event) = stream.next().await {
        if let ResponseEvent::OutputItemDone(item) = event? {
            items.push(item);
        }
    }
    Ok(items)
}

fn output() -> Vec<ResponseItem> {
    vec![
        serde_json::from_value(json!({
            "type":"reasoning","id":"","summary":[],
            "encrypted_content":"opaque-reasoning-must-remain-identical"
        })).unwrap(),
        ResponseItem::FunctionCall {
            id:None, name:"lookup".to_string(), namespace:None,
            arguments:"{}".to_string(), call_id:"call-1".to_string(),
        },
    ]
}

fn tool_output() -> ResponseItem {
    ResponseItem::FunctionCallOutput {
        call_id:"call-1".to_string(),
        output:FunctionCallOutputPayload::from_text("already executed once".to_string()),
    }
}

#[tokio::test]
async fn ark_cache_real_http_serialization_reasoning_tools_and_cross_turn() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().extend([
        Reply::Completed("r1", output()),
        Reply::Completed("r2", vec![message("assistant", "answer")]),
        Reply::Completed("r3", vec![]),
    ]);
    let client = client(&state);
    let mut session = client.new_session();
    let mut prompt = prompt();
    let items = consume(&mut session, &prompt).await.unwrap();
    assert_eq!(items, output());
    session.ark_response.as_mut().unwrap().expires_at -= 120;
    prompt.input.extend(items);
    prompt.input.push(tool_output());
    let items = consume(&mut session, &prompt).await.unwrap();
    let earliest = session.ark_response.as_ref().unwrap().expires_at;
    drop(session);
    prompt.input.extend(items);
    prompt.input.push(message("user", "next user turn"));
    let prepared = prepared(&client).await;
    let mut next = client.new_session_with_setup(prepared.setup.unwrap(), prepared.capabilities);
    consume(&mut next, &prompt).await.unwrap();
    assert_eq!(next.ark_response.as_ref().unwrap().expires_at, earliest);
    let requests = state.requests.lock().unwrap();
    let first = &requests[0];
    assert_eq!(first["store"], true);
    assert_eq!(first["caching"], json!({"type":"enabled"}));
    assert!(first.get("instructions").is_none());
    assert_eq!(first["input"][0]["content"][0]["text"], "highest priority");
    assert_eq!(first["input"][1]["role"], "system");
    assert_eq!(first["input"][1]["content"][0]["text"], "existing system");
    assert!(first["expire_at"].as_u64().unwrap() >= earliest);
    assert!(requests[1]["expire_at"].as_u64().unwrap() > earliest);
    assert!(first.get("tools").is_some());
    assert_eq!(requests[1]["previous_response_id"], "r1");
    assert_eq!(requests[1]["input"], json!([tool_output()]));
    assert!(requests[1].get("tools").is_none());
    assert_eq!(requests[2]["previous_response_id"], "r2");
    assert_eq!(requests[2]["input"], json!([message("user", "next user turn")]));
    assert_eq!(first["reasoning"], requests[1]["reasoning"]);
    assert_eq!(first["reasoning"]["effort"], "medium");
    assert!(first.get("thinking").is_none(), "never manufacture disabled thinking");
}

#[tokio::test]
async fn ark_cache_changed_prefix_window_model_and_expiry_rebuild_full_history() {
    for changed in ["expiry", "window", "instructions", "model", "compact"] {
        let state = Arc::new(Recording::default());
        state.replies.lock().unwrap().extend([
            Reply::Completed("before", output()), Reply::Completed("fresh", vec![]),
        ]);
        let client = client(&state);
        let mut session = client.new_session();
        let mut prompt = prompt();
        let items = consume(&mut session, &prompt).await.unwrap();
        // Every case starts with the exact successful reasoning/tool prefix
        // and a nonempty new delta. Change only the named invalidation cause.
        prompt.input.extend(items);
        prompt.input.push(tool_output());
        let mut next_model = model();
        match changed {
            "expiry" => session.ark_response.as_mut().unwrap().expires_at = 0,
            "window" => client.advance_window_generation(),
            "instructions" => prompt.base_instructions.text = "changed instructions".to_string(),
            "model" => next_model.slug = "ep-other-model".to_string(),
            "compact" => prompt.input = vec![message("user", "compacted history")],
            _ => unreachable!(),
        }
        session.replace_prepared_request(prepared(&client).await);
        let mut stream = open_with_model(&mut session, &prompt, &next_model).await.unwrap();
        while let Some(event) = stream.next().await { event.unwrap(); }
        let requests = state.requests.lock().unwrap();
        assert!(requests[1].get("previous_response_id").is_none(), "{changed}");
        assert_eq!(requests[1]["input"][0]["role"], "system");
    }
}

#[tokio::test]
async fn ark_cache_unconsumed_completion_and_partial_stream_do_not_advance() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().extend([
        Reply::Completed("not-consumed", output()),
        Reply::Partial(output()),
        Reply::Completed("fresh", vec![]),
    ]);
    let client = client(&state);
    let mut session = client.new_session();
    let mut prompt = prompt();
    let stream = open(&mut session, &prompt).await.unwrap();
    // The real mapper must have queued all OutputItemDone + Completed before
    // cancellation. Do not poll even one of those caller events.
    tokio::time::timeout(Duration::from_secs(2), async {
        while !stream.rx_event.is_closed() {
            tokio::task::yield_now().await;
        }
    }).await.expect("mapper must enqueue Completed before the cancellation");
    // The HTTP adapter also emits response metadata. Closed sender proves the
    // mapper returned after enqueueing Completed for this completed fixture.
    assert!(stream.rx_event.len() >= output().len() + 1);
    drop(stream);
    // Even an artificially matching canonical prefix cannot replace receipt.
    prompt.input.extend(output());
    prompt.input.push(tool_output());
    assert!(consume(&mut session, &prompt).await.is_err());
    consume(&mut session, &prompt).await.unwrap();
    assert!(state.requests.lock().unwrap().iter().all(|request|
        request.get("previous_response_id").is_none()
    ));
}

#[tokio::test]
async fn ark_cache_unknown_rejections_auth_quota_and_429_are_not_automatically_replayed() {
    // A bare 429 is now owned by the transport retry layer (unlimited retries),
    // so it never reaches the ark-cache layer to be replayed. These cases cover
    // the terminal statuses that do surface to ark-cache unchanged.
    for status in [
        http::StatusCode::BAD_REQUEST, http::StatusCode::NOT_FOUND,
        http::StatusCode::UNAUTHORIZED, http::StatusCode::FORBIDDEN,
    ] {
        for chained in [false, true] {
            let state = Arc::new(Recording::default());
            if chained {
                state.replies.lock().unwrap().push_back(Reply::Completed("before", output()));
            }
            state.replies.lock().unwrap().push_back(Reply::Rejected(status));
            let client = client(&state);
            let mut session = client.new_session();
            let mut prompt = prompt();
            if chained {
                let items = consume(&mut session, &prompt).await.unwrap();
                prompt.input.extend(items);
                prompt.input.push(tool_output());
            }
            assert!(consume(&mut session, &prompt).await.is_err());
            let requests = state.requests.lock().unwrap();
            assert_eq!(requests.len(), if chained { 2 } else { 1 });
            if chained {
                assert_eq!(requests[1]["previous_response_id"], "before");
            }
            assert!(session.ark_response.is_none());
        }
    }
}

#[test]
fn ark_cache_trust_boundary_and_non_ark_wire_bytes() {
    for url in [
        "http://ark-cn-beijing.bytedance.net/api/v3",
        "https://ark-cn-beijing.bytedance.net.evil/api/v3",
        "https://user@ark-cn-beijing.bytedance.net/api/v3",
        "https://ark-cn-beijing.bytedance.net:8443/api/v3",
        "https://ark.cn-beijing.volces.com/api/v3",
        "https://ark-cn-beijing.bytedance.net/api/v3-extra",
    ] {
        let provider = api::model_provider_info_to_api_provider(&provider(url), None);
        assert!(!trusted_ark_http(&provider), "{url}");
    }
    let state = Arc::new(Recording::default());
    let client = client(&state);
    for url in ["https://api.openai.com/v1", "https://aidp.bytedance.net/api/modelhub/online/v2/crawl", "https://x.openai.azure.com/openai"] {
        let provider = api::model_provider_info_to_api_provider(&provider(url), None);
        let raw = client.build_responses_request(
            &provider, &prompt(), None, &model(), Some(ReasoningEffortConfig::Medium),
            ReasoningSummaryConfig::None, None,
        ).unwrap();
        let expected = serde_json::to_vec(&serde_json::to_value(&raw).unwrap()).unwrap();
        let finalized = FinalizedResponsesApiRequest::finalize(raw);
        assert_eq!(serde_json::to_vec(&finalized).unwrap(), expected);
        assert!(!trusted_ark_http(&provider));
    }
}

#[tokio::test]
async fn ark_cache_json_schema_and_full_history_use_unchanged_requests() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().push_back(Reply::Completed("schema", vec![]));
    let client = client(&state);
    let mut session = client.new_session();
    let mut prompt = prompt();
    prompt.output_schema = Some(json!({"type":"object","properties":{}}));
    consume(&mut session, &prompt).await.unwrap();
    let requests = state.requests.lock().unwrap();
    assert!(requests[0].get("caching").is_none());
    assert_eq!(requests[0]["store"], false);
    assert_eq!(requests[0]["instructions"], "highest priority");
    drop(requests);
    let provider = api::model_provider_info_to_api_provider(
        &provider("https://ark-cn-beijing.bytedance.net/api/v3"), None,
    );
    let raw = client.build_responses_request(
        &provider, &prompt, None, &model(), None, ReasoningSummaryConfig::None, None,
    ).unwrap();
    assert!(FinalizedResponsesApiRequest::finalize(raw.clone())
        .with_ark_session_cache(None, 0, 1_000).is_none());
    let full = FinalizedResponsesApiRequest::finalize_with_provider_capabilities(
        raw, ProviderCapabilities { requires_full_history:true, ..Default::default() },
    );
    assert!(full.with_ark_session_cache(None, 0, 1_000).is_none());
}

#[tokio::test]
async fn ark_cache_empty_concurrent_session_drop_does_not_erase_completed_hint() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().extend([
        Reply::Completed("before", output()), Reply::Completed("after", vec![]),
    ]);
    let client = client(&state);
    let idle = client.new_session();
    let mut active = client.new_session();
    let mut prompt = prompt();
    let items = consume(&mut active, &prompt).await.unwrap();
    drop(active);
    drop(idle);
    prompt.input.extend(items);
    prompt.input.push(tool_output());
    consume(&mut client.new_session(), &prompt).await.unwrap();
    assert_eq!(state.requests.lock().unwrap()[1]["previous_response_id"], "before");
}

#[tokio::test]
async fn ark_cache_provider_switch_retains_non_ark_real_http_wire() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().extend([
        Reply::Completed("ark", output()), Reply::Completed("other", vec![]),
    ]);
    let client = client(&state);
    let mut prompt = prompt();
    let mut ark = client.new_session();
    let items = consume(&mut ark, &prompt).await.unwrap();
    prompt.input.extend(items);
    drop(ark);
    prompt.input.push(tool_output());
    let other_provider = provider("https://example.test/v1");
    let mut other = client.new_session_for_provider(None, other_provider.clone());
    consume(&mut other, &prompt).await.unwrap();
    let api_provider = api::model_provider_info_to_api_provider(&other_provider, None);
    let tools = [json!({"type":"function","name":"lookup","parameters":{"type":"object"}})];
    let expected = other.client.build_responses_request(
        &api_provider, &prompt, Some(&tools), &model(),
        Some(ReasoningEffortConfig::Medium), ReasoningSummaryConfig::None, None,
    ).unwrap();
    let expected = FinalizedResponsesApiRequest::finalize(expected);
    assert_eq!(
        serde_json::to_vec(&state.requests.lock().unwrap()[1]).unwrap(),
        serde_json::to_vec(&expected).unwrap(),
    );
}

fn missing_predecessor(id: &str) -> Value {
    json!({"error":{
        "code":"InvalidParameter", "type":"BadRequest", "param":"",
        "message":json!({"error":{
            "code":"not_found", "type":"not_found", "param":null,
            "message":format!("previous_response_id '{id}' not found")
        }}).to_string()
    }})
}

#[tokio::test]
async fn ark_cache_missing_predecessor_rebuilds_canonical_once_and_chains_new_turn() {
    let state = Arc::new(Recording::default());
    state.replies.lock().unwrap().extend([
        Reply::Completed("before", output()),
        Reply::RejectedBody(http::StatusCode::BAD_REQUEST, missing_predecessor("before")),
        Reply::Completed("rebuilt", vec![message("assistant", "recovered")]),
        Reply::Completed("next", vec![]),
    ]);
    let client = client(&state);
    let mut session = client.new_session();
    let mut prompt = prompt();
    prompt.input.extend(consume(&mut session, &prompt).await.unwrap());
    prompt.input.push(tool_output());
    let recovered = consume(&mut session, &prompt).await.unwrap();
    assert_eq!(recovered, vec![message("assistant", "recovered")]);
    drop(session);
    prompt.input.extend(recovered);
    prompt.input.push(message("user", "next turn"));
    consume(&mut client.new_session(), &prompt).await.unwrap();
    let requests = state.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[1]["previous_response_id"], "before");
    assert_eq!(requests[1]["input"], json!([tool_output()]));
    let rebuilt = &requests[2];
    assert!(rebuilt.get("previous_response_id").is_none());
    assert_eq!(rebuilt["input"][0]["content"][0]["text"], "highest priority");
    let mut expected = prompt.input[..prompt.input.len() - 2].to_vec();
    expected.insert(0, message("system", "highest priority"));
    assert_eq!(rebuilt["input"], json!(expected));
    assert_eq!(rebuilt["tools"], requests[0]["tools"]);
    assert_eq!(rebuilt["reasoning"], requests[0]["reasoning"]);
    assert_eq!(rebuilt["reasoning"]["effort"], "medium");
    assert!(rebuilt.get("thinking").is_none());
    assert_eq!(rebuilt["caching"], json!({"type":"enabled"}));
    assert_eq!(rebuilt["store"], true);
    assert_eq!(requests[3]["previous_response_id"], "rebuilt");
    assert_eq!(requests[3]["input"], json!([message("user", "next turn")]));
}

#[tokio::test]
async fn ark_cache_missing_predecessor_rejects_unproven_envelopes_and_statuses() {
    let valid = missing_predecessor("before");
    let mut cases = vec![
        (http::StatusCode::BAD_REQUEST, missing_predecessor("different")),
        (http::StatusCode::NOT_FOUND, valid.clone()),
        (http::StatusCode::UNAUTHORIZED, valid.clone()),
        (http::StatusCode::FORBIDDEN, valid.clone()),
    ];
    for (field, value) in [
        ("code", json!("QuotaExceeded")), ("type", json!("Other")),
        ("param", json!(null)), ("message", json!("not valid JSON")),
        ("message", json!(json!({"error":{"code":"not_found","type":"not_found",
            "param":null,"message":"model not found"}}).to_string())),
        ("message", json!(json!({"error":{"code":"other","type":"not_found",
            "param":null,"message":"previous_response_id 'before' not found"}}).to_string())),
        ("message", json!(json!({"error":{"code":"not_found","type":"other",
            "param":null,"message":"previous_response_id 'before' not found"}}).to_string())),
        ("message", json!(json!({"error":{"code":"not_found","type":"not_found",
            "message":"previous_response_id 'before' not found"}}).to_string())),
        ("message", json!(json!({"error":{"code":"not_found","type":"not_found",
            "param":null,"message":"previous_response_id 'before' not found extra"}}).to_string())),
    ] {
        let mut body = valid.clone();
        body["error"][field] = value;
        cases.push((http::StatusCode::BAD_REQUEST, body));
    }
    for (status, body) in cases {
        let state = Arc::new(Recording::default());
        state.replies.lock().unwrap().extend([
            Reply::Completed("before", output()), Reply::RejectedBody(status, body),
        ]);
        let client = client(&state);
        let mut session = client.new_session();
        let mut prompt = prompt();
        prompt.input.extend(consume(&mut session, &prompt).await.unwrap());
        prompt.input.push(tool_output());
        assert!(consume(&mut session, &prompt).await.is_err());
        assert!(session.ark_response.is_none());
        assert_eq!(state.requests.lock().unwrap().len(), 2);
    }
}

#[tokio::test]
async fn ark_cache_missing_predecessor_without_previous_or_after_output_never_replays() {
    for case in ["no_previous", "sse_before_output", "sse_after_output", "partial"] {
        let streamed = case != "no_previous";
        let expected_items = if case == "sse_before_output" { vec![] } else { output() };
        let state = Arc::new(Recording::default());
        state.replies.lock().unwrap().extend(if streamed {
            vec![Reply::Completed("before", output()),
                if case == "partial" {
                    Reply::Partial(expected_items.clone())
                } else {
                    Reply::StreamError(expected_items.clone(), missing_predecessor("before")["error"].clone())
                }]
        } else {
            vec![Reply::RejectedBody(http::StatusCode::BAD_REQUEST, missing_predecessor("before"))]
        });
        let client = client(&state);
        let mut session = client.new_session();
        let mut prompt = prompt();
        if streamed {
            prompt.input.extend(consume(&mut session, &prompt).await.unwrap());
            prompt.input.push(tool_output());
            let mut stream = open(&mut session, &prompt).await.unwrap();
            let mut items = vec![];
            let mut failed = false;
            while let Some(event) = stream.next().await {
                match event {
                    Ok(ResponseEvent::OutputItemDone(item)) => items.push(item),
                    Err(_) => { failed = true; break; }
                    _ => {}
                }
            }
            assert_eq!(items, expected_items);
            assert!(failed);
        } else {
            assert!(consume(&mut session, &prompt).await.is_err());
        }
        assert_eq!(state.requests.lock().unwrap().len(), if streamed { 2 } else { 1 });
    }
}

#[tokio::test]
async fn ark_cache_missing_predecessor_second_failure_is_returned_without_replay() {
    // 429 is now retried indefinitely by the transport layer, so only terminal
    // statuses surface to the ark-cache layer to prove it does not replay twice.
    for status in [http::StatusCode::BAD_REQUEST, http::StatusCode::UNAUTHORIZED] {
        let state = Arc::new(Recording::default());
        state.replies.lock().unwrap().extend([
            Reply::Completed("before", output()),
            Reply::RejectedBody(http::StatusCode::BAD_REQUEST, missing_predecessor("before")),
            Reply::RejectedBody(status, missing_predecessor("before")),
        ]);
        let client = client(&state);
        let mut session = client.new_session();
        let mut prompt = prompt();
        prompt.input.extend(consume(&mut session, &prompt).await.unwrap());
        prompt.input.push(tool_output());
        let error = consume(&mut session, &prompt).await.unwrap_err();
        let expected = map_api_error(ApiError::Transport(TransportError::Http {
            status, url: None, headers: None,
            body: Some(missing_predecessor("before").to_string()),
        }));
        assert_eq!(error.to_string(), expected.to_string());
        assert!(session.ark_response.is_none());
        let requests = state.requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests[2].get("previous_response_id").is_none());
    }
}
