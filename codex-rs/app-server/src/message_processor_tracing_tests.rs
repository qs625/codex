use super::ConnectionSessionState;
use super::MessageProcessor;
use super::MessageProcessorArgs;
use crate::analytics_utils::analytics_events_client_from_config;
use crate::config_manager::ConfigManager;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::OutgoingMessageSender;
use crate::transport::AppServerTransport;
use anyhow::Result;
use app_server_protocol::ClientInfo;
use app_server_protocol::ClientRequest;
use app_server_protocol::InitializeCapabilities;
use app_server_protocol::InitializeParams;
use app_server_protocol::InitializeResponse;
use app_server_protocol::JSONRPCRequest;
use app_server_protocol::RequestId;
use app_server_protocol::FuzzyFileSearchSessionStartParams;
use app_server_protocol::FsWatchParams;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadUnsubscribeParams;
use app_server_protocol::ThreadUnsubscribeResponse;
use app_server_protocol::ThreadUnsubscribeStatus;
use app_server_protocol::{ThreadReadParams, ThreadReadResponse};
use app_server_protocol::ThreadInputParams;
use app_server_protocol::ThreadInputResponse;
use app_server_protocol::UserInput;
use app_test_support::create_mock_responses_server_repeating_assistant;
use app_test_support::create_fake_rollout_with_text_elements;
use app_test_support::write_mock_responses_config_toml;
use analytics::AppServerRpcTransport;
use arg0::Arg0DispatchPaths;
use config_service::LoaderOverrides;
use config_service::NoopThreadConfigLoader;
use config_service::CloudRequirementsLoader;
use exec_server::EnvironmentManager;
use feedback::Feedback;
use login::AuthManager;
use opentelemetry::global;
use opentelemetry::trace::SpanId;
use opentelemetry::trace::SpanKind;
use opentelemetry::trace::TraceId;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::InMemorySpanExporter;
use opentelemetry_sdk::trace::SdkTracerProvider;
use opentelemetry_sdk::trace::SpanData;
use pretty_assertions::assert_eq;
use protocol::protocol::SessionSource;
use protocol::protocol::W3cTraceContext;
use serial_test::serial;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::sync::OnceLock;
use tempfile::TempDir;
use thread_service::config::Config;
use tokio::sync::mpsc;
use tracing_subscriber::layer::SubscriberExt;
use utils_absolute_path::AbsolutePathBuf;
use wiremock::MockServer;

const TEST_CONNECTION_ID: ConnectionId = ConnectionId(7);
const TRACING_TEST_MESSAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const THREAD_STORE_ERROR_TEST_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(15);

struct TestTracing {
    exporter: InMemorySpanExporter,
    provider: SdkTracerProvider,
}

/// Collects a tracing event's fields as raw strings for assertions.
#[derive(Default)]
struct EventFields(BTreeMap<String, String>);

impl tracing::field::Visit for EventFields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().into(), format!("{value:?}"));
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }
}

struct TurnAckCapture;

static TURN_ACK_EVENTS: std::sync::Mutex<Vec<BTreeMap<String, String>>> =
    std::sync::Mutex::new(Vec::new());
static THREAD_READ_EVENTS: std::sync::Mutex<Vec<BTreeMap<String, String>>> =
    std::sync::Mutex::new(Vec::new());
static THREAD_REQUEST_EVENTS: std::sync::Mutex<Vec<BTreeMap<String, String>>> =
    std::sync::Mutex::new(Vec::new());
/// `codex.startup_phase` events, keyed by their raw fields.
///
/// The startup prewarm is a background task with no parent span, so the
/// OpenTelemetry layer drops it. Capturing the raw event is the only way a
/// routing-level test can observe that a prewarm actually ran.
static STARTUP_PHASE_EVENTS: std::sync::Mutex<Vec<BTreeMap<String, String>>> =
    std::sync::Mutex::new(Vec::new());

fn clear_startup_phase_events() {
    STARTUP_PHASE_EVENTS.lock().unwrap().clear();
}

/// Drop every event captured by the process-global `TurnAckCapture` layer.
///
/// The layer writes into four process-wide buffers, so an event emitted by any
/// test in this binary lands in the same vectors. Most tests in this module are
/// serialized against each other via `#[serial(app_server_tracing)]`, but other
/// modules' tests are not (and `restart_emitter_…` in this module is not
/// serialized either), so their `app_server.performance` events would otherwise
/// be visible here. Clearing when the harness is built scopes each test to the
/// events it produced itself.
///
/// This is cross-module test isolation, not a fix for the run-config repair
/// flake: clearing these buffers alone does not stop that race, which is fixed
/// by waiting for the seed turn to complete before pinning the fixture.
fn clear_captured_events() {
    TURN_ACK_EVENTS.lock().unwrap().clear();
    THREAD_READ_EVENTS.lock().unwrap().clear();
    THREAD_REQUEST_EVENTS.lock().unwrap().clear();
    clear_startup_phase_events();
}

fn startup_phases_for(conversation_id: &str, phase: &str) -> usize {
    STARTUP_PHASE_EVENTS
        .lock()
        .unwrap()
        .iter()
        .filter(|fields| {
            fields.get("conversation.id").map(String::as_str) == Some(conversation_id)
                && fields.get("startup.phase").map(String::as_str) == Some(phase)
        })
        .count()
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for TurnAckCapture {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let target = event.metadata().target();
        if target == "codex_otel.trace_safe" {
            if event.metadata().level() != &tracing::Level::INFO {
                return;
            }
            let mut fields = EventFields::default();
            event.record(&mut fields);
            if fields.0.get("event.name").map(String::as_str) == Some("codex.startup_phase") {
                STARTUP_PHASE_EVENTS.lock().unwrap().push(fields.0);
            }
            return;
        }
        if target != "app_server.performance" {
            return;
        }
        let mut fields = EventFields::default();
        event.record(&mut fields);
        let event_name = fields.0.get("event").cloned();
        if event_name.as_deref() == Some("thread_input_completed") {
            if event.is_root() {
                TURN_ACK_EVENTS.lock().unwrap().push(fields.0);
            }
        } else if event_name.as_deref() == Some("thread_read_completed") {
            let mut fields = fields.0;
            fields.insert(
                "level".to_string(),
                event.metadata().level().to_string(),
            );
            THREAD_READ_EVENTS.lock().unwrap().push(fields);
        } else if event_name.as_deref() == Some("thread_request_completed") {
            let mut fields = fields.0;
            fields.insert(
                "level".to_string(),
                event.metadata().level().to_string(),
            );
            THREAD_REQUEST_EVENTS.lock().unwrap().push(fields);
        }
    }
}

struct RemoteTrace {
    trace_id: TraceId,
    parent_span_id: SpanId,
    context: W3cTraceContext,
}

impl RemoteTrace {
    fn new(trace_id: &str, parent_span_id: &str) -> Self {
        let trace_id = TraceId::from_hex(trace_id).expect("trace id");
        let parent_span_id = SpanId::from_hex(parent_span_id).expect("parent span id");
        let context = W3cTraceContext {
            traceparent: Some(format!("00-{trace_id}-{parent_span_id}-01")),
            tracestate: Some("vendor=value".to_string()),
        };

        Self {
            trace_id,
            parent_span_id,
            context,
        }
    }
}

fn init_test_tracing() -> &'static TestTracing {
    static TEST_TRACING: OnceLock<TestTracing> = OnceLock::new();
    TEST_TRACING.get_or_init(|| {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(exporter.clone())
            .build();
        let tracer = provider.tracer("codex-app-server-message-processor-tests");
        global::set_text_map_propagator(TraceContextPropagator::new());
        let subscriber =
            tracing_subscriber::registry()
                .with(tracing_opentelemetry::layer().with_tracer(tracer))
                .with(TurnAckCapture);
        tracing::subscriber::set_global_default(subscriber)
            .expect("global tracing subscriber should only be installed once");
        TestTracing { exporter, provider }
    })
}

fn request_from_client_request(request: ClientRequest) -> JSONRPCRequest {
    serde_json::from_value(serde_json::to_value(request).expect("serialize client request"))
        .expect("client request should convert to JSON-RPC")
}

struct TracingHarness {
    _server: MockServer,
    _codex_home: TempDir,
    processor: Arc<MessageProcessor>,
    outgoing_rx: mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
    session: Arc<ConnectionSessionState>,
    tracing: &'static TestTracing,
}

impl TracingHarness {
    async fn new() -> Result<Self> {
        let server = create_mock_responses_server_repeating_assistant("Done").await;
        let codex_home = TempDir::new()?;
        let config = Arc::new(build_test_config(codex_home.path(), &server.uri()).await?);
        let (processor, outgoing_rx) = build_test_processor(config).await;
        Self::finish_new(server, codex_home, processor, outgoing_rx).await
    }

    async fn new_with_state_db() -> Result<(Self, rollout::StateDbHandle)> {
        let server = create_mock_responses_server_repeating_assistant("Done").await;
        let codex_home = TempDir::new()?;
        let config = Arc::new(build_test_config(codex_home.path(), &server.uri()).await?);
        let db = state::StateRuntime::init(
            codex_home.path().to_path_buf(),
            "mock_provider".into(),
        )
        .await?;
        let (processor, outgoing_rx) =
            build_test_processor_with_state_db(config, Some(db.clone())).await;
        let harness =
            Self::finish_new(server, codex_home, processor, outgoing_rx).await?;
        Ok((harness, db))
    }

    async fn finish_new(
        server: MockServer,
        codex_home: TempDir,
        processor: Arc<MessageProcessor>,
        outgoing_rx: mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
    ) -> Result<Self> {
        let tracing = init_test_tracing();
        tracing.exporter.reset();
        clear_captured_events();
        tracing::callsite::rebuild_interest_cache();
        let mut harness = Self {
            _server: server,
            _codex_home: codex_home,
            processor,
            outgoing_rx,
            session: Arc::new(ConnectionSessionState::new()),
            tracing,
        };

        let _: InitializeResponse = harness
            .request(
                ClientRequest::Initialize {
                    request_id: RequestId::Integer(1),
                    params: InitializeParams {
                        client_info: ClientInfo {
                            name: "codex-app-server-tests".to_string(),
                            title: None,
                            version: "0.1.0".to_string(),
                        },
                        capabilities: Some(InitializeCapabilities {
                            experimental_api: true,
                            ..Default::default()
                        }),
                    },
                },
                /*trace*/ None,
            )
            .await;
        assert!(harness.session.initialized());
        harness.processor.connection_initialized(TEST_CONNECTION_ID, false, false).await;

        Ok(harness)
    }

    fn reset_tracing(&self) {
        self.tracing.exporter.reset();
        clear_captured_events();
    }

    async fn shutdown(self) {
        self.processor.thread_processor.shutdown_threads().await;
        self.processor.thread_processor.drain_background_tasks().await;
    }

    async fn request<T>(&mut self, request: ClientRequest, trace: Option<W3cTraceContext>) -> T
    where
        T: serde::de::DeserializeOwned,
    {
        let request_id = match request.id() {
            RequestId::Integer(request_id) => *request_id,
            request_id => panic!("expected integer request id in test harness, got {request_id:?}"),
        };
        let mut request = request_from_client_request(request);
        request.trace = trace;

        self.processor
            .process_request(
                TEST_CONNECTION_ID,
                request,
                &AppServerTransport::Stdio,
                Arc::clone(&self.session),
            )
            .await;
        read_response(&mut self.outgoing_rx, request_id).await
    }

    async fn start_thread(
        &mut self,
        request_id: i64,
        trace: Option<W3cTraceContext>,
    ) -> ThreadStartResponse {
        let response = self
            .request(
                ClientRequest::ThreadStart {
                    request_id: RequestId::Integer(request_id),
                    params: ThreadStartParams {
                        ephemeral: Some(false),
                        ..ThreadStartParams::default()
                    },
                },
                trace,
            )
            .await;
        read_thread_started_notification(&mut self.outgoing_rx).await;
        response
    }
}

/// A loaded thread whose stored run config was superseded by a later turn must
/// repair its durable projection in place instead of declining into a full
/// restore.
///
/// The fixture is the steady state the previous defect produced: `model`
/// already reflects the newest `turn_context`, while `run_config` still holds
/// the older explicit set. Reconciling from the run config alone would rewrite
/// `model` back to that stale value, so the projection would never converge.
/// The projection now repairs the stored run config in place through the
/// store's column-only patch mode, leaving the newer live model intact.
#[test]
#[serial(app_server_tracing)]
fn turn_start_projected_path_repairs_superseded_run_config_in_place() -> Result<()> {
    run_current_thread_test_with_stack(
        "turn_start_projected_path_repairs_superseded_run_config_in_place",
        async move {
            let (mut harness, db) = TracingHarness::new_with_state_db().await?;
            let started = harness
                .start_thread(/*request_id*/ 53_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            // Explicit set, then a turn on a different model. The turn's
            // `turn_context` becomes the newest model fact and leaves the run
            // config stale.
            let stale_run_config = protocol::protocol::ThreadRunConfig {
                model: "superseded-model".to_string(),
                model_provider: "mock_provider".to_string(),
                reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                service_tier: None,
            };
            let _: app_server_protocol::ThreadRunConfigSetResponse = harness
                .request(
                    ClientRequest::ThreadRunConfigSet {
                        request_id: RequestId::Integer(53_001),
                        params: app_server_protocol::ThreadRunConfigSetParams {
                            thread_id: thread_id.clone(),
                            run_config: stale_run_config.clone(),
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            let seed_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(53_002),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            model: Some("live-model".to_string()),
                            input: vec![UserInput::Text {
                                text: "seed turn".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;

            // Let the seed turn finish before pinning the fixture. Its metadata
            // sync flushes `run_config` from the rollout asynchronously, so a
            // sync still in flight would overwrite the stale fixture below and
            // mask the repair under test. Waiting for `TurnCompleted` is enough
            // because the turn task flushes the rollout (and thus the pending
            // metadata patch) before it emits `TurnComplete`; if that ordering
            // ever flips, this race comes back.
            wait_for_turn_completed(&mut harness.outgoing_rx, &thread_id, &seed_turn.turn.expect("turn").id).await;
            let mut metadata = db
                .get_thread(thread_uuid)
                .await?
                .expect("thread metadata should exist");
            metadata.model = Some("live-model".to_string());
            metadata.model_provider = "mock_provider".to_string();
            metadata.reasoning_effort = Some(protocol::openai_models::ReasoningEffort::LOW);
            metadata.run_config = Some(stale_run_config.clone());
            db.upsert_thread(&metadata).await?;

            // Capture the ack of exactly one turn/start.
            Arc::get_mut(&mut harness.processor)
                .expect("test harness owns processor")
                .turn_ack_test_budget = Some(crate::message_processor::TurnAckBudget::for_test(1));
            TURN_ACK_EVENTS.lock().unwrap().clear();
            let turn_start_response: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(53_003),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "after superseded run config".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;

            let ack = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, async {
                loop {
                    if let Some(ack) = TURN_ACK_EVENTS.lock().unwrap().pop() {
                        break ack;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("turn/start ack should be emitted");
            // `loaded_projected` is the in-place repair; `loaded_full` and
            // `cold_full` are the full-rollout paths this change removes.
            assert_eq!(
                ack["turn_path"], "loaded_projected",
                "a superseded run config must not decline into a full restore"
            );
            assert_eq!(ack["handler_failed"], "false");
            assert_eq!(
                ack["thread_id"], thread_id,
                "the ack must carry the request thread id so it pairs with first-text markers"
            );
            let accepted_turn_id = turn_start_response.turn.expect("turn").id;
            assert_eq!(
                ack["turn_id"], accepted_turn_id,
                "the ack must carry the accepted turn id"
            );

            // The repair is already visible, but the turn's own metadata sync
            // runs in the background. Let it settle so the durable assertions
            // below observe a stable state instead of a mid-turn snapshot.
            wait_for_turn_completed(
                &mut harness.outgoing_rx,
                &thread_id,
                &accepted_turn_id,
            )
            .await;
            let repaired = db
                .get_thread(thread_uuid)
                .await?
                .expect("thread metadata should remain durable");
            assert_eq!(
                repaired.model.as_deref(),
                Some("live-model"),
                "the live thread's model must win over the superseded run config"
            );
            assert_eq!(
                repaired.run_config.as_ref().map(|run_config| {
                    (
                        run_config.model.as_str(),
                        run_config.model_provider.as_str(),
                        run_config.reasoning_effort.clone(),
                    )
                }),
                Some((
                    "live-model",
                    "mock_provider",
                    Some(protocol::openai_models::ReasoningEffort::LOW)
                )),
                "the stored run config must be repaired to the reconciled projection"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

/// A projected read of a loaded thread repairs a stale stored run config to
/// agree with the live model facts, without rewriting the model columns.
///
/// The cold path deliberately leaves a superseded run config untouched (it
/// cannot tell which fact is newer), so a repaired `run_config` proves the
/// projected path wrote it through the column-only patch mode.
#[test]
#[serial(app_server_tracing)]
fn thread_read_projected_path_repairs_stale_run_config_column_only() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_projected_path_repairs_stale_run_config_column_only",
        async move {
            let (mut harness, db) = TracingHarness::new_with_state_db().await?;
            let started = harness
                .start_thread(/*request_id*/ 54_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            let stale_run_config = protocol::protocol::ThreadRunConfig {
                model: "superseded-model".to_string(),
                model_provider: "mock_provider".to_string(),
                reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                service_tier: None,
            };
            let _: app_server_protocol::ThreadRunConfigSetResponse = harness
                .request(
                    ClientRequest::ThreadRunConfigSet {
                        request_id: RequestId::Integer(54_001),
                        params: app_server_protocol::ThreadRunConfigSetParams {
                            thread_id: thread_id.clone(),
                            run_config: stale_run_config.clone(),
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            let seed_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(54_002),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            model: Some("live-model".to_string()),
                            input: vec![UserInput::Text {
                                text: "seed turn".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;

            // Let the seed turn finish before pinning the fixture. Its metadata
            // sync flushes `run_config` from the rollout asynchronously, so a
            // sync still in flight would overwrite the stale fixture below and
            // mask the repair under test. Waiting for `TurnCompleted` is enough
            // because the turn task flushes the rollout (and thus the pending
            // metadata patch) before it emits `TurnComplete`; if that ordering
            // ever flips, this race comes back.
            wait_for_turn_completed(&mut harness.outgoing_rx, &thread_id, &seed_turn.turn.expect("turn").id).await;
            let mut metadata = db
                .get_thread(thread_uuid)
                .await?
                .expect("thread metadata should exist");
            metadata.model = Some("live-model".to_string());
            metadata.model_provider = "mock_provider".to_string();
            metadata.run_config = Some(stale_run_config.clone());
            db.upsert_thread(&metadata).await?;

            let response: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(54_003),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: false,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(response.thread.id, thread_id);
            assert_eq!(
                response.run_config.as_ref().map(|run_config| {
                    (
                        run_config.model.as_str(),
                        run_config.model_provider.as_str(),
                        run_config.reasoning_effort.clone(),
                    )
                }),
                Some((
                    "live-model",
                    "mock_provider",
                    Some(protocol::openai_models::ReasoningEffort::LOW)
                )),
                "the repair must be visible in the same thread/read response"
            );

            let repaired = db
                .get_thread(thread_uuid)
                .await?
                .expect("thread metadata should remain durable");
            assert_eq!(
                repaired.model.as_deref(),
                Some("live-model"),
                "the projected read must not rewrite model from the stale run config"
            );
            assert_eq!(repaired.model_provider, "mock_provider");
            let repaired_run_config = repaired
                .run_config
                .as_ref()
                .expect("the stored run config should remain present");
            assert_eq!(repaired_run_config.model, "live-model");
            assert_eq!(repaired_run_config.model_provider, "mock_provider");
            assert_eq!(
                repaired_run_config.reasoning_effort, repaired.reasoning_effort,
                "the repaired run config must follow the reconciled projection"
            );

            // A second read must keep reporting the repaired run config rather
            // than falling back to the older rollout snapshot.
            let second: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(54_004),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: false,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(
                second.run_config.as_ref().map(|run_config| {
                    (
                        run_config.model.as_str(),
                        run_config.model_provider.as_str(),
                        run_config.reasoning_effort.clone(),
                    )
                }),
                Some((
                    "live-model",
                    "mock_provider",
                    Some(protocol::openai_models::ReasoningEffort::LOW)
                )),
                "a converged read must keep reporting the repaired run config"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

/// A live `thread/read` must return the run config the live session holds even
/// when the rollout file has no `thread_run_config_updated` line at all.
///
/// This is the real-handler contract for the state-DB fast path: the projected
/// read returns the persisted run config without scanning the tail, and the
/// same value survives the apply. A subsequent `thread/runConfig/set` must be
/// visible to the next read, and removing the stored config (no run config
/// ever set) must keep returning none.
#[test]
#[serial(app_server_tracing)]
fn thread_read_live_run_config_round_trips_without_rollout_run_config_line() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_live_run_config_round_trips_without_rollout_run_config_line",
        async move {
            let (mut harness, db) = TracingHarness::new_with_state_db().await?;
            let started = harness
                .start_thread(/*request_id*/ 58_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            // No run config was ever set: the read must keep returning none.
            let none: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(58_001),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: false,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(
                none.run_config, None,
                "a thread without a run config must keep returning none"
            );

            let live_config = protocol::protocol::ThreadRunConfig {
                model: "live-only-model".to_string(),
                model_provider: "mock_provider".to_string(),
                reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                service_tier: None,
            };
            let _: app_server_protocol::ThreadRunConfigSetResponse = harness
                .request(
                    ClientRequest::ThreadRunConfigSet {
                        request_id: RequestId::Integer(58_002),
                        params: app_server_protocol::ThreadRunConfigSetParams {
                            thread_id: thread_id.clone(),
                            run_config: live_config.clone(),
                        },
                    },
                    /*trace*/ None,
                )
                .await;

            let first: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(58_003),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: false,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(
                first.run_config.as_ref(),
                Some(&live_config),
                "the live run config must be returned by thread/read"
            );

            let persisted = db
                .get_thread(thread_uuid)
                .await?
                .expect("thread metadata should remain durable");
            assert_eq!(
                persisted.run_config.as_ref(),
                Some(&live_config),
                "the live run config must be persisted in the state DB"
            );

            // A read after the live run config was set must return the same
            // value again (no drift between repeated reads).
            let second: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(58_004),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: false,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(
                second.run_config.as_ref(),
                Some(&live_config),
                "an unchanged live thread must keep returning the same run config"
            );
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// A warm `turn/start` must send the model the live session is running, even
/// when a stale run config (stored column *and* rollout tail) names another.
///
/// This is the end-to-end wiring guard for the branch that resolves the resume
/// model. It goes through the real projected path and asserts `turn_path ==
/// "loaded_projected"`, so it fails if the processor stops reconciling from the
/// live config and starts deriving model facts from the projected history
/// instead — the head-only history cannot see the seed turn's `turn_context`,
/// so a history-based reconcile would fall back to the stale run config this
/// fixture appends past the head.
///
/// It does **not** guard the `include_latest_run_config` flag itself: on this
/// path the model always comes from the live snapshot, so `false` and `true`
/// are behaviourally identical here and only differ in tail-scan cost. The
/// flag's own contract is pinned by the rollout/store tests.
#[test]
#[serial(app_server_tracing)]
fn warm_turn_model_comes_from_live_config_not_the_tail() -> Result<()> {
    run_current_thread_test_with_stack("warm_turn_model_comes_from_live_config_not_the_tail", async move {
        let (mut harness, db) = TracingHarness::new_with_state_db().await?;
        let started = harness.start_thread(/*request_id*/ 55_000, /*trace*/ None).await;
        let thread_id = started.thread.id.clone();
        let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

        // One real turn so the thread is live and idle before the warm turn.
        let _: ThreadInputResponse = harness
            .request(
                ClientRequest::ThreadInput {
                    request_id: RequestId::Integer(55_001),
                    params: ThreadInputParams {
                        thread_id: thread_id.clone(),
                        model: Some("live-model".to_string()),
                        input: vec![UserInput::Text {
                            text: "seed turn".to_string(),
                            text_elements: Vec::new(),
                        }],
                        ..Default::default()
                    },
                },
                /*trace*/ None,
            )
            .await;
        // Wait on monotonic facts instead of a status transition: the seed
        // turn's model request reaching the provider proves it actually ran,
        // and the durable model column proves the seed turn's own metadata
        // sync landed. Both only ever become true, so no polling window can
        // miss the state we are waiting for.
        tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, async {
            loop {
                let seed_requested = harness
                    ._server
                    .received_requests()
                    .await
                    .unwrap_or_default()
                    .iter()
                    .any(|request| {
                        request.url.path().ends_with("/responses")
                            && serde_json::from_slice::<serde_json::Value>(&request.body)
                                .ok()
                                .is_some_and(|body| {
                                    body["input"].to_string().contains("seed turn")
                                })
                    });
                let model = db
                    .get_thread(thread_uuid)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|metadata| metadata.model);
                if seed_requested && model.as_deref() == Some("live-model") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("seed turn should run and sync its model before the warm turn");
        let mut metadata = db
            .get_thread(thread_uuid)
            .await?
            .expect("thread metadata should exist");
        metadata.model = Some("live-model".to_string());
        metadata.model_provider = "mock_provider".to_string();
        metadata.run_config = Some(protocol::protocol::ThreadRunConfig {
            model: "tail-run-config-model".to_string(),
            model_provider: "mock_provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        });
        // Put the same disagreement in the rollout itself, past the head, so a
        // regression that trusts the rollout's run config is observable too —
        // not just one that trusts the stored column.
        {
            use std::io::Write as _;
            let mut rollout = std::fs::OpenOptions::new()
                .append(true)
                .open(&metadata.rollout_path)?;
            writeln!(
                rollout,
                "{}",
                serde_json::json!({
                    "timestamp": "2026-11-20T10:00:00Z",
                    "type": "event_msg",
                    "payload": {"type": "thread_run_config_updated",
                        "runConfig": {
                            "model": "tail-run-config-model",
                            "modelProvider": "mock_provider",
                            "reasoningEffort": null,
                            "serviceTier": null
                        }}
                })
            )?;
        }
        db.upsert_thread(&metadata).await?;

        // Baseline: the seed turn's request(s) already arrived.
        let baseline = harness
            ._server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().ends_with("/responses"))
            .count();

        // Warm turn: the provider must be asked for the live model.
        Arc::get_mut(&mut harness.processor)
            .expect("test harness owns processor")
            .turn_ack_test_budget = Some(crate::message_processor::TurnAckBudget::for_test(1));
        TURN_ACK_EVENTS.lock().unwrap().clear();
        let _: ThreadInputResponse = harness
            .request(
                ClientRequest::ThreadInput {
                    request_id: RequestId::Integer(55_002),
                    params: ThreadInputParams {
                        thread_id: thread_id.clone(),
                        input: vec![UserInput::Text {
                            text: "warm turn".to_string(),
                            text_elements: Vec::new(),
                        }],
                        ..Default::default()
                    },
                },
                /*trace*/ None,
            )
            .await;
        let ack = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, async {
            loop {
                if let Some(ack) = TURN_ACK_EVENTS.lock().unwrap().pop() {
                    break ack;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("warm turn/start ack should be emitted");
        assert_eq!(
            ack["turn_path"], "loaded_projected",
            "the warm turn must take the projected path, otherwise this test proves nothing about it"
        );

        let sent = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, async {
            loop {
                let requests = harness._server.received_requests().await.unwrap_or_default();
                let responses = requests
                    .into_iter()
                    .filter(|request| request.url.path().ends_with("/responses"))
                    .collect::<Vec<_>>();
                // Only a request past the seed turn's baseline can be the warm
                // turn's, and it must actually carry this turn's input: other
                // background model requests (memory, titles) can append to the
                // same list, so counting alone would let this test pass on
                // someone else's request.
                if let Some(warm) = responses.iter().skip(baseline).find(|request| {
                    serde_json::from_slice::<serde_json::Value>(&request.body)
                        .ok()
                        .is_some_and(|body| body["input"].to_string().contains("warm turn"))
                }) {
                    break serde_json::from_slice::<serde_json::Value>(&warm.body)
                        .expect("mock request JSON");
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("warm turn should reach the model provider");
        assert_eq!(
            sent["model"], "live-model",
            "a warm turn must ask for the live model, not the rollout's run config"
        );
        assert_ne!(
            sent["model"], "tail-run-config-model",
            "a stale run config, stored or in the rollout tail, must never decide the model"
        );

        harness.shutdown().await;
        Ok(())
    })
}

#[test]
#[serial(app_server_tracing)]
fn live_caller_flags_survive_read_and_turn_repairs() -> Result<()> {
    run_current_thread_test_with_stack(
        "live_caller_flags_survive_read_and_turn_repairs",
        async move {
            let mut harness = TracingHarness::new().await?;
            let skill_dir = harness._codex_home.path().join("skills/live-repair-fixture");
            std::fs::create_dir_all(&skill_dir)?;
            std::fs::write(skill_dir.join("SKILL.md"),
                "---\nname: live-repair-fixture\ndescription: Unique live repair catalog sentinel.\n---\nFixture instructions.\n")?;
            for (index, enabled) in [false, true].into_iter().enumerate() {
                let base = 40_000 + index as i64 * 10;
                let config = (!enabled).then(|| std::collections::HashMap::from([
                    ("skills.include_instructions".to_string(), serde_json::json!(false)),
                    ("features.tool_search".to_string(), serde_json::json!(false)),
                ]));
                let started: ThreadStartResponse = harness.request(
                    ClientRequest::ThreadStart {
                        request_id: RequestId::Integer(base),
                        params: ThreadStartParams {
                            config, ephemeral: Some(false),
                            ..Default::default()
                        },
                    }, None,
                ).await;
                read_thread_started_notification(&mut harness.outgoing_rx).await;
                let _: ThreadReadResponse = harness.request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(base + 1),
                        params: ThreadReadParams {
                            thread_id: started.thread.id.clone(), include_turns: false,
                        },
                    }, None,
                ).await;
                let _: ThreadInputResponse = harness.request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(base + 2),
                        params: ThreadInputParams {
                            thread_id: started.thread.id,
                            model: Some("live-flags-turn-model".to_string()),
                            input: vec![UserInput::Text {
                                text: "hello".to_string(), text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    }, None,
                ).await;
                let request = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, async {
                    loop {
                        let requests = harness._server.received_requests().await.unwrap_or_default();
                        let responses = requests.into_iter()
                            .filter(|request| request.url.path().ends_with("/responses"))
                            .collect::<Vec<_>>();
                        if responses.len() > index {
                            break serde_json::from_slice::<serde_json::Value>(&responses[index].body)
                                .expect("mock request JSON");
                        }
                        tokio::task::yield_now().await;
                    }
                }).await.expect("local model request should arrive");
                assert_eq!(request["model"], "live-flags-turn-model");
                assert_eq!(request["input"].to_string().contains("live-repair-fixture"), enabled,
                    "caller false survives both repairs; home default still assembles catalog");
            }
            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
fn restart_emitter_serializes_old_projection_before_new_turn() -> Result<()> {
    run_current_thread_test_with_stack("restart-emitter-serialization", async {
    use app_server_protocol::{ThreadLifecycleFinalStatus, ThreadLifecycleStatus};
    use sqlx::Connection;

    let home = TempDir::new()?;
    let config = Arc::new(build_test_config(home.path(), "http://127.0.0.1:1").await?);
    let db = state::StateRuntime::init(home.path().to_path_buf(), "mock_provider".into()).await?;
    let stamp = "2026-01-05T12-00-00";
    let id_string = create_fake_rollout_with_text_elements(
        home.path(), stamp, "2026-01-05T12:00:00Z",
        "restart serialization fixture", Vec::new(), Some("mock_provider"), None,
    )?;
    let id = protocol::ThreadId::from_string(&id_string)?;
    let metadata = state::ThreadMetadataBuilder::new(
        id,
        app_test_support::rollout_path(home.path(), stamp, &id_string),
        chrono::Utc::now(),
        SessionSource::Cli,
    )
    .build("mock_provider");
    db.upsert_thread(&metadata).await?;
    assert!(db.get_thread(id).await?.is_some());
    let (processor, mut outgoing) =
        build_test_processor_with_state_db(config, Some(db.clone())).await;
    let watch = processor.thread_processor.watch_manager_for_tests();
    watch.note_turn_started(&id.to_string()).await;
    watch
        .note_turn_interrupted(
            &id.to_string(),
            ThreadLifecycleFinalStatus::Interrupted,
        )
        .await;
    while outgoing.try_recv().is_ok() {}
    let restart = ThreadLifecycleStatus::Final {
        result: ThreadLifecycleFinalStatus::Interrupted,
    };
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(state::state_db_path(home.path()));
    let mut writer = sqlx::SqliteConnection::connect_with(&options).await?;
    sqlx::query("BEGIN IMMEDIATE").execute(&mut writer).await?;

    let mut old_projection = Box::pin(
        processor
            .thread_processor
            .emit_thread_status_changed_notification_to_connections(
                id,
                Some(protocol::protocol::AgentStatus::Interrupted),
                &[],
            ),
    );
    // The uncontended watch/runtime reads complete synchronously; the DB writer
    // is held above. No notification backpressure exists in this fixture.
    std::future::poll_fn(|cx| {
        assert!(Future::poll(old_projection.as_mut(), cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    let id_string = id.to_string();
    let mut new_turn = Box::pin(watch.note_turn_started(&id_string));
    std::future::poll_fn(|cx| {
        assert!(Future::poll(new_turn.as_mut(), cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    let while_blocked = watch.loaded_status_for_thread(&id_string).await;
    // Release before asserting so a failed regression cannot strand a writer.
    sqlx::query("ROLLBACK").execute(&mut writer).await?;
    assert_eq!(while_blocked, restart);
    old_projection.await;
    new_turn.await;
    let active = ThreadLifecycleStatus::Active {
        active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
    };
    assert_eq!(db.get_thread(id).await?.unwrap().thread_status, Some(active.clone()));
    let (status, last_run): (String, String) =
        sqlx::query_as("SELECT thread_status, last_run_status FROM threads WHERE id = ?")
            .bind(id_string)
            .fetch_one(&mut writer)
            .await?;
    assert_eq!(serde_json::from_str::<ThreadLifecycleStatus>(&status)?, active);
    assert_eq!(last_run, status);
    Ok(())
    })
}

async fn build_test_config(codex_home: &Path, server_uri: &str) -> Result<Config> {
    write_mock_responses_config_toml(
        codex_home,
        server_uri,
        &BTreeMap::new(),
        /*auto_compact_limit*/ 8_192,
        Some(false),
        "mock_provider",
        "compact",
    )?;

    Ok(crate::config_builder()
        .codex_home(codex_home.to_path_buf())
        .build()
        .await?)
}

async fn build_test_processor(
    config: Arc<Config>,
) -> (
    Arc<MessageProcessor>,
    mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
) {
    build_test_processor_with_state_db(config, None).await
}

async fn build_test_processor_with_state_db(
    config: Arc<Config>,
    state_db: Option<rollout::StateDbHandle>,
) -> (
    Arc<MessageProcessor>,
    mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
) {
    let (outgoing_tx, outgoing_rx) = mpsc::channel(16);
    let auth_manager =
        AuthManager::shared_from_config(config.as_ref(), /*enable_codex_api_key_env*/ false).await;
    let config_manager = ConfigManager::new(
        config.codex_home.to_path_buf(),
        Vec::new(),
        LoaderOverrides::default(),
        /*strict_config*/ false,
        CloudRequirementsLoader::default(),
        Arg0DispatchPaths::default(),
        Arc::new(NoopThreadConfigLoader),
    );
    let analytics_events_client =
        analytics_events_client_from_config(Arc::clone(&auth_manager), config.as_ref());
    let outgoing = Arc::new(OutgoingMessageSender::new(
        outgoing_tx,
        analytics_events_client.clone(),
    ));
    let processor = Arc::new(MessageProcessor::new(MessageProcessorArgs {
        outgoing,
        analytics_events_client,
        arg0_paths: Arg0DispatchPaths::default(),
        config,
        config_manager,
        environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
        feedback: Feedback::new(),
        log_db: None,
        state_db,
        config_warnings: Vec::new(),
        session_source: SessionSource::VSCode,
        auth_manager,
        installation_id: "11111111-1111-4111-8111-111111111111".to_string(),
        rpc_transport: AppServerRpcTransport::Stdio,
        remote_control_handle: None,
    }));
    (processor, outgoing_rx)
}

fn run_current_thread_test_with_stack<F>(name: &str, future: F) -> Result<()>
where
    F: Future<Output = Result<()>> + Send + 'static,
{
    const TEST_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;

    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(TEST_STACK_SIZE_BYTES)
        .spawn(move || -> Result<()> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(Box::pin(future))
        })?;

    match handle.join() {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!("{name} thread panicked")),
    }
}

fn span_attr<'a>(span: &'a SpanData, key: &str) -> Option<&'a str> {
    span.attributes
        .iter()
        .find(|kv| kv.key.as_str() == key)
        .and_then(|kv| match &kv.value {
            opentelemetry::Value::String(value) => Some(value.as_str()),
            _ => None,
        })
}

fn find_rpc_span_with_trace<'a>(
    spans: &'a [SpanData],
    kind: SpanKind,
    method: &str,
    trace_id: TraceId,
) -> &'a SpanData {
    spans
        .iter()
        .find(|span| {
            span.span_kind == kind
                && span_attr(span, "rpc.system") == Some("jsonrpc")
                && span_attr(span, "rpc.method") == Some(method)
                && span.span_context.trace_id() == trace_id
        })
        .unwrap_or_else(|| {
            panic!(
                "missing {kind:?} span for rpc.method={method} trace={trace_id}; exported spans:\n{}",
                format_spans(spans)
            )
        })
}

fn find_span_with_trace<'a, F>(
    spans: &'a [SpanData],
    trace_id: TraceId,
    description: &str,
    predicate: F,
) -> &'a SpanData
where
    F: Fn(&SpanData) -> bool,
{
    spans
        .iter()
        .find(|span| span.span_context.trace_id() == trace_id && predicate(span))
        .unwrap_or_else(|| {
            panic!(
                "missing span matching {description} for trace={trace_id}; exported spans:\n{}",
                format_spans(spans)
            )
        })
}

fn format_spans(spans: &[SpanData]) -> String {
    spans
        .iter()
        .map(|span| {
            let rpc_method = span_attr(span, "rpc.method").unwrap_or("-");
            format!(
                "name={} span_id={} kind={:?} parent={} trace={} rpc.method={}",
                span.name,
                span.span_context.span_id(),
                span.span_kind,
                span.parent_span_id,
                span.span_context.trace_id(),
                rpc_method
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn span_depth_from_ancestor(
    spans: &[SpanData],
    child: &SpanData,
    ancestor: &SpanData,
) -> Option<usize> {
    let ancestor_span_id = ancestor.span_context.span_id();
    let mut parent_span_id = child.parent_span_id;
    let mut depth = 1;
    while parent_span_id != SpanId::INVALID {
        if parent_span_id == ancestor_span_id {
            return Some(depth);
        }
        let Some(parent_span) = spans
            .iter()
            .find(|span| span.span_context.span_id() == parent_span_id)
        else {
            break;
        };
        parent_span_id = parent_span.parent_span_id;
        depth += 1;
    }

    None
}

fn assert_span_descends_from(spans: &[SpanData], child: &SpanData, ancestor: &SpanData) {
    if span_depth_from_ancestor(spans, child, ancestor).is_some() {
        return;
    }

    panic!(
        "span {} does not descend from {}; exported spans:\n{}",
        child.name,
        ancestor.name,
        format_spans(spans)
    );
}

fn assert_has_internal_descendant_at_min_depth(
    spans: &[SpanData],
    ancestor: &SpanData,
    min_depth: usize,
) {
    if spans.iter().any(|span| {
        span.span_kind == SpanKind::Internal
            && span.span_context.trace_id() == ancestor.span_context.trace_id()
            && span_depth_from_ancestor(spans, span, ancestor)
                .is_some_and(|depth| depth >= min_depth)
    }) {
        return;
    }

    panic!(
        "missing internal descendant at depth >= {min_depth} below {}; exported spans:\n{}",
        ancestor.name,
        format_spans(spans)
    );
}

async fn read_response<T: serde::de::DeserializeOwned>(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
    request_id: i64,
) -> T {
    loop {
        let envelope = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, outgoing_rx.recv())
            .await
            .expect("timed out waiting for response")
            .expect("outgoing channel closed");
        let crate::outgoing_message::OutgoingEnvelope::ToConnection {
            connection_id,
            message,
            ..
        } = envelope
        else {
            continue;
        };
        if connection_id != TEST_CONNECTION_ID {
            continue;
        }
        if let crate::outgoing_message::OutgoingMessage::Error(error) = &message {
            if error.id == RequestId::Integer(request_id) {
                panic!("request {request_id} failed: {:?}", error.error);
            }
        }
        let crate::outgoing_message::OutgoingMessage::Response(response) = message else {
            continue;
        };
        if response.id != RequestId::Integer(request_id) {
            continue;
        }
        return serde_json::from_value(response.result)
            .expect("response payload should deserialize");
    }
}

enum ExpectedThreadReply {
    Response,
    Error,
}

struct ThreadReplyObservation {
    error: Option<app_server_protocol::JSONRPCErrorError>,
}

async fn wait_for_thread_reply(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
    request_id: i64,
    expected: ExpectedThreadReply,
) -> Result<ThreadReplyObservation> {
    loop {
        let envelope = tokio::time::timeout(
            THREAD_STORE_ERROR_TEST_TIMEOUT,
            outgoing_rx.recv(),
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("outgoing channel closed"))?;
        let (message, connection_id) = match envelope {
            crate::outgoing_message::OutgoingEnvelope::ToConnection {
                connection_id,
                message,
                ..
            } => (message, Some(connection_id)),
            crate::outgoing_message::OutgoingEnvelope::Broadcast { message } => (message, None),
        };
        if let Some(connection_id) = connection_id
            && connection_id != TEST_CONNECTION_ID
        {
            continue;
        }
        match message {
            crate::outgoing_message::OutgoingMessage::AppServerNotification(_) => {}
            crate::outgoing_message::OutgoingMessage::Error(error)
                if error.id == RequestId::Integer(request_id) =>
            {
                assert!(
                    matches!(expected, ExpectedThreadReply::Error),
                    "request {request_id} failed unexpectedly: {:?}",
                    error.error
                );
                return Ok(ThreadReplyObservation {
                    error: Some(error.error),
                });
            }
            crate::outgoing_message::OutgoingMessage::Response(response)
                if response.id == RequestId::Integer(request_id) =>
            {
                assert!(
                    matches!(expected, ExpectedThreadReply::Response),
                    "request {request_id} unexpectedly succeeded"
                );
                return Ok(ThreadReplyObservation {
                    error: None,
                });
            }
            _ => {}
        }
    }
}

async fn send_thread_request_for_reply(
    harness: &mut TracingHarness,
    request: ClientRequest,
    expected: ExpectedThreadReply,
) -> Result<ThreadReplyObservation> {
    let request_id = match request.id() {
        RequestId::Integer(request_id) => *request_id,
        request_id => panic!("expected integer request id in test harness, got {request_id:?}"),
    };
    harness
        .processor
        .process_request(
            TEST_CONNECTION_ID,
            request_from_client_request(request),
            &AppServerTransport::Stdio,
            Arc::clone(&harness.session),
        )
        .await;
    wait_for_thread_reply(&mut harness.outgoing_rx, request_id, expected).await
}

async fn wait_for_thread_archived_notification(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
) -> Result<String> {
    loop {
        let envelope = tokio::time::timeout(
            THREAD_STORE_ERROR_TEST_TIMEOUT,
            outgoing_rx.recv(),
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("outgoing channel closed"))?;
        let (message, connection_id) = match envelope {
            crate::outgoing_message::OutgoingEnvelope::ToConnection {
                connection_id,
                message,
                ..
            } => (message, Some(connection_id)),
            crate::outgoing_message::OutgoingEnvelope::Broadcast { message } => (message, None),
        };
        if let Some(connection_id) = connection_id
            && connection_id != TEST_CONNECTION_ID
        {
            continue;
        }
        if let crate::outgoing_message::OutgoingMessage::AppServerNotification(
            app_server_protocol::ServerNotification::ThreadArchived(notification),
        ) = message
        {
            return Ok(notification.thread_id);
        }
    }
}

async fn assert_no_thread_archived_notification(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
) -> Result<()> {
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(250),
        async {
            loop {
                let envelope = outgoing_rx
                    .recv()
                    .await
                    .expect("outgoing channel closed");
                let message = match envelope {
                    crate::outgoing_message::OutgoingEnvelope::ToConnection {
                        connection_id,
                        message,
                        ..
                    } if connection_id == TEST_CONNECTION_ID => message,
                    crate::outgoing_message::OutgoingEnvelope::Broadcast { message } => message,
                    _ => continue,
                };
                assert!(
                    !matches!(
                        message,
                        crate::outgoing_message::OutgoingMessage::AppServerNotification(
                            app_server_protocol::ServerNotification::ThreadArchived(_)
                        )
                    ),
                    "unexpected thread/archived notification"
                );
            }
        },
    )
    .await;
    assert!(
        result.is_err(),
        "expected no thread/archived notification, got one"
    );
    Ok(())
}

#[test]
#[serial(app_server_tracing)]
fn missing_rollout_error_contract_is_consistent_across_thread_rpcs() -> Result<()> {
    run_current_thread_test_with_stack(
        "missing_rollout_error_contract_is_consistent_across_thread_rpcs",
        async move {
            let mut harness = TracingHarness::new().await?;
            let missing_thread_id = uuid::Uuid::new_v4().to_string();

            let archive = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadArchive {
                    request_id: RequestId::Integer(73_000),
                    params: app_server_protocol::ThreadArchiveParams {
                        thread_id: missing_thread_id.clone(),
                    },
                },
                ExpectedThreadReply::Response,
            )
            .await?;
            assert!(archive.error.is_none());
            assert_eq!(
                wait_for_thread_archived_notification(&mut harness.outgoing_rx).await?,
                missing_thread_id
            );

            let missing_archive_again = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadArchive {
                    request_id: RequestId::Integer(73_001),
                    params: app_server_protocol::ThreadArchiveParams {
                        thread_id: missing_thread_id.clone(),
                    },
                },
                ExpectedThreadReply::Response,
            )
            .await?;
            assert!(missing_archive_again.error.is_none());
            assert_eq!(
                wait_for_thread_archived_notification(&mut harness.outgoing_rx).await?,
                missing_thread_id
            );

            for request in [
                ClientRequest::ThreadUnarchive {
                    request_id: RequestId::Integer(73_002),
                    params: app_server_protocol::ThreadUnarchiveParams {
                        thread_id: missing_thread_id.clone(),
                    },
                },
                ClientRequest::ThreadResume {
                    request_id: RequestId::Integer(73_003),
                    params: app_server_protocol::ThreadResumeParams {
                        thread_id: missing_thread_id.clone(),
                        ..Default::default()
                    },
                },
                ClientRequest::ThreadFork {
                    request_id: RequestId::Integer(73_004),
                    params: app_server_protocol::ThreadForkParams {
                        thread_id: missing_thread_id.clone(),
                        ..Default::default()
                    },
                },
                ClientRequest::ThreadRead {
                    request_id: RequestId::Integer(73_005),
                    params: ThreadReadParams {
                        thread_id: missing_thread_id.clone(),
                        include_turns: false,
                    },
                },
                ClientRequest::ThreadTurnsList {
                    request_id: RequestId::Integer(73_006),
                    params: app_server_protocol::ThreadTurnsListParams {
                        thread_id: missing_thread_id.clone(),
                        cursor: None,
                        limit: Some(10),
                        sort_direction: None,
                        items_view: None,
                    },
                },
            ] {
                let reply = send_thread_request_for_reply(
                    &mut harness,
                    request,
                    ExpectedThreadReply::Error,
                )
                .await?;
                let error = reply.error.expect("expected error reply");
                assert_eq!(
                    error.code,
                    crate::error_code::INVALID_REQUEST_ERROR_CODE,
                    "unexpected error code for missing rollout: {error:?}"
                );
                assert!(
                    error.message.contains("no rollout found")
                        || error.message.contains("no archived rollout found")
                        || error.message.contains("thread not loaded"),
                    "unexpected missing-rollout message: {error:?}"
                );
            }

            let existing_rollout_id = create_fake_rollout_with_text_elements(
                harness._codex_home.path(),
                "2025-01-03T12-00-00",
                "2025-01-03T12:00:00Z",
                "already archived fixture",
                Vec::new(),
                Some("mock_provider"),
                None,
            )?;
            let first_archive = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadArchive {
                    request_id: RequestId::Integer(73_007),
                    params: app_server_protocol::ThreadArchiveParams {
                        thread_id: existing_rollout_id.clone(),
                    },
                },
                ExpectedThreadReply::Response,
            )
            .await?;
            assert!(first_archive.error.is_none());
            assert_eq!(
                wait_for_thread_archived_notification(&mut harness.outgoing_rx).await?,
                existing_rollout_id
            );
            let repeated_archive = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadArchive {
                    request_id: RequestId::Integer(73_008),
                    params: app_server_protocol::ThreadArchiveParams {
                        thread_id: existing_rollout_id,
                    },
                },
                ExpectedThreadReply::Response,
            )
            .await?;
            assert!(repeated_archive.error.is_none());
            assert_no_thread_archived_notification(&mut harness.outgoing_rx).await?;

            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn failed_archive_store_write_keeps_live_thread_intact() -> Result<()> {
    run_current_thread_test_with_stack(
        "failed_archive_store_write_keeps_live_thread_intact",
        async move {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 74_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            // A regular file at the archive root makes `archive_thread` fail
            // before it moves the rollout. The live state must stay intact.
            std::fs::write(
                harness._codex_home.path().join("archived_sessions"),
                b"archive-root-conflict",
            )?;

            // Leave an outstanding server request so teardown is also observable
            // through the outgoing cancellation hook.
            let thread_outgoing = crate::outgoing_message::ThreadScopedOutgoingMessageSender::new(
                Arc::clone(&harness.processor.outgoing),
                vec![TEST_CONNECTION_ID],
                thread_uuid,
            );
            let (_pending_request_id, mut pending_waiter) = thread_outgoing
                .send_request(app_server_protocol::ServerRequestPayload::DynamicToolCall(
                    app_server_protocol::DynamicToolCallParams {
                        thread_id: thread_uuid.to_string(),
                        turn_id: "turn-failed-archive".to_string(),
                        call_id: "call-failed-archive".to_string(),
                        namespace: None,
                        tool: "pending-tool".to_string(),
                        arguments: serde_json::json!({}),
                    },
                ))
                .await;

            let reply = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadArchive {
                    request_id: RequestId::Integer(74_001),
                    params: app_server_protocol::ThreadArchiveParams { thread_id },
                },
                ExpectedThreadReply::Error,
            )
            .await?;
            let error = reply.error.expect("archive must surface a store failure");
            assert_eq!(error.code, crate::error_code::INTERNAL_ERROR_CODE);
            assert!(
                error.message.contains("failed to archive thread"),
                "unexpected archive failure: {error:?}"
            );

            assert!(
                harness
                    .processor
                    .thread_state_manager
                    .existing_thread_state(thread_uuid)
                    .await
                    .is_some(),
                "failed archive must not clear live thread state"
            );
            let loaded: app_server_protocol::ThreadLoadedListResponse = harness
                .request(
                    ClientRequest::ThreadLoadedList {
                        request_id: RequestId::Integer(74_002),
                        params: app_server_protocol::ThreadLoadedListParams {
                            cursor: None,
                            limit: None,
                        },
                    },
                    None,
                )
                .await;
            assert!(
                loaded.data.iter().any(|id| id == &thread_uuid.to_string()),
                "failed archive must keep the thread loaded"
            );
            assert!(
                harness
                    .processor
                    .outgoing
                    .pending_requests_for_thread(thread_uuid)
                    .await
                    .len()
                    == 1,
                "failed archive must not cancel pending server requests"
            );
            assert!(
                matches!(
                    pending_waiter.try_recv(),
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                ),
                "failed archive must leave pending server requests untouched"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

async fn read_thread_started_notification(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
) {
    loop {
        let envelope = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, outgoing_rx.recv())
            .await
            .expect("timed out waiting for thread/started notification")
            .expect("outgoing channel closed");
        match envelope {
            crate::outgoing_message::OutgoingEnvelope::ToConnection {
                connection_id,
                message,
                ..
            } => {
                if connection_id != TEST_CONNECTION_ID {
                    continue;
                }
                let crate::outgoing_message::OutgoingMessage::AppServerNotification(notification) =
                    message
                else {
                    continue;
                };
                if matches!(
                    notification,
                    app_server_protocol::ServerNotification::ThreadStarted(_)
                ) {
                    return;
                }
            }
            crate::outgoing_message::OutgoingEnvelope::Broadcast { message } => {
                let crate::outgoing_message::OutgoingMessage::AppServerNotification(notification) =
                    message
                else {
                    continue;
                };
                if matches!(
                    notification,
                    app_server_protocol::ServerNotification::ThreadStarted(_)
                ) {
                    return;
                }
            }
        }
    }
}

/// Drain notifications until the given turn reports completion.
///
/// A second `turn/start` on the same thread is rejected while a turn is still
/// active, so tests that send two turns must observe the first one finish.
async fn wait_for_turn_completed(
    outgoing_rx: &mut mpsc::Receiver<crate::outgoing_message::OutgoingEnvelope>,
    thread_id: &str,
    turn_id: &str,
) {
    let deadline = std::time::Instant::now() + TRACING_TEST_MESSAGE_TIMEOUT;
    while std::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let Ok(envelope) = tokio::time::timeout(remaining, outgoing_rx.recv()).await else {
            panic!("timed out waiting for turn {turn_id} to complete");
        };
        let Some(envelope) = envelope else {
            panic!("outgoing channel closed before turn {turn_id} completed");
        };
        let notification = match envelope {
            crate::outgoing_message::OutgoingEnvelope::ToConnection {
                connection_id,
                message,
                ..
            } if connection_id == TEST_CONNECTION_ID => match message {
                crate::outgoing_message::OutgoingMessage::AppServerNotification(notification) => {
                    notification
                }
                _ => continue,
            },
            crate::outgoing_message::OutgoingEnvelope::Broadcast { message } => match message {
                crate::outgoing_message::OutgoingMessage::AppServerNotification(notification) => {
                    notification
                }
                _ => continue,
            },
            _ => continue,
        };
        if let app_server_protocol::ServerNotification::TurnCompleted(completed) = notification
            && completed.thread_id == thread_id
            && completed.turn.id == turn_id
        {
            return;
        }
    }
    panic!("timed out waiting for turn {turn_id} to complete");
}

async fn wait_for_exported_spans<F>(tracing: &TestTracing, predicate: F) -> Vec<SpanData>
where
    F: Fn(&[SpanData]) -> bool,
{
    let mut last_spans = Vec::new();
    for _ in 0..200 {
        tokio::task::yield_now().await;
        tracing
            .provider
            .force_flush()
            .expect("force flush should succeed");
        let spans = tracing.exporter.get_finished_spans().expect("span export");
        last_spans = spans.clone();
        if predicate(&spans) {
            return spans;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    panic!(
        "timed out waiting for expected exported spans:\n{}",
        format_spans(&last_spans)
    );
}

async fn wait_for_new_exported_spans<F>(
    tracing: &TestTracing,
    baseline_len: usize,
    predicate: F,
) -> Vec<SpanData>
where
    F: Fn(&[SpanData]) -> bool,
{
    let spans = wait_for_exported_spans(tracing, |spans| {
        spans.len() > baseline_len && predicate(&spans[baseline_len..])
    })
    .await;
    spans.into_iter().skip(baseline_len).collect()
}

fn thread_request_summary(span: &SpanData, kind: &str) -> BTreeMap<String, String> {
    let summaries: Vec<_> = span.events.iter().filter(|event| {
        event.attributes.iter().any(|field|
            field.key.as_str() == "event" && field.value.to_string() == kind)
    }).collect();
    assert_eq!(summaries.len(), 1, "one summary per read, not per phase");
    summaries[0].attributes.iter()
        .map(|field| (field.key.to_string(), field.value.to_string())).collect()
}

/// The cold full-resume buckets must be invisible when the provider-phase gate
/// is off: a normal install must never read a clock for diagnostics it will not
/// emit. This is a standalone test so it cannot be masked by the unrelated
/// snapshot-read count assertion in the phase-measurement baseline test.
#[test]
#[serial(app_server_tracing)]
fn thread_read_cold_resume_buckets_are_absent_when_trace_is_off() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_cold_resume_buckets_are_absent_when_trace_is_off",
        async {
            let mut harness = TracingHarness::new().await?;
            // The gates are process-wide atomics; force both off so a previous
            // test in this binary cannot leave either on. These buckets are now
            // driven by the cheap performance-timings gate, so we must disable
            // that one explicitly rather than relying on its default-off state.
            assert!(
                !model_service::initialize_provider_phase_trace(harness._codex_home.path()),
                "trace gate must be off for the cold-bucket absence assertions"
            );
            assert!(
                !model_service::initialize_performance_timings(harness._codex_home.path()),
                "timings gate must be off for the cold-bucket absence assertions"
            );
            let text = "cold resume bucket fixture ".repeat(512);
            let thread_id = create_fake_rollout_with_text_elements(
                harness._codex_home.path(),
                "2026-01-06T09-00-00",
                "2026-01-06T09:00:00Z",
                &text,
                Vec::new(),
                Some("mock_provider"),
                None,
            )?;
            let remote = RemoteTrace::new("00000000000000000000000000040001", "0000000000050001");
            let response: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(40_001),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: true,
                        },
                    },
                    Some(remote.context),
                )
                .await;
            assert_eq!(response.thread.id, thread_id);

            let spans = wait_for_exported_spans(harness.tracing, |spans| {
                spans.iter().any(|span| {
                    span_attr(span, "rpc.method") == Some("thread/read")
                        && span.span_context.trace_id() == remote.trace_id
                })
            })
            .await;
            let span =
                find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/read", remote.trace_id);
            let fields = thread_request_summary(span, "thread_read_completed");
            assert_eq!(fields.get("failed").map(String::as_str), Some("false"));
            // The fixture has no live thread, so this read must take the cold
            // full-resume path. Without that, the absence checks below would
            // pass even if the buckets were never wired at all.
            assert_eq!(
                fields.get("projected_resume_applied").map(String::as_str),
                Some("false"),
                "fixture must exercise the cold full-resume path"
            );
            for gated in [
                "resume_full_store_read_ms",
                "resume_full_state_db_ms",
                "resume_full_subscriptions_ms",
                "resume_full_config_load_ms",
                "resume_full_restore_ms",
                "resume_full_snapshot_ms",
                "resume_full_build_thread_ms",
                // Cold-restore sub-laps filled by the thread service through
                // `RestoreTimings` share the same trace gate.
                "resume_restore_preamble_ms",
                "resume_restore_probe_ms",
                "resume_restore_prepare_ms",
                "resume_restore_agent_path_ms",
                "resume_restore_spawn_thread_ms",
                // Sub-laps of `resume_restore_spawn_thread_ms`; they share the
                // same trace gate and must not leak when tracing is off.
                "resume_restore_spawn_thread_live_ms",
                "resume_restore_spawn_thread_env_ms",
                "resume_restore_spawn_thread_codex_spawn_ms",
                "resume_restore_spawn_thread_finalize_ms",
                "resume_restore_spawn_thread_lifecycle_ms",
                "resume_restore_spawn_id",
                "resume_restore_persist_metadata_ms",
                "resume_full_live_before",
                // Cold view sub-laps share the same trace gate; none may leak
                // when tracing is off.
                "view_store_read_ms",
                "view_thread_from_stored_ms",
                "view_subscriptions_ms",
                "view_recover_compaction_ms",
                "view_populate_turns_ms",
                "view_projection_ms",
                "view_build_turns_ms",
                "view_merge_tools_ms",
                "view_runtime_activity_ms",
                "view_prune_ms",
                "view_place_init_ms",
                "view_restore_facts_ms",
                "view_lifecycle_overlay_ms",
                // Sub-laps of `view_lifecycle_overlay_ms` share the same trace
                // gate; none may leak when tracing is off.
                "view_overlay_is_loaded_ms",
                "view_overlay_agent_status_ms",
                "view_overlay_runtime_status_ms",
                "view_overlay_watch_status_ms",
                "view_overlay_active_turn_ms",
                "view_overlay_set_status_ms",
                "view_reconcile_commands_ms",
                // Live runtime-projection view sub-laps share the same trace
                // gate; none may leak when tracing is off.
                "view_live_display_snapshot_ms",
                "view_legacy_upgrade_probe_ms",
                "view_materialize_items_ms",
                "view_project_snapshots_ms",
                "view_effective_init_context_ms",
                // Inner laps of the live projection builder and the cached-turn
                // hit/miss observation share the same trace gate; none may
                // leak when tracing is off.
                "view_proj_build_thread_ms",
                "view_proj_presentation_ms",
                "view_proj_stats_ms",
                "view_proj_subscriptions_ms",
                "view_proj_turns_ms",
                "view_proj_active_commands_ms",
                "view_proj_turns_copy_ms",
                "view_proj_turns_clear_ms",
                "view_proj_turns_cache_hit",
            ] {
                assert!(
                    !fields.contains_key(gated),
                    "trace-off read must not report {gated}"
                );
            }
            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn thread_read_cold_resume_buckets_are_reported_when_trace_is_on() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_cold_resume_buckets_are_reported_when_trace_is_on",
        async {
            let mut harness = TracingHarness::new().await?;
            let flag = harness
                ._codex_home
                .path()
                .join("diagnostics/performance-timings.flag");
            std::fs::create_dir_all(flag.parent().expect("flag parent"))?;
            std::fs::write(&flag, b"1")?;
            assert!(
                model_service::initialize_performance_timings(harness._codex_home.path()),
                "timings gate must be on for the cold-bucket presence assertions"
            );

            let text = "cold resume bucket fixture ".repeat(512);
            let thread_id = create_fake_rollout_with_text_elements(
                harness._codex_home.path(),
                "2026-01-06T09-30-00",
                "2026-01-06T09:30:00Z",
                &text,
                Vec::new(),
                Some("mock_provider"),
                None,
            )?;
            let remote = RemoteTrace::new("00000000000000000000000000040002", "0000000000050002");
            let response: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(40_002),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: true,
                        },
                    },
                    Some(remote.context),
                )
                .await;
            assert_eq!(response.thread.id, thread_id);

            let spans = wait_for_exported_spans(harness.tracing, |spans| {
                spans.iter().any(|span| {
                    span_attr(span, "rpc.method") == Some("thread/read")
                        && span.span_context.trace_id() == remote.trace_id
                })
            })
            .await;
            let span =
                find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/read", remote.trace_id);
            let fields = thread_request_summary(span, "thread_read_completed");
            assert_eq!(
                fields.get("projected_resume_applied").map(String::as_str),
                Some("false"),
                "fixture must exercise the cold full-resume path"
            );
            // With the gate on, the cold path must actually produce every
            // bucket. This is what makes the trace-off absence test meaningful.
            for reported in [
                "resume_full_store_read_ms",
                "resume_full_state_db_ms",
                "resume_full_subscriptions_ms",
                "resume_full_config_load_ms",
                "resume_full_restore_ms",
                "resume_full_snapshot_ms",
                "resume_full_build_thread_ms",
                // Sub-laps of `resume_full_restore_ms`, produced by the thread
                // service. A cold restore spawns a session, so at minimum the
                // probe and spawn laps must be present; the preamble/prepare
                // tiling laps are always set on the cold path.
                "resume_restore_preamble_ms",
                "resume_restore_probe_ms",
                "resume_restore_prepare_ms",
                "resume_restore_spawn_thread_ms",
                // Outer-lap tiling of `resume_restore_spawn_thread_ms` and the
                // shared spawn id; a cold restore always spawns a session, so
                // every outer lap and the id are reported.
                "resume_restore_spawn_thread_live_ms",
                "resume_restore_spawn_thread_env_ms",
                "resume_restore_spawn_thread_codex_spawn_ms",
                "resume_restore_spawn_thread_finalize_ms",
                "resume_restore_spawn_thread_lifecycle_ms",
                "resume_restore_spawn_id",
                "resume_full_live_before",
                // `thread/read` auto-resumes this fixture before the view is
                // built, so the view runs the live branch; only the two tail
                // laps that run on both paths are guaranteed here. The
                // persisted-path sub-laps are covered by the unit test
                // (`timed_projection_reads_no_clock_when_tracing_is_off`) and
                // the trace-off absence list above.
                "view_lifecycle_overlay_ms",
                "view_reconcile_commands_ms",
            ] {
                assert!(
                    fields.contains_key(reported),
                    "trace-on cold read must report {reported}"
                );
            }
            // Reset the process-wide gate so later tests in this binary start
            // from the off state.
            let reset_home = TempDir::new()?;
            model_service::initialize_performance_timings(reset_home.path());
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// The live runtime-projection inner laps must all be present when the gate is
/// on, and the cached-turn hit/miss flag must be reported. This exercises the
/// `thread/read` live path (a started thread, so `projected_resume_applied` is
/// true) rather than the cold persisted path.
#[test]
#[serial(app_server_tracing)]
fn thread_read_live_projection_inner_laps_are_reported_when_trace_is_on() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_live_projection_inner_laps_are_reported_when_trace_is_on",
        async {
            let mut harness = TracingHarness::new().await?;
            let flag = harness
                ._codex_home
                .path()
                .join("diagnostics/performance-timings.flag");
            std::fs::create_dir_all(flag.parent().expect("flag parent"))?;
            std::fs::write(&flag, b"1")?;
            assert!(
                model_service::initialize_performance_timings(harness._codex_home.path()),
                "timings gate must be on for the live inner-lap assertions"
            );

            let started = harness
                .start_thread(/*request_id*/ 57_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let started_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(57_001),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "live projection lap probe".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            wait_for_turn_completed(&mut harness.outgoing_rx, &thread_id, &started_turn.turn.expect("turn").id)
                .await;

            let remote = RemoteTrace::new("00000000000000000000000000040007", "0000000000050007");
            let response: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(57_002),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: true,
                        },
                    },
                    Some(remote.context),
                )
                .await;
            assert_eq!(response.thread.id, thread_id);

            let spans = wait_for_exported_spans(harness.tracing, |spans| {
                spans.iter().any(|span| {
                    span_attr(span, "rpc.method") == Some("thread/read")
                        && span.span_context.trace_id() == remote.trace_id
                })
            })
            .await;
            let span =
                find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/read", remote.trace_id);
            let fields = thread_request_summary(span, "thread_read_completed");
            assert_eq!(
                fields.get("projected_resume_applied").map(String::as_str),
                Some("true"),
                "fixture must exercise the live runtime-projection path"
            );
            for reported in [
                "view_effective_init_context_ms",
                "view_proj_build_thread_ms",
                "view_proj_presentation_ms",
                "view_proj_stats_ms",
                "view_proj_subscriptions_ms",
                "view_proj_turns_ms",
                "view_proj_active_commands_ms",
                "view_proj_turns_cache_hit",
            ] {
                assert!(
                    fields.contains_key(reported),
                    "trace-on live read must report {reported}"
                );
            }
            // `include_turns=true`, so the copy lap runs and the clear lap must
            // not be reported.
            assert!(
                fields.contains_key("view_proj_turns_copy_ms"),
                "include_turns=true must report the turn-copy lap"
            );
            assert!(
                !fields.contains_key("view_proj_turns_clear_ms"),
                "include_turns=true must not report the turn-clear lap"
            );
            // Numeric sanity: the fixture projects real turns, so the copy lap
            // must be positive, and the inner laps must not exceed the parent
            // (a late `elapsed()` would make them cumulative and blow past it).
            let ms = |key: &str| {
                fields
                    .get(key)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or_else(|| panic!("missing numeric field {key}: {fields:?}"))
            };
            assert!(
                ms("view_proj_turns_copy_ms") > 0.0,
                "the include_turns deep copy must be a non-zero lap, fields: {fields:?}"
            );
            let parent = ms("view_project_snapshots_ms");
            // Structural upper bound: the copy is a slice of the whole
            // projection, so it must be strictly smaller than the parent. This
            // catches a copy window that starts too early (e.g. at the lookup
            // start) without relying on the debug-only decomposition guard.
            assert!(
                ms("view_proj_turns_copy_ms") < parent,
                "the copy lap must be smaller than the whole projection, fields: {fields:?}"
            );
            let inner_sum = [
                "view_proj_build_thread_ms",
                "view_proj_presentation_ms",
                "view_proj_stats_ms",
                "view_proj_subscriptions_ms",
                "view_proj_turns_ms",
                "view_proj_active_commands_ms",
                "view_proj_turns_copy_ms",
            ]
            .into_iter()
            .map(ms)
            .sum::<f64>();
            assert!(
                inner_sum <= parent + 1.0,
                "inner laps sum to {inner_sum}ms, exceeding parent {parent}ms: {fields:?}"
            );

            // The lifecycle-overlay sub-laps must be present on the live path
            // (the thread is loaded, so the overlay does not short-circuit
            // cold) and must tile the parent overlay lap.
            for reported in [
                "view_overlay_is_loaded_ms",
                "view_overlay_agent_status_ms",
                "view_overlay_runtime_status_ms",
                "view_overlay_watch_status_ms",
                "view_overlay_active_turn_ms",
                "view_overlay_set_status_ms",
            ] {
                assert!(
                    fields.contains_key(reported),
                    "trace-on live read must report overlay sub-lap {reported}"
                );
            }
            let overlay_parent = ms("view_lifecycle_overlay_ms");
            let overlay_sum = [
                "view_overlay_is_loaded_ms",
                "view_overlay_agent_status_ms",
                "view_overlay_runtime_status_ms",
                "view_overlay_watch_status_ms",
                "view_overlay_active_turn_ms",
                "view_overlay_set_status_ms",
            ]
            .into_iter()
            .map(ms)
            .sum::<f64>();
            assert!(
                overlay_sum <= overlay_parent + 1.0,
                "overlay sub-laps sum to {overlay_sum}ms, exceeding view_lifecycle_overlay_ms {overlay_parent}ms: {fields:?}"
            );
            // Reset the process-wide gate so later tests in this binary start
            // from the off state.
            let reset_home = TempDir::new()?;
            model_service::initialize_performance_timings(reset_home.path());
            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
#[expect(clippy::print_stderr, reason = "test emits bench/diagnostic timing output to stderr")]
fn thread_read_phase_measurement_real_handler_baseline() -> Result<()> {
    run_current_thread_test_with_stack("thread_read_phase_measurement_real_handler_baseline", async {
        let mut harness = TracingHarness::new().await?;
        let text = "isolated phase measurement ".repeat(8192);
        let stamp = "2026-01-05T12-00-00";
        let thread_id = create_fake_rollout_with_text_elements(
            harness._codex_home.path(), stamp, "2026-01-05T12:00:00Z",
            &text, Vec::new(), Some("mock_provider"), None,
        )?;
        let path = app_test_support::rollout_path(harness._codex_home.path(), stamp, &thread_id);
        let bytes = std::fs::metadata(&path)?.len();
        assert!(bytes < 8 * 1024 * 1024);
        use sha2::Digest as _;
        eprintln!("thread_read_phase_inputs {}", serde_json::json!({
            "rollout_bytes": bytes,
            "rollout_sha256": format!("{:x}", sha2::Sha256::digest(std::fs::read(&path)?)),
            "config_sha256": format!("{:x}", sha2::Sha256::digest(
                std::fs::read(harness._codex_home.path().join("config.toml"))?)),
        }));

        // Hold the actual same-thread request queue, then release it. This
        // validates the enqueue-side clock, independently of handler work.
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (finish_tx, finish_rx) = tokio::sync::oneshot::channel();
        harness.processor.request_serialization_queues.enqueue(
            crate::request_serialization::RequestSerializationQueueKey::Thread {
                thread_id: thread_id.clone(),
            },
            crate::request_serialization::RequestSerializationAccess::Exclusive,
            crate::request_serialization::QueuedInitializedRequest::new(
                Arc::clone(&harness.session.rpc_gate), async move {
                    let _ = entered_tx.send(());
                    let _ = finish_rx.await;
                },
            ),
        ).await;
        entered_rx.await?;
        let release = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(225)).await;
            let _ = finish_tx.send(());
        });
        for (index, include_turns) in [true, true, false].into_iter().enumerate() {
            let input_bytes_before = std::fs::metadata(&path)?.len();
            let trace_id = format!("{:032x}", 30_001 + index);
            let parent_id = format!("{:016x}", 40_001 + index);
            let remote = RemoteTrace::new(&trace_id, &parent_id);
            // Snapshot the segment *before* the cold request so the
            // restart-history expectation is the exact input the handler
            // parsed, not whatever the file grew into during the request.
            let pre_request_segment = if index == 0 {
                Some(std::fs::read(&path)?)
            } else {
                None
            };
            let response: ThreadReadResponse = harness.request(
                ClientRequest::ThreadRead {
                    request_id: RequestId::Integer(30_001 + index as i64),
                    params: ThreadReadParams { thread_id: thread_id.clone(), include_turns },
                }, Some(remote.context),
            ).await;
            assert_eq!(response.thread.id, thread_id);
            if include_turns {
                assert!(response.thread.turns.iter().flat_map(|turn| &turn.items).any(|item| {
                    matches!(item, app_server_protocol::ThreadItem::UserMessage { content, .. }
                        if content.iter().any(|input| matches!(input,
                            UserInput::Text { text: value, .. } if value == &text)))
                }), "measurement must preserve the complete response text");
            } else {
                assert!(response.thread.turns.is_empty());
            }
            // The cold read derives `runtime_restart_history` from the resume
            // parse it already performed instead of rescanning the segment, so
            // the scan count below can stay at 1 even if the derived projection
            // were dropped on the floor. Pin the cold payload against the narrow
            // fold of the same pre-request bytes so a silently-lost projection
            // fails here. (Warm reads are pinned by the cache's own tests; their
            // expected value would race with any append during the request.)
            if index == 0 {
                let snapshot_dir = tempfile::tempdir()?;
                let snapshot_path = snapshot_dir.path().join("segment.jsonl");
                std::fs::write(&snapshot_path, pre_request_segment.expect("segment snapshot"))?;
                let folded =
                    rollout::RolloutRecorder::load_restart_history_items(&snapshot_path).await?;
                let expected = crate::request_processors::runtime_restart_history(&folded);
                assert_eq!(
                    response.runtime_restart_history, expected,
                    "thread/read restart history must match the narrow fold of the same segment"
                );
                assert!(
                    !expected.is_empty(),
                    "fixture must exercise a non-empty restart history"
                );
            } else if include_turns {
                assert!(
                    !response.runtime_restart_history.is_empty(),
                    "a warm include_turns read must still return the restart history"
                );
            } else {
                // A metadata-only read discards the restart history, so it must
                // neither project nor return it (see the flag unit test).
                assert!(response.runtime_restart_history.is_empty());
            }
            let spans = wait_for_exported_spans(harness.tracing, |spans| spans.iter().any(
                |span| span_attr(span, "rpc.method") == Some("thread/read")
                    && span.span_context.trace_id() == remote.trace_id,
            )).await;
            let span = find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/read", remote.trace_id);
            let fields = thread_request_summary(span, "thread_read_completed");
            assert_eq!(fields.get("failed").map(String::as_str), Some("false"));
            for phase in ["auto_resume_ms", "listener_ms", "view_ms"] {
                assert!(fields[phase].parse::<f64>()? >= 0.0);
            }
            if include_turns {
                assert!(fields["persisted_history_ms"].parse::<f64>()? >= 0.0);
            } else {
                assert!(!fields.contains_key("persisted_history_ms"));
            }
            if index == 0 {
                assert!(fields["queue_wait_ms"].parse::<f64>()? >= 200.0);
            }
            assert!(fields["total_to_handler_complete_ms"].parse::<f64>()?
                >= fields["handler_ms"].parse::<f64>()?);
            // Count full snapshot loads and narrow scans in this RPC trace.
            let path_text = path.to_string_lossy();
            let reads: Vec<_> = spans.iter()
                .filter(|span| span.span_context.trace_id() == remote.trace_id)
                .flat_map(|span| span.events.iter())
                .filter(|event| {
                    // tracing-opentelemetry promotes tracing's message field
                    // to the OTEL event name, rather than retaining an attr.
                    event.name.contains("Resuming rollout from")
                        && event.name.contains(path_text.as_ref())
                })
                .collect();
            let snapshot_reads = reads.iter().filter(|event| event.name.ends_with("(full snapshot)")).count();
            // `reads.len()` counts every "Resuming rollout from …" event in this
            // RPC trace, whatever its suffix. `[1, 2, 1]`:
            //  - index 0 (cold): only the `(full snapshot)` resume load. The
            //    restart-history projection is derived from the items that parse
            //    produced, so the cold read no longer scans the segment a second
            //    time — a regression back to 2 (cold duplicate read) shows up
            //    here. This is the win: opening a cold thread touches its rollout
            //    once, not twice.
            //  - index 1 (live, first warm read): the `(loaded resume snapshot)`
            //    read plus the restart-history fold, which now builds and caches
            //    here instead of during the cold read. Total scans are unchanged
            //    versus the old `[2, 1, 1]`; the fold is deferred, not added.
            //  - index 2 (metadata only, includeTurns=false): never touches the
            //    rollout beyond the same loaded-resume snapshot read.
            // History: `[3, 2, 1]` → `[2, 2, 1]` (narrow fold replaced a full
            // rescan) → `[2, 1, 1]` (fold cached on warm reads) → `[1, 2, 1]`
            // (cold fold derived from the resume parse; first warm read builds
            // the cache).
            assert_eq!(reads.len(), [1, 2, 1][index]);
            // `snapshot_reads` counts only the `(full snapshot)` variant, i.e.
            // full-history materialization. Only the cold read does that; the
            // later reads use the loaded-resume snapshot path, which streams and
            // never emits this event.
            assert_eq!(snapshot_reads, [1, 0, 0][index]);
            let metadata_scans: Vec<_> = spans.iter()
                .filter(|span| span.span_context.trace_id() == remote.trace_id)
                .flat_map(|span| span.events.iter())
                .filter(|event| event.name == "resume session metadata scan")
                .collect();
            // `d7ffc676e` made resume read only the leading meta line, so the
            // fallback metadata scan no longer runs on this path at all. Keep
            // asserting its absence so a regression back to the full scan shows
            // up here rather than only as latency. Its classification counters
            // are pinned separately by the rollout-crate narrow-scan test.
            assert_eq!(metadata_scans.len(), 0);
            let metadata_scan: BTreeMap<_, _> = metadata_scans.iter()
                .flat_map(|event| event.attributes.iter())
                .map(|field| (field.key.as_str(), field.value.to_string()))
                .collect();
            let current_bytes = std::fs::metadata(&path)?.len();
            eprintln!("thread_read_phase_baseline {}", serde_json::json!({
                "iteration": index, "include_turns": include_turns,
                "rollout_bytes": bytes, "fields": fields,
                "snapshot_loader_reads": snapshot_reads,
                "counted_rollout_scans": reads.len(),
                "resume_metadata_scan": metadata_scan,
                // This synthetic fixture only appends. Cold resume may append
                // during the request; don't invent exact per-read byte counts.
                "snapshot_logical_bytes_lower": snapshot_reads as u64 * input_bytes_before,
                "snapshot_logical_bytes_upper": snapshot_reads as u64 * current_bytes,
                "input_bytes_before": input_bytes_before,
                "input_bytes_after": current_bytes,
            }));
        }
        release.await?;
        assert!(harness._server.received_requests().await.unwrap().is_empty(),
            "read measurement must not make model requests");
        harness.shutdown().await;
        Ok(())
    })
}

/// A real `thread/read` must reach the turn projection cache.
///
/// The projection helper's own tests pass a revision explicitly, so they stay
/// green even when the handler forgets to supply one — which is exactly the
/// defect that kept this cache dead on the normal (non-legacy) path. This test
/// drives the actual handler and asserts the second read of an unchanged
/// thread is served from the cache.
#[test]
#[serial(app_server_tracing)]
fn thread_read_populates_and_hits_the_turn_projection_cache() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_read_populates_and_hits_the_turn_projection_cache",
        async move {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 56_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            // One real turn so the live thread has turns to project.
            let started_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(56_001),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "cache probe turn".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            wait_for_turn_completed(
                &mut harness.outgoing_rx,
                &thread_id,
                &started_turn.turn.expect("turn").id,
            )
            .await;

            let counts_before =
                crate::request_processors::turn_projection_cache_test_counts(thread_uuid);
            assert_eq!(
                counts_before,
                (0, 0),
                "no read yet, so the projection cache must not have seen this thread"
            );

            let read = |request_id: i64| ClientRequest::ThreadRead {
                request_id: RequestId::Integer(request_id),
                params: ThreadReadParams {
                    thread_id: thread_id.clone(),
                    include_turns: true,
                },
            };
            let first: ThreadReadResponse = harness.request(read(56_002), None).await;
            assert!(!first.thread.turns.is_empty(), "fixture must project turns");
            let counts_after_first =
                crate::request_processors::turn_projection_cache_test_counts(thread_uuid);
            assert!(
                counts_after_first.0 >= 1,
                "the first read must build the projection, counts: {counts_after_first:?}"
            );

            let second: ThreadReadResponse = harness.request(read(56_003), None).await;
            let counts_after_second =
                crate::request_processors::turn_projection_cache_test_counts(thread_uuid);
            assert!(
                counts_after_second.1 > counts_after_first.1,
                "an unchanged thread must hit the cache on the second read, \
                 counts went from {counts_after_first:?} to {counts_after_second:?}"
            );
            assert_eq!(
                second.thread.turns, first.thread.turns,
                "a cache hit must return the same turns as the cold projection"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn thread_read_missing_persisted_source_fails_closed() -> Result<()> {
    run_current_thread_test_with_stack("thread_read_missing_persisted_source_fails_closed", async {
        let mut harness = TracingHarness::new().await?;
        let remote = RemoteTrace::new("00000000000000000000000000030003", "0000000000040003");
        let mut request = request_from_client_request(ClientRequest::ThreadRead {
            request_id: RequestId::Integer(31_003),
            params: ThreadReadParams {
                thread_id: uuid::Uuid::new_v4().to_string(), include_turns: true,
            },
        });
        request.trace = Some(remote.context);
        harness.processor.process_request(TEST_CONNECTION_ID, request, &AppServerTransport::Stdio,
            Arc::clone(&harness.session)).await;
        loop {
            let envelope = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, harness.outgoing_rx.recv())
                .await?.ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
            if matches!(envelope, crate::outgoing_message::OutgoingEnvelope::ToConnection {
                message: crate::outgoing_message::OutgoingMessage::Error(_), ..
            }) { break; }
        }
        let spans = wait_for_exported_spans(harness.tracing, |spans| spans.iter().any(
            |span| span_attr(span, "rpc.method") == Some("thread/read")
                && span.span_context.trace_id() == remote.trace_id,
        )).await;
        let fields = thread_request_summary(find_rpc_span_with_trace(
            &spans, SpanKind::Server, "thread/read", remote.trace_id,
        ), "thread_read_completed");
        assert_eq!(fields.get("failed").map(String::as_str), Some("true"));
        assert!(fields["auto_resume_ms"].parse::<f64>()? >= 0.0);
        for phase in ["listener_ms", "view_ms", "persisted_history_ms"] {
            assert!(!fields.contains_key(phase), "failed source read cannot continue into {phase}");
        }
        assert!(harness._server.received_requests().await.unwrap().is_empty());
        harness.shutdown().await;
        Ok(())
    })
}

#[test]
#[serial(app_server_tracing)]
fn thread_read_phase_measurement_error_omits_unexecuted_phases() -> Result<()> {
    run_current_thread_test_with_stack("thread_read_phase_measurement_error_omits_unexecuted_phases", async {
        let mut harness = TracingHarness::new().await?;
        let remote = RemoteTrace::new("00000000000000000000000000030002", "0000000000040002");
        let request = request_from_client_request(ClientRequest::ThreadRead {
            request_id: RequestId::Integer(31_002),
            params: ThreadReadParams { thread_id: "not-a-thread-id".into(), include_turns: true },
        });
        let mut request = request;
        request.trace = Some(remote.context);
        harness.processor.process_request(TEST_CONNECTION_ID, request, &AppServerTransport::Stdio,
            Arc::clone(&harness.session)).await;
        loop {
            let envelope = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, harness.outgoing_rx.recv())
                .await?.ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
            if matches!(envelope, crate::outgoing_message::OutgoingEnvelope::ToConnection {
                message: crate::outgoing_message::OutgoingMessage::Error(_), ..
            }) { break; }
        }
        let spans = wait_for_exported_spans(harness.tracing, |spans| spans.iter().any(
            |span| span_attr(span, "rpc.method") == Some("thread/read")
                && span.span_context.trace_id() == remote.trace_id,
        )).await;
        let fields = thread_request_summary(find_rpc_span_with_trace(
            &spans, SpanKind::Server, "thread/read", remote.trace_id,
        ), "thread_read_completed");
        assert_eq!(fields.get("failed").map(String::as_str), Some("true"));
        for phase in ["auto_resume_ms", "listener_ms", "view_ms", "persisted_history_ms"] {
            assert!(!fields.contains_key(phase), "unexecuted phase must not be reported as zero");
        }
        harness.shutdown().await;
        Ok(())
    })
}

#[test]
#[serial(app_server_tracing)]
fn thread_request_phase_measurement_business_error_is_reported_once() -> Result<()> {
    run_current_thread_test_with_stack("thread_request_phase_measurement_business_error_is_reported_once", async {
        let mut harness = TracingHarness::new().await?;
        let remote = RemoteTrace::new("00000000000000000000000000030003", "0000000000040003");
        let mut request = request_from_client_request(ClientRequest::ThreadArchive {
            request_id: RequestId::Integer(31_003),
            params: app_server_protocol::ThreadArchiveParams { thread_id: "invalid-id".into() },
        });
        request.trace = Some(remote.context);
        harness.processor.process_request(TEST_CONNECTION_ID, request, &AppServerTransport::Stdio,
            Arc::clone(&harness.session)).await;
        loop {
            let envelope = tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, harness.outgoing_rx.recv())
                .await?.ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
            if matches!(envelope, crate::outgoing_message::OutgoingEnvelope::ToConnection {
                message: crate::outgoing_message::OutgoingMessage::Error(_), ..
            }) { break; }
        }
        let spans = wait_for_exported_spans(harness.tracing, |spans| spans.iter().any(
            |span| span_attr(span, "rpc.method") == Some("thread/archive")
                && span.span_context.trace_id() == remote.trace_id,
        )).await;
        let fields = thread_request_summary(find_rpc_span_with_trace(
            &spans, SpanKind::Server, "thread/archive", remote.trace_id,
        ), "thread_request_completed");
        assert_eq!(fields.get("failed").map(String::as_str), Some("true"));
        assert!(!fields.contains_key("thread_id"), "do not log arbitrary invalid input");
        while let Ok(envelope) = harness.outgoing_rx.try_recv() {
            assert!(!matches!(envelope, crate::outgoing_message::OutgoingEnvelope::ToConnection {
                message: crate::outgoing_message::OutgoingMessage::Error(_), ..
            }), "business failure must send exactly one error response");
        }
        assert!(harness._server.received_requests().await.unwrap().is_empty());
        harness.shutdown().await;
        Ok(())
    })
}

#[test]
#[serial(app_server_tracing)]
fn thread_start_jsonrpc_span_exports_server_span_and_parents_children() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_start_jsonrpc_span_exports_server_span_and_parents_children",
        async {
            let mut harness = TracingHarness::new().await?;

            let RemoteTrace {
                trace_id: remote_trace_id,
                parent_span_id: remote_parent_span_id,
                context: remote_trace,
                ..
            } = RemoteTrace::new("00000000000000000000000000000011", "0000000000000022");

            let _: ThreadStartResponse = harness
                .start_thread(/*request_id*/ 20_002, /*trace*/ None)
                .await;
            let untraced_spans = wait_for_exported_spans(harness.tracing, |spans| {
                spans.iter().any(|span| {
                    span.span_kind == SpanKind::Server
                        && span_attr(span, "rpc.method") == Some("thread/start")
                })
            })
            .await;
            let untraced_server_span = find_rpc_span_with_trace(
                &untraced_spans,
                SpanKind::Server,
                "thread/start",
                untraced_spans
                    .iter()
                    .rev()
                    .find(|span| {
                        span.span_kind == SpanKind::Server
                            && span_attr(span, "rpc.system") == Some("jsonrpc")
                            && span_attr(span, "rpc.method") == Some("thread/start")
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "missing latest thread/start server span; exported spans:\n{}",
                            format_spans(&untraced_spans)
                        )
                    })
                    .span_context
                    .trace_id(),
            );
            assert_has_internal_descendant_at_min_depth(
                &untraced_spans,
                untraced_server_span,
                /*min_depth*/ 1,
            );

            let baseline_len = untraced_spans.len();
            let _: ThreadStartResponse = harness
                .start_thread(/*request_id*/ 20_003, Some(remote_trace))
                .await;
            let spans = wait_for_new_exported_spans(harness.tracing, baseline_len, |spans| {
                spans.iter().any(|span| {
                    span.span_kind == SpanKind::Server
                        && span_attr(span, "rpc.method") == Some("thread/start")
                        && span.span_context.trace_id() == remote_trace_id
                }) && spans.iter().any(|span| {
                    span.name.as_ref() == "app_server.thread_start.notify_started"
                        && span.span_context.trace_id() == remote_trace_id
                })
            })
            .await;

            let server_request_span =
                find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/start", remote_trace_id);
            assert_eq!(server_request_span.name.as_ref(), "thread/start");
            assert_eq!(server_request_span.parent_span_id, remote_parent_span_id);
            assert!(server_request_span.parent_span_is_remote);
            assert_eq!(server_request_span.span_context.trace_id(), remote_trace_id);
            assert_ne!(server_request_span.span_context.span_id(), SpanId::INVALID);
            assert_has_internal_descendant_at_min_depth(
                &spans,
                server_request_span,
                /*min_depth*/ 1,
            );
            assert_has_internal_descendant_at_min_depth(
                &spans,
                server_request_span,
                /*min_depth*/ 2,
            );
            harness.shutdown().await;

            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn turn_start_jsonrpc_span_parents_core_turn_spans() -> Result<()> {
    run_current_thread_test_with_stack(
        "turn_start_jsonrpc_span_parents_core_turn_spans",
        async move {
            let mut harness = TracingHarness::new().await?;
            Arc::get_mut(&mut harness.processor)
                .expect("test harness owns processor")
                .turn_ack_test_budget = Some(crate::message_processor::TurnAckBudget::for_test(1));
            let thread_start_response =
                harness.start_thread(/*request_id*/ 2, /*trace*/ None).await;
            let thread_id = thread_start_response.thread.id.clone();

            harness.reset_tracing();

            let RemoteTrace {
                trace_id: remote_trace_id,
                parent_span_id: remote_parent_span_id,
                context: remote_trace,
            } = RemoteTrace::new("00000000000000000000000000000077", "0000000000000088");
            let turn_start_response: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(3),
                        params: ThreadInputParams {
                            environments: None,
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "hello".to_string(),
                                text_elements: Vec::new(),
                            }],
                            responsesapi_client_metadata: None,
                            cwd: None,
                            runtime_workspace_roots: None,
                            approval_policy: None,
                            sandbox_policy: None,
                            permissions: None,
                            approvals_reviewer: None,
                            model: None,
                            model_provider: None,
                            service_tier: None,
                            effort: None,
                            summary: None,
                            personality: None,
                            output_schema: None,
                            collaboration_mode: None,
                            ..Default::default()
                        },
                    },
                    Some(remote_trace),
                )
                .await;
            let spans = wait_for_exported_spans(harness.tracing, |spans| {
                spans.iter().any(|span| {
                    span.span_kind == SpanKind::Server
                        && span_attr(span, "rpc.method") == Some("thread/input")
                        && span.span_context.trace_id() == remote_trace_id
                }) && spans.iter().any(|span| {
                    span_attr(span, "codex.op") == Some("user_input")
                        && span.span_context.trace_id() == remote_trace_id
                })
            })
            .await;

            let server_request_span =
                find_rpc_span_with_trace(&spans, SpanKind::Server, "thread/input", remote_trace_id);
            let core_turn_span =
                find_span_with_trace(&spans, remote_trace_id, "codex.op=user_input", |span| {
                    span_attr(span, "codex.op") == Some("user_input")
                });

            assert_eq!(server_request_span.parent_span_id, remote_parent_span_id);
            assert!(server_request_span.parent_span_is_remote);
            assert_eq!(server_request_span.span_context.trace_id(), remote_trace_id);
            let turn = turn_start_response.turn.expect("turn");
            assert_eq!(
                span_attr(server_request_span, "turn.id"),
                Some(turn.id.as_str())
            );
            assert_span_descends_from(&spans, core_turn_span, server_request_span);
            let ack = TURN_ACK_EVENTS.lock().unwrap().pop().expect("parentless ACK event");
            assert_eq!(ack["handler_failed"], "false");
            assert!(matches!(ack["turn_path"].as_str(), "loaded_projected" | "loaded_full"));
            assert!(ack["queue_wait_ms"].parse::<f64>()? >= 0.0);
            assert!(ack["handler_ms"].parse::<f64>()? > 0.0);
            assert_eq!(ack["thread_id"], thread_id);
            assert_eq!(
                ack["turn_id"],
                turn.id,
                "the ack turn id must match the turn/start response"
            );
            harness.shutdown().await;

            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn repeated_thread_reads_stop_emitting_routine_info_but_keep_warnings() -> Result<()> {
    run_current_thread_test_with_stack(
        "repeated_thread_reads_stop_emitting_routine_info_but_keep_warnings",
        async move {
            let mut harness = TracingHarness::new().await?;
            let started = harness.start_thread(/*request_id*/ 61_000, /*trace*/ None).await;
            let thread_id = started.thread.id.clone();

            // One connection-wide allowance of two routine INFO summaries.
            std::sync::Arc::get_mut(&mut harness.session)
                .expect("test harness owns the connection session")
                .thread_read_info_budget = std::sync::Arc::new(
                crate::message_processor::ThreadReadInfoBudget::for_test(/*per_window*/ 2),
            );
            THREAD_READ_EVENTS.lock().unwrap().clear();

            for request_id in 0..6 {
                let _: ThreadReadResponse = harness
                    .request(
                        ClientRequest::ThreadRead {
                            request_id: RequestId::Integer(62_000 + request_id),
                            params: ThreadReadParams {
                                thread_id: thread_id.clone(),
                                include_turns: false,
                            },
                        },
                        /*trace*/ None,
                    )
                    .await;
            }

            let info_events: Vec<_> = THREAD_READ_EVENTS
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.get("level").is_some_and(|level| level == "INFO"))
                .cloned()
                .collect();
            assert_eq!(
                info_events.len(),
                2,
                "routine thread/read INFO must stop at the connection budget: {info_events:#?}"
            );
            assert!(
                info_events
                    .iter()
                    .all(|event| event.get("thread_id").is_some_and(|id| id == &thread_id)),
                "budgeted INFO must still identify the thread"
            );

            // Drop the routine events before forcing the slow read. A cold first
            // `thread/read` can spend more than the 200ms WARN threshold (e.g.
            // the initial resume_config_load) and emit a legitimate WARN, which
            // is unrelated to the slow-path assertion below. Scoping the
            // buffer here keeps the assertion on the one WARN the forced slow
            // read must add.
            THREAD_READ_EVENTS.lock().unwrap().clear();

            // A slow read must still reach the log even though the routine INFO
            // budget is spent. `queue_wait` participates in the same total the
            // summary uses, so a large value forces the WARN path.
            harness
                .processor
                .thread_processor
                .thread_read(
                    ThreadReadParams {
                        thread_id: thread_id.clone(),
                        include_turns: false,
                    },
                    TEST_CONNECTION_ID,
                    std::time::Duration::from_millis(250),
                    &harness.session.thread_read_info_budget,
                )
                .await
                .expect("slow thread/read completes");

            let warn_events: Vec<_> = THREAD_READ_EVENTS
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.get("level").is_some_and(|level| level == "WARN"))
                .cloned()
                .collect();
            assert_eq!(
                warn_events.len(),
                1,
                "a slow thread/read must emit WARN regardless of the INFO budget: {warn_events:#?}"
            );
            assert_eq!(
                warn_events[0].get("thread_id").map(String::as_str),
                Some(thread_id.as_str())
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn routine_thread_list_info_is_budgeted_but_failed_requests_stay_warn() -> Result<()> {
    run_current_thread_test_with_stack(
        "routine_thread_list_info_is_budgeted_but_failed_requests_stay_warn",
        async move {
            let mut harness = TracingHarness::new().await?;
            // One connection-wide allowance of two routine INFO summaries for
            // the dispatch-level thread_request_completed path.
            std::sync::Arc::get_mut(&mut harness.session)
                .expect("test harness owns the connection session")
                .thread_request_info_budget = std::sync::Arc::new(
                crate::message_processor::ThreadReadInfoBudget::for_test(/*per_window*/ 2),
            );
            THREAD_REQUEST_EVENTS.lock().unwrap().clear();

            for request_id in 0..6 {
                let _: app_server_protocol::ThreadListResponse = harness
                    .request(
                        ClientRequest::ThreadList {
                            request_id: RequestId::Integer(71_000 + request_id),
                            params: app_server_protocol::ThreadListParams {
                                cursor: None,
                                limit: Some(10),
                                sort_key: None,
                                sort_direction: None,
                                model_providers: None,
                                source_kinds: None,
                                archived: None,
                                cwd: None,
                                use_state_db_only: false,
                                include_restart_recovery: None,
                                search_term: None,
                            },
                        },
                        /*trace*/ None,
                    )
                    .await;
            }

            let routine_info = THREAD_REQUEST_EVENTS
                .lock()
                .unwrap()
                .iter()
                .filter(|event| {
                    event.get("rpc_method").is_some_and(|method| method == "thread/list")
                        && event.get("level").is_some_and(|level| level == "INFO")
                })
                .count();
            assert_eq!(
                routine_info, 2,
                "routine thread/list INFO must stop at the connection budget"
            );

            // A failed request must still be WARN even though the routine INFO
            // budget is already spent. An invalid thread id fails before any
            // store work, so this stays a fast failure.
            // Send directly so the expected error response does not panic the
            // harness's typed request helper.
            let request = request_from_client_request(ClientRequest::ThreadArchive {
                request_id: RequestId::Integer(72_000),
                params: app_server_protocol::ThreadArchiveParams {
                    thread_id: "not-a-thread-id".to_string(),
                },
            });
            harness
                .processor
                .process_request(
                    TEST_CONNECTION_ID,
                    request,
                    &AppServerTransport::Stdio,
                    Arc::clone(&harness.session),
                )
                .await;
            loop {
                let envelope =
                    tokio::time::timeout(TRACING_TEST_MESSAGE_TIMEOUT, harness.outgoing_rx.recv())
                        .await?
                        .ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
                if matches!(
                    envelope,
                    crate::outgoing_message::OutgoingEnvelope::ToConnection {
                        message: crate::outgoing_message::OutgoingMessage::Error(_),
                        ..
                    }
                ) {
                    break;
                }
            }

            let failed_warn = THREAD_REQUEST_EVENTS
                .lock()
                .unwrap()
                .iter()
                .filter(|event| {
                    event.get("rpc_method").is_some_and(|method| method == "thread/archive")
                        && event.get("level").is_some_and(|level| level == "WARN")
                })
                .count();
            assert_eq!(
                failed_warn, 1,
                "a failed request must stay WARN after the INFO budget is spent"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn turn_after_read_schedules_the_startup_prewarm() -> Result<()> {
    run_current_thread_test_with_stack(
        "turn_after_read_schedules_the_startup_prewarm",
        async {
            let mut harness = TracingHarness::new().await?;
            clear_startup_phase_events();

            // A rollout on disk means the read has to restore the thread, which
            // is the path that defers the prewarm.
            let thread_id = create_fake_rollout_with_text_elements(
                harness._codex_home.path(),
                "2026-01-07T09-00-00",
                "2026-01-07T09:00:00Z",
                "prewarm routing fixture",
                Vec::new(),
                Some("mock_provider"),
                None,
            )?;

            let _: ThreadReadResponse = harness
                .request(
                    ClientRequest::ThreadRead {
                        request_id: RequestId::Integer(55_000),
                        params: ThreadReadParams {
                            thread_id: thread_id.clone(),
                            include_turns: true,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            // The restore stays loaded with `Defer`, so nothing has run yet.
            assert_eq!(
                startup_phases_for(&thread_id, "startup_prewarm_total"),
                0,
                "a read-only restore must not run the startup prewarm"
            );

            // This turn joins the thread the read loaded. No session
            // construction happens on that path, so the prewarm can only come
            // from the turn admission hook that requests it explicitly.
            let first_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(55_001),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "hello".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            wait_for_turn_completed(
                &mut harness.outgoing_rx,
                &thread_id,
                &first_turn.turn.expect("turn").id,
            )
            .await;

            let mut prewarms = 0;
            for _ in 0..200 {
                prewarms = startup_phases_for(&thread_id, "startup_prewarm_total");
                if prewarms > 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(
                prewarms, 1,
                "the first turn after a deferred read must schedule exactly one prewarm"
            );

            // The handle is consumed by that turn, so the scheduling flag has
            // to remember it. Otherwise every later turn rebuilds tools.
            let second_turn: ThreadInputResponse = harness
                .request(
                    ClientRequest::ThreadInput {
                        request_id: RequestId::Integer(55_002),
                        params: ThreadInputParams {
                            thread_id: thread_id.clone(),
                            input: vec![UserInput::Text {
                                text: "again".to_string(),
                                text_elements: Vec::new(),
                            }],
                            ..Default::default()
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            wait_for_turn_completed(
                &mut harness.outgoing_rx,
                &thread_id,
                &second_turn.turn.expect("turn").id,
            )
            .await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            assert_eq!(
                startup_phases_for(&thread_id, "startup_prewarm_total"),
                1,
                "a later turn must not schedule a second prewarm"
            );

            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn unknown_thread_interrupt_and_rollback_do_not_allocate_thread_state() -> Result<()> {
    run_current_thread_test_with_stack(
        "unknown_thread_interrupt_and_rollback_do_not_allocate_thread_state",
        async {
            let mut harness = TracingHarness::new().await?;
            let thread_id = uuid::Uuid::new_v4().to_string();
            let entry_count_before = harness
                .processor
                .thread_state_manager
                .thread_entry_count()
                .await;
            for request in [
                ClientRequest::TurnInterrupt {
                    request_id: RequestId::Integer(61_001),
                    params: app_server_protocol::TurnInterruptParams {
                        thread_id: thread_id.clone(),
                        turn_id: "turn-1".to_string(),
                    },
                },
                ClientRequest::ThreadRollback {
                    request_id: RequestId::Integer(61_002),
                    params: app_server_protocol::ThreadRollbackParams {
                        thread_id: thread_id.clone(),
                        num_turns: 1,
                    },
                },
            ] {
                let request_id = request.id().clone();
                harness
                    .processor
                    .process_request(
                        TEST_CONNECTION_ID,
                        request_from_client_request(request),
                        &AppServerTransport::Stdio,
                        Arc::clone(&harness.session),
                    )
                    .await;
                loop {
                    let envelope = tokio::time::timeout(
                        TRACING_TEST_MESSAGE_TIMEOUT,
                        harness.outgoing_rx.recv(),
                    )
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
                    if matches!(
                        envelope,
                        crate::outgoing_message::OutgoingEnvelope::ToConnection {
                            message: crate::outgoing_message::OutgoingMessage::Error(ref error),
                            ..
                        } if error.id == request_id
                    ) {
                        break;
                    }
                }
                assert!(
                    harness
                        .processor
                        .thread_state_manager
                        .existing_thread_state(
                            protocol::ThreadId::from_string(&thread_id)
                                .expect("valid thread id")
                        )
                        .await
                        .is_none(),
                    "a failed interrupt/rollback must not allocate a thread-state entry"
                );
            }
            assert_eq!(
                harness
                    .processor
                    .thread_state_manager
                    .thread_entry_count()
                    .await,
                entry_count_before,
                "failed requests must not grow the thread-state map"
            );
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// A `thread_created` broadcast lag can drop the `Started` event for a live
/// thread, leaving it without a listener and unknown to the client. The resync
/// must attach a listener and announce the thread.
#[test]
#[serial(app_server_tracing)]
fn thread_created_lag_resync_attaches_listener_for_unseen_live_thread() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_created_lag_resync_attaches_listener_for_unseen_live_thread",
        async {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 52_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();
            let thread_uuid = protocol::ThreadId::from_string(&thread_id)?;

            // Simulate the dropped `Started` event: the thread is live but has
            // no listener and no watch-manager entry.
            harness
                .processor
                .thread_state_manager
                .remove_thread_state(thread_uuid)
                .await;
            harness
                .processor
                .thread_processor
                .watch_manager_for_tests()
                .remove_thread(&thread_id)
                .await;
            assert!(
                !harness
                    .processor
                    .thread_state_manager
                    .has_listener(thread_uuid)
                    .await
            );

            // A capacity-1 broadcast receiver reports `Lagged` once more than one
            // event was sent; that is the condition the main loop resyncs on.
            let (tx, mut rx) =
                tokio::sync::broadcast::channel::<thread_service_api::ThreadCreatedEvent>(1);
            let _ = tx.send(thread_service_api::ThreadCreatedEvent::Started(
                thread_uuid,
            ));
            let _ = tx.send(thread_service_api::ThreadCreatedEvent::Started(
                thread_uuid,
            ));
            assert!(matches!(
                rx.recv().await,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_))
            ));

            harness
                .processor
                .resync_thread_created_after_lag(&[TEST_CONNECTION_ID])
                .await;

            assert!(
                harness
                    .processor
                    .thread_state_manager
                    .has_listener(thread_uuid)
                    .await,
                "resync must attach a listener to the live thread"
            );
            read_thread_started_notification(&mut harness.outgoing_rx).await;
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// The resync must not re-attach or re-announce threads that already have a
/// listener (for example one explicitly unsubscribed and waiting out its idle
/// unload grace period).
#[test]
#[serial(app_server_tracing)]
fn thread_created_lag_resync_skips_threads_with_existing_listener() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_created_lag_resync_skips_threads_with_existing_listener",
        async {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 52_100, /*trace*/ None)
                .await;
            let thread_uuid = protocol::ThreadId::from_string(&started.thread.id)?;
            assert!(
                harness
                    .processor
                    .thread_state_manager
                    .has_listener(thread_uuid)
                    .await
            );

            harness
                .processor
                .resync_thread_created_after_lag(&[TEST_CONNECTION_ID])
                .await;

            // No second `thread/started` for an already known, already attached
            // thread.
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
            loop {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let Ok(Some(envelope)) =
                    tokio::time::timeout(remaining, harness.outgoing_rx.recv()).await
                else {
                    break;
                };
                assert!(
                    !matches!(
                        envelope,
                        crate::outgoing_message::OutgoingEnvelope::ToConnection {
                            message: crate::outgoing_message::OutgoingMessage::AppServerNotification(
                                app_server_protocol::ServerNotification::ThreadStarted(_)
                            ),
                            ..
                        } | crate::outgoing_message::OutgoingEnvelope::Broadcast {
                            message: crate::outgoing_message::OutgoingMessage::AppServerNotification(
                                app_server_protocol::ServerNotification::ThreadStarted(_)
                            ),
                        }
                    ),
                    "resync must not re-announce a thread that already has a listener"
                );
            }
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// Runtime teardown must finish in bounded time even when a live thread's
/// status-transition lock is wedged. Without the per-thread budget the
/// teardown status pass waits on that lock forever, so `shutdown_runtime`
/// never returns and the active turn is never durably aborted as `Interrupted`.
#[test]
#[serial(app_server_tracing)]
fn shutdown_runtime_is_bounded_when_a_status_transition_lock_is_held() -> Result<()> {
    run_current_thread_test_with_stack(
        "shutdown_runtime_is_bounded_when_a_status_transition_lock_is_held",
        async {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 60_000, /*trace*/ None)
                .await;
            let thread_id = started.thread.id.clone();

            // Hold the live thread's transition lock, as a wedged status
            // publication would.
            let watch = harness.processor.thread_processor.watch_manager_for_tests();
            let (acquired_tx, acquired_rx) = tokio::sync::oneshot::channel();
            let held = tokio::spawn(async move {
                let _guard = watch.lock_status_transition(thread_id).await;
                let _ = acquired_tx.send(());
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            });
            acquired_rx.await?;

            let shutdown = tokio::time::timeout(
                // Generous: the status pass is bounded to 3s and the thread
                // shutdown phase to 8s; without the fix this never returns.
                std::time::Duration::from_secs(25),
                harness.processor.shutdown_runtime(),
            )
            .await;
            held.abort();
            let _ = held.await;
            shutdown
                .expect("runtime shutdown must not wait on a held status-transition lock")
                .map_err(anyhow::Error::msg)?;
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// A connection closing with a handler that never finishes must not hold the
/// global transport loop: closing admission and scheduling the bounded drain
/// returns promptly, and another connection can still use the same processor.
#[test]
#[serial(app_server_tracing)]
fn connection_closed_does_not_wait_for_a_stuck_rpc_handler() -> Result<()> {
    run_current_thread_test_with_stack(
        "connection_closed_does_not_wait_for_a_stuck_rpc_handler",
        async {
            let harness = TracingHarness::new().await?;
            let gate = Arc::clone(&harness.session.rpc_gate);
            let (started_tx, started_rx) = tokio::sync::oneshot::channel();
            let stuck = tokio::spawn(async move {
                gate.run(async move {
                    let _ = started_tx.send(());
                    // Never completes: models a wedged in-flight handler.
                    std::future::pending::<()>().await;
                })
                .await;
            });
            started_rx.await?;

            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                harness
                    .processor
                    .connection_closed_nonblocking(TEST_CONNECTION_ID, &harness.session),
            )
            .await
            .expect("connection close must not wait for a stuck handler");

            // The closed gate rejects new work immediately, and the processor
            // is still usable for another connection.
            let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let dropped_clone = Arc::clone(&dropped);
            Arc::clone(&harness.session.rpc_gate)
                .run(async move {
                    dropped_clone.store(true, std::sync::atomic::Ordering::Release);
                })
                .await;
            assert!(
                !dropped.load(std::sync::atomic::Ordering::Acquire),
                "a closed connection gate must not start new handlers"
            );

            let other_session = Arc::new(ConnectionSessionState::new());
            let other_gate = Arc::clone(&other_session.rpc_gate);
            let (other_ran_tx, other_ran_rx) = tokio::sync::oneshot::channel();
            let other = tokio::spawn(async move {
                other_gate
                    .run(async move {
                        let _ = other_ran_tx.send(());
                    })
                    .await;
            });
            tokio::time::timeout(std::time::Duration::from_secs(1), other_ran_rx)
                .await
                .expect("another connection must still run its handler")
                .expect("sender should be open");
            other.await.expect("other connection task");

            stuck.abort();
            let _ = stuck.await;
            harness.shutdown().await;
            Ok(())
        },
    )
}

/// Both connection-close paths must clear every connection-owned processor.
/// Register state in each owner for the closing connection and a sibling, then
/// verify that both paths remove exactly the closing connection's entries.
#[test]
#[serial(app_server_tracing)]
fn connection_closed_paths_share_the_same_processor_cleanup_set() -> Result<()> {
    run_current_thread_test_with_stack(
        "connection_closed_paths_share_the_same_processor_cleanup_set",
        async {
            for nonblocking in [false, true] {
                let harness = TracingHarness::new().await?;
                let closing = ConnectionId(31);
                let sibling = ConnectionId(32);

                let processor = &harness.processor;
                let search = &processor.search_processor;
                let dir = TempDir::new()?;
                for connection_id in [closing, sibling] {
                    search
                        .fuzzy_file_search_session_start_response(
                            connection_id,
                            FuzzyFileSearchSessionStartParams {
                                session_id: "session".to_string(),
                                roots: vec![dir.path().to_string_lossy().to_string()],
                            },
                        )
                        .await
                        .expect("start fuzzy search session");
                    search
                        .insert_pending_search_for_tests(connection_id, "token")
                        .await;
                }

                let fs = &processor.fs_processor;
                for connection_id in [closing, sibling] {
                    fs
                        .watch(
                            connection_id,
                            FsWatchParams {
                                watch_id: format!("watch-{}", connection_id.0),
                                path: AbsolutePathBuf::try_from(dir.path().to_path_buf())
                                    .expect("absolute temp path"),
                            },
                        )
                        .await
                        .expect("watch temp directory");
                }

                let command = &processor.command_exec_processor;
                for connection_id in [closing, sibling] {
                    command.insert_session_for_tests(connection_id).await;
                }

                let process = &processor.process_exec_processor;
                for connection_id in [closing, sibling] {
                    process.insert_session_for_tests(connection_id).await;
                }

                if nonblocking {
                    harness
                        .processor
                        .connection_closed_nonblocking(closing, &harness.session)
                        .await;
                } else {
                    harness
                        .processor
                        .connection_closed(closing, &harness.session)
                        .await;
                }

                assert!(
                    !search.has_session_for_connection_for_tests(closing).await,
                    "search sessions for the closing connection must be cleared"
                );
                assert!(
                    !search.has_pending_for_connection_for_tests(closing).await,
                    "pending search flags for the closing connection must be cleared"
                );
                assert!(
                    !fs.has_watch_for_connection(closing).await,
                    "filesystem watches for the closing connection must be cleared"
                );
                assert!(
                    !command.has_session_for_connection(closing).await,
                    "command exec sessions for the closing connection must be cleared"
                );
                assert!(
                    !process.has_session_for_connection(closing).await,
                    "process exec sessions for the closing connection must be cleared"
                );
                assert!(
                    search.has_session_for_connection_for_tests(sibling).await,
                    "the sibling search session must remain"
                );
                assert!(
                    fs.has_watch_for_connection(sibling).await,
                    "the sibling filesystem watch must remain"
                );
                assert!(
                    command.has_session_for_connection(sibling).await,
                    "the sibling command exec session must remain"
                );
                assert!(
                    process.has_session_for_connection(sibling).await,
                    "the sibling process exec session must remain"
                );
                harness.shutdown().await;
            }
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn path_resume_rejects_the_resolved_thread_while_it_is_closing() -> Result<()> {
    run_current_thread_test_with_stack(
        "path_resume_rejects_the_resolved_thread_while_it_is_closing",
        async {
            let mut harness = TracingHarness::new().await?;
            let stamp = "2026-01-08T12-00-00";
            let thread_id = create_fake_rollout_with_text_elements(
                harness._codex_home.path(),
                stamp,
                "2026-01-08T12:00:00Z",
                "closing path resume fixture",
                Vec::new(),
                Some("mock_provider"),
                None,
            )?;
            let path = app_test_support::rollout_path(
                harness._codex_home.path(),
                stamp,
                &thread_id,
            );
            let resolved_thread_id = protocol::ThreadId::from_string(&thread_id)?;
            harness
                .processor
                .thread_processor
                .pending_thread_unloads_for_tests()
                .lock()
                .await
                .insert(resolved_thread_id);

            let reply = send_thread_request_for_reply(
                &mut harness,
                ClientRequest::ThreadResume {
                    request_id: RequestId::Integer(74_001),
                    params: app_server_protocol::ThreadResumeParams {
                        thread_id: uuid::Uuid::new_v4().to_string(),
                        path: Some(path),
                        ..Default::default()
                    },
                },
                ExpectedThreadReply::Error,
            )
            .await?;
            let error = reply.error.expect("closing path resume must fail");
            assert_eq!(error.code, crate::error_code::INVALID_REQUEST_ERROR_CODE);
            assert!(
                error
                    .message
                    .contains(&format!("thread {thread_id} is closing")),
                "unexpected error: {error:?}"
            );
            let loaded: app_server_protocol::ThreadLoadedListResponse = harness
                .request(
                    ClientRequest::ThreadLoadedList {
                        request_id: RequestId::Integer(74_002),
                        params: app_server_protocol::ThreadLoadedListParams {
                            cursor: None,
                            limit: None,
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert!(
                !loaded.data.iter().any(|id| id == &thread_id),
                "a rejected path resume must not establish live thread state"
            );
            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn thread_unsubscribe_rejects_pending_unload_without_clearing_thread_state() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_unsubscribe_rejects_pending_unload_without_clearing_thread_state",
        async {
            let mut harness = TracingHarness::new().await?;
            let started = harness
                .start_thread(/*request_id*/ 62_000, /*trace*/ None)
                .await;
            let thread_id = protocol::ThreadId::from_string(&started.thread.id)?;
            harness
                .processor
                .thread_processor
                .pending_thread_unloads_for_tests()
                .lock()
                .await
                .insert(thread_id);

            let request = request_from_client_request(ClientRequest::ThreadUnsubscribe {
                request_id: RequestId::Integer(62_001),
                params: ThreadUnsubscribeParams {
                    thread_id: thread_id.to_string(),
                },
            });
            harness
                .processor
                .process_request(
                    TEST_CONNECTION_ID,
                    request,
                    &AppServerTransport::Stdio,
                    Arc::clone(&harness.session),
                )
                .await;

            loop {
                let envelope = tokio::time::timeout(
                    TRACING_TEST_MESSAGE_TIMEOUT,
                    harness.outgoing_rx.recv(),
                )
                .await?
                .ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
                let crate::outgoing_message::OutgoingEnvelope::ToConnection {
                    connection_id,
                    message,
                    ..
                } = envelope
                else {
                    continue;
                };
                if connection_id != TEST_CONNECTION_ID {
                    continue;
                }
                if let crate::outgoing_message::OutgoingMessage::Error(error) = message
                    && error.id == RequestId::Integer(62_001)
                {
                    assert!(
                        error.error.message.contains("is closing"),
                        "unexpected error: {}",
                        error.error.message
                    );
                    break;
                }
            }

            assert!(
                harness
                    .processor
                    .thread_state_manager
                    .existing_thread_state(thread_id)
                    .await
                    .is_some(),
                "closing unsubscribe must not clear the live thread-state entry"
            );
            harness
                .processor
                .thread_processor
                .pending_thread_unloads_for_tests()
                .lock()
                .await
                .remove(&thread_id);
            let response: ThreadUnsubscribeResponse = harness
                .request(
                    ClientRequest::ThreadUnsubscribe {
                        request_id: RequestId::Integer(62_002),
                        params: ThreadUnsubscribeParams {
                            thread_id: thread_id.to_string(),
                        },
                    },
                    /*trace*/ None,
                )
                .await;
            assert_eq!(response.status, ThreadUnsubscribeStatus::Unsubscribed);
            harness.shutdown().await;
            Ok(())
        },
    )
}

#[test]
#[serial(app_server_tracing)]
fn thread_unsubscribe_not_loaded_rejects_pending_unload_without_finalizing_teardown() -> Result<()> {
    run_current_thread_test_with_stack(
        "thread_unsubscribe_not_loaded_rejects_pending_unload_without_finalizing_teardown",
        async {
            let mut harness = TracingHarness::new().await?;
            let thread_id = protocol::ThreadId::new();
            harness
                .processor
                .thread_processor
                .pending_thread_unloads_for_tests()
                .lock()
                .await
                .insert(thread_id);

            let request = request_from_client_request(ClientRequest::ThreadUnsubscribe {
                request_id: RequestId::Integer(62_003),
                params: ThreadUnsubscribeParams {
                    thread_id: thread_id.to_string(),
                },
            });
            harness
                .processor
                .process_request(
                    TEST_CONNECTION_ID,
                    request,
                    &AppServerTransport::Stdio,
                    Arc::clone(&harness.session),
                )
                .await;

            loop {
                let envelope = tokio::time::timeout(
                    TRACING_TEST_MESSAGE_TIMEOUT,
                    harness.outgoing_rx.recv(),
                )
                .await?
                .ok_or_else(|| anyhow::anyhow!("outgoing closed"))?;
                let crate::outgoing_message::OutgoingEnvelope::ToConnection {
                    connection_id,
                    message,
                    ..
                } = envelope
                else {
                    continue;
                };
                if connection_id != TEST_CONNECTION_ID {
                    continue;
                }
                if let crate::outgoing_message::OutgoingMessage::Error(error) = message
                    && error.id == RequestId::Integer(62_003)
                {
                    assert!(error.error.message.contains("is closing"));
                    break;
                }
            }

            assert!(
                harness
                    .processor
                    .thread_processor
                    .pending_thread_unloads_for_tests()
                    .lock()
                    .await
                    .contains(&thread_id),
                "closing unsubscribe must not clear the pending unload marker"
            );
            harness.shutdown().await;
            Ok(())
        },
    )
}
