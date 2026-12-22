use std::time::Duration;

use anyhow::Result;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::Model;
use app_server_protocol::ModelListParams;
use app_server_protocol::ModelListResponse;
use app_server_protocol::ModelServiceTier;
use app_server_protocol::ModelUpgradeInfo;
use app_server_protocol::ReasoningEffortOption;
use app_server_protocol::RequestId;
use app_test_support::ChatGptAuthFixture;
use app_test_support::McpProcess;
use app_test_support::to_response;
use app_test_support::write_chatgpt_auth;
use app_test_support::write_models_cache;
use app_test_support::write_models_cache_with_models;
use config_service::types::AuthCredentialsStoreMode;
use model_service::OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION;
use pretty_assertions::assert_eq;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ReasoningEffort;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::path::Path;
use tempfile::TempDir;
use tokio::time::timeout;
use wiremock::Mock;
use wiremock::MockServer;
use wiremock::ResponseTemplate;
use wiremock::matchers::method;
use wiremock::matchers::path;

use super::test_helpers::init_mcp;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const INVALID_REQUEST_ERROR_CODE: i64 = -32600;

fn model_from_preset(preset: &ModelPreset, model_provider_id: &str) -> Model {
    Model {
        id: preset.id.clone(),
        model: preset.model.clone(),
        model_provider: Some(model_provider_id.to_string()),
        upgrade: preset.upgrade.as_ref().map(|upgrade| upgrade.id.clone()),
        upgrade_info: preset.upgrade.as_ref().map(|upgrade| ModelUpgradeInfo {
            model: upgrade.id.clone(),
            upgrade_copy: upgrade.upgrade_copy.clone(),
            model_link: upgrade.model_link.clone(),
            migration_markdown: upgrade.migration_markdown.clone(),
        }),
        availability_nux: preset.availability_nux.clone().map(Into::into),
        display_name: preset.display_name.clone(),
        description: preset.description.clone(),
        hidden: !preset.show_in_picker,
        supported_reasoning_efforts: preset
            .supported_reasoning_efforts
            .iter()
            .map(|preset| ReasoningEffortOption {
                reasoning_effort: preset.effort.clone(),
                description: preset.description.clone(),
            })
            .collect(),
        default_reasoning_effort: preset.default_reasoning_effort.clone(),
        input_modalities: preset.input_modalities.clone(),
        context_window: preset.context_window,
        max_context_window: preset.max_context_window,
        // `write_models_cache()` round-trips through a simplified ModelInfo fixture that does not
        // preserve personality placeholders in base instructions, so app-server list results from
        // cache report `supports_personality = false`.
        // todo(sayan): fix, maybe make roundtrip use ModelInfo only
        supports_personality: false,
        additional_speed_tiers: preset.additional_speed_tiers.clone(),
        service_tiers: preset
            .service_tiers
            .iter()
            .map(|service_tier| ModelServiceTier {
                id: service_tier.id.clone(),
                name: service_tier.name.clone(),
                description: service_tier.description.clone(),
            })
            .collect(),
        is_default: preset.is_default,
    }
}

fn expected_visible_models(model_provider_id: &str) -> Vec<Model> {
    // Filter by supported_in_api to support testing with both ChatGPT and non-ChatGPT auth modes.
    let mut presets = ModelPreset::filter_by_auth(
        thread_service::test_support::all_model_presets().clone(),
        /*chatgpt_mode*/ false,
    );

    // Mirror `ModelsManager::build_available_models()` default selection after auth filtering.
    ModelPreset::mark_default_by_picker_visibility(&mut presets);

    presets
        .iter()
        .filter(|preset| preset.show_in_picker)
        .map(|preset| {
            let mut model = model_from_preset(preset, model_provider_id);
            model.max_context_window = None;
            model
        })
        .collect()
}

async fn initialized_mcp_without_api_key(codex_home: &Path) -> Result<McpProcess> {
    let mut mcp = McpProcess::new_with_env(codex_home, &[("OPENAI_API_KEY", None)]).await?;
    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;
    Ok(mcp)
}

async fn initialized_mcp_with_chatgpt_auth(codex_home: &Path) -> Result<McpProcess> {
    write_chatgpt_auth(
        codex_home,
        ChatGptAuthFixture::new("chatgpt-access-token").plan_type("pro"),
        AuthCredentialsStoreMode::File,
    )?;
    initialized_mcp_without_api_key(codex_home).await
}

async fn read_response<T: DeserializeOwned>(mcp: &mut McpProcess, request_id: i64) -> Result<T> {
    let response: JSONRPCResponse = timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    to_response(response)
}

async fn list_models(
    mcp: &mut McpProcess,
    limit: Option<u32>,
    cursor: Option<String>,
    include_hidden: Option<bool>,
) -> Result<ModelListResponse> {
    let request_id = mcp
        .send_list_models_request(ModelListParams {
            limit,
            cursor,
            include_hidden,
        })
        .await?;
    read_response(mcp, request_id).await
}

async fn list_models_error(mcp: &mut McpProcess) -> Result<JSONRPCError> {
    let request_id = mcp
        .send_list_models_request(ModelListParams {
            limit: Some(100),
            cursor: None,
            include_hidden: None,
        })
        .await?;
    timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
    )
    .await?
}

/// A provider with no catalog (`ark`, `modelhub`) has no authoritative limit
/// for a configured model, so a `context_window` above the fallback placeholder
/// must still list instead of failing the whole `model/list` call.
#[tokio::test]
async fn list_models_accepts_configured_window_for_model_without_catalog() -> Result<()> {
    let codex_home = TempDir::new()?;
    // Seed the shared OpenAI cache so listing does not reach the network; the
    // `ark` provider has no catalog either way.
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "ark-model"
model_provider = "ark"

[model_providers.ark]
name = "Ark"
base_url = "https://example.invalid/v1"
experimental_bearer_token = "test-token"

[[model_options]]
model = "ark-model"
provider = "ark"
context_window = 500000
"#,
    )?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;

    let configured = items
        .iter()
        .find(|item| item.id == "configured:ark:ark-model")
        .expect("configured model on a catalog-less provider is listed");
    assert_eq!(configured.context_window, Some(500_000));
    assert_eq!(
        configured.max_context_window, None,
        "an unknown limit must not be reported as the 272K placeholder"
    );
    Ok(())
}

#[tokio::test]
async fn list_models_prunes_stale_model_options_after_successful_remote_refresh() -> Result<()> {
    let codex_home = TempDir::new()?;
    let models_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {
                    "id": "traex-remote",
                    "object": "model",
                }
            ]
        })))
        .mount(&models_server)
        .await;
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "traex-remote"
model_provider = "traex"
model_options = [
  {{ model = "traex-remote", provider = "traex", context_window = 123456 }},
  {{ model = "traex-gone", provider = "traex" }},
]

[model_providers.traex]
name = "TRAEX"
base_url = "{}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
"#,
            models_server.uri()
        ),
    )?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    // The configured fallback keeps the first read non-blocking, so the remote
    // refresh lands in the background; poll model/list until the one-shot prune
    // has rewritten config.toml.
    let deadline = tokio::time::Instant::now() + DEFAULT_TIMEOUT;
    loop {
        let _ = list_models(&mut mcp, Some(100), None, None).await?;
        let saved: toml::Value = toml::from_str(&std::fs::read_to_string(
            codex_home.path().join("config.toml"),
        )?)?;
        let options = saved["model_options"].as_array().unwrap();
        if options.len() == 1 {
            assert_eq!(options[0]["model"].as_str(), Some("traex-remote"));
            assert_eq!(options[0]["context_window"].as_integer(), Some(123456));
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("stale model_options row was not pruned in time: {options:?}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// When the catalog does know the model, its real limit is enforced and an
/// over-limit configured window fails `model/list` with a typed error.
#[tokio::test]
async fn list_models_rejects_configured_window_above_catalog_limit() -> Result<()> {
    let codex_home = TempDir::new()?;
    let catalog_model: ModelInfo = serde_json::from_value(json!({
        "slug": "limited-model",
        "display_name": "Limited Model",
        "description": "catalog model",
        "default_reasoning_level": "medium",
        "supported_reasoning_levels": [{"effort": "medium", "description": "medium"}],
        "shell_type": "shell_command",
        "visibility": "list",
        "supported_in_api": true,
        "priority": 0,
        "upgrade": null,
        "base_instructions": "base instructions",
        "supports_reasoning_summaries": false,
        "support_verbosity": false,
        "default_verbosity": null,
        "apply_patch_tool_type": null,
        "truncation_policy": {"mode": "bytes", "limit": 10_000},
        "supports_parallel_tool_calls": false,
        "supports_image_detail_original": false,
        "context_window": 272_000,
        "max_context_window": 272_000,
        "experimental_supported_tools": [],
    }))?;
    write_models_cache_with_models(codex_home.path(), vec![catalog_model])?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "limited-model"
model_provider = "openai"

[[model_options]]
model = "limited-model"
provider = "openai"
context_window = 500000
"#,
    )?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let error = list_models_error(&mut mcp).await?;
    assert!(
        error
            .error
            .message
            .contains("context_window 500000 exceeds max_context_window 272000"),
        "unexpected error: {:?}",
        error.error
    );
    Ok(())
}

#[tokio::test]
async fn list_models_returns_all_models_with_large_limit() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;

    let expected_models = expected_visible_models("openai");

    assert_eq!(&items[..expected_models.len()], expected_models.as_slice());
    let gpt_6_1 = items
        .iter()
        .find(|item| item.model == "gpt-6.1-sol")
        .expect("bundled cache should expose GPT-6.1 Sol");
    assert_eq!(gpt_6_1.model_provider.as_deref(), Some("openai"));
    assert!(gpt_6_1.is_default);
    assert!(items.iter().any(|item| item.model == "gpt-6-astra"));
    assert!(items.iter().any(|item| item.model == "gpt-6-sol"));
    assert!(items.iter().any(|item| item.model == "gpt-6-luna"));
    assert!(
        items
            .iter()
            .all(|item| item.model_provider.as_deref() != Some("amazon-bedrock"))
    );
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_includes_configured_custom_model() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "corp-model"
model_provider = "corp"
model_reasoning_effort = "high"

[model_providers.corp]
name = "Corp Gateway"
base_url = "https://example.invalid/v1"
env_key = "CORP_API_KEY"
"#,
    )?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;

    let configured_model = items
        .iter()
        .find(|item| item.model == "corp-model")
        .expect("configured model is present");
    assert_eq!(
        configured_model,
        &Model {
            id: "configured:corp:corp-model".to_string(),
            model: "corp-model".to_string(),
            model_provider: Some("corp".to_string()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: "corp-model".to_string(),
            description: "当前配置中的模型 · Corp Gateway".to_string(),
            hidden: false,
            supported_reasoning_efforts: vec![ReasoningEffortOption {
                reasoning_effort: ReasoningEffort::HIGH,
                description: "当前配置的默认 reasoning".to_string(),
            }],
            default_reasoning_effort: ReasoningEffort::HIGH,
            input_modalities: protocol::openai_models::default_input_modalities(),
            context_window: None,
            max_context_window: None,
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        }
    );
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_does_not_synthesize_models_for_extra_providers() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "mock-model"
model_provider = "openai"

[model_providers.corp]
name = "Corp Gateway"
base_url = "https://example.invalid/v1"
env_key = "CORP_API_KEY"
"#,
    )?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;

    assert!(
        items
            .iter()
            .all(|item| item.id != "configured:corp:mock-model")
    );
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_includes_inline_model_options() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
[[model_options]]
model = "gpt-5.5-2026-04-24"
provider = "modelhub-gpt"
base_url = "https://example.invalid/api/modelhub/online/v2/crawl"
wire_api = "azure_chat_completions"
max_tokens = 500
context_window = 128000

[model_options.query_params]
ak = "test-key"
"#,
    )?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;

    let configured_model = items
        .iter()
        .find(|item| item.id == "configured:modelhub-gpt:gpt-5.5-2026-04-24")
        .expect("inline model option is present");
    assert_eq!(
        configured_model,
        &Model {
            id: "configured:modelhub-gpt:gpt-5.5-2026-04-24".to_string(),
            model: "gpt-5.5-2026-04-24".to_string(),
            model_provider: Some("modelhub-gpt".to_string()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: "gpt-5.5-2026-04-24".to_string(),
            description: "配置文件中的模型 · modelhub-gpt".to_string(),
            hidden: false,
            supported_reasoning_efforts: Vec::new(),
            default_reasoning_effort: ReasoningEffort::NONE,
            input_modalities: protocol::openai_models::default_input_modalities(),
            context_window: Some(128_000),
            // Configured models carry no catalog limit; only the window is set.
            max_context_window: None,
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        }
    );
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_includes_configured_bedrock_provider() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
[model_providers.amazon-bedrock.aws]
profile = "codex-bedrock"
"#,
    )?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;

    assert!(items.iter().any(|item| {
        item.model_provider.as_deref() == Some("amazon-bedrock")
            && item.model == "openai.gpt-5.4"
            && item.context_window == Some(272_000)
            && item.max_context_window == Some(1_000_000)
    }));
    assert!(items.iter().any(|item| {
        item.model_provider.as_deref() == Some("amazon-bedrock")
            && item.model == "openai.gpt-oss-120b"
            && item.context_window == Some(128_000)
            && item.max_context_window == Some(128_000)
    }));
    Ok(())
}

#[tokio::test]
async fn list_models_does_not_label_openai_catalog_as_custom_provider() -> Result<()> {
    let openai_model = expected_visible_models("openai")
        .into_iter()
        .find(|model| !model.is_default)
        .expect("non-default visible model");
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "{}"
model_provider = "corp"

[model_providers.corp]
name = "Corp Gateway"
base_url = "https://example.invalid/v1"
env_key = "CORP_API_KEY"
"#,
            openai_model.model
        ),
    )?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;

    assert!(items.iter().any(|item| item == &openai_model));
    assert!(!items.iter().any(|item| {
        item.id == openai_model.id && item.model_provider.as_deref() == Some("corp")
    }));
    let matches = items
        .iter()
        .filter(|item| {
            item.model == openai_model.model && item.model_provider.as_deref() == Some("corp")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        matches,
        vec![&Model {
            id: format!("configured:corp:{}", openai_model.model),
            model: openai_model.model.clone(),
            model_provider: Some("corp".to_string()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: openai_model.model.clone(),
            description: "当前配置中的模型 · Corp Gateway".to_string(),
            hidden: false,
            supported_reasoning_efforts: vec![ReasoningEffortOption {
                reasoning_effort: ReasoningEffort::MEDIUM,
                description: "当前配置的默认 reasoning".to_string(),
            }],
            default_reasoning_effort: ReasoningEffort::MEDIUM,
            input_modalities: protocol::openai_models::default_input_modalities(),
            context_window: None,
            max_context_window: None,
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        }]
    );
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_marks_configured_catalog_model_without_duplication() -> Result<()> {
    let configured_model = expected_visible_models("openai")
        .into_iter()
        .find(|model| !model.is_default)
        .expect("non-default visible model");
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "{}"
model_provider = "openai"
"#,
            configured_model.model
        ),
    )?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;
    let matches = items
        .iter()
        .filter(|item| item.model == configured_model.model)
        .collect::<Vec<_>>();

    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, configured_model.id);
    assert!(matches[0].description.ends_with(" · 当前配置: OpenAI"));
    Ok(())
}

#[tokio::test]
async fn list_models_includes_hidden_models() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, Some(true)).await?;

    assert!(items.iter().any(|item| item.hidden));
    assert!(next_cursor.is_none());
    Ok(())
}

#[tokio::test]
async fn list_models_uses_chatgpt_remote_catalog_as_source_of_truth() -> Result<()> {
    let server = MockServer::start().await;
    let remote_model_json = json!({
        "slug": "gpt-6.1-sol",
        "display_name": "GPT-6.1-Sol",
        "description": "Latest workhorse model for coding and everyday work.",
        "default_reasoning_level": "low",
        "supported_reasoning_levels": [
            {"effort": "low", "description": "Fast responses with lighter reasoning"},
            {"effort": "medium", "description": "Balances speed and reasoning depth for everyday tasks"},
            {"effort": "high", "description": "Greater reasoning depth for complex problems"},
            {"effort": "xhigh", "description": "Extra high reasoning depth for complex problems"},
            {"effort": "max", "description": "Maximum reasoning depth for the hardest problems"},
            {"effort": "ultra", "description": "Maximum reasoning with automatic task delegation"}
        ],
        "shell_type": "shell_command",
        "visibility": "list",
        "minimal_client_version": "0.153.0",
        "supported_in_api": true,
        "priority": 1,
        "upgrade": null,
        "base_instructions": "base instructions",
        "supports_reasoning_summaries": false,
        "support_verbosity": false,
        "default_verbosity": null,
        "apply_patch_tool_type": null,
        "truncation_policy": {"mode": "bytes", "limit": 10_000},
        "supports_parallel_tool_calls": false,
        "supports_image_detail_original": false,
        "context_window": 272_000,
        "max_context_window": 272_000,
        "experimental_supported_tools": [],
        "future_catalog_field": {"must_survive_until_http_decode": true},
    });
    let remote_model: ModelInfo = serde_json::from_value(remote_model_json.clone())?;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/json")
                .set_body_json(json!({"models": [remote_model_json]})),
        )
        .expect(1)
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    let server_uri = server.uri();
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "mock-model"
approval_policy = "never"
sandbox_mode = "read-only"
openai_base_url = "{server_uri}/v1"
"#
        ),
    )?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-access-token").plan_type("pro"),
        AuthCredentialsStoreMode::File,
    )?;

    let mut mcp = initialized_mcp_without_api_key(codex_home.path()).await?;

    let ModelListResponse {
        data: items,
        next_cursor,
    } = list_models(&mut mcp, Some(100), None, None).await?;
    let mut expected_presets: Vec<ModelPreset> = vec![remote_model.into()];
    ModelPreset::mark_default_by_picker_visibility(&mut expected_presets);
    let expected_openai_items = expected_presets
        .iter()
        .map(|preset| model_from_preset(preset, "openai"))
        .collect::<Vec<_>>();

    assert_eq!(
        &items[..expected_openai_items.len()],
        expected_openai_items.as_slice()
    );
    assert!(items.iter().any(|item| {
        item.id == "gpt-6.1-sol"
            && item.model == "gpt-6.1-sol"
            && item.model_provider.as_deref() == Some("openai")
            && item.supported_reasoning_efforts
                == vec![
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::LOW,
                        description: "Fast responses with lighter reasoning".to_string(),
                    },
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::MEDIUM,
                        description: "Balances speed and reasoning depth for everyday tasks"
                            .to_string(),
                    },
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::HIGH,
                        description: "Greater reasoning depth for complex problems".to_string(),
                    },
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::XHIGH,
                        description: "Extra high reasoning depth for complex problems".to_string(),
                    },
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::MAX,
                        description: "Maximum reasoning depth for the hardest problems".to_string(),
                    },
                    ReasoningEffortOption {
                        reasoning_effort: ReasoningEffort::ULTRA,
                        description: "Maximum reasoning with automatic task delegation".to_string(),
                    },
                ]
            && item.default_reasoning_effort == ReasoningEffort::LOW
            && item.is_default
    }));
    assert!(
        items.iter().all(|item| item.model != "gpt-6-sol"),
        "a visible ChatGPT remote catalog remains authoritative over bundled fallback entries"
    );
    assert!(
        items
            .iter()
            .all(|item| item.model_provider.as_deref() != Some("amazon-bedrock"))
    );
    assert!(items.iter().any(|item| {
        item == &Model {
            id: "configured:openai:mock-model".to_string(),
            model: "mock-model".to_string(),
            model_provider: Some("openai".to_string()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: "mock-model".to_string(),
            description: "当前配置中的模型 · OpenAI".to_string(),
            hidden: false,
            supported_reasoning_efforts: vec![ReasoningEffortOption {
                reasoning_effort: ReasoningEffort::MEDIUM,
                description: "当前配置的默认 reasoning".to_string(),
            }],
            default_reasoning_effort: ReasoningEffort::MEDIUM,
            input_modalities: protocol::openai_models::default_input_modalities(),
            context_window: None,
            max_context_window: None,
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        }
    }));
    assert!(next_cursor.is_none());
    let model_requests = server
        .received_requests()
        .await
        .expect("models request should be captured");
    assert_eq!(model_requests.len(), 1, "expected a single /models request");
    assert_eq!(
        model_requests[0]
            .url
            .query_pairs()
            .find(|(key, _)| key == "client_version")
            .map(|(_, value)| value.into_owned()),
        Some(OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION.to_string())
    );
    Ok(())
}

#[tokio::test]
async fn list_models_normalizes_sparse_deepseek_catalog_metadata() -> Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "list",
            "data": [
                {"id": "deepseek-flash", "object": "model"},
                {"id": "deepseek-v4-pro", "object": "model"}
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "deepseek-flash"
model_provider = "deepseek"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "{}"
wire_api = "responses"
experimental_bearer_token = "test-token"

[[model_options]]
model = "deepseek-flash"
provider = "deepseek"

[[model_options]]
model = "deepseek-v4-pro"
provider = "deepseek"
context_window = 640000
"#,
            server.uri()
        ),
    )?;
    let mut mcp = initialized_mcp_without_api_key(codex_home.path()).await?;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;
    let flash = items
        .iter()
        .find(|item| item.model == "deepseek-flash")
        .expect("sparse provider catalog model is listed");
    assert_eq!(
        flash
            .supported_reasoning_efforts
            .iter()
            .map(|option| option.reasoning_effort.clone())
            .collect::<Vec<_>>(),
        vec![
            ReasoningEffort::LOW,
            ReasoningEffort::HIGH,
            ReasoningEffort::MAX
        ]
    );
    assert_eq!(flash.default_reasoning_effort, ReasoningEffort::HIGH);
    assert_eq!(flash.context_window, Some(500_000));
    assert_eq!(flash.max_context_window, Some(1_048_576));

    let pro = items
        .iter()
        .find(|item| item.model == "deepseek-v4-pro")
        .expect("second sparse provider catalog model is listed");
    assert_eq!(pro.context_window, Some(640_000));
    assert_eq!(pro.max_context_window, Some(1_048_576));
    assert_eq!(pro.default_reasoning_effort, ReasoningEffort::HIGH);
    Ok(())
}

#[tokio::test]
async fn list_models_hides_unauthenticated_openai_and_keeps_other_provider_catalog() -> Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {
                    "slug": "DeepSeek-V4.1-Flash-1214",
                    "display_name": "DeepSeek-V4.1-Flash-1214",
                    "description": "proxy model",
                    "default_reasoning_level": "high",
                    "supported_reasoning_levels": [
                        {"effort": "low", "description": "low"},
                        {"effort": "medium", "description": "medium"},
                        {"effort": "high", "description": "high"}
                    ],
                    "shell_type": "shell_command",
                    "visibility": "list",
                    "supported_in_api": true,
                    "priority": 1,
                    "availability_nux": null,
                    "upgrade": null,
                    "base_instructions": "",
                    "supports_reasoning_summaries": true,
                    "default_reasoning_summary": "auto",
                    "support_verbosity": false,
                    "default_verbosity": null,
                    "apply_patch_tool_type": null,
                    "web_search_tool_type": "text",
                    "truncation_policy": {"mode": "tokens", "limit": 10_000},
                    "supports_parallel_tool_calls": true,
                    "context_window": 200_000,
                    "max_context_window": 1_000_000,
                    "input_modalities": ["text", "image"],
                    "experimental_supported_tools": []
                }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let codex_home = TempDir::new()?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        format!(
            r#"
model = "DeepSeek-V4.1-Flash-1214"
model_provider = "traex"

[model_providers.traex]
name = "traex"
base_url = "{}"
wire_api = "responses"
env_key = "MORPHEUS_MODEL_TOKEN"
"#,
            server.uri()
        ),
    )?;
    let mut mcp =
        McpProcess::new_with_env(
            codex_home.path(),
            &[
                ("OPENAI_API_KEY", None),
                ("MORPHEUS_MODEL_TOKEN", Some("proxy-token")),
            ],
        )
        .await?;
    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;

    assert!(
        items
            .iter()
            .all(|item| item.model_provider.as_deref() != Some("openai")),
        "an unauthenticated sandbox must not expose the built-in openai group: {items:?}"
    );
    let traex = items
        .iter()
        .find(|item| item.model == "DeepSeek-V4.1-Flash-1214")
        .expect("model-proxy catalog should be listed");
    assert_eq!(traex.model_provider.as_deref(), Some("traex"));
    assert_eq!(traex.context_window, Some(200_000));
    assert_eq!(traex.max_context_window, Some(1_000_000));
    assert_eq!(
        traex
            .supported_reasoning_efforts
            .iter()
            .map(|effort| effort.reasoning_effort.clone())
            .collect::<Vec<_>>(),
        vec![
            ReasoningEffort::LOW,
            ReasoningEffort::MEDIUM,
            ReasoningEffort::HIGH
        ]
    );
    Ok(())
}

#[tokio::test]
async fn list_models_keeps_openai_group_when_openai_has_configured_env_key() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "gpt-6.1-sol"
model_provider = "openai"

[model_providers.openai]
name = "OpenAI"
env_key = "OPENAI_API_KEY"
"#,
    )?;
    let mut mcp = McpProcess::new_with_env(
        codex_home.path(),
        &[
            ("OPENAI_API_KEY", Some("sk-test")),
            ("MORPHEUS_MODEL_TOKEN", None),
        ],
    )
    .await?;
    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;

    assert!(
        items
            .iter()
            .any(|item| item.model_provider.as_deref() == Some("openai")),
        "an explicitly configured OpenAI credential must keep the openai group"
    );
    Ok(())
}

#[tokio::test]
async fn list_models_keeps_openai_group_when_chatgpt_authenticated() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse { data: items, .. } =
        list_models(&mut mcp, Some(100), None, None).await?;

    assert!(
        items
            .iter()
            .any(|item| item.model_provider.as_deref() == Some("openai")),
        "a ChatGPT-authenticated client must keep the openai group"
    );
    Ok(())
}

#[tokio::test]
async fn list_models_pagination_works() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    let mut mcp = initialized_mcp_with_chatgpt_auth(codex_home.path()).await?;

    let ModelListResponse {
        data: expected_models,
        ..
    } = list_models(&mut mcp, Some(100), None, None).await?;
    let mut cursor = None;
    let mut items = Vec::new();

    for _ in 0..expected_models.len() {
        let ModelListResponse {
            data: page_items,
            next_cursor,
        } = list_models(&mut mcp, Some(1), cursor.clone(), None).await?;

        assert_eq!(page_items.len(), 1);
        items.extend(page_items);

        if let Some(next_cursor) = next_cursor {
            cursor = Some(next_cursor);
        } else {
            assert_eq!(items, expected_models);
            return Ok(());
        }
    }

    panic!(
        "model pagination did not terminate after {} pages",
        expected_models.len()
    );
}

#[tokio::test]
async fn list_models_rejects_invalid_cursor() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    let mut mcp = init_mcp(codex_home.path(), DEFAULT_TIMEOUT).await?;

    let request_id = mcp
        .send_list_models_request(ModelListParams {
            limit: None,
            cursor: Some("invalid".to_string()),
            include_hidden: None,
        })
        .await?;

    let error: JSONRPCError = timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(request_id)),
    )
    .await??;

    assert_eq!(error.id, RequestId::Integer(request_id));
    assert_eq!(error.error.code, INVALID_REQUEST_ERROR_CODE);
    assert_eq!(error.error.message, "invalid cursor: invalid");
    Ok(())
}
