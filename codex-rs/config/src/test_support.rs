//! Shared test helpers for the config crate.

use model_service_api::ModelProviderInfo;
use model_service_api::WireApi;

pub(crate) fn test_provider(name: &str) -> ModelProviderInfo {
    ModelProviderInfo {
        name: name.to_string(),
        base_url: Some("http://127.0.0.1:8061/api/codex".to_string()),
        env_key: None,
        env_key_instructions: None,
        experimental_bearer_token: None,
        auth: None,
        aws: None,
        wire_api: WireApi::Responses,
        query_params: None,
        http_headers: None,
        env_http_headers: None,
        request_max_retries: None,
        request_retry_base_delay_ms: None,
        request_retry_max_delay_ms: None,
        stream_max_retries: None,
        stream_idle_timeout_ms: None,
        websocket_connect_timeout_ms: None,
        requires_openai_auth: false,
        supports_websockets: true,
        request_compression: Default::default(),
    }
}
