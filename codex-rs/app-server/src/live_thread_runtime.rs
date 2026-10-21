use std::collections::HashMap;

use futures::future::BoxFuture;
use protocol::ThreadId;
use protocol::error::Result as CodexResult;
use protocol::protocol::AgentStatus;
use protocol::protocol::Op;
use protocol::protocol::TokenUsageInfo;
use protocol::user_input::UserInput;
use thread_service::NativeThreadSteerRuntime;
use thread_service::SteerInputError;
use thread_service_api::LiveThreadContextUsageMode;
use thread_service_api::LiveThreadHandle;

/// Object-safe live thread surface needed by memory consolidation.
///
/// Memory consolidation still operates on one concrete native live-thread
/// handle rather than a thread-id-addressed provider-neutral runtime. Keep that
/// adaptation local until the memory service owns a narrow runtime contract.
pub(crate) trait AppServerMemoryConsolidationThreadHandle: Send + Sync {
    fn submit_op(&self, op: Op) -> BoxFuture<'_, CodexResult<String>>;

    fn agent_status(&self) -> BoxFuture<'_, AgentStatus>;

    fn wait_until_terminated(&self) -> BoxFuture<'_, ()>;

    fn token_usage_info(&self) -> BoxFuture<'_, Option<TokenUsageInfo>>;

    fn shutdown_and_wait(&self) -> BoxFuture<'_, CodexResult<()>>;
}

impl<T> AppServerMemoryConsolidationThreadHandle for T
where
    T: LiveThreadHandle + ?Sized,
{
    fn submit_op(&self, op: Op) -> BoxFuture<'_, CodexResult<String>> {
        Box::pin(LiveThreadHandle::submit_thread_op(self, op))
    }

    fn agent_status(&self) -> BoxFuture<'_, AgentStatus> {
        Box::pin(LiveThreadHandle::agent_status(self))
    }

    fn wait_until_terminated(&self) -> BoxFuture<'_, ()> {
        Box::pin(LiveThreadHandle::wait_until_terminated(self))
    }

    fn token_usage_info(&self) -> BoxFuture<'_, Option<TokenUsageInfo>> {
        Box::pin(async move {
            LiveThreadHandle::usage_snapshot(self, LiveThreadContextUsageMode::Exclude)
                .await
                .token_usage
        })
    }

    fn shutdown_and_wait(&self) -> BoxFuture<'_, CodexResult<()>> {
        Box::pin(LiveThreadHandle::shutdown_and_wait(self))
    }
}

/// Native-only steer adapter.
///
/// Steer input is deliberately not part of the provider-neutral live-thread
/// runtime family: it carries native Responses API continuation metadata and a
/// native-specific rejection type.
pub(crate) trait AppServerLiveThreadSteerRuntime: Send + Sync {
    fn steer_live_thread_input(
        &self,
        thread_id: ThreadId,
        input: Vec<UserInput>,
        expected_turn_id: Option<String>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> BoxFuture<'_, CodexResult<Result<String, SteerInputError>>>;
}

impl<T> AppServerLiveThreadSteerRuntime for T
where
    T: NativeThreadSteerRuntime + Send + Sync,
{
    fn steer_live_thread_input(
        &self,
        thread_id: ThreadId,
        input: Vec<UserInput>,
        expected_turn_id: Option<String>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> BoxFuture<'_, CodexResult<Result<String, SteerInputError>>> {
        Box::pin(NativeThreadSteerRuntime::steer_live_thread_input(
            self,
            thread_id,
            input,
            expected_turn_id,
            responsesapi_client_metadata,
        ))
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
            BTreeSet::from(["LiveThreadSteerRuntime", "MemoryConsolidationThreadHandle",])
        );
    }
}
