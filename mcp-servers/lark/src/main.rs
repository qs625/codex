use std::net::SocketAddr;
use std::net::ToSocketAddrs;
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

    // Reject a non-loopback listen address before touching the state dir.
    let listen_addr = if stdio_requested() {
        None
    } else {
        Some(validate_listen_addr(&resolve_listen_addr())?)
    };
    let store = Arc::new(Store::open(&home).await?);

    // Default transport is the standalone HTTP service (one process for all
    // threads). `--stdio` (or LARK_MCP_STDIO=1) selects the legacy stdio
    // transport, used by tests and local stdio wiring.
    match listen_addr {
        Some(addr) => run_http(store, home, addr).await,
        None => run_stdio(store, home).await,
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
    resolve_listen_addr_from(
        std::env::args().skip(1),
        std::env::var("LARK_MCP_LISTEN").ok(),
    )
}

fn resolve_listen_addr_from<I>(args: I, env: Option<String>) -> String
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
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
    match env {
        Some(value) if !value.trim().is_empty() => value,
        _ => DEFAULT_LISTEN.to_string(),
    }
}

/// The HTTP service has no authentication and can send messages as the bound
/// bot, so it may only listen on loopback. Accept an IP:port or a hostname that
/// resolves exclusively to loopback addresses.
fn validate_listen_addr(addr: &str) -> anyhow::Result<SocketAddr> {
    if let Ok(socket_addr) = addr.parse::<SocketAddr>() {
        if socket_addr.ip().is_loopback() {
            return Ok(socket_addr);
        }
        anyhow::bail!(
            "refusing to bind lark MCP HTTP on non-loopback address {addr}; the service has no authentication"
        );
    }
    let resolved: Vec<SocketAddr> = addr
        .to_socket_addrs()
        .with_context(|| format!("resolve lark MCP listen address {addr}"))?
        .collect();
    let Some(first) = resolved.first().copied() else {
        anyhow::bail!("lark MCP listen address {addr} resolved to no addresses");
    };
    if resolved.iter().all(|candidate| candidate.ip().is_loopback()) {
        return Ok(first);
    }
    anyhow::bail!(
        "refusing to bind lark MCP HTTP on non-loopback address {addr}; the service has no authentication"
    );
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

async fn run_http(
    store: Arc<Store>,
    home: std::path::PathBuf,
    listen_addr: SocketAddr,
) -> anyhow::Result<()> {
    let identity = Identity::from_env();
    let cancellation_token = CancellationToken::new();
    // SIGTERM/SIGINT must cancel the token: that stops the HTTP/SSE sessions and
    // lets the code below run `creator.shutdown()` instead of leaving a
    // supervised `config init` process group behind.
    tokio::spawn(wait_for_shutdown_signal(
        cancellation_token.clone(),
        shutdown_signal(),
    ));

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
    let listener = tokio::net::TcpListener::bind(listen_addr)
        .await
        .with_context(|| format!("bind lark MCP HTTP listener on {listen_addr}"))?;
    let local = listener.local_addr()?;
    tracing::info!(%local, path = MCP_PATH, "lark MCP HTTP service listening");
    axum::serve(listener, router)
        .with_graceful_shutdown({
            let cancellation_token = cancellation_token.clone();
            async move { cancellation_token.cancelled_owned().await }
        })
        .await
        .context("lark MCP HTTP server exited")?;
    // Graceful shutdown: never leave a blocking `config init` child behind.
    creator.shutdown().await;
    Ok(())
}

async fn wait_for_shutdown_signal<F>(cancellation_token: CancellationToken, signal: F)
where
    F: std::future::Future<Output = &'static str>,
{
    let reason = tokio::select! {
        reason = signal => reason,
        _ = cancellation_token.cancelled() => return,
    };
    tracing::info!(signal = reason, "received shutdown signal; shutting down");
    cancellation_token.cancel();
}

#[cfg(unix)]
async fn shutdown_signal() -> &'static str {
    use tokio::signal::unix::SignalKind;
    use tokio::signal::unix::signal;

    let mut sigterm = match signal(SignalKind::terminate()) {
        Ok(sigterm) => sigterm,
        Err(err) => {
            tracing::error!(error = %err, "failed to install SIGTERM handler");
            return std::future::pending().await;
        }
    };
    let mut sigint = match signal(SignalKind::interrupt()) {
        Ok(sigint) => sigint,
        Err(err) => {
            tracing::error!(error = %err, "failed to install SIGINT handler");
            return std::future::pending().await;
        }
    };
    tokio::select! {
        _ = sigterm.recv() => "SIGTERM",
        _ = sigint.recv() => "SIGINT",
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() -> &'static str {
    let _ = tokio::signal::ctrl_c().await;
    "Ctrl-C"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_listen_addr_prefers_flags_then_env_then_default() {
        assert_eq!(resolve_listen_addr_from(Vec::new(), None), DEFAULT_LISTEN);
        assert_eq!(
            resolve_listen_addr_from(Vec::new(), Some(" ".to_string())),
            DEFAULT_LISTEN
        );
        assert_eq!(
            resolve_listen_addr_from(Vec::new(), Some("127.0.0.1:9999".to_string())),
            "127.0.0.1:9999"
        );
        assert_eq!(
            resolve_listen_addr_from(
                ["--listen", "127.0.0.1:1111"].map(str::to_string),
                Some("127.0.0.1:9999".to_string())
            ),
            "127.0.0.1:1111"
        );
        assert_eq!(
            resolve_listen_addr_from(
                ["--listen=127.0.0.1:2222"].map(str::to_string),
                None
            ),
            "127.0.0.1:2222"
        );
    }

    #[test]
    fn validate_listen_addr_accepts_loopback_and_rejects_other_interfaces() {
        assert_eq!(
            validate_listen_addr("127.0.0.1:8790").expect("ipv4 loopback"),
            "127.0.0.1:8790".parse::<SocketAddr>().expect("addr")
        );
        assert_eq!(
            validate_listen_addr("[::1]:8790").expect("ipv6 loopback"),
            "[::1]:8790".parse::<SocketAddr>().expect("addr")
        );
        for rejected in ["0.0.0.0:8790", "[::]:8790", "192.168.1.20:8790"] {
            let err = validate_listen_addr(rejected).expect_err(rejected);
            assert!(
                err.to_string().contains("non-loopback"),
                "unexpected error for {rejected}: {err}"
            );
        }
        assert!(validate_listen_addr("not-an-address").is_err());
    }

    #[tokio::test]
    async fn shutdown_signal_cancels_token_and_waits_for_signal() {
        let token = CancellationToken::new();
        let waiter = tokio::spawn(wait_for_shutdown_signal(
            token.clone(),
            std::future::pending::<&'static str>(),
        ));
        assert!(!token.is_cancelled());
        token.cancel();
        waiter.await.expect("waiter completes when already cancelled");
        assert!(token.is_cancelled());

        let token = CancellationToken::new();
        let waiter = tokio::spawn(wait_for_shutdown_signal(
            token.clone(),
            async { "SIGTERM" },
        ));
        waiter.await.expect("waiter completes on signal");
        assert!(token.is_cancelled());
    }
}
