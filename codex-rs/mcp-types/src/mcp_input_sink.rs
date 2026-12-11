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
    /// Target thread the push is addressed to, read from the notification's
    /// `params._meta.threadId`.
    ///
    /// Set only for pushes that arrive on a shared/global push channel serving
    /// many threads, so the sink must route by it. A per-thread connection
    /// leaves it `None` and the owning thread is implicit. It is a routing key,
    /// never an authorization grant: the sink still resolves the thread through
    /// the owning runtime before delivering.
    pub thread_id: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<McpAttachment>,
    pub content: serde_json::Value,
}

/// Accepts server-pushed inputs and admits them into a thread's context.
pub trait McpInputSink: Send + Sync {
    fn push(&self, input: McpInputPush) -> McpInputSinkFuture;
}

pub type McpInputSinkHandle = Arc<dyn McpInputSink>;

/// Sink for a shared/global push channel that serves many threads.
///
/// Unlike [`McpInputSink`], which is bound to one owning thread, this sink
/// receives the target thread on the payload (`McpInputPayload::thread_id`) and
/// routes each push to that thread, loading it first if needed. The push
/// channel that owns this sink belongs to no thread, so a payload without
/// `thread_id` cannot be routed and must be rejected.
pub trait McpPushChannelSink: Send + Sync {
    fn push(&self, server_name: &str, payload: McpInputPayload) -> McpInputSinkFuture;
}

pub type McpPushChannelSinkHandle = Arc<dyn McpPushChannelSink>;
