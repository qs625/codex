//! Real-transport E2E for the global MCP push channel.
//!
//! Spins the actual lark StreamableHttp MCP server, connects a real rmcp
//! StreamableHttp client that registers as the global push channel (with the
//! `mcpInputRole=push` marker and the `mcp-input` capability), then dispatches
//! an inbound message and asserts it arrives on the push channel carrying
//! the target thread id (as a top-level `params.threadId`, since rmcp 0.15
//! drops `params._meta` when it deserializes a custom server notification).
//!
//! This exercises the real HTTP/SSE path (initialize → GET SSE stream →
//! server-push), not an in-process mock, so it is the evidence that the shared
//! push channel actually delivers.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use lark::create::AppCreator;
use lark::events::InboundMessage;
use lark::router::InboundRouter;
use lark::store::Store;
use lark::Identity;
use lark::LarkMcpServer;
use rmcp::ClientHandler;
use rmcp::ServiceExt;
use rmcp::model::ClientInfo;
use rmcp::model::CustomNotification;
use rmcp::model::Meta;
use rmcp::service::NotificationContext;
use rmcp::service::RoleClient;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::tower::StreamableHttpService;
use tokio_util::sync::CancellationToken;

/// Captures `notifications/mcp-input` pushes and their `_meta.threadId`.
type RecordedPushes = Arc<Mutex<Vec<(Option<String>, String)>>>;

#[derive(Clone, Default)]
struct PushRecorder {
    pushes: RecordedPushes,
}

impl ClientHandler for PushRecorder {
    fn on_custom_notification(
        &self,
        notification: CustomNotification,
        _context: NotificationContext<RoleClient>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        if notification.method == lark::subscription::MCP_INPUT_METHOD {
            let thread_id = notification
                .params
                .as_ref()
                .and_then(|params| params.get("threadId"))
                .and_then(|value| value.as_str())
                .map(str::to_string);
            let text = notification
                .params
                .as_ref()
                .and_then(|params| params.get("text"))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string();
            if let Ok(mut pushes) = self.pushes.lock() {
                pushes.push((thread_id, text));
            }
        }
        std::future::ready(())
    }

    fn get_info(&self) -> ClientInfo {
        // `ClientInfo` is the full initialize params, so we declare both the
        // `mcp-input` capability and the push-role marker here. The server reads
        // them from `initialize`.
        let mut extensions = rmcp::model::ExtensionCapabilities::new();
        extensions.insert(
            lark::subscription::MCP_INPUT_EXTENSION_KEY.to_string(),
            serde_json::Map::new(),
        );
        let mut meta = Meta::new();
        meta.0.insert(
            "mcpInputRole".to_string(),
            serde_json::Value::String("push".to_string()),
        );
        ClientInfo {
            meta: Some(meta),
            capabilities: rmcp::model::ClientCapabilities {
                extensions: Some(extensions),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn push_channel_receives_inbound_with_thread_id_over_real_http() {
    // 1. Real lark HTTP MCP server backed by an in-memory store.
    let store = Arc::new(Store::open_in_memory().await.expect("in-memory store"));
    let router = Arc::new(InboundRouter::new(Arc::clone(&store)));
    let creator = Arc::new(AppCreator::new(
        Arc::clone(&store),
        &std::env::temp_dir(),
    ));
    let service: StreamableHttpService<LarkMcpServer, LocalSessionManager> =
        StreamableHttpService::new(
            {
                let store = Arc::clone(&store);
                let router = Arc::clone(&router);
                let creator = Arc::clone(&creator);
                move || {
                    Ok(LarkMcpServer::new(
                        Identity::Bot,
                        Arc::clone(&store),
                        Arc::clone(&router),
                        Arc::clone(&creator),
                    ))
                }
            },
            Arc::new(LocalSessionManager::default()),
            StreamableHttpServerConfig {
                stateful_mode: true,
                cancellation_token: CancellationToken::new(),
                ..Default::default()
            },
        );
    let app = axum::Router::new().nest_service("/mcp", service);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_ct = CancellationToken::new();
    let server_ct_child = server_ct.clone();
    tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move { server_ct_child.cancelled_owned().await })
            .await
            .ok();
    });

    // 2. Real push-channel client over StreamableHttp, marked as the push role.
    let recorder = PushRecorder::default();
    let transport = StreamableHttpClientTransport::from_uri(format!("http://{addr}/mcp"));
    let client = recorder
        .clone()
        .serve(transport)
        .await
        .expect("push channel initialize");

    // Give `on_initialized` time to register the push peer.
    for _ in 0..100 {
        if router.has_push_peer() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        router.has_push_peer(),
        "push peer must register after initialize"
    );

    // 3. Pin a chat to a thread, then dispatch an inbound message.
    store
        .upsert_chat_route("oc_1", "thread-e2e", Some("cli_e2e"))
        .await
        .unwrap();
    let message = InboundMessage {
        input_id: "om_e2e".to_string(),
        chat_id: Some("oc_1".to_string()),
        text: "{\"text\":\"hello e2e\"}".to_string(),
        content: serde_json::json!({"message_id": "om_e2e"}),
        reply_to: None,
        root_id: None,
    };
    assert!(
        router.dispatch(Some("cli_e2e"), &message).await,
        "dispatch must route to the push channel"
    );

    // 4. Assert the push arrived with the target thread id.
    let mut observed = None;
    for _ in 0..200 {
        if let Some(first) = recorder.pushes.lock().unwrap().first().cloned() {
            observed = Some(first);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (thread_id, text) = observed.expect("push must reach the client over SSE");
    assert_eq!(thread_id.as_deref(), Some("thread-e2e"));
    assert!(text.contains("hello e2e"));

    client.cancel().await.ok();
    server_ct.cancel();
}
