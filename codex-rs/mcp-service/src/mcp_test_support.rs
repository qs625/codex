//! In-process fake MCP server used by `mcp-service` tests.
//!
//! The server can flip its published tool list and emit
//! `notifications/tools/list_changed`, which is what lets tests exercise the
//! live catalog refresh without spawning a real child process.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use futures::FutureExt;
use futures::future::BoxFuture;
use rmcp::ErrorData;
use rmcp::ServerHandler;
use rmcp::model::JsonObject;
use rmcp::model::ListToolsResult;
use rmcp::model::Meta;
use rmcp::model::PaginatedRequestParams;
use rmcp::model::ServerCapabilities;
use rmcp::model::ServerInfo;
use rmcp::model::Tool as RmcpTool;
use rmcp::service::NotificationContext;
use rmcp::service::RequestContext;
use rmcp::service::RoleServer;
use rmcp_client::InProcessTransportFactory;
use rmcp_client::RmcpClient;
use tokio::sync::watch;

use crate::mcp_tools_cache::ServerToolsCache;
use crate::rmcp_client::AsyncManagedClient;
use crate::rmcp_client::ManagedClient;

pub(crate) fn tool_with_connector_meta() -> RmcpTool {
    RmcpTool {
        name: "capture_file_upload".to_string().into(),
        title: None,
        description: Some("test tool".to_string().into()),
        input_schema: Arc::new(JsonObject::default()),
        output_schema: None,
        annotations: None,
        execution: None,
        icons: None,
        meta: Some(Meta(
            serde_json::json!({
                "connector_id": "connector_gmail",
                "connector_name": "Gmail",
                "connector_display_name": "Gmail",
                "connector_description": "Mail connector",
                "connectorDescription": "Mail connector",
                "connectorFutureField": "future connector metadata",
                "CONNECTOR_UPPERCASE": "uppercase connector metadata",
                "openai/fileParams": ["file"],
                "custom": "kept"
            })
            .as_object()
            .expect("object")
            .clone(),
        )),
    }
}

/// Shared state of one in-process fake server.
pub(crate) struct LocalServerState {
    fail_tools: AtomicBool,
    /// Current published tool names. Each entry becomes an `RmcpTool`.
    tools: Mutex<Vec<String>>,
    /// Number of `tools/list` calls served (successful or failed).
    list_calls: AtomicUsize,
    /// Set once the first `on_initialized` ran; the peer is stored below.
    peer: Mutex<Option<rmcp::Peer<RoleServer>>>,
    /// Broadcasts once the server has completed the MCP handshake and is able
    /// to push notifications.
    initialized: watch::Sender<bool>,
}

impl Default for LocalServerState {
    fn default() -> Self {
        Self::new(vec!["fresh_tool".to_string()])
    }
}

impl LocalServerState {
    pub(crate) fn new(tools: Vec<String>) -> Self {
        let (initialized, _rx) = watch::channel(false);
        Self {
            fail_tools: AtomicBool::new(false),
            tools: Mutex::new(tools),
            list_calls: AtomicUsize::new(0),
            peer: Mutex::new(None),
            initialized,
        }
    }

    pub(crate) fn set_fail_tools(&self, fail: bool) {
        self.fail_tools.store(fail, Ordering::Release);
    }

    pub(crate) fn set_tools(&self, tools: Vec<String>) {
        *self
            .tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = tools;
    }

    pub(crate) fn list_calls(&self) -> usize {
        self.list_calls.load(Ordering::Acquire)
    }

    /// Wait until the server handshake finished and a peer is available.
    pub(crate) async fn wait_initialized(&self) {
        let mut rx = self.initialized.subscribe();
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }

    /// Publish a new tool list and send `notifications/tools/list_changed`.
    pub(crate) async fn notify_tools_changed(&self, tools: Vec<String>) {
        self.set_tools(tools);
        self.wait_initialized().await;
        let peer = self
            .peer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .expect("peer initialized");
        peer.notify_tool_list_changed()
            .await
            .expect("tool list changed notification must send");
    }
}

pub(crate) struct LocalServer {
    state: Arc<LocalServerState>,
}

impl ServerHandler for LocalServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
            instructions: Some("local server instructions".to_string()),
            ..Default::default()
        }
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        {
            *self
                .state
                .peer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(context.peer);
        }
        self.state.initialized.send_replace(true);
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.state.list_calls.fetch_add(1, Ordering::AcqRel);
        if self.state.fail_tools.load(Ordering::Acquire) {
            return Err(ErrorData::internal_error("synthetic failure", None));
        }
        let names = self
            .state
            .tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let tools = names
            .into_iter()
            .map(|name| {
                let mut tool = tool_with_connector_meta();
                tool.name = name.into();
                tool.meta = None;
                tool
            })
            .collect();
        Ok(ListToolsResult {
            tools,
            next_cursor: None,
            meta: None,
        })
    }
}

pub(crate) struct LocalTransport {
    pub(crate) tasks: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    pub(crate) state: Arc<LocalServerState>,
}

impl LocalTransport {
    pub(crate) fn new(state: Arc<LocalServerState>) -> Self {
        Self {
            tasks: Arc::new(Mutex::new(Vec::new())),
            state,
        }
    }

    pub(crate) async fn stop_tasks(&self) {
        let tasks = std::mem::take(
            &mut *self
                .tasks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for mut task in tasks {
            match tokio::time::timeout(std::time::Duration::from_secs(3), &mut task).await {
                Ok(result) => result.expect("local server task panicked"),
                Err(_) => {
                    task.abort();
                    let _ = task.await;
                    panic!("local server did not stop");
                }
            }
        }
    }
}

impl InProcessTransportFactory for LocalTransport {
    fn open(&self) -> BoxFuture<'static, std::io::Result<tokio::io::DuplexStream>> {
        let tasks = Arc::clone(&self.tasks);
        let state = Arc::clone(&self.state);
        async move {
            use rmcp::ServiceExt;
            let (client, server) = tokio::io::duplex(4096);
            let task = tokio::spawn(async move {
                if let Ok(service) = (LocalServer { state }).serve(server).await {
                    let _ = service.waiting().await;
                }
            });
            tasks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(task);
            Ok(client)
        }
        .boxed()
    }
}

/// Start a real `ManagedClient` against the in-process fake server so tests can
/// push `notifications/tools/list_changed` from the server side.
pub(crate) async fn start_managed_client(
    server_name: &str,
    state: Arc<LocalServerState>,
    tools_cache: Option<ServerToolsCache>,
) -> (AsyncManagedClient, Arc<LocalTransport>) {
    let transport = Arc::new(LocalTransport::new(state));
    let client = RmcpClient::new_in_process_client(transport.clone())
        .await
        .expect("in-process client");
    let managed = crate::rmcp_client::start_in_process_server_task(
        server_name.to_string(),
        Arc::new(client),
        tools_cache,
    )
    .await
    .expect("start_server_task must connect to the fake server");
    (ready_async_client(managed), transport)
}

/// Wrap a ready `ManagedClient` so tests exercise the same
/// `listed_tools_shared` path the connection manager calls.
pub(crate) fn ready_async_client(managed: ManagedClient) -> AsyncManagedClient {
    AsyncManagedClient {
        client: futures::future::ready(Ok(managed)).boxed().shared(),
        startup_snapshot: None,
        startup_complete: Arc::new(AtomicBool::new(true)),
        startup_failed: Arc::new(AtomicBool::new(false)),
        cancel_token: tokio_util::sync::CancellationToken::new(),
        child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
    }
}

/// Poll until the shared catalog is dirty (the notification handler ran).
pub(crate) async fn wait_until_dirty(client: &AsyncManagedClient) {
    for _ in 0..200 {
        let Ok(managed) = client.client().await else {
            break;
        };
        if managed.catalog.is_dirty() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("server notification never marked the catalog dirty");
}
