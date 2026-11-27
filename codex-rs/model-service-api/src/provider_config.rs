use std::collections::HashMap;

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
        // This is the shared HTTP request budget, including 5xx/transport.
        // `0` (or unset) resolves to `None`, meaning unlimited retries.
        max_attempts: provider.request_max_retries(),
        // Per-provider backoff, falling back to the shared 30s/10min defaults.
        base_delay: provider.request_retry_base_delay(),
        max_delay: Some(provider.request_retry_max_delay()),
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
    use std::time::Duration;

    #[test]
    fn configured_backoff_delays_override_the_shared_defaults() {
        let provider = ModelProviderInfo {
            name: "custom".into(),
            base_url: Some("https://example.test/v1".into()),
            request_retry_base_delay_ms: Some(500),
            request_retry_max_delay_ms: Some(4_000),
            ..Default::default()
        };
        let api = model_provider_info_to_api_provider(&provider, None);
        assert_eq!(api.retry.base_delay, Duration::from_millis(500));
        assert_eq!(api.retry.max_delay, Some(Duration::from_millis(4_000)));
    }

    #[test]
    fn unset_or_zero_backoff_delays_fall_back_to_the_shared_defaults() {
        for (base, max) in [(None, None), (Some(0), Some(0))] {
            let provider = ModelProviderInfo {
                name: "custom".into(),
                base_url: Some("https://example.test/v1".into()),
                request_retry_base_delay_ms: base,
                request_retry_max_delay_ms: max,
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            // A zero delay would collapse the backoff into a busy loop, so it
            // resolves to the shared 30s/10min defaults instead.
            assert_eq!(api.retry.base_delay, Duration::from_secs(30));
            assert_eq!(api.retry.max_delay, Some(Duration::from_secs(600)));
        }
    }

    #[test]
    fn unlimited_or_explicit_budget_and_uniform_backoff_for_every_provider() {
        for url in [
            "https://ark-cn-beijing.bytedance.net/api/v3",
            "https://api.openai.com/v1",
            "https://proxy.test/api/v3",
        ] {
            for (configured, expected) in [
                (None, None),
                (Some(0), None),
                (Some(2), Some(2)),
                (Some(4), Some(4)),
                (Some(100), Some(100)),
                (Some(101), Some(100)),
                (Some(u64::MAX), Some(100)),
            ] {
                let provider = ModelProviderInfo {
                    name: "custom display name".into(),
                    base_url: Some(url.into()),
                    request_max_retries: configured,
                    ..Default::default()
                };
                let api = model_provider_info_to_api_provider(&provider, None);
                assert_eq!(api.retry.max_attempts, expected, "{url}/{configured:?}");
                assert_eq!(api.retry.base_delay, Duration::from_secs(30));
                assert_eq!(api.retry.max_delay, Some(Duration::from_secs(600)));
                assert!(api.retry.retry_5xx);
                assert!(api.retry.retry_transport);
                // 429 waits inherit the same 10min ceiling as the backoff, and
                // the Ark 480s/60s floor special-case is gone.
                assert_eq!(
                    api.retry_policy().rate_limit_max_delay,
                    Some(Duration::from_secs(600))
                );
                assert_eq!(api.retry_policy().rate_limit_backoff_floor, None);
            }
        }
    }

    #[test]
    fn rate_limit_retries_use_one_uniform_policy_for_every_provider() {
        for url in [
            "https://ark-cn-beijing.bytedance.net/api/v3",
            "https://ark-cn-shanghai.bytedance.net/api/v3",
            "https://api.openai.com/v1",
            "https://proxy.test/api/v3",
            "not a url",
        ] {
            let provider = ModelProviderInfo {
                name: "Provider".into(),
                base_url: Some(url.into()),
                request_max_retries: Some(4),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            assert!(api.retry.retry_429, "{url}");
            // No provider-specific floor: 429 waits use the shared schedule.
            assert_eq!(api.retry_policy().rate_limit_backoff_floor, None, "{url}");
            assert_eq!(
                api.retry_policy().rate_limit_max_delay,
                Some(Duration::from_secs(600)),
                "{url}"
            );
            assert_eq!(api.retry.max_attempts, Some(4));
            assert_eq!(api.retry.base_delay, Duration::from_secs(30));
            assert!(api.retry.retry_5xx);
            assert!(api.retry.retry_transport);
        }
    }
}
