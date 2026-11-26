use super::*;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_absolute_path::AbsolutePathBufGuard;
use pretty_assertions::assert_eq;
use std::num::NonZeroU64;
use tempfile::tempdir;

fn command_auth(command: &str) -> ModelProviderAuthInfo {
    ModelProviderAuthInfo {
        command: command.to_string(),
        args: Vec::new(),
        timeout_ms: NonZeroU64::new(5_000).unwrap(),
        refresh_interval_ms: 300_000,
        cwd: AbsolutePathBuf::current_dir().unwrap(),
    }
}

#[test]
fn test_deserialize_ollama_model_provider_toml() {
    let provider: ModelProviderInfo = toml::from_str(
        r#"
name = "Ollama"
base_url = "http://localhost:11434/v1"
"#,
    )
    .unwrap();

    assert_eq!(
        provider,
        ModelProviderInfo {
            name: "Ollama".into(),
            base_url: Some("http://localhost:11434/v1".into()),
            ..ModelProviderInfo::default()
        }
    );
}

#[test]
fn test_deserialize_azure_model_provider_toml() {
    let provider: ModelProviderInfo = toml::from_str(
        r#"
name = "Azure"
base_url = "https://example.openai.azure.com/openai"
env_key = "AZURE_OPENAI_API_KEY"
query_params = { api-version = "2025-04-01-preview" }
"#,
    )
    .unwrap();

    assert_eq!(provider.name, "Azure");
    assert_eq!(
        provider.base_url.as_deref(),
        Some("https://example.openai.azure.com/openai")
    );
    assert_eq!(provider.env_key.as_deref(), Some("AZURE_OPENAI_API_KEY"));
    assert_eq!(
        provider
            .query_params
            .as_ref()
            .and_then(|params| params.get("api-version"))
            .map(String::as_str),
        Some("2025-04-01-preview")
    );
}

#[test]
fn test_deserialize_example_model_provider_toml() {
    let provider: ModelProviderInfo = toml::from_str(
        r#"
name = "Example"
base_url = "https://example.com"
env_key = "API_KEY"
http_headers = { "X-Example-Header" = "example-value" }
env_http_headers = { "X-Example-Env-Header" = "EXAMPLE_ENV_VAR" }
"#,
    )
    .unwrap();

    assert_eq!(
        provider
            .http_headers
            .as_ref()
            .and_then(|headers| headers.get("X-Example-Header"))
            .map(String::as_str),
        Some("example-value")
    );
    assert_eq!(
        provider
            .env_http_headers
            .as_ref()
            .and_then(|headers| headers.get("X-Example-Env-Header"))
            .map(String::as_str),
        Some("EXAMPLE_ENV_VAR")
    );
}

#[test]
fn test_deserialize_chat_wire_api_shows_helpful_error() {
    let error = toml::from_str::<ModelProviderInfo>(
        r#"
name = "Legacy"
wire_api = "chat"
"#,
    )
    .unwrap_err();

    assert!(error.to_string().contains(CHAT_WIRE_API_REMOVED_ERROR));
}

#[test]
fn test_deserialize_supported_wire_apis() {
    for (configured, expected) in [
        ("responses", WireApi::Responses),
        ("chat_completions", WireApi::ChatCompletions),
        ("azure_chat_completions", WireApi::AzureChatCompletions),
    ] {
        let provider: ModelProviderInfo =
            toml::from_str(&format!("name = \"Example\"\nwire_api = \"{configured}\"")).unwrap();
        assert_eq!(provider.wire_api, expected);
    }
}

#[test]
fn test_deserialize_websocket_connect_timeout() {
    let provider: ModelProviderInfo = toml::from_str(
        r#"
name = "OpenAI"
websocket_connect_timeout_ms = 15000
supports_websockets = true
"#,
    )
    .unwrap();

    assert_eq!(provider.websocket_connect_timeout_ms, Some(15_000));
    assert_eq!(
        provider.websocket_connect_timeout(),
        Duration::from_millis(15_000)
    );
}

#[test]
fn test_retry_defaults_and_caps() {
    let mut provider = ModelProviderInfo::default();
    // Unset now means unlimited retries.
    assert_eq!(provider.request_max_retries(), None);
    assert_eq!(provider.stream_max_retries(), None);
    assert_eq!(
        provider.stream_idle_timeout(),
        Duration::from_millis(DEFAULT_STREAM_IDLE_TIMEOUT_MS)
    );

    // An explicit 0 is also unlimited.
    provider.request_max_retries = Some(0);
    provider.stream_max_retries = Some(0);
    assert_eq!(provider.request_max_retries(), None);
    assert_eq!(provider.stream_max_retries(), None);

    // A non-zero value keeps the historical hard cap.
    provider.request_max_retries = Some(MAX_REQUEST_MAX_RETRIES + 1);
    provider.stream_max_retries = Some(MAX_STREAM_MAX_RETRIES + 1);
    assert_eq!(provider.request_max_retries(), Some(MAX_REQUEST_MAX_RETRIES));
    assert_eq!(provider.stream_max_retries(), Some(MAX_STREAM_MAX_RETRIES));

    // Small values pass through unchanged.
    provider.request_max_retries = Some(3);
    provider.stream_max_retries = Some(7);
    assert_eq!(provider.request_max_retries(), Some(3));
    assert_eq!(provider.stream_max_retries(), Some(7));
}

#[test]
fn test_supports_remote_compaction_for_openai_and_azure() {
    assert!(ModelProviderInfo::create_openai_provider(None).supports_remote_compaction());
    assert!(
        ModelProviderInfo {
            name: "Azure".into(),
            ..ModelProviderInfo::default()
        }
        .supports_remote_compaction()
    );
    assert!(
        ModelProviderInfo {
            name: "Custom".into(),
            base_url: Some("https://example.openai.azure.com/openai".into()),
            ..ModelProviderInfo::default()
        }
        .supports_remote_compaction()
    );
}

#[test]
fn test_non_openai_non_azure_provider_does_not_support_remote_compaction() {
    assert!(
        !ModelProviderInfo {
            name: "Example".into(),
            base_url: Some("https://example.com/v1".into()),
            ..ModelProviderInfo::default()
        }
        .supports_remote_compaction()
    );
}

#[test]
fn test_deserialize_provider_auth_config_defaults() {
    let base_dir = tempdir().unwrap();
    let provider: ModelProviderInfo = {
        let _guard = AbsolutePathBufGuard::new(base_dir.path());
        toml::from_str(
            r#"
name = "Corp"

[auth]
command = "./scripts/print-token"
args = ["--format=text"]
"#,
        )
        .unwrap()
    };

    assert_eq!(
        provider.auth,
        Some(ModelProviderAuthInfo {
            command: "./scripts/print-token".to_string(),
            args: vec!["--format=text".to_string()],
            timeout_ms: NonZeroU64::new(5_000).unwrap(),
            refresh_interval_ms: 300_000,
            cwd: AbsolutePathBuf::resolve_path_against_base(".", base_dir.path()),
        })
    );
}

#[test]
fn test_deserialize_provider_auth_config_allows_zero_refresh_interval() {
    let base_dir = tempdir().unwrap();
    let provider: ModelProviderInfo = {
        let _guard = AbsolutePathBufGuard::new(base_dir.path());
        toml::from_str(
            r#"
name = "Corp"

[auth]
command = "./scripts/print-token"
refresh_interval_ms = 0
"#,
        )
        .unwrap()
    };

    let auth = provider.auth.expect("auth config should deserialize");
    assert_eq!(auth.refresh_interval_ms, 0);
    assert_eq!(auth.refresh_interval(), None);
}

#[test]
fn test_validate_provider_auth_rejects_empty_command_and_conflicts() {
    let provider = ModelProviderInfo {
        auth: Some(command_auth(" ")),
        ..ModelProviderInfo::default()
    };
    assert_eq!(
        provider.validate(),
        Err("provider auth.command must not be empty".to_string())
    );

    let provider = ModelProviderInfo {
        env_key: Some("API_KEY".to_string()),
        requires_openai_auth: true,
        auth: Some(command_auth("print-token")),
        ..ModelProviderInfo::default()
    };
    assert_eq!(
        provider.validate(),
        Err("provider auth cannot be combined with env_key, requires_openai_auth".to_string())
    );
}

#[test]
fn test_create_openai_provider_contract() {
    let provider =
        ModelProviderInfo::create_openai_provider(Some("https://example.test/v1".to_string()));

    assert_eq!(provider.name, OPENAI_PROVIDER_NAME);
    assert_eq!(
        provider.base_url.as_deref(),
        Some("https://example.test/v1")
    );
    assert_eq!(provider.wire_api, WireApi::Responses);
    assert!(provider.requires_openai_auth);
    assert!(provider.supports_websockets);
    assert_eq!(
        provider
            .http_headers
            .as_ref()
            .and_then(|headers| headers.get("version"))
            .map(String::as_str),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        provider
            .env_http_headers
            .as_ref()
            .and_then(|headers| headers.get("OpenAI-Organization"))
            .map(String::as_str),
        Some("OPENAI_ORGANIZATION")
    );
}

#[test]
fn test_uses_openai_actor_authorization_requires_nonempty_header_without_openai_auth() {
    let mut provider = ModelProviderInfo {
        http_headers: Some(maplit::hashmap! {
            "X-OpenAI-Actor-Authorization".to_string() => "actor-token".to_string(),
        }),
        ..ModelProviderInfo::default()
    };
    assert!(provider.uses_openai_actor_authorization());

    provider.requires_openai_auth = true;
    assert!(!provider.uses_openai_actor_authorization());
    provider.requires_openai_auth = false;
    provider.http_headers = Some(maplit::hashmap! {
        "x-openai-actor-authorization".to_string() => " ".to_string(),
    });
    assert!(!provider.uses_openai_actor_authorization());
}

#[test]
fn test_create_amazon_bedrock_provider_contract() {
    let provider = ModelProviderInfo::create_amazon_bedrock_provider(None);

    assert_eq!(provider.name, AMAZON_BEDROCK_PROVIDER_NAME);
    assert_eq!(
        provider.base_url.as_deref(),
        Some(AMAZON_BEDROCK_DEFAULT_BASE_URL)
    );
    assert_eq!(
        provider.aws,
        Some(ModelProviderAwsAuthInfo {
            profile: None,
            region: None,
        })
    );
    assert_eq!(
        provider
            .http_headers
            .as_ref()
            .and_then(|headers| headers.get(AMAZON_BEDROCK_MANTLE_CLIENT_AGENT_HEADER))
            .map(String::as_str),
        Some(AMAZON_BEDROCK_MANTLE_CLIENT_AGENT_VALUE)
    );
    assert!(!provider.requires_openai_auth);
    assert!(!provider.supports_websockets);
}

#[test]
fn test_merge_configured_model_providers_adds_custom_and_applies_bedrock_override() {
    let custom_provider = ModelProviderInfo {
        name: "Custom".to_string(),
        base_url: Some("https://example.com/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    let configured = HashMap::from([
        ("custom".to_string(), custom_provider.clone()),
        (
            AMAZON_BEDROCK_PROVIDER_ID.to_string(),
            ModelProviderInfo {
                aws: Some(ModelProviderAwsAuthInfo {
                    profile: Some("codex-bedrock".to_string()),
                    region: Some("us-west-2".to_string()),
                }),
                ..ModelProviderInfo::default()
            },
        ),
    ]);

    let merged =
        merge_configured_model_providers(built_in_model_providers(None), configured).unwrap();
    assert_eq!(merged.get("custom"), Some(&custom_provider));
    assert_eq!(
        merged
            .get(AMAZON_BEDROCK_PROVIDER_ID)
            .and_then(|provider| provider.aws.as_ref()),
        Some(&ModelProviderAwsAuthInfo {
            profile: Some("codex-bedrock".to_string()),
            region: Some("us-west-2".to_string()),
        })
    );
}

#[test]
fn test_merge_configured_model_providers_rejects_bedrock_non_default_fields() {
    let configured = HashMap::from([(
        AMAZON_BEDROCK_PROVIDER_ID.to_string(),
        ModelProviderInfo {
            name: "Custom Bedrock".to_string(),
            aws: Some(ModelProviderAwsAuthInfo {
                profile: Some("codex-bedrock".to_string()),
                region: None,
            }),
            ..ModelProviderInfo::default()
        },
    )]);

    assert_eq!(
        merge_configured_model_providers(built_in_model_providers(None), configured),
        Err(
            "model_providers.amazon-bedrock only supports changing `aws.profile` and `aws.region`; other non-default provider fields are not supported"
                .to_string()
        )
    );
}

#[test]
fn test_validate_provider_aws_rejects_conflicting_auth_and_websockets() {
    let provider = ModelProviderInfo {
        aws: Some(ModelProviderAwsAuthInfo {
            profile: None,
            region: None,
        }),
        env_key: Some("AWS_BEARER_TOKEN_BEDROCK".to_string()),
        supports_websockets: false,
        ..ModelProviderInfo::create_openai_provider(None)
    };
    assert_eq!(
        provider.validate(),
        Err("provider aws cannot be combined with env_key, requires_openai_auth".to_string())
    );

    let provider = ModelProviderInfo {
        aws: Some(ModelProviderAwsAuthInfo {
            profile: None,
            region: None,
        }),
        requires_openai_auth: false,
        supports_websockets: true,
        ..ModelProviderInfo::default()
    };
    assert_eq!(
        provider.validate(),
        Err("provider aws cannot be combined with supports_websockets".to_string())
    );
}

#[test]
fn test_validate_reserved_provider_ids_and_custom_provider_names() {
    let reserved = HashMap::from([(OPENAI_PROVIDER_ID.to_string(), ModelProviderInfo::default())]);
    assert!(
        validate_model_providers(&reserved)
            .unwrap_err()
            .contains("reserved built-in provider IDs")
    );

    let unnamed = HashMap::from([("custom".to_string(), ModelProviderInfo::default())]);
    assert_eq!(
        validate_model_providers(&unnamed),
        Err("model_providers.custom: provider name must not be empty".to_string())
    );
}

#[test]
fn test_model_option_to_provider_info_preserves_inline_contract() {
    let option = ModelOptionToml {
        model: "example-model".to_string(),
        provider: "example".to_string(),
        base_url: Some("https://example.com/v1".to_string()),
        ak: Some("access-key".to_string()),
        env_key: Some("API_KEY".to_string()),
        wire_api: None,
        query_params: Some(HashMap::from([(
            "api-version".to_string(),
            "2026-01-01".to_string(),
        )])),
        ..ModelOptionToml::default()
    };

    assert!(option.has_inline_provider_config());
    let provider = option.to_provider_info();
    assert_eq!(provider.name, "example");
    assert_eq!(provider.wire_api, WireApi::AzureChatCompletions);
    assert_eq!(
        provider.query_params,
        Some(HashMap::from([
            ("ak".to_string(), "access-key".to_string()),
            ("api-version".to_string(), "2026-01-01".to_string()),
        ]))
    );
}
