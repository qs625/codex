// Archive cluster lifted out of `ops.rs`. Behavior-preserving move: method
// bodies are byte-identical to their previous definitions; only the module
// location changed. This module is a sibling of `ops` under `thread_processor`
// and shares that same enclosing scope via `use super::*`, so the
// `ThreadRequestProcessor` private fields stay reachable.
use super::*;

impl ThreadRequestProcessor {
    pub(super) async fn prepare_thread_for_archive(&self, thread_id: ThreadId) {
        self.thread_archive_deps()
            .prepare_thread_for_archive(thread_id)
            .await;
    }

    pub(super) fn thread_archive_deps(&self) -> ThreadArchiveDeps {
        ThreadArchiveDeps {
            live_thread_inspection: Arc::clone(&self.live_thread_inspection),
            thread_lifecycle_runtime: Arc::clone(&self.thread_lifecycle_runtime),
            outgoing: Arc::clone(&self.outgoing),
            pending_thread_unloads: Arc::clone(&self.pending_thread_unloads),
            thread_state_manager: self.thread_state_manager.clone(),
            thread_watch_manager: self.thread_watch_manager.clone(),
        }
    }

    pub(super) fn close_agent_archive_deps(&self) -> CloseAgentArchiveDeps {
        CloseAgentArchiveDeps {
            archive: self.thread_archive_deps(),
            thread_store: Arc::clone(&self.thread_store),
            thread_lifecycle_locks: self.thread_lifecycle_locks.clone(),
        }
    }

    pub(super) async fn agent_delete_response(
        &self,
        params: AgentDeleteParams,
    ) -> Result<AgentDeleteResponse, JSONRPCErrorError> {
        let thread_id = parse_thread_id(&params.thread_id)?;
        // Thread hierarchy is client-owned; the server deletes exactly this
        // thread and locks only its lifecycle.
        let lifecycle_thread_ids = vec![thread_id];
        let _thread_lifecycle_guards = self
            .thread_lifecycle_locks
            .acquire_all(lifecycle_thread_ids, "agent/delete")
            .await?;
        let result = self
            .thread_agent_deletion_runtime
            .delete_agent_subtree(thread_id)
            .await
            .map_err(|err| match err {
                ProtocolErr::ThreadNotFound(_) => {
                    invalid_request(format!("agent not found: {thread_id}"))
                }
                ProtocolErr::UnsupportedOperation(message) => invalid_request(message),
                err => internal_error(format!("failed to delete agent subtree {thread_id}: {err}")),
            })?;
        let outcome = match result.outcome {
            thread_service_api::AgentSubtreeDeleteOutcome::Deleted => AgentDeleteOutcome::Deleted,
            thread_service_api::AgentSubtreeDeleteOutcome::AlreadyDeleted => {
                AgentDeleteOutcome::AlreadyDeleted
            }
        };
        let deleted_thread_ids = result.thread_ids.clone();
        for thread_id in deleted_thread_ids {
            self.finalize_thread_teardown(thread_id).await;
        }
        Ok(AgentDeleteResponse {
            outcome,
            deleted_thread_ids: result
                .thread_ids
                .into_iter()
                .map(|thread_id| thread_id.to_string())
                .collect(),
        })
    }

    pub(super) async fn thread_archive_response(
        &self,
        params: ThreadArchiveParams,
    ) -> Result<(ThreadArchiveResponse, Vec<String>), JSONRPCErrorError> {
        let trace_enabled = model_service::performance_timings_enabled();
        let total_started = trace_enabled.then(std::time::Instant::now);
        let thread_id = parse_thread_id(&params.thread_id)?;

        // Serialize teardown of this thread against any concurrent establish of
        // a child thread.
        let _thread_lifecycle_guards = self
            .thread_lifecycle_locks
            .acquire(thread_id, "thread/archive")
            .await?;

        // Thread hierarchy is client-owned; the server archives exactly this
        // thread and never cascades into a server-side spawn subtree.
        //
        // Store error policy:
        // - A requested thread with no rollout (or metadata pointing at a
        //   missing rollout file) is idempotent success and still emits
        //   `thread/archived`, so the client can remove its possibly stale row.
        // - An already archived thread is idempotent success without emitting
        //   another notification.
        // - Other store failures stay errors and, crucially, must be returned
        //   before live state is torn down so a failed archive never leaves the
        //   thread half-removed.
        let parent_read_started = trace_enabled.then(std::time::Instant::now);
        match self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
        {
            Ok(thread) => {
                if thread.archived_at.is_some() {
                    return Ok((ThreadArchiveResponse {}, Vec::new()));
                }
                if let Some(rollout_path) = thread.rollout_path.as_ref() {
                    match tokio::fs::try_exists(rollout_path).await {
                        Ok(true) => {}
                        Ok(false) => {
                            return Ok((ThreadArchiveResponse {}, vec![params.thread_id]));
                        }
                        Err(err) => {
                            return Err(internal_error(format!(
                                "failed to inspect rollout path for thread id {thread_id}: {err}"
                            )));
                        }
                    }
                }
            }
            Err(err) if Self::is_missing_rollout_for_thread(&err, thread_id) => {
                return Ok((ThreadArchiveResponse {}, vec![params.thread_id]));
            }
            Err(err) if Self::is_already_archived_for_thread(&err, thread_id) => {
                return Ok((ThreadArchiveResponse {}, Vec::new()));
            }
            Err(err) => return Err(thread_store_archive_error("archive", err)),
        }
        let parent_read = parent_read_started.map(|started| started.elapsed());

        // Persist the archive first. If the store write fails, the live thread
        // remains intact and a retry can succeed; only after durable archive
        // success do we tear down live state.
        let archive_started = trace_enabled.then(std::time::Instant::now);
        if let Err(err) = self
            .thread_store
            .archive_thread(StoreArchiveThreadParams {
                thread_id,
            })
            .await
        {
            return Err(thread_store_archive_error("archive", err));
        }
        let archive_phase = archive_started.map(|started| started.elapsed());
        let prepare_started = trace_enabled.then(std::time::Instant::now);
        self.prepare_thread_for_archive(thread_id).await;
        let prepare_phase = prepare_started.map(|started| started.elapsed());
        let archived_thread_ids = vec![thread_id.to_string()];

        if let Some(total) = total_started.map(|started| started.elapsed())
            && total >= Duration::from_millis(200)
        {
            let ms = |value: Option<Duration>| value.map(|d| d.as_secs_f64() * 1000.0);
            tracing::warn!(
                target: "app_server.performance",
                event = "thread_archive_response_phases",
                rpc_method = "thread/archive",
                %thread_id,
                total_ms = ms(Some(total)),
                parent_read_ms = ms(parent_read),
                prepare_thread_for_archive_ms = ms(prepare_phase),
                archive_thread_store_ms = ms(archive_phase),
                "thread archive response phase timing"
            );
        }

        Ok((ThreadArchiveResponse {}, archived_thread_ids))
    }

    fn is_missing_rollout_for_thread(err: &ThreadStoreError, thread_id: ThreadId) -> bool {
        matches!(
            err,
            ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            } if *missing_thread_id == thread_id
        )
    }

    fn is_already_archived_for_thread(err: &ThreadStoreError, thread_id: ThreadId) -> bool {
        matches!(
            err,
            ThreadStoreError::InvalidRequest { message }
                if message == &format!("thread {thread_id} is archived")
        )
    }
}
