use std::collections::HashMap;
use std::time::Duration;

use crate::CHATGPT_CODEX_BASE_URL;
use crate::ModelProviderInfo;
use crate::Provider;
use crate::RetryConfig;
use codex_auth_types::AuthMode;
use http::HeaderMap;
use http::header::HeaderName;
use http::header::HeaderValue;

/// Adapts serializable provider metadata into API-client provider configuration.
pub fn model_provider_info_to_api_provider(
    provider: &ModelProviderInfo,
    auth_mode: Option<AuthMode>,
) -> Provider {
    let default_base_url = if matches!(
        auth_mode,
        Some(AuthMode::Chatgpt | AuthMode::ChatgptAuthTokens | AuthMode::AgentIdentity)
    ) {
        CHATGPT_CODEX_BASE_URL
    } else {
        "https://api.openai.com/v1"
    };
    let base_url = provider
        .base_url
        .clone()
        .unwrap_or_else(|| default_base_url.to_string());

    let headers = build_header_map(provider);
    let retry = RetryConfig {
        max_attempts: provider.request_max_retries(),
        base_delay: Duration::from_millis(200),
        retry_429: is_modelhub_endpoint(&base_url),
        retry_5xx: true,
        retry_transport: true,
    };

    Provider {
        name: provider.name.clone(),
        base_url,
        query_params: provider.query_params.clone(),
        headers,
        retry,
        stream_idle_timeout: provider.stream_idle_timeout(),
    }
}

fn is_modelhub_endpoint(base_url: &str) -> bool {
    let Ok(uri) = base_url.parse::<http::Uri>() else {
        return false;
    };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|authority| {
            // Check the complete authority: port_u16() also returns None for
            // malformed explicit ports, which must not opt into this policy.
            authority
                .as_str()
                .eq_ignore_ascii_case("aidp.bytedance.net")
                || authority
                    .as_str()
                    .eq_ignore_ascii_case("aidp.bytedance.net:443")
        })
        && uri.path().trim_end_matches('/') == "/api/modelhub/online/v2/crawl"
}

fn build_header_map(provider: &ModelProviderInfo) -> HeaderMap {
    let capacity = provider.http_headers.as_ref().map_or(0, HashMap::len)
        + provider.env_http_headers.as_ref().map_or(0, HashMap::len);
    let mut headers = HeaderMap::with_capacity(capacity);
    if let Some(extra) = &provider.http_headers {
        for (k, v) in extra {
            if let (Ok(name), Ok(value)) = (HeaderName::try_from(k), HeaderValue::try_from(v)) {
                headers.insert(name, value);
            }
        }
    }

    if let Some(env_headers) = &provider.env_http_headers {
        for (header, env_var) in env_headers {
            if let Ok(val) = std::env::var(env_var)
                && !val.trim().is_empty()
                && let (Ok(name), Ok(value)) =
                    (HeaderName::try_from(header), HeaderValue::try_from(val))
            {
                headers.insert(name, value);
            }
        }
    }

    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trusted_modelhub_endpoint_enables_rate_limit_retries() {
        for (url, enabled) in [
            (
                "https://aidp.bytedance.net/api/modelhub/online/v2/crawl",
                true,
            ),
            (
                "https://AIDP.BYTEDANCE.NET:443/api/modelhub/online/v2/crawl/?ignored=value",
                true,
            ),
            ("https://other.test/api/modelhub/online/v2/crawl", false),
            (
                "https://aidp.bytedance.net.other.test/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://aidp.bytedance.net/api/modelhub/online/v2/crawl-extra",
                false,
            ),
            (
                "https://aidp.bytedance.net/other?next=/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://aidp.bytedance.net:8443/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://aidp.bytedance.net:65536/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://aidp.bytedance.net:invalid/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://aidp.bytedance.net:/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "https://user@aidp.bytedance.net/api/modelhub/online/v2/crawl",
                false,
            ),
            (
                "http://aidp.bytedance.net/api/modelhub/online/v2/crawl",
                false,
            ),
            ("not a url", false),
            ("https://api.openai.com/v1", false),
        ] {
            let provider = ModelProviderInfo {
                name: "modelhub".into(),
                base_url: Some(url.into()),
                request_max_retries: Some(2),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            assert_eq!(api.retry.retry_429, enabled, "{url}");
            assert_eq!(api.retry.max_attempts, 2);
            assert!(api.retry.retry_5xx);
            assert!(api.retry.retry_transport);
        }
    }
}
