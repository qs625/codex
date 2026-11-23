use std::collections::HashMap;
use std::time::Duration;

use crate::CHATGPT_CODEX_BASE_URL;
use crate::ModelProviderInfo;
use crate::Provider;
use crate::RetryConfig;
use crate::provider_transport::is_ark_endpoint;
use codex_auth_types::AuthMode;
use http::HeaderMap;
use http::header::HeaderName;
use http::header::HeaderValue;

const ARK_DEFAULT_REQUEST_MAX_RETRIES: u64 = 5;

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
    let ark = is_ark_endpoint(&base_url);
    let retry = RetryConfig {
        // This is the shared HTTP request budget, including 5xx/transport.
        // Explicit overrides still use the existing effective-value hard cap.
        max_attempts: if ark && provider.request_max_retries.is_none() {
            ARK_DEFAULT_REQUEST_MAX_RETRIES
        } else {
            provider.request_max_retries()
        },
        base_delay: Duration::from_millis(200),
        retry_429: true,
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

fn build_header_map(provider: &ModelProviderInfo) -> HeaderMap {
    let header_value = |value: &str| HeaderValue::try_from(value).ok();
    let capacity = provider.http_headers.as_ref().map_or(0, HashMap::len)
        + provider.env_http_headers.as_ref().map_or(0, HashMap::len);
    let mut headers = HeaderMap::with_capacity(capacity);
    if let Some(extra) = &provider.http_headers {
        for (k, v) in extra {
            if let (Ok(name), Some(value)) = (HeaderName::try_from(k), header_value(v)) {
                headers.insert(name, value);
            }
        }
    }

    if let Some(env_headers) = &provider.env_http_headers {
        for (header, env_var) in env_headers {
            if let Ok(val) = std::env::var(env_var)
                && !val.trim().is_empty()
                && let (Ok(name), Some(value)) =
                    (HeaderName::try_from(header), header_value(&val))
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
    fn ark_default_budget_preserves_explicit_overrides_and_other_provider_defaults() {
        for (url, default_budget, ark) in [
            ("https://ark-cn-beijing.bytedance.net/api/v3", 5, true),
            ("https://api.openai.com/v1", 5, false),
            ("https://proxy.test/api/v3", 5, false),
        ] {
            for (configured, expected) in [
                (None, default_budget),
                (Some(0), 0),
                (Some(2), 2),
                (Some(4), 4),
                (Some(100), 100),
                (Some(101), 100),
                (Some(u64::MAX), 100),
            ] {
                let provider = ModelProviderInfo {
                    name: "custom display name".into(),
                    base_url: Some(url.into()),
                    request_max_retries: configured,
                    ..Default::default()
                };
                let api = model_provider_info_to_api_provider(&provider, None);
                assert_eq!(api.retry.max_attempts, expected, "{url}/{configured:?}");
                assert_eq!(api.retry.base_delay, Duration::from_millis(200));
                assert!(api.retry.retry_5xx);
                assert!(api.retry.retry_transport);
                assert_eq!(api.retry.to_policy().rate_limit_max_delay, None);
                assert_eq!(api.retry.to_policy().rate_limit_backoff_floor, None);
                assert_eq!(
                    api.retry_policy().rate_limit_max_delay,
                    ark.then_some(Duration::from_secs(480))
                );
                assert_eq!(
                    api.retry_policy().rate_limit_backoff_floor,
                    ark.then_some(Duration::from_secs(60))
                );
            }
        }
    }

    #[test]
    fn rate_limit_retries_are_enabled_for_every_provider() {
        for (url, enabled) in [
            ("https://ark-cn-beijing.bytedance.net/api/v3", true),
            (
                "https://ARK-CN-BEIJING.BYTEDANCE.NET:443/api/v3/?ignored=value",
                true,
            ),
            ("http://ark-cn-beijing.bytedance.net/api/v3", false),
            ("https://ark-cn-beijing.bytedance.net:8443/api/v3", false),
            ("https://ark-cn-beijing.bytedance.net:65536/api/v3", false),
            ("https://ark-cn-beijing.bytedance.net:invalid/api/v3", false),
            ("https://ark-cn-beijing.bytedance.net:/api/v3", false),
            ("https://user@ark-cn-beijing.bytedance.net/api/v3", false),
            (
                "https://ark-cn-beijing.bytedance.net.other.test/api/v3",
                false,
            ),
            (
                "https://other.test/api/v3?next=ark-cn-beijing.bytedance.net",
                false,
            ),
            ("https://ark-cn-beijing.bytedance.net/api/v3-extra", false),
            (
                "https://ark-cn-beijing.bytedance.net/other?next=/api/v3",
                false,
            ),
            (
                "https://ark-cn-beijing.bytedance.net/api/v3/responses",
                false,
            ),
            ("https://ark-cn-shanghai.bytedance.net/api/v3", false),
            ("https://api.openai.com/v1", false),
            ("not a url", false),
        ] {
            let provider = ModelProviderInfo {
                name: "Ark".into(),
                base_url: Some(url.into()),
                request_max_retries: Some(4),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            assert!(api.retry.retry_429, "{url}");
            assert_eq!(
                api.retry_policy().rate_limit_backoff_floor,
                enabled.then_some(Duration::from_secs(60)),
                "{url}"
            );
            assert_eq!(
                api.retry_policy().rate_limit_max_delay,
                enabled.then_some(Duration::from_secs(480)),
                "{url}"
            );
            assert_eq!(api.retry.max_attempts, 4);
            assert_eq!(api.retry.base_delay, Duration::from_millis(200));
            assert!(api.retry.retry_5xx);
            assert!(api.retry.retry_transport);
        }
    }
}
