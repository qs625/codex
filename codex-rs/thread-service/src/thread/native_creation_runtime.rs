use agent_runtime::AgentMetadata;
use utils_absolute_path::AbsolutePathBuf;
use config_service::Config;
use protocol::error::ProtocolResult;
use protocol::protocol::InitialHistory;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::protocol::W3cTraceContext;
use rollout_api::ForkSnapshot;
use thread_service_api::ThreadServiceFuture;

use super::NewThread;
use super::StartThreadOptions;
use super::ThreadService;

pub trait NativeThreadEnvironmentRuntime: Send + Sync {
    fn default_environment_selections(
        &self,
        cwd: &AbsolutePathBuf,
    ) -> Vec<TurnEnvironmentSelection>;

    fn validate_environment_selections(
        &self,
        environments: &[TurnEnvironmentSelection],
    ) -> ProtocolResult<()>;
}

pub trait NativeThreadCreationRuntime: Send + Sync {
    fn start_thread_with_options<'a>(
        &'a self,
        options: StartThreadOptions,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>>;

    fn resume_thread_with_history<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>>;

    fn resume_thread_with_history_and_source<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>>;

    /// Same as [`resume_thread_with_history_and_source`], but lets the caller
    /// defer the background turn prewarm.
    ///
    /// A restore performed only to read history passes
    /// [`StartupPrewarmPolicy::Defer`] so it neither starts MCP children nor
    /// issues a provider request; the first real turn builds its tools inline.
    #[allow(clippy::too_many_arguments)]
    fn resume_thread_with_history_and_source_with_prewarm<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        timings: Option<&'a mut thread_service_api::RestoreTimings>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>>;

    fn fork_thread_from_history<'a>(
        &'a self,
        snapshot: ForkSnapshot,
        config: Config,
        history: InitialHistory,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>>;
}

impl NativeThreadEnvironmentRuntime for ThreadService {
    fn default_environment_selections(
        &self,
        cwd: &AbsolutePathBuf,
    ) -> Vec<TurnEnvironmentSelection> {
        ThreadService::default_environment_selections(self, cwd)
    }

    fn validate_environment_selections(
        &self,
        environments: &[TurnEnvironmentSelection],
    ) -> ProtocolResult<()> {
        ThreadService::validate_environment_selections(self, environments)
    }
}

impl NativeThreadCreationRuntime for ThreadService {
    fn start_thread_with_options<'a>(
        &'a self,
        options: StartThreadOptions,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>> {
        Box::pin(ThreadService::start_thread_with_options_and_root_mode(
            self,
            options,
            root_thread_mode,
        ))
    }

    fn resume_thread_with_history<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>> {
        Box::pin(ThreadService::resume_thread_with_history_and_root_mode(
            self,
            config,
            initial_history,
            root_thread_mode,
            persist_extended_history,
            parent_trace,
        ))
    }

    fn resume_thread_with_history_and_source<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>> {
        Box::pin(
            ThreadService::resume_thread_with_history_source_agent_metadata_and_root_mode(
                self,
                config,
                initial_history,
                session_source,
                agent_metadata,
                root_thread_mode,
                parent_trace,
            ),
        )
    }

    fn resume_thread_with_history_and_source_with_prewarm<'a>(
        &'a self,
        config: Config,
        initial_history: InitialHistory,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        parent_trace: Option<W3cTraceContext>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        timings: Option<&'a mut thread_service_api::RestoreTimings>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>> {
        Box::pin(
            ThreadService::resume_thread_with_history_source_agent_metadata_root_mode_and_prewarm(
                self,
                config,
                initial_history,
                session_source,
                agent_metadata,
                root_thread_mode,
                parent_trace,
                startup_prewarm_policy,
                timings,
            ),
        )
    }

    fn fork_thread_from_history<'a>(
        &'a self,
        snapshot: ForkSnapshot,
        config: Config,
        history: InitialHistory,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        thread_source: Option<ThreadSource>,
        persist_extended_history: bool,
        parent_trace: Option<W3cTraceContext>,
    ) -> ThreadServiceFuture<'a, ProtocolResult<NewThread>> {
        Box::pin(ThreadService::fork_thread_from_history(
            self,
            snapshot,
            config,
            history,
            agent_metadata,
            root_thread_mode,
            thread_source,
            persist_extended_history,
            parent_trace,
        ))
    }
}
