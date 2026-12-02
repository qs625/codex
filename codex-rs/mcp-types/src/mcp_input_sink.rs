//! Protocol-neutral sink for inputs an MCP server pushes into agent context.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type McpInputSinkResult = anyhow::Result<()>;

pub type McpInputSinkFuture = Pin<Box<dyn Future<Output = McpInputSinkResult> + Send + 'static>>;

/// One input pushed by an MCP server via the `io.codex/mcp-input` extension.
///
/// `server_name` is the configured connection name the input arrived on, never a
/// value read from the payload, so it cannot be spoofed by the server. `input_id`
/// is the server-provided identifier, carried verbatim; it is currently not used
/// for deduplication (that is a separate, not-yet-designed concern) but is
/// preserved for reply routing and future deduplication. `content` is opaque.
#[derive(Debug, Clone)]
pub struct McpInputPush {
    pub server_name: String,
    pub input_id: String,
    pub content: serde_json::Value,
}

/// Accepts server-pushed inputs and admits them into a thread's context.
pub trait McpInputSink: Send + Sync {
    fn push(&self, input: McpInputPush) -> McpInputSinkFuture;
}

pub type McpInputSinkHandle = Arc<dyn McpInputSink>;
