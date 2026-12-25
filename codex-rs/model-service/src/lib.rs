mod adapters;
pub mod amazon_bedrock;
mod api_runtime_factory;
mod cache;
mod chat_completions_client;
mod client;
mod collaboration_mode_presets;
mod deps;
mod endpoint_session;
mod image_generation_client;
pub mod manager;
pub mod model_info;
pub mod remote_catalog;
mod models_client;
mod provider_auth_support;
mod provider_models_endpoint;
mod provider_runtime;
mod reasoning_preset;
mod request_headers;
mod responses_client;
mod responses_generation;
mod responses_requests;
mod responses_sse;
mod responses_websocket_client;
mod service_api;
mod source_usage;
mod usage_observation;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod transport_state;
mod transport_telemetry;
mod phase_trace;
#[doc(hidden)]
pub use phase_trace::ProviderPhase;
pub use phase_trace::performance_timings_enabled;
pub use phase_trace::initialize_performance_timings;
#[doc(hidden)]
pub use phase_trace::initialize_provider_phase_trace;
pub use phase_trace::trace_first_visible_text;
pub use phase_trace::trace_first_visible_item;
pub use phase_trace::trace_subagent_turn_start;

pub use api_runtime_factory::DefaultApiRuntimeFactory;
#[cfg(any(test, feature = "test-support"))]
pub use chat_completions_client::ChatCompletionsClient;
pub use client::AttestationContext;
pub use client::AttestationProvider;
pub use client::GenerateAttestationFuture;
#[cfg(any(test, feature = "test-support"))]
pub use client::ModelClient;
pub use client::ModelClientSession;
pub use client::Prompt;
pub use client::PromptBuildParams;
pub use client::ResponseStream;
pub use client::build_prompt;
pub use collaboration_mode_presets::builtin_collaboration_mode_presets;
pub use deps::ModelService;
pub use deps::ModelServiceRuntimeDeps;
pub use model_service_api::BearerAuthProvider;
pub use model_service_api::DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL;
pub use model_service_api::ModelProvider;
pub use model_service_api::ModelProviderFactory;
pub use model_service_api::ModelProviderFuture;
pub use model_service_api::ProviderAccountError;
pub use model_service_api::ProviderAccountResult;
pub use model_service_api::ProviderAccountState;
pub use model_service_api::ProviderCapabilities;
pub use model_service_api::SharedModelProvider;
pub use model_service_api::SharedModelProviderAuthManager;
pub use model_service_api::SharedModelProviderFactory;
pub use model_service_api::resolve_provider_auth;
pub use model_service_api::unauthenticated_auth_provider;
pub use models_client::ModelsClient;
pub use protocol::account::ProviderAccount;
pub use provider_runtime::DefaultModelProviderFactory;
pub use provider_runtime::create_model_provider;
pub use provider_runtime::create_model_provider_for_id;
pub use provider_runtime::model_provider_info_to_api_provider;
pub use responses_client::ResponsesClient;
#[cfg(any(test, feature = "test-support"))]
pub use responses_websocket_client::ResponsesWebsocketClient;
pub use transport_state::ModelTransportStateRegistry;

use std::fmt;
use std::sync::Arc;

use futures::StreamExt;
use model_service_api::ModelClientApi;
use model_service_api::ModelClientDescriptor;
use model_service_api::ModelMetadataOverride;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelRequestError;
use model_service_api::ModelResponseEvent;
use model_service_api::ModelResponseStream;
use model_service_api::ModelTurnClientApi;
use model_service_api::ModelsManagerConfig;
use model_service_api::OwnedModelTurnClientApi;
use model_service_api::ResponsesModelRequest;
use model_service_api::SharedApiRuntimeFactory;
use model_service_api::SharedModelsManager;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ModelsResponse;
use rollout_trace_api::InferenceTraceContext;
use session_telemetry_api::DisabledSessionTelemetryFactory;
use session_telemetry_api::SessionTelemetryCreateParams;
use session_telemetry_api::SessionTelemetryFactory;
use session_telemetry_api::SharedSessionTelemetry;

/// Load the bundled model catalog shipped with `model-service`.
pub fn bundled_models_response() -> std::result::Result<ModelsResponse, serde_json::Error> {
    serde_json::from_str(include_str!("../models.json"))
}

/// Version of the official OpenAI model catalog contract validated by Morpheus.
///
/// Update this only after validating request filtering, catalog decoding, cache compatibility,
/// and model-list projection against the corresponding official OpenAI Codex catalog.
pub const OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION: &str = "0.177.4";

/// Official Codex release contract implemented by ChatGPT-auth Responses requests.
///
/// The `version` header sent on ChatGPT-auth Responses requests is also the
/// backend's model-availability gate: a model the catalog advertises (e.g.
/// `gpt-6.3-astra`) is rejected with `model_not_found` /
/// `model_not_in_accessible_catalog` unless the request advertises a release
/// that knows it. So this must stay equal to
/// [`OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION`]: bumping only one of the two
/// silently makes newly listed models unusable. Keep the two constants distinct
/// in name (catalog decoding vs. request identity) but always change them
/// together.
pub const CHATGPT_RESPONSES_COMPATIBILITY_VERSION: &str =
    OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION;

fn chatgpt_responses_user_agent() -> Option<http::HeaderValue> {
    http::HeaderValue::from_str(
        &transport_client_identity::get_codex_user_agent_with_version(
            CHATGPT_RESPONSES_COMPATIBILITY_VERSION,
        ),
    )
    .ok()
}

/// Maximum response-body preview bytes embedded in a decode-failure error.
///
/// Decode failures become `ProtocolErr::Stream` messages that are persisted to
/// the rollout, surfaced in the client UI, and logged. A provider that returns
/// a large HTML error page must not turn a decode failure into a huge error.
pub(crate) const DECODE_ERROR_BODY_PREVIEW_BYTES: usize = 512;

/// Bounded, lossy UTF-8 preview of a provider response body for error messages.
pub(crate) fn decode_error_body_preview(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if text.len() <= DECODE_ERROR_BODY_PREVIEW_BYTES {
        return text.into_owned();
    }
    let mut cut = DECODE_ERROR_BODY_PREVIEW_BYTES;
    while !text.is_char_boundary(cut) {
        cut = cut.saturating_sub(1);
    }
    format!(
        "{}... (truncated, {} bytes total)",
        &text[..cut],
        body.len()
    )
}

/// Process-wide `reqwest::Client` shared by model-service transports that do
/// not already receive a client from `DefaultApiRuntimeFactory`.
///
/// `reqwest::Client` is internally `Arc`-backed and pools connections, so
/// cloning it is cheap and keeps TCP/TLS reuse across model catalog refreshes
/// and provider HTTP requests instead of rebuilding a client per request.
pub(crate) fn shared_reqwest_client() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(transport_client::build_reqwest_client)
        .clone()
}

#[cfg(test)]
mod chatgpt_responses_user_agent_tests {
    use super::*;
    #[test]
    fn chatgpt_responses_uses_validated_compatibility_version() {
        let header = chatgpt_responses_user_agent()
            .expect("ChatGPT Responses compatibility version should form a valid user agent");
        let value = header.to_str().expect("user agent should be ASCII");
        // Derive the expected value from the constant so the assertion tracks
        // the single source of truth instead of drifting when it is bumped.
        let expected = format!("/{} ", CHATGPT_RESPONSES_COMPATIBILITY_VERSION);
        assert!(
            value.contains(&expected),
            "user agent {value:?} lacks {expected:?}"
        );
        assert!(!value.contains("/0.0.0 "));
        // The request `version` header is the backend's model-availability gate:
        // 0.169.0-alpha.11.1 rejects `gpt-6.3-astra` with model_not_found, so
        // this guards against reverting to that value.
        assert_ne!(
            CHATGPT_RESPONSES_COMPATIBILITY_VERSION,
            "0.169.0-alpha.11.1"
        );
    }
}

#[cfg(test)]
mod decode_error_body_preview_tests {
    use super::*;

    #[test]
    fn short_body_is_preserved_verbatim() {
        assert_eq!(decode_error_body_preview(b"<html>bad gateway</html>"), "<html>bad gateway</html>");
    }

    #[test]
    fn large_body_is_truncated_to_bounded_preview() {
        let body = "<html>".repeat(2000);
        let preview = decode_error_body_preview(body.as_bytes());
        assert!(preview.len() < body.len());
        assert!(preview.contains("truncated"));
        assert!(preview.starts_with("<html><html>"));
    }

    #[test]
    fn truncation_respects_utf8_char_boundaries() {
        let body = "界".repeat(400);
        let preview = decode_error_body_preview(body.as_bytes());
        assert!(preview.starts_with('界'));
        assert!(preview.contains("truncated"));
    }
}
