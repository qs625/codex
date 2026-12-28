use super::*;
use app_server_protocol::ThreadStats;
use agent_runtime::AgentMetadata;
use protocol::subscriptions::PersistedSubscription;
#[cfg(test)]
use thread_service_api::ActiveEventSubscriptionTracker;

/// Whether any persisted subscription would actually keep a backend
/// subscription active. Legacy `Schedule` entries are ignored on restore (the
/// client owns scheduling now), so a snapshot containing only `Schedule`
/// entries must not make the thread look like it is waiting on an event
/// subscription.
///
/// Note: legacy `Fs`/`ProcessExit` entries are still counted here even though
/// restore also drops them; that mismatch predates this helper and is tracked
/// separately, so this only narrows the `Schedule` case.
pub(super) fn has_active_backend_subscriptions(
    subscriptions: &[PersistedSubscription],
) -> bool {
    subscriptions
        .iter()
        .any(|subscription| !matches!(subscription, PersistedSubscription::Schedule { .. }))
}

pub(crate) fn xcode_26_4_mcp_elicitations_auto_deny(
    client_name: Option<&str>,
    client_version: Option<&str>,
) -> bool {
    // Xcode 26.4 shipped before app-server MCP elicitation requests were
    // client-visible. Keep elicitations auto-denied for that client line.
    // TODO: Remove this compatibility hack once Xcode 26.4 ages out.
    client_name == Some("Xcode")
        && client_version.is_some_and(|version| version.starts_with("26.4"))
}

/// Forwards a thread's app-server client identity to the live thread command
/// runtime, deriving the Xcode 26.4 elicitation auto-deny flag first.
///
/// Shared by the turn and thread request processors plus the thread-start task,
/// which all set the same client info over a `LiveThreadCommandRuntime`.
pub(crate) async fn set_app_server_client_info_via(
    live_thread_command: &dyn LiveThreadCommandRuntime,
    thread_id: ThreadId,
    app_server_client_name: Option<String>,
    app_server_client_version: Option<String>,
) -> Result<(), JSONRPCErrorError> {
    let mcp_elicitations_auto_deny = xcode_26_4_mcp_elicitations_auto_deny(
        app_server_client_name.as_deref(),
        app_server_client_version.as_deref(),
    );
    live_thread_command
        .set_live_thread_app_server_client_info(
            thread_id,
            AppServerClientInfo {
                app_server_client_name,
                app_server_client_version,
                mcp_elicitations_auto_deny,
            },
        )
        .await
        .map_err(|err| match err {
            ProtocolErr::ThreadNotFound(thread_id) => thread_not_found_error(thread_id),
            err => internal_error(format!("failed to set app server client info: {err}")),
        })
}

pub(super) const THREAD_TURNS_DEFAULT_LIMIT: usize = 25;
pub(super) const THREAD_TURNS_MAX_LIMIT: usize = 100;

pub(super) fn thread_backwards_cursor_for_sort_key(
    thread: &StoredThread,
    sort_key: StoreThreadSortKey,
    sort_direction: SortDirection,
) -> Option<String> {
    // Thread listings are ordered by the rollout head's mtime for both sort
    // keys (rollout names no longer carry a timestamp), so the reverse cursor
    // must use the same clock.
    let timestamp = match sort_key {
        StoreThreadSortKey::CreatedAt | StoreThreadSortKey::UpdatedAt => thread.updated_at,
    };
    // The state DB stores unique millisecond timestamps. Offset the reverse cursor by one
    // millisecond so the opposite-direction query includes the page anchor.
    let timestamp = match sort_direction {
        SortDirection::Asc => timestamp.checked_add_signed(ChronoDuration::milliseconds(1))?,
        SortDirection::Desc => timestamp.checked_sub_signed(ChronoDuration::milliseconds(1))?,
    };
    Some(timestamp.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub(super) struct ThreadTurnsPage {
    pub(super) turns: Vec<Turn>,
    pub(super) next_cursor: Option<String>,
    pub(super) backwards_cursor: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ThreadTurnsCursor {
    turn_id: String,
    include_anchor: bool,
}

pub(super) fn paginate_thread_turns(
    turns: Vec<Turn>,
    cursor: Option<&str>,
    limit: Option<u32>,
    sort_direction: SortDirection,
) -> Result<ThreadTurnsPage, JSONRPCErrorError> {
    if turns.is_empty() {
        return Ok(ThreadTurnsPage {
            turns: Vec::new(),
            next_cursor: None,
            backwards_cursor: None,
        });
    }

    let anchor = cursor.map(parse_thread_turns_cursor).transpose()?;
    let page_size = limit
        .map(|value| value as usize)
        .unwrap_or(THREAD_TURNS_DEFAULT_LIMIT)
        .clamp(1, THREAD_TURNS_MAX_LIMIT);

    let anchor_index = anchor
        .as_ref()
        .and_then(|anchor| turns.iter().position(|turn| turn.id == anchor.turn_id));
    if anchor.is_some() && anchor_index.is_none() {
        return Err(invalid_request(
            "invalid cursor: anchor turn is no longer present",
        ));
    }

    let turn_count = turns.len();
    let (start, end, reverse_page) = match sort_direction {
        SortDirection::Asc => {
            let start = match (anchor.as_ref(), anchor_index) {
                (Some(anchor), Some(anchor_index)) if anchor.include_anchor => anchor_index,
                (Some(_), Some(anchor_index)) => anchor_index + 1,
                _ => 0,
            };
            let end = turn_count.min(start.saturating_add(page_size));
            (start, end, false)
        }
        SortDirection::Desc => {
            let end = match (anchor.as_ref(), anchor_index) {
                (Some(anchor), Some(anchor_index)) if anchor.include_anchor => anchor_index + 1,
                (Some(_), Some(anchor_index)) => anchor_index,
                _ => turn_count,
            };
            (end.saturating_sub(page_size), end, true)
        }
    };

    let page_len = end - start;
    let more_turns_available = match sort_direction {
        SortDirection::Asc => end < turn_count,
        SortDirection::Desc => start > 0,
    };
    let (backwards_index, next_index) = if page_len == 0 {
        (None, None)
    } else {
        match sort_direction {
            SortDirection::Asc => (
                Some(start),
                more_turns_available.then_some(end.saturating_sub(1)),
            ),
            SortDirection::Desc => (
                Some(end.saturating_sub(1)),
                more_turns_available.then_some(start),
            ),
        }
    };
    let backwards_cursor = backwards_index
        .map(|index| {
            serialize_thread_turns_cursor(&turns[index].id, /*include_anchor*/ true)
        })
        .transpose()?;
    let next_cursor = next_index
        .map(|index| {
            serialize_thread_turns_cursor(&turns[index].id, /*include_anchor*/ false)
        })
        .transpose()?;

    let mut page_turns = Vec::with_capacity(page_len);
    page_turns.extend(turns.into_iter().skip(start).take(page_len));
    if reverse_page {
        page_turns.reverse();
    }

    Ok(ThreadTurnsPage {
        turns: page_turns,
        next_cursor,
        backwards_cursor,
    })
}

pub(super) fn serialize_thread_turns_cursor(
    turn_id: &str,
    include_anchor: bool,
) -> Result<String, JSONRPCErrorError> {
    serde_json::to_string(&ThreadTurnsCursor {
        turn_id: turn_id.to_string(),
        include_anchor,
    })
    .map_err(|err| internal_error(format!("failed to serialize cursor: {err}")))
}

pub(super) fn parse_thread_turns_cursor(
    cursor: &str,
) -> Result<ThreadTurnsCursor, JSONRPCErrorError> {
    serde_json::from_str(cursor).map_err(|_| invalid_cursor_error(cursor))
}

#[cfg(test)]
pub(super) fn reconstruct_thread_turns_for_turns_list(
    items: &[RolloutItem],
    loaded_status: ThreadLifecycleStatus,
    has_live_running_thread: bool,
    active_turn: Option<Turn>,
) -> Vec<Turn> {
    finish_thread_turns_list_reconstruction(
        build_display_turns_from_rollout_items(items),
        loaded_status,
        has_live_running_thread,
        active_turn,
    )
}

#[cfg(test)]
pub(super) fn reconstruct_thread_turns_for_turns_list_owned(
    items: Vec<RolloutItem>,
    loaded_status: ThreadLifecycleStatus,
    has_live_running_thread: bool,
    active_turn: Option<Turn>,
) -> Vec<Turn> {
    finish_thread_turns_list_reconstruction(
        build_display_turns_from_owned_rollout_items(items),
        loaded_status,
        has_live_running_thread,
        active_turn,
    )
}

pub(super) fn reconstruct_thread_turns_for_turns_list_owned_for_thread(
    items: Vec<RolloutItem>,
    thread_id: ThreadId,
    loaded_status: ThreadLifecycleStatus,
    has_live_running_thread: bool,
    active_turn: Option<Turn>,
) -> Vec<Turn> {
    finish_thread_turns_list_reconstruction(
        build_display_turns_from_owned_rollout_items_for_thread(items, thread_id),
        loaded_status,
        has_live_running_thread,
        active_turn,
    )
}

fn finish_thread_turns_list_reconstruction(
    mut turns: Vec<Turn>,
    loaded_status: ThreadLifecycleStatus,
    has_live_running_thread: bool,
    active_turn: Option<Turn>,
) -> Vec<Turn> {
    let has_live_in_progress_turn = has_live_running_thread
        || active_turn
            .as_ref()
            .is_some_and(|turn| matches!(turn.status, TurnStatus::InProgress));
    normalize_thread_turns_status(&mut turns, loaded_status, has_live_in_progress_turn);
    if let Some(active_turn) = active_turn {
        merge_turn_history_with_active_turn(&mut turns, active_turn);
    }
    prune_turns_to_latest_compaction_boundary(&mut turns);
    place_compaction_initialization_after_summary(&mut turns);
    turns
}

#[cfg(test)]
pub(super) fn populate_thread_turns_for_persisted_read(thread: &mut Thread, items: &[RolloutItem]) {
    populate_thread_turns_for_persisted_read_timed(thread, items, None);
}

/// Timed variant of [`populate_thread_turns_for_persisted_read`].
///
/// `timings` is `None` on every caller that is not a cold `thread/read`; even
/// when present, no clock is read unless `trace_enabled` is set, so a normal
/// install pays nothing. The sub-laps here mirror the exact steps below and do
/// not change the resulting turns.
pub(super) fn populate_thread_turns_for_persisted_read_timed(
    thread: &mut Thread,
    items: &[RolloutItem],
    mut timings: Option<&mut ThreadReadTimings>,
) {
    let trace = timings.as_ref().is_some_and(|t| t.trace_enabled);
    thread.turns = match ThreadId::from_string(&thread.id) {
        Ok(thread_id) => build_display_turns_from_rollout_items_for_thread_timed(
            items,
            thread_id,
            timings.as_deref_mut(),
        ),
        Err(_) => build_display_turns_from_rollout_items(items),
    };
    let runtime_started = trace.then(std::time::Instant::now);
    apply_runtime_activity_items_from_projected_turns(thread);
    if let (Some(started), Some(t)) = (runtime_started, timings.as_deref_mut()) {
        t.view_runtime_activity = Some(started.elapsed());
    }
    let prune_started = trace.then(std::time::Instant::now);
    prune_turns_to_latest_compaction_boundary(&mut thread.turns);
    if let (Some(started), Some(t)) = (prune_started, timings.as_deref_mut()) {
        t.view_prune = Some(started.elapsed());
    }
    let place_started = trace.then(std::time::Instant::now);
    place_compaction_initialization_after_summary(&mut thread.turns);
    if let (Some(started), Some(t)) = (place_started, timings) {
        t.view_place_init = Some(started.elapsed());
    }
}

pub(super) async fn read_thread_history_items(
    thread_store: &dyn ThreadStore,
    thread_id: ThreadId,
) -> Result<Vec<RolloutItem>, ThreadStoreError> {
    let stored_thread = thread_store
        .read_thread(StoreReadThreadParams {
            thread_id,
            include_archived: true,
            include_history: true,
        })
        .await?;
    let history = stored_thread
        .history
        .ok_or_else(|| ThreadStoreError::Internal {
            message: format!("thread store did not return history for thread {thread_id}"),
        })?;
    Ok(history.items)
}

pub(super) fn normalize_thread_turns_status(
    turns: &mut [Turn],
    loaded_status: ThreadLifecycleStatus,
    has_live_in_progress_turn: bool,
) {
    let status = resolve_thread_status(loaded_status, has_live_in_progress_turn);
    // `Waiting{Retrying}` is a live projection of an in-progress turn, so it must
    // not cause the in-flight turn to be downgraded to `Interrupted` on a read.
    if matches!(status, ThreadLifecycleStatus::Active { .. })
        || matches!(
            status,
            ThreadLifecycleStatus::Waiting {
                reason: app_server_protocol::ThreadLifecycleWaitReason::Retrying,
            }
        )
    {
        return;
    }
    for turn in turns {
        if matches!(turn.status, TurnStatus::InProgress) {
            turn.status = TurnStatus::Interrupted;
        }
    }
}

pub(in crate::request_processors) fn cold_thread_lifecycle_status(
    persisted_status: &ThreadLifecycleStatus,
) -> ThreadLifecycleStatus {
    match persisted_status {
        // Loaded/unloaded and initializing are backend implementation details,
        // not user-facing lifecycle. A cold thread with no durable activity and
        // no failure fact has no current work, so it projects as a settled
        // completed thread rather than exposing backend load state.
        ThreadLifecycleStatus::NotLoaded | ThreadLifecycleStatus::Initializing => {
            ThreadLifecycleStatus::completed(None)
        }
        status @ (ThreadLifecycleStatus::Active { .. }
        | ThreadLifecycleStatus::Waiting { .. }
        | ThreadLifecycleStatus::Final { .. }
        | ThreadLifecycleStatus::SystemError { .. }) => status.clone(),
    }
}

#[cfg(test)]
mod persisted_lifecycle_status_tests {
    use super::*;
    use app_server_protocol::ThreadLifecycleFinalStatus;

    #[test]
    fn cold_projection_preserves_all_durable_semantic_statuses() {
        let preserved_statuses = [
            ThreadLifecycleStatus::Active {
                active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
            },
            ThreadLifecycleStatus::Waiting {
                reason: app_server_protocol::ThreadLifecycleWaitReason::Command,
            },
            ThreadLifecycleStatus::Waiting {
                reason: app_server_protocol::ThreadLifecycleWaitReason::Child,
            },
            ThreadLifecycleStatus::Waiting {
                reason: app_server_protocol::ThreadLifecycleWaitReason::EventSubscription,
            },
            ThreadLifecycleStatus::completed(Some("done".to_string())),
            ThreadLifecycleStatus::errored(Some("failed".to_string())),
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Shutdown,
            },
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
        ];

        for status in preserved_statuses {
            assert_eq!(
                cold_thread_lifecycle_status(&status),
                status,
                "semantic lifecycle should survive a cold backend projection"
            );
        }
    }

    #[test]
    fn cold_projection_semanticizes_backend_only_statuses() {
        let backend_statuses = [
            ThreadLifecycleStatus::NotLoaded,
            ThreadLifecycleStatus::Initializing,
        ];

        for status in backend_statuses {
            assert_eq!(
                cold_thread_lifecycle_status(&status),
                ThreadLifecycleStatus::completed(None),
                "backend-only lifecycle must not escape through the product projection"
            );
        }
    }
}

pub(super) enum ThreadReadViewError {
    InvalidRequest(String),
    Internal(String),
}

/// Read a live thread's agent status, warning on failures other than
/// "thread is not loaded". `ThreadNotFound` is an expected fact for a cold or
/// unloaded thread, so it stays silent; any other error would otherwise be
/// indistinguishable from "not running".
pub(super) async fn live_thread_agent_status_or_warn(
    runtime: &dyn thread_service_api::ThreadLifecycleRuntime,
    thread_id: ThreadId,
    stage: &str,
) -> Option<protocol::protocol::AgentStatus> {
    match runtime.live_thread_agent_status(thread_id).await {
        Ok(status) => Some(status),
        Err(ProtocolErr::ThreadNotFound(_)) => None,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "live_thread_agent_status failed during {stage}: {err}"
            );
            None
        }
    }
}

/// Read a live thread's runtime status, warning on failures other than
/// "thread is not loaded".
pub(super) async fn live_thread_runtime_status_or_warn(
    runtime: &dyn thread_service_api::ThreadLifecycleRuntime,
    thread_id: ThreadId,
    stage: &str,
) -> Option<thread_service_api::ThreadRuntimeStatus> {
    match runtime.live_thread_runtime_status(thread_id).await {
        Ok(status) => Some(status),
        Err(ProtocolErr::ThreadNotFound(_)) => None,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "live_thread_runtime_status failed during {stage}: {err}"
            );
            None
        }
    }
}

/// Read a live thread's info, warning on failures other than
/// "thread is not loaded".
pub(super) async fn live_thread_info_or_warn(
    inspection: &dyn LiveThreadInspectionRuntime,
    thread_id: ThreadId,
    stage: &str,
) -> Option<thread_service_api::LiveThreadInfo> {
    match inspection.live_thread_info(thread_id).await {
        Ok(info) => Some(info),
        Err(ProtocolErr::ThreadNotFound(_)) => None,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "live_thread_info failed during {stage}: {err}"
            );
            None
        }
    }
}

/// Read a live thread's listener handle, warning on failures other than
/// "thread is not loaded".
pub(crate) async fn live_thread_listener_handle_or_warn(
    runtime: &dyn thread_service_api::LiveThreadListenerRuntime,
    thread_id: ThreadId,
    stage: &str,
) -> Option<std::sync::Arc<dyn thread_service_api::LiveThreadListenerHandle>> {
    match runtime.live_thread_listener_handle(thread_id).await {
        Ok(handle) => handle,
        Err(ProtocolErr::ThreadNotFound(_)) => None,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "live_thread_listener_handle failed during {stage}: {err}"
            );
            None
        }
    }
}

/// Read persisted state-db thread metadata, warning on database failures
/// instead of collapsing them into "no metadata row".
pub(crate) async fn state_db_get_thread_or_warn(
    state_db: &StateDbHandle,
    thread_id: ThreadId,
    stage: &str,
) -> Option<ThreadMetadata> {
    match state_db.get_thread(thread_id).await {
        Ok(metadata) => metadata,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "state db get_thread failed during {stage}: {err}"
            );
            None
        }
    }
}

pub(super) fn thread_read_view_error(err: ThreadReadViewError) -> JSONRPCErrorError {
    match err {
        ThreadReadViewError::InvalidRequest(message) => invalid_request(message),
        ThreadReadViewError::Internal(message) => internal_error(message),
    }
}

/// Shared classification for `ThreadStoreError` values across the thread RPC
/// surface. Each RPC keeps only the policy that is genuinely specific to it
/// (for example, archive's idempotent missing-rollout handling); the underlying
/// `ThreadStoreError` variants and their message/typing boundaries live here.
pub(super) enum ThreadStoreErrorClass {
    NotFound,
    RolloutMissing,
    Invalid,
    Internal,
    Unsupported,
}

impl ThreadStoreErrorClass {
    pub(super) fn from_error(err: &ThreadStoreError) -> Self {
        match err {
            ThreadStoreError::ThreadNotFound { .. } => Self::NotFound,
            ThreadStoreError::RolloutNotFound { .. } => Self::RolloutMissing,
            ThreadStoreError::InvalidRequest { .. } => Self::Invalid,
            ThreadStoreError::Unsupported { .. } => Self::Unsupported,
            ThreadStoreError::Conflict { .. } | ThreadStoreError::Internal { .. } => {
                Self::Internal
            }
        }
    }
}

/// Classify a store error while preserving the older matching rule that a
/// `ThreadNotFound`/`RolloutNotFound` error for the *requested* thread is an
/// expected "not present" result. A mismatched id stays an internal error so
/// corrupted store state is not silently swallowed.
pub(super) fn classify_thread_store_error(
    err: &ThreadStoreError,
    thread_id: ThreadId,
) -> ThreadStoreErrorClass {
    match ThreadStoreErrorClass::from_error(err) {
        ThreadStoreErrorClass::NotFound
            if matches!(err, ThreadStoreError::ThreadNotFound { thread_id: missing } if *missing == thread_id) =>
        {
            ThreadStoreErrorClass::NotFound
        }
        ThreadStoreErrorClass::RolloutMissing
            if matches!(err, ThreadStoreError::RolloutNotFound { thread_id: missing } if *missing == thread_id) =>
        {
            ThreadStoreErrorClass::RolloutMissing
        }
        ThreadStoreErrorClass::NotFound | ThreadStoreErrorClass::RolloutMissing => {
            ThreadStoreErrorClass::Internal
        }
        other => other,
    }
}

pub(super) fn unsupported_thread_store_operation(operation: &'static str) -> JSONRPCErrorError {
    method_not_found(format!("{operation} is not supported yet"))
}

pub(super) fn invalid_thread_store_request_message(err: &ThreadStoreError) -> String {
    match err {
        ThreadStoreError::InvalidRequest { message } => message.clone(),
        _ => unreachable!("invalid class must carry an invalid request"),
    }
}

pub(super) fn thread_store_list_error(err: ThreadStoreError) -> JSONRPCErrorError {
    match ThreadStoreErrorClass::from_error(&err) {
        ThreadStoreErrorClass::Invalid => match err {
            ThreadStoreError::InvalidRequest { message } => invalid_request(message),
            _ => unreachable!("invalid class must carry an invalid request"),
        },
        ThreadStoreErrorClass::Unsupported => unsupported_thread_store_operation(match err {
            ThreadStoreError::Unsupported { operation } => operation,
            _ => unreachable!("unsupported class must carry an unsupported operation"),
        }),
        ThreadStoreErrorClass::RolloutMissing => invalid_request(err.to_string()),
        ThreadStoreErrorClass::NotFound | ThreadStoreErrorClass::Internal => {
            internal_error(format!("failed to list threads: {err}"))
        }
    }
}

pub(crate) fn thread_store_resume_read_error(err: ThreadStoreError) -> JSONRPCErrorError {
    match ThreadStoreErrorClass::from_error(&err) {
        ThreadStoreErrorClass::NotFound => {
            invalid_request(format!(
                "no rollout found for thread id {}",
                match &err {
                    ThreadStoreError::ThreadNotFound { thread_id } => *thread_id,
                    _ => unreachable!("not-found class must carry a thread id"),
                }
            ))
        }
        ThreadStoreErrorClass::RolloutMissing => {
            invalid_request(err.to_string())
        }
        ThreadStoreErrorClass::Invalid => match err {
            ThreadStoreError::InvalidRequest { message } => invalid_request(message),
            _ => unreachable!("invalid class must carry an invalid request"),
        },
        ThreadStoreErrorClass::Unsupported => unsupported_thread_store_operation(match err {
            ThreadStoreError::Unsupported { operation } => operation,
            _ => unreachable!("unsupported class must carry an unsupported operation"),
        }),
        ThreadStoreErrorClass::Internal => {
            internal_error(thread_read_error(err))
        }
    }
}

pub(super) fn core_thread_write_error(operation: &str, err: ProtocolErr) -> JSONRPCErrorError {
    match err {
        ProtocolErr::ThreadNotFound(thread_id) => {
            thread_not_found_error(thread_id)
        }
        ProtocolErr::InvalidRequest(message) => invalid_request(message),
        ProtocolErr::UnsupportedOperation(message) => method_not_found(message),
        err => internal_error(format!("failed to {operation}: {err}")),
    }
}

pub(super) fn run_config_write_error(err: ProtocolErr) -> JSONRPCErrorError {
    match err {
        ProtocolErr::ThreadNotFound(thread_id) => thread_not_found_error(thread_id),
        ProtocolErr::InvalidRequest(message) => invalid_request(message),
        err => internal_error(format!("failed to update thread run config: {err}")),
    }
}

pub(super) fn thread_store_archive_error(
    operation: &str,
    err: ThreadStoreError,
) -> JSONRPCErrorError {
    match ThreadStoreErrorClass::from_error(&err) {
        ThreadStoreErrorClass::Invalid => match err {
            ThreadStoreError::InvalidRequest { message } => invalid_request(message),
            _ => unreachable!("invalid class must carry an invalid request"),
        },
        ThreadStoreErrorClass::RolloutMissing => {
            invalid_request(err.to_string())
        }
        ThreadStoreErrorClass::NotFound => {
            internal_error(format!("failed to {operation} thread: {err}"))
        }
        ThreadStoreErrorClass::Unsupported => unsupported_thread_store_operation(match err {
            ThreadStoreError::Unsupported { operation } => operation,
            _ => unreachable!("unsupported class must carry an unsupported operation"),
        }),
        ThreadStoreErrorClass::Internal => {
            internal_error(format!("failed to {operation} thread: {err}"))
        }
    }
}

#[cfg(test)]
mod thread_store_error_classifier_tests {
    use super::*;
    use crate::error_code::INVALID_REQUEST_ERROR_CODE;
    use pretty_assertions::assert_eq;

    #[test]
    fn classifies_each_store_error_variant() {
        let thread_id = ThreadId::new();
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::ThreadNotFound { thread_id }),
            ThreadStoreErrorClass::NotFound
        ));
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::RolloutNotFound { thread_id }),
            ThreadStoreErrorClass::RolloutMissing
        ));
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::InvalidRequest {
                message: "bad request".to_string(),
            }),
            ThreadStoreErrorClass::Invalid
        ));
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::Conflict {
                message: "conflict".to_string(),
            }),
            ThreadStoreErrorClass::Internal
        ));
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::Unsupported {
                operation: "archive_thread",
            }),
            ThreadStoreErrorClass::Unsupported
        ));
        assert!(matches!(
            ThreadStoreErrorClass::from_error(&ThreadStoreError::Internal {
                message: "boom".to_string(),
            }),
            ThreadStoreErrorClass::Internal
        ));
    }

    #[test]
    fn requested_thread_missing_errors_keep_their_class() {
        let requested = ThreadId::new();
        let other = ThreadId::new();

        assert!(matches!(
            classify_thread_store_error(
                &ThreadStoreError::ThreadNotFound {
                    thread_id: requested,
                },
                requested,
            ),
            ThreadStoreErrorClass::NotFound
        ));
        assert!(matches!(
            classify_thread_store_error(
                &ThreadStoreError::RolloutNotFound {
                    thread_id: requested,
                },
                requested,
            ),
            ThreadStoreErrorClass::RolloutMissing
        ));
        assert!(matches!(
            classify_thread_store_error(
                &ThreadStoreError::ThreadNotFound { thread_id: other },
                requested,
            ),
            ThreadStoreErrorClass::Internal
        ));
        assert!(matches!(
            classify_thread_store_error(
                &ThreadStoreError::RolloutNotFound { thread_id: other },
                requested,
            ),
            ThreadStoreErrorClass::Internal
        ));
    }

    #[test]
    fn missing_rollout_policy_is_preserved_by_shared_error_helpers() {
        let thread_id = ThreadId::new();
        let missing = ThreadStoreError::RolloutNotFound { thread_id };

        // Archive keeps its legacy idempotent missing-rollout contract; the
        // caller special-cases `RolloutMissing` before calling this helper.
        let archive_error = thread_store_archive_error("unarchive", ThreadStoreError::RolloutNotFound {
            thread_id,
        });
        assert_eq!(archive_error.code, INVALID_REQUEST_ERROR_CODE);
        assert_eq!(
            archive_error.message,
            format!("no rollout found for thread id {thread_id}")
        );

        // Resume/fork/read helpers route both missing variants through the same
        // invalid-request classifier boundary.
        for err in [
            missing,
            ThreadStoreError::ThreadNotFound { thread_id },
        ] {
            let error = thread_store_resume_read_error(err);
            assert_eq!(error.code, INVALID_REQUEST_ERROR_CODE);
            assert_eq!(
                error.message,
                format!("no rollout found for thread id {thread_id}")
            );
        }
    }

    #[test]
    fn conflict_keeps_the_legacy_internal_error_contract() {
        let conflict = || ThreadStoreError::Conflict {
            message: "conflict".to_string(),
        };

        let list_error = thread_store_list_error(conflict());
        assert_eq!(list_error.code, crate::error_code::INTERNAL_ERROR_CODE);
        assert_eq!(
            list_error.message,
            "failed to list threads: thread-store conflict: conflict"
        );

        let resume_error = thread_store_resume_read_error(conflict());
        assert_eq!(resume_error.code, crate::error_code::INTERNAL_ERROR_CODE);
        assert_eq!(
            resume_error.message,
            "failed to read thread: thread-store conflict: conflict"
        );

        let archive_error = thread_store_archive_error("archive", conflict());
        assert_eq!(archive_error.code, crate::error_code::INTERNAL_ERROR_CODE);
        assert_eq!(
            archive_error.message,
            "failed to archive thread: thread-store conflict: conflict"
        );
    }

    #[test]
    fn thread_not_found_keeps_the_legacy_list_error_contract() {
        let thread_id = ThreadId::new();
        let error = thread_store_list_error(ThreadStoreError::ThreadNotFound { thread_id });
        assert_eq!(error.code, crate::error_code::INTERNAL_ERROR_CODE);
        assert_eq!(
            error.message,
            format!("failed to list threads: thread {thread_id} not found")
        );
    }
}

fn thread_stats_from_rollout_items_and_path(
    items: &[RolloutItem],
    rollout_path: Option<&Path>,
) -> ThreadStats {
    thread_stats_from_compaction_count(persisted_compaction_count(items), rollout_path)
}

pub(super) fn persisted_compaction_count(items: &[RolloutItem]) -> u32 {
    items
        .iter()
        .filter(|item| {
            matches!(*item, RolloutItem::Compacted(_))
                && is_persisted_rollout_item(item, EventPersistenceMode::Limited)
        })
        .count() as u32
}

pub(super) fn persisted_compaction_count_refs(items: &[&RolloutItem]) -> u32 {
    items
        .iter()
        .filter(|item| {
            matches!(item, RolloutItem::Compacted(_))
                && is_persisted_rollout_item(item, EventPersistenceMode::Limited)
        })
        .count() as u32
}

pub(super) fn thread_stats_from_compaction_count(
    history_count: u32,
    rollout_path: Option<&Path>,
) -> ThreadStats {
    let manifest_count = rollout_path
        .and_then(rollout::segmented_compaction_count_for_rollout_path)
        .unwrap_or(0);
    ThreadStats {
        compaction_count: history_count.max(manifest_count),
    }
}

pub(in crate::request_processors) fn apply_thread_stats_from_rollout_items(
    thread: &mut Thread,
    items: &[RolloutItem],
) {
    thread.stats = Some(thread_stats_from_rollout_items_and_path(
        items,
        thread.path.as_deref(),
    ));
}

pub(in crate::request_processors) fn apply_thread_stats_from_rollout_item_refs(
    thread: &mut Thread,
    items: &[&RolloutItem],
) {
    thread.stats = Some(thread_stats_from_compaction_count(
        persisted_compaction_count_refs(items),
        thread.path.as_deref(),
    ));
}

pub(super) fn apply_thread_usage_from_rollout_items(
    thread: &mut Thread,
    rollout_items: &[RolloutItem],
) {
    let (token_usage, context_usage) = latest_thread_usage_from_rollout_items(rollout_items);
    apply_thread_cache_usage_from_rollout_items(thread, rollout_items);
    thread.token_usage = token_usage;
    thread.context_usage = context_usage.map(Into::into);
}

fn latest_thread_usage_from_rollout_items(
    rollout_items: &[RolloutItem],
) -> (
    Option<app_server_protocol::ThreadTokenUsage>,
    Option<protocol::protocol::ThreadContextUsage>,
) {
    let mut token_usage = None;
    let mut token_usage_resolved = false;
    let mut context_usage = None;
    let mut context_usage_resolved = false;

    for item in rollout_items.iter().rev() {
        if !token_usage_resolved
            && let Some(usage) =
                super::token_usage_replay::thread_token_usage_from_rollout_item(item)
        {
            token_usage = Some(usage);
            token_usage_resolved = true;
        }
        if !context_usage_resolved
            && let Some(usage) =
                super::context_usage_replay::thread_context_usage_from_rollout_item(item)
        {
            context_usage = usage.filter(|usage| {
                usage.total_bytes > 0 || usage.tools_metadata_source.is_some()
            });
            context_usage_resolved = true;
        }
        if token_usage_resolved && context_usage_resolved {
            break;
        }
    }

    (token_usage, context_usage)
}

#[cfg(test)]
mod persisted_usage_projection_tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ThreadContextUsage;
    use protocol::protocol::ThreadContextUsageCategoryBreakdown;
    use protocol::protocol::ThreadContextUsageLoadedSkills;
    use protocol::protocol::ThreadContextUsageToolBreakdown;
    use protocol::protocol::ThreadContextUsageUpdatedEvent;
    use protocol::protocol::TokenCountEvent;
    use protocol::protocol::TokenUsageInfo;
    use tempfile::TempDir;

    fn compacted_rollout_item() -> RolloutItem {
        RolloutItem::Compacted(protocol::protocol::CompactedItem {
            message: String::new(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })
    }

    #[test]
    fn stats_use_segment_manifest_for_lifetime_compaction_count() {
        let temp = TempDir::new().expect("temp dir");
        let initial_path = temp
            .path()
            .join("rollout-2026-08-26T00-00-00-00000000-0000-0000-0000-000000000000.jsonl");
        let head_path = temp.path().join(
            "rollout-2026-08-26T00-00-00-00000000-0000-0000-0000-000000000000.compact-000003.jsonl",
        );
        let manifest_path = rollout::segment_manifest_path_for_rollout(&head_path);
        std::fs::write(
            manifest_path,
            serde_json::json!({
                "version": 1,
                "thread_id": "00000000-0000-0000-0000-000000000000",
                "head": head_path.file_name().expect("head file name").to_string_lossy(),
                "segments": [
                    initial_path.file_name().expect("initial file name").to_string_lossy(),
                    "rollout-2026-08-26T00-00-00-00000000-0000-0000-0000-000000000000.compact-000001.jsonl",
                    "rollout-2026-08-26T00-00-00-00000000-0000-0000-0000-000000000000.compact-000002.jsonl",
                    head_path.file_name().expect("head file name").to_string_lossy()
                ],
                "updated_at": "2026-08-26T00:00:00Z"
            })
            .to_string(),
        )
        .expect("write manifest");

        let stats =
            thread_stats_from_rollout_items_and_path(&[compacted_rollout_item()], Some(&head_path));

        assert_eq!(stats.compaction_count, 3);
    }

    #[test]
    fn combined_usage_scan_matches_independent_latest_fact_semantics() {
        for context_boundary in [context_usage_item(0), compacted_item()] {
            let items = vec![
                token_usage_item(Some(100)),
                context_usage_item(50),
                token_usage_item(Some(200)),
                context_boundary,
                token_usage_item(None),
            ];

            let (token_usage, context_usage) = latest_thread_usage_from_rollout_items(&items);

            assert_eq!(
                token_usage,
                super::super::token_usage_replay::latest_thread_token_usage_from_rollout_items(
                    &items
                )
            );
            assert_eq!(
                context_usage,
                super::super::context_usage_replay::latest_nonzero_thread_context_usage_from_rollout_items(
                    &items
                )
            );
            assert_eq!(
                token_usage.as_ref().map(|usage| usage.total.total_tokens),
                Some(200)
            );
            assert_eq!(context_usage, None);
        }
    }

    #[test]
    fn combined_projection_preserves_known_empty_registered_definitions() {
        let mut known = context_usage_item(0);
        if let RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(event)) = &mut known {
            event.usage.tools_metadata_source = Some(protocol::protocol::ToolsMetadataSource::RegisteredTools);
        }
        let (_, usage) = latest_thread_usage_from_rollout_items(&[known]);
        let usage = usage.expect("observed empty definitions must survive list/read projection");
        assert_eq!(usage.total_bytes, 0);
        assert_eq!(usage.categories.tools_metadata, 0);
        assert!(usage.tools_metadata_source.is_some());
    }

    fn token_usage_item(total_tokens: Option<i64>) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            cache_usage: None,
            info: total_tokens.map(TokenUsageInfo::full_context_window),
            rate_limits: None,
        }))
    }

    fn context_usage_item(total_bytes: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
                    budget_tokens: None,
                    budget_context_window: None,
                    compact_trigger_tokens: None,
                    reasoning_bytes_known: None,
                    tools_metadata_source: (total_bytes > 0).then_some(protocol::protocol::ToolsMetadataSource::RegisteredTools),
                    total_bytes,
                    budget_used_percent: None,
                    categories: ThreadContextUsageCategoryBreakdown {
                        compact: 0,
                        skills_metadata: 0,
                        concrete_skills: 0,
                        tools_metadata: 0,
                        tool_calls: 0,
                        user_messages: 0,
                        llm_messages: 0,
                        reasoning: 0,
                    },
                    loaded_skills: ThreadContextUsageLoadedSkills {
                        loaded_count: 0,
                        total_count: None,
                        skills: Vec::new(),
                    },
                    tool_breakdown: ThreadContextUsageToolBreakdown::default(),
                },
            },
        ))
    }

    fn compacted_item() -> RolloutItem {
        RolloutItem::Compacted(CompactedItem {
            message: "summary".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })
    }
}

pub(crate) fn stored_thread_session_source_with_agent_metadata(
    thread: &StoredThread,
) -> protocol::protocol::SessionSource {
    with_thread_spawn_agent_metadata(
        thread.source.clone(),
        thread.agent_nickname.clone(),
        thread.agent_role.clone(),
    )
}

pub(crate) fn stored_thread_root_agent_metadata(thread: &StoredThread) -> Option<AgentMetadata> {
    if thread.source.is_non_root_agent() {
        return None;
    }
    if thread.agent_role.is_none()
        && thread.agent_role_description.is_none()
        && thread.agent_role_instructions.is_none()
        && thread.applied_base_instructions.is_none()
    {
        return None;
    }
    Some(AgentMetadata {
        agent_role: thread.agent_role.clone(),
        agent_role_description: thread.agent_role_description.clone(),
        agent_role_instructions: thread.agent_role_instructions.clone(),
        applied_base_instructions: thread.applied_base_instructions.clone(),
        ..Default::default()
    })
}

pub(crate) fn stored_thread_root_agent_metadata_with_persisted(
    thread: &StoredThread,
    persisted_metadata: Option<&state_api::ThreadMetadata>,
) -> Result<Option<AgentMetadata>, JSONRPCErrorError> {
    if thread.source.is_non_root_agent() {
        return Ok(None);
    }

    let mut metadata = stored_thread_root_agent_metadata(thread).unwrap_or_default();
    let mut has_metadata = metadata.agent_role.is_some()
        || metadata.agent_role_description.is_some()
        || metadata.agent_role_instructions.is_some()
        || metadata.applied_base_instructions.is_some();
    if let Some(persisted_metadata) = persisted_metadata {
        if let Some(agent_role) = persisted_metadata.agent_role.as_ref() {
            metadata.agent_role = Some(agent_role.clone());
            has_metadata = true;
        }
        if let Some(description) = persisted_metadata.agent_role_description.as_ref() {
            metadata.agent_role_description = Some(description.clone());
            has_metadata = true;
        }
        if let Some(instructions) = persisted_metadata.agent_role_instructions.as_ref() {
            metadata.agent_role_instructions = Some(instructions.clone());
            has_metadata = true;
        }
        if let Some(applied_base) = persisted_metadata.applied_base_instructions.as_ref() {
            metadata.applied_base_instructions = Some(applied_base.clone());
            has_metadata = true;
        }
    }

    Ok(has_metadata.then_some(metadata))
}

pub(crate) fn overlay_live_root_agent_metadata(
    thread: &mut Thread,
    config_snapshot: &ThreadConfigSnapshot,
) {
    if config_snapshot.root_agent_role.is_some() {
        thread
            .agent_role
            .clone_from(&config_snapshot.root_agent_role);
    }
    if config_snapshot.root_agent_role_description.is_some() {
        thread
            .role_description
            .clone_from(&config_snapshot.root_agent_role_description);
    }
}

pub(crate) fn thread_from_stored_thread(
    thread: StoredThread,
    fallback_provider: &str,
    fallback_cwd: &AbsolutePathBuf,
) -> (Thread, Option<thread_store::StoredThreadHistory>) {
    let stored_agent_role = thread.agent_role.clone();
    let stored_role_description = thread.agent_role_description.clone();
    let source = stored_thread_session_source_with_agent_metadata(&thread);
    let path = thread.rollout_path;
    let git_info = thread.git_info.map(|info| ApiGitInfo {
        sha: info.commit_hash.map(|sha| sha.0),
        branch: info.branch,
        origin_url: info.repository_url,
    });
    let cwd = AbsolutePathBuf::relative_to_current_dir(path_utils::normalize_for_native_workdir(
        thread.cwd,
    ))
    .unwrap_or_else(|err| {
        warn!("failed to normalize thread cwd while reading stored thread: {err}");
        fallback_cwd.clone()
    });
    let history = thread.history;
    let thread_id = thread.thread_id.to_string();
    let mut thread = Thread {
        id: thread_id.clone(),
        session_id: thread_id,
        forked_from_id: thread.forked_from_id.map(|id| id.to_string()),
        preview: thread.preview,
        ephemeral: false,
        model_provider: if thread.model_provider.is_empty() {
            fallback_provider.to_string()
        } else {
            thread.model_provider
        },
        model: thread.model,
        reasoning_effort: thread.reasoning_effort.clone(),
        created_at: thread.created_at.timestamp(),
        updated_at: thread.updated_at.timestamp(),
        lifecycle_status: thread
            .thread_status
            .unwrap_or(ThreadLifecycleStatus::NotLoaded),
        path,
        cwd,
        cli_version: thread.cli_version,
        agent_nickname: source.get_nickname(),
        agent_role: stored_agent_role.or_else(|| source.get_agent_role()),
        role_description: stored_role_description,
        source: source.into(),
        thread_source: thread.thread_source.map(Into::into),
        git_info,
        name: thread.name,
        skills: thread.skills.into_iter().map(Into::into).collect(),
        token_usage: None,
        context_usage: None,
        cache_usage: None,
        turns: Vec::new(),
        active_subscription_items: None,
        active_command_items: None,
        pending_input: None,
        stats: None,
    };
    if let Some(history) = history.as_ref() {
        apply_thread_usage_from_rollout_items(&mut thread, history.items.as_slice());
        apply_thread_stats_from_rollout_items(&mut thread, history.items.as_slice());
    }
    (thread, history)
}

pub(crate) fn apply_stored_agent_metadata_to_loaded_thread(
    loaded_thread: &mut Thread,
    stored_agent_role: Option<String>,
    stored_role_description: Option<String>,
) {
    if stored_agent_role.is_some() {
        loaded_thread.agent_role = stored_agent_role;
    }
    if stored_role_description.is_some() {
        loaded_thread.role_description = stored_role_description;
    }
}

#[cfg(test)]
mod stored_agent_metadata_tests {
    use super::*;
    use utils_absolute_path::test_support::PathBufExt;

    fn loaded_thread() -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    #[test]
    fn stored_agent_metadata_applies_only_the_stored_role() {
        let mut thread = loaded_thread();
        thread.agent_role = Some("default".to_string());

        apply_stored_agent_metadata_to_loaded_thread(
            &mut thread,
            Some("feature-owner".to_string()),
            Some("Owns the feature.".to_string()),
        );

        assert_eq!(thread.agent_role.as_deref(), Some("feature-owner"));
    }
}

#[cfg(test)]
pub(super) async fn sync_active_event_subscriptions(
    active_event_subscriptions: &ActiveEventSubscriptionTracker,
    thread_watch_manager: &ThreadWatchManager,
    thread_id: ThreadId,
    active_count: usize,
) {
    active_event_subscriptions.set_active_count(thread_id, active_count);
    let thread_id_str = thread_id.to_string();
    thread_watch_manager
        .note_active_event_subscriptions(thread_id_str.as_str(), active_count)
        .await;
}

pub(super) fn preview_from_rollout_items(items: &[RolloutItem]) -> String {
    items
        .iter()
        .find_map(|item| match item {
            RolloutItem::EventMsg(protocol::protocol::EventMsg::UserMessage(user)) => {
                Some(user.message.clone())
            }
            _ => None,
        })
        .map(|preview| match preview.find(USER_MESSAGE_BEGIN) {
            Some(idx) => preview[idx + USER_MESSAGE_BEGIN.len()..].trim().to_string(),
            None => preview,
        })
        .unwrap_or_default()
}

pub(super) fn requested_permissions_trust_project(overrides: &ConfigOverrides, cwd: &Path) -> bool {
    if matches!(
        overrides.sandbox_mode,
        Some(
            protocol::config_types::SandboxMode::WorkspaceWrite
                | protocol::config_types::SandboxMode::DangerFullAccess
        )
    ) {
        return true;
    }

    if matches!(
        overrides.default_permissions.as_deref(),
        Some(
            BUILT_IN_PERMISSION_PROFILE_WORKSPACE | BUILT_IN_PERMISSION_PROFILE_DANGER_FULL_ACCESS
        )
    ) {
        return true;
    }

    overrides
        .permission_profile
        .as_ref()
        .is_some_and(|profile| permission_profile_trusts_project(profile, cwd))
}

pub(super) fn permission_profile_trusts_project(
    profile: &protocol::models::PermissionProfile,
    cwd: &Path,
) -> bool {
    match profile {
        protocol::models::PermissionProfile::Disabled
        | protocol::models::PermissionProfile::External { .. } => true,
        protocol::models::PermissionProfile::Managed { .. } => profile
            .file_system_sandbox_policy()
            .can_write_path_with_cwd(cwd, cwd),
    }
}

pub(crate) fn build_thread_from_snapshot(
    thread_id: ThreadId,
    session_id: String,
    config_snapshot: &ThreadConfigSnapshot,
    path: Option<PathBuf>,
) -> Thread {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    Thread {
        id: thread_id.to_string(),
        session_id,
        forked_from_id: None,
        preview: String::new(),
        ephemeral: config_snapshot.ephemeral,
        model_provider: config_snapshot.model_provider_id.clone(),
        model: Some(config_snapshot.model.clone()),
        reasoning_effort: config_snapshot.reasoning_effort.clone(),
        created_at: now,
        updated_at: now,
        lifecycle_status: ThreadLifecycleStatus::NotLoaded,
        path,
        cwd: config_snapshot.cwd.clone(),
        cli_version: env!("CARGO_PKG_VERSION").to_string(),
        agent_nickname: config_snapshot.session_source.get_nickname(),
        agent_role: config_snapshot
            .root_agent_role
            .clone()
            .or_else(|| config_snapshot.session_source.get_agent_role()),
        role_description: config_snapshot.root_agent_role_description.clone(),
        source: config_snapshot.session_source.clone().into(),
        thread_source: config_snapshot.thread_source.map(Into::into),
        git_info: None,
        name: None,
        skills: Vec::new(),
        token_usage: None,
        context_usage: None,
        cache_usage: None,
        turns: Vec::new(),
        active_subscription_items: None,
        active_command_items: None,
        pending_input: None,
        stats: None,
    }
}

pub(super) fn build_thread_from_live_snapshot(
    thread_id: ThreadId,
    live_snapshot: &LiveThreadSnapshot,
) -> Thread {
    build_thread_from_snapshot(
        thread_id,
        live_snapshot.info.session_id.to_string(),
        &live_snapshot.config_snapshot,
        live_snapshot.info.rollout_path.clone(),
    )
}

#[cfg(test)]
mod active_backend_subscriptions_tests {
    use super::has_active_backend_subscriptions;
    use protocol::subscriptions::PersistedSubscription;

    fn schedule() -> PersistedSubscription {
        PersistedSubscription::Schedule {
            subscription_id: "legacy-schedule".to_string(),
            schedule: None,
            label: None,
            message: None,
        }
    }

    fn event_command() -> PersistedSubscription {
        PersistedSubscription::EventCommand {
            subscription_id: "live".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }
    }

    #[test]
    fn schedule_only_is_not_active() {
        assert!(!has_active_backend_subscriptions(&[schedule()]));
        assert!(!has_active_backend_subscriptions(&[]));
    }

    #[test]
    fn event_command_counts_even_alongside_schedule() {
        assert!(has_active_backend_subscriptions(&[event_command()]));
        assert!(has_active_backend_subscriptions(&[schedule(), event_command()]));
    }
}
