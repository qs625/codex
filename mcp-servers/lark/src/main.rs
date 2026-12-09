use std::sync::Arc;

use anyhow::Context;
use rmcp::ServiceExt;
use rmcp::transport::io::stdio;
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use rmcp::transport::streamable_http_server::StreamableHttpService;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use lark::Identity;
use lark::LarkMcpServer;
use lark::Store;
use lark::create::AppCreator;
use lark::router::InboundRouter;

const DEFAULT_LISTEN: &str = "127.0.0.1:8790";
const MCP_PATH: &str = "/mcp";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let home = lark::store::state_home_from_env();
    init_logging(&home);

    let store = Arc::new(Store::open(&home).await?);

    // Default transport is the standalone HTTP service (one process for all
    // threads). `--stdio` (or LARK_MCP_STDIO=1) selects the legacy stdio
    // transport, used by tests and local stdio wiring.
    if stdio_requested() {
        run_stdio(store, home).await
    } else {
        run_http(store, home, resolve_listen_addr()).await
    }
}

/// Logs always go to stderr (stdout may be the MCP stdio transport) and, when
/// the state home is writable, also to `~/.lark-mcp/logs/lark-mcp.log` so a
/// launchd-managed process keeps a durable log without external redirection.
fn init_logging(home: &std::path::Path) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(filter.clone());

    let logs_dir = lark::store::logs_dir(home);
    let file_layer = std::fs::create_dir_all(&logs_dir).ok().and_then(|()| {
        let _ = lark::store::ensure_private_dir(&logs_dir);
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(logs_dir.join("lark-mcp.log"))
            .ok()
    });

    match file_layer {
        Some(file) => {
            let file_layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .with_filter(filter);
            let _ = tracing_subscriber::registry()
                .with(stderr_layer)
                .with(file_layer)
                .try_init();
        }
        None => {
            let _ = tracing_subscriber::registry().with(stderr_layer).try_init();
        }
    }
}

fn stdio_requested() -> bool {
    if std::env::args().any(|arg| arg == "--stdio") {
        return true;
    }
    matches!(std::env::var("LARK_MCP_STDIO"), Ok(value) if !value.trim().is_empty() && value != "0")
}

fn resolve_listen_addr() -> String {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--listen"
            && let Some(value) = args.next()
        {
            return value;
        }
        if let Some(value) = arg.strip_prefix("--listen=") {
            return value.to_string();
        }
    }
    match std::env::var("LARK_MCP_LISTEN") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => DEFAULT_LISTEN.to_string(),
    }
}

async fn run_stdio(store: Arc<Store>, home: std::path::PathBuf) -> anyhow::Result<()> {
    let identity = Identity::from_env();
    let router = Arc::new(InboundRouter::new(Arc::clone(&store)));
    let creator = Arc::new(AppCreator::new(Arc::clone(&store), &home));
    creator.reconcile_on_start().await?;
    let server = LarkMcpServer::new(identity, store, router, Arc::clone(&creator));
    let running = server.serve(stdio()).await?;
    running.waiting().await?;
    creator.shutdown().await;
    Ok(())
}

async fn run_http(store: Arc<Store>, home: std::path::PathBuf, addr: String) -> anyhow::Result<()> {
    let identity = Identity::from_env();
    let cancellation_token = CancellationToken::new();

    // One process-wide router owns the single per-app `event consume` consumer
    // (lark-cli splits events across concurrent consumers) and routes each
    // inbound message to the one thread that should receive it.
    let router = Arc::new(InboundRouter::new(Arc::clone(&store)));

    // Start inbound consumers for every app already bound in `state.db` before
    // accepting sessions, so inbound push works across session churn.
    router.refresh_bound_apps().await;

    // Reap orphaned `config init` children from a previous run before serving.
    let creator = Arc::new(AppCreator::new(Arc::clone(&store), &home));
    creator.reconcile_on_start().await?;

    // A fresh `LarkMcpServer` per session keeps the captured `threadId` isolated
    // while the SQLite store is shared across all sessions in this one process.
    let service: StreamableHttpService<LarkMcpServer, LocalSessionManager> =
        StreamableHttpService::new(
            {
                let store = Arc::clone(&store);
                let router = Arc::clone(&router);
                let creator = Arc::clone(&creator);
                move || {
                    Ok(LarkMcpServer::new(
                        identity,
                        Arc::clone(&store),
                        Arc::clone(&router),
                        Arc::clone(&creator),
                    ))
                }
            },
            Arc::new(LocalSessionManager::default()),
            StreamableHttpServerConfig {
                stateful_mode: true,
                cancellation_token: cancellation_token.child_token(),
                ..Default::default()
            },
        );

    let router = axum::Router::new().nest_service(MCP_PATH, service);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind lark MCP HTTP listener on {addr}"))?;
    let local = listener.local_addr()?;
    tracing::info!(%local, path = MCP_PATH, "lark MCP HTTP service listening");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move { cancellation_token.cancelled_owned().await })
        .await
        .context("lark MCP HTTP server exited")?;
    // Graceful shutdown: never leave a blocking `config init` child behind.
    creator.shutdown().await;
    Ok(())
}
