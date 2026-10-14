use std::time::Duration;

use anyhow::Result;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::ModelProviderCapabilitiesReadParams;
use app_server_protocol::ModelProviderCapabilitiesReadResponse;
use app_server_protocol::RequestId;
use app_test_support::ChatGptAuthFixture;
use app_test_support::McpProcess;
use app_test_support::to_response;
use app_test_support::write_chatgpt_auth;
use config_service::types::AuthCredentialsStoreMode;
use pretty_assertions::assert_eq;
use tempfile::TempDir;
use tokio::time::timeout;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

async fn read_capabilities(mcp: &mut McpProcess) -> Result<ModelProviderCapabilitiesReadResponse> {
    timeout(DEFAULT_TIMEOUT, mcp.initialize()).await??;
    let request_id = mcp
        .send_model_provider_capabilities_read_request(ModelProviderCapabilitiesReadParams {})
        .await?;
    let response: JSONRPCResponse = timeout(
        DEFAULT_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    to_response(response)
}

#[tokio::test]
async fn read_unauthenticated_openai_provider_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    let mut mcp = McpProcess::new_with_env(codex_home.path(), &[("OPENAI_API_KEY", None)]).await?;

    let received = read_capabilities(&mut mcp).await?;

    let expected = ModelProviderCapabilitiesReadResponse {
        namespace_tools: true,
        image_generation: false,
        web_search: false,
    };
    assert_eq!(received, expected);
    Ok(())
}

#[tokio::test]
async fn read_api_key_openai_provider_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    let mut mcp = McpProcess::new_with_env(
        codex_home.path(),
        &[("OPENAI_API_KEY", Some("test-api-key"))],
    )
    .await?;

    let received = read_capabilities(&mut mcp).await?;

    assert_eq!(
        received,
        ModelProviderCapabilitiesReadResponse {
            namespace_tools: true,
            image_generation: true,
            web_search: true,
        }
    );
    Ok(())
}

#[tokio::test]
async fn read_chatgpt_openai_provider_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-token"),
        AuthCredentialsStoreMode::File,
    )?;
    let mut mcp = McpProcess::new_with_env(codex_home.path(), &[("OPENAI_API_KEY", None)]).await?;

    let received = read_capabilities(&mut mcp).await?;

    assert_eq!(
        received,
        ModelProviderCapabilitiesReadResponse {
            namespace_tools: true,
            image_generation: false,
            web_search: false,
        }
    );
    Ok(())
}

#[tokio::test]
async fn read_provider_api_key_overrides_chatgpt_snapshot_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_chatgpt_auth(
        codex_home.path(),
        ChatGptAuthFixture::new("chatgpt-token"),
        AuthCredentialsStoreMode::File,
    )?;
    let mut mcp = McpProcess::new_with_env(
        codex_home.path(),
        &[("OPENAI_API_KEY", Some("provider-api-key"))],
    )
    .await?;

    let received = read_capabilities(&mut mcp).await?;

    assert_eq!(
        received,
        ModelProviderCapabilitiesReadResponse {
            namespace_tools: true,
            image_generation: true,
            web_search: true,
        }
    );
    Ok(())
}

#[tokio::test]
async fn read_amazon_bedrock_provider_capabilities() -> Result<()> {
    let codex_home = TempDir::new()?;
    std::fs::write(
        codex_home.path().join("config.toml"),
        r#"model_provider = "amazon-bedrock"
"#,
    )?;
    let mut mcp = McpProcess::new(codex_home.path()).await?;
    let received = read_capabilities(&mut mcp).await?;

    let expected = ModelProviderCapabilitiesReadResponse {
        namespace_tools: false,
        image_generation: false,
        web_search: false,
    };
    assert_eq!(received, expected);
    Ok(())
}
