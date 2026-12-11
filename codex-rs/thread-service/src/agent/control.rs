use crate::agent::AgentStatus;
use crate::agent::spawn_support::reload_spawn_cwd_config;
use crate::runtime_shell_snapshot::ShellSnapshot;
use crate::session::emit_subagent_session_started;
use crate::thread::ResumeThreadWithHistoryOptions;
use crate::thread::ThreadConfigSnapshot;
use crate::thread::ThreadServiceState;
use agent_roles::AgentRoleConfig;
use agent_roles::DEFAULT_ROLE_NAME;
use agent_roles::resolve_role_config;
use agent_runtime::AgentDetails;
use agent_runtime::AgentMetadata;
use agent_runtime::AgentMode;
use agent_runtime::AgentRegistry;
use agent_runtime::AgentSubtreeDeletionAdmission;
use agent_runtime::ListedAgent;
use agent_runtime::LiveAgent;
use agent_runtime::SpawnAgentOptions;
use agent_runtime::SpawnReservation;
use agent_runtime::ThreadLifecycleInputs;
use agent_runtime::ThreadSpawnChild;
use agent_runtime::ThreadSpawnPlanInput;
use agent_runtime::agent_matches_prefix;
use agent_runtime::agent_status_from_event;
use agent_runtime::agent_subtree_thread_ids;
use agent_runtime::build_thread_spawn_children_by_parent;
use agent_runtime::current_agent_path_for_session;
use agent_runtime::direct_subagent_paths_from_children;
use agent_runtime::is_final;
use agent_runtime::list_agents_plan;
use agent_runtime::normalized_thread_lifecycle_from_inputs;
use agent_runtime::prepare_thread_spawn_plan;
use agent_runtime::render_input_preview;
use agent_runtime::resolve_agent_reference_path;
use agent_runtime::root_last_task_message;
use agent_runtime::root_listed_agent;
use agent_runtime::should_ignore_descendant_shutdown_error;
use agent_runtime::should_release_agent_after_thread_request_error;
use agent_runtime::AgentThreadActivityInputs;
use agent_runtime::agent_thread_is_active_from_inputs;
#[cfg(test)]
use agent_runtime::thread_spawn_depth;
use agent_runtime::thread_spawn_descendants;
use agent_runtime::thread_spawn_parent_thread_id;
use futures::StreamExt;
use protocol::AgentPath;
use protocol::SessionId;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
use protocol::error::ProtocolResult;
#[cfg(test)]
use protocol::models::ResponseItem;
use protocol::protocol::InitialHistory;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::Op;
use protocol::protocol::ResumedHistory;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSource;
use state_api::AgentDeletionAdmission;
use state_api::AgentDeletionState;
use state_api::SortDirection;
use state_api::SortKey;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Weak;
use thread_service_api::AgentDirectoryEntry;
use thread_service_api::AgentDirectoryEntrySource;
use thread_service_api::AgentDirectoryListRequest;
use thread_service_api::AgentDirectoryListResult;
use thread_service_api::AgentReferenceResolution;
use thread_service_api::AgentReferenceResolutionRequest;
use thread_service_api::AgentSubtreeDeleteOutcome;
use thread_service_api::AgentSubtreeDeleteResult;
use thread_service_api::LiveThreadActivitySource;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadStateRuntimeSource;
use thread_service_api::ThreadDirectoryMetadata;
use thread_service_api::ThreadLifecycleRuntime;
use thread_store_api::ReadThreadParams;
#[cfg(test)]
use tokio::sync::watch;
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
    /// `ThreadServiceState -> SessionThread -> Session -> SessionServices -> ThreadServiceState`.
    manager: Weak<ThreadServiceState>,
    state: Arc<AgentRegistry>,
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

struct PersistedAgentPathScan {
    available: Vec<PersistedAgentPathCandidate>,
    unavailable_thread_ids: Vec<ThreadId>,
}

fn persisted_directory_ambiguity(
    agent_path: &str,
    candidates: &[AgentDirectoryMetadata],
) -> ProtocolErr {
    let mut thread_ids = candidates
        .iter()
        .filter_map(|candidate| candidate.metadata.agent_id)
        .collect::<Vec<_>>();
    thread_ids.sort_by_key(ToString::to_string);
    thread_ids.dedup();
    ProtocolErr::AgentPathAmbiguous {
        agent_path: agent_path.to_string(),
        thread_ids,
    }
}

impl PersistedAgentTarget {
    fn subagent_tree_facts(&self) -> Option<(ThreadId, i32)> {
        Some((self.parent_thread_id?, self.depth?))
    }
}

impl AgentControl {
    pub(crate) fn new(manager: Weak<ThreadServiceState>, state: Arc<AgentRegistry>) -> Self {
        Self {
            manager,
            state,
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
    ) -> ProtocolResult<ThreadId> {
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
    ) -> ProtocolResult<LiveAgent> {
        Box::pin(self.spawn_agent_internal(config, initial_operation, session_source, options))
            .await
    }

    async fn spawn_agent_internal(
        &self,
        config: config_service::Config,
        initial_operation: Op,
        session_source: Option<SessionSource>,
        options: SpawnAgentOptions,
    ) -> ProtocolResult<LiveAgent> {
        let state = self.upgrade()?;
        let mut reservation = self.state.reserve_spawn_slot(config.agent_max_threads)?;
        let inherited_shell_snapshot = self
            .inherited_shell_snapshot_for_source(&state, session_source.as_ref())
            .await;
        let inherited_exec_policy = self
            .inherited_exec_policy_for_source(&state, session_source.as_ref(), &config)
            .await;
        let (session_source, mut agent_metadata) = match session_source {
            Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_role, .. })) => {
                let (session_source, agent_metadata) = self.prepare_thread_spawn(
                    &mut reservation,
                    &config,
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
        let commit_result = reservation.commit(agent_metadata.clone());
        match commit_result {
            Ok(true) => {}
            Ok(false) => {
                self.cleanup_rejected_spawn(new_thread.thread_id).await;
                return Err(ProtocolErr::ThreadNotFound(new_thread.thread_id));
            }
            Err(err) => {
                self.cleanup_rejected_spawn(new_thread.thread_id).await;
                return Err(err);
            }
        }

        if let Some(SessionSource::SubAgent(
            subagent_source @ SubAgentSource::ThreadSpawn { .. },
        )) = notification_source.as_ref()
        {
            let client_metadata = crate::session::session::AppServerClientMetadata {
                client_name: None,
                client_version: None,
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
    ) -> ProtocolResult<ThreadId> {
        if self.is_agent_unavailable(thread_id).await {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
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
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_role: _, agent_nickname: _ }) => {
                let (resumed_agent_nickname, resumed_agent_role) =
                    if let Some(state_db_ctx) = state_db_ctx.as_ref() {
                        match state_db_ctx.get_thread(thread_id).await {
                        Ok(Some(metadata)) => (
                            metadata.agent_nickname,
                            metadata.agent_role,
                        ),
                        Ok(None) | Err(_) => (None, None),
                    }
                    } else {
                        (None, None)
                    };
                if let Some(metadata) = registered_metadata.as_ref() {
                    registered_count_reservation = self.state.reserve_registered_agent_count(
                        metadata.clone(),
                        config.agent_max_threads,
                    )?;
                    (
                        SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_role: metadata.agent_role.clone(), agent_nickname: metadata.agent_nickname.clone() }),
                        metadata.clone(),
                    )
                } else {
                    self.prepare_thread_spawn(
                        reservation.as_mut().expect("new registration reservation"),
                        &config,
                        resumed_agent_role,
                        AgentMode::Normal,
                        resumed_agent_nickname,
                    )?
                }
            }
            other => {
                let agent_metadata = if let Some(state_db_ctx) = state_db_ctx.as_ref() {
                    match state_db_ctx.get_thread(thread_id).await {
                        Ok(Some(metadata)) => {
                            let target = PersistedAgentTarget {
                                thread_id,
                                parent_thread_id: None,
                                depth: None,
                            };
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
            .ok_or(ProtocolErr::ThreadNotFound(thread_id))?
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
        let resume_parent_thread_id: Option<ThreadId> = None;
        let commit_result = match reservation {
            Some(reservation) => reservation.commit(agent_metadata.clone()),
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
                return Err(ProtocolErr::ThreadNotFound(resumed_thread.thread_id));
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
            if let Some(reservation) = registered_count_reservation.take() {
                reservation.commit();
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
    ) -> ProtocolResult<()> {
        if self.is_agent_unavailable(thread_id).await
            || !self.persisted_agent_has_open_ancestry(thread_id).await?
            || parent_thread_id.is_some_and(|parent| self.state.agent_is_unavailable(parent))
            || metadata
                .agent_path
                .as_ref()
                .is_none_or(|path| self.state.agent_id_for_path(path) != Some(thread_id))
        {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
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
    ) -> ProtocolResult<()> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(format!(
                "loaded agent thread `{thread_id}` is missing persisted state"
            ))
        })?;
        let metadata = state_db_ctx
            .get_thread(thread_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to load persisted metadata for live agent {thread_id}: {err}"
                ))
            })?
            .ok_or(ProtocolErr::ThreadNotFound(thread_id))?;
        if metadata.id != thread_id {
            return Err(ProtocolErr::Fatal(format!(
                "persisted metadata id {} does not match live agent {thread_id}",
                metadata.id
            )));
        }
        // Only sub-agents keep a persisted runtime path. Roots are client-owned
        // and must not be rehydrated into the server agent directory.
        let agent_metadata = persisted_agent_metadata_from_state_metadata(thread_id, &metadata)
            .ok_or_else(|| {
                ProtocolErr::UnsupportedOperation(format!(
                    "loaded agent thread `{thread_id}` is missing valid persisted agent metadata"
                ))
            })?;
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
    ) -> ProtocolResult<String> {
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
    ) -> ProtocolResult<String> {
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
    ) -> ProtocolResult<String> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(ProtocolErr::ThreadNotFound(agent_id));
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
        result: ProtocolResult<String>,
    ) -> ProtocolResult<String> {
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
    pub(crate) async fn shutdown_live_agent(&self, agent_id: ThreadId) -> ProtocolResult<String> {
        let state = self.upgrade()?;
        let result = ThreadLifecycleRuntime::shutdown_live_thread(state.as_ref(), agent_id).await;
        let _ = ThreadLifecycleRuntime::remove_live_thread(state.as_ref(), agent_id).await;
        self.state.release_spawned_thread(agent_id);
        result
    }

    /// Mark `agent_id` as explicitly closed in persisted spawn-edge state, then shut down the
    /// agent and any live descendants reached from the in-memory tree.
    /// Close `agent_id`: shut it down (no server-side subtree cascade; the
    /// client owns thread hierarchy).
    pub(crate) async fn close_agent(&self, agent_id: ThreadId) -> ProtocolResult<String> {
        let claimed_thread_ids = vec![agent_id];
        match self.state.begin_agent_subtree_deletion(&claimed_thread_ids) {
            AgentSubtreeDeletionAdmission::Started => {}
            AgentSubtreeDeletionAdmission::AlreadyDeleted
            | AgentSubtreeDeletionAdmission::Conflict => {
                return Err(ProtocolErr::UnsupportedOperation(format!(
                    "agent `{agent_id}` is already closing, deleting, or unavailable"
                )));
            }
        }
        let result = match self.shutdown_agent_tree_with_descendants(agent_id, Vec::new()).await {
            Ok(result) => Ok(result),
            Err(ProtocolErr::ThreadNotFound(_) | ProtocolErr::InternalAgentDied) => {
                self.state.release_spawned_thread(agent_id);
                Ok(agent_id.to_string())
            }
            Err(err) => Err(err),
        };
        self.state
            .cancel_agent_subtree_deletion(&claimed_thread_ids);
        result
    }

    pub(crate) async fn delete_agent_subtree(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<AgentSubtreeDeleteResult> {
        // Thread hierarchy is client-owned; `agent/delete` deletes exactly the
        // requested thread and never cascades into a server-side spawn subtree.
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Err(ProtocolErr::UnsupportedOperation(
                "agent deletion requires persisted thread state".to_string(),
            ));
        };
        match state_db_ctx
            .get_agent_deletion_state(agent_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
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
                return Err(ProtocolErr::UnsupportedOperation(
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
                    ProtocolErr::Fatal(format!(
                        "failed to persist completed deletion for agent {agent_id}: {err}"
                    ))
                })?;
            return Ok(AgentSubtreeDeleteResult {
                outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                thread_ids: Vec::new(),
            });
        }
        if self.state.agent_is_deleting(agent_id) {
            return Err(ProtocolErr::UnsupportedOperation(
                "agent deletion is already in progress or blocked after a failed rollback"
                    .to_string(),
            ));
        }

        let thread_ids = vec![agent_id];
        match state_db_ctx
            .begin_agent_subtree_deletion(&thread_ids)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to claim persisted agent {agent_id} for deletion: {err}"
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
                return Err(ProtocolErr::UnsupportedOperation(
                    "agent deletion conflicts with an in-progress or blocked deletion".to_string(),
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
                        ProtocolErr::Fatal(format!(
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
                        ProtocolErr::Fatal(format!(
                            "failed to release persisted deletion claim for agent {agent_id}: {err}"
                        ))
                    })?;
                return Err(ProtocolErr::UnsupportedOperation(
                    "agent deletion conflicts with an in-progress or blocked deletion"
                        .to_string(),
                ));
            }
        }

        let previous_active_count = state.active_event_subscriptions().active_count(agent_id);
        let mut newly_archived = false;
        let delete_result = async {
            match self.shutdown_live_agent_record_for_delete(agent_id).await {
                Ok(_) => {}
                Err(err) if should_ignore_descendant_shutdown_error(&err) => {}
                Err(err) => return Err(err),
            }
            state
                .active_event_subscriptions()
                .set_active_count(agent_id, 0);
            match state.archive_thread_for_agent_delete(agent_id).await {
                Ok(archived) => newly_archived = archived,
                Err(err) => return Err(err),
            }
            state_db_ctx
                .delete_thread_subtree(&thread_ids)
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!(
                        "failed to delete persisted agent {agent_id}: {err}"
                    ))
                })?;
            self.state.finish_agent_subtree_deletion(&thread_ids);
            Ok(AgentSubtreeDeleteResult {
                outcome: AgentSubtreeDeleteOutcome::Deleted,
                thread_ids: thread_ids.clone(),
            })
        }
        .await;

        if delete_result.is_err() {
            let mut rollback_failed = false;
            if newly_archived
                && let Err(err) = state.unarchive_thread_after_failed_agent_delete(agent_id).await
            {
                rollback_failed = true;
                warn!(
                    "failed to roll back archived thread {agent_id} after agent deletion failure: {err}"
                );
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
                        state
                            .active_event_subscriptions()
                            .set_active_count(agent_id, previous_active_count);
                        self.state.cancel_agent_subtree_deletion(&thread_ids);
                    }
                    Err(err) => warn!(
                        "failed to clear durable deletion state for agent {agent_id}; keeping unavailable: {err}"
                    ),
                }
            }
        }
        delete_result
    }

    /// Shut down `agent_id` and any live descendants reachable from the in-memory spawn tree.
    #[cfg(test)]
    async fn shutdown_agent_tree(&self, agent_id: ThreadId) -> ProtocolResult<String> {
        let descendant_ids = self.live_thread_spawn_descendants(agent_id).await?;
        self.shutdown_agent_tree_with_descendants(agent_id, descendant_ids)
            .await
    }

    async fn shutdown_agent_tree_with_descendants(
        &self,
        agent_id: ThreadId,
        descendant_ids: Vec<ThreadId>,
    ) -> ProtocolResult<String> {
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

    async fn shutdown_live_agent_record(&self, agent_id: ThreadId) -> ProtocolResult<String> {
        self.shutdown_live_agent(agent_id).await
    }

    async fn shutdown_live_agent_record_for_delete(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<String> {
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
        let Ok(state) = self.upgrade() else {
            // No agent available if upgrade fails.
            return AgentStatus::NotFound;
        };
        ThreadLifecycleRuntime::live_thread_agent_status(state.as_ref(), agent_id)
            .await
            .unwrap_or(AgentStatus::NotFound)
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
        // check: it resolves each open child's lifecycle, which reads that
        // child's rollout. Measure only this segment, under the
        // performance-timings gate so a normal install never reads the
        // clock here. This covers this function alone (open-child enumeration
        // + per-child lifecycle), not the other phases of
        // `view_lifecycle_overlay`.
        let started =
            model_service::performance_timings_enabled().then(std::time::Instant::now);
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
    ) -> ProtocolResult<()> {
        // Root threads register by thread id without path uniqueness: the
        // client owns thread hierarchy and may create multiple roots that
        // share the same `agent_path`.
        self.state
            .register_root_agent_metadata_without_uniqueness(agent_metadata)
    }

    pub(crate) async fn ensure_persisted_agent_path_materialization(
        &self,
        agent_path: &AgentPath,
        expected_thread_id: Option<ThreadId>,
    ) -> ProtocolResult<()> {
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
            1 => Err(ProtocolErr::InvalidRequest(format!(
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
    ) -> ProtocolResult<Vec<ThreadId>> {
        Ok(agent_subtree_thread_ids(
            agent_id,
            self.live_thread_spawn_descendants(agent_id).await?,
        ))
    }

    pub(crate) async fn list_agent_subtree_thread_ids(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<Vec<ThreadId>> {
        // Thread hierarchy is client-owned; the server has no spawn subtree.
        Ok(vec![agent_id])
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
    ) -> ProtocolResult<ThreadId> {
        let resolution = self
            .resolve_agent_reference_in_directory(AgentReferenceResolutionRequest {
                current_thread_id,
                current_session_source: current_session_source.clone(),
                agent_reference: agent_reference.to_string(),
            })
            .await?;
        match resolution {
            AgentReferenceResolution::Live { thread_id } => Ok(thread_id),
            AgentReferenceResolution::PersistedNative {
                thread_id,
                parent_thread_id,
                depth,
                agent_path,
            } => {
                let Some(config) = config else {
                    return Err(ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` not found"
                    )));
                };
                let agent_path = AgentPath::try_from(agent_path.as_str()).map_err(|err| {
                    ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored: {err}"
                    ))
                })?;
                let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None });
                Box::pin(self.resume_single_agent_from_rollout(config, thread_id, session_source))
                    .await?;
                self.state.agent_id_for_path(&agent_path).ok_or_else(|| {
                    ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored"
                    ))
                })
            }
            AgentReferenceResolution::PersistedNativeRoot {
                thread_id,
                agent_path,
            } => {
                let Some(config) = config else {
                    return Err(ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` not found"
                    )));
                };
                let agent_path = AgentPath::try_from(agent_path.as_str()).map_err(|err| {
                    ProtocolErr::UnsupportedOperation(format!(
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
                    return Err(ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` could not be restored"
                    )));
                }
                Ok(thread_id)
            }
            AgentReferenceResolution::Unsupported { message, .. } => {
                Err(ProtocolErr::UnsupportedOperation(message))
            }
            AgentReferenceResolution::NotFound { agent_path } => Err(
                ProtocolErr::UnsupportedOperation(format!("agent path `{agent_path}` not found")),
            ),
        }
    }

    pub(crate) async fn resolve_agent_reference_in_directory(
        &self,
        request: AgentReferenceResolutionRequest,
    ) -> ProtocolResult<AgentReferenceResolution> {
        let current_agent_path = self
            .current_agent_path_with_persisted_metadata(
                request.current_thread_id,
                &request.current_session_source,
            )
            .await;
        let agent_path =
            resolve_agent_reference_path(&current_agent_path, &request.agent_reference)
                .map_err(ProtocolErr::UnsupportedOperation)?;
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
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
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
    ) -> ProtocolResult<Option<ThreadId>> {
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
            let is_live = matches!(entry.source, AgentDirectoryEntrySource::NativeLive);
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
    ) -> ProtocolResult<ThreadId> {
        if self.is_agent_unavailable(target_thread_id).await {
            return Err(ProtocolErr::ThreadNotFound(target_thread_id));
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
            return Err(ProtocolErr::ThreadNotFound(target_thread_id));
        };

        if let Some(config) = config {
            let Some((parent_thread_id, depth)) = target.subagent_tree_facts() else {
                return Ok(target_thread_id);
            };
            let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None });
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
    ) -> ProtocolResult<(ThreadId, AgentMetadata)> {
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
                    .map_err(ProtocolErr::UnsupportedOperation)?;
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
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent target `{target}` is not a visible agent with an open persisted spawn edge"
            )));
        };
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(
                "closing an agent requires persisted thread state".to_string(),
            )
        })?;
        let metadata = state_db_ctx
            .get_thread(persisted_target.thread_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to load persisted metadata for close target {}: {err}",
                    persisted_target.thread_id
                ))
            })?
            .and_then(|metadata| {
                persisted_agent_metadata_from_state_metadata(persisted_target.thread_id, &metadata)
            })
            .ok_or_else(|| {
                ProtocolErr::UnsupportedOperation(format!(
                    "agent target `{target}` is missing valid persisted agent metadata"
                ))
            })?;
        if let Some(expected_agent_path) = expected_agent_path
            && metadata.agent_path.as_ref() != Some(&expected_agent_path)
        {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent target `{target}` changed persisted path during close resolution"
            )));
        }
        Ok((persisted_target.thread_id, metadata))
    }

    async fn persisted_agent_reference_resolution(
        &self,
        target: &PersistedAgentTarget,
        agent_path: &AgentPath,
    ) -> ProtocolResult<AgentReferenceResolution> {
        let state = self.upgrade()?;
        let _stored_thread = state
            .read_stored_thread(ReadThreadParams {
                thread_id: target.thread_id,
                include_archived: true,
                include_history: true,
            })
            .await?;
        let Some((parent_thread_id, depth)) = target.subagent_tree_facts() else {
            return Ok(AgentReferenceResolution::PersistedNativeRoot {
                thread_id: target.thread_id,
                agent_path: agent_path.to_string(),
            });
        };
        Ok(AgentReferenceResolution::PersistedNative {
            thread_id: target.thread_id,
            parent_thread_id,
            depth,
            agent_path: agent_path.to_string(),
        })
    }

    async fn persisted_agent_target_for_thread_id(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        target_thread_id: ThreadId,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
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
        _root_thread_id: ThreadId,
        _target_thread_id: ThreadId,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        // Persisted agent-path directory is client-owned; no server traversal.
        Ok(None)
    }

    async fn root_thread_id_for_persisted_agent_lookup(
        &self,
        current_thread_id: ThreadId,
        _current_session_source: &SessionSource,
    ) -> Option<ThreadId> {
        Some(current_thread_id)
    }

    async fn persisted_agent_target_for_path(
        &self,
        _root_thread_id: ThreadId,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        Ok(None)
    }

    async fn persisted_agent_path_scan_for_path(
        &self,
        _root_thread_id: ThreadId,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<PersistedAgentPathScan> {
        Ok(PersistedAgentPathScan {
            available: Vec::new(),
            unavailable_thread_ids: Vec::new(),
        })
    }

    async fn persisted_agent_target_for_global_path(
        &self,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        Ok(None)
    }

    async fn persisted_agent_path_candidates_for_global_path(
        &self,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<Vec<PersistedAgentPathCandidate>> {
        Ok(Vec::new())
    }

    async fn unavailable_persisted_agent_thread_id_for_reference(
        &self,
        _current_thread_id: ThreadId,
        _current_session_source: &SessionSource,
        _agent_reference: &str,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<Option<ThreadId>> {
        Ok(None)
    }

    async fn persisted_agent_path_scan_for_global_path(
        &self,
        _agent_path: &AgentPath,
    ) -> ProtocolResult<PersistedAgentPathScan> {
        Ok(PersistedAgentPathScan {
            available: Vec::new(),
            unavailable_thread_ids: Vec::new(),
        })
    }

    async fn persisted_agent_target_for_thread_metadata(
        &self,
        metadata: &state_api::ThreadMetadata,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        Ok(Some(PersistedAgentTarget {
            thread_id: metadata.id,
            parent_thread_id: None,
            depth: None,
        }))
    }

    fn persisted_target_matches_agent_path(
        &self,
        _metadata: &state_api::ThreadMetadata,
        _target: &PersistedAgentTarget,
        _agent_path: &AgentPath,
    ) -> bool {
        false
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
        None
    }

    fn select_persisted_agent_path_target(
        &self,
        agent_path: &AgentPath,
        mut candidates: Vec<PersistedAgentPathCandidate>,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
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
    ) -> ProtocolErr {
        let mut thread_ids = candidates
            .into_iter()
            .map(|candidate| candidate.target.thread_id)
            .collect::<Vec<_>>();
        thread_ids.sort_by_key(ToString::to_string);
        thread_ids.dedup();
        ProtocolErr::AgentPathAmbiguous {
            agent_path: agent_path.to_string(),
            thread_ids,
        }
    }

    #[cfg(test)]
    /// Subscribe to status updates for `agent_id`, yielding the latest value and changes.
    pub(crate) async fn subscribe_status(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<watch::Receiver<AgentStatus>> {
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
    ) -> ProtocolResult<Vec<ListedAgent>> {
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
    ) -> ProtocolResult<AgentDetails> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(ProtocolErr::ThreadNotFound(agent_id));
        }
        if !self
            .agent_id_visible_for_read(current_thread_id, current_session_source, agent_id)
            .await?
        {
            if self.agent_metadata_for_read(agent_id).await.is_none() {
                return Err(ProtocolErr::ThreadNotFound(agent_id));
            }
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent `{agent_id}` is not visible from the current agent directory"
            )));
        }
        self.read_resolved_agent(agent_id).await
    }

    pub(crate) async fn read_resolved_agent(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<AgentDetails> {
        if self.is_agent_unavailable(agent_id).await {
            return Err(ProtocolErr::ThreadNotFound(agent_id));
        }
        let Some(metadata) = self.agent_metadata_for_read(agent_id).await else {
            return Err(ProtocolErr::ThreadNotFound(agent_id));
        };

        let Some(agent_name) = metadata.agent_path else {
            return Err(ProtocolErr::UnsupportedOperation(format!(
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
    ) -> ProtocolResult<bool> {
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

        Ok(false)
    }

    async fn agent_metadata_for_read(&self, agent_id: ThreadId) -> Option<AgentMetadata> {
        if self.is_agent_unavailable(agent_id).await {
            return None;
        }
        if let Some(metadata) = self.state.agent_metadata_for_thread(agent_id) {
            return Some(metadata);
        }
        let state = self.upgrade().ok()?;
        let state_db_ctx = state.thread_state_runtime()?;
        self.persisted_agent_metadata(agent_id, state_db_ctx.as_ref())
            .await
    }

    pub(crate) async fn list_agent_directory(
        &self,
        request: AgentDirectoryListRequest,
    ) -> ProtocolResult<AgentDirectoryListResult> {
        let state = self.upgrade()?;
        let durable_unavailable_agent_ids = if let Some(state_db_ctx) = state.thread_state_runtime()
        {
            state_db_ctx
                .list_unavailable_agent_ids()
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!(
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
            .map_err(ProtocolErr::UnsupportedOperation)?;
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
        .map_err(ProtocolErr::UnsupportedOperation)?;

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
    ) -> ProtocolResult<Vec<ThreadDirectoryMetadata>> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime();
        let durable_unavailable_agent_ids = if let Some(state_db_ctx) = state_db_ctx.as_ref() {
            state_db_ctx
                .list_unavailable_agent_ids()
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!(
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
    ) -> ProtocolResult<Option<ThreadDirectoryMetadata>> {
        if self.state.agent_is_unavailable(thread_id)
            || durable_unavailable_agent_ids.contains(&thread_id)
        {
            return Ok(None);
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
            ProtocolErr::Fatal(format!(
                "failed to load persisted directory metadata for {thread_id}: {err}"
            ))
        })?
        else {
            return Ok(None);
        };
        if metadata.archived_at.is_some() {
            return Ok(None);
        }
        let agent_metadata = persisted_agent_metadata_from_state_metadata(thread_id, &metadata);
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
        if self.agent_thread_is_live(thread_id).await {
            AgentDirectoryEntrySource::NativeLive
        } else {
            AgentDirectoryEntrySource::Persisted
        }
    }

    async fn live_agent_directory_tree_facts(
        &self,
        _thread_id: ThreadId,
    ) -> (Option<ThreadId>, Option<i32>) {
        // Parent/depth are no longer carried on the session source.
        (None, None)
    }

    async fn registered_agent_directory_metadata(
        &self,
        root_thread_id: Option<ThreadId>,
        resolved_prefix: Option<&AgentPath>,
        fail_on_ambiguity: bool,
    ) -> ProtocolResult<Vec<AgentDirectoryMetadata>> {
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
        let _scoped_thread_ids = if let Some(root_thread_id) = root_thread_id {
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
        Ok(registered_agents)
    }

    async fn append_global_persisted_agent_directory_metadata(
        &self,
        registered_agents: &mut Vec<AgentDirectoryMetadata>,
        registered_thread_ids: &mut HashSet<ThreadId>,
        registered_agent_paths: &mut HashSet<String>,
        resolved_prefix: Option<&AgentPath>,
        fail_on_ambiguity: bool,
    ) -> ProtocolResult<()> {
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
                    ProtocolErr::Fatal(format!("failed to load persisted agent directory: {err}"))
                })?;
            for metadata in page.items {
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
        None
    }

    async fn config_for_persisted_root_resume(
        &self,
        mut config: config_service::Config,
        thread_id: ThreadId,
    ) -> ProtocolResult<config_service::Config> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(config);
        };
        if let Some(metadata) = state_db_ctx.get_thread(thread_id).await.map_err(|err| {
            ProtocolErr::Fatal(format!("failed to load persisted root metadata: {err}"))
        })? {
            config.cwd = metadata.cwd.try_into().map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "persisted root cwd for thread {thread_id} is invalid: {err}"
                ))
            })?;
            return reload_spawn_cwd_config(&config)
                .await
                .map_err(|err| ProtocolErr::UnsupportedOperation(err.to_string()));
        }
        Ok(config)
    }

    async fn current_agent_path_with_persisted_metadata(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
    ) -> AgentPath {
        // Agent identity is client-owned; the server no longer resolves a
        // persisted path for the current thread.
        let _ = (current_thread_id, current_session_source);
        AgentPath::root()
    }

    async fn persisted_thread_spawn_root(&self, _thread_id: ThreadId) -> Option<ThreadId> {
        // No persisted spawn-edge tree exists server-side.
        None
    }

    async fn persisted_agent_has_open_ancestry(&self, _thread_id: ThreadId) -> ProtocolResult<bool> {
        // No persisted spawn-edge tree exists server-side.
        Ok(false)
    }

    async fn persisted_final_agent_status(&self, thread_id: ThreadId) -> Option<AgentStatus> {
        let state = self.upgrade().ok()?;
        // Resolve the rollout path from one SQLite metadata read (cheap).
        let rollout_path = state.thread_rollout_path(thread_id).await;
        // Read the last status event with a backward tail scan. This never
        // materializes the full rollout and never re-scans the session
        // directory, so a finished child whose rollout is hundreds of
        // megabytes costs a few blocks, not a full read.
        let latest_status = match rollout_path {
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
        latest_status
            .clone()
            .filter(is_final)
            .or_else(|| {
                matches!(latest_status, Some(AgentStatus::Interrupted))
                    .then_some(AgentStatus::Interrupted)
            })
    }

    fn prepare_thread_spawn(
        &self,
        reservation: &mut SpawnReservation,
        config: &config_service::Config,
        agent_role: Option<String>,
        agent_mode: AgentMode,
        preferred_agent_nickname: Option<String>,
    ) -> ProtocolResult<(SessionSource, AgentMetadata)> {
        self.prepare_thread_spawn_with_roles(
            reservation,
            &config.agent_roles,
            agent_role,
            agent_mode,
            preferred_agent_nickname,
        )
    }

    fn prepare_thread_spawn_with_roles(
        &self,
        reservation: &mut SpawnReservation,
        agent_roles: &std::collections::BTreeMap<String, AgentRoleConfig>,
        agent_role: Option<String>,
        agent_mode: AgentMode,
        preferred_agent_nickname: Option<String>,
    ) -> ProtocolResult<(SessionSource, AgentMetadata)> {
        let role_name = agent_role.as_deref().unwrap_or(DEFAULT_ROLE_NAME);
        let configured_candidates = resolve_role_config(agent_roles, role_name)
            .and_then(|role| role.nickname_candidates.as_deref());
        prepare_thread_spawn_plan(
            reservation,
            ThreadSpawnPlanInput {
                agent_role,
                agent_mode,
                configured_nickname_candidates: configured_candidates,
                preferred_agent_nickname: preferred_agent_nickname.as_deref(),
            },
        )
    }

    fn upgrade(&self) -> ProtocolResult<Arc<ThreadServiceState>> {
        self.manager
            .upgrade()
            .ok_or_else(|| ProtocolErr::UnsupportedOperation("thread manager dropped".to_string()))
    }

    async fn inherited_shell_snapshot_for_source(
        &self,
        _state: &Arc<ThreadServiceState>,
        _session_source: Option<&SessionSource>,
    ) -> Option<Arc<ShellSnapshot>> {
        // The server no longer knows the parent thread id (the client owns
        // thread hierarchy), so it cannot inherit a parent shell snapshot.
        None
    }

    async fn inherited_exec_policy_for_source(
        &self,
        _state: &Arc<ThreadServiceState>,
        _session_source: Option<&SessionSource>,
        _child_config: &config_service::Config,
    ) -> Option<Arc<permissions_service::ExecPolicyManager>> {
        // No parent thread id is known server-side, so no parent exec policy is
        // inherited. The client owns spawn hierarchy and can pass policy itself.
        None
    }

    async fn open_thread_spawn_children(
        &self,
        _parent_thread_id: ThreadId,
    ) -> ProtocolResult<Vec<(ThreadId, AgentMetadata)>> {
        // Thread hierarchy is client-owned; the server keeps no spawn-edge tree.
        Ok(Vec::new())
    }

    async fn live_thread_spawn_children(
        &self,
    ) -> ProtocolResult<HashMap<ThreadId, Vec<(ThreadId, AgentMetadata)>>> {
        // Thread hierarchy is client-owned; the server keeps no spawn-edge tree.
        Ok(HashMap::new())
    }

    async fn persist_thread_spawn_edge_for_source(
        &self,
        _child_thread_id: ThreadId,
        _session_source: Option<&SessionSource>,
    ) -> ProtocolResult<()> {
        // No persisted spawn-edge table exists anymore.
        Ok(())
    }

    pub(crate) async fn resolve_agent_reference_for_read(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_reference: &str,
    ) -> ProtocolResult<ThreadId> {
        let current_agent_path = self.current_agent_path(current_thread_id, current_session_source);
        let agent_path = resolve_agent_reference_path(&current_agent_path, agent_reference)
            .map_err(ProtocolErr::UnsupportedOperation)?;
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
                return Err(ProtocolErr::ThreadNotFound(target.thread_id));
            }
            return Ok(target.thread_id);
        }
        if let Some(thread_id) = self
            .unavailable_persisted_agent_thread_id_for_reference(
                current_thread_id,
                current_session_source,
                agent_reference,
                &agent_path,
            )
            .await?
        {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
        }
        Err(ProtocolErr::UnsupportedOperation(format!(
            "unknown agent target `{}`",
            agent_path.as_str()
        )))
    }

    async fn live_thread_spawn_descendants(
        &self,
        root_thread_id: ThreadId,
    ) -> ProtocolResult<Vec<ThreadId>> {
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
    // The server no longer persists an agent path; there is no persisted
    // agent-path identity to reconstruct.
    let _ = (thread_id, metadata);
    None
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
    ) -> ProtocolResult<ThreadId> {
        // Thread hierarchy is client-owned; the server resumes exactly this
        // thread and never traverses a spawn subtree.
        Box::pin(self.resume_single_agent_from_rollout(config, thread_id, session_source)).await
    }

    async fn persisted_child_is_auto_resumable_generation(
        &self,
        _tree_root_thread_id: ThreadId,
        _child_thread_id: ThreadId,
        _state_db_ctx: &dyn state_api::ThreadStateRuntime,
    ) -> bool {
        // No persisted agent-path tree exists server-side.
        false
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
