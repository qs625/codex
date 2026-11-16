use std::collections::HashMap;
use std::time::Duration;

use crate::CHATGPT_CODEX_BASE_URL;
use crate::ModelProviderInfo;
use crate::Provider;
use crate::RetryConfig;
use crate::provider_transport::is_modelhub_endpoint;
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
