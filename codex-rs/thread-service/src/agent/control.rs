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
use agent_runtime::AgentPathReservation;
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
use state_api::DirectionalThreadSpawnEdgeStatus;
use state_api::SortDirection;
use state_api::SortKey;
use state_api::ThreadSpawnEdgeAdmission;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::path::Path;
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

    pub(crate) async fn acquire_runtime_restart_permit(
        &self,
    ) -> ProtocolResult<crate::thread::RuntimeRestartPermit> {
        self.upgrade()?.acquire_runtime_restart_permit().await
    }

    pub(crate) async fn acquire_runtime_restart_completion_permit(
        &self,
    ) -> ProtocolResult<crate::thread::RuntimeRestartPermit> {
        Ok(self
            .upgrade()?
            .acquire_runtime_restart_completion_permit()
            .await)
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
        if let Some(SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id, ..
        })) = session_source.as_ref()
            && self.is_agent_unavailable(*parent_thread_id).await
        {
            return Err(ProtocolErr::ThreadNotFound(*parent_thread_id));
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
                return Err(ProtocolErr::ThreadNotFound(new_thread.thread_id));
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
                                    ProtocolErr::Fatal(format!(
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
                        return Err(ProtocolErr::UnsupportedOperation(format!(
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
            if !registered_count_reservation
                .as_mut()
                .is_some_and(|reservation| {
                    reservation.commit_for_parent(
                        resume_parent_thread_id.expect("registered subagent parent"),
                    )
                })
            {
                self.cleanup_rejected_native_resume(thread_id, true).await;
                return Err(ProtocolErr::ThreadNotFound(thread_id));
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
        let agent_metadata = match persisted_agent_metadata_from_state_metadata(
            thread_id, &metadata,
        ) {
            Some(agent_metadata) => agent_metadata,
            None => {
                // A root thread (no subagent tree facts) persists no `agent_path`,
                // so the subagent metadata conversion returns None. Fall back to the
                // root metadata derivation, mirroring `persisted_agent_metadata`.
                // Subagents without tree facts still fail: we never synthesize a
                // root path for a real subagent.
                let target = self
                    .persisted_agent_target_for_thread_metadata(&metadata)
                    .await
                    .ok()
                    .flatten();
                let root_metadata = target
                    .as_ref()
                    .filter(|target| target.subagent_tree_facts().is_none())
                    .and_then(|_| {
                        root_thread_agent_metadata_from_state_metadata(thread_id, &metadata)
                    });
                root_metadata.ok_or_else(|| {
                    ProtocolErr::UnsupportedOperation(format!(
                        "loaded agent thread `{thread_id}` is missing valid persisted agent metadata"
                    ))
                })?
            }
        };
        let agent_path = agent_metadata.agent_path.as_ref().ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(format!(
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
    pub(crate) async fn close_agent(&self, agent_id: ThreadId) -> ProtocolResult<String> {
        let mut claimed_thread_ids = vec![agent_id];
        claimed_thread_ids.extend(self.live_thread_spawn_descendants(agent_id).await?);
        match self.state.begin_agent_subtree_deletion(&claimed_thread_ids) {
            AgentSubtreeDeletionAdmission::Started => {}
            AgentSubtreeDeletionAdmission::AlreadyDeleted
            | AgentSubtreeDeletionAdmission::Conflict => {
                return Err(ProtocolErr::UnsupportedOperation(format!(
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
                ProtocolErr::UnsupportedOperation(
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
                    ProtocolErr::Fatal(format!(
                        "failed to durably close agent {agent_id} spawn edge: {err}"
                    ))
                })?;
            if !transitioned {
                return Err(ProtocolErr::UnsupportedOperation(format!(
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
                Err(ProtocolErr::ThreadNotFound(_) | ProtocolErr::InternalAgentDied) => {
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
    ) -> ProtocolResult<()> {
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
                    return Err(ProtocolErr::UnsupportedOperation(format!(
                        "agent `{agent_id}` close conflicts with a concurrent subtree change"
                    )));
                }
            }
        }
    }

    pub(crate) async fn delete_agent_subtree(
        &self,
        agent_id: ThreadId,
    ) -> ProtocolResult<AgentSubtreeDeleteResult> {
        let delete_started = std::time::Instant::now();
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
        let live_parent = self.live_agent_directory_tree_facts(agent_id).await.0;
        let persisted_parent = state_db_ctx
            .find_thread_spawn_parent(agent_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to resolve persisted parent for agent {agent_id}: {err}"
                ))
            })?;
        let persisted_thread_exists = state_db_ctx
            .get_thread(agent_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to read persisted metadata for agent {agent_id}: {err}"
                ))
            })?
            .is_some();
        let Some(parent_thread_id) = live_parent.or(persisted_parent) else {
            if !persisted_thread_exists
                && self.state.agent_metadata_for_thread(agent_id).is_none()
            {
                return Ok(AgentSubtreeDeleteResult {
                    outcome: AgentSubtreeDeleteOutcome::AlreadyDeleted,
                    thread_ids: Vec::new(),
                });
            }
            return Err(ProtocolErr::UnsupportedOperation(
                "root and standalone threads cannot be deleted through agent/delete".to_string(),
            ));
        };

        let initially_claimed_thread_ids = self.list_agent_subtree_thread_ids(agent_id).await?;
        match state_db_ctx
            .begin_agent_subtree_deletion(&initially_claimed_thread_ids)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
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
                return Err(ProtocolErr::UnsupportedOperation(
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
                ProtocolErr::Fatal(format!(
                    "failed to stabilize persisted agent subtree {agent_id} for deletion: {err}"
                ))
            })? {
            AgentDeletionAdmission::Started => {}
            AgentDeletionAdmission::AlreadyDeleted | AgentDeletionAdmission::Conflict => {
                state_db_ctx
                    .clear_agent_subtree_deletion(&initially_claimed_thread_ids)
                    .await
                    .map_err(|err| {
                        ProtocolErr::Fatal(format!(
                            "failed to release unstable deletion claim for agent {agent_id}: {err}"
                        ))
                    })?;
                return Err(ProtocolErr::UnsupportedOperation(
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
                    ProtocolErr::Fatal(format!(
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
        self.state.register_agent_metadata(agent_metadata)
    }

    pub(crate) fn reserve_root_scope_agent_path(
        &self,
        agent_path: &AgentPath,
    ) -> ProtocolResult<AgentPathReservation> {
        self.state.reserve_agent_path_registration(agent_path)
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
        let state = self.upgrade()?;
        let mut subtree_thread_ids = vec![agent_id];
        let mut seen_thread_ids = HashSet::from([agent_id]);

        if let Some(state_db_ctx) = state.thread_state_runtime() {
            for descendant_id in state_db_ctx
                .list_thread_spawn_descendants(agent_id)
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!("failed to load thread-spawn descendants: {err}"))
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
        root_thread_id: ThreadId,
        target_thread_id: ThreadId,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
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
                    ProtocolErr::Fatal(format!(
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
                        return Err(ProtocolErr::UnsupportedOperation(format!(
                            "agent thread `{target_thread_id}` is missing persisted agent metadata"
                        )));
                    };
                    if metadata.archived_at.is_some() {
                        return Err(ProtocolErr::UnsupportedOperation(format!(
                            "agent thread `{target_thread_id}` is archived"
                        )));
                    }
                    // The target only needs thread_id/parent/depth, all derived
                    // from the spawn edge. A missing agent_path (e.g. a legacy
                    // or not-yet-materialized metadata row) must not block this:
                    // `persisted_child_is_auto_resumable_generation` treats the
                    // same state as resumable, so rejecting here would be
                    // inconsistent. Only a genuinely absent row (above) or an
                    // archived thread is unavailable.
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
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        let scan = self
            .persisted_agent_path_scan_for_path(root_thread_id, agent_path)
            .await?;
        self.select_persisted_agent_path_target(agent_path, scan.available)
    }

    async fn persisted_agent_path_scan_for_path(
        &self,
        root_thread_id: ThreadId,
        agent_path: &AgentPath,
    ) -> ProtocolResult<PersistedAgentPathScan> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(PersistedAgentPathScan {
                available: Vec::new(),
                unavailable_thread_ids: Vec::new(),
            });
        };
        let mut queue = VecDeque::from([(root_thread_id, 0)]);
        let mut seen = HashSet::from([root_thread_id]);
        let mut available = Vec::new();
        let mut unavailable_thread_ids = Vec::new();
        while let Some((parent_thread_id, parent_depth)) = queue.pop_front() {
            let child_ids = state_db_ctx
                .list_thread_spawn_children_with_status(
                    parent_thread_id,
                    DirectionalThreadSpawnEdgeStatus::Open,
                )
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!(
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
                let unavailable = self.is_agent_unavailable(child_thread_id).await;
                if metadata.agent_path.as_deref() == Some(agent_path.as_str()) {
                    let target = PersistedAgentTarget {
                        thread_id: child_thread_id,
                        parent_thread_id: Some(parent_thread_id),
                        depth: Some(depth),
                    };
                    if unavailable {
                        unavailable_thread_ids.push(child_thread_id);
                    } else {
                        available.push(PersistedAgentPathCandidate { target });
                    }
                }
                // Do not traverse through unavailable agents: their subtree is
                // being (or has been) torn down, matching the previous behavior.
                if unavailable {
                    continue;
                }
                queue.push_back((child_thread_id, depth));
            }
        }
        Ok(PersistedAgentPathScan {
            available,
            unavailable_thread_ids,
        })
    }

    async fn persisted_agent_target_for_global_path(
        &self,
        agent_path: &AgentPath,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        let candidates = self
            .persisted_agent_path_candidates_for_global_path(agent_path)
            .await?;
        self.select_persisted_agent_path_target(agent_path, candidates)
    }

    async fn persisted_agent_path_candidates_for_global_path(
        &self,
        agent_path: &AgentPath,
    ) -> ProtocolResult<Vec<PersistedAgentPathCandidate>> {
        Ok(self
            .persisted_agent_path_scan_for_global_path(agent_path)
            .await?
            .available)
    }

    /// Read-path companion to `persisted_agent_target_for_reference`: returns
    /// the thread id of a persisted agent matching the reference that exists but
    /// is currently unavailable (mid-deletion or deleted), so the read path can
    /// report `ThreadNotFound` like `read_agent` instead of an opaque
    /// "unknown agent target".
    async fn unavailable_persisted_agent_thread_id_for_reference(
        &self,
        current_thread_id: ThreadId,
        current_session_source: &SessionSource,
        agent_reference: &str,
        agent_path: &AgentPath,
    ) -> ProtocolResult<Option<ThreadId>> {
        let scan = if agent_reference.starts_with('/') {
            self.persisted_agent_path_scan_for_global_path(agent_path)
                .await?
        } else {
            let Some(root_thread_id) = self
                .root_thread_id_for_persisted_agent_lookup(
                    current_thread_id,
                    current_session_source,
                )
                .await
            else {
                return Ok(None);
            };
            self.persisted_agent_path_scan_for_path(root_thread_id, agent_path)
                .await?
        };
        let mut thread_ids = scan.unavailable_thread_ids;
        thread_ids.sort_by_key(ToString::to_string);
        thread_ids.dedup();
        Ok(thread_ids.into_iter().next())
    }

    async fn persisted_agent_path_scan_for_global_path(
        &self,
        agent_path: &AgentPath,
    ) -> ProtocolResult<PersistedAgentPathScan> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(PersistedAgentPathScan {
                available: Vec::new(),
                unavailable_thread_ids: Vec::new(),
            });
        };
        let mut anchor = None;
        let mut available = Vec::new();
        let mut unavailable_thread_ids = Vec::new();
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
                let Some(target) = self
                    .persisted_agent_target_for_thread_metadata(&metadata)
                    .await?
                else {
                    continue;
                };
                if !self.persisted_target_matches_agent_path(&metadata, &target, agent_path) {
                    continue;
                }
                if self.is_agent_unavailable(metadata.id).await {
                    unavailable_thread_ids.push(metadata.id);
                    continue;
                }
                // Only materialize a legacy chat path for an available match, so
                // deleted agents never get a backfilled path.
                self.materialize_legacy_chat_agent_path(&mut metadata, &target)
                    .await?;
                available.push(PersistedAgentPathCandidate { target });
            }
            let Some(next_anchor) = page.next_anchor else {
                break;
            };
            anchor = Some(next_anchor);
        }
        Ok(PersistedAgentPathScan {
            available,
            unavailable_thread_ids,
        })
    }

    async fn persisted_agent_target_for_thread_metadata(
        &self,
        metadata: &state_api::ThreadMetadata,
    ) -> ProtocolResult<Option<PersistedAgentTarget>> {
        let state = self.upgrade()?;
        let Some(state_db_ctx) = state.thread_state_runtime() else {
            return Ok(None);
        };
        let root_thread_id = state_db_ctx
            .find_thread_spawn_root(metadata.id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!("failed to load persisted thread-spawn root: {err}"))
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
    ) -> ProtocolResult<()> {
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
                ProtocolErr::Fatal(format!(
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

    async fn persisted_agent_has_open_ancestry(&self, thread_id: ThreadId) -> ProtocolResult<bool> {
        let state = self.upgrade()?;
        let state_db_ctx = state.thread_state_runtime().ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(
                "persisted agent ancestry requires thread state".to_string(),
            )
        })?;
        let Some(root_thread_id) = state_db_ctx
            .find_thread_spawn_root(thread_id)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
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
    ) -> ProtocolResult<(SessionSource, AgentMetadata)> {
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
    ) -> ProtocolResult<(SessionSource, AgentMetadata)> {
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

    fn upgrade(&self) -> ProtocolResult<Arc<ThreadServiceState>> {
        self.manager
            .upgrade()
            .ok_or_else(|| ProtocolErr::UnsupportedOperation("thread manager dropped".to_string()))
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
    ) -> ProtocolResult<Vec<(ThreadId, AgentMetadata)>> {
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
    ) -> ProtocolResult<HashMap<ThreadId, Vec<(ThreadId, AgentMetadata)>>> {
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
    ) -> ProtocolResult<()> {
        let Some(parent_thread_id) = session_source.and_then(thread_spawn_parent_thread_id) else {
            return Ok(());
        };
        let Ok(state) = self.upgrade() else {
            return Err(ProtocolErr::InternalAgentDied);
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
                ProtocolErr::Fatal(format!(
                    "failed to persist thread-spawn edge for {child_thread_id}: {err}"
                ))
            })? {
            ThreadSpawnEdgeAdmission::Persisted => {}
            ThreadSpawnEdgeAdmission::ParentUnavailable => {
                return Err(ProtocolErr::ThreadNotFound(parent_thread_id));
            }
            ThreadSpawnEdgeAdmission::ChildUnavailable => {
                return Err(ProtocolErr::ThreadNotFound(child_thread_id));
            }
        };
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
    ) -> ProtocolResult<ThreadId> {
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
