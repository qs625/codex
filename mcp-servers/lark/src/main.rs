use rmcp::ServiceExt;
use rmcp::transport::io::stdio;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use lark::Identity;
use lark::LarkMcpServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Logs must go to stderr: stdout is the MCP JSON-RPC transport.
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")));
    let _ = tracing_subscriber::registry().with(fmt_layer).try_init();

    let identity = Identity::from_env();
    let server = LarkMcpServer::new(identity);
    let running = server.serve(stdio()).await?;
    running.waiting().await?;
    Ok(())
}
