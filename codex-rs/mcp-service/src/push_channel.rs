//! The app-server's single global MCP push channel.
//!
//! Tool calls keep their per-thread MCP sessions: a `tools/call` still travels
//! on the calling thread's own connection, and `_meta.threadId` identifies the
//! thread (see [`crate::tool_call_execution`]). That path is unchanged.
//!
//! What *does* need to outlive a thread is the server→client push stream
//! (`notifications/mcp-input`). A per-thread connection dies when its thread is
//! unloaded, which would make an offline thread unreachable. So we hold one
//! long-lived "push" connection per server for the whole app-server process. It
//! carries no thread identity itself; each push names its target thread in
//! `params._meta.threadId`, and the owning [`McpPushChannelSink`] routes it
//! (loading the thread first if needed).
//!
//! The channel is deliberately server-agnostic in shape but wired only for
//! servers that actually push (lark today). A server without pushes simply
//! never sends on it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_types::McpPushChannelSinkHandle;
use rmcp::model::ClientCapabilities;
use rmcp::model::Implementation;
use rmcp::model::InitializeRequestParams;
use rmcp::model::Meta;
use rmcp::model::ProtocolVersion;
use rmcp_client::RmcpClient;

use crate::rmcp_client::push_channel_client_capabilities;

const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

/// One server's global push channel.
pub struct PushChannelConfig {
    pub server_name: String,
    pub url: String,
    pub bearer_token: Option<String>,
    pub http_headers: Option<HashMap<String, String>>,
    pub env_http_headers: Option<HashMap<String, String>>,
    pub store_mode: config_types::OAuthCredentialsStoreMode,
}

/// Establish the push channel and keep it alive until `shutdown` fires.
///
/// Reconnects with a fixed backoff while the process runs, so a lark restart
/// does not permanently drop pushes (messages buffered on the server side are
/// flushed on the next successful `initialize`).
pub async fn run_push_channel(
    config: PushChannelConfig,
    runtime_environment: McpRuntimeEnvironment,
    sink: McpPushChannelSinkHandle,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        match connect_once(&config, &runtime_environment, &sink).await {
            Ok(client) => {
                tracing::info!(server = %config.server_name, "global MCP push channel connected");
                backoff = Duration::from_secs(1);
                // Hold the connection until the process ends. The task lives
                // for the app-server process; dropping the runtime closes the
                // transport.
                wait_for_transport_close(&client).await;
                tracing::warn!(
                    server = %config.server_name,
                    "global MCP push channel closed; reconnecting"
                );
                client.shutdown().await;
            }
            Err(err) => {
                tracing::warn!(
                    server = %config.server_name,
                    error = %err,
                    retry_secs = backoff.as_secs(),
                    "global MCP push channel connect failed; retrying"
                );
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

async fn connect_once(
    config: &PushChannelConfig,
    runtime_environment: &McpRuntimeEnvironment,
    sink: &McpPushChannelSinkHandle,
) -> anyhow::Result<RmcpClient> {
    let http_client = runtime_environment.http_client(/*remote*/ false);
    let client = RmcpClient::new_streamable_http_client(
        &config.server_name,
        &config.url,
        config.bearer_token.clone(),
        config.http_headers.clone(),
        config.env_http_headers.clone(),
        config.store_mode,
        http_client,
        /*auth_provider*/ None,
    )
    .await?;

    let capabilities = push_channel_client_capabilities();
    let mut meta = Meta::new();
    // Marks this connection as the single global push channel. The server uses
    // it to register this peer as its only delivery target.
    meta.0.insert(
        "mcpInputRole".to_string(),
        serde_json::Value::String("push".to_string()),
    );
    let params = InitializeRequestParams {
        meta: Some(meta),
        capabilities: ClientCapabilities {
            experimental: None,
            extensions: Some(capabilities),
            roots: None,
            sampling: None,
            elicitation: None,
            tasks: None,
        },
        client_info: Implementation {
            name: "morpheus-mcp-push".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            title: Some("Morpheus push channel".into()),
            description: None,
            icons: None,
            website_url: None,
        },
        protocol_version: ProtocolVersion::V_2025_06_18,
    };

    // The push channel never initiates elicitation or tool calls; it only
    // receives pushes. The sink routes by `_meta.threadId`.
    let send_elicitation: rmcp_client::SendElicitation = Box::new(|_id, _request| {
        async move {
            Err(anyhow::anyhow!(
                "elicitation is not supported on the MCP push channel"
            ))
        }
        .boxed()
    });
    let sink = Arc::clone(sink);
    let server_name = config.server_name.clone();
    let send_mcp_input: rmcp_client::SendMcpInput = Box::new(move |payload| {
        let sink = Arc::clone(&sink);
        let server_name = server_name.clone();
        async move { sink.push(&server_name, payload).await }.boxed()
    });

    client
        .initialize(
            params,
            Some(DEFAULT_STARTUP_TIMEOUT),
            send_elicitation,
            Some(send_mcp_input),
        )
        .await?;
    Ok(client)
}

/// Resolve when the underlying transport closes.
///
/// `RmcpClient` has no async close notification, so poll the liveness signal on
/// a short interval. This is what lets a dropped push channel (lark restart)
/// reconnect instead of silently going deaf.
async fn wait_for_transport_close(client: &RmcpClient) {
    loop {
        if client.is_transport_closed().await {
            return;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
