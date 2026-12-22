use std::time::Duration;

use anyhow::Result;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ThreadProviderKind;
use app_server_protocol::ThreadProviderListResponse;
use app_server_protocol::ThreadProviderModelSelectionMode;
use app_test_support::McpProcess;
use app_test_support::to_response;
use app_test_support::ChatGptAuthFixture;
use app_test_support::write_chatgpt_auth;
use app_test_support::write_models_cache;
use config_service::types::AuthCredentialsStoreMode;
use pretty_assertions::assert_eq;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn thread_provider_list_scopes_native_roles_and_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-access-token").plan_type("pro"),
        AuthCredentialsStoreMode::File,
    )?;
    let mut mcp = McpProcess::new_with_env(codex_home.path(), &[("OPENAI_API_KEY", None)]).await?;

    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_raw_request(
            "threadProvider/list",
            Some(serde_json::json!({ "cwd": codex_home.path() })),
        )
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let response: ThreadProviderListResponse = to_response(response)?;

    let native = response
        .data
        .iter()
        .find(|provider| provider.id == "native")
        .expect("native provider descriptor should be present");
    assert_eq!(native.display_name, "Morpheus");
    assert_eq!(native.kind, ThreadProviderKind::Native);
    assert_eq!(
        native.model_selection.mode,
        ThreadProviderModelSelectionMode::Catalog
    );
    assert!(
        native
            .model_selection
            .model_providers
            .iter()
            .any(|provider| provider == "openai")
    );
    assert!(native.capabilities.start_thread);
    assert!(native.capabilities.compact);
    assert!(!native.capabilities.workflow);
    assert!(native.capabilities.poll_event);
    assert!(native.capabilities.fork_thread);
    assert!(
        native.capabilities.restore_thread,
        "native should advertise live restore support"
    );
    assert!(
        native.capabilities.restore_snapshot,
        "native should advertise persisted snapshot restore support"
    );
    assert_eq!(
        response.data.len(),
        1,
        "threadProvider/list should expose only the native runtime provider"
    );

    Ok(())
}

#[tokio::test]
async fn thread_provider_list_includes_configured_native_model_providers() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_models_cache(codex_home.path())?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"
model = "corp-model"
model_provider = "corp"

[model_providers.corp]
name = "Corp Gateway"
base_url = "https://example.invalid/v1"
env_key = "CORP_API_KEY"
"#,
    )?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-access-token").plan_type("pro"),
        AuthCredentialsStoreMode::File,
    )?;
    let mut mcp = McpProcess::new_with_env(codex_home.path(), &[("OPENAI_API_KEY", None)]).await?;

    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;

    let request_id = mcp
        .send_raw_request(
            "threadProvider/list",
            Some(serde_json::json!({ "cwd": codex_home.path() })),
        )
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    let response: ThreadProviderListResponse = to_response(response)?;

    let native = response
        .data
        .iter()
        .find(|provider| provider.id == "native")
        .expect("native provider descriptor should be present");
    assert_eq!(
        native.model_selection.mode,
        ThreadProviderModelSelectionMode::Catalog
    );
    assert_eq!(
        native.model_selection.model_providers,
        vec!["corp".to_string(), "openai".to_string()]
    );

    Ok(())
}
