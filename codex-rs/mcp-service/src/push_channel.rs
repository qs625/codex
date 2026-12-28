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
//! `params.threadId` (a plain param, because rmcp drops `params._meta` for custom
//! server notifications), and the owning [`McpPushChannelSink`] routes it
//! (loading the thread first if needed).
//!
//! The channel is deliberately server-agnostic in shape but wired only for
//! servers that actually push (lark today). A server without pushes simply
//! never sends on it.
//!
//! Health is checked with an active `ping` (see [`run_push_channel`]) because
//! rmcp's streamable-http client keeps its worker — and
//! `is_transport_closed() == false` — after the server's SSE stream dies.
//! Caveat: `ping` proves the request (POST) path, not that the GET SSE stream
//! is alive. A clean SSE EOF (stream returns `None`, not `Err`) would not be
//! caught by `ping` and is not auto-reconnected by rmcp; that residual case is
//! accepted for now (lark never closes the common stream cleanly). Fully closing
//! it needs the server to surface delivery failures (rmcp `CachedTx::cache_and_send`
//! currently swallows the send error) so lark can fall back to `pending_inputs`
//! on the same message — tracked as a follow-up.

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
                // Hold the connection while it stays healthy. We cannot trust
                // the transport-closed flag alone: rmcp's streamable-http client
                // keeps its worker alive (and `is_transport_closed()` false)
                // after the server's SSE stream dies, so a lark restart would
                // otherwise leave a dead channel that silently swallows pushes.
                // Probe with `ping` and rebuild the channel on failure.
                let reason = wait_for_channel_failure(&client, &config.server_name).await;
                tracing::warn!(
                    server = %config.server_name,
                    %reason,
                    "global MCP push channel unhealthy; reconnecting"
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
            /*on_tools_list_changed*/ None,
        )
        .await?;
    Ok(client)
}

/// Resolve when the channel stops being usable, returning a short reason.
///
/// Two signals are combined because neither alone is sufficient:
/// - `is_transport_closed()` catches an explicit client-side close.
/// - a periodic `ping` catches a dead SSE stream that rmcp's worker keeps
///   "alive" (the case that would otherwise silently swallow pushes after a
///   lark restart).
async fn wait_for_channel_failure(client: &RmcpClient, server_name: &str) -> String {
    // Probe often enough that a dead SSE stream is caught quickly.
    //
    // Loss-window note: once the server's SSE stream to this client dies but the
    // MCP session still exists on the server, a push sent in the gap is cached on
    // that (soon deleted) session and is not replayed to the rebuilt one. That
    // gap is bounded by the probe interval plus the probe timeout (≈15s). It does
    // not apply to a lark restart (lark being down means its consumer is down
    // too, so no events are routed and nothing is lost); it is only the rare
    // "lark up but SSE blipped" case.
    // When the probe fails we shut the client down, which DELETEs the session on
    // the server; lark's per-session Drop then clears the dead push peer and
    // subsequent messages fall back to pending_inputs until the channel is
    // rebuilt.
    const PROBE_INTERVAL: Duration = Duration::from_secs(5);
    const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
    loop {
        tokio::time::sleep(PROBE_INTERVAL).await;
        if client.is_transport_closed().await {
            return "transport closed".to_string();
        }
        match tokio::time::timeout(PROBE_TIMEOUT, client.ping(Some(PROBE_TIMEOUT))).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return format!("ping failed: {err}"),
            Err(_) => {
                tracing::debug!(server = %server_name, "push channel ping timed out");
                return "ping timed out".to_string();
            }
        }
    }
}
