//! Protocol-neutral sink for inputs an MCP server pushes into agent context.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use protocol::mcp_input::McpAttachment;
use protocol::mcp_input::McpInputSource;

pub type McpInputSinkResult = anyhow::Result<()>;

pub type McpInputSinkFuture = Pin<Box<dyn Future<Output = McpInputSinkResult> + Send + 'static>>;

/// One input pushed by an MCP server via the `mcp-input` extension.
///
/// `server_name` is the configured connection name the input arrived on, never a
/// value read from the payload, so it cannot be spoofed by the server. `source`
/// is likewise derived by the backend from the connection name. `text`/
/// `attachments` are the new structured body; `content` is the opaque legacy
/// fallback. There is no server-supplied input id: a push carries no
/// deduplication key.
#[derive(Debug, Clone)]
pub struct McpInputPush {
    pub server_name: String,
    pub text: Option<String>,
    pub attachments: Vec<McpAttachment>,
    pub content: serde_json::Value,
    pub source: Option<McpInputSource>,
}

/// Payload delivered by the client transport before the connection name is
/// bound. `server_name` is added by the sink owner, never taken from here. The
/// provenance `source` is likewise derived by the backend from the connection
/// name, never supplied by the pushing server.
#[derive(Debug, Clone, Default)]
pub struct McpInputPayload {
    pub text: Option<String>,
    pub attachments: Vec<McpAttachment>,
    pub content: serde_json::Value,
}

/// Accepts server-pushed inputs and admits them into a thread's context.
pub trait McpInputSink: Send + Sync {
    fn push(&self, input: McpInputPush) -> McpInputSinkFuture;
}

pub type McpInputSinkHandle = Arc<dyn McpInputSink>;
