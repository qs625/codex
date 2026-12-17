use super::*;

/// Output of the offloaded cold display projection.
struct OffloadedDisplayProjection {
    thread: Thread,
    cache_usage: Option<std::time::Duration>,
    prepare_display: Option<std::time::Duration>,
    apply_display: Option<std::time::Duration>,
}

/// Run the cold resume display projection on the blocking pool.
///
/// The cache-usage replay, the owned display projection, and its apply are all
/// synchronous CPU over the whole history. The owned `thread` and
/// `display_input` are moved into the blocking task (no clone) and the mutated
/// thread is moved back out. The three sub-laps are measured inside the task
/// only when `measure` is set, so a normal install reads no clock.
///
/// A projection panic is re-raised via `resume_unwind` so it stays as
/// observable as the previous inline run; a cancelled task aborts loudly rather
/// than silently dropping the thread.
async fn apply_owned_display_projection_blocking(
    mut thread: Thread,
    display_input: Vec<protocol::protocol::RolloutItem>,
    measure: bool,
) -> OffloadedDisplayProjection {
    let join = tokio::task::spawn_blocking(move || {
        let cache_usage_started = measure.then(std::time::Instant::now);
        crate::request_processors::apply_thread_cache_usage_from_rollout_items(
            &mut thread,
            &display_input,
        );
        let cache_usage = cache_usage_started.map(|started| started.elapsed());
        let prepare_started = measure.then(std::time::Instant::now);
        let display_projection = prepare_persisted_display_projection_owned(
            thread_id_for_display_projection(&thread),
            display_input,
        );
        let prepare_display = prepare_started.map(|started| started.elapsed());
        let apply_started = measure.then(std::time::Instant::now);
        display_projection.apply(&mut thread);
        let apply_display = apply_started.map(|started| started.elapsed());
        OffloadedDisplayProjection {
            thread,
            cache_usage,
            prepare_display,
            apply_display,
        }
    });
    match join.await {
        Ok(projection) => projection,
        Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
        Err(err) => panic!("cold display projection task was cancelled: {err}"),
    }
}

impl TurnRequestProcessor {
    /// Make sure a persisted thread is live before `thread/input` delivers to it.
    ///
    /// `thread/input` is a delivery entry point (client composer sends and
    /// inter-agent follow-ups), not a read: a client can legitimately target a
    /// thread that the idle-unload watcher has already evicted from the live
    /// map. Every other delivery path (`turn/start`, `thread/read`, MCP push)
    /// cold-loads the persisted thread first, so this mirrors that behavior
    /// instead of failing with a spurious `thread not found`.
    ///
    /// Already-live threads return immediately; nothing here starts a turn on
    /// its own. The prewarm policy is `Schedule` because the input will very
    /// likely start (or continue) a turn that needs the tool surface.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the per-thread resume lock must be held across the load so concurrent thread/input deliveries load the thread exactly once"
    )]
    pub(super) async fn ensure_thread_loaded_for_input(
        &self,
        thread_id: ThreadId,
    ) -> Result<(), JSONRPCErrorError> {
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(thread_closing_error(thread_id));
        }
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            return Ok(());
        }
        let lock = self
            .thread_state_manager
            .startup_resume_lock(thread_id)
            .await;
        let _resume = lock.lock().await;
        // A concurrent delivery (or a racing turn/start) may have loaded the
        // thread while we waited on the lock.
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            return Ok(());
        }
        let mut phases = TurnStartPhases::start();
        self.ensure_persisted_native_thread_loaded(
            thread_id,
            /*parent_trace*/ None,
            &mut phases,
            thread_service::StartupPrewarmPolicy::Schedule,
        )
        .await
        .map(|_| ())
        // A cold load for delivery must keep the established "thread not found"
        // error shape: `thread_store_resume_read_error` turns a missing rollout
        // into "no rollout found for thread id …", which callers (and the
        // client) treat as a different failure than an unknown thread. Map that
        // single case back so `thread/input` to a genuinely unknown thread still
        // reports `thread not found`.
        .map_err(|error| {
            if error.message.starts_with("no rollout found for thread id") {
                thread_not_found_error(thread_id)
            } else {
                error
            }
        })
    }

    pub(super) async fn ensure_persisted_native_thread_loaded(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        phases: &mut TurnStartPhases,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
    ) -> Result<&'static str, JSONRPCErrorError> {
        phases.resume.begin(phases.enabled);
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(thread_closing_error(thread_id));
        }
        let live_before = self
            .live_thread_listener
            .live_thread_listener_handle(thread_id)
            .await
            .ok()
            .flatten();
        let live_before_present = live_before.is_some();
        mark(&mut phases.resume.lap, &mut phases.resume.live_handle);
        let projected = if live_before.is_some() {
            self.thread_store
                .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ false)
                .await
        } else {
            None
        };
        mark(&mut phases.resume.lap, &mut phases.resume.projected_read);
        if let (Some(stored_thread), Some(owner)) = (projected, live_before) {
            let repaired = self
                .repair_or_resume_native_thread(
                    thread_id,
                    parent_trace.clone(),
                    stored_thread,
                    Some(owner.clone()),
                    phases,
                    startup_prewarm_policy,
                )
                .await;
            mark(&mut phases.resume.lap, &mut phases.resume.projected_repair);
            match repaired {
                Ok(true) => return Ok("loaded_projected"),
                Ok(false) => {}
                Err(error) => {
                    if self
                        .live_thread_listener
                        .live_thread_listener_handle(thread_id)
                        .await
                        .ok()
                        .flatten()
                        .is_some_and(|current| Arc::ptr_eq(&owner, &current))
                    {
                        return Err(error);
                    }
                }
            }
        }
        let stored_thread = match self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
        {
            Ok(stored_thread) => stored_thread,
            Err(err) => {
                // A live thread can legitimately have no persisted rollout,
                // e.g. an ephemeral thread or one created by `thread/start`
                // that has not flushed a segment yet. It is already loaded, so
                // there is nothing to restore; report the live-no-rollout path
                // instead of failing the turn. Re-check liveness: the thread
                // may have been idle-unloaded while the store reads ran, and a
                // thread that is no longer live must surface the error.
                let no_rollout = is_no_rollout_error(&err);
                let live_now = if live_before_present && no_rollout {
                    self.live_thread_inspection
                        .is_live_thread_loaded(thread_id)
                        .await
                } else {
                    false
                };
                if live_no_rollout_fallback(live_before_present, no_rollout, live_now) {
                    // Success path re-checks pending unloads inside
                    // `repair_or_resume_native_thread`; this early return skips
                    // it, so repeat the check to keep the "closing" error shape.
                    if self
                        .pending_thread_unloads
                        .lock()
                        .await
                        .contains(&thread_id)
                    {
                        return Err(thread_closing_error(thread_id));
                    }
                    tracing::warn!(
                        thread_id = %thread_id,
                        error = %err,
                        "live thread has no persisted rollout; continuing without a store restore"
                    );
                    mark(&mut phases.resume.lap, &mut phases.resume.full_read);
                    return Ok("loaded_live_no_rollout");
                }
                return Err(thread_store_resume_read_error(err));
            }
        };
        mark(&mut phases.resume.lap, &mut phases.resume.full_read);
        let repaired_loaded = self
            .repair_or_resume_native_thread(
                thread_id,
                parent_trace,
                stored_thread,
                None,
                phases,
                startup_prewarm_policy,
            )
            .await?;
        mark(&mut phases.resume.lap, &mut phases.resume.full_repair);
        Ok(if repaired_loaded {
            "loaded_full"
        } else {
            "cold_full"
        })
    }

    async fn repair_or_resume_native_thread(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        mut stored_thread: thread_store_api::StoredThread,
        expected_owner: Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>,
        phases: &mut TurnStartPhases,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
    ) -> Result<bool, JSONRPCErrorError> {
        let projected = expected_owner.is_some();
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(thread_closing_error(thread_id));
        }
        if let Some(expected) = expected_owner.as_ref()
            && !self
                .live_thread_listener
                .live_thread_listener_handle(thread_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|current| Arc::ptr_eq(expected, &current))
        {
            return Ok(false);
        }
        if stored_thread.archived_at.is_some() {
            return Err(invalid_request(format!("thread {thread_id} is archived")));
        }
        let mut persisted_metadata = match self.state_db.as_ref() {
            Some(state_db) => state_db.get_thread(thread_id).await.ok().flatten(),
            None => None,
        };
        mark(&mut phases.resume.lap, &mut phases.resume.state_db);
        let repair_cwd = persisted_metadata
            .as_ref()
            .map(|metadata| metadata.cwd.as_path())
            .unwrap_or(stored_thread.cwd.as_path());
        let stored_cwd = AbsolutePathBuf::relative_to_current_dir(
            path_utils::normalize_for_native_workdir(repair_cwd),
        )
        .map_err(|err| {
            internal_error(format!(
                "failed to normalize persisted cwd for thread {thread_id}: {err}"
            ))
        })?;
        let thread_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: stored_thread
                .history
                .take()
                .map(|history| history.items)
                .ok_or_else(|| {
                    internal_error(format!(
                        "thread {thread_id} did not include persisted history"
                    ))
                })?,
            rollout_path: stored_thread.rollout_path.clone(),
        });
        let session_source = stored_thread_session_source_with_agent_metadata(&stored_thread);
        let agent_metadata = stored_thread_root_agent_metadata_with_persisted(
            &stored_thread,
            persisted_metadata.as_ref(),
        )?;
        let stored_agent_role = stored_thread.agent_role.clone();
        let stored_role_description = stored_thread.agent_role_description.clone();
        let stored_role_instructions = stored_thread.agent_role_instructions.clone();
        let durable_role_instructions = stored_role_instructions.clone().or_else(|| {
            persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role_instructions.clone())
        });
        let durable_role_present = durable_role_instructions.is_some()
            || stored_role_description.is_some()
            || persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role_description.clone())
                .is_some();
        let resume_agent_role = if durable_role_present {
            None
        } else {
            native_agent_role_for_resume(Some(&session_source), agent_metadata.as_ref())
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let mut persisted_model_provider_override = false;
        if let Some(persisted_metadata) = persisted_metadata.as_mut() {
            // A projected resume only has the head-only snapshot, which drops
            // `turn_context` and therefore cannot tell whether the stored run
            // config was superseded by later turns. Only the live thread's own
            // config snapshot is authoritative for this path. Cold restores
            // keep full history and reconcile from it.
            let reconciled = if projected {
                let live_config = self
                    .live_thread_inspection
                    .live_thread_config_snapshot(thread_id)
                    .await;
                mark(&mut phases.resume.lap, &mut phases.resume.live_config);
                // The thread unloaded after the owner check. Do not trust the
                // stale projection; let the caller fall back to the full read.
                let Some(live_config) = projected_resume_live_config(live_config, thread_id)?
                else {
                    return Ok(false);
                };
                merge_persisted_resume_metadata_from_live_config(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &live_config,
                )
            } else {
                merge_persisted_resume_metadata_from_history(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &thread_history,
                )
            };
            mark(&mut phases.resume.lap, &mut phases.resume.merge);
            // Track whether the provider override came from persisted metadata
            // (droppable when it vanished) rather than the caller.
            persisted_model_provider_override = typesafe_overrides.model_provider.is_some();
            let persisted = if reconciled {
                persist_reconciled_thread_run_config(&self.thread_store, persisted_metadata).await
            } else {
                Ok(())
            };
            mark(&mut phases.resume.lap, &mut phases.resume.persist);
            persisted?;
        }

        let live_snapshot = if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            match self
                .live_thread_inspection
                .live_thread_config_refresh_snapshot(thread_id)
                .await
            {
                Ok(snapshot) => Some(snapshot),
                Err(ProtocolErr::ThreadNotFound(_)) if projected => return Ok(false),
                Err(err) => {
                    return Err(internal_error(format!(
                        "failed to read live config for thread {thread_id}: {err}"
                    )));
                }
            }
        } else {
            None
        };
        mark(&mut phases.resume.lap, &mut phases.resume.refresh_snapshot);
        let mut load_config_buckets = phases
            .enabled
            .then(crate::request_processors::thread_processor::ResumeConfigTimings::default);
        let config = load_resume_config_for_agent_role_with_live_layers_timed(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            Some(stored_thread.cwd.clone()),
            resume_agent_role,
            /*prefer_persisted_cwd*/ true,
            persisted_model_provider_override,
            live_snapshot
                .as_ref()
                .map(|snapshot| snapshot.session_layers.as_slice()),
            load_config_buckets.as_mut(),
        )
        .await?;
        let mut config = config;
        if let Some(instructions) = durable_role_instructions {
            config.developer_instructions = Some(instructions);
        }
        phases.resume.load_config_buckets = load_config_buckets;
        mark(&mut phases.resume.lap, &mut phases.resume.load_config);
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            let repaired = self
                .live_thread_turn
                .apply_live_thread_persisted_resume_metadata(
                    thread_id,
                    expected_owner,
                    Arc::new(config),
                    stored_cwd,
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role.clone())
                        .or_else(|| stored_thread.agent_role.clone()),
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role_description.clone())
                        .or_else(|| stored_role_description.clone()),
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role_instructions.clone())
                        .or_else(|| stored_role_instructions.clone()),
                    // Turn admission consumes the hook runtime, so it must
                    // rebuild hooks and refresh plugin/skill caches here.
                    thread_service_api::LiveThreadHooksPolicy::Rebuild,
                )
                .await;
            mark(&mut phases.resume.lap, &mut phases.resume.apply_metadata);
            if projected && matches!(repaired, Err(ProtocolErr::ThreadNotFound(_))) {
                return Ok(false);
            }
            repaired.map_err(|err| match err {
                ProtocolErr::ThreadNotFound(thread_id) => {
                    thread_not_found_error(thread_id)
                }
                ProtocolErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!(
                    "failed to repair live thread resume metadata: {err}"
                )),
            })?;
            return Ok(true);
        }
        if projected {
            return Ok(false);
        }
        // Separate lap so `resume_full_repair_ms` keeps covering the whole call;
        // these cold sub-laps are nested inside it, not carved out of it.
        // `phases.enabled` is false on a normal install, so no clock is read.
        let mut cold_lap = phases.enabled.then(std::time::Instant::now);
        let display_input = match &thread_history {
            InitialHistory::Resumed(history) => {
                compact_native_turn_resume_display_input(&history.history)
            }
            _ => unreachable!("native turn restore always uses resumed history"),
        };
        mark(&mut cold_lap, &mut phases.resume.cold_display_input);
        // The thread service fills these sub-laps through the existing
        // `RestoreTimings` sink; `None` unless the performance-timings gate is on, so
        // no clock is read inside the restore on a normal install.
        let mut restore_timings = phases
            .enabled
            .then(thread_service_api::RestoreTimings::default);
        let new_thread = self
            .native_thread_creation
            .resume_thread_with_history_and_source_with_prewarm(
                config,
                thread_history,
                session_source,
                agent_metadata,
                persisted_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.root_thread_mode)
                    .or(stored_thread.root_thread_mode),
                parent_trace,
                startup_prewarm_policy,
                // Break the `cold_resume_thread` lap into the same
                // `RestoreTimings` sub-buckets the `thread/read` path collects.
                restore_timings.as_mut(),
            )
            .await
            .map_err(|err| thread_materialization_error("resuming", err))?;
        mark(&mut cold_lap, &mut phases.resume.cold_resume_thread);
        if let Some(restore_timings) = restore_timings.as_ref() {
            phases.resume.cold_restore_preamble = restore_timings.resume_preamble;
            phases.resume.cold_restore_probe = restore_timings.resume_probe;
            phases.resume.cold_restore_prepare = restore_timings.resume_prepare;
            phases.resume.cold_restore_agent_path = restore_timings.agent_path_materialization;
            phases.resume.cold_restore_spawn_thread = restore_timings.spawn_thread;
                phases.resume.cold_restore_spawn_thread_live = restore_timings.spawn_thread_live;
            phases.resume.cold_restore_spawn_thread_env = restore_timings.spawn_thread_env;
            phases.resume.cold_restore_spawn_thread_codex_spawn =
                restore_timings.spawn_thread_codex_spawn;
            phases.resume.cold_restore_spawn_thread_finalize =
                restore_timings.spawn_thread_finalize;
            phases.resume.cold_restore_spawn_thread_lifecycle =
                restore_timings.spawn_thread_lifecycle;
            phases.resume.cold_restore_spawn_id = restore_timings.spawn_id.map(|id| id.to_string());
            phases.resume.cold_restore_persist_metadata = restore_timings.persist_metadata;
        }
        let new_thread = thread_processor_new_thread(new_thread);
        let thread_id = new_thread.thread_id;
        let session_configured = new_thread.session_configured;
        let config_snapshot = self
            .live_thread_inspection
            .live_thread_config_snapshot(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!("failed to read live thread config snapshot: {err}"))
            })?;
        mark(&mut cold_lap, &mut phases.resume.cold_config_snapshot);
        let loaded_thread = build_thread_from_snapshot(
            thread_id,
            session_configured.session_id.to_string(),
            &config_snapshot,
            session_configured.rollout_path,
        );
        mark(&mut cold_lap, &mut phases.resume.cold_build_thread);
        // The cache-usage replay, the owned display projection, and its apply
        // are all synchronous CPU over the whole history. Running them inline
        // on the async worker starves every concurrently spawned task, so move
        // the owned `loaded_thread` and `display_input` into the blocking pool
        // and get the mutated thread back. Nothing is cloned: both values are
        // moved in and the thread is moved back out.
        let projection =
            apply_owned_display_projection_blocking(loaded_thread, display_input, phases.enabled)
                .await;
        let mut loaded_thread = projection.thread;
        // The three sub-laps were measured inside the blocking task, covering
        // their real work. Reset the lap so the following marks (stored agent
        // metadata / upsert) still measure only their own step.
        phases.resume.cold_cache_usage = projection.cache_usage;
        phases.resume.cold_prepare_display = projection.prepare_display;
        phases.resume.cold_apply_display = projection.apply_display;
        cold_lap = phases.enabled.then(std::time::Instant::now);
        apply_stored_agent_metadata_to_loaded_thread(
            &mut loaded_thread,
            stored_agent_role,
            stored_role_description,
        );
        mark(&mut cold_lap, &mut phases.resume.cold_stored_agent_metadata);
        self.thread_watch_manager
            .upsert_thread_silently_with_lifecycle_status(
                loaded_thread,
                stored_thread.thread_status.clone(),
            )
            .await;
        mark(&mut cold_lap, &mut phases.resume.cold_upsert_thread);
        Ok(false)
    }

    pub(crate) async fn thread_client_recovery_record_response_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadClientRecoveryRecordParams,
    ) -> Result<ThreadClientRecoveryRecordResponse, JSONRPCErrorError> {
        for (name, value) in [
            ("recoveryId", params.recovery_id.as_str()),
            ("activationId", params.activation_id.as_str()),
            ("releaseId", params.release_id.as_str()),
            ("reason", params.reason.as_str()),
            ("occurredAt", params.occurred_at.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(invalid_request(format!("{name} must not be empty")));
            }
        }
        chrono::DateTime::parse_from_rfc3339(&params.occurred_at)
            .map_err(|err| invalid_request(format!("occurredAt must be RFC 3339: {err}")))?;
        let thread_id = parse_thread_id(&params.thread_id)?;
        if self.thread_state_manager.host_lifecycle_connection().await
            != Some(request_id.connection_id)
        {
            return Err(invalid_request(
                "thread/clientRecovery/record requires the registered host lifecycle connection",
            ));
        }
        let live_snapshot = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect recovery thread: {err}")))?;
        let presentation_identity = self
            .live_thread_presentation
            .live_thread_presentation_identity(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect recovery thread: {err}")))?;
        let persisted_system_thread = match self.state_db.as_ref() {
            Some(state_db) => state_db
                .get_thread(thread_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|metadata| metadata.system_thread.is_some()),
            None => false,
        };
        if !(persisted_system_thread || presentation_identity.name.as_deref() == Some("/self"))
            || presentation_identity.forked_from_id.is_some()
            || !matches!(
                live_snapshot.config_snapshot.session_source,
                protocol::protocol::SessionSource::VSCode
            )
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target must be the system /self root thread",
            ));
        }
        if !self
            .thread_state_manager
            .bind_system_self_thread(request_id.connection_id, thread_id)
            .await
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target does not match the registered system /self thread",
            ));
        }

        let recorded = self
            .live_thread_client_recovery
            .record_live_thread_client_recovery(
                thread_id,
                protocol::protocol::ClientRecoveryEvent {
                    recovery_id: params.recovery_id,
                    activation_id: params.activation_id,
                    release_id: params.release_id,
                    reason: params.reason,
                    occurred_at: params.occurred_at,
                    fallback_release_id: params.fallback_release_id,
                },
            )
            .await
            .map_err(|err| match err {
                ProtocolErr::ThreadNotFound(thread_id) => {
                    thread_not_found_error(thread_id)
                }
                ProtocolErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!("failed to record client recovery: {err}")),
            })?;
        Ok(ThreadClientRecoveryRecordResponse { recorded })
    }
}

/// Classify a live config read taken for a projected resume.
///
/// `None` means the thread unloaded after the owner check, which must fall back
/// to the full read instead of trusting the stale projection.
fn projected_resume_live_config(
    result: Result<thread_service_api::ThreadConfigSnapshot, ProtocolErr>,
    thread_id: ThreadId,
) -> Result<Option<thread_service_api::ThreadConfigSnapshot>, JSONRPCErrorError> {
    match result {
        Ok(live_config) => Ok(Some(live_config)),
        Err(ProtocolErr::ThreadNotFound(_)) => Ok(None),
        Err(err) => Err(internal_error(format!(
            "failed to read live config for thread {thread_id}: {err}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use protocol::error::ProtocolErr;

    #[test]
    fn projected_resume_declines_when_the_live_thread_unloaded() {
        let thread_id = protocol::ThreadId::new();

        let declined = super::projected_resume_live_config(
            Err(ProtocolErr::ThreadNotFound(thread_id)),
            thread_id,
        )
        .expect("an unloaded thread declines instead of failing");
        assert!(
            declined.is_none(),
            "the caller must fall back to the full read"
        );
    }

    #[test]
    fn projected_resume_reports_unexpected_live_config_errors() {
        let thread_id = protocol::ThreadId::new();

        let error = super::projected_resume_live_config(
            Err(ProtocolErr::Fatal("live config unavailable".to_string())),
            thread_id,
        )
        .expect_err("unexpected errors must surface");
        assert!(error.message.contains("failed to read live config"));
    }
}
