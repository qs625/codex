use crate::agent::AgentStatus;
use crate::agent::external::ExternalAgentInput;
use crate::agent::external::ExternalAgentInputSink;
use crate::agent::external::ExternalAgentRun;
use crate::agent::external::ExternalProcessEvent;
use crate::agent::external::ExternalProviderSession;
use crate::agent::external::ExternalSpawnConfig;
use crate::agent::external::ExternalStreamingSession;
use crate::agent::external::ExternalToolCall;
use crate::agent::external::ExternalToolName;
use crate::agent::external::ExternalToolResult;
use crate::agent::external::SharedExternalAgentRegistry;
use crate::agent::external::bounded_external_output;
use crate::agent::external::bounded_external_tool_arguments;
use crate::agent::external::bounded_external_tool_result;
use crate::agent::external::completion_communication;
use crate::agent::external::external_agent_context_prompt;
use crate::agent::external::external_agent_context_prompt_for_run;
use crate::agent::external::external_agent_initialization_context_for_run;
use crate::agent::external::external_live_agent;
use crate::agent::external::external_metadata;
use crate::agent::external::external_restore_plan_support;
use crate::agent::external::external_session_spec;
use crate::agent::external::external_tool_name;
use crate::agent::external::external_tool_result_input;
use crate::agent::multi_agent::validate_no_text_image_ref_misuse;
use crate::agent::spawn_support::reload_spawn_cwd_config;
use crate::agent::spawn_support::thread_spawn_source;
use crate::runtime_shell_snapshot::ShellSnapshot;
use crate::session::emit_subagent_session_started;
use crate::session::session::ThreadWaitSource;
use crate::thread::NewExternalRootThread;
use crate::thread::ResumeThreadWithHistoryOptions;
use crate::thread::ThreadConfigSnapshot;
use crate::thread::ThreadServiceState;
use crate::turn_timing::now_unix_timestamp_ms;
use chrono::Utc;
use codex_agent_roles::AgentRoleConfig;
use codex_agent_roles::DEFAULT_ROLE_NAME;
use codex_agent_roles::resolve_role_config;
use codex_agent_runtime::AgentDetails;
use codex_agent_runtime::AgentMetadata;
use codex_agent_runtime::AgentMode;
use codex_agent_runtime::AgentPathReservation;
use codex_agent_runtime::AgentRegistry;
use codex_agent_runtime::AgentSubtreeDeletionAdmission;
use codex_agent_runtime::ListedAgent;
use codex_agent_runtime::LiveAgent;
use codex_agent_runtime::SpawnAgentOptions;
use codex_agent_runtime::SpawnAgentProvider;
use codex_agent_runtime::SpawnReservation;
use codex_agent_runtime::ThreadLifecycleInputs;
use codex_agent_runtime::ThreadSpawnChild;
use codex_agent_runtime::ThreadSpawnPlanInput;
use codex_agent_runtime::agent_matches_prefix;
use codex_agent_runtime::agent_status_from_event;
use codex_agent_runtime::agent_subtree_thread_ids;
use codex_agent_runtime::build_thread_spawn_children_by_parent;
use codex_agent_runtime::current_agent_path_for_session;
use codex_agent_runtime::direct_subagent_paths_from_children;
use codex_agent_runtime::is_final;
use codex_agent_runtime::list_agents_plan;
use codex_agent_runtime::normalized_thread_lifecycle_from_inputs;
use codex_agent_runtime::prepare_thread_spawn_plan;
use codex_agent_runtime::render_input_preview;
use codex_agent_runtime::resolve_agent_reference_path;
use codex_agent_runtime::root_last_task_message;
use codex_agent_runtime::root_listed_agent;
use codex_agent_runtime::should_ignore_descendant_shutdown_error;
use codex_agent_runtime::should_release_agent_after_thread_request_error;
use codex_agent_runtime::AgentThreadActivityInputs;
use codex_agent_runtime::agent_thread_is_active_from_inputs;
#[cfg(test)]
use codex_agent_runtime::thread_spawn_depth;
use codex_agent_runtime::thread_spawn_descendants;
use codex_agent_runtime::thread_spawn_parent_thread_id;
use codex_utils_absolute_path::AbsolutePathBuf;
use futures::StreamExt;
use futures::future::BoxFuture;
use futures::stream::FuturesUnordered;
use protocol::AgentPath;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::error::CodexErr;
use protocol::error::Result as CodexResult;
use protocol::items::InjectedContextItem;
use protocol::items::InjectedContextSection;
use protocol::items::TurnItem;
use protocol::items::UserMessageItem;
#[cfg(test)]
use protocol::models::ResponseItem;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::ErrorEvent;
use protocol::protocol::ExternalReconnectDescriptor;
use protocol::protocol::ExternalTerminalStatus;
use protocol::protocol::ExternalTerminalStatusEvent;
use protocol::protocol::ExternalToolCallDisplayEvent;
use protocol::protocol::ExternalToolCallStatus;
use protocol::protocol::InitialHistory;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentCommunicationDisplayEvent;
use protocol::protocol::InterAgentContentPart;
use protocol::protocol::InterAgentOperation;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::ItemStartedEvent;
use protocol::protocol::Op;
use protocol::protocol::ResumedHistory;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnStartedEvent;
use protocol::user_input::UserInput;
use serde::Deserialize;
use serde_json::json;
use state_api::AgentDeletionAdmission;
use state_api::AgentDeletionState;
use state_api::DirectionalThreadSpawnEdgeStatus;
use state_api::SortDirection;
use state_api::SortKey;
use state_api::ThreadSpawnEdgeAdmission;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Weak;
use std::time::Duration;
use thread_service_api::AgentDirectoryEntry;
use thread_service_api::AgentDirectoryEntrySource;
use thread_service_api::AgentDirectoryListRequest;
use thread_service_api::AgentDirectoryListResult;
use thread_service_api::AgentReferenceResolution;
use thread_service_api::AgentReferenceResolutionRequest;
use thread_service_api::AgentSubtreeDeleteOutcome;
use thread_service_api::AgentSubtreeDeleteResult;
use thread_service_api::ExternalRootThreadProvider;
use thread_service_api::LiveThreadActivitySource;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadInfo;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadSnapshot;
use thread_service_api::LiveThreadStateRuntimeSource;
use thread_service_api::ThreadDirectoryMetadata;
use thread_service_api::ThreadLifecycleRuntime;
use thread_service_api::ThreadPollEvent;
use thread_service_api::ThreadShutdownReport;
use thread_store_api::ExternalLiveRestoreEligibility;
use thread_store_api::ReadThreadParams;
use thread_store_api::SharedLiveThread;
use thread_store_api::ThreadMetadataPatch;
use thread_store_api::external_live_restore_eligibility;
use tokio::sync::mpsc;
#[cfg(test)]
use tokio::sync::watch;
use tool_service_api::FunctionCallError;
use tracing::warn;

/// Bounded fan-out for archiving the children of a deleted agent subtree.
///
/// Archiving a child is dominated by a single rollout file move, so a small
/// degree of parallelism hides per-file latency without turning a large
/// subtree deletion into an unbounded burst of concurrent filesystem work.
const AGENT_DELETE_ARCHIVE_CONCURRENCY: usize = 4;

/// Bounded fan-out for resolving the open children of a thread when probing
/// whether any direct child is still active.
///
/// Each child probe reads that child's lifecycle, which for a finished child
/// means SQLite metadata plus a rollout tail scan. Resolving them one at a
/// time makes a 53-child spawn tree take ~0.9s on the `thread/read` first
/// paint. Four matches the archive fan-out above and keeps the burst bounded;
/// the probe also stops at the first active child, so a running child often
/// ends the work early.
const CHILD_STATUS_PROBE_CONCURRENCY: usize = 4;

/// Resolve `items` through `probe` at most `concurrency` at a time and stop at
/// the first `true`, returning whether any probe was active.
///
/// Equivalent to `items.iter().any(|item| probe(item).await)` for a serial
/// caller: the result is the disjunction of every probe's answer, and a `true`
/// still short-circuits. Bounding the fan-out keeps a large spawn tree from
/// launching unbounded concurrent rollout reads.
async fn any_probe_active_bounded<T, F, Fut>(items: Vec<T>, concurrency: usize, probe: F) -> bool
where
    F: Fn(T) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let mut probes = futures::stream::iter(items)
        .map(probe)
        .buffer_unordered(concurrency.max(1));
    while let Some(active) = probes.next().await {
        if active {
            return true;
        }
    }
    false
}

/// Control-plane handle for multi-agent operations.
/// `AgentControl` is held by each session (via `SessionServices`). It provides capability to
/// spawn new agents and the inter-agent communication layer.
/// Agent paths live in a global virtual `/` namespace owned by the `ThreadService`; relative
/// references are resolved from the current agent path, while absolute references can cross
/// project root groupings.
#[derive(Clone, Default)]
pub(crate) struct AgentControl {
    /// ID shared by the whole agent control session. This means every sub-agents from a common
    /// root share the same session ID.
    session_id: SessionId,
    /// Weak handle back to the global thread registry/state.
    /// This is `Weak` to avoid reference cycles and shadow persistence of the form
    /// `ThreadServiceState -> CodexThread -> Session -> SessionServices -> ThreadServiceState`.
    manager: Weak<ThreadServiceState>,
    state: Arc<AgentRegistry>,
    external_agents: SharedExternalAgentRegistry,
    #[cfg(test)]
    resume_before_registration_hook:
        Arc<std::sync::Mutex<Option<Arc<ResumeBeforeRegistrationHook>>>>,
    #[cfg(test)]
    thread_spawn_edge_persist_attempts: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    global_directory_scan_attempts: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    exact_directory_metadata_reads: Arc<std::sync::atomic::AtomicUsize>,
    /// Rows a global agent-path scan visits after the cheap pre-filters and
    /// before any per-row lookup. Test-only: proves rows with a different
    /// persisted path are skipped instead of paying those lookups.
    #[cfg(test)]
    agent_path_scan_rows_visited: Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(test)]
pub(crate) struct ResumeBeforeRegistrationHook {
    pub(crate) materialized_tx: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub(crate) continue_rx: tokio::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

struct PersistedAgentTarget {
    thread_id: ThreadId,
    parent_thread_id: Option<ThreadId>,
    depth: Option<i32>,
}

#[derive(Clone)]
struct AgentDirectoryMetadata {
    metadata: AgentMetadata,
    source: AgentDirectoryEntrySource,
    parent_thread_id: Option<ThreadId>,
    depth: Option<i32>,
}

struct PersistedAgentPathCandidate {
    target: PersistedAgentTarget,
}

fn persisted_directory_ambiguity(
    agent_path: &str,
    candidates: &[AgentDirectoryMetadata],
) -> CodexErr {
    let mut thread_ids = candidates
        .iter()
        .filter_map(|candidate| candidate.metadata.agent_id)
        .collect::<Vec<_>>();
    thread_ids.sort_by_key(ToString::to_string);
    thread_ids.dedup();
    CodexErr::AgentPathAmbiguous {
        agent_path: agent_path.to_string(),
        thread_ids,
    }
}

impl PersistedAgentTarget {
    fn subagent_tree_facts(&self) -> Option<(ThreadId, i32)> {
        Some((self.parent_thread_id?, self.depth?))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalSpawnAgentArgs {
    task_name: String,
    provider: SpawnAgentProvider,
    cwd: AbsolutePathBuf,
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalFollowupTaskArgs {
    target: String,
    content: Vec<InterAgentContentPart>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalListAgentsArgs {
    path_prefix: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalReadAgentArgs {
    target: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalCloseAgentArgs {
    target: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExternalPollEventArgs {}

struct ExternalToolContext {
    thread_id: ThreadId,
    parent_thread_id: ThreadId,
    agent_path: AgentPath,
    provider: SpawnAgentProvider,
    depth: i32,
    spawn_config: Option<ExternalSpawnConfig>,
}

fn parse_external_arguments<T>(arguments: &serde_json::Value) -> Result<T, FunctionCallError>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_value(arguments.clone()).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse external tool arguments: {err}"))
    })
}

fn external_followup_message_content(
    content_parts: &[InterAgentContentPart],
) -> Result<String, FunctionCallError> {
    let mut preview_parts = Vec::new();
    for part in content_parts {
        match part {
            InterAgentContentPart::Text { text } => {
                let text = text.trim();
                if !text.is_empty() {
                    validate_no_text_image_ref_misuse(text)?;
                    preview_parts.push(text.to_string());
                }
            }
            InterAgentContentPart::ImageRef {
                attachment_id,
                image_url: _,
            } => {
                let attachment_id = attachment_id.trim();
                if attachment_id.is_empty() {
                    return Err(FunctionCallError::RespondToModel(
                        "image_ref content requires a non-empty attachment_id".to_string(),
                    ));
                }
                return Err(FunctionCallError::RespondToModel(
                    "external agent followup input does not support image_ref content yet"
                        .to_string(),
                ));
            }
        }
    }

    if preview_parts.is_empty() {
        return Err(FunctionCallError::RespondToModel(
            "followup_external_task requires non-empty structured content".to_string(),
        ));
    }
    Ok(preview_parts.join("\n"))
}

fn external_tool_context(run: &ExternalAgentRun) -> ExternalToolContext {
    ExternalToolContext {
        thread_id: run.thread_id,
        parent_thread_id: run.parent_thread_id,
        agent_path: run.agent_path.clone(),
        provider: run.provider,
        depth: run.depth,
        spawn_config: run.spawn_config.clone(),
    }
}

fn is_external_root_run(run: &ExternalAgentRun) -> bool {
    run.is_root_run()
}

fn is_external_root_sender(sender: &ExternalToolContext) -> bool {
    sender.depth == 0 && sender.parent_thread_id == sender.thread_id
}

fn external_session_source_for(
    parent_thread_id: ThreadId,
    depth: i32,
    agent_path: AgentPath,
    provider: SpawnAgentProvider,
) -> SessionSource {
    SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id,
        depth,
        agent_path: Some(agent_path),
        agent_nickname: Some(provider_label(provider).to_string()),
        agent_role: Some(provider_label(provider).to_string()),
    })
}

fn external_tool_directory_session_source(sender: &ExternalToolContext) -> SessionSource {
    if is_external_root_sender(sender) {
        SessionSource::Unknown
    } else {
        external_session_source_for(
            sender.parent_thread_id,
            sender.depth,
            sender.agent_path.clone(),
            sender.provider,
        )
    }
}

fn external_live_thread_snapshot(
    config: &ExternalSpawnConfig,
    thread_id: ThreadId,
    session_source: SessionSource,
    agent_metadata: &AgentMetadata,
) -> LiveThreadSnapshot {
    external_live_thread_snapshot_with_source(
        config,
        thread_id,
        session_source,
        ThreadSource::Subagent,
        agent_metadata,
    )
}

fn external_live_thread_snapshot_with_source(
    config: &ExternalSpawnConfig,
    thread_id: ThreadId,
    session_source: SessionSource,
    thread_source: ThreadSource,
    agent_metadata: &AgentMetadata,
) -> LiveThreadSnapshot {
    LiveThreadSnapshot {
        info: LiveThreadInfo {
            session_id: SessionId::from(thread_id),
            rollout_path: None,
        },
        config_snapshot: ThreadConfigSnapshot {
            model: config.model.clone(),
            model_provider_id: config.model_provider_id.clone(),
            service_tier: config.service_tier.clone(),
            approval_policy: config.approval_policy,
            approvals_reviewer: config.approvals_reviewer,
            permission_profile: config.permission_profile.clone(),
            active_permission_profile: config.active_permission_profile.clone(),
            cwd: config.cwd.clone(),
            workspace_roots: config.workspace_roots.clone(),
            ephemeral: false,
            reasoning_effort: config.reasoning_effort,
            personality: config.personality,
            session_source,
            root_agent_path: agent_metadata.agent_path.as_ref().map(ToString::to_string),
            root_agent_role: agent_metadata.agent_role.clone(),
            thread_source: Some(thread_source),
        },
    }
}

fn provider_label(provider: SpawnAgentProvider) -> &'static str {
    match provider {
        SpawnAgentProvider::Native => "native",
        SpawnAgentProvider::CodexCli => "codex_cli",
        SpawnAgentProvider::ClaudeCli => "claude_cli",
        SpawnAgentProvider::Opencode => "opencode",
    }
}

fn external_root_cleanup_failure_suffix(failures: &[String]) -> String {
    if failures.is_empty() {
        String::new()
    } else {
        format!("; cleanup failed: {}", failures.join("; "))
    }
}

fn external_root_thread_provider(
    provider: SpawnAgentProvider,
) -> Option<ExternalRootThreadProvider> {
    match provider {
        SpawnAgentProvider::Native => None,
        SpawnAgentProvider::CodexCli => Some(ExternalRootThreadProvider::CodexCli),
        SpawnAgentProvider::ClaudeCli => Some(ExternalRootThreadProvider::ClaudeCli),
        SpawnAgentProvider::Opencode => Some(ExternalRootThreadProvider::Opencode),
    }
}

fn external_run_tree_facts(
    thread_id: ThreadId,
    source: &SessionSource,
) -> (ThreadId, i32, Option<AgentPath>) {
    match source {
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth,
            agent_path,
            ..
        }) => (*parent_thread_id, *depth, agent_path.clone()),
        _ => (thread_id, 0, None),
    }
}

#[derive(serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ExternalReactivationHistoryFact<'a> {
    UserMessage {
        item: &'a UserMessageItem,
    },
    AgentMessage {
        message: String,
    },
    ExternalToolCall {
        event: &'a ExternalToolCallDisplayEvent,
    },
    InterAgentCommunication {
        communication: &'a InterAgentCommunication,
    },
}

fn external_reactivation_history_context(history: &[RolloutItem]) -> String {
    const MAX_REACTIVATION_HISTORY_CHARS: usize = 96_000;
    let facts = history
        .iter()
        .filter_map(|item| match item {
            RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(event)) => {
                match &event.item {
                    TurnItem::UserMessage(item) => {
                        Some(ExternalReactivationHistoryFact::UserMessage { item })
                    }
                    TurnItem::AgentMessage(item) => {
                        let message = item
                            .content
                            .iter()
                            .map(|content| match content {
                                protocol::items::AgentMessageContent::Text { text } => {
                                    text.as_str()
                                }
                            })
                            .collect::<String>();
                        if message.is_empty() {
                            return None;
                        }
                        Some(ExternalReactivationHistoryFact::AgentMessage { message })
                    }
                    TurnItem::CollabAgentMessage(item) => {
                        Some(ExternalReactivationHistoryFact::InterAgentCommunication {
                            communication: &item.communication,
                        })
                    }
                    _ => None,
                }
            }
            RolloutItem::EventMsg(protocol::protocol::EventMsg::ExternalToolCallCompleted(
                event,
            )) => Some(ExternalReactivationHistoryFact::ExternalToolCall { event }),
            RolloutItem::EventMsg(
                protocol::protocol::EventMsg::InterAgentCommunicationCompleted(event),
            ) => Some(ExternalReactivationHistoryFact::InterAgentCommunication {
                communication: &event.communication,
            }),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut included_facts = facts.as_slice();
    let mut omitted_facts = 0usize;
    let bounded = loop {
        let serialized = serde_json::to_string(included_facts)
            .unwrap_or_else(|err| format!("[history serialization failed: {err}]"));
        if serialized.chars().count() <= MAX_REACTIVATION_HISTORY_CHARS || included_facts.len() <= 1
        {
            break serialized;
        }
        included_facts = &included_facts[1..];
        omitted_facts += 1;
    };
    let truncation_note = if omitted_facts == 0 {
        String::new()
    } else {
        format!(
            "\n\n{omitted_facts} oldest durable history facts were omitted to stay within the reactivation context bound."
        )
    };
    format!(
        "This provider process was started after a Morpheus host restart for the same durable thread. Treat the following JSON as prior model-visible history for this thread. Do not repeat already completed user, assistant, or tool work solely because it appears here.{truncation_note}\n\n{bounded}"
    )
}

fn sort_thread_shutdown_report(report: &mut ThreadShutdownReport) {
    report
        .completed
        .sort_by_key(std::string::ToString::to_string);
    report
        .submit_failed
        .sort_by_key(std::string::ToString::to_string);
    report
        .timed_out
        .sort_by_key(std::string::ToString::to_string);
}

impl AgentControl {
    pub(crate) async fn acquire_runtime_restart_permit(
        &self,
    ) -> CodexResult<crate::thread::RuntimeRestartPermit> {
        self.upgrade()?.acquire_runtime_restart_permit().await
    }

    pub(crate) async fn acquire_runtime_restart_completion_permit(
        &self,
    ) -> CodexResult<crate::thread::RuntimeRestartPermit> {
        Ok(self
            .upgrade()?
            .acquire_runtime_restart_completion_permit()
            .await)
    }

    pub(crate) fn new_with_external_registry(
        manager: Weak<ThreadServiceState>,
        state: Arc<AgentRegistry>,
        external_agents: SharedExternalAgentRegistry,
    ) -> Self {
        Self {
            manager,
            state,
            external_agents,
            ..Default::default()
        }
    }

    pub(crate) fn with_session_id(mut self, session_id: SessionId) -> Self {
        self.session_id = session_id;
        self
    }

    pub(crate) fn session_id(&self) -> SessionId {
        self.session_id
    }

    /// Spawn a new agent thread and submit the initial prompt.
    #[cfg(test)]
    pub(crate) async fn spawn_agent(
        &self,
        config: config_service::Config,
        initial_operation: Op,
        session_source: Option<SessionSource>,
    ) -> CodexResult<ThreadId> {
        let spawned_agent = Box::pin(self.spawn_agent_internal(
            config,
            initial_operation,
            session_source,
            SpawnAgentOptions::default(),
        ))
        .await?;
        Ok(spawned_agent.thread_id)
    }

    /// Spawn an agent thread with some metadata.
    pub(crate) async fn spawn_agent_with_metadata(
        &self,
        config: config_service::Config,
        initial_operation: Op,
        session_source: Option<SessionSource>,
        options: SpawnAgentOptions, // TODO(jif) drop with new fork.
    ) -> CodexResult<LiveAgent> {
        Box::pin(self.spawn_agent_internal(config, initial_operation, session_source, options))
            .await
    }

    pub(crate) async fn spawn_external_agent_with_metadata(
        &self,
        config: config_service::Config,
        provider: SpawnAgentProvider,
        message: String,
        session_source: SessionSource,
        options: SpawnAgentOptions,
    ) -> CodexResult<LiveAgent> {
        let config = ExternalSpawnConfig::from_config(&config);
        self.spawn_external_agent_with_metadata_sync(
            config,
            provider,
            message,
            session_source,
            options,
        )
        .await
    }

    pub(crate) async fn start_external_root_thread(
        &self,
        config: ExternalSpawnConfig,
        provider: SpawnAgentProvider,
        session_source: SessionSource,
        agent_metadata: Option<AgentMetadata>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> CodexResult<NewExternalRootThread> {
        let state = self.upgrade()?;
        let _restart_permit = state.acquire_runtime_restart_permit().await?;
        if provider == SpawnAgentProvider::Native {
            return Err(CodexErr::UnsupportedOperation(
                "native is not an external CLI provider".to_string(),
            ));
        }

        let mut config = config;
        config.model_provider_id = provider_label(provider).to_string();
        external_session_spec(provider, config.cwd.as_path())
            .map_err(CodexErr::UnsupportedOperation)?;
        let thread_id = ThreadId::new();
        let mut agent_metadata = agent_metadata.unwrap_or_default();
        if agent_metadata.agent_path.is_none()
            && !matches!(
                root_thread_mode,
                Some(protocol::protocol::RootThreadMode::Project)
            )
        {
            agent_metadata.agent_path = root_agent_path_from_cwd(config.cwd.as_path());
        }
        let run_agent_path = agent_metadata
            .agent_path
            .clone()
            .unwrap_or_else(AgentPath::root);
        let mut agent_path_reservation = agent_metadata
            .agent_path
            .as_ref()
            .map(|agent_path| self.reserve_root_scope_agent_path(agent_path))
            .transpose()?;
        if let Some(agent_path) = agent_metadata.agent_path.as_ref() {
            self.ensure_persisted_agent_path_materialization(agent_path, None)
                .await?;
        }
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        let live_thread = self
            .create_external_root_thread_persistence(
                &config,
                thread_id,
                session_source.clone(),
                ThreadSource::User,
                &agent_metadata,
                root_thread_mode,
            )
            .await?;
        let rollout_path = match live_thread.local_rollout_path().await {
            Ok(path) => path,
            Err(err) => {
                let cleanup_failures = self
                    .cleanup_failed_external_root_start(
                        state.as_ref(),
                        thread_id,
                        live_thread.as_ref(),
                        None,
                    )
                    .await;
                return Err(CodexErr::Fatal(format!(
                    "failed to load external rollout path: {err}{}",
                    external_root_cleanup_failure_suffix(&cleanup_failures)
                )));
            }
        };
        if let Err(err) = live_thread.persist().await {
            let cleanup_failures = self
                .cleanup_failed_external_root_start(
                    state.as_ref(),
                    thread_id,
                    live_thread.as_ref(),
                    rollout_path.as_deref(),
                )
                .await;
            return Err(CodexErr::Fatal(format!(
                "failed to persist external root thread {thread_id}: {err}{}",
                external_root_cleanup_failure_suffix(&cleanup_failures)
            )));
        }
        agent_metadata.agent_id = Some(thread_id);
        if let Some(reservation) = agent_path_reservation.take() {
            if let Err(err) = reservation.commit(agent_metadata.clone()) {
                let cleanup_failures = self
                    .cleanup_failed_external_root_start(
                        state.as_ref(),
                        thread_id,
                        live_thread.as_ref(),
                        rollout_path.as_deref(),
                    )
                    .await;
                return if cleanup_failures.is_empty() {
                    Err(err)
                } else {
                    Err(CodexErr::Fatal(format!(
                        "{err}{}",
                        external_root_cleanup_failure_suffix(&cleanup_failures)
                    )))
                };
            }
        } else if agent_metadata.agent_path.is_some()
            && let Err(err) = self.register_root_scope_agent_metadata(agent_metadata.clone())
        {
            let cleanup_failures = self
                .cleanup_failed_external_root_start(
                    state.as_ref(),
                    thread_id,
                    live_thread.as_ref(),
                    rollout_path.as_deref(),
                )
                .await;
            return if cleanup_failures.is_empty() {
                Err(err)
            } else {
                Err(CodexErr::Fatal(format!(
                    "{err}{}",
                    external_root_cleanup_failure_suffix(&cleanup_failures)
                )))
            };
        }
        let session_configured = SessionConfiguredEvent {
            session_id: SessionId::from(thread_id),
            thread_id,
            forked_from_id: None,
            thread_source: Some(ThreadSource::User),
            thread_name: None,
            model: config.model.clone(),
            model_provider_id: config.model_provider_id.clone(),
            service_tier: config.service_tier.clone(),
            approval_policy: config.approval_policy,
            approvals_reviewer: config.approvals_reviewer,
            permission_profile: config.permission_profile.clone(),
            active_permission_profile: config.active_permission_profile.clone(),
            cwd: config.cwd.clone(),
            reasoning_effort: config.reasoning_effort,
            initial_messages: Some(Vec::new()),
            network_proxy: None,
            rollout_path,
        };
        let snapshot = external_live_thread_snapshot_with_source(
            &config,
            thread_id,
            session_source,
            ThreadSource::User,
            &agent_metadata,
        );
        let initial_display_items = live_thread
            .load_history(/*include_archived*/ false)
            .await
            .map(|history| history.items)
            .unwrap_or_default();
        state
            .register_external_live_thread_snapshot_with_features(
                thread_id,
                snapshot,
                config.session_layers.clone(),
                Some(Arc::clone(&live_thread)),
                config.features.clone(),
                AgentStatus::Running,
                initial_display_items,
            )
            .await;

        let run = ExternalAgentRun {
            thread_id,
            parent_thread_id: thread_id,
            agent_path: run_agent_path,
            provider,
            depth: 0,
            spawn_config: Some(config.clone()),
            input_sink: Some(ExternalAgentInputSink::new(input_tx)),
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: None,
            abort_handle: None,
        };
        let init_context_run = run.clone();
        self.external_agents.insert_running(run);
        self.persist_external_initialization_context(thread_id, &init_context_run)
            .await;
        let task_control = self.clone();
        let cwd = config.cwd.as_path().to_path_buf();
        let handle = tokio::spawn(async move {
            let status = task_control
                .run_external_agent_loop(thread_id, provider, cwd, None, input_rx)
                .await;
            task_control
                .complete_external_agent(thread_id, status)
                .await;
        });
        self.external_agents
            .attach_abort_handle(thread_id, handle.abort_handle());

        Ok(NewExternalRootThread {
            thread_id,
            session_configured,
        })
    }

    pub(crate) async fn reactivate_external_thread(
        &self,
        mut config: ExternalSpawnConfig,
        thread_id: ThreadId,
        provider: SpawnAgentProvider,
    ) -> CodexResult<()> {
        if self.external_agents.get(thread_id).is_some() {
            return Ok(());
        }
        let state = self.upgrade()?;
        let _restart_permit = state.acquire_runtime_restart_permit().await?;
        let _materialization = state.reserve_resumed_thread_id_materialization(thread_id)?;
        if self.external_agents.get(thread_id).is_some() {
            return Ok(());
        }

        let stored_thread = state
            .read_stored_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await?;
        let expected_provider = thread_store_api::persisted_external_provider_id(&stored_thread)
            .ok_or(CodexErr::ThreadNotFound(thread_id))?;
        if expected_provider != provider_label(provider) {
            return Err(CodexErr::InvalidRequest(format!(
                "persisted external thread {thread_id} uses provider '{expected_provider}', not '{}'",
                provider_label(provider)
            )));
        }
        config.model_provider_id = provider_label(provider).to_string();
        if let Some(model) = stored_thread.model.as_ref() {
            config.model = model.clone();
        }
        if let Some(reasoning_effort) = stored_thread.reasoning_effort {
            config.reasoning_effort = Some(reasoning_effort);
        }
        external_session_spec(provider, config.cwd.as_path())
            .map_err(CodexErr::UnsupportedOperation)?;

        let (parent_thread_id, depth, source_agent_path) =
            external_run_tree_facts(thread_id, &stored_thread.source);
        let persisted_metadata = match state.thread_state_runtime() {
            Some(state_db) => {
                self.persisted_agent_metadata(thread_id, state_db.as_ref())
                    .await
            }
            None => None,
        };
        let agent_path = persisted_metadata
            .as_ref()
            .and_then(|metadata| metadata.agent_path.clone())
            .or_else(|| {
                stored_thread
                    .agent_path
                    .as_deref()
                    .and_then(|path| AgentPath::try_from(path).ok())
            })
            .or(source_agent_path)
            .unwrap_or_else(|| match stored_thread.root_thread_mode {
                Some(protocol::protocol::RootThreadMode::Chat) => {
                    thread_service_api::chat_root_agent_path(thread_id)
                }
                Some(protocol::protocol::RootThreadMode::Project) | None => {
                    thread_service_api::project_root_agent_path_from_cwd(config.cwd.as_path())
                }
            });
        let agent_metadata = AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(agent_path.clone()),
            agent_nickname: persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_nickname.clone())
                .or_else(|| stored_thread.agent_nickname.clone()),
            agent_role: persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role.clone())
                .or_else(|| stored_thread.agent_role.clone()),
            last_task_message: persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.last_task_message.clone())
                .or_else(|| stored_thread.first_user_message.clone()),
            counted: depth > 0,
            ..Default::default()
        };
        let existing_agent_id = self.state.agent_id_for_path(&agent_path);
        let mut resumed_subagent_reservation = None;
        let mut resumed_registered_subagent_reservation = None;
        let mut resumed_root_path_reservation = None;
        match existing_agent_id {
            Some(existing_thread_id) if existing_thread_id != thread_id => {
                return Err(CodexErr::InvalidRequest(format!(
                    "cannot reactivate external thread {thread_id}: agent path {agent_path} belongs to {existing_thread_id}"
                )));
            }
            Some(_) if depth > 0 => {
                resumed_registered_subagent_reservation =
                    self.state.reserve_registered_agent_count(
                        agent_metadata.clone(),
                        config.agent_max_threads,
                    )?;
            }
            Some(_) => {}
            None if depth > 0 => {
                let mut reservation = self.state.reserve_spawn_slot(config.agent_max_threads)?;
                reservation.reserve_agent_path(&agent_path)?;
                resumed_subagent_reservation = Some(reservation);
            }
            None => {
                resumed_root_path_reservation =
                    Some(self.reserve_root_scope_agent_path(&agent_path)?);
            }
        }
        let mut stream = ExternalStreamingSession::start(provider, config.cwd.to_path_buf())
            .await
            .map_err(CodexErr::UnsupportedOperation)?;
        let live_thread = state
            .resume_external_thread_persistence(&config, &stored_thread)
            .await?;
        let history = stored_thread
            .history
            .as_ref()
            .map(|history| history.items.clone())
            .unwrap_or_default();
        let reactivation_context = external_reactivation_history_context(&history);
        let initial_display_items = history.clone();
        let registered_new_subagent = resumed_subagent_reservation.is_some();
        let registration = if let Some(reservation) = resumed_subagent_reservation {
            reservation
                .commit_for_parent(agent_metadata.clone(), parent_thread_id)
                .and_then(|registered| {
                    if registered {
                        Ok(())
                    } else {
                        Err(CodexErr::UnsupportedOperation(format!(
                            "external thread {thread_id} is unavailable"
                        )))
                    }
                })
        } else if let Some(reservation) = resumed_root_path_reservation {
            reservation.commit(agent_metadata.clone())
        } else {
            Ok(())
        };
        if let Err(err) = registration {
            let _ = live_thread.shutdown().await;
            return Err(err);
        }
        if self.state.agent_id_for_path(&agent_path) != Some(thread_id) {
            let _ = live_thread.shutdown().await;
            return Err(CodexErr::UnsupportedOperation(format!(
                "external thread {thread_id} is unavailable"
            )));
        }
        state
            .register_external_live_thread_snapshot_with_features(
                thread_id,
                external_live_thread_snapshot_with_source(
                    &config,
                    thread_id,
                    stored_thread.source.clone(),
                    stored_thread.thread_source.unwrap_or(if depth > 0 {
                        ThreadSource::Subagent
                    } else {
                        ThreadSource::User
                    }),
                    &agent_metadata,
                ),
                config.session_layers.clone(),
                Some(Arc::clone(&live_thread)),
                config.features.clone(),
                AgentStatus::Running,
                initial_display_items,
            )
            .await;
        let persisted_open_ancestry = if depth > 0 {
            self.persisted_agent_has_open_ancestry(thread_id).await
        } else {
            Ok(true)
        };
        let activation_error = match persisted_open_ancestry {
            Ok(true) => {
                let registered_parent_available = resumed_registered_subagent_reservation
                    .as_mut()
                    .map(|reservation| reservation.commit_for_parent(parent_thread_id))
                    .unwrap_or(true);
                let new_parent_available =
                    !registered_new_subagent || !self.state.agent_is_unavailable(parent_thread_id);
                (!registered_parent_available || !new_parent_available)
                    .then_some(CodexErr::ThreadNotFound(parent_thread_id))
            }
            Ok(false) => Some(CodexErr::ThreadNotFound(parent_thread_id)),
            Err(err) => Some(err),
        };
        if let Some(err) = activation_error {
            let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), thread_id).await;
            if registered_new_subagent {
                self.state.release_spawned_thread(thread_id);
            }
            let _ = live_thread.shutdown().await;
            return Err(err);
        }

        let (input_tx, input_rx) = mpsc::unbounded_channel();
        let run = ExternalAgentRun {
            thread_id,
            parent_thread_id,
            agent_path,
            provider,
            depth,
            spawn_config: Some(config),
            input_sink: Some(ExternalAgentInputSink::new(input_tx)),
            live_thread: Some(live_thread),
            status: AgentStatus::Running,
            active_turn_id: None,
            last_task_message: agent_metadata.last_task_message,
            abort_handle: None,
        };
        self.external_agents.insert_running(run);
        state.notify_thread_started(thread_id);

        if let Some(descriptor) = stream.reconnect_descriptor()
            && let Err(err) = self
                .persist_external_reconnect_descriptor(thread_id, descriptor)
                .await
        {
            warn!("failed to persist external reconnect descriptor for {thread_id}: {err}");
        }

        let task_control = self.clone();
        let handle = tokio::spawn(async move {
            let status = task_control
                .run_external_agent_stream_loop_with_reactivation_context(
                    thread_id,
                    None,
                    input_rx,
                    &mut stream,
                    Some(reactivation_context),
                )
                .await;
            task_control
                .complete_external_agent(thread_id, status)
                .await;
        });
        self.external_agents
            .attach_abort_handle(thread_id, handle.abort_handle());
        Ok(())
    }

    async fn cleanup_failed_external_root_start(
        &self,
        state: &ThreadServiceState,
        thread_id: ThreadId,
        live_thread: &dyn thread_store_api::LiveThreadHandle,
        rollout_path: Option<&Path>,
    ) -> Vec<String> {
        let mut failures = Vec::new();
        if let Err(err) = live_thread.discard().await {
            warn!("failed to discard external root thread {thread_id}: {err}");
            failures.push(format!("discard: {err}"));
        }
        if let Some(rollout_path) = rollout_path {
            match tokio::fs::remove_file(rollout_path).await {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    warn!(
                        "failed to remove external root rollout {} for {thread_id}: {err}",
                        rollout_path.display()
                    );
                    failures.push(format!("remove rollout {}: {err}", rollout_path.display()));
                }
            }
        }
        if let Some(state_db) = state.thread_state_runtime() {
            if let Err(err) = state_db.delete_thread(thread_id).await {
                warn!("failed to delete external root thread state {thread_id}: {err}");
                failures.push(format!("delete thread state: {err}"));
            }
        }
        failures
    }

    pub(crate) fn has_external_root_thread(&self, thread_id: ThreadId) -> bool {
        self.external_agents
            .get(thread_id)
            .is_some_and(|run| is_external_root_run(&run))
    }

    pub(crate) fn has_external_thread(&self, thread_id: ThreadId) -> bool {
        self.external_agents.get(thread_id).is_some()
    }

    pub(crate) fn live_external_thread_facts(
        &self,
        thread_id: ThreadId,
    ) -> Option<thread_service_api::LiveExternalThreadFacts> {
        let run = self.external_agents.get(thread_id)?;
        Some(thread_service_api::LiveExternalThreadFacts {
            thread_id: run.thread_id,
            provider: external_root_thread_provider(run.provider)?,
        })
    }

    pub(crate) async fn send_external_input(
        &self,
        thread_id: ThreadId,
        mut input: thread_service_api::ExternalThreadInput,
    ) -> CodexResult<String> {
        if self.external_agents.get(thread_id).is_none() {
            return Err(CodexErr::ThreadNotFound(thread_id));
        }
        let turn_id = uuid::Uuid::new_v4().to_string();
        let input_sink = self
            .external_agents
            .begin_turn(thread_id, turn_id.clone())
            .map_err(CodexErr::UnsupportedOperation)?;
        if input.user_inputs.is_empty() {
            input.user_inputs.push(UserInput::Text {
                text: bounded_external_output(&input.message),
                text_elements: Vec::new(),
            });
        }
        input_sink
            .send_structured_with_turn_id(
                Some(turn_id.clone()),
                input.message.clone(),
                input.user_inputs,
            )
            .map_err(|err| {
                self.external_agents.clear_active_turn(thread_id, &turn_id);
                CodexErr::UnsupportedOperation(err)
            })?;
        self.external_agents
            .note_thread_wait_event(thread_id, ThreadWaitSource::UserInput);
        self.external_agents
            .update_last_task_message(thread_id, input.message);
        Ok(turn_id)
    }

    pub(crate) async fn close_external_thread(&self, thread_id: ThreadId) -> CodexResult<String> {
        if !self.has_external_thread(thread_id) {
            return Err(CodexErr::ThreadNotFound(thread_id));
        }
        let shutdown_run = self.external_agents.shutdown_and_remove(thread_id);
        let status = shutdown_run
            .as_ref()
            .map(|run| run.status.clone())
            .unwrap_or(AgentStatus::Shutdown);
        let live_thread = shutdown_run
            .as_ref()
            .and_then(|run| run.live_thread.clone());
        self.persist_external_terminal_status_to_live_thread(thread_id, None, &status, live_thread)
            .await;
        if let Ok(state) = self.upgrade() {
            state
                .update_external_live_thread_status(thread_id, status.clone())
                .await;
            state.notify_thread_status_changed_with_status(thread_id, Some(status));
            let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), thread_id).await;
        }
        Ok(String::new())
    }

    pub(crate) async fn shutdown_all_live_external_threads_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let mut shutdowns = self
            .external_agents
            .live_thread_ids()
            .into_iter()
            .map(|thread_id| {
                let control = self.clone();
                async move {
                    let outcome = tokio::time::timeout(
                        timeout,
                        control.shutdown_live_agent_record(thread_id),
                    )
                    .await;
                    (thread_id, outcome)
                }
            })
            .collect::<FuturesUnordered<_>>();
        let mut report = ThreadShutdownReport::default();

        while let Some((thread_id, outcome)) = shutdowns.next().await {
            match outcome {
                Ok(Ok(_)) => report.completed.push(thread_id),
                Ok(Err(_)) => report.submit_failed.push(thread_id),
                Err(_) => report.timed_out.push(thread_id),
            }
        }

        sort_thread_shutdown_report(&mut report);
        report
    }

    pub(crate) async fn shutdown_all_live_external_threads_for_runtime_teardown_bounded(
        &self,
        timeout: Duration,
    ) -> ThreadShutdownReport {
        let mut shutdowns = self
            .external_agents
            .live_thread_ids()
            .into_iter()
            .map(|thread_id| {
                let control = self.clone();
                async move {
                    let outcome = tokio::time::timeout(
                        timeout,
                        control.shutdown_live_external_for_runtime_teardown(thread_id),
                    )
                    .await;
                    (thread_id, outcome)
                }
            })
            .collect::<FuturesUnordered<_>>();
        let mut report = ThreadShutdownReport::default();

        while let Some((thread_id, outcome)) = shutdowns.next().await {
            match outcome {
                Ok(Ok(_)) => report.completed.push(thread_id),
                Ok(Err(_)) => report.submit_failed.push(thread_id),
                Err(_) => report.timed_out.push(thread_id),
            }
        }

        sort_thread_shutdown_report(&mut report);
        report
    }

    async fn shutdown_live_external_for_runtime_teardown(
        &self,
        thread_id: ThreadId,
    ) -> CodexResult<String> {
        let Some(shutdown_run) = self.external_agents.shutdown_and_remove(thread_id) else {
            return Err(CodexErr::ThreadNotFound(thread_id));
        };
        if let Ok(state) = self.upgrade() {
            state
                .update_external_live_thread_status(thread_id, AgentStatus::Interrupted)
                .await;
            state.notify_thread_status_changed_with_status(
                thread_id,
                Some(AgentStatus::Interrupted),
            );
            let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), thread_id).await;
        }
        if let Some(live_thread) = shutdown_run.live_thread
            && let Err(err) = live_thread.shutdown().await
        {
            warn!("failed to shutdown external thread persistence for {thread_id}: {err}");
        }
        Ok(thread_id.to_string())
    }

    fn spawn_external_agent_with_metadata_sync(
        &self,
        config: ExternalSpawnConfig,
        provider: SpawnAgentProvider,
        message: String,
        session_source: SessionSource,
        options: SpawnAgentOptions,
    ) -> BoxFuture<'static, CodexResult<LiveAgent>> {
        let control = self.clone();
        Box::pin(async move {
            let state = control.upgrade()?;
            let _restart_permit = state.acquire_runtime_restart_permit().await?;
            external_session_spec(provider, config.cwd.as_path())
                .map_err(CodexErr::UnsupportedOperation)?;
            let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path,
                agent_role: _,
                ..
            }) = session_source
            else {
                return Err(CodexErr::UnsupportedOperation(
                    "external agents must be spawned as thread-spawn subagents".to_string(),
                ));
            };
            if control.is_agent_unavailable(parent_thread_id).await {
                return Err(CodexErr::ThreadNotFound(parent_thread_id));
            }

            let (session_source, agent_metadata, thread_id, agent_path) = {
                let mut reservation = control.state.reserve_spawn_slot(config.agent_max_threads)?;
                let (session_source, mut agent_metadata) = control
                    .prepare_thread_spawn_with_roles(
                        &mut reservation,
                        &config.agent_roles,
                        parent_thread_id,
                        depth,
                        agent_path,
                        Some(provider_label(provider).to_string()),
                        options.agent_mode,
                        None,
                    )?;
                if let Some(agent_path) = agent_metadata.agent_path.as_ref() {
                    control
                        .ensure_persisted_agent_path_materialization(agent_path, None)
                        .await?;
                }
                let thread_id = ThreadId::new();
                let agent_path = agent_metadata.agent_path.clone().ok_or_else(|| {
                    CodexErr::UnsupportedOperation(
                        "external agent is missing agent path".to_string(),
                    )
                })?;
                agent_metadata.agent_id = Some(thread_id);
                agent_metadata.last_task_message = Some(message.clone());
                if !reservation.commit_for_parent(agent_metadata.clone(), parent_thread_id)? {
                    return Err(CodexErr::ThreadNotFound(thread_id));
                }
                (session_source, agent_metadata, thread_id, agent_path)
            };
            let (input_tx, input_rx) = mpsc::unbounded_channel();
            let live_thread = match control
                .create_external_thread_persistence(
                    &config,
                    thread_id,
                    session_source.clone(),
                    ThreadSource::Subagent,
                    &agent_metadata,
                )
                .await
            {
                Ok(live_thread) => live_thread,
                Err(err) => {
                    control.state.release_spawned_thread(thread_id);
                    return Err(err);
                }
            };
            if let Err(err) = control
                .persist_thread_spawn_edge_for_source(thread_id, Some(&session_source))
                .await
            {
                control.cleanup_rejected_spawn(thread_id).await;
                return Err(err);
            }
            let initial_display_items = live_thread
                .load_history(/*include_archived*/ false)
                .await
                .map(|history| history.items)
                .unwrap_or_default();
            let state = control.upgrade()?;
            state
                .register_external_live_thread_snapshot_with_features(
                    thread_id,
                    external_live_thread_snapshot(
                        &config,
                        thread_id,
                        session_source.clone(),
                        &agent_metadata,
                    ),
                    config.session_layers.clone(),
                    Some(Arc::clone(&live_thread)),
                    config.features.clone(),
                    AgentStatus::Running,
                    initial_display_items,
                )
                .await;

            let run = ExternalAgentRun {
                thread_id,
                parent_thread_id,
                agent_path,
                provider,
                depth,
                spawn_config: Some(config.clone()),
                input_sink: Some(ExternalAgentInputSink::new(input_tx)),
                live_thread: Some(live_thread),
                status: AgentStatus::Running,
                active_turn_id: None,
                last_task_message: Some(message.clone()),
                abort_handle: None,
            };
            let live_agent = external_live_agent(&run);
            let init_context_run = run.clone();
            control.external_agents.insert_running(run);
            control
                .persist_external_initialization_context(thread_id, &init_context_run)
                .await;
            if let Ok(state) = control.upgrade() {
                state.notify_thread_started(thread_id);
            }

            let task_control = control.clone();
            let cwd = config.cwd.as_path().to_path_buf();
            let handle = tokio::spawn(async move {
                let status = task_control
                    .run_external_agent_loop(thread_id, provider, cwd, Some(message), input_rx)
                    .await;
                task_control
                    .complete_external_agent(thread_id, status)
                    .await;
            });
            control
                .external_agents
                .attach_abort_handle(thread_id, handle.abort_handle());

            Ok(live_agent)
        })
    }

    async fn run_external_agent_loop(
        &self,
        thread_id: ThreadId,
        provider: SpawnAgentProvider,
        cwd: PathBuf,
        initial_message: Option<String>,
        input_rx: mpsc::UnboundedReceiver<ExternalAgentInput>,
    ) -> AgentStatus {
        let mut stream = match ExternalStreamingSession::start(provider, cwd).await {
            Ok(stream) => stream,
            Err(message) => {
                if let Some(initial_message) = initial_message.as_deref() {
                    self.persist_external_user_message(thread_id, None, initial_message)
                        .await;
                }
                self.persist_external_error(thread_id, &message).await;
                self.persist_external_terminal_status(
                    thread_id,
                    &AgentStatus::Errored(message.clone()),
                )
                .await;
                return AgentStatus::Errored(message);
            }
        };
        if let Some(descriptor) = stream.reconnect_descriptor()
            && let Err(err) = self
                .persist_external_reconnect_descriptor(thread_id, descriptor)
                .await
        {
            warn!("failed to persist external reconnect descriptor for {thread_id}: {err}");
        }
        self.run_external_agent_stream_loop_with_reactivation_context(
            thread_id,
            initial_message,
            input_rx,
            &mut stream,
            None,
        )
        .await
    }

    #[cfg(test)]
    async fn run_external_agent_stream_loop<S>(
        &self,
        thread_id: ThreadId,
        initial_message: Option<String>,
        input_rx: mpsc::UnboundedReceiver<ExternalAgentInput>,
        stream: &mut S,
    ) -> AgentStatus
    where
        S: ExternalProviderSession + ?Sized,
    {
        self.run_external_agent_stream_loop_with_reactivation_context(
            thread_id,
            initial_message,
            input_rx,
            stream,
            None,
        )
        .await
    }

    async fn run_external_agent_stream_loop_with_reactivation_context<S>(
        &self,
        thread_id: ThreadId,
        initial_message: Option<String>,
        input_rx: mpsc::UnboundedReceiver<ExternalAgentInput>,
        stream: &mut S,
        reactivation_context: Option<String>,
    ) -> AgentStatus
    where
        S: ExternalProviderSession + ?Sized,
    {
        let provider_input = stream.input_sink();
        let mut current_turn_id = None::<String>;
        let context_run = self.external_agents.get(thread_id);
        let mut sent_context_prompt = initial_message.is_some();
        if let Some(message) = initial_message {
            let turn_id = uuid::Uuid::new_v4().to_string();
            self.persist_external_terminal_status_with_turn_id(
                thread_id,
                Some(&turn_id),
                &AgentStatus::Running,
            )
            .await;
            current_turn_id = Some(turn_id);
            let initial_input = match context_run.as_ref() {
                Some(run) => external_agent_context_prompt_for_run(&message, run),
                None => external_agent_context_prompt(&message),
            };
            self.persist_external_user_message(thread_id, current_turn_id.as_deref(), &message)
                .await;
            if let Err(err) = provider_input.send(initial_input) {
                self.persist_external_error_with_turn_id(
                    thread_id,
                    current_turn_id.as_deref(),
                    &err,
                )
                .await;
                self.persist_external_terminal_status_with_turn_id(
                    thread_id,
                    current_turn_id.as_deref(),
                    &AgentStatus::Errored(err.clone()),
                )
                .await;
                return AgentStatus::Errored(err);
            }
        }
        let mut input_rx = Some(input_rx);
        let mut last_status = None::<String>;
        loop {
            tokio::select! {
                biased;
                input = async {
                    match input_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending::<Option<ExternalAgentInput>>().await,
                    }
                } => {
                    match input {
                        Some(input) => {
                            if let Some(turn_id) = input.turn_id {
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    Some(&turn_id),
                                    &AgentStatus::Running,
                                ).await;
                                current_turn_id = Some(turn_id);
                            }
                            let user_content = input.content;
                            let user_inputs = input.user_inputs.unwrap_or_else(|| {
                                vec![UserInput::Text {
                                    text: bounded_external_output(&user_content),
                                    text_elements: Vec::new(),
                                }]
                            });
                            let provider_content = if let Some(context) = reactivation_context.as_ref()
                                && !sent_context_prompt
                            {
                                sent_context_prompt = true;
                                let provider_prefix = match context_run.as_ref() {
                                    Some(run) => format!(
                                        "{}\n\n{}",
                                        external_agent_initialization_context_for_run(run),
                                        context,
                                    ),
                                    None => format!(
                                        "{}\n\n{}",
                                        crate::agent::external::external_agent_initialization_context(),
                                        context,
                                    ),
                                };
                                self.persist_external_reactivation_context(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &provider_prefix,
                                ).await;
                                format!("{provider_prefix}\n\nNew user input:\n{user_content}")
                            } else if sent_context_prompt {
                                user_content.clone()
                            } else {
                                sent_context_prompt = true;
                                match context_run.as_ref() {
                                    Some(run) => external_agent_context_prompt_for_run(&user_content, run),
                                    None => external_agent_context_prompt(&user_content),
                                }
                            };
                            self.persist_external_user_inputs(
                                thread_id,
                                current_turn_id.as_deref(),
                                user_inputs,
                            ).await;
                            if let Err(err) = provider_input.send(provider_content) {
                                self.persist_external_error_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &err,
                                ).await;
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &AgentStatus::Errored(err.clone()),
                                ).await;
                                return AgentStatus::Errored(err);
                            }
                        }
                        None => {
                            input_rx = None;
                        }
                    }
                }
                event = stream.next_event() => {
                    match event {
                        Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::ToolCall(call))) => {
                            let tool = external_tool_name(&call.tool);
                            let arguments = bounded_external_tool_arguments(&call.arguments);
                            if current_turn_id.is_none() {
                                let turn_id = uuid::Uuid::new_v4().to_string();
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    Some(&turn_id),
                                    &AgentStatus::Running,
                                ).await;
                                current_turn_id = Some(turn_id);
                            }
                            let turn_id = current_turn_id.clone().expect("external turn id");
                            self.persist_external_tool_call_started(thread_id, &turn_id, &call).await;
                            let result = self.dispatch_external_tool_call(thread_id, call).await;
                            self.persist_external_tool_call_completed(
                                thread_id,
                                &turn_id,
                                tool,
                                arguments,
                                &result,
                            ).await;
                            let result_input = external_tool_result_input(&result);
                            if let Err(err) = provider_input.send(result_input) {
                                self.persist_external_error_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &err,
                                ).await;
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &AgentStatus::Errored(err.clone()),
                                ).await;
                                return AgentStatus::Errored(err);
                            }
                        }
                        Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::ToolCallError(result))) => {
                            if current_turn_id.is_none() {
                                let turn_id = uuid::Uuid::new_v4().to_string();
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    Some(&turn_id),
                                    &AgentStatus::Running,
                                ).await;
                                current_turn_id = Some(turn_id);
                            }
                            let turn_id = current_turn_id.clone().expect("external turn id");
                            self.persist_external_tool_call_completed(
                                thread_id,
                                &turn_id,
                                "external_tool".to_string(),
                                serde_json::Value::Null,
                                &result,
                            ).await;
                            let result_input = external_tool_result_input(&result);
                            if let Err(err) = provider_input.send(result_input) {
                                self.persist_external_error_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &err,
                                ).await;
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &AgentStatus::Errored(err.clone()),
                                ).await;
                                return AgentStatus::Errored(err);
                            }
                        }
                        Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::Display(display))) => {
                            if current_turn_id.is_none() {
                                let turn_id = uuid::Uuid::new_v4().to_string();
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    Some(&turn_id),
                                    &AgentStatus::Running,
                                ).await;
                                current_turn_id = Some(turn_id);
                            }
                            let turn_id = current_turn_id.clone().expect("external turn id");
                            self.persist_external_provider_display_event(
                                thread_id,
                                &turn_id,
                                display,
                            ).await;
                        }
                        Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::Message(text)))
                        | Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::Completion(text))) => {
                            if current_turn_id.is_none() {
                                let turn_id = uuid::Uuid::new_v4().to_string();
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    Some(&turn_id),
                                    &AgentStatus::Running,
                                ).await;
                                current_turn_id = Some(turn_id);
                            }
                            let output = bounded_external_output(&text);
                            let status = AgentStatus::Completed(Some(output.clone()));
                            self.persist_external_agent_message(
                                thread_id,
                                current_turn_id.as_deref(),
                                &output,
                            ).await;
                            self.persist_external_terminal_status_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &status,
                            ).await;
                            return status;
                        }
                        Ok(ExternalProcessEvent::Cli(crate::agent::external::ExternalCliEvent::Status(text))) => {
                            if !text.trim().is_empty() {
                                last_status = Some(text);
                            }
                        }
                        Ok(ExternalProcessEvent::StdinError(error)) => {
                            self.persist_external_error_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &error,
                            ).await;
                            self.persist_external_terminal_status_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &AgentStatus::Errored(error.clone()),
                            ).await;
                            return AgentStatus::Errored(error);
                        }
                        Ok(ExternalProcessEvent::ProcessExited { success, status }) => {
                            if success {
                                if current_turn_id.is_some() {
                                    let error = last_status.unwrap_or_else(|| {
                                        format!(
                                            "external provider exited with status {status} before producing an agent message"
                                        )
                                    });
                                    self.persist_external_error_with_turn_id(
                                        thread_id,
                                        current_turn_id.as_deref(),
                                        &error,
                                    ).await;
                                    self.persist_external_terminal_status_with_turn_id(
                                        thread_id,
                                        current_turn_id.as_deref(),
                                        &AgentStatus::Errored(error.clone()),
                                    ).await;
                                    return AgentStatus::Errored(error);
                                }
                                let status = AgentStatus::Completed(last_status);
                                self.persist_external_terminal_status_with_turn_id(
                                    thread_id,
                                    current_turn_id.as_deref(),
                                    &status,
                                ).await;
                                return status;
                            }
                            let error = last_status.unwrap_or_else(|| {
                                    format!("external provider exited with status {status}")
                                });
                            self.persist_external_error_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &error,
                            ).await;
                            self.persist_external_terminal_status_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &AgentStatus::Errored(error.clone()),
                            ).await;
                            return AgentStatus::Errored(error);
                        }
                        Err(err) => {
                            self.persist_external_error_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &err,
                            ).await;
                            self.persist_external_terminal_status_with_turn_id(
                                thread_id,
                                current_turn_id.as_deref(),
                                &AgentStatus::Errored(err.clone()),
                            ).await;
                            return AgentStatus::Errored(err);
                        }
                    }
                }
            }
        }
    }

    async fn create_external_thread_persistence(
        &self,
        config: &ExternalSpawnConfig,
        thread_id: ThreadId,
        session_source: SessionSource,
        thread_source: ThreadSource,
        agent_metadata: &AgentMetadata,
    ) -> CodexResult<SharedLiveThread> {
        self.create_external_root_thread_persistence(
            config,
            thread_id,
            session_source,
            thread_source,
            agent_metadata,
            None,
        )
        .await
    }

    async fn create_external_root_thread_persistence(
        &self,
        config: &ExternalSpawnConfig,
        thread_id: ThreadId,
        session_source: SessionSource,
        thread_source: ThreadSource,
        agent_metadata: &AgentMetadata,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    ) -> CodexResult<SharedLiveThread> {
        let state = self.upgrade()?;
        state
            .create_external_thread_persistence(
                &config.cwd,
                config.model_provider_id.clone(),
                config.generate_memories,
                thread_id,
                session_source,
                thread_source,
                agent_metadata.clone(),
                root_thread_mode,
            )
            .await
    }

    async fn external_live_thread(&self, thread_id: ThreadId) -> Option<SharedLiveThread> {
        self.external_agents
            .get(thread_id)
            .and_then(|run| run.live_thread)
    }

    async fn persist_external_reconnect_descriptor(
        &self,
        thread_id: ThreadId,
        descriptor: ExternalReconnectDescriptor,
    ) -> CodexResult<()> {
        let Some(live_thread) = self.external_live_thread(thread_id).await else {
            return Ok(());
        };
        live_thread.persist().await.map_err(|err| {
            CodexErr::Fatal(format!(
                "failed to persist external thread before reconnect descriptor for {thread_id}: {err}"
            ))
        })?;
        live_thread
            .update_metadata(
                ThreadMetadataPatch {
                    external_reconnect: Some(descriptor),
                    ..Default::default()
                },
                /*include_archived*/ false,
            )
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to persist external reconnect descriptor for {thread_id}: {err}"
                ))
            })?;
        Ok(())
    }

    async fn persist_external_items(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        items: Vec<RolloutItem>,
    ) {
        let live_thread = self.external_live_thread(thread_id).await;
        self.persist_external_items_to_live_thread(thread_id, turn_id, live_thread, items)
            .await;
    }

    async fn persist_external_items_to_live_thread(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        live_thread: Option<SharedLiveThread>,
        items: Vec<RolloutItem>,
    ) {
        let Some(live_thread) = live_thread else {
            return;
        };
        if let Err(err) = live_thread.append_items(&items).await {
            warn!("failed to persist external thread items for {thread_id}: {err}");
            return;
        }
        if let Err(err) = live_thread.flush().await {
            warn!("failed to flush external thread items for {thread_id}: {err}");
        }
        let stored_thread = live_thread
            .read_thread(
                /*include_archived*/ false, /*include_history*/ false,
            )
            .await
            .map_err(|err| {
                warn!("failed to refresh external thread presentation for {thread_id}: {err}");
            })
            .ok();
        if let Ok(state) = self.upgrade() {
            state
                .append_external_live_thread_display_items(
                    thread_id,
                    &items,
                    stored_thread.as_ref(),
                )
                .await;
        }
        if let Some(turn_id) = turn_id {
            for item in items {
                if let RolloutItem::EventMsg(event) = item
                    && let Ok(state) = self.upgrade()
                {
                    if matches!(event, protocol::protocol::EventMsg::Error(_)) {
                        continue;
                    }
                    state.notify_thread_live_event(thread_id, turn_id.to_string(), event);
                }
            }
        }
    }

    async fn persist_external_user_message(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        message: &str,
    ) {
        self.persist_external_user_inputs(
            thread_id,
            turn_id,
            vec![UserInput::Text {
                text: bounded_external_output(message),
                text_elements: Vec::new(),
            }],
        )
        .await;
    }

    async fn persist_external_user_inputs(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        user_inputs: Vec<UserInput>,
    ) {
        let turn_id = turn_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let item = TurnItem::UserMessage(UserMessageItem::new(&user_inputs));
        self.persist_external_items(
            thread_id,
            Some(&turn_id),
            vec![
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemStarted(
                    ItemStartedEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        item: item.clone(),
                        started_at_ms: now_unix_timestamp_ms(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(
                    ItemCompletedEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        item,
                        completed_at_ms: now_unix_timestamp_ms(),
                    },
                )),
            ],
        )
        .await;
    }

    async fn persist_external_initialization_context(
        &self,
        thread_id: ThreadId,
        run: &ExternalAgentRun,
    ) {
        let turn_id = format!("{thread_id}:external-init-context");
        let provider_content = external_agent_initialization_context_for_run(run);
        let bounded_provider_content = bounded_external_output(&provider_content);
        let mut sections = vec![InjectedContextSection {
            id: None,
            kind: "other".to_string(),
            channel: None,
            placement: None,
            order: None,
            label: "Provider input".to_string(),
            text: bounded_provider_content,
            structured: None,
        }];
        if let Some((_, metadata)) = provider_content.split_once("Current external agent metadata:")
        {
            sections.push(InjectedContextSection {
                id: None,
                kind: "other".to_string(),
                channel: None,
                placement: None,
                order: None,
                label: "Current external agent metadata".to_string(),
                text: bounded_external_output(metadata),
                structured: None,
            });
        }

        self.persist_external_items(
            thread_id,
            None,
            vec![
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                    TurnStartedEvent {
                        turn_id: turn_id.clone(),
                        started_at: Some(Utc::now().timestamp()),
                        model_context_window: None,
                        collaboration_mode_kind: Default::default(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(
                    ItemCompletedEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        item: TurnItem::InjectedContext(InjectedContextItem {
                            id: format!("{turn_id}:external-provider-init-context"),
                            injection_reason: None,
                            kind: None,
                            title: "Init Context".to_string(),
                            preview: "External provider initialization context".to_string(),
                            sections,
                        }),
                        completed_at_ms: now_unix_timestamp_ms(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(
                    TurnCompleteEvent {
                        turn_id: turn_id.clone(),
                        last_agent_message: None,
                        completed_at: Some(Utc::now().timestamp()),
                        duration_ms: None,
                        time_to_first_token_ms: None,
                    },
                )),
            ],
        )
        .await;
    }

    async fn persist_external_reactivation_context(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        provider_content: &str,
    ) {
        let turn_id = turn_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        self.persist_external_items(
            thread_id,
            Some(&turn_id),
            vec![RolloutItem::EventMsg(
                protocol::protocol::EventMsg::ItemCompleted(ItemCompletedEvent {
                    thread_id,
                    turn_id: turn_id.clone(),
                    item: TurnItem::InjectedContext(InjectedContextItem {
                        id: format!("{turn_id}:external-provider-reactivation-context"),
                        injection_reason: None,
                        kind: None,
                        title: "Reactivation Context".to_string(),
                        preview: "External provider durable history reactivation".to_string(),
                        sections: vec![InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "Provider input".to_string(),
                            text: provider_content.to_string(),
                            structured: None,
                        }],
                    }),
                    completed_at_ms: now_unix_timestamp_ms(),
                }),
            )],
        )
        .await;
    }

    async fn persist_external_agent_message(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        message: &str,
    ) {
        let turn_id = turn_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let item = TurnItem::AgentMessage(protocol::items::AgentMessageItem {
            id: format!("{turn_id}:external-agent-message"),
            content: vec![protocol::items::AgentMessageContent::Text {
                text: bounded_external_output(message),
            }],
            phase: None,
            memory_citation: None,
        });
        self.persist_external_items(
            thread_id,
            Some(&turn_id),
            vec![
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemStarted(
                    ItemStartedEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        item: item.clone(),
                        started_at_ms: now_unix_timestamp_ms(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(
                    ItemCompletedEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        item,
                        completed_at_ms: now_unix_timestamp_ms(),
                    },
                )),
            ],
        )
        .await;
    }

    async fn persist_external_inter_agent_communication(
        &self,
        thread_id: ThreadId,
        communication: &InterAgentCommunication,
    ) {
        let turn_id = format!("{thread_id}:inter-agent-input:{}", uuid::Uuid::new_v4());
        let id = format!("{turn_id}:communication");
        self.persist_external_items(
            thread_id,
            Some(&turn_id),
            vec![RolloutItem::EventMsg(
                protocol::protocol::EventMsg::InterAgentCommunicationCompleted(
                    InterAgentCommunicationDisplayEvent {
                        thread_id,
                        turn_id: turn_id.clone(),
                        id,
                        communication: communication.clone(),
                        completed_at_ms: now_unix_timestamp_ms(),
                    },
                ),
            )],
        )
        .await;
    }

    async fn persist_external_error(&self, thread_id: ThreadId, message: &str) {
        self.persist_external_error_with_turn_id(thread_id, None, message)
            .await;
    }

    async fn persist_external_error_with_turn_id(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        message: &str,
    ) {
        let mut items = Vec::new();
        if turn_id.is_some() {
            items.push(RolloutItem::EventMsg(
                protocol::protocol::EventMsg::AgentMessage(AgentMessageEvent {
                    message: bounded_external_output(message),
                    phase: None,
                    memory_citation: None,
                }),
            ));
        }
        items.push(RolloutItem::EventMsg(protocol::protocol::EventMsg::Error(
            ErrorEvent {
                message: bounded_external_output(message),
                codex_error_info: None,
            },
        )));
        self.persist_external_items(thread_id, turn_id, items).await;
    }

    async fn persist_external_terminal_status(&self, thread_id: ThreadId, status: &AgentStatus) {
        self.persist_external_terminal_status_with_turn_id(thread_id, None, status)
            .await;
    }

    async fn persist_external_terminal_status_with_turn_id(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        status: &AgentStatus,
    ) {
        let live_thread = self.external_live_thread(thread_id).await;
        self.persist_external_terminal_status_to_live_thread(
            thread_id,
            turn_id,
            status,
            live_thread,
        )
        .await;
    }

    async fn persist_external_terminal_status_to_live_thread(
        &self,
        thread_id: ThreadId,
        turn_id: Option<&str>,
        status: &AgentStatus,
        live_thread: Option<SharedLiveThread>,
    ) {
        let event_turn_id = || {
            turn_id
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
        };
        let event = match status {
            AgentStatus::Completed(last_agent_message) => {
                protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                    turn_id: event_turn_id(),
                    last_agent_message: last_agent_message.clone(),
                    completed_at: Some(Utc::now().timestamp()),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                })
            }
            AgentStatus::Errored(message) => {
                protocol::protocol::EventMsg::ExternalTerminalStatus(ExternalTerminalStatusEvent {
                    thread_id,
                    turn_id: event_turn_id(),
                    status: ExternalTerminalStatus::Errored,
                    message: Some(bounded_external_output(message)),
                    terminal_at_ms: Utc::now().timestamp_millis(),
                })
            }
            AgentStatus::Shutdown => {
                protocol::protocol::EventMsg::ExternalTerminalStatus(ExternalTerminalStatusEvent {
                    thread_id,
                    turn_id: event_turn_id(),
                    status: ExternalTerminalStatus::Shutdown,
                    message: None,
                    terminal_at_ms: Utc::now().timestamp_millis(),
                })
            }
            AgentStatus::Interrupted => {
                protocol::protocol::EventMsg::TurnAborted(protocol::protocol::TurnAbortedEvent {
                    turn_id: Some(event_turn_id()),
                    reason: protocol::protocol::TurnAbortReason::Interrupted,
                    completed_at: Some(Utc::now().timestamp()),
                    duration_ms: None,
                })
            }
            AgentStatus::PendingInit | AgentStatus::Running | AgentStatus::NotFound => {
                protocol::protocol::EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: event_turn_id(),
                    started_at: Some(Utc::now().timestamp()),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })
            }
        };
        self.persist_external_items_to_live_thread(
            thread_id,
            turn_id,
            live_thread.clone(),
            vec![RolloutItem::EventMsg(event)],
        )
        .await;
        if is_final(status)
            && let Some(live_thread) = live_thread
            && let Err(err) = live_thread.shutdown().await
        {
            warn!("failed to shutdown external thread persistence for {thread_id}: {err}");
        }
    }

    async fn persist_external_tool_call_started(
        &self,
        thread_id: ThreadId,
        turn_id: &str,
        call: &ExternalToolCall,
    ) {
        let event =
            protocol::protocol::EventMsg::ExternalToolCallStarted(ExternalToolCallDisplayEvent {
                thread_id,
                turn_id: turn_id.to_string(),
                id: call.id.clone(),
                tool: external_tool_name(&call.tool),
                arguments: bounded_external_tool_arguments(&call.arguments),
                status: ExternalToolCallStatus::InProgress,
                output: None,
                lifecycle_at_ms: Utc::now().timestamp_millis(),
            });
        self.persist_external_items(thread_id, Some(turn_id), vec![RolloutItem::EventMsg(event)])
            .await;
    }

    async fn persist_external_tool_call_completed(
        &self,
        thread_id: ThreadId,
        turn_id: &str,
        tool: String,
        arguments: serde_json::Value,
        result: &ExternalToolResult,
    ) {
        let event =
            protocol::protocol::EventMsg::ExternalToolCallCompleted(ExternalToolCallDisplayEvent {
                thread_id,
                turn_id: turn_id.to_string(),
                id: result.id.clone(),
                tool,
                arguments,
                status: if result.ok {
                    ExternalToolCallStatus::Completed
                } else {
                    ExternalToolCallStatus::Failed
                },
                output: Some(bounded_external_tool_result(result)),
                lifecycle_at_ms: Utc::now().timestamp_millis(),
            });
        self.persist_external_items(thread_id, Some(turn_id), vec![RolloutItem::EventMsg(event)])
            .await;
    }

    async fn persist_external_provider_display_event(
        &self,
        thread_id: ThreadId,
        turn_id: &str,
        display: crate::agent::external::ExternalProviderDisplayEvent,
    ) {
        let event = match display {
            crate::agent::external::ExternalProviderDisplayEvent::ReasoningSummary(text) => {
                protocol::protocol::EventMsg::AgentReasoning(
                    protocol::protocol::AgentReasoningEvent {
                        text: bounded_external_output(&text),
                    },
                )
            }
            crate::agent::external::ExternalProviderDisplayEvent::ReasoningRawContent(text) => {
                protocol::protocol::EventMsg::AgentReasoningRawContent(
                    protocol::protocol::AgentReasoningRawContentEvent {
                        text: bounded_external_output(&text),
                    },
                )
            }
            crate::agent::external::ExternalProviderDisplayEvent::ToolCall(tool) => {
                let event = ExternalToolCallDisplayEvent {
                    thread_id,
                    turn_id: turn_id.to_string(),
                    id: tool.id,
                    tool: tool.tool,
                    arguments: bounded_external_tool_arguments(&tool.arguments),
                    status: tool.status,
                    output: tool.output.map(|output| {
                        crate::agent::external::bounded_json_for_external_display_output(&output)
                    }),
                    lifecycle_at_ms: Utc::now().timestamp_millis(),
                };
                match event.status {
                    ExternalToolCallStatus::InProgress => {
                        protocol::protocol::EventMsg::ExternalToolCallStarted(event)
                    }
                    ExternalToolCallStatus::Completed | ExternalToolCallStatus::Failed => {
                        protocol::protocol::EventMsg::ExternalToolCallCompleted(event)
                    }
                }
            }
            crate::agent::external::ExternalProviderDisplayEvent::FallbackMessage(message) => {
                protocol::protocol::EventMsg::AgentMessage(AgentMessageEvent {
                    message: bounded_external_output(&message),
                    phase: None,
                    memory_citation: None,
                })
            }
        };
        self.persist_external_items(thread_id, Some(turn_id), vec![RolloutItem::EventMsg(event)])
            .await;
    }

    async fn spawn_agent_internal(
        &self,
        config: config_service::Config,
        initial_operation: Op,
        session_source: Option<SessionSource>,
        options: SpawnAgentOptions,
    ) -> CodexResult<LiveAgent> {
        let state = self.upgrade()?;
        if let Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id, ..
        })) = session_source.as_ref()
            && self.is_agent_unavailable(*parent_thread_id).await
        {
            return Err(CodexErr::ThreadNotFound(*parent_thread_id));
        }
        let mut reservation = self.state.reserve_spawn_slot(config.agent_max_threads)?;
        let inherited_shell_snapshot = self
            .inherited_shell_snapshot_for_source(&state, session_source.as_ref())
            .await;
        let inherited_exec_policy = self
            .inherited_exec_policy_for_source(&state, session_source.as_ref(), &config)
            .await;
        let (session_source, mut agent_metadata) = match session_source {
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path,
                agent_role,
                ..
            })) => {
                let (session_source, agent_metadata) = self.prepare_thread_spawn(
                    &mut reservation,
                    &config,
                    parent_thread_id,
                    depth,
                    agent_path,
                    agent_role,
                    options.agent_mode,
                    /*preferred_agent_nickname*/ None,
                )?;
                (Some(session_source), agent_metadata)
            }
            other => (other, AgentMetadata::default()),
        };
        if let Some(agent_path) = agent_metadata.agent_path.as_ref() {
            self.ensure_persisted_agent_path_materialization(agent_path, None)
                .await?;
        }
        let notification_source = session_source.clone();

        // The same `AgentControl` is sent to spawn the thread.
        let new_thread = match session_source {
            Some(session_source) => {
                Box::pin(state.spawn_new_thread_with_source(
                    config.clone(),
                    self.clone(),
                    session_source,
                    /*thread_source*/ Some(ThreadSource::Subagent),
                    /*persist_extended_history*/ false,
                    /*metrics_service_name*/ None,
                    inherited_shell_snapshot,
                    inherited_exec_policy,
                    options.environments.clone(),
                ))
                .await?
            }
            None => Box::pin(state.spawn_new_thread(config.clone(), self.clone())).await?,
        };
        agent_metadata.agent_id = Some(new_thread.thread_id);
        let spawn_parent_thread_id = notification_source.as_ref().and_then(|source| {
            if let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id, ..
            }) = source
            {
                Some(*parent_thread_id)
            } else {
                None
            }
        });
        let commit_result = match spawn_parent_thread_id {
            Some(parent_thread_id) => {
                reservation.commit_for_parent(agent_metadata.clone(), parent_thread_id)
            }
            None => reservation.commit(agent_metadata.clone()),
        };
        match commit_result {
            Ok(true) => {}
            Ok(false) => {
                self.cleanup_rejected_spawn(new_thread.thread_id).await;
                return Err(CodexErr::ThreadNotFound(new_thread.thread_id));
            }
            Err(err) => {
                self.cleanup_rejected_spawn(new_thread.thread_id).await;
                return Err(err);
            }
        }

        if let Some(SessionSource::SubAgent(
            subagent_source @ SubAgentSource::ThreadSpawn {
                parent_thread_id, ..
            },
        )) = notification_source.as_ref()
        {
            let client_metadata = match state.get_thread(*parent_thread_id).await {
                Ok(parent_thread) => {
                    parent_thread
                        .codex
                        .session
                        .app_server_client_metadata()
                        .await
                }
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        parent_thread_id = %parent_thread_id,
                        "skipping subagent thread analytics: failed to load parent thread metadata"
                    );
                    crate::session::session::AppServerClientMetadata {
                        client_name: None,
                        client_version: None,
                    }
                }
            };
            let thread_config = new_thread.thread.codex.thread_config_snapshot().await;
            emit_subagent_session_started(
                &new_thread
                    .thread
                    .codex
                    .session
                    .services
                    .analytics_events_client,
                client_metadata,
                new_thread.thread_id,
                /*parent_thread_id*/ None,
                thread_config,
                subagent_source.clone(),
            );
        }

        if let Err(err) = self
            .persist_thread_spawn_edge_for_source(
                new_thread.thread_id,
                notification_source.as_ref(),
            )
            .await
        {
            self.cleanup_rejected_spawn(new_thread.thread_id).await;
            return Err(err);
        }

        // Notify a new thread has been created. This notification will be processed by clients
        // to subscribe or drain this newly created thread.
        // TODO(jif) add helper for drain
        state.notify_thread_started(new_thread.thread_id);

        if let Err(err) = self
            .send_input(new_thread.thread_id, initial_operation)
            .await
        {
            return Err(err);
        }
        Ok(LiveAgent {
            thread_id: new_thread.thread_id,
            metadata: agent_metadata,
            status: self.get_status(new_thread.thread_id).await,
        })
    }

    async fn resume_single_agent_from_rollout(
        &self,
        config: config_service::Config,
        thread_id: ThreadId,
        session_source: SessionSource,
    ) -> CodexResult<ThreadId> {
        if self.is_agent_unavailable(thread_id).await {
            return Err(CodexErr::ThreadNotFound(thread_id));
        }
        let state = self.upgrade()?;
        let _resumed_thread_materialization =
            state.reserve_resumed_thread_id_materialization(thread_id)?;
        let live_probe = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: Vec::new(),
            rollout_path: None,
        });
        if state
            .resume_live_thread_if_running(&live_probe)
            .await?
            .is_some()
        {
            self.rehydrate_loaded_native_agent_registration(thread_id, &session_source)
                .await?;
            return Ok(thread_id);
        }
        let state_db_ctx = state.thread_state_runtime();
        let registered_metadata = matches!(
            session_source,
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn { .. })
        )
        .then(|| self.state.agent_metadata_for_thread(thread_id))
        .flatten();
        let mut reservation = if registered_metadata.is_none() {
            Some(self.state.reserve_spawn_slot(config.agent_max_threads)?)
        } else {
            None
        };
        let mut registered_count_reservation = None;
        let (session_source, agent_metadata) = match session_source {
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path,
                agent_role: _,
                agent_nickname: _,
            }) => {
                let (resumed_agent_path, resumed_agent_nickname, resumed_agent_role) =
                    if let Some(state_db_ctx) = state_db_ctx.as_ref() {
                        match state_db_ctx.get_thread(thread_id).await {
                        Ok(Some(metadata)) => (
                            metadata
                                .agent_path
                                .map(AgentPath::from_string)
                                .transpose()
                                .map_err(|err| {
                                    CodexErr::Fatal(format!(
                                        "stored agent path for thread {thread_id} is invalid: {err}"
                                    ))
                                })?,
                            metadata.agent_nickname,
                            metadata.agent_role,
                        ),
                        Ok(None) | Err(_) => (None, None, None),
                    }
                    } else {
                        (None, None, None)
                    };
                let agent_path = agent_path.or(resumed_agent_path);
                if let Some(metadata) = registered_metadata.as_ref() {
                    if metadata.agent_path != agent_path {
                        return Err(CodexErr::UnsupportedOperation(format!(
                            "registered agent {thread_id} has a different path from its resume source"
                        )));
                    }
                    registered_count_reservation = self.state.reserve_registered_agent_count(
                        metadata.clone(),
                        config.agent_max_threads,
                    )?;
                    (
                        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                            parent_thread_id,
                            depth,
                            agent_path,
                            agent_role: metadata.agent_role.clone(),
                            agent_nickname: metadata.agent_nickname.clone(),
                        }),
                        metadata.clone(),
                    )
                } else {
                    self.prepare_thread_spawn(
                        reservation.as_mut().expect("new registration reservation"),
                        &config,
                        parent_thread_id,
                        depth,
                        agent_path,
                        resumed_agent_role,
                        AgentMode::Normal,
                        resumed_agent_nickname,
                    )?
                }
            }
            other => {
                let agent_metadata = if let Some(state_db_ctx) = state_db_ctx.as_ref() {
                    match state_db_ctx.get_thread(thread_id).await {
                        Ok(Some(mut metadata)) => {
                            let target = PersistedAgentTarget {
                                thread_id,
                                parent_thread_id: None,
                                depth: None,
                            };
                            self.materialize_legacy_chat_agent_path(&mut metadata, &target)
                                .await?;
                            self.directory_agent_metadata_from_state_metadata(&metadata, &target)
                                .unwrap_or_default()
                        }
                        Ok(None) | Err(_) => AgentMetadata::default(),
                    }
                } else {
                    AgentMetadata::default()
                };
                (other, agent_metadata)
            }
        };
        if let Some(agent_path) = agent_metadata.agent_path.as_ref() {
            if let Some(reservation) = reservation.as_mut() {
                reservation.reserve_agent_path(agent_path)?;
            }
            self.ensure_persisted_agent_path_materialization(agent_path, Some(thread_id))
                .await?;
        }
        let notification_source = session_source.clone();
        let inherited_shell_snapshot = self
            .inherited_shell_snapshot_for_source(&state, Some(&session_source))
            .await;
        let inherited_exec_policy = self
            .inherited_exec_policy_for_source(&state, Some(&session_source), &config)
            .await;
        let stored_thread = state
            .read_stored_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await?;
        let history = stored_thread
            .history
            .ok_or(CodexErr::ThreadNotFound(thread_id))?
            .items;

        let initial_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history,
            rollout_path: stored_thread.rollout_path,
        });
        let resumed_thread = state
            .resume_thread_with_history_with_source(ResumeThreadWithHistoryOptions {
                config: config.clone(),
                initial_history,
                agent_control: self.clone(),
                session_source,
                inherited_shell_snapshot,
                inherited_exec_policy,
            })
            .await?;
        #[cfg(test)]
        self.pause_resume_before_registration_for_test().await;
        let mut agent_metadata = agent_metadata;
        agent_metadata.agent_id = Some(resumed_thread.thread_id);
        let resume_parent_thread_id =
            if let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id, ..
            }) = &notification_source
            {
                Some(*parent_thread_id)
            } else {
                None
            };
        let commit_result = match reservation {
            Some(reservation) => match resume_parent_thread_id {
                Some(parent_thread_id) => {
                    reservation.commit_for_parent(agent_metadata.clone(), parent_thread_id)
                }
                None => reservation.commit(agent_metadata.clone()),
            },
            None => self
                .validate_registered_native_resume(
                    thread_id,
                    &agent_metadata,
                    resume_parent_thread_id,
                )
                .await
                .map(|()| true),
        };
        match commit_result {
            Ok(true) => {}
            Ok(false) => {
                self.cleanup_rejected_native_resume(
                    resumed_thread.thread_id,
                    registered_metadata.is_some(),
                )
                .await;
                return Err(CodexErr::ThreadNotFound(resumed_thread.thread_id));
            }
            Err(err) => {
                self.cleanup_rejected_native_resume(
                    resumed_thread.thread_id,
                    registered_metadata.is_some(),
                )
                .await;
                return Err(err);
            }
        }
        if let Err(err) = self
            .persist_thread_spawn_edge_for_source(
                resumed_thread.thread_id,
                Some(&notification_source),
            )
            .await
        {
            self.cleanup_rejected_native_resume(
                resumed_thread.thread_id,
                registered_metadata.is_some(),
            )
            .await;
            return Err(err);
        }
        if registered_metadata.is_some() {
            if let Err(err) = self
                .validate_registered_native_resume(
                    thread_id,
                    &agent_metadata,
                    resume_parent_thread_id,
                )
                .await
            {
                self.cleanup_rejected_native_resume(thread_id, true).await;
                return Err(err);
            }
            if !registered_count_reservation
                .as_mut()
                .is_some_and(|reservation| {
                    reservation.commit_for_parent(
                        resume_parent_thread_id.expect("registered subagent parent"),
                    )
                })
            {
                self.cleanup_rejected_native_resume(thread_id, true).await;
                return Err(CodexErr::ThreadNotFound(thread_id));
            }
        }
        // Resumed threads are re-registered in-memory and need the same listener
        // attachment path as freshly spawned threads.
        state.notify_thread_resumed(resumed_thread.thread_id);

        Ok(resumed_thread.thread_id)
    }

    async fn validate_registered_native_resume(
        &self,
        thread_id: ThreadId,
        metadata: &AgentMetadata,
        parent_thread_id: Option<ThreadId>,
    ) -> CodexResult<()> {
        if self.is_agent_unavailable(thread_id).await
            || !self.persisted_agent_has_open_ancestry(thread_id).await?
            || parent_thread_id.is_some_and(|parent| self.state.agent_is_unavailable(parent))
            || metadata
                .agent_path
                .as_ref()
                .is_none_or(|path| self.state.agent_id_for_path(path) != Some(thread_id))
        {
            return Err(CodexErr::ThreadNotFound(thread_id));
        }
        Ok(())
    }

    async fn cleanup_rejected_native_resume(&self, thread_id: ThreadId, registered: bool) {
        if let Ok(state) = self.upgrade() {
            // A resume owns only the live materialization, never the existing
            // persisted thread. The materialization reservation excludes another
            // resume until this cleanup finishes.
            let _ = state.shutdown_live_thread(thread_id).await;
            let _ = state.remove_live_thread(thread_id).await;
            if !registered {
                // Release only the directory registration made by this attempt.
                // Retained owners (including typed close state) stay authoritative.
                self.state.release_spawned_thread(thread_id);
            }
        }
    }

    async fn rehydrate_loaded_native_agent_registration(
        &self,
        thread_id: ThreadId,
        session_source: &SessionSource,
    ) -> CodexResult<()> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            CodexErr::UnsupportedOperation(format!(
                "loaded agent thread `{thread_id}` is missing persisted state"
            ))
        })?;
        let metadata = state_db_ctx
            .get_thread(thread_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to load persisted metadata for live agent {thread_id}: {err}"
                ))
            })?
            .ok_or(CodexErr::ThreadNotFound(thread_id))?;
        if metadata.id != thread_id {
            return Err(CodexErr::Fatal(format!(
                "persisted metadata id {} does not match live agent {thread_id}",
                metadata.id
            )));
        }
        let agent_metadata = persisted_agent_metadata_from_state_metadata(thread_id, &metadata)
            .ok_or_else(|| {
                CodexErr::UnsupportedOperation(format!(
                    "loaded agent thread `{thread_id}` is missing valid persisted agent metadata"
                ))
            })?;
        let agent_path = agent_metadata.agent_path.as_ref().ok_or_else(|| {
            CodexErr::UnsupportedOperation(format!(
                "loaded agent thread `{thread_id}` is missing a persisted agent path"
            ))
        })?;
        self.ensure_persisted_agent_path_materialization(agent_path, Some(thread_id))
            .await?;
        let counted = matches!(
            session_source,
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn { .. })
        );
        self.state
            .rehydrate_live_agent_metadata(agent_metadata, counted)
    }

    /// Send rich user input items to an existing agent thread.
    pub(crate) async fn send_input(
        &self,
        agent_id: ThreadId,
        initial_operation: Op,
    ) -> CodexResult<String> {
        let last_task_message = render_input_preview(&initial_operation);
        let state = self.upgrade()?;
        let result = self
            .handle_thread_request_result(
                agent_id,
                state.as_ref(),
                state
                    .submit_live_thread_op(agent_id, initial_operation)
                    .await,
            )
            .await;
        if result.is_ok() {
            self.state
                .update_last_task_message(agent_id, last_task_message);
        }
        result
    }

    /// Append a prebuilt message to an existing agent thread outside the normal user-input path.
    #[cfg(test)]
    pub(crate) async fn append_message(
        &self,
        agent_id: ThreadId,
        message: ResponseItem,
    ) -> CodexResult<String> {
        let state = self.upgrade()?;
        self.handle_thread_request_result(
            agent_id,
            state.as_ref(),
            state.append_message(agent_id, message).await,
        )
        .await
    }

    pub(crate) async fn send_inter_agent_communication(
        &self,
        agent_id: ThreadId,
        communication: InterAgentCommunication,
    ) -> CodexResult<String> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(CodexErr::ThreadNotFound(agent_id));
        }
        if let Some(run) = self.external_agents.get(agent_id) {
            if communication
                .content_parts
                .iter()
                .any(|part| matches!(part, InterAgentContentPart::ImageRef { .. }))
            {
                return Err(CodexErr::UnsupportedOperation(
                    "external agent followup input does not support image_ref content yet"
                        .to_string(),
                ));
            }
            let input_sink = run.input_sink.ok_or_else(|| {
                CodexErr::UnsupportedOperation(
                    "external agent is not ready to receive followup input".to_string(),
                )
            })?;
            let last_task_message = communication.content.clone();
            let source = if communication.operation == InterAgentOperation::ChildCompletion {
                ThreadWaitSource::ChildCompletion
            } else {
                ThreadWaitSource::InterAgent
            };
            let poll_event = ThreadPollEvent::InterAgentCommunication {
                communication: communication.clone(),
            };
            input_sink
                .send(communication.content.clone())
                .map_err(|err| {
                    CodexErr::UnsupportedOperation(format!(
                        "failed to deliver followup_task to external agent: {err}"
                    ))
                })?;
            self.persist_external_inter_agent_communication(agent_id, &communication)
                .await;
            self.external_agents.note_thread_wait_event_with_events(
                agent_id,
                source,
                vec![poll_event],
            );
            self.external_agents
                .update_last_task_message(agent_id, last_task_message);
            return Ok(agent_id.to_string());
        }
        let last_task_message = communication.content.clone();
        let state = self.upgrade()?;
        let op = Op::InterAgentCommunication { communication };
        let result = self
            .handle_thread_request_result(
                agent_id,
                state.as_ref(),
                state.submit_live_thread_op(agent_id, op).await,
            )
            .await;
        if result.is_ok() {
            self.state
                .update_last_task_message(agent_id, last_task_message);
        }
        result
    }

    async fn handle_thread_request_result(
        &self,
        agent_id: ThreadId,
        runtime: &(impl ThreadLifecycleRuntime + ?Sized),
        result: CodexResult<String>,
    ) -> CodexResult<String> {
        if result
            .as_ref()
            .err()
            .is_some_and(should_release_agent_after_thread_request_error)
        {
            let _ = ThreadLifecycleRuntime::remove_live_thread(runtime, agent_id).await;
            self.state.release_spawned_thread(agent_id);
        }
        result
    }

    /// Submit a shutdown request for a live agent without marking it explicitly closed in
    /// persisted spawn-edge state.
    pub(crate) async fn shutdown_live_agent(&self, agent_id: ThreadId) -> CodexResult<String> {
        let state = self.upgrade()?;
        let result = ThreadLifecycleRuntime::shutdown_live_thread(state.as_ref(), agent_id).await;
        let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), agent_id).await;
        self.state.release_spawned_thread(agent_id);
        result
    }

    /// Mark `agent_id` as explicitly closed in persisted spawn-edge state, then shut down the
    /// agent and any live descendants reached from the in-memory tree.
    pub(crate) async fn close_agent(&self, agent_id: ThreadId) -> CodexResult<String> {
        let mut claimed_thread_ids = vec![agent_id];
        claimed_thread_ids.extend(self.live_thread_spawn_descendants(agent_id).await?);
        match self.state.begin_agent_subtree_deletion(&claimed_thread_ids) {
            AgentSubtreeDeletionAdmission::Started => {}
            AgentSubtreeDeletionAdmission::AlreadyDeleted
            | AgentSubtreeDeletionAdmission::Conflict => {
                return Err(CodexErr::UnsupportedOperation(format!(
                    "agent `{agent_id}` is already closing, deleting, or unavailable"
                )));
            }
        }
        if let Err(err) = self
            .stabilize_closing_agent_subtree(agent_id, &mut claimed_thread_ids)
            .await
        {
            self.state
                .cancel_agent_subtree_deletion(&claimed_thread_ids);
            return Err(err);
        }
        let result = async {
            let state = self.upgrade()?;
            let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
                CodexErr::UnsupportedOperation(
                    "closing an agent requires persisted thread state".to_string(),
                )
            })?;
            let transitioned = state_db_ctx
                .transition_thread_spawn_edge_status(
                    agent_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                    DirectionalThreadSpawnEdgeStatus::Closed,
                )
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to durably close agent {agent_id} spawn edge: {err}"
                    ))
                })?;
            if !transitioned {
                return Err(CodexErr::UnsupportedOperation(format!(
                    "agent `{agent_id}` does not have an open persisted spawn edge"
                )));
            }
            self.stabilize_closing_agent_subtree(agent_id, &mut claimed_thread_ids)
                .await?;
            let descendant_ids = claimed_thread_ids
                .iter()
                .copied()
                .filter(|thread_id| *thread_id != agent_id)
                .collect::<Vec<_>>();
            match self
                .shutdown_agent_tree_with_descendants(agent_id, descendant_ids)
                .await
            {
                Ok(result) => Ok(result),
                Err(CodexErr::ThreadNotFound(_) | CodexErr::InternalAgentDied) => {
                    self.state.release_spawned_thread(agent_id);
                    Ok(agent_id.to_string())
                }
                Err(err) => Err(err),
            }
        }
        .await;
        self.state
            .cancel_agent_subtree_deletion(&claimed_thread_ids);
        result
    }

    async fn stabilize_closing_agent_subtree(
        &self,
        agent_id: ThreadId,
        claimed_thread_ids: &mut Vec<ThreadId>,
    ) -> CodexResult<()> {
        loop {
            let mut stabilized_thread_ids = vec![agent_id];
            stabilized_thread_ids.extend(self.live_thread_spawn_descendants(agent_id).await?);
            let claimed = claimed_thread_ids.iter().copied().collect::<HashSet<_>>();
            if stabilized_thread_ids
                .iter()
                .all(|thread_id| claimed.contains(thread_id))
            {
                return Ok(());
            }
            match self
                .state
                .extend_agent_subtree_deletion(claimed_thread_ids, &stabilized_thread_ids)
            {
                AgentSubtreeDeletionAdmission::Started => {
                    claimed_thread_ids.extend(
                        stabilized_thread_ids
                            .into_iter()
                            .filter(|thread_id| !claimed.contains(thread_id)),
                    );
                }
                AgentSubtreeDeletionAdmission::AlreadyDeleted
                | AgentSubtreeDeletionAdmission::Conflict => {
                    return Err(CodexErr::UnsupportedOperation(format!(
                        "agent `{agent_id}` close conflicts with a concurrent subtree change"
                    )));
                }
            }
        }
    }

    pub(crate) async fn delete_agent_subtree(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<AgentSubtreeDeleteResult> {
        let delete_started = std::time::Instant::now();
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Err(CodexErr::UnsupportedOperation(
                "agent deletion requires persisted thread state".to_string(),
            ));
        };
        match state_db_ctx
            .get_agent_deletion_state(agent_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to read deletion state for agent {agent_id}: {err}"
                ))
            })? {
            Some(AgentDeletionState::Deleted) => {
                return Ok(AgentSubtreeDeleteResult {
                    outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                    thread_ids: Vec::new(),
                });
            }
            Some(AgentDeletionState::Deleting | AgentDeletionState::Blocked) => {
                return Err(CodexErr::UnsupportedOperation(
                    "agent deletion is already in progress or blocked after a failed rollback"
                        .to_string(),
                ));
            }
            None => {}
        }
        if self.state.agent_is_deleted(agent_id) {
            state_db_ctx
                .set_agent_subtree_deletion_state(&[agent_id], AgentDeletionState::Deleted)
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to persist completed deletion for agent {agent_id}: {err}"
                    ))
                })?;
            return Ok(AgentSubtreeDeleteResult {
                outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                thread_ids: Vec::new(),
            });
        }
        if self.state.agent_is_deleting(agent_id) {
            return Err(CodexErr::UnsupportedOperation(
                "agent deletion is already in progress or blocked after a failed rollback"
                    .to_string(),
            ));
        }
        let live_parent = self.live_agent_directory_tree_facts(agent_id).await.0;
        let persisted_parent = state_db_ctx
            .find_thread_spawn_parent(agent_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to resolve persisted parent for agent {agent_id}: {err}"
                ))
            })?;
        let persisted_thread_exists = state_db_ctx
            .get_thread(agent_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to read persisted metadata for agent {agent_id}: {err}"
                ))
            })?
            .is_some();
        let Some(parent_thread_id) = live_parent.or(persisted_parent) else {
            if !persisted_thread_exists
                && self.external_agents.get(agent_id).is_none()
                && self.state.agent_metadata_for_thread(agent_id).is_none()
            {
                return Ok(AgentSubtreeDeleteResult {
                    outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                    thread_ids: Vec::new(),
                });
            }
            return Err(CodexErr::UnsupportedOperation(
                "root and standalone threads cannot be deleted through agent/delete".to_string(),
            ));
        };

        let initially_claimed_thread_ids = self.list_agent_subtree_thread_ids(agent_id).await?;
        match state_db_ctx
            .begin_agent_subtree_deletion(&initially_claimed_thread_ids)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to claim persisted agent subtree {agent_id} for deletion: {err}"
                ))
            })? {
            AgentDeletionAdmission::Started => {}
            AgentDeletionAdmission::AlreadyDeleted => {
                return Ok(AgentSubtreeDeleteResult {
                    outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                    thread_ids: Vec::new(),
                });
            }
            AgentDeletionAdmission::Conflict => {
                return Err(CodexErr::UnsupportedOperation(
                    "agent deletion conflicts with an in-progress or blocked subtree deletion"
                        .to_string(),
                ));
            }
        }
        let claim_ms = delete_started.elapsed().as_secs_f64() * 1000.0;
        let stabilize_started = std::time::Instant::now();
        let thread_ids = self.list_agent_subtree_thread_ids(agent_id).await?;
        match state_db_ctx
            .extend_agent_subtree_deletion(&initially_claimed_thread_ids, &thread_ids)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to stabilize persisted agent subtree {agent_id} for deletion: {err}"
                ))
            })? {
            AgentDeletionAdmission::Started => {}
            AgentDeletionAdmission::AlreadyDeleted | AgentDeletionAdmission::Conflict => {
                state_db_ctx
                    .clear_agent_subtree_deletion(&initially_claimed_thread_ids)
                    .await
                    .map_err(|err| {
                        CodexErr::Fatal(format!(
                            "failed to release unstable deletion claim for agent {agent_id}: {err}"
                        ))
                    })?;
                return Err(CodexErr::UnsupportedOperation(
                    "agent deletion conflicts with a concurrent subtree change".to_string(),
                ));
            }
        }
        match self.state.begin_agent_subtree_deletion(&thread_ids) {
            AgentSubtreeDeletionAdmission::Started => {}
            AgentSubtreeDeletionAdmission::AlreadyDeleted => {
                state_db_ctx
                    .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Deleted)
                    .await
                    .map_err(|err| {
                        CodexErr::Fatal(format!(
                            "failed to persist completed deletion for agent {agent_id}: {err}"
                        ))
                    })?;
                return Ok(AgentSubtreeDeleteResult {
                    outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                    thread_ids: Vec::new(),
                });
            }
            AgentSubtreeDeletionAdmission::Conflict => {
                state_db_ctx
                    .clear_agent_subtree_deletion(&thread_ids)
                    .await
                    .map_err(|err| {
                        CodexErr::Fatal(format!(
                            "failed to release persisted deletion claim for agent {agent_id}: {err}"
                        ))
                    })?;
                return Err(CodexErr::UnsupportedOperation(
                    "agent deletion conflicts with an in-progress or blocked subtree deletion"
                        .to_string(),
                ));
            }
        }

        let stabilize_ms = stabilize_started.elapsed().as_secs_f64() * 1000.0;
        let mut shutdown_ms = 0.0;
        let mut archive_ms = 0.0;
        let mut finalize_ms = 0.0;
        let mut pending_cleanup_ms = 0.0;
        let mut newly_archived_thread_ids = Vec::new();
        let mut previous_subscription_counts = HashMap::new();
        let mut archive_step_failed = false;
        let delete_result = async {
            for thread_id in thread_ids.iter().rev().copied() {
                let phase_started = std::time::Instant::now();
                let shutdown = self.shutdown_live_agent_record_for_delete(thread_id).await;
                let elapsed_ms = phase_started.elapsed().as_secs_f64() * 1000.0;
                shutdown_ms += elapsed_ms;
                if elapsed_ms >= 200.0 {
                    warn!(%agent_id, %thread_id, phase = "shutdown", elapsed_ms, "slow agent deletion child phase");
                }
                match shutdown {
                    Ok(_) => {}
                    Err(err) if should_ignore_descendant_shutdown_error(&err) => {}
                    Err(err) => return Err(err),
                }
                previous_subscription_counts.insert(
                    thread_id,
                    state.active_event_subscriptions().active_count(thread_id),
                );
                state
                    .active_event_subscriptions()
                    .set_active_count(thread_id, 0);
            }
            // Each child rollout is archived independently, so archive a bounded
            // number of children concurrently. Every result is still collected:
            // the whole subtree only succeeds when all children archive, and any
            // failure must roll back every child that did archive.
            let archive_phase_started = std::time::Instant::now();
            let mut archive_results = futures::stream::iter(
                thread_ids.iter().rev().copied().enumerate(),
            )
                .map(|(index, thread_id)| {
                    let state = Arc::clone(&state);
                    async move {
                        let phase_started = std::time::Instant::now();
                        let archive = state.archive_thread_for_agent_delete(thread_id).await;
                        let elapsed_ms = phase_started.elapsed().as_secs_f64() * 1000.0;
                        (index, thread_id, archive, elapsed_ms)
                    }
                })
                .buffer_unordered(AGENT_DELETE_ARCHIVE_CONCURRENCY)
                .collect::<Vec<_>>()
                .await;
            archive_ms = archive_phase_started.elapsed().as_secs_f64() * 1000.0;
            // Keep rollback order deterministic: replay the per-child outcomes
            // in the same reverse-subtree order the serial loop used.
            archive_results.sort_by_key(|(index, _, _, _)| *index);
            let mut archive_error = None;
            for (_, thread_id, archive, elapsed_ms) in archive_results {
                if elapsed_ms >= 200.0 {
                    warn!(%agent_id, %thread_id, phase = "archive", elapsed_ms, "slow agent deletion child phase");
                }
                match archive {
                    Ok(true) => newly_archived_thread_ids.push(thread_id),
                    Ok(false) => {}
                    Err(err) => {
                        archive_step_failed = true;
                        archive_error.get_or_insert(err);
                    }
                }
            }
            if let Some(err) = archive_error {
                return Err(err);
            }
            let phase_started = std::time::Instant::now();
            let finalized = state_db_ctx
                .delete_thread_subtree(&thread_ids)
                .await;
            finalize_ms = phase_started.elapsed().as_secs_f64() * 1000.0;
            finalized
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to delete persisted agent subtree {agent_id}: {err}"
                    ))
                })?;
            let phase_started = std::time::Instant::now();
            if let Ok(parent_thread) = state.get_thread(parent_thread_id).await {
                parent_thread
                    .codex
                    .session
                    .clear_child_completion_pending_input(agent_id)
                    .await;
            }
            self.state.finish_agent_subtree_deletion(&thread_ids);
            pending_cleanup_ms = phase_started.elapsed().as_secs_f64() * 1000.0;
            Ok(AgentSubtreeDeleteResult {
                outcome: AgentSubtreeDeleteOutcome::Deleted,
                thread_ids: thread_ids.clone(),
            })
        }
        .await;

        let rollback_started = std::time::Instant::now();
        if delete_result.is_err() {
            let mut rollback_failed = archive_step_failed;
            for thread_id in newly_archived_thread_ids.iter().rev().copied() {
                if let Err(err) = state
                    .unarchive_thread_after_failed_agent_delete(thread_id)
                    .await
                {
                    rollback_failed = true;
                    warn!(
                        "failed to roll back archived thread {thread_id} after agent deletion failure: {err}"
                    );
                }
            }
            if rollback_failed {
                if let Err(err) = state_db_ctx
                    .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Blocked)
                    .await
                {
                    warn!(
                        "failed to persist blocked deletion state for agent {agent_id}; durable deleting state remains: {err}"
                    );
                }
            } else {
                match state_db_ctx.clear_agent_subtree_deletion(&thread_ids).await {
                    Ok(()) => {
                        for (thread_id, active_count) in previous_subscription_counts {
                            state
                                .active_event_subscriptions()
                                .set_active_count(thread_id, active_count);
                        }
                        self.state.cancel_agent_subtree_deletion(&thread_ids);
                    }
                    Err(err) => warn!(
                        "failed to clear durable deletion state for agent {agent_id}; keeping subtree unavailable: {err}"
                    ),
                }
            }
        }
        let total_ms = delete_started.elapsed().as_secs_f64() * 1000.0;
        // Tests expose short isolated baselines; installed runtimes emit only
        // slow summaries. No user history or request payload is logged.
        if cfg!(test) || total_ms >= 200.0 {
            warn!(
                %agent_id,
                target_count = thread_ids.len(),
                success = delete_result.is_ok(),
                total_ms,
                claim_ms,
                stabilize_ms,
                shutdown_ms,
                archive_ms,
                finalize_ms,
                pending_cleanup_ms,
                rollback_ms = rollback_started.elapsed().as_secs_f64() * 1000.0,
                "agent deletion timing"
            );
        }
        delete_result
    }

    /// Shut down `agent_id` and any live descendants reachable from the in-memory spawn tree.
    #[cfg(test)]
    async fn shutdown_agent_tree(&self, agent_id: ThreadId) -> CodexResult<String> {
        let descendant_ids = self.live_thread_spawn_descendants(agent_id).await?;
        self.shutdown_agent_tree_with_descendants(agent_id, descendant_ids)
            .await
    }

    async fn shutdown_agent_tree_with_descendants(
        &self,
        agent_id: ThreadId,
        descendant_ids: Vec<ThreadId>,
    ) -> CodexResult<String> {
        let result = self.shutdown_live_agent_record(agent_id).await;
        for descendant_id in descendant_ids {
            match self.shutdown_live_agent_record(descendant_id).await {
                Ok(_) => {}
                Err(err) if should_ignore_descendant_shutdown_error(&err) => {}
                Err(err) => return Err(err),
            }
        }
        result
    }

    async fn shutdown_live_agent_record(&self, agent_id: ThreadId) -> CodexResult<String> {
        if self.external_agents.get(agent_id).is_some() {
            let shutdown_run = self.external_agents.shutdown_and_remove(agent_id);
            let state = self.upgrade().ok();
            if let Some(state) = state.as_ref() {
                let agent_status = shutdown_run
                    .as_ref()
                    .map(|run| run.status.clone())
                    .unwrap_or(AgentStatus::Shutdown);
                state
                    .update_external_live_thread_status(agent_id, agent_status.clone())
                    .await;
                state.notify_thread_status_changed_with_status(agent_id, Some(agent_status));
            }
            let live_thread = shutdown_run
                .as_ref()
                .and_then(|run| run.live_thread.clone());
            self.persist_external_terminal_status_to_live_thread(
                agent_id,
                None,
                &AgentStatus::Shutdown,
                live_thread,
            )
            .await;
            if let Some(state) = state.as_ref() {
                let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), agent_id).await;
            }
            self.state.release_spawned_thread(agent_id);
            return Ok(agent_id.to_string());
        }

        self.shutdown_live_agent(agent_id).await
    }

    async fn shutdown_live_agent_record_for_delete(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<String> {
        if self.external_agents.get(agent_id).is_some() {
            let shutdown_run = self.external_agents.shutdown_and_remove(agent_id);
            let state = self.upgrade().ok();
            if let Some(state) = state.as_ref() {
                let agent_status = shutdown_run
                    .as_ref()
                    .map(|run| run.status.clone())
                    .unwrap_or(AgentStatus::Shutdown);
                state
                    .update_external_live_thread_status(agent_id, agent_status.clone())
                    .await;
                state.notify_thread_status_changed_with_status(agent_id, Some(agent_status));
                let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), agent_id).await;
            }
            return Ok(agent_id.to_string());
        }

        let state = self.upgrade()?;
        let result = state.shutdown_live_thread_for_agent_delete(agent_id).await;
        let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), agent_id).await;
        result
    }

    async fn cleanup_rejected_spawn(&self, thread_id: ThreadId) {
        let Ok(state) = self.upgrade() else {
            return;
        };
        match self.shutdown_live_agent_record_for_delete(thread_id).await {
            Ok(_) => {}
            Err(err) if should_ignore_descendant_shutdown_error(&err) => {}
            Err(err) => warn!("failed to shutdown rejected spawned thread {thread_id}: {err}"),
        }
        state
            .active_event_subscriptions()
            .set_active_count(thread_id, 0);
        match state.archive_thread_for_agent_delete(thread_id).await {
            Ok(_) => {
                if let Some(state_db_ctx) = state.thread_state_runtime()
                    && let Err(err) = state_db_ctx.delete_thread_subtree(&[thread_id]).await
                {
                    warn!(
                        "failed to finalize durable cleanup for rejected spawned thread {thread_id}; blocked tombstone remains: {err}"
                    );
                }
            }
            Err(err) => warn!(
                "failed to archive rejected spawned thread {thread_id}; blocked tombstone remains: {err}"
            ),
        }
        self.state.release_spawned_thread(thread_id);
    }

    #[cfg(test)]
    async fn pause_resume_before_registration_for_test(&self) {
        let hook = self
            .resume_before_registration_hook
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(hook) = hook else {
            return;
        };
        if let Some(materialized_tx) = hook
            .materialized_tx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = materialized_tx.send(());
        }
        let continue_rx = hook.continue_rx.lock().await.take();
        if let Some(continue_rx) = continue_rx {
            let _ = continue_rx.await;
        }
    }

    /// Fetch the last known status for `agent_id`, returning `NotFound` when unavailable.
    pub(crate) async fn get_status(&self, agent_id: ThreadId) -> AgentStatus {
        if self.is_agent_unavailable(agent_id).await {
            return AgentStatus::NotFound;
        }
        if let Some(run) = self.external_agents.get(agent_id) {
            return run.status;
        }
        let Ok(state) = self.upgrade() else {
            // No agent available if upgrade fails.
            return AgentStatus::NotFound;
        };
        ThreadLifecycleRuntime::live_thread_agent_status(state.as_ref(), agent_id)
            .await
            .unwrap_or(AgentStatus::NotFound)
    }

    async fn complete_external_agent(&self, thread_id: ThreadId, status: AgentStatus) {
        if self.is_agent_unavailable(thread_id).await {
            return;
        }
        let Some(run) = self
            .external_agents
            .set_terminal_status_if_active(thread_id, status)
        else {
            return;
        };
        let Ok(state) = self.upgrade() else {
            return;
        };
        state
            .update_external_live_thread_status(thread_id, run.status.clone())
            .await;
        state.notify_thread_status_changed_with_status(thread_id, Some(run.status.clone()));
        let Some(communication) = completion_communication(&run) else {
            return;
        };
        let parent_thread_id = run.parent_thread_id;
        if self.external_agents.get(parent_thread_id).is_some() {
            if let Err(err) = self
                .send_inter_agent_communication(parent_thread_id, communication)
                .await
            {
                warn!(
                    "failed to notify external parent thread {parent_thread_id} of external agent status: {err}"
                );
            }
            return;
        }
        if let Err(err) = state
            .submit_live_thread_op(
                parent_thread_id,
                Op::InterAgentCommunication { communication },
            )
            .await
        {
            warn!(
                "failed to notify parent thread {parent_thread_id} of external agent status: {err}"
            );
        }
    }

    pub(crate) async fn dispatch_external_tool_call(
        &self,
        sender_thread_id: ThreadId,
        call: ExternalToolCall,
    ) -> ExternalToolResult {
        let sender = {
            let Some(sender_run) = self.external_agents.get(sender_thread_id) else {
                return ExternalToolResult::error(
                    call.id,
                    "agent_not_found",
                    "external sender is not registered",
                );
            };
            external_tool_context(&sender_run)
        };
        match self.dispatch_external_tool_call_inner(sender, &call).await {
            Ok(result) => ExternalToolResult::ok(call.id, result),
            Err(err) => ExternalToolResult::error(call.id, "tool_error", err.to_string()),
        }
    }

    async fn dispatch_external_tool_call_inner(
        &self,
        sender: ExternalToolContext,
        call: &ExternalToolCall,
    ) -> Result<serde_json::Value, FunctionCallError> {
        match call.tool {
            ExternalToolName::ListExternalAgents => {
                let args: ExternalListAgentsArgs = parse_external_arguments(&call.arguments)?;
                let source = if is_external_root_sender(&sender) {
                    SessionSource::Unknown
                } else {
                    external_session_source_for(
                        sender.parent_thread_id,
                        sender.depth,
                        sender.agent_path.clone(),
                        sender.provider,
                    )
                };
                let agents = self
                    .list_agents(sender.thread_id, &source, args.path_prefix.as_deref())
                    .await
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                serde_json::to_value(codex_agent_runtime::ListAgentsToolResult { agents })
                    .map_err(|err| FunctionCallError::Fatal(err.to_string()))
            }
            ExternalToolName::ReadExternalAgent => {
                let args: ExternalReadAgentArgs = parse_external_arguments(&call.arguments)?;
                let receiver_thread_id = self
                    .resolve_external_read_target(&sender, &args.target)
                    .await?;
                let agent = self
                    .read_resolved_agent(receiver_thread_id)
                    .await
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                serde_json::to_value(codex_agent_runtime::ReadAgentToolResult { agent })
                    .map_err(|err| FunctionCallError::Fatal(err.to_string()))
            }
            ExternalToolName::FollowupExternalTask => {
                let args: ExternalFollowupTaskArgs = parse_external_arguments(&call.arguments)?;
                let prompt = external_followup_message_content(&args.content)?;
                let receiver_thread_id = self
                    .resolve_external_live_target(&sender, &args.target, "follow up to")
                    .await?;
                if is_external_root_sender(&sender) && receiver_thread_id == sender.thread_id {
                    return Err(FunctionCallError::RespondToModel(
                        "root external agents cannot follow up to themselves".to_string(),
                    ));
                }
                let receiver_agent = self
                    .state
                    .agent_metadata_for_thread(receiver_thread_id)
                    .or_else(|| {
                        self.external_agents
                            .get(receiver_thread_id)
                            .map(|run| external_metadata(&run))
                    })
                    .unwrap_or_default();
                let receiver_agent_path = receiver_agent.agent_path.clone().ok_or_else(|| {
                    FunctionCallError::RespondToModel(
                        "target agent is missing an agent_path".to_string(),
                    )
                })?;
                let communication = InterAgentCommunication::new(
                    sender.agent_path.clone(),
                    receiver_agent_path,
                    Vec::new(),
                    prompt,
                    InterAgentOperation::FollowupTask,
                )
                .with_content_parts(args.content)
                .with_thread_ids(sender.thread_id, receiver_thread_id)
                .with_trigger_turn(true);
                self.send_inter_agent_communication(receiver_thread_id, communication)
                    .await
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                Ok(json!({ "delivered": true }))
            }
            ExternalToolName::SpawnExternalAgent => {
                let args: ExternalSpawnAgentArgs = parse_external_arguments(&call.arguments)?;
                if matches!(args.provider, SpawnAgentProvider::Native) {
                    return Err(FunctionCallError::RespondToModel(
                        "spawn_external_agent requires an external provider".to_string(),
                    ));
                }
                let mut config = sender.spawn_config.clone().ok_or_else(|| {
                    FunctionCallError::RespondToModel(
                        "external sender cannot spawn children without spawn config".to_string(),
                    )
                })?;
                config.cwd = args.cwd;
                let child_depth = sender.depth.saturating_add(1);
                let spawn_source = thread_spawn_source(
                    sender.thread_id,
                    &external_session_source_for(
                        sender.parent_thread_id,
                        sender.depth,
                        sender.agent_path.clone(),
                        sender.provider,
                    ),
                    child_depth,
                    None,
                    Some(args.task_name),
                )
                .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                let spawned = self
                    .spawn_external_agent_with_metadata_sync(
                        config,
                        args.provider,
                        args.message,
                        spawn_source,
                        SpawnAgentOptions {
                            environments: None,
                            agent_mode: AgentMode::default(),
                        },
                    )
                    .await
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                Ok(json!({
                    "task_name": spawned
                        .metadata
                        .agent_path
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| spawned.thread_id.to_string()),
                    "provider": provider_label(args.provider),
                }))
            }
            ExternalToolName::CloseExternalAgent => {
                let args: ExternalCloseAgentArgs = parse_external_arguments(&call.arguments)?;
                let target = self
                    .resolve_external_live_target(&sender, &args.target, "close")
                    .await?;
                if is_external_root_sender(&sender) && target == sender.thread_id {
                    return Err(FunctionCallError::RespondToModel(
                        "root external agents cannot close themselves with close_external_agent"
                            .to_string(),
                    ));
                }
                let previous_status = self.get_status(target).await;
                self.close_agent(target)
                    .await
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
                Ok(json!({ "previous_status": previous_status }))
            }
            ExternalToolName::PollExternalEvent => {
                let _args: ExternalPollEventArgs = parse_external_arguments(&call.arguments)?;
                let result = self
                    .external_agents
                    .poll_event(
                        sender.thread_id,
                        thread_service_api::ThreadPollEventRequest {
                            initial_timeout_ms: None,
                            hard_cap_timeout_ms: None,
                        },
                    )
                    .await
                    .map_err(FunctionCallError::RespondToModel)?;
                serde_json::to_value(result)
                    .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))
            }
        }
    }

    async fn resolve_external_live_target(
        &self,
        sender: &ExternalToolContext,
        target: &str,
        action: &str,
    ) -> Result<ThreadId, FunctionCallError> {
        let agent_path = resolve_agent_reference_path(&sender.agent_path, target)
            .map_err(FunctionCallError::RespondToModel)?;
        if is_external_root_sender(sender) && agent_path == sender.agent_path {
            return Ok(sender.thread_id);
        }

        let current_session_source = external_tool_directory_session_source(sender);
        let resolution = self
            .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
                current_thread_id: sender.thread_id,
                current_session_source,
                agent_reference: target.to_string(),
            })
            .await
            .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
        match resolution {
            AgentReferenceResolution::Live { thread_id } => Ok(thread_id),
            AgentReferenceResolution::PersistedExternalReadOnly { agent_path, .. } => {
                Err(FunctionCallError::RespondToModel(format!(
                    "external agent `{agent_path}` is persisted and read-only; cannot {action} it"
                )))
            }
            AgentReferenceResolution::PersistedNative { agent_path, .. } => {
                Err(FunctionCallError::RespondToModel(format!(
                    "agent `{agent_path}` is persisted and cannot be restored through external tools"
                )))
            }
            AgentReferenceResolution::PersistedNativeRoot { agent_path, .. } => {
                Err(FunctionCallError::RespondToModel(format!(
                    "agent `{agent_path}` is persisted and cannot be restored through external tools"
                )))
            }
            AgentReferenceResolution::Unsupported { message, .. } => {
                Err(FunctionCallError::RespondToModel(message))
            }
            AgentReferenceResolution::NotFound { agent_path } => {
                Err(FunctionCallError::RespondToModel(format!(
                    "unknown external agent target `{agent_path}`"
                )))
            }
        }
    }

    async fn resolve_external_read_target(
        &self,
        sender: &ExternalToolContext,
        target: &str,
    ) -> Result<ThreadId, FunctionCallError> {
        let agent_path = resolve_agent_reference_path(&sender.agent_path, target)
            .map_err(FunctionCallError::RespondToModel)?;
        if is_external_root_sender(sender) && agent_path == sender.agent_path {
            return Ok(sender.thread_id);
        }

        let current_session_source = external_tool_directory_session_source(sender);
        self.resolve_agent_reference_for_read(sender.thread_id, &current_session_source, target)
            .await
            .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))
    }

    /// Returns whether `agent_id` is active according to the same runtime facts
    /// used by thread status: current turn, active event subscriptions, or
    /// non-final lifecycle status.
    pub(crate) async fn agent_thread_is_active(&self, agent_id: ThreadId) -> bool {
        // "Is this child active?" is answered by live facts: a running/pending
        // live agent status, an active turn, or an active event subscription.
        // A live-loaded child therefore never needs its persisted status (the
        // old code skipped it too). A cold child only needs persisted resolution
        // in one narrow case: when it still holds an active event subscription,
        // because a *final* persisted status short-circuits ahead of the
        // subscription check (see normalized_thread_lifecycle_from_inputs). In
        // every other cold case the persisted status is final/interrupted/None
        // and cannot make the child active, so reading the rollout tail there is
        // pure waste. That was the hot path: a spawn tree with dozens of cold
        // children paid a rollout scan per child on each probe.
        if let Some(run) = self.external_agents.get(agent_id) {
            return agent_thread_is_active_from_inputs(AgentThreadActivityInputs {
                manager_available: true,
                active_event_subscription_count: 0,
                thread_found: true,
                has_active_turn: false,
                status: Some(run.status),
            });
        }
        let Ok(state) = self.upgrade() else {
            return agent_thread_is_active_from_inputs(AgentThreadActivityInputs::default());
        };
        let snapshot = state.live_thread_activity_snapshot(agent_id).await;
        // Reproduce the old ordering exactly for the one case where persisted
        // status changes the answer: cold child + active event subscription.
        if snapshot.status.is_none()
            && snapshot.active_event_subscription_count > 0
            && self
                .persisted_final_agent_status(agent_id)
                .await
                .as_ref()
                .is_some_and(is_final)
        {
            return false;
        }
        agent_thread_is_active_from_inputs(AgentThreadActivityInputs {
            manager_available: true,
            active_event_subscription_count: snapshot.active_event_subscription_count,
            thread_found: snapshot.status.is_some(),
            has_active_turn: snapshot.has_active_turn,
            status: snapshot.status,
        })
    }

    pub(crate) async fn direct_agent_children_are_active(&self, agent_id: ThreadId) -> bool {
        // The child-status probe is the expensive part of the post-turn state
        // check: it resolves each open child's lifecycle, which for a native
        // child reads that child's rollout. Measure only this segment, under
        // the existing provider-phase gate so a normal install never reads the
        // clock here. This covers this function alone (external check +
        // open-child enumeration + per-child lifecycle), not the other phases
        // of `view_lifecycle_overlay`.
        let started =
            model_service::performance_timings_enabled().then(std::time::Instant::now);
        if self.external_agents.direct_children_are_active(agent_id) {
            Self::emit_child_status_probe(agent_id, started, "external_children", 0, true);
            return true;
        }
        let Ok(children) = Box::pin(self.open_thread_spawn_children(agent_id)).await else {
            Self::emit_child_status_probe(agent_id, started, "open_children_error", 0, false);
            return false;
        };
        let child_count = children.len();
        // Resolve child lifecycles at a fixed, small concurrency instead of one
        // at a time: each probe may touch SQLite metadata and a child rollout,
        // so a spawn tree with dozens of children serializes that IO. The
        // question is only "is any child active", so the first active child
        // ends the probe; the remaining children never need to be resolved.
        let any_active = any_probe_active_bounded(
            children,
            CHILD_STATUS_PROBE_CONCURRENCY,
            |(thread_id, _)| self.agent_thread_is_active(thread_id),
        )
        .await;
        Self::emit_child_status_probe(agent_id, started, "enumerated", child_count, any_active);
        any_active
    }

    fn emit_child_status_probe(
        agent_id: ThreadId,
        started: Option<std::time::Instant>,
        // Which exit produced this sample. The two early exits do not enumerate
        // open children, so `child_count` is 0 there by construction, not a
        // claim that the thread has no children.
        branch: &'static str,
        child_count: usize,
        any_active: bool,
    ) {
        let Some(started) = started else {
            return;
        };
        // `open_children_error` is a real failure; the other branches are the
        // diagnostic success paths and are logged at INFO.
        macro_rules! emit_child_status_probe {
            ($level:expr) => {
                tracing::event!(
                    target: "app_server.performance",
                    parent: None,
                    $level,
                    event = "child_status_probe",
                    thread_id = %agent_id,
                    branch,
                    child_count,
                    any_active,
                    probe_ms = started.elapsed().as_secs_f64() * 1000.0,
                    "child status probe timing"
                );
            };
        }
        if branch == "open_children_error" {
            emit_child_status_probe!(tracing::Level::WARN);
        } else {
            emit_child_status_probe!(tracing::Level::INFO);
        }
    }

    pub(crate) fn register_session_root(
        &self,
        _current_thread_id: ThreadId,
        _current_session_source: &SessionSource,
    ) {
        // Root-scope project threads may have canonical paths like `/project`.
        // Registering every root session as `/root` would create a second alias
        // for those threads. Legacy `/root` registration is handled when a root
        // thread actually spawns a child and has no canonical metadata.
    }

    pub(crate) fn register_root_scope_agent_metadata(
        &self,
        agent_metadata: AgentMetadata,
    ) -> CodexResult<()> {
        self.state.register_agent_metadata(agent_metadata)
    }

    pub(crate) fn reserve_root_scope_agent_path(
        &self,
        agent_path: &AgentPath,
    ) -> CodexResult<AgentPathReservation> {
        self.state.reserve_agent_path_registration(agent_path)
    }

    pub(crate) async fn ensure_persisted_agent_path_materialization(
        &self,
        agent_path: &AgentPath,
        expected_thread_id: Option<ThreadId>,
    ) -> CodexResult<()> {
        let candidates = self
            .persisted_agent_path_candidates_for_global_path(agent_path)
            .await?;
        if let Some(expected_thread_id) = expected_thread_id {
            if candidates
                .iter()
                .any(|candidate| candidate.target.thread_id == expected_thread_id)
                || candidates.is_empty()
            {
                return Ok(());
            }
        }
        match candidates.len() {
            0 => Ok(()),
            1 => Err(CodexErr::InvalidRequest(format!(
                "agent path `{agent_path}` already belongs to persisted thread {}",
                candidates[0].target.thread_id
            ))),
            _ => Err(self.persisted_agent_path_ambiguity(agent_path, candidates)),
        }
    }

    pub(crate) fn get_agent_metadata(&self, agent_id: ThreadId) -> Option<AgentMetadata> {
        self.state.agent_metadata_for_thread(agent_id)
    }

    pub(crate) async fn is_agent_unavailable(&self, agent_id: ThreadId) -> bool {
        if self.state.agent_is_unavailable(agent_id) {
            return true;
        }
        let Ok(state) = self.upgrade() else {
            return true;
        };
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return false;
        };
        match state_db_ctx.get_agent_deletion_state(agent_id).await {
            Ok(deletion_state) => deletion_state.is_some(),
            Err(err) => {
                warn!(
                    "failed to read durable deletion state for agent {agent_id}; treating it as unavailable: {err}"
                );
                true
            }
        }
    }

    pub(crate) async fn list_live_agent_subtree_thread_ids(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<Vec<ThreadId>> {
        Ok(agent_subtree_thread_ids(
            agent_id,
            self.live_thread_spawn_descendants(agent_id).await?,
        ))
    }

    pub(crate) async fn list_agent_subtree_thread_ids(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<Vec<ThreadId>> {
        let state = self.upgrade()?;
        let mut subtree_thread_ids = vec![agent_id];
        let mut seen_thread_ids = HashSet::from([agent_id]);

        if let Some(state_db_ctx) = state.thread_state_runtime() {
            for descendant_id in state_db_ctx
                .list_thread_spawn_descendants(agent_id)
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!("failed to load thread-spawn descendants: {err}"))
                })?
            {
                if seen_thread_ids.insert(descendant_id) {
                    subtree_thread_ids.push(descendant_id);
                }
            }
        }

        if let Ok(descendant_ids) = self.live_thread_spawn_descendants(agent_id).await {
            for descendant_id in descendant_ids {
                if seen_thread_ids.insert(descendant_id) {
                    subtree_thread_ids.push(descendant_id);
                }
            }
        }

        Ok(subtree_thread_ids)
    }

    pub(crate) async fn get_agent_config_snapshot(
        &self,
        agent_id: ThreadId,
    ) -> Option<ThreadConfigSnapshot> {
        let Ok(state) = self.upgrade() else {
            return None;
        };
        state.live_thread_config_snapshot(agent_id).await.ok()
    }

    pub(crate) fn current_agent_path(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
    ) -> AgentPath {
        current_agent_path_for_session(
            current_session_source,
            self.state
                .agent_metadata_for_thread(current_thread_id)
                .as_ref(),
        )
    }

    pub(crate) async fn resolve_agent_reference(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        config: Option<config_service::Config>,
        agent_reference: &str,
    ) -> CodexResult<ThreadId> {
        let resolution = self
            .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
                current_thread_id,
                current_session_source: current_session_source.clone(),
                agent_reference: agent_reference.to_string(),
            })
            .await?;
        match resolution {
            AgentReferenceResolution::Live { thread_id } => Ok(thread_id),
            AgentReferenceResolution::PersistedExternalReadOnly {
                thread_id,
                agent_path,
            } => {
                self.register_persisted_external_agent_metadata(thread_id, agent_path.as_str())
                    .await?;
                Ok(thread_id)
            }
            AgentReferenceResolution::PersistedNative {
                thread_id,
                parent_thread_id,
                depth,
                agent_path,
            } => {
                let Some(config) = config else {
                    return Err(CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` not found"
                    )));
                };
                let agent_path = AgentPath::try_from(agent_path.as_str()).map_err(|err| {
                    CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored: {err}"
                    ))
                })?;
                let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                    parent_thread_id,
                    depth,
                    agent_path: Some(agent_path.clone()),
                    agent_nickname: None,
                    agent_role: None,
                });
                Box::pin(self.resume_single_agent_from_rollout(config, thread_id, session_source))
                    .await?;
                self.state.agent_id_for_path(&agent_path).ok_or_else(|| {
                    CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored"
                    ))
                })
            }
            AgentReferenceResolution::PersistedNativeRoot {
                thread_id,
                agent_path,
            } => {
                let Some(config) = config else {
                    return Err(CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` not found"
                    )));
                };
                let agent_path = AgentPath::try_from(agent_path.as_str()).map_err(|err| {
                    CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored: {err}"
                    ))
                })?;
                let config = self
                    .config_for_persisted_root_resume(config, thread_id)
                    .await?;
                Box::pin(self.resume_single_agent_from_rollout(
                    config,
                    thread_id,
                    SessionSource::Exec,
                ))
                .await?;
                if self.state.agent_id_for_path(&agent_path) != Some(thread_id) {
                    return Err(CodexErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored"
                    )));
                }
                Ok(thread_id)
            }
            AgentReferenceResolution::Unsupported { message, .. } => {
                Err(CodexErr::UnsupportedOperation(message))
            }
            AgentReferenceResolution::NotFound { agent_path } => Err(
                CodexErr::UnsupportedOperation(format!("agent path `{agent_path}` not found")),
            ),
        }
    }

    pub(crate) async fn resolve_agent_reference_in_directory(
        &self,
        request: AgentReferenceResolutionRequest,
    ) -> CodexResult<AgentReferenceResolution> {
        let current_agent_path = self
            .current_agent_path_with_persisted_metadata(
                request.current_thread_id,
                &request.current_session_source,
            )
            .await;
        let agent_path =
            resolve_agent_reference_path(&current_agent_path, &request.agent_reference)
                .map_err(CodexErr::UnsupportedOperation)?;
        if let Some(thread_id) = self.state.agent_id_for_path(&agent_path) {
            if !self.is_agent_unavailable(thread_id).await
                && self.agent_thread_is_live(thread_id).await
            {
                return Ok(AgentReferenceResolution::Live { thread_id });
            }
        }
        if let Some(thread_id) = self
            .live_directory_thread_id_for_path(
                request.current_thread_id,
                &request.current_session_source,
                &request.agent_reference,
                &agent_path,
            )
            .await?
        {
            return Ok(AgentReferenceResolution::Live { thread_id });
        }
        let target = self
            .persisted_agent_target_for_reference(
                request.current_thread_id,
                &request.current_session_source,
                &request.agent_reference,
                &agent_path,
            )
            .await?;
        let Some(target) = target else {
            return Ok(AgentReferenceResolution::NotFound {
                agent_path: agent_path.to_string(),
            });
        };
        if self.is_agent_unavailable(target.thread_id).await {
            return Ok(AgentReferenceResolution::NotFound {
                agent_path: agent_path.to_string(),
            });
        }
        self.persisted_agent_reference_resolution(&target, &agent_path)
            .await
    }

    async fn persisted_agent_target_for_reference(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_reference: &str,
        agent_path: &AgentPath,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        if agent_reference.starts_with('/') {
            return self
                .persisted_agent_target_for_global_path(agent_path)
                .await;
        }
        let Some(root_thread_id) = self
            .root_thread_id_for_persisted_agent_lookup(current_thread_id, current_session_source)
            .await
        else {
            return Ok(None);
        };
        self.persisted_agent_target_for_path(root_thread_id, agent_path)
            .await
    }

    async fn live_directory_thread_id_for_path(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_reference: &str,
        agent_path: &AgentPath,
    ) -> CodexResult<Option<ThreadId>> {
        // Relative references resolve within the sender's root scope so two roots
        // that both own the same relative path (e.g. `/root/worker`) cannot
        // cross-resolve. Absolute references stay globally addressable.
        let path_prefix = if agent_reference.starts_with('/') {
            agent_path.to_string()
        } else {
            agent_reference.to_string()
        };
        let directory = self
            .list_agent_directory(AgentDirectoryListRequest {
                current_thread_id,
                current_session_source: current_session_source.clone(),
                path_prefix: Some(path_prefix),
            })
            .await?;
        Ok(directory.entries.into_iter().find_map(|entry| {
            let is_live = matches!(
                entry.source,
                AgentDirectoryEntrySource::NativeLive | AgentDirectoryEntrySource::ExternalLive
            );
            if is_live && entry.agent_path.as_deref() == Some(agent_path.as_str()) {
                Some(entry.thread_id)
            } else {
                None
            }
        }))
    }

    pub(crate) async fn resolve_agent_thread_id(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        config: Option<config_service::Config>,
        target_thread_id: ThreadId,
    ) -> CodexResult<ThreadId> {
        if self.is_agent_unavailable(target_thread_id).await {
            return Err(CodexErr::ThreadNotFound(target_thread_id));
        }
        let state = self.upgrade()?;
        if state
            .live_thread_config_snapshot(target_thread_id)
            .await
            .is_ok()
        {
            return Ok(target_thread_id);
        }

        let Some(target) = self
            .persisted_agent_target_for_thread_id(
                current_thread_id,
                current_session_source,
                target_thread_id,
            )
            .await?
        else {
            return Err(CodexErr::ThreadNotFound(target_thread_id));
        };

        if let Some(config) = config {
            let Some((parent_thread_id, depth)) = target.subagent_tree_facts() else {
                return Ok(target_thread_id);
            };
            let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            });
            Box::pin(self.resume_single_agent_from_rollout(
                config,
                target.thread_id,
                session_source,
            ))
            .await?;
        }

        Ok(target_thread_id)
    }

    pub(crate) async fn resolve_open_agent_target_for_close(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        target: &str,
    ) -> CodexResult<(ThreadId, AgentMetadata)> {
        let (persisted_target, expected_agent_path) =
            if let Ok(target_thread_id) = ThreadId::from_string(target) {
                (
                    self.persisted_agent_target_for_thread_id(
                        current_thread_id,
                        current_session_source,
                        target_thread_id,
                    )
                    .await?,
                    None,
                )
            } else {
                let current_agent_path = self
                    .current_agent_path_with_persisted_metadata(
                        current_thread_id,
                        current_session_source,
                    )
                    .await;
                let agent_path = resolve_agent_reference_path(&current_agent_path, target)
                    .map_err(CodexErr::UnsupportedOperation)?;
                (
                    self.persisted_agent_target_for_reference(
                        current_thread_id,
                        current_session_source,
                        target,
                        &agent_path,
                    )
                    .await?,
                    Some(agent_path),
                )
            };
        let Some(persisted_target) = persisted_target else {
            return Err(CodexErr::UnsupportedOperation(format!(
                "agent target `{target}` is not a visible agent with an open persisted spawn edge"
            )));
        };
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            CodexErr::UnsupportedOperation(
                "closing an agent requires persisted thread state".to_string(),
            )
        })?;
        let metadata = state_db_ctx
            .get_thread(persisted_target.thread_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to load persisted metadata for close target {}: {err}",
                    persisted_target.thread_id
                ))
            })?
            .and_then(|metadata| {
                persisted_agent_metadata_from_state_metadata(persisted_target.thread_id, &metadata)
            })
            .ok_or_else(|| {
                CodexErr::UnsupportedOperation(format!(
                    "agent target `{target}` is missing valid persisted agent metadata"
                ))
            })?;
        if let Some(expected_agent_path) = expected_agent_path
            && metadata.agent_path.as_ref() != Some(&expected_agent_path)
        {
            return Err(CodexErr::UnsupportedOperation(format!(
                "agent target `{target}` changed persisted path during close resolution"
            )));
        }
        Ok((persisted_target.thread_id, metadata))
    }

    async fn persisted_agent_reference_resolution(
        &self,
        target: &PersistedAgentTarget,
        agent_path: &AgentPath,
    ) -> CodexResult<AgentReferenceResolution> {
        let state = self.upgrade()?;
        let stored_thread = state
            .read_stored_thread(ReadThreadParams {
                thread_id: target.thread_id,
                include_archived: true,
                include_history: true,
            })
            .await?;
        let eligibility = external_live_restore_eligibility(&stored_thread);
        if !eligibility.is_external() {
            let Some((parent_thread_id, depth)) = target.subagent_tree_facts() else {
                return Ok(AgentReferenceResolution::PersistedNativeRoot {
                    thread_id: target.thread_id,
                    agent_path: agent_path.to_string(),
                });
            };
            return Ok(AgentReferenceResolution::PersistedNative {
                thread_id: target.thread_id,
                parent_thread_id,
                depth,
                agent_path: agent_path.to_string(),
            });
        }

        match eligibility {
            ExternalLiveRestoreEligibility::TerminalReadOnly => {}
            ExternalLiveRestoreEligibility::RunningNoDescriptor => {
                return Ok(AgentReferenceResolution::Unsupported {
                    agent_path: agent_path.to_string(),
                    message: format!(
                        "external agent `{}` was interrupted after restart and cannot reconnect to its external provider session because no reconnect descriptor was persisted",
                        agent_path.as_str()
                    ),
                });
            }
            ExternalLiveRestoreEligibility::RunningDescriptorPresentRestoreDisabled {
                provider,
                plan,
            } => {
                let support = external_restore_plan_support(&provider, &plan);
                return Ok(AgentReferenceResolution::Unsupported {
                    agent_path: agent_path.to_string(),
                    message: format!(
                        "external agent `{}` was interrupted after restart; reconnect descriptor is present but external live restore is disabled: {}",
                        agent_path.as_str(),
                        support.diagnostic(),
                    ),
                });
            }
            ExternalLiveRestoreEligibility::RunningReconnectable { .. } => {
                return Ok(AgentReferenceResolution::Unsupported {
                    agent_path: agent_path.to_string(),
                    message: format!(
                        "external agent `{}` has reconnect facts but external live restore is not implemented",
                        agent_path.as_str()
                    ),
                });
            }
            ExternalLiveRestoreEligibility::NotExternal => {
                let Some((parent_thread_id, depth)) = target.subagent_tree_facts() else {
                    return Ok(AgentReferenceResolution::PersistedNativeRoot {
                        thread_id: target.thread_id,
                        agent_path: agent_path.to_string(),
                    });
                };
                return Ok(AgentReferenceResolution::PersistedNative {
                    thread_id: target.thread_id,
                    parent_thread_id,
                    depth,
                    agent_path: agent_path.to_string(),
                });
            }
        }

        Ok(AgentReferenceResolution::PersistedExternalReadOnly {
            thread_id: target.thread_id,
            agent_path: agent_path.to_string(),
        })
    }

    async fn register_persisted_external_agent_metadata(
        &self,
        thread_id: ThreadId,
        agent_path: &str,
    ) -> CodexResult<()> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Err(CodexErr::UnsupportedOperation(format!(
                "external agent `{agent_path}` is missing persisted agent metadata"
            )));
        };
        let Some(agent_metadata) = self
            .persisted_agent_metadata(thread_id, state_db_ctx.as_ref())
            .await
        else {
            return Err(CodexErr::UnsupportedOperation(format!(
                "external agent `{agent_path}` is missing persisted agent metadata"
            )));
        };
        self.state.register_agent_metadata(agent_metadata)
    }

    async fn persisted_agent_target_for_thread_id(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        target_thread_id: ThreadId,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        let Some(root_thread_id) = self
            .root_thread_id_for_persisted_agent_lookup(current_thread_id, current_session_source)
            .await
        else {
            return Ok(None);
        };
        if target_thread_id == root_thread_id {
            return Ok(None);
        }
        self.persisted_agent_target_for_thread_id_from_root(root_thread_id, target_thread_id)
            .await
    }

    async fn persisted_agent_target_for_thread_id_from_root(
        &self,
        root_thread_id: ThreadId,
        target_thread_id: ThreadId,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(None);
        };
        let mut queue = VecDeque::from([(root_thread_id, 0)]);
        let mut seen = HashSet::from([root_thread_id]);
        while let Some((parent_thread_id, parent_depth)) = queue.pop_front() {
            let child_ids = state_db_ctx
                .list_thread_spawn_children_with_status(
                    parent_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to load persisted thread-spawn children: {err}"
                    ))
                })?;
            for child_thread_id in child_ids {
                if !seen.insert(child_thread_id) {
                    continue;
                }
                let depth = parent_depth + 1;
                let child_metadata = state_db_ctx
                    .get_thread(child_thread_id)
                    .await
                    .ok()
                    .flatten();
                if child_thread_id == target_thread_id {
                    let Some(metadata) = child_metadata.as_ref() else {
                        return Err(CodexErr::UnsupportedOperation(format!(
                            "agent thread `{target_thread_id}` is missing persisted agent metadata"
                        )));
                    };
                    if metadata.archived_at.is_some() {
                        return Err(CodexErr::UnsupportedOperation(format!(
                            "agent thread `{target_thread_id}` is archived"
                        )));
                    }
                    if persisted_agent_metadata_from_state_metadata(child_thread_id, metadata)
                        .is_none()
                    {
                        return Err(CodexErr::UnsupportedOperation(format!(
                            "agent thread `{target_thread_id}` is missing persisted agent metadata"
                        )));
                    }
                    return Ok(Some(PersistedAgentTarget {
                        thread_id: child_thread_id,
                        parent_thread_id: Some(parent_thread_id),
                        depth: Some(depth),
                    }));
                }
                let Some(metadata) = child_metadata else {
                    continue;
                };
                if metadata.archived_at.is_some() {
                    continue;
                }
                queue.push_back((child_thread_id, depth));
            }
        }
        Ok(None)
    }

    async fn root_thread_id_for_persisted_agent_lookup(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
    ) -> Option<ThreadId> {
        if thread_spawn_parent_thread_id(current_session_source).is_none() {
            return Some(current_thread_id);
        }
        self.persisted_thread_spawn_root(current_thread_id)
            .await
            .or_else(|| self.state.agent_id_for_path(&AgentPath::root()))
    }

    async fn persisted_agent_target_for_path(
        &self,
        root_thread_id: ThreadId,
        agent_path: &AgentPath,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(None);
        };
        let mut queue = VecDeque::from([(root_thread_id, 0)]);
        let mut seen = HashSet::from([root_thread_id]);
        let mut candidates = Vec::new();
        while let Some((parent_thread_id, parent_depth)) = queue.pop_front() {
            let child_ids = state_db_ctx
                .list_thread_spawn_children_with_status(
                    parent_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to load persisted thread-spawn children: {err}"
                    ))
                })?;
            for child_thread_id in child_ids {
                if !seen.insert(child_thread_id) {
                    continue;
                }
                let depth = parent_depth + 1;
                let Some(metadata) = state_db_ctx
                    .get_thread(child_thread_id)
                    .await
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                if metadata.archived_at.is_some() {
                    continue;
                }
                if self.is_agent_unavailable(child_thread_id).await {
                    continue;
                }
                if metadata.agent_path.as_deref() == Some(agent_path.as_str()) {
                    let target = PersistedAgentTarget {
                        thread_id: child_thread_id,
                        parent_thread_id: Some(parent_thread_id),
                        depth: Some(depth),
                    };
                    candidates.push(PersistedAgentPathCandidate { target });
                }
                queue.push_back((child_thread_id, depth));
            }
        }
        self.select_persisted_agent_path_target(agent_path, candidates)
    }

    async fn persisted_agent_target_for_global_path(
        &self,
        agent_path: &AgentPath,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        let candidates = self
            .persisted_agent_path_candidates_for_global_path(agent_path)
            .await?;
        self.select_persisted_agent_path_target(agent_path, candidates)
    }

    async fn persisted_agent_path_candidates_for_global_path(
        &self,
        agent_path: &AgentPath,
    ) -> CodexResult<Vec<PersistedAgentPathCandidate>> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(Vec::new());
        };
        let mut anchor = None;
        let mut candidates = Vec::new();
        let allowed_sources: &[String] = &[];
        loop {
            let page = state_db_ctx
                .list_threads(
                    1_000,
                    false,
                    allowed_sources,
                    None,
                    None,
                    anchor.as_ref(),
                    SortKey::UpdatedAt,
                    SortDirection::Desc,
                    None,
                )
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!("failed to load persisted agent directory: {err}"))
                })?;
            for mut metadata in page.items {
                if metadata.archived_at.is_some() {
                    continue;
                }
                // A row that already persisted a different global path can never
                // match `agent_path`: `persisted_target_matches_agent_path`
                // rejects any non-equal `metadata.agent_path` outright, and
                // `materialize_legacy_chat_agent_path` only writes for rows with
                // no path yet. Skipping here avoids the per-row
                // `is_agent_unavailable` and spawn-root lookups for the vast
                // majority of an agent directory.
                if metadata
                    .agent_path
                    .as_deref()
                    .is_some_and(|persisted| persisted != agent_path.as_str())
                {
                    continue;
                }
                #[cfg(test)]
                self.agent_path_scan_rows_visited
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if self.is_agent_unavailable(metadata.id).await {
                    continue;
                }
                let Some(target) = self
                    .persisted_agent_target_for_thread_metadata(&metadata)
                    .await?
                else {
                    continue;
                };
                self.materialize_legacy_chat_agent_path(&mut metadata, &target)
                    .await?;
                if !self.persisted_target_matches_agent_path(&metadata, &target, agent_path) {
                    continue;
                }
                candidates.push(PersistedAgentPathCandidate { target });
            }
            let Some(next_anchor) = page.next_anchor else {
                break;
            };
            anchor = Some(next_anchor);
        }
        Ok(candidates)
    }

    async fn persisted_agent_target_for_thread_metadata(
        &self,
        metadata: &state_api::ThreadMetadata,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(None);
        };
        let root_thread_id = state_db_ctx
            .find_thread_spawn_root(metadata.id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!("failed to load persisted thread-spawn root: {err}"))
            })?
            .unwrap_or(metadata.id);
        if root_thread_id == metadata.id {
            return Ok(Some(PersistedAgentTarget {
                thread_id: metadata.id,
                parent_thread_id: None,
                depth: None,
            }));
        }
        self.persisted_agent_target_for_thread_id_from_root(root_thread_id, metadata.id)
            .await
    }

    fn persisted_target_matches_agent_path(
        &self,
        metadata: &state_api::ThreadMetadata,
        target: &PersistedAgentTarget,
        agent_path: &AgentPath,
    ) -> bool {
        if metadata.agent_path.as_deref() == Some(agent_path.as_str()) {
            return true;
        }
        if metadata.agent_path.is_some() || target.subagent_tree_facts().is_some() {
            return false;
        }
        root_thread_agent_path_from_state_metadata(metadata).as_ref() == Some(agent_path)
    }

    async fn materialize_legacy_chat_agent_path(
        &self,
        metadata: &mut state_api::ThreadMetadata,
        target: &PersistedAgentTarget,
    ) -> CodexResult<()> {
        if metadata.agent_path.is_some()
            || target.subagent_tree_facts().is_some()
            || !matches!(
                metadata.root_thread_mode,
                Some(protocol::protocol::RootThreadMode::Chat)
            )
        {
            return Ok(());
        }
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(());
        };
        let derived_path = thread_service_api::chat_root_agent_path(metadata.id);
        let persisted_path = state_db_ctx
            .backfill_thread_agent_path(metadata.id, derived_path.as_str())
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to persist legacy chat agent path for {}: {err}",
                    metadata.id
                ))
            })?;
        metadata.agent_path = persisted_path;
        Ok(())
    }

    fn directory_agent_metadata_from_state_metadata(
        &self,
        metadata: &state_api::ThreadMetadata,
        target: &PersistedAgentTarget,
    ) -> Option<AgentMetadata> {
        if let Some(agent_metadata) =
            persisted_agent_metadata_from_state_metadata(metadata.id, metadata)
        {
            return Some(agent_metadata);
        }
        if target.subagent_tree_facts().is_some() {
            return None;
        }
        root_thread_agent_metadata_from_state_metadata(metadata.id, metadata)
    }

    fn select_persisted_agent_path_target(
        &self,
        agent_path: &AgentPath,
        mut candidates: Vec<PersistedAgentPathCandidate>,
    ) -> CodexResult<Option<PersistedAgentTarget>> {
        match candidates.len() {
            0 => return Ok(None),
            1 => return Ok(candidates.pop().map(|candidate| candidate.target)),
            _ => {}
        }
        Err(self.persisted_agent_path_ambiguity(agent_path, candidates))
    }

    fn persisted_agent_path_ambiguity(
        &self,
        agent_path: &AgentPath,
        candidates: Vec<PersistedAgentPathCandidate>,
    ) -> CodexErr {
        let mut thread_ids = candidates
            .into_iter()
            .map(|candidate| candidate.target.thread_id)
            .collect::<Vec<_>>();
        thread_ids.sort_by_key(ToString::to_string);
        thread_ids.dedup();
        CodexErr::AgentPathAmbiguous {
            agent_path: agent_path.to_string(),
            thread_ids,
        }
    }

    #[cfg(test)]
    /// Subscribe to status updates for `agent_id`, yielding the latest value and changes.
    pub(crate) async fn subscribe_status(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<watch::Receiver<AgentStatus>> {
        let state = self.upgrade()?;
        ThreadLifecycleRuntime::subscribe_live_thread_status(state.as_ref(), agent_id).await
    }

    pub(crate) async fn direct_subagent_paths(&self, parent_thread_id: ThreadId) -> Vec<AgentPath> {
        let Ok(agents) = self.open_thread_spawn_children(parent_thread_id).await else {
            return Vec::new();
        };

        direct_subagent_paths_from_children(agents)
    }

    pub(crate) async fn list_agents(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        path_prefix: Option<&str>,
    ) -> CodexResult<Vec<ListedAgent>> {
        let directory = self
            .list_agent_directory(AgentDirectoryListRequest {
                current_thread_id,
                current_session_source: current_session_source.clone(),
                path_prefix: path_prefix.map(ToString::to_string),
            })
            .await?;

        Ok(directory
            .entries
            .into_iter()
            .filter_map(|entry| {
                Some(ListedAgent {
                    agent_name: entry.agent_path?,
                    agent_nickname: entry.agent_nickname,
                    agent_role: entry.agent_role,
                    lifecycle_status: entry.lifecycle_status,
                })
            })
            .collect())
    }

    pub(crate) async fn read_agent(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_id: ThreadId,
    ) -> CodexResult<AgentDetails> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(CodexErr::ThreadNotFound(agent_id));
        }
        if !self
            .agent_id_visible_for_read(current_thread_id, current_session_source, agent_id)
            .await?
        {
            if self.agent_metadata_for_read(agent_id).await.is_none() {
                return Err(CodexErr::ThreadNotFound(agent_id));
            }
            return Err(CodexErr::UnsupportedOperation(format!(
                "agent `{agent_id}` is not visible from the current agent directory"
            )));
        }
        self.read_resolved_agent(agent_id).await
    }

    pub(crate) async fn read_resolved_agent(
        &self,
        agent_id: ThreadId,
    ) -> CodexResult<AgentDetails> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(CodexErr::ThreadNotFound(agent_id));
        }
        let Some(metadata) = self.agent_metadata_for_read(agent_id).await else {
            return Err(CodexErr::ThreadNotFound(agent_id));
        };

        let Some(agent_name) = metadata.agent_path else {
            return Err(CodexErr::UnsupportedOperation(format!(
                "agent `{agent_id}` is missing an agent_path"
            )));
        };

        Ok(AgentDetails {
            agent_name: agent_name.to_string(),
            agent_nickname: metadata.agent_nickname,
            agent_role: metadata.agent_role,
            lifecycle_status: self
                .listed_thread_lifecycle(agent_id)
                .await
                .unwrap_or(ThreadLifecycleStatus::NotLoaded),
            last_task_message: metadata.last_task_message,
        })
    }

    async fn agent_id_visible_for_read(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_id: ThreadId,
    ) -> CodexResult<bool> {
        if self.is_agent_unavailable(agent_id).await {
            return Ok(false);
        }
        let Some(root_thread_id) = self
            .root_thread_id_for_persisted_agent_lookup(current_thread_id, current_session_source)
            .await
        else {
            return Ok(agent_id == current_thread_id);
        };
        if agent_id == root_thread_id {
            return Ok(true);
        }
        if self
            .list_agent_subtree_thread_ids(root_thread_id)
            .await?
            .contains(&agent_id)
        {
            return Ok(true);
        }

        let mut visible_external_thread_ids = HashSet::from([root_thread_id]);
        loop {
            let mut changed = false;
            for run in self.external_agents.list() {
                if visible_external_thread_ids.contains(&run.parent_thread_id)
                    && visible_external_thread_ids.insert(run.thread_id)
                {
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(visible_external_thread_ids.contains(&agent_id))
    }

    async fn agent_metadata_for_read(&self, agent_id: ThreadId) -> Option<AgentMetadata> {
        if self.is_agent_unavailable(agent_id).await {
            return None;
        }
        if let Some(metadata) = self.state.agent_metadata_for_thread(agent_id) {
            return Some(metadata);
        }
        if let Some(run) = self.external_agents.get(agent_id) {
            return Some(external_metadata(&run));
        }
        let state = self.upgrade().ok()?;
        let state_db_ctx = state.thread_state_runtime()?;
        self.persisted_agent_metadata(agent_id, state_db_ctx.as_ref())
            .await
    }

    pub(crate) async fn list_agent_directory(
        &self,
        request: AgentDirectoryListRequest,
    ) -> CodexResult<AgentDirectoryListResult> {
        let state = self.upgrade()?;
        let durable_unavailable_agent_ids = if let Some(state_db_ctx) = state.thread_state_runtime()
        {
            state_db_ctx
                .list_unavailable_agent_ids()
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to load durable agent deletion states: {err}"
                    ))
                })?
                .into_iter()
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        let current_agent_path = self
            .current_agent_path_with_persisted_metadata(
                request.current_thread_id,
                &request.current_session_source,
            )
            .await;
        let resolved_prefix = request
            .path_prefix
            .as_deref()
            .map(|path_prefix| current_agent_path.resolve(path_prefix))
            .transpose()
            .map_err(CodexErr::UnsupportedOperation)?;
        let use_global_directory = request
            .path_prefix
            .as_deref()
            .is_none_or(|path_prefix| path_prefix.starts_with('/'));
        let root_thread_id = if use_global_directory {
            None
        } else if thread_spawn_parent_thread_id(&request.current_session_source).is_none() {
            Some(request.current_thread_id)
        } else {
            self.persisted_thread_spawn_root(request.current_thread_id)
                .await
                .or_else(|| self.state.agent_id_for_path(&AgentPath::root()))
        };
        let mut directory_metadata = self
            .registered_agent_directory_metadata(
                root_thread_id,
                resolved_prefix.as_ref(),
                request.path_prefix.is_some(),
            )
            .await?;
        directory_metadata.retain(|entry| {
            entry.metadata.agent_id.is_none_or(|thread_id| {
                !self.state.agent_is_unavailable(thread_id)
                    && !durable_unavailable_agent_ids.contains(&thread_id)
            })
        });
        let source_by_thread_id = directory_metadata
            .iter()
            .filter_map(|entry| {
                entry
                    .metadata
                    .agent_id
                    .map(|thread_id| (thread_id, entry.source))
            })
            .collect::<HashMap<_, _>>();
        let tree_facts_by_thread_id = directory_metadata
            .iter()
            .filter_map(|entry| {
                entry
                    .metadata
                    .agent_id
                    .map(|thread_id| (thread_id, (entry.parent_thread_id, entry.depth)))
            })
            .collect::<HashMap<_, _>>();
        let metadata = directory_metadata
            .into_iter()
            .map(|entry| entry.metadata)
            .collect::<Vec<_>>();
        let plan = list_agents_plan(
            &current_agent_path,
            request.path_prefix.as_deref(),
            metadata,
        )
        .map_err(CodexErr::UnsupportedOperation)?;

        let mut entries = Vec::with_capacity(plan.candidates.len().saturating_add(1));
        let root_path = AgentPath::root();
        if plan.include_root
            && let Some(root_thread_id) = self.state.agent_id_for_path(&root_path)
            && let Some(lifecycle_status) = self.listed_thread_lifecycle(root_thread_id).await
        {
            let root_agent = root_listed_agent(lifecycle_status.clone());
            entries.push(AgentDirectoryEntry {
                thread_id: root_thread_id,
                parent_thread_id: None,
                depth: Some(0),
                agent_path: Some(root_agent.agent_name),
                agent_nickname: root_agent.agent_nickname,
                agent_role: root_agent.agent_role,
                last_task_message: Some(root_last_task_message()),
                lifecycle_status,
                source: source_by_thread_id
                    .get(&root_thread_id)
                    .copied()
                    .unwrap_or(AgentDirectoryEntrySource::NativeLive),
            });
        }

        for candidate in plan.candidates {
            let lifecycle_status = self.listed_thread_lifecycle(candidate.thread_id).await;
            let Some(lifecycle_status) = lifecycle_status else {
                continue;
            };
            entries.push(AgentDirectoryEntry {
                thread_id: candidate.thread_id,
                parent_thread_id: tree_facts_by_thread_id
                    .get(&candidate.thread_id)
                    .and_then(|(parent_thread_id, _)| *parent_thread_id),
                depth: tree_facts_by_thread_id
                    .get(&candidate.thread_id)
                    .and_then(|(_, depth)| *depth),
                agent_path: Some(candidate.agent_name),
                agent_nickname: candidate.agent_nickname,
                agent_role: candidate.agent_role,
                last_task_message: candidate.last_task_message,
                lifecycle_status,
                source: source_by_thread_id
                    .get(&candidate.thread_id)
                    .copied()
                    .unwrap_or(AgentDirectoryEntrySource::Persisted),
            })
        }

        Ok(AgentDirectoryListResult { entries })
    }

    pub(crate) async fn thread_directory_metadata(
        &self,
        thread_ids: Vec<ThreadId>,
    ) -> CodexResult<Vec<ThreadDirectoryMetadata>> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime();
        let durable_unavailable_agent_ids = if let Some(state_db_ctx) = state_db_ctx.as_ref() {
            state_db_ctx
                .list_unavailable_agent_ids()
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!(
                        "failed to load durable agent deletion states: {err}"
                    ))
                })?
                .into_iter()
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };

        let rows = futures::stream::iter(thread_ids.into_iter().map(|thread_id| {
            let state_db_ctx = state_db_ctx.as_deref();
            let durable_unavailable_agent_ids = &durable_unavailable_agent_ids;
            async move {
                self.thread_directory_metadata_for_id(
                    thread_id,
                    state_db_ctx,
                    durable_unavailable_agent_ids,
                )
                .await
            }
        }))
        .buffered(8)
        .collect::<Vec<_>>()
        .await;

        let mut metadata = Vec::with_capacity(rows.len());
        for row in rows {
            if let Some(row) = row? {
                metadata.push(row);
            }
        }
        Ok(metadata)
    }

    async fn thread_directory_metadata_for_id(
        &self,
        thread_id: ThreadId,
        state_db_ctx: Option<&dyn state_api::StateDbRuntime>,
        durable_unavailable_agent_ids: &HashSet<ThreadId>,
    ) -> CodexResult<Option<ThreadDirectoryMetadata>> {
        if self.state.agent_is_unavailable(thread_id)
            || durable_unavailable_agent_ids.contains(&thread_id)
        {
            return Ok(None);
        }
        if let Some(run) = self.external_agents.get(thread_id) {
            return Ok(Some(ThreadDirectoryMetadata {
                thread_id,
                last_task_message: external_metadata(&run).last_task_message,
            }));
        }
        if let Some(metadata) = self.state.agent_metadata_for_thread(thread_id) {
            return Ok(Some(ThreadDirectoryMetadata {
                thread_id,
                last_task_message: metadata.last_task_message,
            }));
        }
        let Some(state_db_ctx) = state_db_ctx else {
            return Ok(None);
        };
        #[cfg(test)]
        self.exact_directory_metadata_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let Some(metadata) = state_db_ctx.get_thread(thread_id).await.map_err(|err| {
            CodexErr::Fatal(format!(
                "failed to load persisted directory metadata for {thread_id}: {err}"
            ))
        })?
        else {
            return Ok(None);
        };
        if metadata.archived_at.is_some() {
            return Ok(None);
        }
        let agent_metadata = if let Some(metadata) =
            persisted_agent_metadata_from_state_metadata(thread_id, &metadata)
        {
            Some(metadata)
        } else {
            let Some(target) = self
                .persisted_agent_target_for_thread_metadata(&metadata)
                .await?
            else {
                return Ok(None);
            };
            if target.subagent_tree_facts().is_some() {
                None
            } else {
                root_thread_agent_metadata_from_state_metadata(thread_id, &metadata)
            }
        };
        Ok(agent_metadata.map(|metadata| ThreadDirectoryMetadata {
            thread_id,
            last_task_message: metadata.last_task_message,
        }))
    }

    async fn listed_thread_lifecycle(&self, thread_id: ThreadId) -> Option<ThreadLifecycleStatus> {
        if self.is_agent_unavailable(thread_id).await {
            return None;
        }
        let lifecycle = Box::pin(self.normalized_thread_lifecycle(thread_id)).await;
        if matches!(lifecycle, ThreadLifecycleStatus::NotLoaded) {
            None
        } else {
            Some(lifecycle)
        }
    }

    pub(crate) async fn normalized_thread_lifecycle(
        &self,
        thread_id: ThreadId,
    ) -> ThreadLifecycleStatus {
        if let Some(run) = self.external_agents.get(thread_id) {
            return normalized_thread_lifecycle_from_inputs(ThreadLifecycleInputs {
                manager_available: true,
                thread_found: true,
                live_agent_status: Some(run.status),
                ..Default::default()
            });
        }
        let Ok(state) = self.upgrade() else {
            return normalized_thread_lifecycle_from_inputs(ThreadLifecycleInputs::default());
        };
        let snapshot = state.live_thread_activity_snapshot(thread_id).await;
        let persisted_final_agent_status = if snapshot.status.is_some() {
            state.read_for_known_live_lifecycle(thread_id).await;
            None
        } else {
            self.persisted_final_agent_status(thread_id).await
        };
        normalized_thread_lifecycle_from_inputs(ThreadLifecycleInputs {
            manager_available: true,
            active_event_subscription_count: snapshot.active_event_subscription_count,
            thread_found: snapshot.status.is_some(),
            has_active_turn: snapshot.has_active_turn,
            live_agent_status: snapshot.status,
            persisted_final_agent_status,
        })
    }

    async fn agent_thread_is_live(&self, thread_id: ThreadId) -> bool {
        if self.external_agents.get(thread_id).is_some() {
            return true;
        }
        let Ok(state) = self.upgrade() else {
            return false;
        };
        state
            .live_thread_activity_snapshot(thread_id)
            .await
            .status
            .is_some()
    }

    async fn registered_agent_directory_source(
        &self,
        thread_id: Option<ThreadId>,
    ) -> AgentDirectoryEntrySource {
        let Some(thread_id) = thread_id else {
            return AgentDirectoryEntrySource::NativeLive;
        };
        if self.external_agents.get(thread_id).is_some() {
            return AgentDirectoryEntrySource::ExternalLive;
        }
        if self.agent_thread_is_live(thread_id).await {
            AgentDirectoryEntrySource::NativeLive
        } else {
            AgentDirectoryEntrySource::Persisted
        }
    }

    async fn live_agent_directory_tree_facts(
        &self,
        thread_id: ThreadId,
    ) -> (Option<ThreadId>, Option<i32>) {
        let Ok(state) = self.upgrade() else {
            return (None, None);
        };
        let Ok(thread) = state.get_thread(thread_id).await else {
            return (None, None);
        };
        let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            depth,
            ..
        }) = &thread.session_source
        else {
            return (None, None);
        };
        (Some(*parent_thread_id), Some(*depth))
    }

    async fn registered_agent_directory_metadata(
        &self,
        root_thread_id: Option<ThreadId>,
        resolved_prefix: Option<&AgentPath>,
        fail_on_ambiguity: bool,
    ) -> CodexResult<Vec<AgentDirectoryMetadata>> {
        let mut registered_agents = Vec::new();
        for metadata in self
            .state
            .registered_agents()
            .into_iter()
            .filter(|metadata| {
                resolved_prefix
                    .is_none_or(|prefix| agent_matches_prefix(metadata.agent_path.as_ref(), prefix))
            })
        {
            let source = self
                .registered_agent_directory_source(metadata.agent_id)
                .await;
            let (parent_thread_id, depth) = match metadata.agent_id {
                Some(thread_id) => self.live_agent_directory_tree_facts(thread_id).await,
                None => (None, None),
            };
            registered_agents.push(AgentDirectoryMetadata {
                metadata,
                source,
                parent_thread_id,
                depth,
            });
        }
        let scoped_thread_ids = if let Some(root_thread_id) = root_thread_id {
            let mut scoped_thread_ids = HashSet::from([root_thread_id]);
            if let Ok(descendant_ids) = self.live_thread_spawn_descendants(root_thread_id).await {
                scoped_thread_ids.extend(descendant_ids);
            }
            registered_agents.retain(|metadata| {
                metadata
                    .metadata
                    .agent_id
                    .is_some_and(|thread_id| scoped_thread_ids.contains(&thread_id))
            });
            Some(scoped_thread_ids)
        } else {
            None
        };
        let mut registered_thread_ids = registered_agents
            .iter()
            .filter_map(|metadata| metadata.metadata.agent_id)
            .collect::<HashSet<_>>();
        let mut registered_agent_paths = registered_agents
            .iter()
            .filter_map(|metadata| {
                metadata
                    .metadata
                    .agent_path
                    .as_ref()
                    .map(ToString::to_string)
            })
            .collect::<HashSet<_>>();
        for run in self.external_agents.list().into_iter().filter(|run| {
            scoped_thread_ids.as_ref().is_none_or(|scoped_thread_ids| {
                scoped_thread_ids.contains(&run.parent_thread_id)
                    || scoped_thread_ids.contains(&run.thread_id)
            })
        }) {
            let metadata = external_metadata(&run);
            if let Some(existing) = registered_agents
                .iter_mut()
                .find(|candidate| candidate.metadata.agent_id == Some(run.thread_id))
            {
                *existing = AgentDirectoryMetadata {
                    metadata,
                    source: AgentDirectoryEntrySource::ExternalLive,
                    parent_thread_id: Some(run.parent_thread_id),
                    depth: Some(run.depth),
                };
                continue;
            }
            if registered_thread_ids.insert(run.thread_id)
                && registered_agent_paths.insert(run.agent_path.to_string())
            {
                registered_agents.push(AgentDirectoryMetadata {
                    metadata,
                    source: AgentDirectoryEntrySource::ExternalLive,
                    parent_thread_id: Some(run.parent_thread_id),
                    depth: Some(run.depth),
                });
            }
        }
        let Some(root_thread_id) = root_thread_id else {
            self.append_global_persisted_agent_directory_metadata(
                &mut registered_agents,
                &mut registered_thread_ids,
                &mut registered_agent_paths,
                resolved_prefix,
                fail_on_ambiguity,
            )
            .await?;
            return Ok(registered_agents);
        };
        let Ok(state) = self.upgrade() else {
            return Ok(registered_agents);
        };
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(registered_agents);
        };
        let mut persisted_by_path: HashMap<String, Vec<AgentDirectoryMetadata>> = HashMap::new();
        let mut queue = VecDeque::from([(root_thread_id, 0)]);
        let mut seen = HashSet::from([root_thread_id]);
        while let Some((parent_thread_id, parent_depth)) = queue.pop_front() {
            let Ok(child_ids) = state_db_ctx
                .list_thread_spawn_children_with_status(
                    parent_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
            else {
                return Ok(registered_agents);
            };
            for child_thread_id in child_ids {
                if !seen.insert(child_thread_id) {
                    continue;
                }
                if self.is_agent_unavailable(child_thread_id).await {
                    continue;
                }
                let depth = parent_depth + 1;
                let Some(metadata) = state_db_ctx
                    .get_thread(child_thread_id)
                    .await
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                if metadata.archived_at.is_some() {
                    continue;
                }
                if let Some(existing) = registered_agents
                    .iter_mut()
                    .find(|candidate| candidate.metadata.agent_id == Some(child_thread_id))
                {
                    existing.parent_thread_id.get_or_insert(parent_thread_id);
                    existing.depth.get_or_insert(depth);
                    queue.push_back((child_thread_id, depth));
                    continue;
                }
                let Some(agent_metadata) =
                    persisted_agent_metadata_from_state_metadata(child_thread_id, &metadata)
                else {
                    queue.push_back((child_thread_id, depth));
                    continue;
                };
                if agent_metadata
                    .agent_path
                    .as_ref()
                    .is_some_and(AgentPath::is_root)
                {
                    queue.push_back((child_thread_id, depth));
                    continue;
                }
                let Some(agent_path) = agent_metadata.agent_path.as_ref() else {
                    queue.push_back((child_thread_id, depth));
                    continue;
                };
                if resolved_prefix
                    .is_some_and(|prefix| !agent_matches_prefix(Some(agent_path), prefix))
                {
                    queue.push_back((child_thread_id, depth));
                    continue;
                }
                if registered_agent_paths.contains(agent_path.as_str()) {
                    queue.push_back((child_thread_id, depth));
                    continue;
                }

                persisted_by_path
                    .entry(agent_path.to_string())
                    .or_default()
                    .push(AgentDirectoryMetadata {
                        metadata: agent_metadata,
                        source: AgentDirectoryEntrySource::Persisted,
                        parent_thread_id: Some(parent_thread_id),
                        depth: Some(depth),
                    });
                queue.push_back((child_thread_id, depth));
            }
        }
        let mut persisted_paths = persisted_by_path.into_iter().collect::<Vec<_>>();
        persisted_paths.sort_by(|left, right| left.0.cmp(&right.0));
        for (agent_path, mut candidates) in persisted_paths {
            if candidates.len() > 1 {
                let ambiguity = persisted_directory_ambiguity(&agent_path, &candidates);
                if fail_on_ambiguity {
                    return Err(ambiguity);
                }
                warn!(
                    error = %ambiguity,
                    "omitting ambiguous persisted agent path from unfiltered directory listing"
                );
                continue;
            }
            if let Some(candidate) = candidates.pop() {
                if let Some(thread_id) = candidate.metadata.agent_id {
                    registered_thread_ids.insert(thread_id);
                }
                registered_agent_paths.insert(agent_path);
                registered_agents.push(candidate);
            }
        }

        Ok(registered_agents)
    }

    async fn append_global_persisted_agent_directory_metadata(
        &self,
        registered_agents: &mut Vec<AgentDirectoryMetadata>,
        registered_thread_ids: &mut HashSet<ThreadId>,
        registered_agent_paths: &mut HashSet<String>,
        resolved_prefix: Option<&AgentPath>,
        fail_on_ambiguity: bool,
    ) -> CodexResult<()> {
        #[cfg(test)]
        self.global_directory_scan_attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(());
        };
        let mut persisted_by_path: HashMap<String, Vec<AgentDirectoryMetadata>> = HashMap::new();
        let mut anchor = None;
        let allowed_sources: &[String] = &[];
        loop {
            let page = state_db_ctx
                .list_threads(
                    1_000,
                    false,
                    allowed_sources,
                    None,
                    None,
                    anchor.as_ref(),
                    SortKey::UpdatedAt,
                    SortDirection::Desc,
                    None,
                )
                .await
                .map_err(|err| {
                    CodexErr::Fatal(format!("failed to load persisted agent directory: {err}"))
                })?;
            for mut metadata in page.items {
                if metadata.archived_at.is_some() {
                    continue;
                }
                if self.is_agent_unavailable(metadata.id).await {
                    continue;
                }
                let Some(target) = self
                    .persisted_agent_target_for_thread_metadata(&metadata)
                    .await?
                else {
                    continue;
                };
                self.materialize_legacy_chat_agent_path(&mut metadata, &target)
                    .await?;
                let Some(agent_metadata) =
                    self.directory_agent_metadata_from_state_metadata(&metadata, &target)
                else {
                    continue;
                };
                let agent_path = agent_metadata
                    .agent_path
                    .as_ref()
                    .expect("directory agent metadata should include an agent path");
                if agent_path.is_root() {
                    continue;
                }
                if resolved_prefix
                    .is_some_and(|prefix| !agent_matches_prefix(Some(agent_path), prefix))
                {
                    continue;
                }
                if registered_thread_ids.contains(&metadata.id)
                    || registered_agent_paths.contains(agent_path.as_str())
                {
                    continue;
                }
                persisted_by_path
                    .entry(agent_path.to_string())
                    .or_default()
                    .push(AgentDirectoryMetadata {
                        metadata: agent_metadata,
                        source: AgentDirectoryEntrySource::Persisted,
                        parent_thread_id: target.parent_thread_id,
                        depth: target.depth,
                    });
            }
            let Some(next_anchor) = page.next_anchor else {
                break;
            };
            anchor = Some(next_anchor);
        }
        let mut persisted_paths = persisted_by_path.into_iter().collect::<Vec<_>>();
        persisted_paths.sort_by(|left, right| left.0.cmp(&right.0));
        for (agent_path, mut candidates) in persisted_paths {
            if candidates.len() > 1 {
                let ambiguity = persisted_directory_ambiguity(&agent_path, &candidates);
                if fail_on_ambiguity {
                    return Err(ambiguity);
                }
                warn!(
                    error = %ambiguity,
                    "omitting ambiguous persisted agent path from unfiltered directory listing"
                );
                continue;
            }
            if let Some(candidate) = candidates.pop() {
                if let Some(thread_id) = candidate.metadata.agent_id {
                    registered_thread_ids.insert(thread_id);
                }
                registered_agent_paths.insert(agent_path);
                registered_agents.push(candidate);
            }
        }
        Ok(())
    }

    async fn persisted_agent_metadata(
        &self,
        thread_id: ThreadId,
        state_db_ctx: &dyn state_api::ThreadStateRuntime,
    ) -> Option<AgentMetadata> {
        let metadata = state_db_ctx.get_thread(thread_id).await.ok().flatten()?;
        if let Some(agent_metadata) =
            persisted_agent_metadata_from_state_metadata(thread_id, &metadata)
        {
            return Some(agent_metadata);
        }
        let target = self
            .persisted_agent_target_for_thread_metadata(&metadata)
            .await
            .ok()
            .flatten()?;
        if target.subagent_tree_facts().is_some() {
            return None;
        }
        root_thread_agent_metadata_from_state_metadata(thread_id, &metadata)
    }

    async fn config_for_persisted_root_resume(
        &self,
        mut config: config_service::Config,
        thread_id: ThreadId,
    ) -> CodexResult<config_service::Config> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(config);
        };
        if let Some(metadata) = state_db_ctx.get_thread(thread_id).await.map_err(|err| {
            CodexErr::Fatal(format!("failed to load persisted root metadata: {err}"))
        })? {
            config.cwd = metadata.cwd.try_into().map_err(|err| {
                CodexErr::Fatal(format!(
                    "persisted root cwd for thread {thread_id} is invalid: {err}"
                ))
            })?;
            return reload_spawn_cwd_config(&config)
                .await
                .map_err(|err| CodexErr::UnsupportedOperation(err.to_string()));
        }
        Ok(config)
    }

    async fn current_agent_path_with_persisted_metadata(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
    ) -> AgentPath {
        let current_agent_path = self.current_agent_path(current_thread_id, current_session_source);
        if !current_agent_path.is_root() {
            return current_agent_path;
        }

        let Ok(state) = self.upgrade() else {
            return current_agent_path;
        };
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return current_agent_path;
        };
        self.persisted_agent_metadata(current_thread_id, state_db_ctx.as_ref())
            .await
            .and_then(|metadata| metadata.agent_path)
            .unwrap_or(current_agent_path)
    }

    async fn persisted_thread_spawn_root(&self, thread_id: ThreadId) -> Option<ThreadId> {
        let state = self.upgrade().ok()?;
        let state_db_ctx = state.thread_state_runtime()?;
        state_db_ctx
            .find_thread_spawn_root(thread_id)
            .await
            .ok()
            .flatten()
    }

    async fn persisted_agent_has_open_ancestry(&self, thread_id: ThreadId) -> CodexResult<bool> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            CodexErr::UnsupportedOperation(
                "persisted agent ancestry requires thread state".to_string(),
            )
        })?;
        let Some(root_thread_id) = state_db_ctx
            .find_thread_spawn_root(thread_id)
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to find persisted spawn root for {thread_id}: {err}"
                ))
            })?
        else {
            return Ok(false);
        };
        if root_thread_id == thread_id {
            return Ok(true);
        }
        Ok(self
            .persisted_agent_target_for_thread_id_from_root(root_thread_id, thread_id)
            .await?
            .is_some())
    }

    async fn persisted_final_agent_status(&self, thread_id: ThreadId) -> Option<AgentStatus> {
        let state = self.upgrade().ok()?;
        // Classify external vs native and resolve the rollout path from one
        // SQLite metadata read (cheap). Both kinds read their last status event
        // with a tail scan first; only a non-decisive external thread still
        // needs the full history, to decide restore eligibility.
        let (is_external, rollout_path) = state.thread_external_and_rollout_path(thread_id).await?;
        // Read the last status event with a backward tail scan for every thread,
        // external included. This never materializes the full rollout and never
        // re-scans the session directory, so a finished child whose rollout is
        // hundreds of megabytes costs a few blocks, not a full read.
        let mut latest_status = match rollout_path {
            Some(path) => {
                let status = state
                    .read_last_agent_status_item(thread_id, path.clone())
                    .await
                    .and_then(|item| match item {
                        protocol::protocol::RolloutItem::EventMsg(event) => {
                            agent_status_from_event(&event)
                        }
                        _ => None,
                    });
                // The tail scan trusts the SQLite-resolved path. SQLite metadata
                // can outlive or mispoint at a rollout (a compaction write defect
                // can leave a foreign `session_meta.id` in the head), and the
                // full-read path rejected such rollouts via
                // `load_verified_sqlite_history`. Keep that protection here: only
                // accept the status when the rollout head belongs to this thread.
                // A missing or unreadable head is treated as untrusted too, so it
                // falls through to the full read below, which re-verifies
                // ownership. `read_session_meta_line` reads just the head, so it
                // is far cheaper than the tail scan it guards.
                match status {
                    Some(status) => match rollout::read_session_meta_line(&path).await {
                        Ok(meta_line) if meta_line.meta.id == thread_id => Some(status),
                        Ok(_) | Err(_) => None,
                    },
                    None => None,
                }
            }
            None => None,
        };
        // A decisive status (a final one, or an interrupted turn) fully
        // determines the answer below: neither a missing nor a present restore
        // eligibility can change it. Return before the external full read so
        // finished external children stay on the tail-scan fast path. Reaching
        // here with a status means the rollout loaded, so it always has history;
        // the old "missing history means None" guard cannot fire in that case.
        if let Some(status) = latest_status.as_ref()
            && (is_final(status) || matches!(status, AgentStatus::Interrupted))
        {
            return Some(status.clone());
        }
        let eligibility = if is_external {
            // Restore eligibility for a non-decisive external thread depends on
            // the full history (terminal markers, reconnect descriptors), so
            // only this case still reads the whole rollout. When the tail scan
            // could not resolve a status (for example an external thread with no
            // local rollout path), derive it from the history exactly as the
            // previous full-read implementation did.
            let stored_thread = state
                .read_stored_thread(ReadThreadParams {
                    thread_id,
                    include_archived: true,
                    include_history: true,
                })
                .await
                .ok()?;
            // Preserve the previous behavior: a missing history returned None
            // outright rather than falling through to the eligibility match.
            let history = stored_thread.history.as_ref()?;
            if latest_status.is_none() {
                latest_status = history
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        protocol::protocol::RolloutItem::EventMsg(event) => {
                            agent_status_from_event(event)
                        }
                        _ => None,
                    })
                    .next_back();
            }
            external_live_restore_eligibility(&stored_thread)
        } else {
            thread_store_api::ExternalLiveRestoreEligibility::NotExternal
        };
        latest_status
            .clone()
            .filter(is_final)
            .or_else(|| {
                matches!(latest_status, Some(AgentStatus::Interrupted))
                    .then_some(AgentStatus::Interrupted)
            })
            .or(match eligibility {
                ExternalLiveRestoreEligibility::RunningNoDescriptor
                | ExternalLiveRestoreEligibility::RunningDescriptorPresentRestoreDisabled {
                    ..
                }
                | ExternalLiveRestoreEligibility::RunningReconnectable { .. } => {
                    Some(AgentStatus::Interrupted)
                }
                ExternalLiveRestoreEligibility::NotExternal
                | ExternalLiveRestoreEligibility::TerminalReadOnly => None,
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_thread_spawn(
        &self,
        reservation: &mut SpawnReservation,
        config: &config_service::Config,
        parent_thread_id: ThreadId,
        depth: i32,
        agent_path: Option<AgentPath>,
        agent_role: Option<String>,
        agent_mode: AgentMode,
        preferred_agent_nickname: Option<String>,
    ) -> CodexResult<(SessionSource, AgentMetadata)> {
        self.prepare_thread_spawn_with_roles(
            reservation,
            &config.agent_roles,
            parent_thread_id,
            depth,
            agent_path,
            agent_role,
            agent_mode,
            preferred_agent_nickname,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_thread_spawn_with_roles(
        &self,
        reservation: &mut SpawnReservation,
        agent_roles: &std::collections::BTreeMap<String, AgentRoleConfig>,
        parent_thread_id: ThreadId,
        depth: i32,
        agent_path: Option<AgentPath>,
        agent_role: Option<String>,
        agent_mode: AgentMode,
        preferred_agent_nickname: Option<String>,
    ) -> CodexResult<(SessionSource, AgentMetadata)> {
        if depth == 1
            && self
                .state
                .agent_metadata_for_thread(parent_thread_id)
                .and_then(|metadata| metadata.agent_path)
                .is_none()
        {
            self.state.register_root_thread(parent_thread_id);
        }
        let role_name = agent_role.as_deref().unwrap_or(DEFAULT_ROLE_NAME);
        let configured_candidates = resolve_role_config(agent_roles, role_name)
            .and_then(|role| role.nickname_candidates.as_deref());
        prepare_thread_spawn_plan(
            reservation,
            ThreadSpawnPlanInput {
                parent_thread_id,
                depth,
                agent_path,
                agent_role,
                agent_mode,
                configured_nickname_candidates: configured_candidates,
                preferred_agent_nickname: preferred_agent_nickname.as_deref(),
            },
        )
    }

    fn upgrade(&self) -> CodexResult<Arc<ThreadServiceState>> {
        self.manager
            .upgrade()
            .ok_or_else(|| CodexErr::UnsupportedOperation("thread manager dropped".to_string()))
    }

    async fn inherited_shell_snapshot_for_source(
        &self,
        state: &Arc<ThreadServiceState>,
        session_source: Option<&SessionSource>,
    ) -> Option<Arc<ShellSnapshot>> {
        let Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id, ..
        })) = session_source
        else {
            return None;
        };

        let parent_thread = state.get_thread(*parent_thread_id).await.ok()?;
        parent_thread.codex.session.user_shell().shell_snapshot()
    }

    async fn inherited_exec_policy_for_source(
        &self,
        state: &Arc<ThreadServiceState>,
        session_source: Option<&SessionSource>,
        child_config: &config_service::Config,
    ) -> Option<Arc<permissions_service::ExecPolicyManager>> {
        let Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id, ..
        })) = session_source
        else {
            return None;
        };

        let parent_thread = state.get_thread(*parent_thread_id).await.ok()?;
        let parent_config = parent_thread.codex.session.get_config().await;
        if !config_service::child_uses_parent_exec_policy(&parent_config, child_config) {
            return None;
        }

        Some(Arc::clone(
            &parent_thread.codex.session.services.exec_policy,
        ))
    }

    async fn open_thread_spawn_children(
        &self,
        parent_thread_id: ThreadId,
    ) -> CodexResult<Vec<(ThreadId, AgentMetadata)>> {
        let state = self.upgrade()?;
        let mut children_by_parent = self.live_thread_spawn_children().await?;
        let mut children = children_by_parent
            .remove(&parent_thread_id)
            .unwrap_or_default();
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(children);
        };

        let mut seen_child_ids = children
            .iter()
            .map(|(thread_id, _)| *thread_id)
            .collect::<std::collections::HashSet<_>>();
        let mut seen_agent_paths = children
            .iter()
            .filter_map(|(_, metadata)| metadata.agent_path.as_ref().map(ToString::to_string))
            .collect::<std::collections::HashSet<_>>();
        let child_ids = state_db_ctx
            .list_thread_spawn_children_with_status(
                parent_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
            )
            .await
            .unwrap_or_default();
        for child_thread_id in child_ids {
            if !seen_child_ids.insert(child_thread_id) {
                continue;
            }
            if let Some(metadata) = self
                .persisted_agent_metadata(child_thread_id, state_db_ctx.as_ref())
                .await
            {
                if let Some(agent_path) = metadata.agent_path.as_ref()
                    && !seen_agent_paths.insert(agent_path.to_string())
                {
                    continue;
                }
                children.push((child_thread_id, metadata));
            }
        }
        children.sort_by(|left, right| {
            left.1
                .agent_path
                .as_deref()
                .unwrap_or_default()
                .cmp(right.1.agent_path.as_deref().unwrap_or_default())
                .then_with(|| left.0.to_string().cmp(&right.0.to_string()))
        });
        Ok(children)
    }

    async fn live_thread_spawn_children(
        &self,
    ) -> CodexResult<HashMap<ThreadId, Vec<(ThreadId, AgentMetadata)>>> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime();
        let mut children = Vec::new();

        for thread_id in state.list_live_thread_ids().await {
            let Ok(snapshot) = state.live_thread_config_snapshot(thread_id).await else {
                continue;
            };
            let Some(parent_thread_id) = thread_spawn_parent_thread_id(&snapshot.session_source)
            else {
                continue;
            };
            let mut metadata =
                self.state
                    .agent_metadata_for_thread(thread_id)
                    .unwrap_or(AgentMetadata {
                        agent_id: Some(thread_id),
                        ..Default::default()
                    });
            if metadata.agent_path.is_none() {
                metadata.agent_path = snapshot.session_source.get_agent_path();
            }
            if metadata.agent_nickname.is_none() {
                metadata.agent_nickname = snapshot.session_source.get_nickname();
            }
            if metadata.agent_role.is_none() {
                metadata.agent_role = snapshot.session_source.get_agent_role();
            }
            if (metadata.agent_path.is_none()
                || metadata.agent_nickname.is_none()
                || metadata.agent_role.is_none())
                && let Some(state_db_ctx) = state_db_ctx.as_ref()
                && let Some(persisted_metadata) = self
                    .persisted_agent_metadata(thread_id, state_db_ctx.as_ref())
                    .await
            {
                if metadata.agent_path.is_none() {
                    metadata.agent_path = persisted_metadata.agent_path;
                }
                if metadata.agent_nickname.is_none() {
                    metadata.agent_nickname = persisted_metadata.agent_nickname;
                }
                if metadata.agent_role.is_none() {
                    metadata.agent_role = persisted_metadata.agent_role;
                }
            }
            children.push(ThreadSpawnChild {
                parent_thread_id,
                thread_id,
                metadata,
            });
        }

        Ok(build_thread_spawn_children_by_parent(children))
    }

    async fn persist_thread_spawn_edge_for_source(
        &self,
        child_thread_id: ThreadId,
        session_source: Option<&SessionSource>,
    ) -> CodexResult<()> {
        let Some(parent_thread_id) = session_source.and_then(thread_spawn_parent_thread_id) else {
            return Ok(());
        };
        let Ok(state) = self.upgrade() else {
            return Err(CodexErr::InternalAgentDied);
        };
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(());
        };
        #[cfg(test)]
        self.thread_spawn_edge_persist_attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match state_db_ctx
            .upsert_thread_spawn_edge(
                parent_thread_id,
                child_thread_id,
                DirectionalThreadSpawnEdgeStatus::Open,
            )
            .await
            .map_err(|err| {
                CodexErr::Fatal(format!(
                    "failed to persist thread-spawn edge for {child_thread_id}: {err}"
                ))
            })? {
            ThreadSpawnEdgeAdmission::Persisted => {}
            ThreadSpawnEdgeAdmission::ParentUnavailable => {
                return Err(CodexErr::ThreadNotFound(parent_thread_id));
            }
            ThreadSpawnEdgeAdmission::ChildUnavailable => {
                return Err(CodexErr::ThreadNotFound(child_thread_id));
            }
        };
        Ok(())
    }

    pub(crate) async fn resolve_agent_reference_for_read(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_reference: &str,
    ) -> CodexResult<ThreadId> {
        let current_agent_path = self.current_agent_path(current_thread_id, current_session_source);
        let agent_path = resolve_agent_reference_path(&current_agent_path, agent_reference)
            .map_err(CodexErr::UnsupportedOperation)?;
        if let Some(thread_id) = self.state.agent_id_for_path(&agent_path)
            && !self.is_agent_unavailable(thread_id).await
            && self.agent_thread_is_live(thread_id).await
        {
            return Ok(thread_id);
        }
        if let Some(thread_id) = self
            .live_directory_thread_id_for_path(
                current_thread_id,
                current_session_source,
                agent_reference,
                &agent_path,
            )
            .await?
        {
            return Ok(thread_id);
        }
        if let Some(target) = self
            .persisted_agent_target_for_reference(
                current_thread_id,
                current_session_source,
                agent_reference,
                &agent_path,
            )
            .await?
        {
            if self.is_agent_unavailable(target.thread_id).await {
                return Err(CodexErr::ThreadNotFound(target.thread_id));
            }
            return Ok(target.thread_id);
        }
        Err(CodexErr::UnsupportedOperation(format!(
            "unknown agent target `{}`",
            agent_path.as_str()
        )))
    }

    async fn live_thread_spawn_descendants(
        &self,
        root_thread_id: ThreadId,
    ) -> CodexResult<Vec<ThreadId>> {
        Ok(thread_spawn_descendants(
            root_thread_id,
            self.live_thread_spawn_children().await?,
        ))
    }
}

fn persisted_agent_metadata_from_state_metadata(
    thread_id: ThreadId,
    metadata: &state_api::ThreadMetadata,
) -> Option<AgentMetadata> {
    if metadata.archived_at.is_some() {
        return None;
    }
    let agent_path = metadata
        .agent_path
        .as_deref()
        .map(|path| AgentPath::from_string(path.to_string()))
        .transpose()
        .ok()??;

    Some(AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(agent_path),
        agent_nickname: metadata.agent_nickname.clone(),
        agent_role: metadata.agent_role.clone(),
        ..Default::default()
    })
}

fn root_thread_agent_metadata_from_state_metadata(
    thread_id: ThreadId,
    metadata: &state_api::ThreadMetadata,
) -> Option<AgentMetadata> {
    if metadata.archived_at.is_some() || metadata.agent_path.is_some() {
        return None;
    }
    let agent_path = root_thread_agent_path_from_state_metadata(metadata)?;
    Some(AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(agent_path),
        agent_nickname: None,
        agent_role: metadata.agent_role.clone(),
        last_task_message: metadata
            .preview
            .clone()
            .or_else(|| Some(metadata.title.clone())),
        ..Default::default()
    })
}

fn root_thread_agent_path_from_state_metadata(
    metadata: &state_api::ThreadMetadata,
) -> Option<AgentPath> {
    if matches!(
        metadata.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Chat)
    ) {
        return Some(thread_service_api::chat_root_agent_path(metadata.id));
    }
    root_agent_path_from_cwd(metadata.cwd.as_path())
}

pub(crate) fn root_agent_path_from_cwd(cwd: &Path) -> Option<AgentPath> {
    Some(thread_service_api::project_root_agent_path_from_cwd(cwd))
}

#[cfg(test)]
impl AgentControl {
    pub(crate) fn global_directory_scan_attempts(&self) -> usize {
        self.global_directory_scan_attempts
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn exact_directory_metadata_reads(&self) -> usize {
        self.exact_directory_metadata_reads
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn agent_path_scan_rows_visited(&self) -> usize {
        self.agent_path_scan_rows_visited
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Resume an existing agent thread from a recorded rollout file in lifecycle tests.
    pub(crate) async fn resume_agent_from_rollout(
        &self,
        config: config_service::Config,
        thread_id: ThreadId,
        session_source: SessionSource,
    ) -> CodexResult<ThreadId> {
        let root_depth = thread_spawn_depth(&session_source).unwrap_or(0);
        let resumed_thread_id = Box::pin(self.resume_single_agent_from_rollout(
            config.clone(),
            thread_id,
            session_source,
        ))
        .await?;
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(resumed_thread_id);
        };

        let tree_root_thread_id = self
            .persisted_thread_spawn_root(thread_id)
            .await
            .unwrap_or(thread_id);
        let mut resume_queue = VecDeque::from([(thread_id, root_depth)]);
        while let Some((parent_thread_id, parent_depth)) = resume_queue.pop_front() {
            let child_ids = match state_db_ctx
                .list_thread_spawn_children_with_status(
                    parent_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
            {
                Ok(child_ids) => child_ids,
                Err(err) => {
                    warn!(
                        "failed to load persisted thread-spawn children for {parent_thread_id}: {err}"
                    );
                    continue;
                }
            };

            for child_thread_id in child_ids {
                if !self
                    .persisted_child_is_auto_resumable_generation(
                        tree_root_thread_id,
                        child_thread_id,
                        state_db_ctx.as_ref(),
                    )
                    .await
                {
                    continue;
                }
                let child_depth = parent_depth + 1;
                let child_resumed = if state
                    .live_thread_config_snapshot(child_thread_id)
                    .await
                    .is_ok()
                {
                    true
                } else {
                    let child_session_source =
                        SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                            parent_thread_id,
                            depth: child_depth,
                            agent_path: None,
                            agent_nickname: None,
                            agent_role: None,
                        });
                    match self
                        .resume_single_agent_from_rollout(
                            config.clone(),
                            child_thread_id,
                            child_session_source,
                        )
                        .await
                    {
                        Ok(_) => true,
                        Err(err) => {
                            warn!("failed to resume descendant thread {child_thread_id}: {err}");
                            false
                        }
                    }
                };
                if child_resumed {
                    resume_queue.push_back((child_thread_id, child_depth));
                }
            }
        }

        Ok(resumed_thread_id)
    }

    async fn persisted_child_is_auto_resumable_generation(
        &self,
        tree_root_thread_id: ThreadId,
        child_thread_id: ThreadId,
        state_db_ctx: &dyn state_api::ThreadStateRuntime,
    ) -> bool {
        let Some(metadata) = state_db_ctx
            .get_thread(child_thread_id)
            .await
            .ok()
            .flatten()
        else {
            return false;
        };
        if metadata.archived_at.is_some() {
            return false;
        }
        let Some(agent_path) = metadata
            .agent_path
            .and_then(|path| AgentPath::from_string(path).ok())
        else {
            return true;
        };
        match self
            .persisted_agent_target_for_path(tree_root_thread_id, &agent_path)
            .await
        {
            Ok(Some(target)) => target.thread_id == child_thread_id,
            Ok(None) => false,
            Err(err) => {
                warn!(
                    "skipping persisted child {child_thread_id}: failed to resolve selected generation for path {}: {err}",
                    agent_path.as_str()
                );
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
