use super::*;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::TurnStatus;
use thread_store_api::ReadThreadProviderFactsParams;

use super::listing::live_thread_lifecycle_overlay_from_facts;

struct PersistedThreadStatus {
    status: ThreadLifecycleStatus,
    updated_at: Option<i64>,
}

/// Lightweight `thread/status` probe.
///
/// Unlike `thread/read`, this never reconstructs turns or parses rollout
/// history. It answers from the runtime status the app-server already keeps for
/// live threads, or from the persisted lifecycle fact for cold threads, so a
/// control plane can decide whether a sandbox is idle over a short-lived
/// connection.
impl ThreadRequestProcessor {
    pub(crate) async fn thread_status(
        &self,
        params: ThreadStatusParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let thread_id = parse_thread_id(&params.thread_id)?;

        let is_live = self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await;

        let persisted = self.persisted_status_and_updated_at(thread_id).await?;

        let response = if is_live {
            let updated_at = persisted.as_ref().and_then(|p| p.updated_at);
            self.live_thread_status_response(thread_id, updated_at).await
        } else {
            let Some(persisted) = persisted else {
                return Err(thread_not_found_error(thread_id));
            };
            cold_thread_status_response(persisted.status, persisted.updated_at)
        };

        Ok(Some(response.into()))
    }

    /// Reads the persisted lifecycle fact and last-update timestamp without
    /// touching rollout history. `Ok(None)` means the thread has no persisted
    /// metadata row here (a genuinely unknown thread).
    async fn persisted_status_and_updated_at(
        &self,
        thread_id: ThreadId,
    ) -> Result<Option<PersistedThreadStatus>, JSONRPCErrorError> {
        if let Some(state_db) = self.state_db.as_ref() {
            let metadata = state_db.get_thread(thread_id).await.map_err(|err| {
                // Unlike read paths that warn and degrade, `thread/status`
                // surfaces a metadata read failure as an internal error so a
                // broken database is not mistaken for a missing thread.
                internal_error(format!("failed to read thread metadata for {thread_id}: {err}"))
            })?;
            if let Some(metadata) = metadata {
                return Ok(Some(PersistedThreadStatus {
                    status: metadata.thread_status.unwrap_or_default(),
                    updated_at: Some(metadata.updated_at.timestamp()),
                }));
            }
            // No metadata row: fall through to the store so a rollout-only
            // thread resolves the same way `thread/read` does instead of being
            // reported as not found.
        }

        let stored = match self
            .thread_store
            .read_thread_provider_facts(ReadThreadProviderFactsParams {
                thread_id,
                include_archived: true,
            })
            .await
        {
            Ok(stored) => stored,
            Err(err) => return status_probe_store_error_result(thread_id, err),
        };
        Ok(Some(PersistedThreadStatus {
            status: stored.thread_status.unwrap_or_default(),
            updated_at: Some(stored.updated_at.timestamp()),
        }))
    }

    async fn live_thread_status_response(
        &self,
        thread_id: ThreadId,
        updated_at: Option<i64>,
    ) -> ThreadStatusResponse {
        // Reuse `thread/read`'s canonical lifecycle overlay so the two
        // endpoints never disagree about whether a thread is busy. In
        // particular, the session's post-turn state folds in queued first-turn
        // initialization input, so a naive `has_active_turn` check reports a
        // never-run thread as permanently in progress; the overlay correctly
        // settles it once the runtime reports `Complete`.
        let watch_status = self
            .thread_watch_manager
            .loaded_status_for_thread(&thread_id.to_string())
            .await;
        let live_agent_status = live_thread_agent_status_or_warn(
            self.thread_lifecycle_runtime.as_ref(),
            thread_id,
            "thread/status",
        )
        .await;
        let runtime_status = live_thread_runtime_status_or_warn(
            self.thread_lifecycle_runtime.as_ref(),
            thread_id,
            "thread/status",
        )
        .await;
        // Read app-server's own turn bookkeeping once, without creating a
        // state entry for a thread we only observe.
        let (has_active_turn, active_turn_id) =
            match self.thread_state_manager.existing_thread_state(thread_id).await {
                Some(thread_state) => {
                    let state = thread_state.lock().await;
                    (
                        state.has_active_in_progress_turn(),
                        state.active_turn_snapshot().map(|turn| turn.id),
                    )
                }
                None => (false, None),
            };
        let overlay = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::NotLoaded,
            watch_status,
            live_agent_status.as_ref(),
            runtime_status,
            has_active_turn,
        );

        let status = turn_status_from_lifecycle_status(&overlay.status, /*cold*/ false);
        // Only report a turn id while a turn is actually in progress. A
        // settled thread's "last turn" can be a synthetic initialization turn
        // (`auto-compact-*`) that never ran model work, and reconstructing the
        // real last turn would require the history read this probe exists to
        // avoid. So `turnId` is the active turn, or `null`.
        let turn_id = matches!(status, TurnStatus::InProgress)
            .then_some(active_turn_id)
            .flatten();

        ThreadStatusResponse {
            status,
            turn_id,
            updated_at,
        }
    }
}

/// Maps a `read_thread_provider_facts` failure into `thread/status`'s result.
/// Missing metadata for the requested thread means "no persisted row here", so
/// the caller still checks the live runtime. The remaining classes reuse the
/// shared store-error classifier while keeping the probe's existing wire
/// contract: invalid requests keep their message, and internal/unsupported
/// store failures stay internal errors.
fn status_probe_store_error_result(
    thread_id: ThreadId,
    err: ThreadStoreError,
) -> Result<Option<PersistedThreadStatus>, JSONRPCErrorError> {
    match classify_thread_store_error(&err, thread_id) {
        ThreadStoreErrorClass::NotFound | ThreadStoreErrorClass::RolloutMissing => Ok(None),
        ThreadStoreErrorClass::Invalid => {
            Err(invalid_request(invalid_thread_store_request_message(&err)))
        }
        ThreadStoreErrorClass::Internal | ThreadStoreErrorClass::Unsupported => {
            Err(internal_error(format!(
                "failed to read thread metadata for {thread_id}: {err}"
            )))
        }
    }
}

/// Maps a persisted lifecycle fact for a thread that is not loaded into a turn
/// status. A persisted `active`/`waiting` fact on an unloaded thread is stale —
/// the runtime that owned it is gone — so it reports `interrupted` instead of
/// leaking "still running" to callers.
fn cold_thread_status_response(
    persisted_status: ThreadLifecycleStatus,
    updated_at: Option<i64>,
) -> ThreadStatusResponse {
    ThreadStatusResponse {
        status: turn_status_from_lifecycle_status(&persisted_status, /*cold*/ true),
        // A cold thread does not load its history, so no turn id is known.
        turn_id: None,
        updated_at,
    }
}

fn turn_status_from_lifecycle_status(
    lifecycle_status: &ThreadLifecycleStatus,
    cold: bool,
) -> TurnStatus {
    match lifecycle_status {
        // No current work: a never-run or torn-down thread has nothing running.
        ThreadLifecycleStatus::NotLoaded => TurnStatus::Completed,
        // Load state is a backend detail. A live thread mid-load is still
        // working; a cold one is not.
        ThreadLifecycleStatus::Initializing => {
            if cold {
                TurnStatus::Completed
            } else {
                TurnStatus::InProgress
            }
        }
        ThreadLifecycleStatus::Active { .. } | ThreadLifecycleStatus::Waiting { .. } => {
            if cold {
                TurnStatus::Interrupted
            } else {
                TurnStatus::InProgress
            }
        }
        ThreadLifecycleStatus::Final { result } => match result {
            ThreadLifecycleFinalStatus::Completed { .. } => TurnStatus::Completed,
            ThreadLifecycleFinalStatus::Errored { .. } => TurnStatus::Failed,
            ThreadLifecycleFinalStatus::Cancelled
            | ThreadLifecycleFinalStatus::Interrupted
            | ThreadLifecycleFinalStatus::Shutdown => TurnStatus::Interrupted,
        },
        ThreadLifecycleStatus::SystemError { .. } => TurnStatus::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_code::INTERNAL_ERROR_CODE;
    use crate::error_code::INVALID_REQUEST_ERROR_CODE;
    use app_server_protocol::ThreadLifecycleActiveFlag;
    use app_server_protocol::ThreadLifecycleWaitReason;
    use pretty_assertions::assert_eq;

    #[test]
    fn live_active_and_waiting_report_in_progress() {
        let active = ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        };
        let waiting = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Command,
        };
        assert_eq!(
            turn_status_from_lifecycle_status(&active, false),
            TurnStatus::InProgress
        );
        assert_eq!(
            turn_status_from_lifecycle_status(&waiting, false),
            TurnStatus::InProgress
        );
        // A live retry wait is still an in-progress turn. The control plane's
        // sandbox TTL renewal keys off `thread/status` reporting `inProgress`, so
        // this must stay `InProgress` — otherwise a long retry would look like a
        // finished turn and the sandbox could be reclaimed mid-retry.
        let retrying = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        };
        assert_eq!(
            turn_status_from_lifecycle_status(&retrying, false),
            TurnStatus::InProgress
        );
    }

    #[test]
    fn live_final_maps_to_turn_outcomes() {
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::completed(None), false),
            TurnStatus::Completed
        );
        assert_eq!(
            turn_status_from_lifecycle_status(
                &ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Errored { message: None },
                },
                false
            ),
            TurnStatus::Failed
        );
        for result in [
            ThreadLifecycleFinalStatus::Cancelled,
            ThreadLifecycleFinalStatus::Interrupted,
            ThreadLifecycleFinalStatus::Shutdown,
        ] {
            assert_eq!(
                turn_status_from_lifecycle_status(
                    &ThreadLifecycleStatus::Final { result },
                    false
                ),
                TurnStatus::Interrupted
            );
        }
        assert_eq!(
            turn_status_from_lifecycle_status(
                &ThreadLifecycleStatus::SystemError { message: None },
                false
            ),
            TurnStatus::Failed
        );
    }

    #[test]
    fn cold_thread_reports_settled_or_stale_status() {
        // Never-run thread: no durable lifecycle fact, projects as completed.
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::NotLoaded, true),
            TurnStatus::Completed
        );
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::Initializing, true),
            TurnStatus::Completed
        );
        // A persisted active/waiting fact on an unloaded thread is stale.
        let stale_active = ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        };
        assert_eq!(
            turn_status_from_lifecycle_status(&stale_active, true),
            TurnStatus::Interrupted
        );
        assert_eq!(
            turn_status_from_lifecycle_status(
                &ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
                true
            ),
            TurnStatus::Interrupted
        );
        // A durable completed outcome is preserved for cold threads.
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::completed(None), true),
            TurnStatus::Completed
        );
    }

    #[test]
    fn cold_response_never_reports_a_turn_id() {
        let response =
            cold_thread_status_response(ThreadLifecycleStatus::completed(None), Some(42));
        assert_eq!(response.status, TurnStatus::Completed);
        assert_eq!(response.turn_id, None);
        assert_eq!(response.updated_at, Some(42));
    }

    #[test]
    fn idle_live_thread_reports_completed_not_in_progress() {
        // A live thread with no current work must not look busy.
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::NotLoaded, false),
            TurnStatus::Completed
        );
        assert_eq!(
            turn_status_from_lifecycle_status(&ThreadLifecycleStatus::completed(None), false),
            TurnStatus::Completed
        );
    }

    #[test]
    fn provider_facts_missing_for_requested_thread_reports_no_persisted_status() {
        let thread_id = ThreadId::new();
        for err in [
            ThreadStoreError::ThreadNotFound { thread_id },
            ThreadStoreError::RolloutNotFound { thread_id },
        ] {
            let result = status_probe_store_error_result(thread_id, err)
                .expect("missing metadata is not an error");
            assert!(result.is_none());
        }
    }

    #[test]
    fn provider_facts_invalid_request_preserves_message() {
        let thread_id = ThreadId::new();
        let Err(err) = status_probe_store_error_result(
            thread_id,
            ThreadStoreError::InvalidRequest {
                message: "invalid status probe request".to_string(),
            },
        ) else {
            panic!("invalid request must fail");
        };
        assert_eq!(err.code, INVALID_REQUEST_ERROR_CODE);
        assert_eq!(err.message, "invalid status probe request");
    }

    #[test]
    fn provider_facts_internal_and_unsupported_failures_stay_internal() {
        let thread_id = ThreadId::new();
        for err in [
            ThreadStoreError::Conflict {
                message: "conflict".to_string(),
            },
            ThreadStoreError::Unsupported {
                operation: "read_thread_provider_facts",
            },
            ThreadStoreError::Internal {
                message: "boom".to_string(),
            },
        ] {
            let expected_message = format!("failed to read thread metadata for {thread_id}: {err}");
            let Err(error) = status_probe_store_error_result(thread_id, err) else {
                panic!("store failure must be an error");
            };
            assert_eq!(error.code, INTERNAL_ERROR_CODE);
            assert_eq!(error.message, expected_message);
        }
    }

    #[test]
    fn provider_facts_mismatched_missing_thread_fails_internal() {
        let requested = ThreadId::new();
        let other = ThreadId::new();
        for err in [
            ThreadStoreError::ThreadNotFound { thread_id: other },
            ThreadStoreError::RolloutNotFound { thread_id: other },
        ] {
            let expected_message = format!("failed to read thread metadata for {requested}: {err}");
            let Err(error) = status_probe_store_error_result(requested, err) else {
                panic!("mismatched store error must not be treated as missing");
            };
            assert_eq!(error.code, INTERNAL_ERROR_CODE);
            assert_eq!(error.message, expected_message);
        }
    }
}
