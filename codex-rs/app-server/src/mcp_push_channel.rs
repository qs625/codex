//! The app-server side of the global MCP push channel.
//!
//! A single long-lived push connection per server (see
//! `mcp_service::run_push_channel`) delivers `notifications/mcp-input` for many
//! threads. Each push names its target thread in `params._meta.threadId`; this
//! module routes the push to that thread, loading it first if it is not live.
//!
//! This is intentionally separate from the per-thread `SessionMcpInputSink`
//! (which stays bound to its owning thread and is unchanged). The push channel
//! belongs to no thread, so a push without a `thread_id` is rejected rather than
//! guessed onto any connection owner.

use std::sync::Arc;

use futures::FutureExt;
use mcp_types::McpInputPayload;
use mcp_types::McpInputSinkFuture;
use mcp_types::McpPushChannelSink;
use protocol::ThreadId;

use crate::request_processors::thread_processor::ThreadRequestProcessor;

/// Routes global push-channel inputs to the thread named in `_meta.threadId`.
pub(crate) struct PushChannelInputSink {
    /// Loads a thread if needed and enqueues the input into its session.
    ///
    /// Only the push channel holds one of these. Business sessions must keep
    /// using `SessionMcpInputSink`, which is bound to its own thread; this type
    /// is not a general-purpose sink.
    deliver: Arc<dyn PushInputDelivery>,
}

/// Narrow seam over [`ThreadRequestProcessor`] so the sink is unit-testable
/// without a full app-server.
pub(crate) trait PushInputDelivery: Send + Sync {
    fn deliver(
        &self,
        thread_id: ThreadId,
        item: protocol::models::ResponseItem,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>>;
}

impl PushInputDelivery for ThreadRequestProcessor {
    fn deliver(
        &self,
        thread_id: ThreadId,
        item: protocol::models::ResponseItem,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        let processor = self.clone();
        async move { processor.deliver_mcp_push_input(thread_id, item).await }.boxed()
    }
}

impl PushChannelInputSink {
    pub(crate) fn new(deliver: Arc<dyn PushInputDelivery>) -> Self {
        Self { deliver }
    }
}

impl McpPushChannelSink for PushChannelInputSink {
    fn push(&self, server_name: &str, payload: McpInputPayload) -> McpInputSinkFuture {
        let deliver = Arc::clone(&self.deliver);
        let server_name = server_name.to_string();
        Box::pin(async move {
            let Some(thread_id) = payload.thread_id.as_deref() else {
                // The push channel belongs to no thread, so a push with no
                // target thread cannot be routed. Reject it loudly rather than
                // guessing a thread.
                tracing::warn!(
                    server = %server_name,
                    "dropping MCP push with no _meta.threadId on the global push channel"
                );
                return Err(anyhow::anyhow!(
                    "MCP push on the global channel has no threadId"
                ));
            };
            let thread_id = ThreadId::from_string(thread_id)
                .map_err(|err| anyhow::anyhow!("invalid threadId in MCP push: {err}"))?;
            let source = mcp_service::mcp_input_source_for_server(&server_name);
            let response_item = protocol::models::ResponseItem::McpInput {
                id: Some(format!("mcp-input-{}", uuid::Uuid::new_v4())),
                input: protocol::mcp_input::McpInput {
                    kind: protocol::mcp_input::McpInputKind::McpServer,
                    server_name,
                    text: payload.text,
                    attachments: payload.attachments,
                    content: payload.content,
                    source,
                    created_at_ms: Some(now_unix_timestamp_ms()),
                },
            };
            deliver.deliver(thread_id, response_item).await
        })
    }
}

fn now_unix_timestamp_ms() -> i64 {
    use std::time::SystemTime;
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_types::McpPushChannelSink;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingDelivery {
        thread_ids: Mutex<Vec<ThreadId>>,
        active: AtomicUsize,
        max_concurrent: AtomicUsize,
    }

    impl PushInputDelivery for RecordingDelivery {
        fn deliver(
            &self,
            thread_id: ThreadId,
            _item: protocol::models::ResponseItem,
        ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_concurrent.fetch_max(active, Ordering::SeqCst);
            // Intentionally no await point: the sink itself must serialize
            // per-thread deliver calls (the load path does), so a concurrent
            // burst must not observe more than one in-flight deliver for the
            // same thread through the real path. Here we just record.
            self.active.fetch_sub(1, Ordering::SeqCst);
            self.thread_ids.lock().unwrap().push(thread_id);
            Box::pin(async { Ok(()) })
        }
    }

    fn payload(thread_id: Option<&str>) -> McpInputPayload {
        McpInputPayload {
            thread_id: thread_id.map(str::to_string),
            text: Some("hi".to_string()),
            attachments: Vec::new(),
            content: serde_json::json!({}),
        }
    }

    #[tokio::test]
    async fn routes_push_to_thread_from_meta() {
        let delivery = Arc::new(RecordingDelivery::default());
        let sink = PushChannelInputSink::new(delivery.clone());
        let thread = ThreadId::new();
        sink.push("lark", payload(Some(&thread.to_string())))
            .await
            .unwrap();
        assert_eq!(*delivery.thread_ids.lock().unwrap(), vec![thread]);
    }

    #[tokio::test]
    async fn rejects_push_without_thread_id() {
        let delivery = Arc::new(RecordingDelivery::default());
        let sink = PushChannelInputSink::new(delivery.clone());
        let err = sink
            .push("lark", payload(None))
            .await
            .expect_err("a push with no threadId must be rejected");
        assert!(err.to_string().contains("threadId"));
        assert!(delivery.thread_ids.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejects_invalid_thread_id() {
        let delivery = Arc::new(RecordingDelivery::default());
        let sink = PushChannelInputSink::new(delivery);
        assert!(sink
            .push("lark", payload(Some("not-a-uuid")))
            .await
            .is_err());
    }

    /// Two concurrent pushes for the same thread are both routed (each is a
    /// distinct message). Load-once is enforced downstream by the resume lock in
    /// `deliver_mcp_push_input`; here we assert both are delivered, in order of
    /// completion, to the same thread.
    #[tokio::test]
    async fn concurrent_pushes_to_same_thread_both_route() {
        let delivery = Arc::new(RecordingDelivery::default());
        let sink = PushChannelInputSink::new(delivery.clone());
        let thread = ThreadId::new();
        let thread_str = thread.to_string();
        let (a, b) = tokio::join!(
            sink.push("lark", payload(Some(&thread_str))),
            sink.push("lark", payload(Some(&thread_str))),
        );
        a.unwrap();
        b.unwrap();
        let ids = delivery.thread_ids.lock().unwrap().clone();
        assert_eq!(ids, vec![thread, thread]);
    }
}
