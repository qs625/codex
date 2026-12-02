use base64::Engine;
use futures::Stream;
use http::HeaderMap;
use http::StatusCode;
use protocol::config_types::ReasoningSummary as ReasoningSummaryConfig;
use protocol::config_types::Verbosity as VerbosityConfig;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::openai_models::ReasoningEffort as ReasoningEffortConfig;
use protocol::protocol::RealtimeAudioFrame;
use protocol::protocol::RealtimeEvent;
use protocol::protocol::RealtimeOutputModality;
use protocol::protocol::RealtimeVoice;
use protocol::protocol::SessionSource;
use protocol::protocol::W3cTraceContext;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Result as JsonResult;
use serde_json::Value;
use serde_json::json;
use serde_json::to_value;
pub use session_telemetry_api::ResponseEvent;
pub use session_telemetry_api::SseEventTelemetry;
pub use session_telemetry_api::WebsocketEventTelemetry;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::OnceLock;
use std::task::Context;
use std::task::Poll;
use std::time::Duration;
use transport_client_types::RequestTelemetry;

use crate::ProviderCapabilities;

mod api_bridge;
mod arc_monitor;
mod error;
pub mod rate_limits;
mod response_debug_context;

pub use api_bridge::attach_model_input_source;
pub use api_bridge::map_api_error;
pub use arc_monitor::ArcMonitorChatMessage;
pub use arc_monitor::ArcMonitorEvidence;
pub use arc_monitor::ArcMonitorMetadata;
pub use arc_monitor::ArcMonitorPolicies;
pub use arc_monitor::ArcMonitorRequest;
pub use arc_monitor::ArcMonitorResult;
pub use arc_monitor::ArcMonitorResultOutcome;
pub use arc_monitor::ArcMonitorRiskLevel;
pub use arc_monitor::build_arc_monitor_request;
pub use error::ApiError;
pub use error::attach_invalid_model_input_source;
pub use error::extract_response_debug_context_from_api_error;
pub use error::parse_invalid_model_input_error;
pub use error::telemetry_api_error_message;
pub use rate_limits::parse_all_rate_limits;
pub use rate_limits::parse_default_rate_limit;
pub use rate_limits::parse_promo_message;
pub use rate_limits::parse_rate_limit_event;
pub use rate_limits::parse_rate_limit_for_limit;
pub use response_debug_context::ResponseDebugContext;
pub use response_debug_context::extract_response_debug_context;
pub use response_debug_context::telemetry_transport_error_message;

pub const WS_REQUEST_HEADER_TRACEPARENT_CLIENT_METADATA_KEY: &str = "ws_request_header_traceparent";
pub const WS_REQUEST_HEADER_TRACESTATE_CLIENT_METADATA_KEY: &str = "ws_request_header_tracestate";
pub const X_RESPONSESAPI_INCLUDE_TIMING_METRICS_HEADER: &str =
    "x-responsesapi-include-timing-metrics";

pub fn decoded_realtime_audio_samples_per_channel(frame: &RealtimeAudioFrame) -> Option<u32> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&frame.data)
        .ok()?;
    let channels = usize::from(frame.num_channels.max(1));
    let samples = bytes.len().checked_div(2)?.checked_div(channels)?;
    u32::try_from(samples).ok()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Compression {
    #[default]
    None,
    Zstd,
}

#[derive(Default)]
pub struct ResponsesOptions {
    pub session_id: Option<String>,
    pub thread_id: Option<String>,
    pub session_source: Option<SessionSource>,
    pub extra_headers: HeaderMap,
    pub compression: Compression,
    pub turn_state: Option<Arc<OnceLock<String>>>,
    /// Optional serialized request-body byte limit. `None` disables the guard,
    /// which is the default and keeps existing behaviour.
    pub max_request_bytes: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
pub enum ChatCompletionsPath {
    AppendChatCompletions,
    FullEndpoint,
}

impl ChatCompletionsPath {
    pub fn as_path(self) -> &'static str {
        match self {
            Self::AppendChatCompletions => "chat/completions",
            Self::FullEndpoint => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeEventParser {
    V1,
    RealtimeV2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeSessionMode {
    Conversational,
    Transcription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealtimeSessionConfig {
    pub instructions: String,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub event_parser: RealtimeEventParser,
    pub session_mode: RealtimeSessionMode,
    pub output_modality: RealtimeOutputModality,
    pub voice: RealtimeVoice,
}

const REALTIME_AUDIO_SAMPLE_RATE: u32 = 24_000;
const REALTIME_V2_OUTPUT_MODALITY_AUDIO: &str = "audio";
const REALTIME_V2_OUTPUT_MODALITY_TEXT: &str = "text";
const REALTIME_V2_TOOL_CHOICE: &str = "auto";
const REALTIME_V2_BACKGROUND_AGENT_TOOL_NAME: &str = "background_agent";
const REALTIME_V2_BACKGROUND_AGENT_TOOL_DESCRIPTION: &str = "Send a user request to the background agent. Use this as the default action. Do not rephrase the user's ask or rewrite it in your own words; pass along the user's own words. If the background agent is idle, this starts a new task and returns the final result to the user. If the background agent is already working on a task, this sends the request as guidance to steer that previous task. If the user asks to do something next, later, after this, or once current work finishes, call this tool so the work is actually queued instead of merely promising to do it later.";
const REALTIME_V2_SILENCE_TOOL_NAME: &str = "remain_silent";
const REALTIME_V2_SILENCE_TOOL_DESCRIPTION: &str = "Call this when the best response is to say nothing. Use it instead of speaking after hidden system/control messages, after background agent updates in silent modes, or whenever acknowledging aloud would be distracting. This tool has no user-visible effect.";
const REALTIME_V2_INPUT_TRANSCRIPTION_MODEL: &str = "gpt-4o-mini-transcribe";
const REALTIME_V2_TRANSCRIPTION_SESSION_MODEL: &str = "gpt-realtime-whisper";

#[derive(Debug, Clone, Serialize)]
struct SessionUpdateSessionWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(rename = "type")]
    r#type: SessionTypeWire,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_modalities: Option<Vec<String>>,
    audio: SessionAudioWire,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<SessionFunctionToolWire>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum SessionTypeWire {
    Quicksilver,
    Realtime,
    Transcription,
}

#[derive(Debug, Clone, Serialize)]
struct SessionAudioWire {
    input: SessionAudioInputWire,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<SessionAudioOutputWire>,
}

#[derive(Debug, Clone, Serialize)]
struct SessionAudioInputWire {
    format: SessionAudioFormatWire,
    #[serde(skip_serializing_if = "Option::is_none")]
    noise_reduction: Option<SessionNoiseReductionWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transcription: Option<SessionInputAudioTranscriptionWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn_detection: Option<SessionTurnDetectionWire>,
}

#[derive(Debug, Clone, Serialize)]
struct SessionInputAudioTranscriptionWire {
    model: String,
}

#[derive(Debug, Clone, Serialize)]
struct SessionAudioFormatWire {
    #[serde(rename = "type")]
    r#type: AudioFormatTypeWire,
    rate: u32,
}

#[derive(Debug, Clone, Copy, Serialize)]
enum AudioFormatTypeWire {
    #[serde(rename = "audio/pcm")]
    AudioPcm,
}

#[derive(Debug, Clone, Serialize)]
struct SessionAudioOutputWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<SessionAudioOutputFormatWire>,
    voice: RealtimeVoice,
}

#[derive(Debug, Clone, Serialize)]
struct SessionNoiseReductionWire {
    #[serde(rename = "type")]
    r#type: NoiseReductionTypeWire,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum NoiseReductionTypeWire {
    NearField,
}

#[derive(Debug, Clone, Serialize)]
struct SessionTurnDetectionWire {
    #[serde(rename = "type")]
    r#type: TurnDetectionTypeWire,
    interrupt_response: bool,
    create_response: bool,
    silence_duration_ms: u32,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum TurnDetectionTypeWire {
    ServerVad,
}

#[derive(Debug, Clone, Serialize)]
struct SessionAudioOutputFormatWire {
    #[serde(rename = "type")]
    r#type: AudioFormatTypeWire,
    rate: u32,
}

#[derive(Debug, Clone, Serialize)]
struct SessionFunctionToolWire {
    #[serde(rename = "type")]
    r#type: SessionToolTypeWire,
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum SessionToolTypeWire {
    Function,
}

fn normalized_session_mode(
    event_parser: RealtimeEventParser,
    session_mode: RealtimeSessionMode,
) -> RealtimeSessionMode {
    match event_parser {
        RealtimeEventParser::V1 => RealtimeSessionMode::Conversational,
        RealtimeEventParser::RealtimeV2 => session_mode,
    }
}

fn session_accepts_top_level_model(
    event_parser: RealtimeEventParser,
    session_mode: RealtimeSessionMode,
) -> bool {
    match normalized_session_mode(event_parser, session_mode) {
        RealtimeSessionMode::Conversational => true,
        RealtimeSessionMode::Transcription => false,
    }
}

fn session_update_session_wire(
    event_parser: RealtimeEventParser,
    instructions: String,
    session_mode: RealtimeSessionMode,
    output_modality: RealtimeOutputModality,
    voice: RealtimeVoice,
) -> SessionUpdateSessionWire {
    let session_mode = normalized_session_mode(event_parser, session_mode);
    match event_parser {
        RealtimeEventParser::V1 => SessionUpdateSessionWire {
            id: None,
            r#type: SessionTypeWire::Quicksilver,
            model: None,
            instructions: Some(instructions),
            output_modalities: None,
            audio: SessionAudioWire {
                input: SessionAudioInputWire {
                    format: SessionAudioFormatWire {
                        r#type: AudioFormatTypeWire::AudioPcm,
                        rate: REALTIME_AUDIO_SAMPLE_RATE,
                    },
                    noise_reduction: None,
                    transcription: None,
                    turn_detection: None,
                },
                output: Some(SessionAudioOutputWire {
                    format: None,
                    voice,
                }),
            },
            tools: None,
            tool_choice: None,
        },
        RealtimeEventParser::RealtimeV2 => match session_mode {
            RealtimeSessionMode::Conversational => SessionUpdateSessionWire {
                id: None,
                r#type: SessionTypeWire::Realtime,
                model: None,
                instructions: Some(instructions),
                output_modalities: Some(vec![output_modality_value(output_modality).to_string()]),
                audio: SessionAudioWire {
                    input: SessionAudioInputWire {
                        format: SessionAudioFormatWire {
                            r#type: AudioFormatTypeWire::AudioPcm,
                            rate: REALTIME_AUDIO_SAMPLE_RATE,
                        },
                        noise_reduction: Some(SessionNoiseReductionWire {
                            r#type: NoiseReductionTypeWire::NearField,
                        }),
                        transcription: Some(SessionInputAudioTranscriptionWire {
                            model: REALTIME_V2_INPUT_TRANSCRIPTION_MODEL.to_string(),
                        }),
                        turn_detection: Some(SessionTurnDetectionWire {
                            r#type: TurnDetectionTypeWire::ServerVad,
                            interrupt_response: true,
                            create_response: true,
                            silence_duration_ms: 500,
                        }),
                    },
                    output: Some(SessionAudioOutputWire {
                        format: Some(SessionAudioOutputFormatWire {
                            r#type: AudioFormatTypeWire::AudioPcm,
                            rate: REALTIME_AUDIO_SAMPLE_RATE,
                        }),
                        voice,
                    }),
                },
                tools: Some(vec![
                    SessionFunctionToolWire {
                        r#type: SessionToolTypeWire::Function,
                        name: REALTIME_V2_BACKGROUND_AGENT_TOOL_NAME.to_string(),
                        description: REALTIME_V2_BACKGROUND_AGENT_TOOL_DESCRIPTION.to_string(),
                        parameters: json!({
                            "type": "object",
                            "properties": {
                                "prompt": {
                                    "type": "string",
                                    "description": "The user request to delegate to the background agent."
                                }
                            },
                            "required": ["prompt"],
                            "additionalProperties": false
                        }),
                    },
                    SessionFunctionToolWire {
                        r#type: SessionToolTypeWire::Function,
                        name: REALTIME_V2_SILENCE_TOOL_NAME.to_string(),
                        description: REALTIME_V2_SILENCE_TOOL_DESCRIPTION.to_string(),
                        parameters: json!({
                            "type": "object",
                            "properties": {},
                            "additionalProperties": false
                        }),
                    },
                ]),
                tool_choice: Some(REALTIME_V2_TOOL_CHOICE.to_string()),
            },
            RealtimeSessionMode::Transcription => SessionUpdateSessionWire {
                id: None,
                r#type: SessionTypeWire::Transcription,
                model: None,
                instructions: None,
                output_modalities: None,
                audio: SessionAudioWire {
                    input: SessionAudioInputWire {
                        format: SessionAudioFormatWire {
                            r#type: AudioFormatTypeWire::AudioPcm,
                            rate: REALTIME_AUDIO_SAMPLE_RATE,
                        },
                        noise_reduction: None,
                        transcription: Some(SessionInputAudioTranscriptionWire {
                            model: REALTIME_V2_TRANSCRIPTION_SESSION_MODEL.to_string(),
                        }),
                        turn_detection: None,
                    },
                    output: None,
                },
                tools: None,
                tool_choice: None,
            },
        },
    }
}

fn output_modality_value(output_modality: RealtimeOutputModality) -> &'static str {
    match output_modality {
        RealtimeOutputModality::Text => REALTIME_V2_OUTPUT_MODALITY_TEXT,
        RealtimeOutputModality::Audio => REALTIME_V2_OUTPUT_MODALITY_AUDIO,
    }
}

pub fn session_update_session_json(config: RealtimeSessionConfig) -> JsonResult<Value> {
    let RealtimeSessionConfig {
        instructions,
        model,
        session_id,
        event_parser,
        session_mode,
        output_modality,
        voice,
    } = config;
    let mut session = session_update_session_wire(
        event_parser,
        instructions,
        session_mode,
        output_modality,
        voice,
    );
    session.id = session_id;
    if session_accepts_top_level_model(event_parser, session_mode) {
        session.model = model;
    }
    to_value(session)
}

/// Answer from creating a WebRTC Realtime call.
///
/// `sdp` configures the peer connection. `call_id` is parsed from the response `Location` header
/// and is later used by the server-side sideband WebSocket to join this exact call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealtimeCallResponse {
    pub sdp: String,
    pub call_id: String,
}

/// Close frame information captured by a handshake probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponsesWebsocketClose {
    /// WebSocket close code returned by the server.
    pub code: String,
    /// Human-readable close reason returned by the server.
    pub reason: String,
}

/// Result of a handshake-only Responses WebSocket probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponsesWebsocketProbe {
    /// Redacted by callers before displaying or serializing support reports.
    pub url: String,
    /// HTTP status returned by the successful WebSocket upgrade.
    pub status: StatusCode,
    /// Whether the server reported reasoning support in the upgrade response.
    pub reasoning_included: bool,
    /// Whether the server returned a model catalog ETag in the upgrade response.
    pub models_etag_present: bool,
    /// Whether the server returned a server-selected model in the upgrade response.
    pub server_model_present: bool,
    /// Close frame received immediately after upgrade, when one arrives quickly.
    pub immediate_close: Option<ResponsesWebsocketClose>,
}

/// Generic telemetry for Responses SSE transport.
pub trait SseTelemetry: Send + Sync {
    fn on_sse_poll(&self, event: Option<&SseEventTelemetry>, duration: Duration);
    fn usage_attempt(&self) -> Option<std::sync::Arc<dyn crate::ModelUsageAttempt>> { None }
    /// Snapshot of the concrete HTTP attempt that produced this response stream.
    /// Independent of optional usage observation; never allocates an identity.
    fn provider_attempt_context(&self) -> Option<ProviderAttemptContext> { None }
}

/// Telemetry for Responses WebSocket transport.
pub trait WebsocketTelemetry: Send + Sync {
    fn on_ws_request(
        &self,
        context: ProviderAttemptContext,
        duration: Duration,
        error: Option<&ApiError>,
        connection_reused: bool,
    );

    fn on_ws_event(&self, event: Option<&WebsocketEventTelemetry>, duration: Duration);
}

/// Immutable attribution for one concrete provider send.
///
/// The logical request id remains stable across reconnects and fallback. The
/// send ordinal is assigned immediately before a websocket frame is handed to
/// the transport, preventing cached connections from inheriting the previous
/// request's attribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderAttemptContext {
    pub logical_request_id: u64,
    pub send_ordinal: u64,
}

pub type ApiRuntimeFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub struct CompactionOutput {
    pub output: Vec<ResponseItem>,
    pub source_usage: protocol::protocol::SourceTokenUsage,
}

type ApiResponseStreamItem = Result<ResponseEvent, ApiError>;

/// Stream of Responses API events plus the upstream request id captured from the transport.
///
/// Implementations construct this from their concrete transport stream. Consumers should not depend
/// on the transport channel type.
pub struct ResponseStream {
    inner: Pin<Box<dyn Stream<Item = ApiResponseStreamItem> + Send>>,
    upstream_request_id: Option<String>,
}

impl ResponseStream {
    pub fn new<S>(stream: S, upstream_request_id: Option<String>) -> Self
    where
        S: Stream<Item = ApiResponseStreamItem> + Send + 'static,
    {
        Self {
            inner: Box::pin(stream),
            upstream_request_id,
        }
    }

    pub fn upstream_request_id(&self) -> Option<&str> {
        self.upstream_request_id.as_deref()
    }
}

impl Stream for ResponseStream {
    type Item = ApiResponseStreamItem;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

impl Unpin for ResponseStream {}

/// Runtime capability for an established Responses WebSocket connection.
///
/// Concrete implementations own transport details such as tungstenite streams, background pump
/// tasks, and request serialization. Consumers use this trait to send Responses API frames and read
/// the typed event stream without depending on the concrete websocket runtime crate.
pub trait ResponsesWebsocketConnectionRuntime: Send + Sync {
    fn is_closed(&self) -> ApiRuntimeFuture<'_, bool>;

    fn send_response_processed(
        &self,
        response_id: String,
    ) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;

    fn stream_request(
        &self,
        request: FinalizedResponsesWsRequest,
        connection_reused: bool,
        context: ProviderAttemptContext,
        usage_attempt: Option<Arc<dyn crate::ModelUsageAttempt>>,
    ) -> ApiRuntimeFuture<'_, Result<ResponseStream, ApiError>>;
}

/// Request for opening a Responses WebSocket connection through a configured runtime client.
pub struct ResponsesWebsocketConnectRequest {
    pub extra_headers: HeaderMap,
    pub default_headers: HeaderMap,
    pub turn_state: Option<Arc<OnceLock<String>>>,
    pub telemetry: Option<Arc<dyn WebsocketTelemetry>>,
}

/// Runtime capability for opening a Responses WebSocket connection.
///
/// Implementations own URL construction, auth header application, TLS/custom-CA policy, and
/// concrete WebSocket transport setup. Consumers should depend on this trait instead of the
/// concrete WebSocket client method shape.
pub trait ResponsesWebsocketConnectorRuntime: Send + Sync {
    fn connect(
        &self,
        request: ResponsesWebsocketConnectRequest,
    ) -> ApiRuntimeFuture<'_, Result<Box<dyn ResponsesWebsocketConnectionRuntime>, ApiError>>;
}

/// Request for opening a realtime WebSocket connection through a configured runtime client.
pub struct RealtimeWebsocketConnectRuntimeRequest {
    pub session_config: RealtimeSessionConfig,
    pub extra_headers: HeaderMap,
    pub default_headers: HeaderMap,
}

/// Request for joining an existing WebRTC realtime call through its sideband WebSocket.
pub struct RealtimeWebrtcSidebandConnectRuntimeRequest {
    pub session_config: RealtimeSessionConfig,
    pub call_id: String,
    pub extra_headers: HeaderMap,
    pub default_headers: HeaderMap,
}

/// Runtime capability for opening realtime WebSocket connections.
///
/// Implementations own URL construction, custom CA/TLS setup, retries, and concrete WebSocket
/// transport details. Consumers provide typed session configuration and headers, then use
/// transport-neutral connection handles.
pub trait RealtimeWebsocketClientRuntime: Send + Sync {
    fn connect(
        &self,
        request: RealtimeWebsocketConnectRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<Box<dyn RealtimeWebsocketConnectionRuntime>, ApiError>>;

    fn connect_webrtc_sideband(
        &self,
        request: RealtimeWebrtcSidebandConnectRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<Box<dyn RealtimeWebsocketConnectionRuntime>, ApiError>>;
}

/// Runtime capability for an established realtime WebSocket connection.
///
/// Implementations expose cheap cloneable writer/event handles while keeping concrete transport
/// channels, pump tasks, and protocol framing inside the API runtime implementation crate.
pub trait RealtimeWebsocketConnectionRuntime: Send + Sync {
    fn writer(&self) -> Arc<dyn RealtimeWebsocketWriterRuntime>;

    fn events(&self) -> Arc<dyn RealtimeWebsocketEventsRuntime>;
}

/// Runtime capability for sending realtime WebSocket messages.
///
/// Implementations encode version-specific payloads and own concrete WebSocket send behavior.
pub trait RealtimeWebsocketWriterRuntime: Send + Sync {
    fn send_audio_frame(
        &self,
        frame: RealtimeAudioFrame,
    ) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;

    fn send_conversation_item_create(
        &self,
        text: String,
    ) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;

    fn send_conversation_function_call_output(
        &self,
        call_id: String,
        output_text: String,
    ) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;

    fn send_response_create(&self) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;

    fn send_payload(&self, payload: String) -> ApiRuntimeFuture<'_, Result<(), ApiError>>;
}

/// Runtime capability for receiving typed realtime WebSocket events.
///
/// Implementations own parsing, transcript state, and transport close/error classification.
pub trait RealtimeWebsocketEventsRuntime: Send + Sync {
    fn next_event(&self) -> ApiRuntimeFuture<'_, Result<Option<RealtimeEvent>, ApiError>>;
}

/// Request for executing the compaction endpoint through a configured runtime client.
pub struct CompactInputRuntimeRequest<'a> {
    pub input: &'a CompactionInput<'a>,
    pub extra_headers: HeaderMap,
    pub request_telemetry: Option<Arc<dyn RequestTelemetry>>,
}

/// Request for executing the memory summarize endpoint through a configured runtime client.
pub struct MemorySummarizeRuntimeRequest<'a> {
    pub input: &'a MemorySummarizeInput,
    pub extra_headers: HeaderMap,
    pub request_telemetry: Option<Arc<dyn RequestTelemetry>>,
}

/// Request for executing a Chat Completions-compatible endpoint through a configured runtime
/// client.
pub struct ChatCompletionsRuntimeRequest {
    pub request: ResponsesApiRequest,
    pub extra_headers: HeaderMap,
    pub path: ChatCompletionsPath,
    pub request_telemetry: Option<Arc<dyn RequestTelemetry>>,
    /// Optional serialized request-body byte limit for this model.
    pub max_request_bytes: Option<usize>,
}

/// Request for creating a realtime WebRTC call through a configured runtime client.
pub struct RealtimeCallRuntimeRequest {
    pub sdp: String,
    pub session_config: RealtimeSessionConfig,
    pub extra_headers: HeaderMap,
    pub request_telemetry: Option<Arc<dyn RequestTelemetry>>,
}

/// Request for streaming a Responses API request through a configured runtime client.
pub struct ResponsesStreamRuntimeRequest {
    pub request: FinalizedResponsesApiRequest,
    pub options: ResponsesOptions,
    pub request_telemetry: Option<Arc<dyn RequestTelemetry>>,
    pub sse_telemetry: Option<Arc<dyn SseTelemetry>>,
}

/// Request for executing ARC monitor HTTP checks through a configured runtime client.
pub struct ArcMonitorRuntimeRequest {
    pub url: String,
    pub body: Value,
    pub bearer_token: Option<String>,
    pub auth_headers: HeaderMap,
    pub timeout: Duration,
}

/// Transport-neutral ARC monitor HTTP response.
pub struct ArcMonitorRuntimeResponse {
    pub status: StatusCode,
    pub body_text: String,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Reasoning {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<ReasoningEffortConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<ReasoningSummaryConfig>,
}

#[derive(Debug, Serialize, Default, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TextFormatType {
    #[default]
    JsonSchema,
}

#[derive(Debug, Serialize, Default, Clone, PartialEq)]
pub struct TextFormat {
    /// Format type used by the OpenAI text controls.
    pub r#type: TextFormatType,
    /// When true, the server is expected to strictly validate responses.
    pub strict: bool,
    /// JSON schema for the desired output.
    pub schema: Value,
    /// Friendly name for the format, used in telemetry/debugging.
    pub name: String,
}

/// Controls the `text` field for the Responses API, combining verbosity and
/// optional JSON schema output formatting.
#[derive(Debug, Serialize, Default, Clone, PartialEq)]
pub struct TextControls {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verbosity: Option<OpenAiVerbosity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormat>,
}

#[derive(Debug, Serialize, Default, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OpenAiVerbosity {
    Low,
    #[default]
    Medium,
    High,
}

impl From<VerbosityConfig> for OpenAiVerbosity {
    fn from(v: VerbosityConfig) -> Self {
        match v {
            VerbosityConfig::Low => OpenAiVerbosity::Low,
            VerbosityConfig::Medium => OpenAiVerbosity::Medium,
            VerbosityConfig::High => OpenAiVerbosity::High,
        }
    }
}

/// Canonical input payload for the compaction endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct CompactionInput<'a> {
    pub model: &'a str,
    pub input: &'a [ResponseItem],
    #[serde(skip_serializing_if = "str::is_empty")]
    pub instructions: &'a str,
    pub tools: Vec<Value>,
    pub parallel_tool_calls: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextControls>,
}

/// Canonical input payload for the memory summarize endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct MemorySummarizeInput {
    pub model: String,
    #[serde(rename = "traces")]
    pub raw_memories: Vec<RawMemory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RawMemory {
    pub id: String,
    pub metadata: RawMemoryMetadata,
    pub items: Vec<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RawMemoryMetadata {
    pub source_path: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct MemorySummarizeOutput {
    #[serde(rename = "trace_summary", alias = "raw_memory")]
    pub raw_memory: String,
    pub memory_summary: String,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct ResponsesApiRequest {
    pub model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    pub input: Vec<ResponseItem>,
    /// Runtime-only mapping from each actual outbound input item to its durable
    /// historical tool transaction. This must stay aligned with `input`.
    #[serde(skip)]
    pub input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
    pub tools: Vec<serde_json::Value>,
    pub tool_choice: String,
    pub parallel_tool_calls: bool,
    pub reasoning: Option<Reasoning>,
    pub store: bool,
    pub stream: bool,
    pub include: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextControls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_metadata: Option<HashMap<String, String>>,
    /// Chat Completions-only completion token cap. This is intentionally skipped for
    /// Responses API serialization and consumed by the chat-completions adapter.
    #[serde(skip)]
    pub chat_completions_max_tokens: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct FinalizedResponsesApiRequest {
    request: ResponsesApiRequest,
    replay_reasoning_content: bool,
    requires_full_history: bool,
    ark_session_cache: Option<ArkSessionCachePlan>,
}

#[derive(Debug, Clone)]
struct ArkSessionCachePlan {
    previous_response_id: Option<String>,
    expire_at: u64,
}

pub struct FinalizedResponsesInputSuffix {
    input: Vec<ResponseItem>,
    input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
}

pub struct FinalizedResponsesWsRequestSuffixError {
    client_metadata: Option<HashMap<String, String>>,
}

impl FinalizedResponsesWsRequestSuffixError {
    pub fn into_client_metadata(self) -> Option<HashMap<String, String>> {
        self.client_metadata
    }
}

impl FinalizedResponsesApiRequest {
    pub fn finalize(request: ResponsesApiRequest) -> Self {
        Self::finalize_with_reasoning_content_replay(request, false)
    }

    pub fn finalize_with_reasoning_content_replay(
        mut request: ResponsesApiRequest,
        replay_reasoning_content: bool,
    ) -> Self {
        make_responses_input_items_compatible(&mut request.input, &mut request.input_sources);
        for item in &mut request.input {
            protocol::models::project_reasoning_item_for_provider(item, replay_reasoning_content);
        }
        assert_eq!(request.input.len(), request.input_sources.len());
        Self {
            request,
            replay_reasoning_content,
            requires_full_history: false,
            ark_session_cache: None,
        }
    }

    pub fn finalize_with_provider_capabilities(
        mut request: ResponsesApiRequest,
        capabilities: ProviderCapabilities,
    ) -> Self {
        make_responses_input_items_compatible(&mut request.input, &mut request.input_sources);
        for item in &mut request.input {
            protocol::models::project_reasoning_item_for_provider(item, capabilities.replay_reasoning_content);
        }
        assert_eq!(request.input.len(), request.input_sources.len());
        Self {
            request,
            replay_reasoning_content: capabilities.replay_reasoning_content,
            requires_full_history: capabilities.requires_full_history,
            ark_session_cache: None,
        }
    }

    /// Explicit Ark HTTP adaptation. The caller retains the canonical full
    /// request for prefix checks; this value describes only the actual send.
    pub fn with_ark_session_cache(
        mut self,
        previous_response_id: Option<String>,
        input_start: usize,
        expire_at: u64,
    ) -> Option<Self> {
        if self.requires_full_history
            || self.request.text.as_ref().is_some_and(|text| text.format.is_some())
            || previous_response_id.as_ref().is_some_and(String::is_empty)
            || (previous_response_id.is_none() && input_start != 0)
        {
            return None;
        }
        let suffix = self.input_suffix(input_start)?;
        self.request.input = suffix.input;
        self.request.input_sources = suffix.input_sources;
        if previous_response_id.is_none() && !self.request.instructions.is_empty() {
            self.request.input.insert(0, ResponseItem::Message {
                id: None,
                role: "system".to_string(),
                content: vec![protocol::models::ContentItem::InputText {
                    text: self.request.instructions.clone(),
                }],
                phase: None,
            });
            self.request.input_sources.insert(0, None);
        }
        self.request.instructions.clear();
        self.request.store = true;
        self.ark_session_cache = Some(ArkSessionCachePlan { previous_response_id, expire_at });
        Some(self)
    }

    pub fn ark_previous_response_id(&self) -> Option<&str> {
        self.ark_session_cache.as_ref()?.previous_response_id.as_deref()
    }

    pub fn as_request(&self) -> &ResponsesApiRequest {
        &self.request
    }

    pub fn input(&self) -> &[ResponseItem] {
        &self.request.input
    }

    pub fn input_sources(&self) -> &[Option<protocol::error::ModelInputItemReference>] {
        &self.request.input_sources
    }

    pub fn replay_reasoning_content(&self) -> bool {
        self.replay_reasoning_content
    }

    pub fn requires_full_history(&self) -> bool {
        self.requires_full_history
    }

    pub fn input_suffix(&self, start: usize) -> Option<FinalizedResponsesInputSuffix> {
        let input = self.request.input.get(start..)?.to_vec();
        let input_sources = self.request.input_sources.get(start..)?.to_vec();
        Some(FinalizedResponsesInputSuffix {
            input,
            input_sources,
        })
    }

    pub fn to_websocket_request(
        &self,
        client_metadata: Option<HashMap<String, String>>,
        generate: Option<bool>,
    ) -> FinalizedResponsesWsRequest {
        let request = &self.request;
        FinalizedResponsesWsRequest::from_finalized(
            ResponsesWsRequest::ResponseCreate(ResponseCreateWsRequest {
                model: request.model.clone(),
                instructions: request.instructions.clone(),
                previous_response_id: None,
                input: request.input.clone(),
                input_sources: request.input_sources.clone(),
                tools: request.tools.clone(),
                tool_choice: request.tool_choice.clone(),
                parallel_tool_calls: request.parallel_tool_calls,
                reasoning: request.reasoning.clone(),
                store: request.store,
                stream: request.stream,
                include: request.include.clone(),
                service_tier: request.service_tier.clone(),
                prompt_cache_key: request.prompt_cache_key.clone(),
                text: request.text.clone(),
                generate,
                client_metadata,
            }),
            self.replay_reasoning_content,
        )
    }

    pub fn to_websocket_request_with_previous_response(
        &self,
        client_metadata: Option<HashMap<String, String>>,
        generate: Option<bool>,
        previous_response_id: String,
        input_start: usize,
    ) -> Result<FinalizedResponsesWsRequest, FinalizedResponsesWsRequestSuffixError> {
        let request = &self.request;
        let Some(input) = request.input.get(input_start..) else {
            return Err(FinalizedResponsesWsRequestSuffixError { client_metadata });
        };
        let Some(input_sources) = request.input_sources.get(input_start..) else {
            return Err(FinalizedResponsesWsRequestSuffixError { client_metadata });
        };
        let input = input.to_vec();
        let input_sources = input_sources.to_vec();
        Ok(FinalizedResponsesWsRequest::from_finalized(
            ResponsesWsRequest::ResponseCreate(ResponseCreateWsRequest {
                model: request.model.clone(),
                instructions: request.instructions.clone(),
                previous_response_id: Some(previous_response_id),
                input,
                input_sources,
                tools: request.tools.clone(),
                tool_choice: request.tool_choice.clone(),
                parallel_tool_calls: request.parallel_tool_calls,
                reasoning: request.reasoning.clone(),
                store: request.store,
                stream: request.stream,
                include: request.include.clone(),
                service_tier: request.service_tier.clone(),
                prompt_cache_key: request.prompt_cache_key.clone(),
                text: request.text.clone(),
                generate,
                client_metadata,
            }),
            self.replay_reasoning_content,
        ))
    }
}

impl Serialize for FinalizedResponsesApiRequest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut value =
            serde_json::to_value(&self.request).map_err(serde::ser::Error::custom)?;
        shape_reasoning_content_for_provider(&mut value, self.replay_reasoning_content);
        if let Some(plan) = &self.ark_session_cache {
            value["caching"] = serde_json::json!({ "type": "enabled" });
            value["expire_at"] = serde_json::Value::from(plan.expire_at);
            if let Some(previous_response_id) = &plan.previous_response_id {
                value["previous_response_id"] = serde_json::Value::String(previous_response_id.clone());
                if let Some(object) = value.as_object_mut() {
                    object.remove("tools");
                }
            }
        }
        value.serialize(serializer)
    }
}

impl From<&ResponsesApiRequest> for ResponseCreateWsRequest {
    fn from(request: &ResponsesApiRequest) -> Self {
        Self {
            model: request.model.clone(),
            instructions: request.instructions.clone(),
            previous_response_id: None,
            input: request.input.clone(),
            input_sources: request.input_sources.clone(),
            tools: request.tools.clone(),
            tool_choice: request.tool_choice.clone(),
            parallel_tool_calls: request.parallel_tool_calls,
            reasoning: request.reasoning.clone(),
            store: request.store,
            stream: request.stream,
            include: request.include.clone(),
            service_tier: request.service_tier.clone(),
            prompt_cache_key: request.prompt_cache_key.clone(),
            text: request.text.clone(),
            generate: None,
            client_metadata: request.client_metadata.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ResponseCreateWsRequest {
    pub model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_response_id: Option<String>,
    pub input: Vec<ResponseItem>,
    /// Runtime-only mapping aligned with the actual websocket `input`.
    #[serde(skip)]
    pub input_sources: Vec<Option<protocol::error::ModelInputItemReference>>,
    pub tools: Vec<Value>,
    pub tool_choice: String,
    pub parallel_tool_calls: bool,
    pub reasoning: Option<Reasoning>,
    pub store: bool,
    pub stream: bool,
    pub include: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextControls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_metadata: Option<HashMap<String, String>>,
}

#[derive(Debug, Serialize)]
pub struct ResponseProcessedWsRequest {
    pub response_id: String,
}

pub fn response_create_client_metadata(
    client_metadata: Option<HashMap<String, String>>,
    trace: Option<&W3cTraceContext>,
) -> Option<HashMap<String, String>> {
    let mut client_metadata = client_metadata.unwrap_or_default();

    if let Some(traceparent) = trace.and_then(|trace| trace.traceparent.as_deref()) {
        client_metadata.insert(
            WS_REQUEST_HEADER_TRACEPARENT_CLIENT_METADATA_KEY.to_string(),
            traceparent.to_string(),
        );
    }
    if let Some(tracestate) = trace.and_then(|trace| trace.tracestate.as_deref()) {
        client_metadata.insert(
            WS_REQUEST_HEADER_TRACESTATE_CLIENT_METADATA_KEY.to_string(),
            tracestate.to_string(),
        );
    }

    (!client_metadata.is_empty()).then_some(client_metadata)
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum ResponsesWsRequest {
    #[serde(rename = "response.create")]
    ResponseCreate(ResponseCreateWsRequest),
    #[serde(rename = "response.processed")]
    ResponseProcessed(ResponseProcessedWsRequest),
}

#[derive(Debug)]
pub struct FinalizedResponsesWsRequest {
    request: ResponsesWsRequest,
    replay_reasoning_content: bool,
}

impl FinalizedResponsesWsRequest {
    pub fn finalize(mut request: ResponsesWsRequest) -> Self {
        if let ResponsesWsRequest::ResponseCreate(payload) = &mut request {
            make_responses_input_items_compatible(&mut payload.input, &mut payload.input_sources);
            for item in &mut payload.input {
                protocol::models::project_reasoning_item_for_provider(item, false);
            }
        }
        Self::from_finalized(request, false)
    }

    fn from_finalized(request: ResponsesWsRequest, replay_reasoning_content: bool) -> Self {
        if let ResponsesWsRequest::ResponseCreate(payload) = &request {
            assert_eq!(payload.input.len(), payload.input_sources.len());
        }
        Self {
            request,
            replay_reasoning_content,
        }
    }

    pub fn response_processed(response_id: String) -> Self {
        Self::from_finalized(
            ResponsesWsRequest::ResponseProcessed(ResponseProcessedWsRequest { response_id }),
            false,
        )
    }

    pub fn input_sources(&self) -> &[Option<protocol::error::ModelInputItemReference>] {
        match &self.request {
            ResponsesWsRequest::ResponseCreate(payload) => &payload.input_sources,
            ResponsesWsRequest::ResponseProcessed(_) => &[],
        }
    }

    pub fn input(&self) -> &[ResponseItem] {
        match &self.request {
            ResponsesWsRequest::ResponseCreate(payload) => &payload.input,
            ResponsesWsRequest::ResponseProcessed(_) => &[],
        }
    }

    pub fn replay_reasoning_content(&self) -> bool {
        self.replay_reasoning_content
    }

    pub fn set_previous_response(
        mut self,
        response_id: String,
        suffix: FinalizedResponsesInputSuffix,
    ) -> Self {
        if let ResponsesWsRequest::ResponseCreate(payload) = &mut self.request {
            payload.previous_response_id = Some(response_id);
            payload.input = suffix.input;
            payload.input_sources = suffix.input_sources;
        }
        self
    }

    pub fn insert_client_metadata(&mut self, key: String, value: String) {
        if let ResponsesWsRequest::ResponseCreate(payload) = &mut self.request {
            payload
                .client_metadata
                .get_or_insert_with(HashMap::new)
                .insert(key, value);
        }
    }

    pub fn previous_response_id(&self) -> Option<&str> {
        match &self.request {
            ResponsesWsRequest::ResponseCreate(payload) => payload.previous_response_id.as_deref(),
            ResponsesWsRequest::ResponseProcessed(_) => None,
        }
    }
}

impl Serialize for FinalizedResponsesWsRequest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut value =
            serde_json::to_value(&self.request).map_err(serde::ser::Error::custom)?;
        shape_reasoning_content_for_provider(&mut value, self.replay_reasoning_content);
        value.serialize(serializer)
    }
}

pub fn shape_reasoning_content_for_provider(
    payload_json: &mut Value,
    replay_reasoning_content: bool,
) {
    if replay_reasoning_content {
        return;
    }
    let Some(Value::Array(items)) = payload_json.get_mut("input") else {
        return;
    };
    for item in items {
        let Some(object) = item.as_object_mut() else {
            continue;
        };
        if object.get("type").and_then(Value::as_str) != Some("reasoning") {
            continue;
        }
        let contains_reasoning_text = object
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|content| {
                content.iter().any(|part| {
                    part.get("type").and_then(Value::as_str) == Some("reasoning_text")
                })
            });
        if contains_reasoning_text {
            object.remove("content");
        }
    }
}

fn make_responses_input_items_compatible(
    input: &mut Vec<ResponseItem>,
    sources: &mut Vec<Option<protocol::error::ModelInputItemReference>>,
) {
    if sources.len() != input.len() {
        *sources = vec![None; input.len()];
    }
    let (compatible_input, compatible_sources): (Vec<_>, Vec<_>) = input
        .drain(..)
        .zip(sources.drain(..))
        .filter_map(|(item, source)| {
            responses_compatible_input_item(item).map(|item| (item, source))
        })
        .unzip();
    *input = compatible_input;
    *sources = compatible_sources;
}

fn responses_compatible_input_item(item: ResponseItem) -> Option<ResponseItem> {
    match item {
        item @ ResponseItem::CodeModeCellNotification { .. } => {
            Some(protocol::models::code_mode_cell_notification_message(item))
        }
        ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::WorkflowRunProgress { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::InterAgentCommunication { .. }
        | ResponseItem::ThreadGoalUpdate { .. } => Some(internal_event_message(item)),
        ResponseItem::ModelContextQuarantine {
            target,
            reason,
            error_code,
            error_param,
        } => Some(protocol::models::model_context_quarantine_notice(
            &target,
            &reason,
            error_code.as_deref(),
            error_param.as_deref(),
        )),
        ResponseItem::McpInput { input, .. } => Some(input.to_response_item()),
        ResponseItem::ContextCompaction { .. } | ResponseItem::Other => None,
        item => Some(item),
    }
}

fn internal_event_message(item: ResponseItem) -> ResponseItem {
    let item_json = serde_json::to_string(&item).unwrap_or_else(|_| format!("{item:?}"));
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: format!(
                "Codex recorded this internal event in conversation history:\n{item_json}"
            ),
        }],
        phase: None,
    }
}

pub fn create_text_param_for_request(
    verbosity: Option<VerbosityConfig>,
    output_schema: &Option<Value>,
    output_schema_strict: bool,
) -> Option<TextControls> {
    if verbosity.is_none() && output_schema.is_none() {
        return None;
    }

    Some(TextControls {
        verbosity: verbosity.map(std::convert::Into::into),
        format: output_schema.as_ref().map(|schema| TextFormat {
            r#type: TextFormatType::JsonSchema,
            strict: output_schema_strict,
            schema: schema.clone(),
            name: "codex_output_schema".to_string(),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_responses_adapter_keeps_cell_images_and_source_alignment() {
        let item = ResponseItem::CodeModeCellNotification {
            id: Some("origin:call:cell:1".into()),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: vec![
                ContentItem::InputText { text: "before".into() },
                ContentItem::InputImage { image_url: "data:image/png;base64,AA==".into(), detail: None },
                ContentItem::InputText { text: "after".into() },
            ],
        };
        let mut input = vec![item];
        let mut sources = vec![None];
        make_responses_input_items_compatible(&mut input, &mut sources);
        assert_eq!(sources, vec![None]);
        let ResponseItem::Message { role, content, .. } = &input[0] else {
            panic!("expected normal message");
        };
        assert_eq!(role, "user");
        assert_eq!(content[1], ContentItem::InputText { text: "before".into() });
        assert!(matches!(&content[2], ContentItem::InputImage { image_url, .. } if image_url == "data:image/png;base64,AA=="));
        assert_eq!(content[3], ContentItem::InputText { text: "after".into() });
    }
    use pretty_assertions::assert_eq;
    use protocol::config_types::Verbosity;
    use protocol::error::ModelInputItemKind;
    use protocol::error::ModelInputItemReference;
    use protocol::models::ReasoningItemContent;

    fn responses_request(input: Vec<ResponseItem>) -> ResponsesApiRequest {
        ResponsesApiRequest {
            model: "gpt-test".to_string(),
            instructions: String::new(),
            input,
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

    fn source(call_id: &str) -> ModelInputItemReference {
        ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: call_id.to_string(),
        }
    }

    fn reasoning_text(text: &str) -> ResponseItem {
        ResponseItem::Reasoning {
            id: "reasoning-1".to_string(),
            summary: Vec::new(),
            content: Some(vec![ReasoningItemContent::ReasoningText {
                text: text.to_string(),
            }]),
            encrypted_content: None,
        }
    }

    #[test]
    fn deepseek_incoming_agent_messages_are_user_input_in_finalized_http_and_websocket() {
        use protocol::AgentPath;
        use protocol::protocol::InterAgentCommunication;
        use protocol::protocol::InterAgentContentPart;
        use protocol::protocol::InterAgentOperation;

        // A fresh child has no model output or reasoning to replay. A received
        // spawn instruction must not impersonate such an assistant output.
        for operation in [
            InterAgentOperation::SpawnAgent,
            InterAgentOperation::FollowupTask,
            InterAgentOperation::SendMessage,
            InterAgentOperation::ChildCompletion,
            InterAgentOperation::Unknown,
        ] {
            let text = InterAgentCommunication::new(
                AgentPath::root(),
                AgentPath::root().join("worker").expect("child path"),
                Vec::new(),
                "fixture incoming communication".to_string(),
                operation,
            );
            for communication in [
                text.clone(),
                text.with_content_parts(vec![InterAgentContentPart::Text {
                    text: "fixture incoming communication".to_string(),
                }]),
            ] {
                let durable = serde_json::to_value(&communication).expect("durable communication");
                let input = communication.to_response_input_item().into();
                let mut request = responses_request(vec![input]);
                request.model = "deepseek-flash".to_string();
                request.reasoning = Some(Reasoning {
                    effort: Some(ReasoningEffortConfig::High),
                    summary: None,
                });
                let finalized = FinalizedResponsesApiRequest::finalize_with_provider_capabilities(
                    request,
                    ProviderCapabilities {
                        replay_reasoning_content: true,
                        requires_full_history: true,
                        ..ProviderCapabilities::default()
                    },
                );
                assert!(finalized.replay_reasoning_content());
                assert!(finalized.requires_full_history());
                for wire in [
                    serde_json::to_value(&finalized).expect("HTTP request"),
                    serde_json::to_value(finalized.to_websocket_request(None, None))
                        .expect("WebSocket request"),
                ] {
                    assert_eq!(wire["reasoning"]["effort"], "high");
                    let items = wire["input"].as_array().expect("input");
                    assert_eq!(items.len(), 1);
                    assert_eq!(items[0]["role"], "user");
                    assert_eq!(items[0]["content"][0]["type"], "input_text");
                    assert!(items[0].get("phase").is_none() || items[0]["phase"].is_null());
                    assert!(items[0].get("reasoning_text").is_none());
                    assert_ne!(items[0]["type"], "reasoning");
                }
                assert_eq!(
                    serde_json::to_value(&communication).expect("durable communication after projection"),
                    durable,
                );
            }
        }
    }

    #[test]
    fn response_item_serialization_preserves_reasoning_text_for_durable_history() {
        let item = reasoning_text("think before tool");
        let serialized = serde_json::to_value(&item).expect("serialize reasoning");
        let restored: ResponseItem =
            serde_json::from_value(serialized.clone()).expect("restore reasoning");

        assert_eq!(
            serialized["content"],
            serde_json::json!([{
                "type": "reasoning_text",
                "text": "think before tool"
            }])
        );
        let ResponseItem::Reasoning {
            summary,
            content,
            encrypted_content,
            ..
        } = restored
        else {
            panic!("restored reasoning item");
        };
        assert!(summary.is_empty());
        assert_eq!(
            content,
            Some(vec![ReasoningItemContent::ReasoningText {
                text: "think before tool".to_string(),
            }])
        );
        assert_eq!(encrypted_content, None);
    }

    #[test]
    fn finalized_requests_shape_reasoning_for_provider_contract() {
        let mut item = reasoning_text("deepseek reasoning");
        if let ResponseItem::Reasoning { encrypted_content, .. } = &mut item {
            *encrypted_content = Some("x".repeat(38));
        }
        let deepseek = FinalizedResponsesApiRequest::finalize_with_provider_capabilities(
            responses_request(vec![item]),
            ProviderCapabilities {
                replay_reasoning_content: true,
                requires_full_history: true,
                ..ProviderCapabilities::default()
            },
        );
        let openai = FinalizedResponsesApiRequest::finalize(responses_request(vec![
            reasoning_text("openai reasoning"),
        ]));

        assert!(deepseek.requires_full_history());
        assert!(!openai.requires_full_history());
        let deepseek_json = serde_json::to_value(deepseek).expect("serialize deepseek request");
        let openai_json = serde_json::to_value(openai).expect("serialize openai request");

        assert_eq!(
            deepseek_json["input"][0]["content"][0]["text"],
            "deepseek reasoning"
        );
        assert_eq!(deepseek_json["input"][0]["encrypted_content"], "x".repeat(38));
        assert!(openai_json["input"][0].get("content").is_none());
    }

    #[test]
    fn reasoning_replay_shaping_applies_to_explicit_websocket_suffix() {
        let reasoning = reasoning_text("suffix reasoning");
        let tool_call = ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };
        let finalized = FinalizedResponsesApiRequest::finalize_with_reasoning_content_replay(
            responses_request(vec![reasoning, tool_call]),
            true,
        );

        let websocket = match finalized.to_websocket_request_with_previous_response(
            None,
            None,
            "response-1".to_string(),
            0,
        ) {
            Ok(request) => request,
            Err(_) => panic!("valid suffix"),
        };
        let serialized = serde_json::to_value(websocket).expect("serialize websocket request");

        assert_eq!(serialized["previous_response_id"], "response-1");
        assert_eq!(
            serialized["input"][0]["content"][0],
            serde_json::json!({
                "type": "reasoning_text",
                "text": "suffix reasoning"
            })
        );
        assert_eq!(serialized["input"][1]["type"], "function_call");
    }

    #[test]
    fn openai_websocket_full_and_previous_response_suffix_omit_reasoning_text() {
        let finalized = FinalizedResponsesApiRequest::finalize(responses_request(vec![
            reasoning_text("openai websocket reasoning"),
        ]));

        let full =
            serde_json::to_value(finalized.to_websocket_request(None, None))
                .expect("serialize full websocket request");
        let suffix_request = match finalized.to_websocket_request_with_previous_response(
            None,
            None,
            "response-1".to_string(),
            0,
        ) {
            Ok(request) => request,
            Err(_) => panic!("valid suffix"),
        };
        let suffix =
            serde_json::to_value(suffix_request).expect("serialize suffix websocket request");

        assert!(full["input"][0].get("content").is_none());
        assert!(suffix["input"][0].get("content").is_none());
    }

    #[test]
    fn finalized_request_filters_input_and_keeps_sources_aligned() {
        let call = ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };
        let mut request = responses_request(vec![ResponseItem::Other, call.clone()]);
        request.input_sources = vec![None, Some(source("call-1"))];

        let finalized = FinalizedResponsesApiRequest::finalize(request);

        assert_eq!(finalized.input(), &[call]);
        assert_eq!(finalized.input_sources(), &[Some(source("call-1"))]);
    }

    #[test]
    fn finalized_request_normalizes_mismatched_sources_before_filtering() {
        let mut request = responses_request(vec![
            ResponseItem::Other,
            ResponseItem::ContextCompaction {
                encrypted_content: None,
            },
        ]);
        request.input_sources = vec![Some(source("stale"))];

        let finalized = FinalizedResponsesApiRequest::finalize(request);

        assert!(finalized.input().is_empty());
        assert!(finalized.input_sources().is_empty());
    }

    #[test]
    fn finalized_request_serializes_like_compatible_raw_request() {
        let request = responses_request(vec![ResponseItem::Other]);
        let compatible_raw = responses_request(Vec::new());

        let finalized_json = serde_json::to_value(FinalizedResponsesApiRequest::finalize(request))
            .expect("serialize finalized request");
        let raw_json =
            serde_json::to_value(compatible_raw).expect("serialize compatible raw request");

        assert_eq!(finalized_json, raw_json);
    }

    #[test]
    fn finalized_websocket_suffix_keeps_sources_aligned() {
        let finalized = FinalizedResponsesApiRequest::finalize(responses_request(Vec::new()));
        let call = ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };

        let websocket = finalized
            .to_websocket_request(None, None)
            .set_previous_response(
                "response-1".to_string(),
                FinalizedResponsesApiRequest::finalize({
                    let mut request = responses_request(vec![call.clone()]);
                    request.input_sources = vec![Some(source("call-1"))];
                    request
                })
                .input_suffix(0)
                .expect("valid finalized suffix"),
            );

        assert_eq!(websocket.previous_response_id(), Some("response-1"));
        assert_eq!(websocket.input(), &[call]);
        assert_eq!(websocket.input_sources(), &[Some(source("call-1"))]);
    }

    #[test]
    fn finalized_websocket_previous_response_constructs_actual_suffix_directly() {
        let first = ResponseItem::FunctionCall {
            id: None,
            name: "first".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };
        let second = ResponseItem::FunctionCall {
            id: None,
            name: "second".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-2".to_string(),
        };
        let mut request = responses_request(vec![first, second.clone()]);
        request.input_sources = vec![Some(source("call-1")), Some(source("call-2"))];
        let finalized = FinalizedResponsesApiRequest::finalize(request);
        let metadata = HashMap::from([("request".to_string(), "metadata".to_string())]);

        let websocket = match finalized.to_websocket_request_with_previous_response(
            Some(metadata.clone()),
            Some(false),
            "response-1".to_string(),
            1,
        ) {
            Ok(request) => request,
            Err(_) => panic!("valid suffix"),
        };
        let serialized = serde_json::to_value(&websocket).expect("serialize websocket request");

        assert_eq!(websocket.previous_response_id(), Some("response-1"));
        assert_eq!(websocket.input(), &[second]);
        assert_eq!(websocket.input_sources(), &[Some(source("call-2"))]);
        assert_eq!(serialized["generate"], false);
        assert_eq!(serialized["client_metadata"], serde_json::json!(metadata));
    }

    #[test]
    fn finalized_websocket_suffix_error_recovers_metadata_for_equivalent_full_request() {
        let call = ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        };
        let mut request = responses_request(vec![call]);
        request.input_sources = vec![Some(source("call-1"))];
        let finalized = FinalizedResponsesApiRequest::finalize(request);
        let metadata = HashMap::from([("request".to_string(), "metadata".to_string())]);
        let expected_full = finalized.to_websocket_request(Some(metadata.clone()), Some(false));

        let recovered_metadata = match finalized.to_websocket_request_with_previous_response(
            Some(metadata),
            Some(false),
            "response-1".to_string(),
            finalized.input().len() + 1,
        ) {
            Ok(_) => panic!("out-of-bounds suffix"),
            Err(error) => error.into_client_metadata(),
        };
        let recovered_full = finalized.to_websocket_request(recovered_metadata, Some(false));

        assert_eq!(recovered_full.input(), expected_full.input());
        assert_eq!(
            recovered_full.input_sources(),
            expected_full.input_sources()
        );
        assert_eq!(
            serde_json::to_value(recovered_full).expect("serialize recovered full request"),
            serde_json::to_value(expected_full).expect("serialize expected full request")
        );
    }

    #[test]
    fn create_text_param_returns_none_without_controls() {
        assert_eq!(
            create_text_param_for_request(
                /*verbosity*/ None, &None, /*output_schema_strict*/ false
            ),
            None
        );
    }

    #[test]
    fn create_text_param_sets_verbosity() {
        assert_eq!(
            create_text_param_for_request(
                Some(Verbosity::Low),
                &None,
                /*output_schema_strict*/ false
            ),
            Some(TextControls {
                verbosity: Some(OpenAiVerbosity::Low),
                format: None,
            })
        );
    }

    #[test]
    fn create_text_param_sets_json_schema_format() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "answer": { "type": "string" }
            }
        });

        assert_eq!(
            create_text_param_for_request(
                /*verbosity*/ None,
                &Some(schema.clone()),
                /*output_schema_strict*/ true
            ),
            Some(TextControls {
                verbosity: None,
                format: Some(TextFormat {
                    r#type: TextFormatType::JsonSchema,
                    strict: true,
                    schema,
                    name: "codex_output_schema".to_string(),
                }),
            })
        );
    }
}
