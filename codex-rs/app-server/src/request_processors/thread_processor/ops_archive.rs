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
            thread_agent_directory_runtime: Arc::clone(&self.thread_agent_directory_runtime),
            thread_lifecycle_locks: self.thread_lifecycle_locks.clone(),
            state_db: self.state_db.clone(),
        }
    }

    pub(super) async fn thread_archive_inner(
        &self,
        params: ThreadArchiveParams,
    ) -> Result<(ThreadArchiveResponse, Vec<String>), JSONRPCErrorError> {
        // The per-thread lifecycle locks are acquired inside
        // `thread_archive_response`, after it resolves the full agent subtree,
        // so every child is locked (in ascending id order) before teardown.
        self.thread_archive_response(params).await
    }

    pub(super) async fn agent_delete_inner(
        &self,
        params: AgentDeleteParams,
    ) -> Result<AgentDeleteResponse, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        // Resolve the subtree first so every child can be locked (ascending id
        // order) before deletion, serializing against concurrent child establish.
        let subtree_thread_ids = self
            .thread_agent_directory_runtime
            .list_agent_subtree_thread_ids(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to list agent subtree for thread id {thread_id}: {err}"
                ))
            })?;
        let mut lifecycle_thread_ids = vec![thread_id];
        lifecycle_thread_ids.extend(subtree_thread_ids);
        let _thread_lifecycle_guards = self
            .thread_lifecycle_locks
            .acquire_all(lifecycle_thread_ids)
            .await;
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
        let deleted_thread_ids: Vec<String> = result
            .thread_ids
            .into_iter()
            .map(|thread_id| thread_id.to_string())
            .collect();
        for deleted_thread_id in &deleted_thread_ids {
            if let Ok(thread_id) = ThreadId::from_string(deleted_thread_id) {
                self.finalize_thread_teardown(thread_id).await;
            }
        }
        Ok(AgentDeleteResponse {
            outcome,
            deleted_thread_ids,
        })
    }

    pub(super) async fn thread_archive_response(
        &self,
        params: ThreadArchiveParams,
    ) -> Result<(ThreadArchiveResponse, Vec<String>), JSONRPCErrorError> {
        let trace_enabled = model_service::performance_timings_enabled();
        let total_started = trace_enabled.then(std::time::Instant::now);
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;

        let subtree_started = trace_enabled.then(std::time::Instant::now);
        let subtree_thread_ids = self
            .thread_agent_directory_runtime
            .list_agent_subtree_thread_ids(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to list agent subtree for thread id {thread_id}: {err}"
                ))
            })?;
        let subtree_list = subtree_started.map(|started| started.elapsed());
        let mut thread_ids = vec![thread_id];
        let mut seen = HashSet::from([thread_id]);
        for subtree_thread_id in subtree_thread_ids {
            if seen.insert(subtree_thread_id) {
                thread_ids.push(subtree_thread_id);
            }
        }
        // Serialize the whole-subtree teardown against any concurrent establish
        // of a child thread. Locks are acquired in ascending thread-id order so
        // overlapping subtrees cannot deadlock.
        let _thread_lifecycle_guards = self
            .thread_lifecycle_locks
            .acquire_all(thread_ids.iter().copied())
            .await;

        let mut archive_thread_ids = Vec::new();
        let parent_read_started = trace_enabled.then(std::time::Instant::now);
        match self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
        {
            Ok(thread) => {
                if thread.archived_at.is_none() {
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
                    archive_thread_ids.push(thread_id);
                }
            }
            Err(err) if Self::is_missing_rollout_for_thread(&err, thread_id) => {
                return Ok((ThreadArchiveResponse {}, vec![params.thread_id]));
            }
            Err(err) => return Err(thread_store_archive_error("archive", err)),
        }
        let parent_read = parent_read_started.map(|started| started.elapsed());
        let descendant_reads_started = trace_enabled.then(std::time::Instant::now);
        for descendant_thread_id in thread_ids.into_iter().skip(1) {
            match self
                .thread_store
                .read_thread(StoreReadThreadParams {
                    thread_id: descendant_thread_id,
                    include_archived: true,
                    include_history: false,
                })
                .await
            {
                Ok(thread) => {
                    if thread.archived_at.is_none() {
                        archive_thread_ids.push(descendant_thread_id);
                    }
                }
                Err(err) => {
                    warn!(
                        "failed to read spawned descendant thread {descendant_thread_id} while archiving {thread_id}: {err}"
                    );
                }
            }
        }
        let descendant_reads = descendant_reads_started.map(|started| started.elapsed());

        let mut archived_thread_ids = Vec::new();
        let Some((parent_thread_id, descendant_thread_ids)) = archive_thread_ids.split_first()
        else {
            return Ok((ThreadArchiveResponse {}, archived_thread_ids));
        };

        let prepare_started = trace_enabled.then(std::time::Instant::now);
        self.prepare_thread_for_archive(*parent_thread_id).await;
        let prepare_phase = prepare_started.map(|started| started.elapsed());
        let archive_started = trace_enabled.then(std::time::Instant::now);
        match self
            .thread_store
            .archive_thread(StoreArchiveThreadParams {
                thread_id: *parent_thread_id,
            })
            .await
        {
            Ok(()) => {
                archived_thread_ids.push(parent_thread_id.to_string());
            }
            Err(err) => return Err(thread_store_archive_error("archive", err)),
        }
        let archive_phase = archive_started.map(|started| started.elapsed());

        // Descendants are archived after the parent, and each one runs its own
        // live shutdown. That work has to stay inside `total_ms`, so it gets
        // its own lap and the summary is emitted only after the loop.
        let descendants_started = trace_enabled.then(std::time::Instant::now);
        for descendant_thread_id in descendant_thread_ids.iter().rev().copied() {
            self.prepare_thread_for_archive(descendant_thread_id).await;
            match self
                .thread_store
                .archive_thread(StoreArchiveThreadParams {
                    thread_id: descendant_thread_id,
                })
                .await
            {
                Ok(()) => {
                    archived_thread_ids.push(descendant_thread_id.to_string());
                }
                Err(err) => {
                    warn!(
                        "failed to archive spawned descendant thread {descendant_thread_id} while archiving {thread_id}: {err}"
                    );
                }
            }
        }
        let descendants_archive = descendants_started.map(|started| started.elapsed());
        if let Some(total) = total_started.map(|started| started.elapsed())
            && total >= Duration::from_millis(200)
        {
            let ms = |value: Option<Duration>| value.map(|d| d.as_secs_f64() * 1000.0);
            tracing::warn!(
                target: "app_server.performance",
                event = "thread_archive_response_phases",
                rpc_method = "thread/archive",
                %thread_id,
                descendants = descendant_thread_ids.len(),
                total_ms = ms(Some(total)),
                subtree_list_ms = ms(subtree_list),
                parent_read_ms = ms(parent_read),
                descendant_reads_ms = ms(descendant_reads),
                prepare_thread_for_archive_ms = ms(prepare_phase),
                archive_thread_store_ms = ms(archive_phase),
                descendants_archive_ms = ms(descendants_archive),
                "thread archive response phase timing"
            );
        }

        Ok((ThreadArchiveResponse {}, archived_thread_ids))
    }

    fn thread_archive_missing_rollout_message(thread_id: ThreadId) -> String {
        format!("no rollout found for thread id {thread_id}")
    }

    fn is_missing_rollout_for_thread(err: &ThreadStoreError, thread_id: ThreadId) -> bool {
        matches!(
            err,
            ThreadStoreError::InvalidRequest { message }
                if message == &Self::thread_archive_missing_rollout_message(thread_id)
        )
    }
}
