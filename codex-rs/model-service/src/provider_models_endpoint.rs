use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use codex_auth_types::AuthEnvTelemetryInput;
use codex_auth_types::AuthEnvTelemetryMetadata;
use codex_auth_types::TelemetryAuthMode;
use codex_auth_types::collect_auth_env_telemetry;
use codex_feedback_api::FeedbackRequestTags;
use codex_feedback_api::emit_feedback_request_tags_with_auth_env;
use http::HeaderMap;
use http::Method;
use model_service_api::ModelProviderInfo;
use model_service_api::Provider;
use model_service_api::SharedAuthProvider;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::auth_header_telemetry;
use model_service_api::extract_response_debug_context;
use model_service_api::map_api_error;
use model_service_api::telemetry_transport_error_message;
use tokio::time::timeout;
use transport_client::HttpTransport;
use transport_client::Request;
use transport_client::ReqwestTransport;
use transport_client::Response;
use transport_client::build_reqwest_client;
use transport_client::run_with_retry;
use transport_client_types::RequestTelemetry;
use transport_client_types::TransportError;

use crate::manager::ModelsEndpointClient;
use crate::provider_auth_support::resolve_provider_auth;
use crate::provider_runtime::model_provider_info_to_api_provider;
use protocol::error::CodexErr;
use protocol::error::Result as CoreResult;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelVisibility;
use protocol::openai_models::ModelsResponse;
use protocol::openai_models::ReasoningEffort;
use protocol::openai_models::ReasoningEffortPreset;
use protocol::openai_models::TruncationPolicyConfig;
use protocol::openai_models::InputModality;
use serde::Deserialize;

const MODELS_REFRESH_TIMEOUT: Duration = Duration::from_secs(5);
const MODELS_ENDPOINT: &str = "/models";

/// Per-attempt HTTP timeout for a `/models` refresh.
///
/// This bounds a single request (connect + send + read body) so a hung socket
/// fails fast. It is deliberately smaller than [`MODELS_REFRESH_TIMEOUT`] so a
/// retry still fits inside the overall budget.
const MODELS_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(2);

/// Backoff schedule for a `/models` refresh.
///
/// The refresh runs under [`MODELS_REFRESH_TIMEOUT`], which is far shorter than
/// the provider request retry default (`30s` base). Reusing that default would
/// make the first retryable error (5xx/429/transport) sleep past the budget, so
/// the retry never runs and a transient error is reported as a timeout. A tight
/// base keeps one retry inside the budget; a single fast success never waits.
const MODELS_REFRESH_RETRY_BASE_DELAY: Duration = Duration::from_millis(250);

/// Provider-owned OpenAI-compatible `/models` endpoint.
#[derive(Debug)]
pub(crate) struct OpenAiModelsEndpoint {
    provider_info: ModelProviderInfo,
    auth_manager: Option<SharedModelProviderAuthManager>,
    sparse_model_defaults: Option<SparseModelDefaults>,
}

#[derive(Clone, Debug)]
pub(crate) struct SparseModelDefaults {
    pub(crate) default_reasoning_level: ReasoningEffort,
    pub(crate) supported_reasoning_levels: Vec<ReasoningEffortPreset>,
    pub(crate) context_window: i64,
    pub(crate) max_context_window: i64,
    /// Capability bits a sparse `/models` response cannot express.
    ///
    /// Sparse payloads only carry ids, so these must describe the provider's
    /// real request contract. Both the remote decode path and the configured
    /// fallback catalog read them from here so the first turn and later turns
    /// describe the same model.
    pub(crate) supports_reasoning_summaries: bool,
    pub(crate) supports_parallel_tool_calls: bool,
    /// Only set when the provider's own catalog specifies it. Providers whose
    /// remote catalog is sparse (ids only) keep the generic stub policy.
    pub(crate) truncation_policy: Option<TruncationPolicyConfig>,
}

impl OpenAiModelsEndpoint {
    pub(crate) fn new(
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
        sparse_model_defaults: Option<SparseModelDefaults>,
    ) -> Self {
        Self {
            provider_info,
            auth_manager,
            sparse_model_defaults,
        }
    }

    async fn auth(&self) -> Option<codex_auth_types::RequestAuthSnapshot> {
        match self.auth_manager.as_ref() {
            Some(auth_manager) => auth_manager.auth().await,
            None => None,
        }
    }

    fn auth_env(&self) -> AuthEnvTelemetryMetadata {
        let codex_api_key_env_enabled = self
            .auth_manager
            .as_ref()
            .is_some_and(|auth_manager| auth_manager.codex_api_key_env_enabled());
        collect_auth_env_telemetry(AuthEnvTelemetryInput {
            provider_env_key: self.provider_info.env_key.as_deref(),
            codex_api_key_env_enabled,
        })
        .to_otel_metadata()
    }
}

#[async_trait]
impl ModelsEndpointClient for OpenAiModelsEndpoint {
    fn supports_provider_catalog(&self) -> bool {
        self.sparse_model_defaults.is_some()
    }

    fn has_command_auth(&self) -> bool {
        self.provider_info.has_command_auth()
    }

    async fn uses_codex_backend(&self) -> bool {
        self.auth()
            .await
            .as_ref()
            .is_some_and(codex_auth_types::RequestAuthSnapshot::uses_codex_backend)
    }

    async fn list_models(
        &self,
        client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)> {
        let _timer =
            codex_otel::start_global_timer("codex.remote_models.fetch_update.duration_ms", &[]);
        let auth = self.auth().await;
        let auth_mode = auth
            .as_ref()
            .map(codex_auth_types::RequestAuthSnapshot::auth_mode);
        let api_provider = model_provider_info_to_api_provider(&self.provider_info, auth_mode)?;
        let api_auth = resolve_provider_auth(auth.as_ref(), &self.provider_info)?;
        let transport = ReqwestTransport::new(build_reqwest_client());
        let auth_telemetry = auth_header_telemetry(api_auth.as_ref());
        let request_telemetry: Arc<dyn RequestTelemetry> = Arc::new(ModelsRequestTelemetry {
            auth_mode: auth_mode.map(|mode| TelemetryAuthMode::from(mode).to_string()),
            auth_header_attached: auth_telemetry.attached,
            auth_header_name: auth_telemetry.name,
            auth_env: self.auth_env(),
        });
        timeout(
            MODELS_REFRESH_TIMEOUT,
            list_models_request(
                &transport,
                &api_provider,
                api_auth,
                client_version,
                HeaderMap::new(),
                Some(request_telemetry),
                self.sparse_model_defaults.as_ref(),
            ),
        )
        .await
        // The refresh budget is not the CLI's child-process timeout; report the
        // real cause instead of a misleading `timeout waiting for child process`.
        .map_err(|_| {
            CodexErr::Stream(
                format!(
                    "model catalog refresh exceeded the {}s budget",
                    MODELS_REFRESH_TIMEOUT.as_secs()
                ),
                None,
            )
        })?
        // A per-attempt timeout is a provider request timeout, not the CLI's
        // child-process timeout. Map it to an explicit message instead of the
        // misleading `timeout waiting for child process to exit` that
        // `map_api_error` would otherwise produce.
        .map_err(|error| match error {
            model_service_api::ApiError::Transport(TransportError::Timeout) => {
                CodexErr::Stream(
                    format!(
                        "model catalog request timed out after {}s",
                        MODELS_ATTEMPT_TIMEOUT.as_secs()
                    ),
                    None,
                )
            }
            other => map_api_error(other),
        })
    }
}

async fn list_models_request(
    transport: &ReqwestTransport,
    provider: &Provider,
    auth: SharedAuthProvider,
    client_version: Option<&str>,
    extra_headers: HeaderMap,
    request_telemetry: Option<Arc<dyn RequestTelemetry>>,
    sparse_model_defaults: Option<&SparseModelDefaults>,
) -> Result<(Vec<ModelInfo>, Option<String>), model_service_api::ApiError> {
    // Bound the retry loop to the refresh budget instead of the provider's
    // request retry default: the default 30s backoff base would consume the
    // whole 5s budget on the first retryable error, so the retry would never
    // run and a transient 5xx/429 would be misreported as a timeout.
    let mut retry_policy = provider.retry_policy();
    retry_policy.base_delay = MODELS_REFRESH_RETRY_BASE_DELAY;
    retry_policy.max_delay = Some(MODELS_REFRESH_RETRY_BASE_DELAY);
    retry_policy.rate_limit_max_delay = Some(MODELS_REFRESH_RETRY_BASE_DELAY);
    retry_policy.rate_limit_backoff_floor = Some(MODELS_REFRESH_RETRY_BASE_DELAY);
    // One retry is enough for a transient blip inside this short budget; a
    // persistent failure falls back to cache/stub instead of stalling startup.
    retry_policy.max_attempts = Some(1);

    let response = run_with_retry(
        retry_policy,
        || {
            let mut request = provider.build_request(Method::GET, "models");
            request.headers.extend(extra_headers.clone());
            if let Some(client_version) = client_version {
                append_client_version_query(&mut request, client_version);
            }
            // Bound each attempt so a hung socket cannot eat the whole budget.
            request.timeout = Some(MODELS_ATTEMPT_TIMEOUT);
            request
        },
        |request, attempt| {
            let auth = auth.clone();
            let request_telemetry = request_telemetry.clone();
            async move {
                let start = tokio::time::Instant::now();
                let result = execute_authorized_request(transport, auth, request).await;
                if let Some(telemetry) = request_telemetry.as_ref() {
                    let (status, error) = match &result {
                        Ok(response) => (Some(response.status), None),
                        Err(error) => (http_status(error), Some(error)),
                    };
                    telemetry.on_request(attempt, status, error, start.elapsed());
                }
                result
            }
        },
    )
    .await
    .map_err(model_service_api::ApiError::from)?;

    let header_etag = response
        .headers
        .get(http::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let models_response =
        decode_models_response(&response.body, sparse_model_defaults).map_err(|error| {
            model_service_api::ApiError::Stream(format!(
                "failed to decode models response: {error}; body: {}",
                String::from_utf8_lossy(&response.body)
            ))
        })?;

    Ok((models_response.models, header_etag))
}

/// A `{"data": [...]}` catalog entry as advertised by an OpenAI-compatible
/// provider.
///
/// Providers such as Ark return rich per-model metadata in this wrapper
/// (`context_window`, `effort`, `api_supported`, `features`, `modalities`).
/// Every field past `id` is optional so a provider that advertises only ids
/// (e.g. Traex) keeps working; missing metadata falls back to the provider's
/// sparse defaults when present.
#[derive(Deserialize, Default)]
struct AdvertisedModel {
    id: String,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    context_window: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    effort: Option<AdvertisedEffort>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    api_supported: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    features: Option<AdvertisedFeatures>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    modalities: Option<AdvertisedModalities>,
    #[serde(default, deserialize_with = "deserialize_lossy_opt")]
    token_limits: Option<AdvertisedTokenLimits>,
    // `max_output_tokens` is advertised by Ark but `ModelInfo` has no field for
    // it; it is intentionally not captured rather than inventing new state.
}

/// Deserialize an optional metadata field, treating a type mismatch as absent.
///
/// A provider that reshapes one optional field (say `effort` becoming a string)
/// must not cost us the whole model; the field is simply ignored and the caller
/// falls back to sparse defaults.
fn deserialize_lossy_opt<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

#[derive(Deserialize, Default)]
struct AdvertisedEffort {
    #[serde(default)]
    default_level: Option<String>,
    #[serde(default)]
    supported_levels: Vec<String>,
}

#[derive(Deserialize, Default)]
struct AdvertisedFeatures {
    #[serde(default)]
    tools: AdvertisedTools,
}

#[derive(Deserialize, Default)]
struct AdvertisedTools {
    #[serde(default)]
    web_search: Option<bool>,
}

#[derive(Deserialize, Default)]
struct AdvertisedModalities {
    #[serde(default)]
    input_modalities: Vec<String>,
}

#[derive(Deserialize, Default)]
struct AdvertisedTokenLimits {
    #[serde(default)]
    context_window: Option<i64>,
}

#[derive(Deserialize)]
struct DataModelsResponse {
    data: Vec<serde_json::Value>,
}

fn decode_models_response(
    body: &[u8],
    sparse_model_defaults: Option<&SparseModelDefaults>,
) -> Result<ModelsResponse, serde_json::Error> {
    // `{"models": [...]}` stays the preferred shape; a provider that returns it
    // must never be reinterpreted through the `data` path.
    if let Ok(response) = serde_json::from_slice::<ModelsResponse>(body) {
        return Ok(response);
    }

    // Otherwise require the `{"data": [...]}` envelope. Anything else is still
    // rejected, so this is not a blanket "accept any JSON" relaxation.
    let parsed = serde_json::from_slice::<DataModelsResponse>(body)?;
    let raw_entries = parsed.data;
    let mut models = Vec::with_capacity(raw_entries.len());
    for value in raw_entries.iter() {
        // A single malformed entry is skipped instead of failing the batch.
        if let Ok(entry) = serde_json::from_value::<AdvertisedModel>(value.clone())
            && let Some(model) = advertised_model_to_info(entry, sparse_model_defaults)
        {
            models.push(model);
        }
    }

    if models.is_empty() && !raw_entries.is_empty() {
        // Every entry was unusable. Surface the same decode error the old path
        // produced rather than returning a silent empty catalog.
        return serde_json::from_slice::<ModelsResponse>(body);
    }

    Ok(ModelsResponse { models })
}

/// Merge one advertised entry into a `ModelInfo`, preferring the provider's own
/// response metadata over sparse defaults.
fn advertised_model_to_info(
    entry: AdvertisedModel,
    defaults: Option<&SparseModelDefaults>,
) -> Option<ModelInfo> {
    let id = entry.id.trim();
    if id.is_empty() {
        return None;
    }

    let mut model = crate::model_info::model_info_stub(id);
    model.display_name = entry
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(id)
        .to_string();
    model.visibility = ModelVisibility::List;
    model.supported_in_api = true;

    // Context window: response metadata wins, then sparse defaults. When
    // neither is present leave it unknown instead of exposing the stub's 272K
    // placeholder as an authoritative limit.
    let response_context = entry
        .context_window
        .or_else(|| entry.token_limits.as_ref().and_then(|limits| limits.context_window));
    if let Some(context_window) = response_context {
        model.context_window = Some(context_window);
        model.max_context_window = Some(context_window);
        model.used_fallback_model_metadata = false;
    } else if let Some(defaults) = defaults {
        model.context_window = Some(defaults.context_window);
        model.max_context_window = Some(defaults.max_context_window);
        model.used_fallback_model_metadata = false;
    } else {
        model.context_window = None;
        model.max_context_window = None;
        model.used_fallback_model_metadata = true;
    }

    // Reasoning effort: response levels first, defaults as fallback.
    let mut supported_levels: Vec<ReasoningEffortPreset> = entry
        .effort
        .as_ref()
        .map(|effort| {
            effort
                .supported_levels
                .iter()
                .filter_map(|level| level.parse::<ReasoningEffort>().ok())
                .map(reasoning_effort_preset)
                .collect()
        })
        .unwrap_or_default();
    if supported_levels.is_empty()
        && let Some(defaults) = defaults
    {
        supported_levels = defaults.supported_reasoning_levels.clone();
    }
    if !supported_levels.is_empty() {
        model.supported_reasoning_levels = supported_levels;
    }
    let response_default_level = entry
        .effort
        .as_ref()
        .and_then(|effort| effort.default_level.as_deref())
        .and_then(|level| level.parse::<ReasoningEffort>().ok());
    model.default_reasoning_level =
        response_default_level.or_else(|| defaults.map(|defaults| defaults.default_reasoning_level));

    // Capability bits the response cannot express still come from defaults.
    if let Some(defaults) = defaults {
        model.supports_reasoning_summaries = defaults.supports_reasoning_summaries;
        model.supports_parallel_tool_calls = defaults.supports_parallel_tool_calls;
        if let Some(truncation_policy) = defaults.truncation_policy {
            model.truncation_policy = truncation_policy;
        }
    }

    if let Some(web_search) = entry.features.as_ref().and_then(|features| features.tools.web_search) {
        model.supports_search_tool = web_search;
    }

    if let Some(modalities) = entry.modalities.as_ref() {
        let mapped: Vec<InputModality> = modalities
            .input_modalities
            .iter()
            .filter_map(|modality| match modality.as_str() {
                "text" => Some(InputModality::Text),
                "image" => Some(InputModality::Image),
                "audio" => Some(InputModality::Audio),
                // `video` and unknown tags have no ModelInfo representation.
                _ => None,
            })
            .collect();
        if !mapped.is_empty() {
            model.input_modalities = mapped;
        }
    }

    // `api_supported` is authoritative for whether the model serves a
    // Responses/Chat surface. It does not change picker visibility, which
    // stays owned by the existing catalog/picker logic.
    if let Some(api) = entry.api_supported.as_ref() {
        model.supported_in_api = ["responses", "chat/completions", "messages"]
            .iter()
            .any(|key| api.get(*key).and_then(serde_json::Value::as_bool).unwrap_or(false));
    }

    Some(model)
}

fn reasoning_effort_preset(effort: ReasoningEffort) -> ReasoningEffortPreset {
    ReasoningEffortPreset {
        effort,
        description: match effort {
            ReasoningEffort::None => "No reasoning",
            ReasoningEffort::Minimal => "Minimal reasoning",
            ReasoningEffort::Low => "Fast responses with lighter reasoning",
            ReasoningEffort::Medium => "Balances speed and reasoning depth for everyday tasks",
            ReasoningEffort::High => "Greater reasoning depth for complex problems",
            ReasoningEffort::XHigh => "Extra high reasoning depth for complex problems",
            ReasoningEffort::Max => "Maximum reasoning depth for complex problems",
            ReasoningEffort::Ultra => "Ultra reasoning depth for complex problems",
        }
        .to_string(),
    }
}

fn append_client_version_query(request: &mut Request, client_version: &str) {
    let separator = if request.url.contains('?') { '&' } else { '?' };
    request.url = format!(
        "{}{}client_version={client_version}",
        request.url, separator
    );
}

async fn execute_authorized_request(
    transport: &ReqwestTransport,
    auth: SharedAuthProvider,
    request: Request,
) -> Result<Response, TransportError> {
    let request = auth
        .apply_auth(request)
        .await
        .map_err(TransportError::from)?;
    transport.execute(request).await
}

fn http_status(error: &TransportError) -> Option<http::StatusCode> {
    match error {
        TransportError::Http { status, .. } => Some(*status),
        _ => None,
    }
}

#[derive(Clone)]
struct ModelsRequestTelemetry {
    auth_mode: Option<String>,
    auth_header_attached: bool,
    auth_header_name: Option<&'static str>,
    auth_env: AuthEnvTelemetryMetadata,
}

impl RequestTelemetry for ModelsRequestTelemetry {
    fn on_request(
        &self,
        attempt: u64,
        status: Option<http::StatusCode>,
        error: Option<&TransportError>,
        duration: Duration,
    ) {
        let success = status.is_some_and(|code| code.is_success()) && error.is_none();
        let error_message = error.map(telemetry_transport_error_message);
        let response_debug = error
            .map(extract_response_debug_context)
            .unwrap_or_default();
        let status = status.map(|status| status.as_u16());
        tracing::event!(
            target: "codex_otel.log_only",
            tracing::Level::INFO,
            event.name = "codex.api_request",
            duration_ms = %duration.as_millis(),
            http.response.status_code = status,
            success = success,
            error.message = error_message.as_deref(),
            attempt = attempt,
            endpoint = MODELS_ENDPOINT,
            auth.header_attached = self.auth_header_attached,
            auth.header_name = self.auth_header_name,
            auth.env_openai_api_key_present = self.auth_env.openai_api_key_env_present,
            auth.env_codex_api_key_present = self.auth_env.codex_api_key_env_present,
            auth.env_codex_api_key_enabled = self.auth_env.codex_api_key_env_enabled,
            auth.env_provider_key_name = self.auth_env.provider_env_key_name.as_deref(),
            auth.env_provider_key_present = self.auth_env.provider_env_key_present,
            auth.env_refresh_token_url_override_present = self.auth_env.refresh_token_url_override_present,
            auth.request_id = response_debug.request_id.as_deref(),
            auth.cf_ray = response_debug.cf_ray.as_deref(),
            auth.error = response_debug.auth_error.as_deref(),
            auth.error_code = response_debug.auth_error_code.as_deref(),
            auth.mode = self.auth_mode.as_deref(),
        );
        tracing::event!(
            target: "codex_otel.trace_safe",
            tracing::Level::INFO,
            event.name = "codex.api_request",
            duration_ms = %duration.as_millis(),
            http.response.status_code = status,
            success = success,
            error.message = error_message.as_deref(),
            attempt = attempt,
            endpoint = MODELS_ENDPOINT,
            auth.header_attached = self.auth_header_attached,
            auth.header_name = self.auth_header_name,
            auth.env_openai_api_key_present = self.auth_env.openai_api_key_env_present,
            auth.env_codex_api_key_present = self.auth_env.codex_api_key_env_present,
            auth.env_codex_api_key_enabled = self.auth_env.codex_api_key_env_enabled,
            auth.env_provider_key_name = self.auth_env.provider_env_key_name.as_deref(),
            auth.env_provider_key_present = self.auth_env.provider_env_key_present,
            auth.env_refresh_token_url_override_present = self.auth_env.refresh_token_url_override_present,
            auth.request_id = response_debug.request_id.as_deref(),
            auth.cf_ray = response_debug.cf_ray.as_deref(),
            auth.error = response_debug.auth_error.as_deref(),
            auth.error_code = response_debug.auth_error_code.as_deref(),
            auth.mode = self.auth_mode.as_deref(),
        );
        emit_feedback_request_tags_with_auth_env(
            &FeedbackRequestTags {
                endpoint: MODELS_ENDPOINT,
                auth_header_attached: self.auth_header_attached,
                auth_header_name: self.auth_header_name,
                auth_mode: self.auth_mode.as_deref(),
                auth_retry_after_unauthorized: None,
                auth_recovery_mode: None,
                auth_recovery_phase: None,
                auth_connection_reused: None,
                auth_request_id: response_debug.request_id.as_deref(),
                auth_cf_ray: response_debug.cf_ray.as_deref(),
                auth_error: response_debug.auth_error.as_deref(),
                auth_error_code: response_debug.auth_error_code.as_deref(),
                auth_recovery_followup_success: None,
                auth_recovery_followup_status: None,
            },
            &self.auth_env,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use protocol::config_types::ModelProviderAuthInfo;

    fn provider_for(base_url: String) -> ModelProviderInfo {
        ModelProviderInfo {
            base_url: Some(base_url),
            ..ModelProviderInfo::create_openai_provider(/*base_url*/ None)
        }
    }

    fn models_body() -> Vec<u8> {
        br#"{"data":[{"id":"m1","context_window":1000}]}"#.to_vec()
    }

    /// A retryable first-attempt failure (503) that recovers on retry must
    /// succeed *inside* the refresh budget. Before the fix the outer 5s timeout
    /// wrapped the retry loop whose 30s backoff base never ran the retry, so a
    /// transient blip was reported as a timeout.
    #[tokio::test]
    async fn refresh_retry_after_transient_error_succeeds_within_budget() {
        use std::time::Instant;
        use wiremock::matchers::method;
        use wiremock::matchers::path;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(models_body(), "application/json"),
            )
            .mount(&server)
            .await;

        let endpoint = OpenAiModelsEndpoint::new(
            provider_for(format!("{}/v1", server.uri())),
            None,
            None,
        );

        let start = Instant::now();
        let result = endpoint.list_models(None).await;
        let elapsed = start.elapsed();

        assert!(
            result.is_ok(),
            "a transient 503 followed by success must not fail: {:?}",
            result.err().map(|e| e.to_string())
        );
        assert!(
            elapsed < MODELS_REFRESH_TIMEOUT,
            "retry must complete inside the {MODELS_REFRESH_TIMEOUT:?} budget, took {elapsed:?}"
        );
    }

    /// A persistent retryable failure must return the *real* status error
    /// quickly, not the misleading 5s "timeout waiting for child process".
    #[tokio::test]
    async fn refresh_persistent_failure_reports_status_not_timeout() {
        use std::time::Instant;
        use wiremock::matchers::method;
        use wiremock::matchers::path;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;

        let endpoint = OpenAiModelsEndpoint::new(
            provider_for(format!("{}/v1", server.uri())),
            None,
            None,
        );

        let start = Instant::now();
        let result = endpoint.list_models(None).await;
        let elapsed = start.elapsed();

        let message = result
            .expect_err("persistent 503 must fail")
            .to_string();
        assert!(
            message.contains("503"),
            "the real HTTP status must be reported, got: {message}"
        );
        assert!(
            !message.contains("timeout waiting for child process"),
            "the misleading child-process timeout must not be used: {message}"
        );
        assert!(
            elapsed < MODELS_REFRESH_TIMEOUT,
            "a bounded retry must fail fast inside the budget, took {elapsed:?}"
        );
    }

    /// When every attempt times out at the per-attempt limit, the error must
    /// describe a provider request timeout, not the misleading CLI child-process
    /// timeout text that `map_api_error` produces for `TransportError::Timeout`.
    #[tokio::test]
    async fn refresh_attempt_timeout_reports_provider_message_not_child_process() {
        use wiremock::matchers::method;
        use wiremock::matchers::path;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        // Delay longer than the per-attempt timeout so every attempt times out.
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(models_body(), "application/json")
                    .set_delay(MODELS_ATTEMPT_TIMEOUT + Duration::from_secs(1)),
            )
            .mount(&server)
            .await;

        let endpoint = OpenAiModelsEndpoint::new(
            provider_for(format!("{}/v1", server.uri())),
            None,
            None,
        );

        let message = endpoint
            .list_models(None)
            .await
            .expect_err("a hanging endpoint must fail")
            .to_string();
        // The key contract is "no misleading child-process text". Either the
        // per-attempt timeout message or the outer budget message is accurate;
        // tolerate both so a loaded CI that pushes past 5s does not flake.
        assert!(
            message.contains("model catalog request timed out")
                || message.contains("model catalog refresh exceeded"),
            "a hung socket must report a provider timeout, got: {message}"
        );
        assert!(
            !message.contains("timeout waiting for child process"),
            "the misleading child-process timeout must not appear: {message}"
        );
    }

    fn provider_info_with_command_auth() -> ModelProviderInfo {
        ModelProviderInfo {
            auth: Some(ModelProviderAuthInfo {
                command: "print-token".to_string(),
                args: Vec::new(),
                timeout_ms: NonZeroU64::new(5_000).expect("timeout should be non-zero"),
                refresh_interval_ms: 300_000,
                cwd: std::env::current_dir()
                    .expect("current dir should be available")
                    .try_into()
                    .expect("current dir should be absolute"),
            }),
            requires_openai_auth: false,
            ..ModelProviderInfo::create_openai_provider(/*base_url*/ None)
        }
    }

    #[test]
    fn command_auth_provider_reports_command_auth_without_cached_auth() {
        let endpoint = OpenAiModelsEndpoint::new(
            provider_info_with_command_auth(),
            /*auth_manager*/ None,
            /*sparse_model_defaults*/ None,
        );

        assert!(endpoint.has_command_auth());
    }

    #[test]
    fn provider_without_command_auth_reports_no_command_auth() {
        let endpoint = OpenAiModelsEndpoint::new(
            ModelProviderInfo::create_openai_provider(/*base_url*/ None),
            /*auth_manager*/ None,
            /*sparse_model_defaults*/ None,
        );

        assert!(!endpoint.has_command_auth());
    }

    /// A sparse `/models` payload carries only ids, so capability bits must
    /// come from the provider's defaults. This is what later turns see; the
    /// configured fallback catalog must agree with it.
    #[test]
    fn sparse_decode_applies_provider_capability_bits() {
        let defaults = SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: vec![ReasoningEffortPreset {
                effort: ReasoningEffort::Low,
                description: "low".to_string(),
            }],
            context_window: 500_000,
            max_context_window: 1_048_576,
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            truncation_policy: Some(TruncationPolicyConfig::tokens(10_000)),
        };

        let response =
            decode_models_response(br#"{"data":[{"id":"deepseek-flash"}]}"#, Some(&defaults))
                .expect("sparse response should decode");

        let model = &response.models[0];
        assert_eq!(model.slug, "deepseek-flash");
        assert!(model.supports_reasoning_summaries);
        assert!(model.supports_parallel_tool_calls);
        assert_eq!(
            model.truncation_policy,
            TruncationPolicyConfig::tokens(10_000)
        );
        assert_eq!(model.context_window, Some(500_000));
    }

    /// A provider with no catalog-specified truncation policy must keep the
    /// generic stub policy rather than inheriting an invented one.
    #[test]
    fn sparse_decode_keeps_stub_truncation_when_defaults_omit_it() {
        let defaults = SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: Vec::new(),
            context_window: 500_000,
            max_context_window: 1_048_576,
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            truncation_policy: None,
        };
        let stub_policy = crate::model_info::model_info_stub("deepseek-flash").truncation_policy;

        let response =
            decode_models_response(br#"{"data":[{"id":"deepseek-flash"}]}"#, Some(&defaults))
                .expect("sparse response should decode");

        assert_eq!(response.models[0].truncation_policy, stub_policy);
    }

    /// Real Ark `/models` shape: a `{"data": [...]}` envelope whose entries
    /// carry rich metadata. Ark has no sparse defaults, so the decode must
    /// succeed with `None` and take `context_window`/`effort` from the
    /// response rather than inventing them.
    #[test]
    fn ark_data_catalog_uses_response_metadata_without_defaults() {
        let body = br#"{
            "object": "list",
            "data": [
                {
                    "id": "glm-5-4-261123",
                    "name": "glm-5-4",
                    "context_window": 1048576,
                    "effort": {"default_level": "max", "supported_levels": ["low", "high", "max"]},
                    "api_supported": {"chat/completions": true, "responses": true, "messages": true},
                    "features": {"tools": {"function_calling": true, "web_search": false}},
                    "modalities": {"input_modalities": ["text", "image", "video"]},
                    "token_limits": {"context_window": 1048576, "max_output_token_length": 131072}
                },
                {
                    "id": "gpt-6-2-sol-261117",
                    "name": "gpt-6-2-sol",
                    "context_window": 1048576,
                    "effort": {"default_level": "high", "supported_levels": ["low", "high"]}
                }
            ]
        }"#;

        let response = decode_models_response(body, /*defaults*/ None)
            .expect("ark data envelope must decode without sparse defaults");

        assert_eq!(response.models.len(), 2);
        let glm = &response.models[0];
        assert_eq!(glm.slug, "glm-5-4-261123");
        assert_eq!(glm.display_name, "glm-5-4");
        // Metadata comes from the response, not from a stub/default.
        assert_eq!(glm.context_window, Some(1_048_576));
        assert_eq!(glm.max_context_window, Some(1_048_576));
        assert_eq!(glm.default_reasoning_level, Some(ReasoningEffort::Max));
        assert_eq!(
            glm.supported_reasoning_levels
                .iter()
                .map(|preset| preset.effort)
                .collect::<Vec<_>>(),
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::High,
                ReasoningEffort::Max
            ]
        );
        assert!(glm.supported_in_api);
        assert!(!glm.supports_search_tool);
        assert_eq!(
            glm.input_modalities,
            vec![InputModality::Text, InputModality::Image]
        );
        assert!(!glm.used_fallback_model_metadata);

        let gpt = &response.models[1];
        assert_eq!(gpt.default_reasoning_level, Some(ReasoningEffort::High));
    }

    /// Ark advertises some models without any context window; the decode must
    /// leave the limit unknown rather than exposing the stub's 272K placeholder
    /// as an authoritative limit.
    #[test]
    fn ark_data_catalog_leaves_unknown_context_window_absent() {
        let body = br#"{"data":[{"id":"doubao-seedream-5-0-pro-260628","api_supported":{"images/generations":true}}]}"#;

        let response = decode_models_response(body, /*defaults*/ None)
            .expect("entry without context window should still decode");

        let model = &response.models[0];
        assert_eq!(model.context_window, None);
        assert_eq!(model.max_context_window, None);
        // No advertised chat/responses surface.
        assert!(!model.supported_in_api);
    }

    /// `{"models": [...]}` remains the preferred shape and is never routed
    /// through the `data` decoder.
    #[test]
    fn models_envelope_still_takes_priority() {
        let stub = crate::model_info::model_info_stub("preferred-model");
        let body = serde_json::to_vec(&ModelsResponse {
            models: vec![stub.clone()],
        })
        .expect("serialize models envelope");

        let response = decode_models_response(&body, /*defaults*/ None)
            .expect("models envelope should decode");

        assert_eq!(response.models.len(), 1);
        assert_eq!(response.models[0].slug, "preferred-model");
    }

    /// A single malformed entry is skipped; the rest of the batch still decodes.
    #[test]
    fn malformed_entry_is_skipped_not_fatal() {
        let body = br#"{
            "data": [
                {"id": 12345},
                {"id": "good-model", "context_window": 500000},
                {"not_an_id": true}
            ]
        }"#;

        let response = decode_models_response(body, /*defaults*/ None)
            .expect("batch with malformed entries should still decode");

        assert_eq!(response.models.len(), 1);
        assert_eq!(response.models[0].slug, "good-model");
        assert_eq!(response.models[0].context_window, Some(500_000));
    }

    /// A sparse `data[]` entry (id only) still applies provider defaults, so the
    /// Traex path keeps working.
    #[test]
    fn sparse_data_entry_still_applies_defaults() {
        let defaults = SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: vec![ReasoningEffortPreset {
                effort: ReasoningEffort::High,
                description: "high".to_string(),
            }],
            context_window: 500_000,
            max_context_window: 1_048_576,
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            truncation_policy: None,
        };

        let response = decode_models_response(
            br#"{"data":[{"id":"traex-model"}]}"#,
            Some(&defaults),
        )
        .expect("sparse data entry should decode");

        let model = &response.models[0];
        assert_eq!(model.slug, "traex-model");
        assert_eq!(model.context_window, Some(500_000));
        assert_eq!(model.max_context_window, Some(1_048_576));
        assert_eq!(model.default_reasoning_level, Some(ReasoningEffort::High));
        assert!(model.supports_reasoning_summaries);
        assert!(model.supports_parallel_tool_calls);
    }

    /// A well-formed id with a wrong-typed optional metadata field must still
    /// decode: the bad field is ignored, the model is kept, and metadata falls
    /// back to sparse defaults rather than dropping the whole entry.
    #[test]
    fn wrong_typed_metadata_field_is_ignored_not_fatal() {
        let defaults = SparseModelDefaults {
            default_reasoning_level: ReasoningEffort::High,
            supported_reasoning_levels: Vec::new(),
            context_window: 500_000,
            max_context_window: 1_048_576,
            supports_reasoning_summaries: true,
            supports_parallel_tool_calls: true,
            truncation_policy: None,
        };
        let body = br#"{
            "data": [
                {"id":"reshaped-model","effort":"max","modalities":42,"context_window":"1048576","name":7}
            ]
        }"#;

        let response = decode_models_response(body, Some(&defaults))
            .expect("a wrong-typed optional field must not fail the batch");

        assert_eq!(response.models.len(), 1);
        let model = &response.models[0];
        assert_eq!(model.slug, "reshaped-model");
        // The bad `effort`/`modalities`/`context_window`/`name` were dropped, so
        // defaults and the id-derived display name apply.
        assert_eq!(model.default_reasoning_level, Some(ReasoningEffort::High));
        assert_eq!(model.context_window, Some(500_000));
        assert_eq!(model.display_name, "reshaped-model");
    }

    /// A trimmed-but-faithful capture of the live Ark `/models` payload (real
    /// field shapes: `object`, `status`, `task_type`, `token_limits`,
    /// `modalities`, `features`, `effort`, `api_supported`). It must decode
    /// fully with no sparse defaults, including an image-generation entry that
    /// carries no context window.
    #[test]
    fn real_ark_payload_sample_decodes() {
        let body = br#"{
            "object": "list",
            "data": [
                {
                    "api_supported": {"chat/completions": true, "messages": true, "responses": true, "tokenization": true},
                    "context_window": 1048576,
                    "created": 1795401807,
                    "domain": "LLM",
                    "effort": {"default_level": "max", "supported_levels": ["low", "high", "max"]},
                    "features": {"tools": {"function_calling": true, "web_search": false}},
                    "id": "glm-5-4-261123",
                    "max_output_tokens": 131072,
                    "modalities": {"input_modalities": ["text", "image", "video"], "output_modalities": ["text"]},
                    "name": "glm-5-4",
                    "object": "model",
                    "status": "Published",
                    "task_type": ["text_generation"],
                    "token_limits": {"context_window": 1048576, "max_output_token_length": 131072}
                },
                {
                    "context_window": 1048576,
                    "effort": {"default_level": "high", "supported_levels": ["low", "medium", "high", "xhigh"]},
                    "features": {"tools": {"function_calling": true, "web_search": false}},
                    "id": "gemini-4-neon-261118",
                    "modalities": {"input_modalities": ["text", "image", "audio", "video"]},
                    "name": "gemini-4-neon",
                    "object": "model",
                    "status": "Published"
                },
                {
                    "created": 1782821774,
                    "domain": "ImageGeneration",
                    "features": {"tools": {"function_calling": false, "web_search": false}},
                    "id": "doubao-seedream-5-0-pro-260628",
                    "modalities": {"input_modalities": ["image", "text"], "output_modalities": ["image"]},
                    "name": "doubao-seedream-5-0-pro",
                    "object": "model",
                    "task_type": ["text_to_image", "image_to_image"]
                }
            ]
        }"#;

        let response = decode_models_response(body, /*defaults*/ None)
            .expect("the live Ark payload must decode");

        assert_eq!(response.models.len(), 3);

        let glm = &response.models[0];
        assert_eq!(glm.slug, "glm-5-4-261123");
        assert_eq!(glm.context_window, Some(1_048_576));
        assert_eq!(glm.default_reasoning_level, Some(ReasoningEffort::Max));

        let gemini = &response.models[1];
        assert_eq!(gemini.slug, "gemini-4-neon-261118");
        assert_eq!(
            gemini.supported_reasoning_levels
                .iter()
                .map(|preset| preset.effort)
                .collect::<Vec<_>>(),
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh
            ]
        );
        // `video`/`audio` mapping: audio maps, video is dropped.
        assert_eq!(
            gemini.input_modalities,
            vec![
                InputModality::Text,
                InputModality::Image,
                InputModality::Audio
            ]
        );

        let image_model = &response.models[2];
        assert_eq!(image_model.slug, "doubao-seedream-5-0-pro-260628");
        assert_eq!(image_model.context_window, None);
        assert_eq!(image_model.max_context_window, None);
    }
}
