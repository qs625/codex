use super::*;
use protocol::protocol::validate_thread_goal_objective;
use state_api::protocol_goal_from_state;
use state_api::state_goal_status_from_protocol;
use state_api::validate_thread_goal_budget;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadInspectionRuntime;

struct GoalMutationMaterialization {
    state_db: StateDbHandle,
    rollout_path: PathBuf,
    is_live: bool,
}

/// Resolve where a thread's durable goal facts live.
///
/// `Ok(None)` means the thread has neither a live snapshot nor a persisted
/// rollout (for example a freshly created thread that has not materialized
/// yet). Mutations treat that as `thread not found`; the read-only goal lookup
/// treats it as "no goal".
async fn resolve_goal_location<
    LiveLookup,
    LiveFuture,
    LiveError,
    PathLookup,
    PathFuture,
    PathError,
>(
    thread_id: ThreadId,
    live_lookup: LiveLookup,
    path_lookup: PathLookup,
) -> Result<Option<(PathBuf, bool)>, JSONRPCErrorError>
where
    LiveLookup: FnOnce() -> LiveFuture,
    LiveFuture: std::future::Future<Output = Result<thread_service_api::LiveThreadInfo, LiveError>>,
    PathLookup: FnOnce() -> PathFuture,
    PathFuture: std::future::Future<Output = Result<Option<PathBuf>, PathError>>,
    PathError: std::fmt::Display,
{
    match live_lookup().await {
        Ok(info) => Ok(Some((
            info.rollout_path.ok_or_else(|| {
                invalid_request(format!(
                    "ephemeral thread does not support goals: {thread_id}"
                ))
            })?,
            true,
        ))),
        Err(_) => Ok(path_lookup()
            .await
            .map_err(|err| {
                internal_error(format!("failed to locate thread id {thread_id}: {err}"))
            })?
            .map(|path| (path, false))),
    }
}

async fn resolve_goal_mutation_location<
    LiveLookup,
    LiveFuture,
    LiveError,
    PathLookup,
    PathFuture,
    PathError,
>(
    thread_id: ThreadId,
    live_lookup: LiveLookup,
    path_lookup: PathLookup,
) -> Result<(PathBuf, bool), JSONRPCErrorError>
where
    LiveLookup: FnOnce() -> LiveFuture,
    LiveFuture: std::future::Future<Output = Result<thread_service_api::LiveThreadInfo, LiveError>>,
    PathLookup: FnOnce() -> PathFuture,
    PathFuture: std::future::Future<Output = Result<Option<PathBuf>, PathError>>,
    PathError: std::fmt::Display,
{
    resolve_goal_location(thread_id, live_lookup, path_lookup)
        .await?
        .ok_or_else(|| thread_not_found_error(thread_id))
}

#[derive(Clone)]
pub(crate) struct ThreadGoalRequestProcessor {
    thread_runtime: Arc<dyn LiveThreadGoalRuntime>,
    live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    outgoing: Arc<OutgoingMessageSender>,
    config: Arc<Config>,
    thread_state_manager: ThreadStateManager,
    state_db: Option<StateDbHandle>,
}

impl ThreadGoalRequestProcessor {
    pub(crate) fn new<R>(
        thread_runtime: Arc<R>,
        outgoing: Arc<OutgoingMessageSender>,
        config: Arc<Config>,
        thread_state_manager: ThreadStateManager,
        state_db: Option<StateDbHandle>,
    ) -> Self
    where
        R: LiveThreadGoalRuntime + LiveThreadInspectionRuntime + 'static,
    {
        let live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime> = thread_runtime.clone();
        let thread_runtime: Arc<dyn LiveThreadGoalRuntime> = thread_runtime;
        Self {
            thread_runtime,
            live_thread_inspection,
            outgoing,
            config,
            thread_state_manager,
            state_db,
        }
    }

    pub(crate) async fn thread_goal_set(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadGoalSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_goal_set_inner(request_id, params)
            .await
            .map(|()| None)
    }

    pub(crate) async fn thread_goal_get(
        &self,
        params: ThreadGoalGetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_goal_get_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_goal_clear(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadGoalClearParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_goal_clear_inner(request_id, params)
            .await
            .map(|()| None)
    }

    pub(crate) async fn emit_resume_goal_snapshot_and_continue(&self, thread_id: ThreadId) {
        if !self.config.features.enabled(Feature::Goals) {
            return;
        }
        self.emit_thread_goal_snapshot(thread_id).await;
        // App-server owns resume response and snapshot ordering, so wait until
        // those are sent before letting core start goal continuation.
        if let Err(err) = self
            .thread_runtime
            .continue_thread_active_goal_if_idle(thread_id)
            .await
        {
            tracing::warn!("failed to continue active goal after resume: {err}");
        }
    }

    pub(crate) async fn pending_resume_goal_state(&self) -> (bool, Option<StateDbHandle>) {
        let emit_thread_goal_update = self.config.features.enabled(Feature::Goals);
        let thread_goal_state_db = if emit_thread_goal_update {
            self.state_db.clone()
        } else {
            None
        };
        (emit_thread_goal_update, thread_goal_state_db)
    }

    async fn thread_goal_set_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadGoalSetParams,
    ) -> Result<(), JSONRPCErrorError> {
        let (thread_id, materialization) = self
            .prepare_goal_mutation(params.thread_id.as_str())
            .await?;
        let GoalMutationMaterialization {
            state_db,
            is_live,
            ..
        } = materialization;
        let listener_command_tx = self.listener_command_tx(thread_id).await;
        let status = params
            .status
            .map(|status| state_goal_status_from_protocol(status.to_core()));
        let objective = params.objective.as_deref().map(str::trim);

        if let Some(objective) = objective {
            validate_thread_goal_objective(objective).map_err(invalid_request)?;
        }
        validate_thread_goal_budget(params.token_budget.flatten())
            .map_err(|err| invalid_request(err.to_string()))?;

        if is_live
            && let Err(err) = self
                .thread_runtime
                .prepare_thread_external_goal_mutation(thread_id)
                .await
        {
            tracing::warn!("failed to prepare external goal mutation: {err}");
        }

        let (goal, previous_status) = (if let Some(objective) = objective {
            let existing_goal = state_db
                .get_thread_goal(thread_id)
                .await
                .map_err(|err| invalid_request(err.to_string()))?;
            if let Some(goal) = existing_goal.as_ref() {
                let previous_status = ExternalGoalPreviousStatus::from(goal);
                state_db
                    .update_thread_goal(
                        thread_id,
                        state::ThreadGoalUpdate {
                            objective: Some(objective.to_string()),
                            status,
                            token_budget: params.token_budget,
                            expected_goal_id: Some(goal.goal_id.clone()),
                        },
                    )
                    .await
                    .and_then(|goal| {
                        goal.ok_or_else(|| {
                            anyhow::anyhow!(
                                "cannot update goal for thread {thread_id}: no goal exists"
                            )
                        })
                    })
                    .map(|goal| (goal, previous_status))
            } else {
                let previous_status = ExternalGoalPreviousStatus::NewGoal;
                state_db
                    .replace_thread_goal(
                        thread_id,
                        objective,
                        status.unwrap_or(state::ThreadGoalStatus::Active),
                        params.token_budget.flatten(),
                    )
                    .await
                    .map(|goal| (goal, previous_status))
            }
        } else {
            let existing_goal = state_db
                .get_thread_goal(thread_id)
                .await
                .map_err(|err| invalid_request(err.to_string()))?;
            let Some(existing_goal) = existing_goal else {
                return Err(invalid_request(format!(
                    "cannot update goal for thread {thread_id}: no goal exists"
                )));
            };
            let previous_status = ExternalGoalPreviousStatus::from(&existing_goal);
            state_db
                .update_thread_goal(
                    thread_id,
                    state::ThreadGoalUpdate {
                        objective: None,
                        status,
                        token_budget: params.token_budget,
                        expected_goal_id: None,
                    },
                )
                .await
                .and_then(|goal| {
                    goal.ok_or_else(|| {
                        anyhow::anyhow!("cannot update goal for thread {thread_id}: no goal exists")
                    })
                })
                .map(|goal| (goal, previous_status))
        })
        .map_err(|err| invalid_request(err.to_string()))?;
        let external_goal_set = ExternalGoalSet {
            goal: goal.clone(),
            previous_status,
        };
        let goal = api_thread_goal_from_state(goal);
        self.outgoing
            .send_response(
                request_id.clone(),
                ThreadGoalSetResponse { goal: goal.clone() },
            )
            .await;
        self.emit_thread_goal_updated_ordered(thread_id, goal, listener_command_tx)
            .await;
        if is_live
            && let Err(err) = self
                .thread_runtime
                .apply_thread_external_goal_set(thread_id, external_goal_set)
                .await
        {
            tracing::warn!("failed to apply external goal set runtime effects: {err}");
        }
        Ok(())
    }

    async fn thread_goal_get_inner(
        &self,
        params: ThreadGoalGetParams,
    ) -> Result<ThreadGoalGetResponse, JSONRPCErrorError> {
        if !self.config.features.enabled(Feature::Goals) {
            return Err(invalid_request("goals feature is disabled"));
        }

        let thread_id = parse_thread_id(params.thread_id.as_str())?;
        let Some(state_db) = self.state_db_for_goal_read(thread_id).await? else {
            // The thread has neither a live snapshot nor a persisted rollout
            // (a freshly created thread that has not materialized yet). Goal
            // reads are idempotent: report no goal instead of failing so
            // clients that poll right after creation do not surface a
            // "thread not found" error. Goal mutations still fail closed.
            return Ok(ThreadGoalGetResponse { goal: None });
        };
        let goal = state_db
            .get_thread_goal(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to read thread goal: {err}")))?
            .map(api_thread_goal_from_state);
        Ok(ThreadGoalGetResponse { goal })
    }

    async fn thread_goal_clear_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadGoalClearParams,
    ) -> Result<(), JSONRPCErrorError> {
        let (thread_id, materialization) = self
            .prepare_goal_mutation(params.thread_id.as_str())
            .await?;
        let GoalMutationMaterialization {
            state_db, is_live, ..
        } = materialization;

        if is_live
            && let Err(err) = self
                .thread_runtime
                .prepare_thread_external_goal_mutation(thread_id)
                .await
        {
            tracing::warn!("failed to prepare external goal clear mutation: {err}");
        }

        let listener_command_tx = self.listener_command_tx(thread_id).await;
        let cleared = state_db
            .delete_thread_goal(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to clear thread goal: {err}")))?;

        if cleared
            && is_live
            && let Err(err) = self
                .thread_runtime
                .apply_thread_external_goal_clear(thread_id)
                .await
        {
            tracing::warn!("failed to apply external goal clear runtime effects: {err}");
        }

        self.outgoing
            .send_response(request_id, ThreadGoalClearResponse { cleared })
            .await;
        if cleared {
            self.emit_thread_goal_cleared_ordered(thread_id, listener_command_tx)
                .await;
        }
        Ok(())
    }

    async fn resolve_goal_mutation_materialization(
        &self,
        thread_id: ThreadId,
    ) -> Result<GoalMutationMaterialization, JSONRPCErrorError> {
        let thread_id_string = thread_id.to_string();
        let (rollout_path, is_live) = resolve_goal_mutation_location(
            thread_id,
            || self.live_thread_inspection.live_thread_info(thread_id),
            || {
                rollout::find_thread_path_by_id_str(
                    &self.config.codex_home,
                    &thread_id_string,
                    self.state_db.as_deref(),
                )
            },
        )
        .await?;
        let state_db = self
            .state_db
            .clone()
            .ok_or_else(|| internal_error("sqlite state db unavailable for thread goals"))?;
        Ok(GoalMutationMaterialization {
            state_db,
            rollout_path,
            is_live,
        })
    }

    async fn prepare_goal_mutation(
        &self,
        raw_thread_id: &str,
    ) -> Result<(ThreadId, GoalMutationMaterialization), JSONRPCErrorError> {
        if !self.config.features.enabled(Feature::Goals) {
            return Err(invalid_request("goals feature is disabled"));
        }
        let thread_id = parse_thread_id(raw_thread_id)?;
        let materialization = self
            .resolve_goal_mutation_materialization(thread_id)
            .await?;
        reconcile_rollout(
            Some(materialization.state_db.as_ref()),
            materialization.rollout_path.as_path(),
            self.config.model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ None,
            /*new_thread_memory_mode*/ None,
        )
        .await;
        Ok((thread_id, materialization))
    }

    async fn listener_command_tx(
        &self,
        thread_id: ThreadId,
    ) -> Option<tokio::sync::mpsc::UnboundedSender<ThreadListenerCommand>> {
        let thread_state = self
            .thread_state_manager
            .existing_thread_state(thread_id)
            .await?;
        let thread_state = thread_state.lock().await;
        thread_state.listener_command_tx()
    }

    async fn state_db_for_materialized_thread(
        &self,
        thread_id: ThreadId,
    ) -> Result<StateDbHandle, JSONRPCErrorError> {
        self.resolve_goal_mutation_materialization(thread_id)
            .await
            .map(|materialization| materialization.state_db)
    }

    /// Like [`Self::state_db_for_materialized_thread`], but returns `None`
    /// instead of `thread not found` when the thread is not materialized yet.
    async fn state_db_for_goal_read(
        &self,
        thread_id: ThreadId,
    ) -> Result<Option<StateDbHandle>, JSONRPCErrorError> {
        let thread_id_string = thread_id.to_string();
        let location = resolve_goal_location(
            thread_id,
            || self.live_thread_inspection.live_thread_info(thread_id),
            || {
                rollout::find_thread_path_by_id_str(
                    &self.config.codex_home,
                    &thread_id_string,
                    self.state_db.as_deref(),
                )
            },
        )
        .await?;
        if location.is_none() {
            return Ok(None);
        }
        let state_db = self
            .state_db
            .clone()
            .ok_or_else(|| internal_error("sqlite state db unavailable for thread goals"))?;
        Ok(Some(state_db))
    }

    async fn emit_thread_goal_snapshot(&self, thread_id: ThreadId) {
        let state_db = match self.state_db_for_materialized_thread(thread_id).await {
            Ok(state_db) => state_db,
            Err(err) => {
                warn!(
                    "failed to open state db before emitting thread goal resume snapshot for {thread_id}: {}",
                    err.message
                );
                return;
            }
        };
        let listener_command_tx = self.listener_command_tx(thread_id).await;
        if let Some(listener_command_tx) = listener_command_tx {
            let command = crate::thread_state::ThreadListenerCommand::EmitThreadGoalSnapshot {
                state_db: state_db.clone(),
            };
            if listener_command_tx.send(command).is_ok() {
                return;
            }
            warn!(
                "failed to enqueue thread goal snapshot for {thread_id}: listener command channel is closed"
            );
        }
        send_thread_goal_snapshot_notification(&self.outgoing, thread_id, &state_db).await;
    }

    async fn emit_thread_goal_updated_ordered(
        &self,
        thread_id: ThreadId,
        goal: ThreadGoal,
        listener_command_tx: Option<tokio::sync::mpsc::UnboundedSender<ThreadListenerCommand>>,
    ) {
        if let Some(listener_command_tx) = listener_command_tx {
            let command = crate::thread_state::ThreadListenerCommand::EmitThreadGoalUpdated {
                goal: goal.clone(),
            };
            if listener_command_tx.send(command).is_ok() {
                return;
            }
            warn!(
                "failed to enqueue thread goal update for {thread_id}: listener command channel is closed"
            );
        }
        self.outgoing
            .send_server_notification(ServerNotification::ThreadGoalUpdated(
                ThreadGoalUpdatedNotification {
                    thread_id: thread_id.to_string(),
                    turn_id: None,
                    goal,
                },
            ))
            .await;
    }

    async fn emit_thread_goal_cleared_ordered(
        &self,
        thread_id: ThreadId,
        listener_command_tx: Option<tokio::sync::mpsc::UnboundedSender<ThreadListenerCommand>>,
    ) {
        if let Some(listener_command_tx) = listener_command_tx {
            let command = crate::thread_state::ThreadListenerCommand::EmitThreadGoalCleared;
            if listener_command_tx.send(command).is_ok() {
                return;
            }
            warn!(
                "failed to enqueue thread goal clear for {thread_id}: listener command channel is closed"
            );
        }
        self.outgoing
            .send_server_notification(ServerNotification::ThreadGoalCleared(
                ThreadGoalClearedNotification {
                    thread_id: thread_id.to_string(),
                },
            ))
            .await;
    }
}

pub(super) fn api_thread_goal_from_state(goal: state::ThreadGoal) -> ThreadGoal {
    protocol_goal_from_state(goal).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn goal_mutation_location_reads_live_fact_once_without_cold_fallback() {
        let thread_id = ThreadId::new();
        let rollout_path = PathBuf::from("/tmp/live-rollout.jsonl");
        let live_reads = AtomicUsize::new(0);
        let path_reads = AtomicUsize::new(0);

        let resolved = resolve_goal_mutation_location(
            thread_id,
            || async {
                live_reads.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>(thread_service_api::LiveThreadInfo {
                    session_id: thread_id.into(),
                    rollout_path: Some(rollout_path.clone()),
                })
            },
            || async {
                path_reads.fetch_add(1, Ordering::SeqCst);
                Ok::<_, anyhow::Error>(Some(PathBuf::from("/tmp/cold-rollout.jsonl")))
            },
        )
        .await
        .expect("live thread should resolve");

        assert_eq!(resolved, (rollout_path, true));
        assert_eq!(live_reads.load(Ordering::SeqCst), 1);
        assert_eq!(path_reads.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn goal_mutation_location_reads_live_and_cold_facts_once() {
        let thread_id = ThreadId::new();
        let rollout_path = PathBuf::from("/tmp/cold-rollout.jsonl");
        let live_reads = AtomicUsize::new(0);
        let path_reads = AtomicUsize::new(0);

        let resolved = resolve_goal_mutation_location(
            thread_id,
            || async {
                live_reads.fetch_add(1, Ordering::SeqCst);
                Err::<thread_service_api::LiveThreadInfo, _>(())
            },
            || async {
                path_reads.fetch_add(1, Ordering::SeqCst);
                Ok::<_, anyhow::Error>(Some(rollout_path.clone()))
            },
        )
        .await
        .expect("cold thread should resolve");

        assert_eq!(resolved, (rollout_path, false));
        assert_eq!(live_reads.load(Ordering::SeqCst), 1);
        assert_eq!(path_reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn goal_mutation_location_rejects_ephemeral_live_and_missing_cold_threads() {
        let thread_id = ThreadId::new();
        let ephemeral = resolve_goal_mutation_location(
            thread_id,
            || async {
                Ok::<_, ()>(thread_service_api::LiveThreadInfo {
                    session_id: thread_id.into(),
                    rollout_path: None,
                })
            },
            || async {
                panic!("ephemeral live thread must not fall back to persisted lookup");
                #[allow(unreachable_code)]
                Ok::<_, anyhow::Error>(None)
            },
        )
        .await
        .expect_err("ephemeral live thread should be rejected");
        assert!(ephemeral.message.contains("ephemeral thread"));

        let missing = resolve_goal_mutation_location(
            thread_id,
            || async { Err::<thread_service_api::LiveThreadInfo, _>(()) },
            || async { Ok::<_, anyhow::Error>(None) },
        )
        .await
        .expect_err("missing cold thread should be rejected");
        assert!(missing.message.contains("thread not found"));
    }

    #[tokio::test]
    async fn goal_read_location_reports_none_for_missing_thread() {
        let thread_id = ThreadId::new();
        let location = resolve_goal_location(
            thread_id,
            || async { Err::<thread_service_api::LiveThreadInfo, _>(()) },
            || async { Ok::<_, anyhow::Error>(None) },
        )
        .await
        .expect("missing thread should not be an internal error");
        assert!(location.is_none());
    }
}
