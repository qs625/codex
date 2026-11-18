use std::collections::HashMap;
use std::time::Duration;

use crate::CHATGPT_CODEX_BASE_URL;
use crate::ModelProviderInfo;
use crate::Provider;
use crate::RetryConfig;
use crate::provider_transport::is_ark_endpoint;
use crate::provider_transport::is_modelhub_endpoint;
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
        retry_429: is_modelhub_endpoint(&base_url) || ark,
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
    let modelhub = provider
        .base_url
        .as_deref()
        .is_some_and(is_modelhub_endpoint);
    let fail_closed = |name: &str| {
        modelhub && (name.eq_ignore_ascii_case("x-tt-logid") || name.eq_ignore_ascii_case("extra"))
    };
    let header_value = |name: &str, value: &str| {
        HeaderValue::try_from(value).ok().or_else(|| {
            // Preserve invalid explicit ModelHub declarations from either header
            // source as the existing empty-invalid case. The final-send validator
            // must return Build before transport; never send this sentinel.
            fail_closed(name).then(|| HeaderValue::from_static(""))
        })
    };
    let capacity = provider.http_headers.as_ref().map_or(0, HashMap::len)
        + provider.env_http_headers.as_ref().map_or(0, HashMap::len);
    let mut headers = HeaderMap::with_capacity(capacity);
    if let Some(extra) = &provider.http_headers {
        for (k, v) in extra {
            if let (Ok(name), Some(value)) = (HeaderName::try_from(k), header_value(k, v)) {
                if fail_closed(k) {
                    // Preserve case-variant duplicates for final-send rejection.
                    headers.append(name, value);
                } else {
                    headers.insert(name, value);
                }
            }
        }
    }

    if let Some(env_headers) = &provider.env_http_headers {
        let mut env_modelhub_headers = std::collections::HashSet::new();
        for (header, env_var) in env_headers {
            if let Ok(val) = std::env::var(env_var)
                && (!val.trim().is_empty() || fail_closed(header))
                && let (Ok(name), Some(value)) =
                    (HeaderName::try_from(header), header_value(header, &val))
            {
                if fail_closed(header) {
                    // The env layer overrides static headers, but duplicates
                    // inside the env layer remain duplicates regardless of order.
                    if env_modelhub_headers.insert(name.clone()) {
                        headers.remove(&name);
                    }
                    headers.append(name, value);
                } else {
                    headers.insert(name, value);
                }
            }
        }
    }

    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_env_modelhub_headers_use_the_same_fail_closed_path() {
        const MODE: &str = "CODEX_TEST_MODELHUB_HEADER_FIXTURE_MODE";
        const VALUE: &str = "CODEX_TEST_MODELHUB_HEADER_FIXTURE_VALUE";
        const VALID: &str = "CODEX_TEST_MODELHUB_HEADER_FIXTURE_VALID";
        if std::env::var_os(MODE).is_none() {
            // Isolate synthetic environment values without mutating the
            // process environment shared by other parallel tests.
            for value in ["invalid\nvalue", ""] {
                let status = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "provider_config::tests::invalid_env_modelhub_headers_use_the_same_fail_closed_path"])
                    .env(MODE, "child")
                    .env(VALUE, value)
                    .env(VALID, "{}")
                    .status().unwrap();
                assert!(status.success());
            }
            return;
        }
        for (url, modelhub) in [
            (
                "https://aidp.bytedance.net/api/modelhub/online/v2/crawl",
                true,
            ),
            ("https://other.test/api/modelhub/online/v2/crawl", false),
        ] {
            let provider = ModelProviderInfo {
                base_url: Some(url.into()),
                env_http_headers: Some(HashMap::from([
                    ("X-TT-LOGID".into(), VALUE.into()),
                    ("extra".into(), VALUE.into()),
                    ("ordinary".into(), VALUE.into()),
                ])),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            for name in ["x-tt-logid", "extra"] {
                if modelhub {
                    assert_eq!(api.headers[name], "");
                } else {
                    assert!(!api.headers.contains_key(name));
                }
            }
            assert!(!api.headers.contains_key("ordinary"));
        }
        for (name, alias) in [("extra", "Extra"), ("x-tt-logid", "X-TT-LOGID")] {
            let mut provider = ModelProviderInfo {
                base_url: Some("https://aidp.bytedance.net/api/modelhub/online/v2/crawl".into()),
                env_http_headers: Some(HashMap::from([
                    (name.into(), VALUE.into()),
                    (alias.into(), VALID.into()),
                ])),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            assert_eq!(api.headers.get_all(name).iter().count(), 2);
            // A single valid env declaration retains the original precedence
            // over static declarations, even invalid/duplicate static values.
            provider.http_headers = Some(HashMap::from([
                (name.into(), "invalid\nvalue".into()),
                (alias.into(), "{}".into()),
            ]));
            provider.env_http_headers = Some(HashMap::from([(name.into(), VALID.into())]));
            let api = model_provider_info_to_api_provider(&provider, None);
            assert_eq!(api.headers.get_all(name).iter().count(), 1);
            assert_eq!(api.headers[name], "{}");
        }
    }

    #[test]
    fn invalid_explicit_modelhub_headers_remain_visible_to_final_send_validation() {
        for (url, modelhub) in [
            (
                "https://aidp.bytedance.net/api/modelhub/online/v2/crawl",
                true,
            ),
            ("https://other.test/api/modelhub/online/v2/crawl", false),
        ] {
            let provider = ModelProviderInfo {
                base_url: Some(url.into()),
                http_headers: Some(HashMap::from([
                    ("X-TT-LOGID".into(), "invalid\nvalue".into()),
                    ("extra".into(), "invalid\nvalue".into()),
                    ("ordinary".into(), "invalid\nvalue".into()),
                ])),
                ..Default::default()
            };
            let api = model_provider_info_to_api_provider(&provider, None);
            for name in ["x-tt-logid", "extra"] {
                if modelhub {
                    assert_eq!(api.headers[name], "");
                } else {
                    assert!(!api.headers.contains_key(name));
                }
            }
            assert!(!api.headers.contains_key("ordinary"));
        }
    }

    #[test]
    fn ark_default_budget_preserves_explicit_overrides_and_other_provider_defaults() {
        for (url, default_budget) in [
            ("https://ark-cn-beijing.bytedance.net/api/v3", 5),
            ("https://aidp.bytedance.net/api/modelhub/online/v2/crawl", 4),
            ("https://api.openai.com/v1", 4),
            ("https://proxy.test/api/v3", 4),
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
                    (default_budget == 5).then_some(Duration::from_secs(480))
                );
                assert_eq!(
                    api.retry_policy().rate_limit_backoff_floor,
                    (default_budget == 5).then_some(Duration::from_secs(60))
                );
            }
        }
    }

    #[test]
    fn only_trusted_ark_endpoint_enables_rate_limit_retries() {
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
            assert_eq!(api.retry.retry_429, enabled, "{url}");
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
            assert!(!api.is_modelhub_endpoint());
        }
    }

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
