use futures::future::BoxFuture;
use protocol::error::ProtocolResult;
use protocol::protocol::AgentStatus;
use protocol::protocol::Op;
use protocol::protocol::TokenUsage;
use thread_service_api::LiveThreadContextUsageMode;
use thread_service_api::LiveThreadHandle;

/// Object-safe live thread surface needed by memory consolidation.
///
/// Memory consolidation still operates on one concrete native live-thread
/// handle rather than a thread-id-addressed provider-neutral runtime. Keep that
/// adaptation local until the memory service owns a narrow runtime contract.
pub(crate) trait AppServerMemoryConsolidationThreadHandle: Send + Sync {
    fn submit_op(&self, op: Op) -> BoxFuture<'_, ProtocolResult<String>>;

    fn agent_status(&self) -> BoxFuture<'_, AgentStatus>;

    fn wait_until_terminated(&self) -> BoxFuture<'_, ()>;

    fn total_token_usage(&self) -> BoxFuture<'_, Option<TokenUsage>>;

    fn shutdown_and_wait(&self) -> BoxFuture<'_, ProtocolResult<()>>;
}

impl<T> AppServerMemoryConsolidationThreadHandle for T
where
    T: LiveThreadHandle + ?Sized,
{
    fn submit_op(&self, op: Op) -> BoxFuture<'_, ProtocolResult<String>> {
        Box::pin(LiveThreadHandle::submit_thread_op(self, op))
    }

    fn agent_status(&self) -> BoxFuture<'_, AgentStatus> {
        Box::pin(LiveThreadHandle::agent_status(self))
    }

    fn wait_until_terminated(&self) -> BoxFuture<'_, ()> {
        Box::pin(LiveThreadHandle::wait_until_terminated(self))
    }

    fn total_token_usage(&self) -> BoxFuture<'_, Option<TokenUsage>> {
        Box::pin(async move {
            LiveThreadHandle::usage_snapshot(self, LiveThreadContextUsageMode::Exclude)
                .await
                .token_usage
                .map(|info| info.total_token_usage)
        })
    }

    fn shutdown_and_wait(&self) -> BoxFuture<'_, ProtocolResult<()>> {
        Box::pin(LiveThreadHandle::shutdown_and_wait(self))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    #[test]
    fn app_server_live_thread_runtime_keeps_only_native_specific_adapters() {
        let source = include_str!("live_thread_runtime.rs");
        let tokens = source.split_whitespace().collect::<Vec<_>>();
        let trait_names = tokens
            .windows(3)
            .filter(|tokens| tokens[0] == "pub(crate)" && tokens[1] == "trait")
            .filter_map(|tokens| {
                tokens[2]
                    .strip_prefix("AppServer")
                    .map(|name| name.trim_end_matches(':'))
            })
            .collect::<BTreeSet<_>>();

        assert_eq!(
            trait_names,
            BTreeSet::from(["MemoryConsolidationThreadHandle"])
        );
    }
}
