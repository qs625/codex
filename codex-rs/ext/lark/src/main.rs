use rmcp::ServiceExt;
use rmcp::transport::io::stdio;

use lark::Identity;
use lark::LarkMcpServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let identity = Identity::from_env();
    let server = LarkMcpServer::new(identity);
    let running = server.serve(stdio()).await?;
    running.waiting().await?;
    Ok(())
}
