mod request_auth;
mod provider_auth;
mod provider_config;
mod provider_info;
mod provider_transport;
mod provider_runtime;
mod transport_runtime;
mod wire;
mod usage_observation;

pub use usage_observation::*;

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use transport_client_types::Request;
use transport_client_types::Response;
use auth_types::RequestAuthSnapshot;
use futures::Stream;
use http::HeaderMap;
use protocol::config_types::CollaborationModeMask;
use protocol::config_types::ReasoningSummary;
use protocol::config_types::ServiceTier;
use protocol::config_types::Verbosity;
use protocol::config_types::Personality;
use protocol::models::BaseInstructions;
use protocol::models::ResponseItem;
use protocol::error::ProtocolErr;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ModelsResponse;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::ModelVerification;
use protocol::protocol::RateLimitSnapshot;
use protocol::protocol::RealtimeOutputModality;
use protocol::protocol::SessionSource;
use protocol::protocol::RealtimeVoice;
use protocol::protocol::TokenUsage;
use protocol::SessionId;
use protocol::ThreadId;
use rollout_trace_api::InferenceTraceContext;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use session_telemetry_api::SharedSessionTelemetry;
use tool_types::ToolSpec;

pub use provider_transport::*;
pub use request_auth::BearerAuthProvider;
pub use request_auth::auth_provider_from_auth_snapshot;
pub use request_auth::unauthenticated_auth_provider;
pub use transport_runtime::*;
pub use wire::*;
pub use provider_auth::ModelProviderAuthFuture;
pub use provider_auth::ModelProviderAuthManager;
pub use provider_auth::ModelProviderAuthRecoveryError;
pub use provider_auth::ModelProviderUnauthorizedRecovery;
pub use provider_auth::ModelProviderUnauthorizedRecoveryStepResult;
pub use provider_auth::SharedModelProviderAuthManager;
pub use provider_config::model_provider_info_to_api_provider;
pub use provider_info::AMAZON_BEDROCK_DEFAULT_BASE_URL;
pub use provider_info::AMAZON_BEDROCK_GPT_5_4_MODEL_ID;
pub use provider_info::AMAZON_BEDROCK_PROVIDER_ID;
pub use provider_info::CHATGPT_CODEX_BASE_URL;
pub use provider_info::DEEPSEEK_PROVIDER_ID;
pub use provider_info::DEFAULT_LMSTUDIO_PORT;
pub use provider_info::DEFAULT_OLLAMA_PORT;
pub use provider_info::DEFAULT_WEBSOCKET_CONNECT_TIMEOUT_MS;
pub use provider_info::LEGACY_OLLAMA_CHAT_PROVIDER_ID;
pub use provider_info::LMSTUDIO_OSS_PROVIDER_ID;
pub use provider_info::ModelOptionToml;
pub use provider_info::ModelProviderAwsAuthInfo;
pub use provider_info::ModelProviderInfo;
pub use provider_info::ProviderRequestCompression;
pub use provider_info::OLLAMA_CHAT_PROVIDER_REMOVED_ERROR;
pub use provider_info::OLLAMA_OSS_PROVIDER_ID;
pub use provider_info::OPENAI_PROVIDER_ID;
pub use provider_info::TRAEX_PROVIDER_ID;
pub use provider_info::WireApi;
pub use provider_info::built_in_model_providers;
pub use provider_info::create_oss_provider_with_base_url;
pub use provider_info::deserialize_model_providers;
pub use provider_info::merge_configured_model_providers;
pub use provider_info::validate_model_providers;
pub use provider_info::validate_oss_provider;
pub use provider_runtime::DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL;
pub use provider_runtime::HostedWebSearchCapability;
pub use provider_runtime::ModelProvider;
pub use provider_runtime::ModelProviderFactory;
pub use provider_runtime::ModelProviderFuture;
pub use provider_runtime::ModelProviderRequestSetup;
pub use provider_runtime::ModelProviderRequestAuthSource;
pub use provider_runtime::PreparedModelProviderRequest;
pub use provider_runtime::ProviderAccountError;
pub use provider_runtime::ProviderAccountResult;
pub use provider_runtime::ProviderAccountState;
pub use provider_runtime::ProviderCapabilities;
pub use provider_runtime::WebSearchContentCapability;
pub use provider_runtime::SharedModelProvider;
pub use provider_runtime::SharedModelProviderFactory;
pub use provider_runtime::resolve_provider_auth;

/// Legacy notice keys kept for config compatibility with older migration prompts.
pub const HIDE_GPT5_1_MIGRATION_PROMPT_CONFIG: &str = "hide_gpt5_1_migration_prompt";
/// Legacy notice key kept for config compatibility with older migration prompts.
pub const HIDE_GPT_5_1_CODEX_MAX_MIGRATION_PROMPT_CONFIG: &str =
    "hide_gpt-5.1-codex-max_migration_prompt";

/// Shared handle for the global model service.
pub type SharedModelServiceApi = Arc<dyn ModelServiceApi>;

/// Shared handle for a generic HTTP client owned by the model/network domain.
pub type SharedHttpClientApi = Arc<dyn HttpClientApi>;

/// Shared handle for a resolved model client.
pub type SharedModelClientApi = Arc<dyn ModelClientApi>;

/// Owned handle for a turn-scoped model client.
pub type OwnedModelTurnClientApi = Box<dyn ModelTurnClientApi>;

/// Boxed future returned by object-safe model service APIs.
pub type ModelFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Boxed future returned by the object-safe model catalog manager API.
pub type ModelsManagerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Boxed stream returned by model response APIs.
pub type ModelResponseStream =
    Pin<Box<dyn Stream<Item = Result<ModelResponseEvent, ModelRequestError>> + Send + 'static>>;

/// A model-visible image captured from the exact compatible input sent for a
/// successful sampling attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelVisibleImage {
    pub attachment_id: Option<String>,
    /// Inline data URL when the image can be reused by the Images edit API.
    /// File-backed images remain in the ordered index with `None`.
    pub image_url: Option<String>,
}

/// Ordered image projection for one successful sampling attempt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelVisibleImageIndex {
    images: Vec<ModelVisibleImage>,
}

impl ModelVisibleImageIndex {
    pub fn new(images: Vec<ModelVisibleImage>) -> Self {
        Self { images }
    }

    pub fn images(&self) -> &[ModelVisibleImage] {
        &self.images
    }

    /// Returns an image only when the attachment id identifies exactly one
    /// entry. Legacy duplicate ids are deliberately treated as ambiguous.
    pub fn unique_by_attachment_id(&self, attachment_id: &str) -> Option<&ModelVisibleImage> {
        let mut matches = self
            .images
            .iter()
            .filter(|image| image.attachment_id.as_deref() == Some(attachment_id));
        let image = matches.next()?;
        matches.next().is_none().then_some(image)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageGenerationRequest {
    Generate {
        prompt: String,
    },
    Edit {
        prompt: String,
        image_urls: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageGenerationResult {
    pub base64: String,
    pub output_format: String,
}

/// Provider/auth-bound execution context exported only after the sampling
/// stream has started successfully.
pub trait ModelAttemptInvocationContext: Send + Sync {
    fn visible_images(&self) -> &ModelVisibleImageIndex;

    fn generate_image(
        &self,
        request: ImageGenerationRequest,
        turn_id: String,
    ) -> ModelFuture<'_, Result<ImageGenerationResult, ModelRequestError>>;
}

pub type SharedModelAttemptInvocationContext = Arc<dyn ModelAttemptInvocationContext>;

pub struct StartedModelResponse {
    pub stream: ModelResponseStream,
    pub attempt_context: SharedModelAttemptInvocationContext,
}

impl StartedModelResponse {
    /// Build a response for transports/test doubles that cannot execute
    /// attempt-bound auxiliary model operations.
    pub fn unavailable(stream: ModelResponseStream) -> Self {
        Self {
            stream,
            attempt_context: unavailable_model_attempt_context(),
        }
    }
}

pub fn unavailable_model_attempt_context() -> SharedModelAttemptInvocationContext {
    Arc::new(UnavailableModelAttemptInvocationContext {
        visible_images: ModelVisibleImageIndex::default(),
    })
}

struct UnavailableModelAttemptInvocationContext {
    visible_images: ModelVisibleImageIndex,
}

impl ModelAttemptInvocationContext for UnavailableModelAttemptInvocationContext {
    fn visible_images(&self) -> &ModelVisibleImageIndex {
        &self.visible_images
    }

    fn generate_image(
        &self,
        _request: ImageGenerationRequest,
        _turn_id: String,
    ) -> ModelFuture<'_, Result<ImageGenerationResult, ModelRequestError>> {
        Box::pin(async {
            Err(ModelRequestError::new(
                "image generation is unavailable for this model transport",
            ))
        })
    }
}

/// Strategy for refreshing model catalog data.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelCatalogRefresh {
    /// Always refresh from the remote source.
    Online,
    /// Only use cached catalog data.
    Offline,
    /// Refresh from the remote source only if the cache is missing.
    #[default]
    OnlineIfUncached,
}

/// High-level policy for picking a model before building a client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSelectionPolicy {
    /// Explicit model requested by the caller, if any.
    pub requested_model: Option<String>,
    /// Optional provider hint used to disambiguate multiple deployments.
    pub provider_hint: Option<String>,
    /// Whether the service may fall back to a configured default model.
    pub allow_default_fallback: bool,
    /// How the service should refresh the backing catalog before resolving.
    pub refresh: ModelCatalogRefresh,
}

/// Request for listing models from the catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListModelsRequest {
    /// Whether hidden models should be included in the result.
    pub include_hidden: bool,
    /// How the service should refresh the backing catalog before listing.
    pub refresh: ModelCatalogRefresh,
}

#[derive(Debug, Clone, Default)]
pub struct ModelsManagerConfig {
    pub model_context_window: Option<i64>,
    pub model_auto_compact_token_limit: Option<i64>,
    pub tool_output_token_limit: Option<usize>,
    pub base_instructions: Option<String>,
    pub personality_enabled: bool,
    pub model_supports_reasoning_summaries: Option<bool>,
    pub model_catalog: Option<ModelsResponse>,
    pub model_metadata_overrides: Vec<ModelMetadataOverride>,
    /// Provider the overrides belong to.
    ///
    /// The same model slug can be configured under several providers with
    /// different windows, so override lookup is scoped to this id. `None` keeps
    /// the historical "match any provider" meaning for callers that have no
    /// single provider in view.
    pub model_provider_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelMetadataOverride {
    pub model: String,
    /// Provider that owns this model option. `None` for overrides that are not
    /// scoped to a configured provider.
    pub provider: Option<String>,
    pub context_window: Option<i64>,
    pub max_context_window: Option<i64>,
    pub auto_compact_token_limit: Option<i64>,
    pub auto_compact_byte_limit: Option<i64>,
    /// Optional serialized request-body byte limit for this model.
    pub max_request_bytes: Option<i64>,
}

/// Reject a user-configured context window that exceeds the model's limit.
///
/// The limit normally comes from the provider catalog (`ModelInfo::max_context_window`)
/// while the user only writes `model_options.context_window`, so the two only
/// meet after the catalog and the override are merged. Config-load validation
/// cannot see the catalog; this is the check that covers the common case.
///
/// Only a *configured* window is checked. A limit with no configured window is
/// untouched (the catalog default still applies), and a configured window with
/// no known limit cannot be judged and passes through.
pub fn validate_configured_context_window(
    model: &str,
    context_window: Option<i64>,
    max_context_window: Option<i64>,
) -> Result<(), ModelServiceError> {
    let (Some(context_window), Some(max_context_window)) = (context_window, max_context_window)
    else {
        return Ok(());
    };
    if context_window <= max_context_window {
        return Ok(());
    }
    Err(ModelServiceError::new(format!(
        "model_options for {model}: context_window {context_window} exceeds max_context_window {max_context_window}"
    )))
}

/// Pick the override that applies to `provider_id` / `model`.
///
/// The same model slug may be configured under several providers, each with its
/// own window, so the lookup must be provider-scoped. An override with no
/// provider keeps its historical wildcard meaning and matches any provider.
pub fn configured_model_override<'a>(
    overrides: &'a [ModelMetadataOverride],
    provider_id: Option<&str>,
    model: &str,
) -> Option<&'a ModelMetadataOverride> {
    overrides.iter().find(|model_override| {
        model_override.model == model
            && match provider_id {
                // No provider in view: keep the historical wildcard lookup.
                None => true,
                Some(provider_id) => model_override
                    .provider
                    .as_deref()
                    .is_none_or(|override_provider| override_provider == provider_id),
            }
    })
}

/// Strategy for refreshing available models inside the model domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshStrategy {
    Online,
    Offline,
    OnlineIfUncached,
}

impl RefreshStrategy {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::OnlineIfUncached => "online_if_uncached",
        }
    }
}

impl fmt::Display for RefreshStrategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<ModelCatalogRefresh> for RefreshStrategy {
    fn from(value: ModelCatalogRefresh) -> Self {
        match value {
            ModelCatalogRefresh::Online => Self::Online,
            ModelCatalogRefresh::Offline => Self::Offline,
            ModelCatalogRefresh::OnlineIfUncached => Self::OnlineIfUncached,
        }
    }
}

impl From<RefreshStrategy> for ModelCatalogRefresh {
    fn from(value: RefreshStrategy) -> Self {
        match value {
            RefreshStrategy::Online => ModelCatalogRefresh::Online,
            RefreshStrategy::Offline => ModelCatalogRefresh::Offline,
            RefreshStrategy::OnlineIfUncached => ModelCatalogRefresh::OnlineIfUncached,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TryListModelsError;

impl fmt::Display for TryListModelsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("model catalog is currently locked")
    }
}

impl std::error::Error for TryListModelsError {}

/// Request for resolving the default model under the current policy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveDefaultModelRequest {
    /// Optional caller-provided model selection policy.
    pub selection: ModelSelectionPolicy,
}

/// Request for constructing a resolved model client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateModelClientRequest {
    /// Model selection policy used before a client is created.
    pub selection: ModelSelectionPolicy,
    /// Stable installation identifier propagated to outbound requests.
    pub installation_id: String,
    /// Optional turn/session-scoped session identifier propagated to requests.
    pub session_id: SessionId,
    /// Thread identifier propagated to requests.
    pub thread_id: ThreadId,
    /// Source of the session that owns this model client.
    pub session_source: SessionSource,
    /// Preferred reasoning effort applied by default when the caller omits one.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Preferred service tier applied by default when the caller omits one.
    pub service_tier: Option<ServiceTier>,
    /// Preferred verbosity applied by default when the caller omits one.
    pub verbosity: Option<Verbosity>,
    /// Chat Completions max_tokens overrides keyed by model slug.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub chat_completions_max_tokens_by_model: HashMap<String, u64>,
    /// Whether request compression should be enabled by default.
    pub enable_request_compression: bool,
    /// Whether timing metrics should be requested by default.
    pub include_timing_metrics: bool,
    /// Optional beta-features header value applied by default.
    pub beta_features_header: Option<String>,
}

/// Request for executing one provider-scoped HTTP call through the model service.
#[derive(Debug, Clone)]
pub struct ProviderHttpRequest {
    /// Provider selection policy used before the HTTP request is executed.
    pub selection: ModelSelectionPolicy,
    /// Optional caller-supplied auth snapshot used instead of the provider-owned auth manager.
    pub auth: Option<RequestAuthSnapshot>,
    /// Transport-neutral outbound HTTP request.
    pub request: Request,
}

/// Generic HTTP client contract exposed by the model/network domain.
///
/// This is intentionally provider-agnostic. Callers should use it for signed
/// upload URLs, bundle downloads, GitHub/archive fetches, and other HTTP
/// requests that should reuse Codex's shared client configuration without
/// going through provider selection or provider-owned auth.
pub trait HttpClientApi: Send + Sync {
    /// Execute one transport-neutral HTTP request with the shared default
    /// client configuration.
    fn execute(&self, request: Request) -> ModelFuture<'_, Result<Response, ModelRequestError>>;
}

/// Business-facing description of a resolved model client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelClientDescriptor {
    /// Concrete model selected for this client.
    pub model: String,
    /// Optional provider selected for this client.
    pub provider: Option<String>,
    /// Effective default reasoning effort bound to this client.
    pub default_reasoning_effort: Option<ReasoningEffort>,
    /// Effective default service tier bound to this client.
    pub default_service_tier: Option<ServiceTier>,
    /// Effective default verbosity bound to this client.
    pub default_verbosity: Option<Verbosity>,
}

/// Request for a Responses-style model invocation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponsesModelRequest {
    /// Model-visible input items for this request.
    pub input: Vec<ResponseItem>,
    /// Model-visible tools available during this request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSpec>,
    /// Exact provider-facing tool JSON prepared and durably audited by the
    /// ordinary sampling caller. Other request classes leave this unset and
    /// retain the model service's normal conversion path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared_tools_json: Option<Vec<Value>>,
    /// Whether parallel tool calls are allowed for this request.
    pub parallel_tool_calls: bool,
    /// Base instructions applied to the request.
    pub base_instructions: BaseInstructions,
    /// Optional personality override for this request.
    pub personality: Option<Personality>,
    /// Optional structured output schema forwarded to the model.
    pub output_schema: Option<Value>,
    /// Whether the model should strictly validate the output schema.
    pub output_schema_strict: bool,
    /// Optional override for the model slug.
    pub model: Option<String>,
    /// Optional override for reasoning effort.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Reasoning summary mode used for this request.
    pub reasoning_summary: ReasoningSummary,
    /// Optional override for service tier.
    pub service_tier: Option<ServiceTier>,
    /// Optional override for verbosity.
    pub verbosity: Option<Verbosity>,
    /// Optional turn metadata header forwarded to the model backend.
    pub turn_metadata_header: Option<String>,
}

/// Request for opening a realtime session or call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealtimeModelRequest {
    /// SDP offer used when creating a realtime WebRTC call.
    pub sdp: String,
    /// Optional prompt forwarded when creating the realtime session.
    pub prompt: Option<String>,
    /// Optional session identifier forwarded to the realtime backend.
    pub realtime_session_id: Option<String>,
    /// Desired output modality.
    pub output_modality: Option<RealtimeOutputModality>,
    /// Desired voice, when audio output is requested.
    pub voice: Option<RealtimeVoice>,
    /// Optional model override.
    pub model: Option<String>,
}

/// Request for streaming one turn through a turn-scoped model client.
#[derive(Clone)]
pub struct TurnModelRequest {
    /// Business-facing Responses payload for this turn.
    pub request: ResponsesModelRequest,
    /// Fully resolved model metadata for the request model.
    pub model_info: ModelInfo,
    /// Session telemetry handle for the owning thread/session.
    pub session_telemetry: SharedSessionTelemetry,
    /// Optional turn metadata header forwarded to the model backend.
    pub turn_metadata_header: Option<String>,
    /// Rollout/inference trace context for the request.
    pub inference_trace: InferenceTraceContext,
    /// Request-local observation; absent for prewarm and legacy delegates.
    pub usage_observer: Option<Arc<dyn ModelUsageObserver>>,
}

impl fmt::Debug for TurnModelRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnModelRequest")
            .field("request", &self.request)
            .field("model_info", &self.model_info.slug)
            .field("session_telemetry", &"<session telemetry>")
            .field("turn_metadata_header", &self.turn_metadata_header)
            .field("inference_trace", &self.inference_trace)
            .finish()
    }
}

/// Request for compacting conversation state through the model service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompactModelRequest {
    /// Conversation history or synthetic input items to compact.
    pub input: Vec<ResponseItem>,
    /// Base instructions applied to the compaction request.
    pub base_instructions: BaseInstructions,
    /// Optional structured output schema forwarded to the model.
    pub output_schema: Option<Value>,
    /// Whether the model should strictly validate the output schema.
    pub output_schema_strict: bool,
    /// Optional model override.
    pub model: Option<String>,
    /// Optional reasoning effort override.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Reasoning summary mode used for the compaction request.
    pub reasoning_summary: ReasoningSummary,
    /// Optional service tier override.
    pub service_tier: Option<ServiceTier>,
}

/// Request for summarizing memories through the model service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemorySummarizeModelRequest {
    /// Raw memories that should be summarized.
    pub raw_memories: Vec<ModelRawMemory>,
    /// Optional model override.
    pub model: Option<String>,
    /// Optional reasoning effort override.
    pub reasoning_effort: Option<ReasoningEffort>,
}

/// High-level result of creating a realtime call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealtimeCallHandle {
    /// SDP answer returned by the backend, when WebRTC is used.
    pub sdp: Option<String>,
    /// Stable identifier for the created realtime call or session.
    pub call_id: String,
}

/// Prepared transport details for starting a realtime session.
#[derive(Debug, Clone)]
pub struct PreparedRealtimeTransport {
    pub api_provider: Provider,
    pub extra_headers: Option<HeaderMap>,
}

/// Request for preparing realtime transport headers and provider selection.
#[derive(Debug, Clone)]
pub struct PrepareRealtimeTransportRequest {
    pub requested_realtime_session_id: Option<String>,
    pub websocket_base_url: Option<String>,
    pub include_api_key_header: bool,
}

/// Request for creating a WebRTC realtime call while preserving sideband auth.
#[derive(Debug, Clone)]
pub struct RealtimeWebrtcCallRequest {
    pub sdp: String,
    pub api_provider: Provider,
    pub session_config: RealtimeSessionConfig,
    pub extra_headers: HeaderMap,
}

/// Result of a WebRTC realtime call plus sideband join material.
#[derive(Debug, Clone)]
pub struct RealtimeWebrtcCallHandle {
    pub sdp: String,
    pub call_id: String,
    pub sideband_headers: HeaderMap,
}

/// High-level result of a compact operation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelCompactResult {
    /// Replacement response items returned by compaction.
    pub items: Vec<ResponseItem>,
    #[serde(default)]
    pub source_usage: protocol::protocol::SourceTokenUsage,
}

/// High-level result of a memory summarization operation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelMemorySummary {
    pub raw_memory: String,
    pub memory_summary: String,
}

/// Business-facing raw memory input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelRawMemory {
    pub id: String,
    pub source_path: String,
    pub items: Vec<Value>,
}

/// Stream event returned from a model response request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelResponseEvent {
    Created,
    ItemDone { item: ResponseItem },
    ItemAdded { item: ResponseItem },
    ServerModel { model: String },
    ModelVerifications { verifications: Vec<ModelVerification> },
    ServerReasoningIncluded { included: bool },
    Completed {
        response_id: String,
        token_usage: Option<TokenUsage>,
        #[serde(default)]
        source_usage: protocol::protocol::SourceTokenUsage,
        end_turn: Option<bool>,
    },
    OutputTextDelta { delta: String },
    ToolCallInputDelta {
        item_id: String,
        call_id: Option<String>,
        delta: String,
    },
    ReasoningSummaryDelta {
        delta: String,
        summary_index: i64,
    },
    ReasoningContentDelta {
        delta: String,
        content_index: i64,
    },
    ReasoningSummaryPartAdded { summary_index: i64 },
    RateLimits { snapshot: RateLimitSnapshot },
    ModelsEtag { etag: String },
}

/// Error returned while resolving catalog data or constructing a model client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelServiceError {
    pub message: String,
}

impl ModelServiceError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ModelServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelServiceError {}

/// Error returned while executing a request through a resolved model client.
#[derive(Debug, Serialize, Deserialize)]
pub struct ModelRequestError {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ModelRequestErrorKind>,
    /// In-process adapters transfer the original error without reclassifying it.
    /// This is not a wire field; legacy serialized errors retain their fallback.
    #[serde(skip)]
    original: Option<Box<ProtocolErr>>,
}

/// Machine-readable request error category preserved across model-service adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRequestErrorKind {
    ContextWindowExceeded,
    RequestBodyTooLarge { bytes: usize, limit: usize },
    InvalidModelInput(protocol::error::InvalidModelInputError),
    RefreshTokenFailed(protocol::auth::RefreshTokenFailedError),
}

impl ModelRequestError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: None,
            original: None,
        }
    }

    pub fn context_window_exceeded() -> Self {
        Self {
            message: "context window exceeded".to_string(),
            kind: Some(ModelRequestErrorKind::ContextWindowExceeded),
            original: None,
        }
    }

    pub fn request_body_too_large(bytes: usize, limit: usize) -> Self {
        Self {
            message: format!("request body is {bytes} bytes, over the configured {limit} byte limit"),
            kind: Some(ModelRequestErrorKind::RequestBodyTooLarge { bytes, limit }),
            original: None,
        }
    }

    pub fn from_codex_err(err: ProtocolErr) -> Self {
        match err {
            ProtocolErr::ContextWindowExceeded => Self::context_window_exceeded(),
            ProtocolErr::RequestBodyTooLarge { bytes, limit } => {
                Self::request_body_too_large(bytes, limit)
            }
            ProtocolErr::InvalidModelInput(error) => Self {
                message: error.message.clone(),
                kind: Some(ModelRequestErrorKind::InvalidModelInput(error)),
                original: None,
            },
            ProtocolErr::RefreshTokenFailed(error) => Self {
                message: error.to_string(),
                kind: Some(ModelRequestErrorKind::RefreshTokenFailed(error)),
                original: None,
            },
            err => Self {
                message: err.to_string(),
                kind: None,
                original: Some(Box::new(err)),
            },
        }
    }

    pub fn into_codex_err(self) -> ProtocolErr {
        if let Some(original) = self.original {
            return *original;
        }
        match self.kind {
            Some(ModelRequestErrorKind::ContextWindowExceeded) => ProtocolErr::ContextWindowExceeded,
            Some(ModelRequestErrorKind::RequestBodyTooLarge { bytes, limit }) => {
                ProtocolErr::RequestBodyTooLarge { bytes, limit }
            }
            Some(ModelRequestErrorKind::InvalidModelInput(error)) => {
                ProtocolErr::InvalidModelInput(error)
            }
            Some(ModelRequestErrorKind::RefreshTokenFailed(error)) => {
                ProtocolErr::RefreshTokenFailed(error)
            }
            None => ProtocolErr::Stream(self.message, None),
        }
    }
}

impl fmt::Display for ModelRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelRequestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.original.as_deref().map(|error| error as _)
    }
}

/// Runtime model catalog manager used internally by the model domain.
///
/// Implementations own cache, auth, remote refresh, and provider-specific
/// behavior. Owner crates should depend on this contract through
/// `model-service-api`.
pub trait ModelsManager: fmt::Debug + Send + Sync {
    fn list_models(
        &self,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, Vec<ModelPreset>>;

    fn raw_model_catalog(
        &self,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, ModelsResponse>;

    fn try_list_models(&self) -> Result<Vec<ModelPreset>, TryListModelsError>;

    fn list_collaboration_modes(&self) -> Vec<CollaborationModeMask>;

    fn get_default_model<'a>(
        &'a self,
        model: &'a Option<String>,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'a, String>;

    fn get_model_info<'a>(
        &'a self,
        model: &'a str,
        config: &'a ModelsManagerConfig,
    ) -> ModelsManagerFuture<'a, ModelInfo>;

    fn refresh_if_new_etag(&self, etag: String) -> ModelsManagerFuture<'_, ()>;
}

/// Shared model manager handle used across runtime services.
pub type SharedModelsManager = Arc<dyn ModelsManager>;

/// Global model service API.
///
/// Implementations own model catalog discovery, provider resolution, default
/// model selection, and creation of resolved model clients. Callers should use
/// this API instead of directly coordinating manager/provider/client layers.
pub trait ModelServiceApi: Send + Sync {
    /// Return the provider ID that owns the active model catalog.
    fn model_catalog_provider_id(&self) -> &str;

    /// List currently available models.
    fn list_models(
        &self,
        request: ListModelsRequest,
    ) -> ModelFuture<'_, Result<Vec<ModelPreset>, ModelServiceError>>;

    /// Return the active raw model catalog.
    fn raw_model_catalog(
        &self,
        refresh: ModelCatalogRefresh,
    ) -> ModelFuture<'_, Result<ModelsResponse, ModelServiceError>>;

    /// List collaboration mode presets derived from the active model catalog.
    fn list_collaboration_modes(&self) -> Vec<CollaborationModeMask>;

    /// Look up model metadata for one concrete model slug.
    fn get_model_info<'a>(
        &'a self,
        model: &'a str,
    ) -> ModelFuture<'a, Result<ModelInfo, ModelServiceError>>;

    /// Resolve the model that should be treated as the effective default.
    fn resolve_default_model(
        &self,
        request: ResolveDefaultModelRequest,
    ) -> ModelFuture<'_, Result<Option<ModelPreset>, ModelServiceError>>;

    /// Build a client bound to a resolved model/provider/auth configuration.
    fn create_client(
        &self,
        request: CreateModelClientRequest,
    ) -> ModelFuture<'_, Result<SharedModelClientApi, ModelServiceError>>;

    /// Execute one provider-scoped HTTP request after provider resolution and auth selection.
    fn execute_provider_http(
        &self,
        request: ProviderHttpRequest,
    ) -> ModelFuture<'_, Result<Response, ModelRequestError>>;

    /// Return a shared generic HTTP client that is not bound to any concrete
    /// provider/backend selection.
    fn http_client(&self) -> SharedHttpClientApi;

    /// Refresh cached catalog state when the backend exposes a newer ETag.
    fn refresh_if_new_etag(
        &self,
        etag: String,
    ) -> ModelFuture<'_, Result<(), ModelServiceError>>;
}

/// Request API for a resolved model client.
///
/// Implementations encapsulate transport, auth, retry, and endpoint-specific
/// behavior behind business-facing request methods. Callers should not need to
/// know about runtime factories, providers, or low-level transport types.
pub trait ModelClientApi: Send + Sync {
    /// Describe the model/provider defaults captured by this client.
    fn descriptor(&self) -> &ModelClientDescriptor;

    /// Whether websocket transport is still enabled for this session-scoped client.
    fn responses_websocket_enabled(&self) -> bool;

    /// Update the compaction/window generation carried by this session-scoped client.
    fn set_window_generation(&self, window_generation: u64);

    /// Advance the compaction/window generation carried by this session-scoped client.
    fn advance_window_generation(&self);

    /// Create a turn-scoped client that owns websocket and sticky-routing state for one turn.
    fn create_turn_client(&self) -> ModelFuture<'_, Result<OwnedModelTurnClientApi, ModelServiceError>>;

    /// Create a turn-scoped client from a provider request prepared during
    /// turn planning. Implementations should reuse the supplied setup for the
    /// first and subsequent requests in that turn.
    fn create_turn_client_with_prepared_request(
        &self,
        prepared_request: PreparedModelProviderRequest,
    ) -> ModelFuture<'_, Result<OwnedModelTurnClientApi, ModelServiceError>>;

    /// Prepare provider-specific realtime transport details.
    fn prepare_realtime_transport(
        &self,
        request: PrepareRealtimeTransportRequest,
    ) -> ModelFuture<'_, Result<PreparedRealtimeTransport, ModelRequestError>>;

    /// Build a realtime websocket runtime client for the chosen API provider.
    fn realtime_websocket_client(
        &self,
        api_provider: Provider,
    ) -> Box<dyn RealtimeWebsocketClientRuntime>;

    /// Create a WebRTC realtime call and return sideband join material.
    fn create_realtime_call_with_transport(
        &self,
        request: RealtimeWebrtcCallRequest,
    ) -> ModelFuture<'_, Result<RealtimeWebrtcCallHandle, ModelRequestError>>;

    /// Stream a Responses-style model request.
    fn stream_responses(
        &self,
        request: ResponsesModelRequest,
    ) -> ModelFuture<'_, Result<ModelResponseStream, ModelRequestError>>;

    /// Open a realtime session or call.
    fn create_realtime_call(
        &self,
        request: RealtimeModelRequest,
    ) -> ModelFuture<'_, Result<RealtimeCallHandle, ModelRequestError>>;

    /// Compact a business payload through the model service.
    fn compact(
        &self,
        request: CompactModelRequest,
    ) -> ModelFuture<'_, Result<ModelCompactResult, ModelRequestError>>;

    /// Summarize memories through the model service.
    fn summarize_memories(
        &self,
        request: MemorySummarizeModelRequest,
    ) -> ModelFuture<'_, Result<Vec<ModelMemorySummary>, ModelRequestError>>;
}

/// Turn-scoped model client API.
///
/// Implementations own websocket/session reuse, sticky routing, fallback
/// transport switches, and other per-turn request state. Callers should create
/// one instance per turn and discard it when that turn completes.
pub trait ModelTurnClientApi: Send {
    fn create_usage_observation(&self) -> Box<dyn ModelUsageObservation> {
        Box::new(UnknownModelUsageObservation)
    }

    /// Return the provider identifier currently bound to this turn-scoped client.
    fn provider(&self) -> Option<&str>;

    /// Replace startup-prewarm request state with the exact request prepared
    /// for the real turn. Returns false when the implementation cannot safely
    /// rebind the prewarmed client.
    fn replace_prepared_request(
        &mut self,
        prepared_request: PreparedModelProviderRequest,
    ) -> bool;

    /// Start a new sampling or compact request with an independent transport phase.
    fn begin_request_transport(&mut self);

    /// Delimit one caller-visible logical provider request.  This deliberately
    /// differs from `begin_request_transport`: the latter is reset while a
    /// request retries, whereas this pair spans those retries and a WS->HTTP
    /// transition.  Default hooks keep small test and legacy delegates narrow.
    fn begin_logical_request(&mut self) -> Box<dyn LogicalRequestScope> {
        Box::new(NoopLogicalRequestScope)
    }

    /// Notes an already-approved outer retry delay. This hook is observational
    /// only: callers retain ownership of the actual sleep and cancellation.
    fn approved_note_retry_backoff(&mut self, _retry_ordinal: u64, _planned_delay: Duration) {}

    /// Whether the current request has irreversibly entered its fallback transport phase.
    fn fallback_transport_active(&self) -> bool;

    /// Whether the current request owns the single half-open websocket recovery probe.
    fn websocket_probe_active(&self) -> bool {
        false
    }

    /// Reset websocket-local state for the current turn.
    fn reset_websocket_session(&mut self);

    /// Mark the completed response as processed on the websocket transport.
    fn send_response_processed<'a>(&'a self, response_id: &'a str) -> ModelFuture<'a, ()>;

    /// Opportunistically prewarm the websocket transport for the current turn.
    fn prewarm_websocket(
        &mut self,
        request: TurnModelRequest,
    ) -> ModelFuture<'_, Result<(), ModelRequestError>>;

    /// Stream one turn-scoped request.
    fn stream_responses(
        &mut self,
        request: TurnModelRequest,
    ) -> ModelFuture<'_, Result<ModelResponseStream, ModelRequestError>>;

    /// Stream one request and expose attempt-bound auxiliary capabilities.
    /// Implementations that do not support them remain fail-closed.
    fn stream_responses_started(
        &mut self,
        request: TurnModelRequest,
    ) -> ModelFuture<'_, Result<StartedModelResponse, ModelRequestError>> {
        Box::pin(async move {
            self.stream_responses(request)
                .await
                .map(StartedModelResponse::unavailable)
        })
    }

    /// Permanently switch this request-local turn client over to fallback HTTP transport.
    fn try_switch_fallback_transport(
        &mut self,
        session_telemetry: SharedSessionTelemetry,
        model_info: ModelInfo,
    ) -> bool;
}

/// An owned logical-request lifetime.  It intentionally does not borrow the
/// client, so dropping a cancelled future still closes the exact request that
/// opened it.
pub trait LogicalRequestScope: Send {}

pub struct NoopLogicalRequestScope;
impl LogicalRequestScope for NoopLogicalRequestScope {}

#[cfg(test)]
mod configured_model_override_tests {
    use super::ModelMetadataOverride;
    use super::configured_model_override;

    fn model_override(
        provider: Option<&str>,
        model: &str,
        context_window: i64,
    ) -> ModelMetadataOverride {
        ModelMetadataOverride {
            model: model.to_string(),
            provider: provider.map(str::to_string),
            context_window: Some(context_window),
            ..Default::default()
        }
    }

    #[test]
    fn scopes_by_provider_when_the_same_model_is_configured_twice() {
        let overrides = vec![
            model_override(Some("provider-a"), "foo", 2_000_000),
            model_override(Some("provider-b"), "foo", 500_000),
        ];

        assert_eq!(
            configured_model_override(&overrides, Some("provider-b"), "foo")
                .and_then(|model_override| model_override.context_window),
            Some(500_000)
        );
        assert_eq!(
            configured_model_override(&overrides, Some("provider-a"), "foo")
                .and_then(|model_override| model_override.context_window),
            Some(2_000_000)
        );
        assert!(configured_model_override(&overrides, Some("provider-c"), "foo").is_none());
        // No provider in view keeps the wildcard lookup.
        assert_eq!(
            configured_model_override(&overrides, None, "foo")
                .and_then(|model_override| model_override.context_window),
            Some(2_000_000)
        );
    }

    #[test]
    fn an_unscoped_override_still_matches_any_provider() {
        let overrides = vec![model_override(None, "foo", 400_000)];
        assert_eq!(
            configured_model_override(&overrides, Some("provider-a"), "foo")
                .and_then(|model_override| model_override.context_window),
            Some(400_000)
        );
    }
}

#[cfg(test)]
mod configured_context_window_tests {
    use super::validate_configured_context_window;

    #[test]
    fn rejects_a_configured_window_above_the_catalog_limit() {
        let error = validate_configured_context_window(
            "deepseek-flash",
            Some(2_000_000),
            Some(1_048_576),
        )
        .expect_err("an over-limit window must be rejected");
        assert!(
            error
                .to_string()
                .contains("context_window 2000000 exceeds max_context_window 1048576"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn accepts_a_configured_window_within_the_catalog_limit() {
        for (context_window, max_context_window) in [
            (Some(1_048_576_i64), Some(1_048_576_i64)),
            (Some(500_000), Some(1_048_576)),
            (None, Some(1_048_576)),
            (Some(500_000), None),
            (None, None),
        ] {
            validate_configured_context_window(
                "deepseek-flash",
                context_window,
                max_context_window,
            )
            .unwrap_or_else(|error| {
                panic!(
                    "context_window={context_window:?} max={max_context_window:?} should pass: {error}"
                )
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::auth::RefreshTokenFailedError;
    use protocol::auth::RefreshTokenFailedReason;

    use super::*;

    #[test]
    fn source_usage_defaults_only_for_legacy_high_level_json() {
        let event: ModelResponseEvent = serde_json::from_value(serde_json::json!({
            "type": "completed", "response_id": "legacy", "token_usage": null,
            "end_turn": true,
        })).unwrap();
        assert!(matches!(event, ModelResponseEvent::Completed { source_usage, .. }
            if source_usage == protocol::protocol::SourceTokenUsage::default()));
        let compact: ModelCompactResult = serde_json::from_value(serde_json::json!({"items": []})).unwrap();
        assert_eq!(compact.source_usage, Default::default());
        let report = protocol::protocol::SourceTokenUsage {
            input_tokens: protocol::protocol::SourceTokenCount::Integer { value: 17 },
            cached_input_tokens: protocol::protocol::SourceTokenCount::Invalid,
            ..Default::default()
        };
        let event = ModelResponseEvent::Completed {
            response_id: "current".to_string(), token_usage: None,
            source_usage: report, end_turn: None,
        };
        assert_eq!(serde_json::from_value::<ModelResponseEvent>(serde_json::to_value(&event).unwrap()).unwrap(), event);
    }

    #[test]
    fn request_error_owned_source_preserves_http_retry_matrix() {
        use transport_client_types::TransportError;
        // Exercise the existing HTTP classification before crossing the same
        // adapter used by production. Do not invent a second retry policy.
        for (status, body, retryable) in [
            (400, "invalid request fixture", false),
            (400, r#"{"error":{"type":"invalid_request_error","message":"fixture","code":"fixture_code","param":"input[2]"}}"#, false),
            (400, r#"{"error":{"code":"cyber_policy"}}"#, false),
            (401, "unauthorized fixture", false), // permanent; auth recovery runs before mapping
            (403, "forbidden fixture", false),
            (404, "not found fixture", false),
            (405, "method not allowed fixture", false),
            (409, "conflict fixture", false),
            (413, "payload too large fixture", false),
            (422, "unprocessable fixture", false),
            (408, "timeout fixture", true),
            (429, "rate limit fixture", false),
            (429, r#"{"error":{"type":"usage_limit_reached"}}"#, false),
            (429, r#"{"error":{"type":"usage_not_included"}}"#, false),
            (500, "server fixture", true),
            (503, r#"{"error":{"code":"server_is_overloaded"}}"#, false),
            (503, r#"{"error":{"code":"slow_down"}}"#, false),
            (503, "unavailable fixture", true),
            (502, "gateway fixture", true),
        ] {
            let original = map_api_error(ApiError::Transport(TransportError::Http {
                status: http::StatusCode::from_u16(status).unwrap(),
                url: Some("https://fixture.invalid/responses".into()),
                headers: None,
                body: Some(body.into()),
            }));
            assert_eq!(original.is_retryable(), retryable, "HTTP {status}");
            let variant = std::mem::discriminant(&original);
            let ui_error = original.to_codex_protocol_error();
            let message = original.to_string();
            let restored = ModelRequestError::from_codex_err(original).into_codex_err();
            assert_eq!(std::mem::discriminant(&restored), variant, "HTTP {status}");
            assert_eq!(restored.is_retryable(), retryable, "HTTP {status}");
            assert_eq!(restored.to_codex_protocol_error(), ui_error);
            assert_eq!(restored.to_string(), message);
        }
    }

    #[test]
    fn payload_too_large_maps_to_context_window_only_for_overflow_bodies() {
        let map = |body: &str| {
            map_api_error(ApiError::Transport(transport_client_types::TransportError::Http {
                status: http::StatusCode::PAYLOAD_TOO_LARGE,
                url: Some("https://fixture.invalid/responses".into()),
                headers: None,
                body: Some(body.into()),
            }))
        };

        // Explicit provider codes win regardless of surrounding prose.
        for body in [
            r#"{"error":{"code":"context_length_exceeded"}}"#,
            r#"{"error":{"type":"context_length_exceeded","message":"nope"}}"#,
            r#"{"error":{"code":"CONTEXT_LENGTH_EXCEEDED"}}"#,
        ] {
            let err = map(body);
            assert!(
                matches!(err, ProtocolErr::ContextWindowExceeded),
                "expected context window error for {body}, got {err:?}"
            );
        }

        // Whole-word, case-insensitive message phrases are accepted.
        for body in [
            r#"{"error":{"message":"Your prompt is too long for this model"}}"#,
            r#"{"error":{"message":"This model's maximum context length is 128000 tokens"}}"#,
            r#"{"error":{"message":"Maximum Context Window exceeded"}}"#,
        ] {
            let err = map(body);
            assert!(
                matches!(err, ProtocolErr::ContextWindowExceeded),
                "expected context window error for {body}, got {err:?}"
            );
        }

        // A generic 413 must stay a terminal, non-retryable client error. The
        // negative cases include phrases that merely *contain* the trigger text.
        for body in [
            r#"{"error":{"message":"request body exceeds the 10MB limit"}}"#,
            "Payload Too Large",
            // Real installed-state local-proxy body. It is a request-buffer
            // limit, not a context overflow, and must never trigger compaction.
            "Failed to buffer the request body: length limit exceeded",
            r#"{"error":{"message":"context lengthsunknown is not a phrase"}}"#,
            r#"{"error":{"message":"the maximum contexts were rejected"}}"#,
            r#"{"error":{"message":"too many tokensx in payload"}}"#,
        ] {
            let err = map(body);
            assert!(
                !matches!(err, ProtocolErr::ContextWindowExceeded),
                "generic 413 must not map to context window error: {body}"
            );
            assert!(!err.is_retryable(), "413 must not be retryable: {body}");
        }
    }

    #[test]
    fn request_error_owned_source_preserves_stream_delay_and_io_details() {
        let delay = std::time::Duration::from_millis(137);
        let original = ProtocolErr::Stream("stream fixture".into(), Some(delay));
        let request = ModelRequestError::from_codex_err(original);
        assert_eq!(request.to_string(), "stream disconnected before completion: stream fixture");
        assert!(std::error::Error::source(&request).unwrap().downcast_ref::<ProtocolErr>().is_some());
        let restored = request.into_codex_err();
        assert!(restored.is_retryable());
        assert!(matches!(restored, ProtocolErr::Stream(message, Some(wait))
            if message == "stream fixture" && wait == delay));
        let restored = ModelRequestError::from_codex_err(ProtocolErr::Io(
            std::io::Error::new(std::io::ErrorKind::ConnectionReset, "transient auth fixture"),
        )).into_codex_err();
        assert!(restored.is_retryable());
        assert!(matches!(restored, ProtocolErr::Io(error)
            if error.kind() == std::io::ErrorKind::ConnectionReset));
    }

    #[test]
    fn request_error_existing_typed_kinds_keep_details() {
        let details = protocol::error::InvalidModelInputError {
            message: "input fixture".into(),
            error_type: Some("invalid_request_error".into()),
            code: Some("fixture_code".into()),
            param: Some("input[2]".into()),
            input_index: Some(2),
            source: Some(protocol::error::ModelInputItemReference {
                kind: protocol::error::ModelInputItemKind::FunctionCall,
                call_id: "fixture_call".into(),
            }),
        };
        let request = ModelRequestError::from_codex_err(ProtocolErr::InvalidModelInput(details.clone()));
        let request: ModelRequestError = serde_json::from_value(serde_json::to_value(request).unwrap()).unwrap();
        assert!(matches!(request.into_codex_err(), ProtocolErr::InvalidModelInput(error) if error == details));
        let request = ModelRequestError::from_codex_err(ProtocolErr::ContextWindowExceeded);
        let request: ModelRequestError = serde_json::from_value(serde_json::to_value(request).unwrap()).unwrap();
        assert!(matches!(request.into_codex_err(), ProtocolErr::ContextWindowExceeded));
        assert!(matches!(
            ModelRequestError::from_codex_err(ProtocolErr::TurnAborted).into_codex_err(),
            ProtocolErr::TurnAborted,
        ));
    }

    #[test]
    fn request_error_legacy_serde_shape_and_fallback_remain_explicit() {
        let error = ModelRequestError::from_codex_err(ProtocolErr::InvalidRequest("fixture".into()));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json, serde_json::json!({"message": "fixture"}));
        let deserialized: ModelRequestError = serde_json::from_value(json).unwrap();
        assert!(std::error::Error::source(&deserialized).is_none());
        assert!(matches!(deserialized.into_codex_err(), ProtocolErr::Stream(_, None)));
        assert!(matches!(ModelRequestError::new("legacy").into_codex_err(), ProtocolErr::Stream(_, None)));
    }

    #[test]
    fn refresh_token_failure_survives_model_request_error_roundtrip() {
        let original = RefreshTokenFailedError::new(
            RefreshTokenFailedReason::Other,
            "external auth refresh returned the wrong workspace",
        );
        let request_error =
            ModelRequestError::from_codex_err(ProtocolErr::RefreshTokenFailed(original.clone()));
        assert_eq!(
            request_error.kind,
            Some(ModelRequestErrorKind::RefreshTokenFailed(original.clone()))
        );

        let json = serde_json::to_string(&request_error).expect("request error should serialize");
        assert!(json.contains("\"refresh_token_failed\""));
        assert!(json.contains("\"reason\":\"other\""));
        let request_error: ModelRequestError =
            serde_json::from_str(&json).expect("request error should deserialize");

        let ProtocolErr::RefreshTokenFailed(roundtripped) = request_error.into_codex_err() else {
            panic!("expected refresh token failure");
        };
        assert_eq!(roundtripped, original);
    }
}
