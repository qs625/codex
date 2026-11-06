use super::*;
use codex_agent_runtime::AgentMetadata;
use protocol::AgentPath;
#[cfg(test)]
use thread_service_api::ActiveEventSubscriptionTracker;

pub(super) fn xcode_26_4_mcp_elicitations_auto_deny(
    client_name: Option<&str>,
    client_version: Option<&str>,
) -> bool {
    // Xcode 26.4 shipped before app-server MCP elicitation requests were
    // client-visible. Keep elicitations auto-denied for that client line.
    // TODO: Remove this compatibility hack once Xcode 26.4 ages out.
    client_name == Some("Xcode")
        && client_version.is_some_and(|version| version.starts_with("26.4"))
}

pub(super) const THREAD_TURNS_DEFAULT_LIMIT: usize = 25;
pub(super) const THREAD_TURNS_MAX_LIMIT: usize = 100;

pub(super) fn thread_backwards_cursor_for_sort_key(
    thread: &StoredThread,
    sort_key: StoreThreadSortKey,
    sort_direction: SortDirection,
) -> Option<String> {
    let timestamp = match sort_key {
        StoreThreadSortKey::CreatedAt => thread.created_at,
        StoreThreadSortKey::UpdatedAt => thread.updated_at,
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
    serde_json::from_str(cursor).map_err(|_| invalid_request(format!("invalid cursor: {cursor}")))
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

pub(super) fn populate_thread_turns_for_persisted_read(thread: &mut Thread, items: &[RolloutItem]) {
    thread.turns = ThreadId::from_string(&thread.id)
        .ok()
        .map(|thread_id| build_display_turns_from_rollout_items_for_thread(items, thread_id))
        .unwrap_or_else(|| build_display_turns_from_rollout_items(items));
    apply_runtime_activity_items_from_projected_turns(thread);
    prune_turns_to_latest_compaction_boundary(&mut thread.turns);
    place_compaction_initialization_after_summary(&mut thread.turns);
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
    if matches!(status, ThreadLifecycleStatus::Active { .. }) {
        return;
    }
    for turn in turns {
        if matches!(turn.status, TurnStatus::InProgress) {
            turn.status = TurnStatus::Interrupted;
        }
    }
}

pub(super) fn apply_persisted_thread_lifecycle_status(thread: &mut Thread, items: &[RolloutItem]) {
    match persisted_terminal_agent_status_from_rollout_items(items) {
        Some(status)
            if should_project_persisted_terminal_lifecycle_status(thread, &status, items) =>
        {
            thread.lifecycle_status =
                super::ops::thread_lifecycle_status_from_agent_status(&status);
        }
        Some(_) => {}
        None => {}
    }
}

fn persisted_terminal_agent_status_from_rollout_items(
    items: &[RolloutItem],
) -> Option<AgentStatus> {
    let latest_event_status = items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(event))
            if event.last_agent_message.is_none() =>
        {
            None
        }
        RolloutItem::EventMsg(event) => codex_agent_runtime::agent_status_from_event(event)
            .filter(is_persisted_terminal_agent_status),
        _ => None,
    });
    if matches!(latest_event_status, Some(AgentStatus::Shutdown)) {
        return latest_event_status;
    }

    let Some(last_turn) = thread_history::build_turns_from_rollout_items(items)
        .into_iter()
        .next_back()
    else {
        return latest_event_status;
    };
    match last_turn.status {
        TurnStatus::Completed => items.iter().rev().find_map(|item| match item {
            RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(event))
                if event.turn_id == last_turn.id && event.last_agent_message.is_some() =>
            {
                Some(AgentStatus::Completed(event.last_agent_message.clone()))
            }
            _ => None,
        }),
        TurnStatus::Failed => Some(AgentStatus::Errored(
            last_turn
                .error
                .map(|error| error.message)
                .unwrap_or_else(|| "thread turn failed".to_string()),
        )),
        TurnStatus::Interrupted => Some(AgentStatus::Interrupted),
        TurnStatus::InProgress => None,
    }
}

fn is_persisted_terminal_agent_status(status: &AgentStatus) -> bool {
    matches!(
        status,
        AgentStatus::Completed(_)
            | AgentStatus::Errored(_)
            | AgentStatus::Interrupted
            | AgentStatus::Shutdown
    )
}

pub(super) fn should_project_persisted_terminal_lifecycle_status(
    thread: &Thread,
    status: &AgentStatus,
    items: &[RolloutItem],
) -> bool {
    // Persisted history is the cold-thread authority for the latest turn
    // outcome. The state DB lifecycle value is only a cache and may describe an
    // earlier turn, including an earlier terminal result.
    if matches!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::SystemError { .. }
    ) && matches!(status, AgentStatus::Errored(_))
    {
        // A system error is more precise than the generic failed-turn outcome.
        // Preserve it only while the latest persisted turn is also failed; a
        // later completed/interrupted/shutdown outcome replaces it.
        return false;
    }
    if matches!(
        thread.lifecycle_status,
        ThreadLifecycleStatus::Final {
            result: app_server_protocol::ThreadLifecycleFinalStatus::RuntimeRestartInterrupted,
        }
    ) && matches!(status, AgentStatus::Interrupted)
        && latest_turn_abort_reason(items)
            == Some(protocol::protocol::TurnAbortReason::RuntimeRestartInterrupted)
    {
        // The rollout's generic interrupted projection and the state DB's
        // restart-specific lifecycle describe the same latest turn. Preserve
        // the more precise backend fact instead of degrading it.
        return false;
    }
    true
}

fn latest_turn_abort_reason(
    items: &[RolloutItem],
) -> Option<protocol::protocol::TurnAbortReason> {
    let last_turn_id = thread_history::build_turns_from_rollout_items(items)
        .into_iter()
        .next_back()?
        .id;
    items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event))
            if event.turn_id.as_deref() == Some(last_turn_id.as_str()) =>
        {
            Some(event.reason.clone())
        }
        _ => None,
    })
}

pub(in crate::request_processors) fn cold_thread_lifecycle_status(
    persisted_status: &ThreadLifecycleStatus,
) -> ThreadLifecycleStatus {
    match persisted_status {
        // Loaded/unloaded is a backend implementation detail. Persisted
        // semantic lifecycle is authoritative across a runtime restart until
        // recovery or a newer authoritative transition replaces it.
        status @ (ThreadLifecycleStatus::Active { .. }
        | ThreadLifecycleStatus::Waiting { .. }
        | ThreadLifecycleStatus::SystemError { .. }
        | ThreadLifecycleStatus::Final { .. }) => status.clone(),
        // Initializing is a live-only transition and NotLoaded is retained only
        // as a legacy persisted/wire input. A cold thread without a durable
        // unfinished or failure fact has no current work.
        ThreadLifecycleStatus::Initializing | ThreadLifecycleStatus::NotLoaded => {
            ThreadLifecycleStatus::completed(None)
        }
    }
}

#[cfg(test)]
mod persisted_lifecycle_status_tests {
    use super::*;
    use app_server_protocol::ThreadLifecycleFinalStatus;
    use protocol::protocol::ExternalTerminalStatus;
    use protocol::protocol::ExternalTerminalStatusEvent;
    use protocol::protocol::TurnAbortReason;
    use protocol::protocol::TurnAbortedEvent;
    use protocol::protocol::TurnCompleteEvent;

    fn external_root_thread() -> Thread {
        let cwd = AbsolutePathBuf::try_from(PathBuf::from("/tmp")).expect("absolute cwd");
        Thread {
            id: "thread-id".to_string(),
            session_id: "thread-id".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "claude_cli".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd,
            cli_version: "0.0.0".to_string(),
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            source: protocol::protocol::SessionSource::VSCode.into(),
            thread_source: Some(app_server_protocol::ThreadSource::User),
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
        }
    }

    #[test]
    fn external_root_without_terminal_fact_does_not_invent_outcome() {
        let mut thread = external_root_thread();

        apply_persisted_thread_lifecycle_status(&mut thread, &[]);

        assert_eq!(thread.lifecycle_status, ThreadLifecycleStatus::NotLoaded);
    }

    #[test]
    fn external_root_with_agent_metadata_does_not_invent_outcome() {
        let mut thread = external_root_thread();
        thread.agent_path = Some("/foo_project".to_string());
        thread.agent_role = Some("codex_cli".to_string());
        thread.agent_nickname = Some("codex_cli".to_string());
        thread.model_provider = "codex_cli".to_string();

        apply_persisted_thread_lifecycle_status(&mut thread, &[]);

        assert_eq!(thread.lifecycle_status, ThreadLifecycleStatus::NotLoaded);
    }

    #[test]
    fn external_subagent_metadata_does_not_project_as_root() {
        let mut thread = external_root_thread();
        thread.agent_path = Some("/root/external".to_string());
        thread.agent_role = Some("codex_cli".to_string());
        thread.agent_nickname = Some("codex_cli".to_string());
        thread.model_provider = "codex_cli".to_string();
        thread.source = protocol::protocol::SessionSource::SubAgent(
            protocol::protocol::SubAgentSource::ThreadSpawn {
                parent_thread_id: ThreadId::new(),
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            },
        )
        .into();

        apply_persisted_thread_lifecycle_status(&mut thread, &[]);

        assert_eq!(thread.lifecycle_status, ThreadLifecycleStatus::NotLoaded);
    }

    #[test]
    fn external_root_shutdown_terminal_fact_projects_shutdown() {
        let mut thread = external_root_thread();
        let thread_id = ThreadId::new();
        let items = vec![RolloutItem::EventMsg(
            protocol::protocol::EventMsg::ExternalTerminalStatus(ExternalTerminalStatusEvent {
                thread_id,
                turn_id: "turn-1".to_string(),
                status: ExternalTerminalStatus::Shutdown,
                message: None,
                terminal_at_ms: 1,
            }),
        )];

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Shutdown,
            }
        );
    }

    #[test]
    fn external_root_terminal_facts_project_final_statuses() {
        let mut errored_thread = external_root_thread();
        let thread_id = ThreadId::new();
        let errored_items = vec![RolloutItem::EventMsg(
            protocol::protocol::EventMsg::ExternalTerminalStatus(ExternalTerminalStatusEvent {
                thread_id,
                turn_id: "turn-1".to_string(),
                status: ExternalTerminalStatus::Errored,
                message: Some("provider failed".to_string()),
                terminal_at_ms: 1,
            }),
        )];

        apply_persisted_thread_lifecycle_status(&mut errored_thread, &errored_items);

        assert_eq!(
            errored_thread.lifecycle_status,
            ThreadLifecycleStatus::errored(Some("provider failed".to_string()))
        );

        let mut completed_thread = external_root_thread();
        let completed_items = vec![RolloutItem::EventMsg(
            protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: Some("done".to_string()),
                completed_at: Some(1),
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )];

        apply_persisted_thread_lifecycle_status(&mut completed_thread, &completed_items);

        assert_eq!(
            completed_thread.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
    }

    #[test]
    fn external_root_turn_complete_without_message_does_not_project_completed() {
        let mut thread = external_root_thread();
        let items = vec![RolloutItem::EventMsg(
            protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "external-init-context".to_string(),
                last_agent_message: None,
                completed_at: Some(1),
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )];

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(thread.lifecycle_status, ThreadLifecycleStatus::NotLoaded);
    }

    #[test]
    fn native_terminal_completion_replaces_stale_non_terminal_status() {
        let mut completed_thread = external_root_thread();
        completed_thread.model_provider = "mock_provider".to_string();
        completed_thread.lifecycle_status = ThreadLifecycleStatus::Active {
            active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
        };
        let completed_items = vec![RolloutItem::EventMsg(
            protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: Some("done".to_string()),
                completed_at: Some(1),
                duration_ms: None,
                time_to_first_token_ms: None,
            }),
        )];

        apply_persisted_thread_lifecycle_status(&mut completed_thread, &completed_items);

        assert_eq!(
            completed_thread.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
    }

    #[test]
    fn native_failed_turn_preserves_genuine_system_error() {
        let mut thread = external_root_thread();
        thread.model_provider = "mock_provider".to_string();
        thread.lifecycle_status =
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string()));
        let items = vec![
            RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: Some(1),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            )),
            RolloutItem::EventMsg(protocol::protocol::EventMsg::Error(
                protocol::protocol::ErrorEvent {
                    message: "runtime failed".to_string(),
                    codex_error_info: None,
                },
            )),
            RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(
                TurnCompleteEvent {
                    turn_id: "turn-1".to_string(),
                    last_agent_message: Some("partial".to_string()),
                    completed_at: Some(2),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            )),
        ];

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string()))
        );
    }

    fn native_thread_with_status(status: ThreadLifecycleStatus) -> Thread {
        let mut thread = external_root_thread();
        thread.model_provider = "mock_provider".to_string();
        thread.lifecycle_status = status;
        thread
    }

    fn interrupted_turn_items(
        turn_id: &str,
        reason: TurnAbortReason,
    ) -> Vec<RolloutItem> {
        vec![
            RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: turn_id.to_string(),
                    started_at: Some(1),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            )),
            RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(
                TurnAbortedEvent {
                    turn_id: Some(turn_id.to_string()),
                    reason,
                    completed_at: Some(2),
                    duration_ms: None,
                },
            )),
        ]
    }

    fn runtime_restart_interrupted_status() -> ThreadLifecycleStatus {
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::RuntimeRestartInterrupted,
        }
    }

    #[test]
    fn cold_projection_preserves_precise_latest_runtime_restart_interruption() {
        let mut thread = native_thread_with_status(runtime_restart_interrupted_status());
        let items = interrupted_turn_items(
            "turn-restart",
            TurnAbortReason::RuntimeRestartInterrupted,
        );

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(
            thread.lifecycle_status,
            runtime_restart_interrupted_status()
        );
        assert_eq!(
            serde_json::to_value(&thread.lifecycle_status).expect("serialize lifecycle"),
            serde_json::json!({
                "type": "final",
                "result": { "type": "runtimeRestartInterrupted" }
            }),
        );
    }

    #[test]
    fn cold_projection_keeps_ordinary_interruption_ordinary() {
        let mut thread = native_thread_with_status(ThreadLifecycleStatus::completed(None));
        let items = interrupted_turn_items("turn-interrupted", TurnAbortReason::Interrupted);

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            }
        );
    }

    #[test]
    fn later_terminal_outcomes_replace_stale_runtime_restart_interruption() {
        let mut completed_thread =
            native_thread_with_status(runtime_restart_interrupted_status());
        apply_persisted_thread_lifecycle_status(
            &mut completed_thread,
            &[RolloutItem::EventMsg(
                protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                    turn_id: "turn-completed".to_string(),
                    last_agent_message: Some("done".to_string()),
                    completed_at: Some(3),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                }),
            )],
        );
        assert_eq!(
            completed_thread.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );

        let mut errored_thread =
            native_thread_with_status(runtime_restart_interrupted_status());
        apply_persisted_thread_lifecycle_status(
            &mut errored_thread,
            &[
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                    protocol::protocol::TurnStartedEvent {
                        turn_id: "turn-failed".to_string(),
                        started_at: Some(3),
                        model_context_window: None,
                        collaboration_mode_kind: Default::default(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::Error(
                    protocol::protocol::ErrorEvent {
                        message: "latest failure".to_string(),
                        codex_error_info: None,
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(
                    TurnCompleteEvent {
                        turn_id: "turn-failed".to_string(),
                        last_agent_message: Some("partial".to_string()),
                        completed_at: Some(4),
                        duration_ms: None,
                        time_to_first_token_ms: None,
                    },
                )),
            ],
        );
        assert_eq!(
            errored_thread.lifecycle_status,
            ThreadLifecycleStatus::errored(Some("latest failure".to_string()))
        );

        let mut shutdown_thread =
            native_thread_with_status(runtime_restart_interrupted_status());
        apply_persisted_thread_lifecycle_status(
            &mut shutdown_thread,
            &[RolloutItem::EventMsg(
                protocol::protocol::EventMsg::ExternalTerminalStatus(
                    ExternalTerminalStatusEvent {
                        thread_id: ThreadId::new(),
                        turn_id: "turn-shutdown".to_string(),
                        status: ExternalTerminalStatus::Shutdown,
                        message: None,
                        terminal_at_ms: 5,
                    },
                ),
            )],
        );
        assert_eq!(
            shutdown_thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Shutdown,
            }
        );
    }

    #[test]
    fn later_ordinary_interruption_replaces_stale_runtime_restart_interruption() {
        let mut thread = native_thread_with_status(runtime_restart_interrupted_status());
        let items = interrupted_turn_items("turn-later", TurnAbortReason::Interrupted);

        apply_persisted_thread_lifecycle_status(&mut thread, &items);

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            }
        );
    }

    #[test]
    fn cold_latest_turn_outcome_replaces_stale_cached_terminal_status() {
        let mut completed_thread = external_root_thread();
        completed_thread.model_provider = "mock_provider".to_string();
        completed_thread.lifecycle_status =
            ThreadLifecycleStatus::errored(Some("old failure".to_string()));
        apply_persisted_thread_lifecycle_status(
            &mut completed_thread,
            &[RolloutItem::EventMsg(
                protocol::protocol::EventMsg::TurnComplete(TurnCompleteEvent {
                    turn_id: "turn-completed".to_string(),
                    last_agent_message: Some("done".to_string()),
                    completed_at: Some(2),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                }),
            )],
        );
        assert_eq!(
            completed_thread.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );

        let mut failed_thread = external_root_thread();
        failed_thread.model_provider = "mock_provider".to_string();
        failed_thread.lifecycle_status =
            ThreadLifecycleStatus::completed(Some("old completion".to_string()));
        apply_persisted_thread_lifecycle_status(
            &mut failed_thread,
            &[
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                    protocol::protocol::TurnStartedEvent {
                        turn_id: "turn-failed".to_string(),
                        started_at: Some(1),
                        model_context_window: None,
                        collaboration_mode_kind: Default::default(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::Error(
                    protocol::protocol::ErrorEvent {
                        message: "latest failure".to_string(),
                        codex_error_info: None,
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnComplete(
                    TurnCompleteEvent {
                        turn_id: "turn-failed".to_string(),
                        last_agent_message: Some("partial".to_string()),
                        completed_at: Some(2),
                        duration_ms: None,
                        time_to_first_token_ms: None,
                    },
                )),
            ],
        );
        assert_eq!(
            failed_thread.lifecycle_status,
            ThreadLifecycleStatus::errored(Some("latest failure".to_string()))
        );

        let mut interrupted_thread = external_root_thread();
        interrupted_thread.model_provider = "mock_provider".to_string();
        interrupted_thread.lifecycle_status =
            ThreadLifecycleStatus::completed(Some("old completion".to_string()));
        apply_persisted_thread_lifecycle_status(
            &mut interrupted_thread,
            &[
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(
                    protocol::protocol::TurnStartedEvent {
                        turn_id: "turn-interrupted".to_string(),
                        started_at: Some(1),
                        model_context_window: None,
                        collaboration_mode_kind: Default::default(),
                    },
                )),
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(
                    TurnAbortedEvent {
                        turn_id: Some("turn-interrupted".to_string()),
                        reason: TurnAbortReason::Interrupted,
                        completed_at: Some(2),
                        duration_ms: None,
                    },
                )),
            ],
        );
        assert_eq!(
            interrupted_thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            }
        );

        let mut shutdown_thread = external_root_thread();
        shutdown_thread.model_provider = "mock_provider".to_string();
        shutdown_thread.lifecycle_status =
            ThreadLifecycleStatus::completed(Some("old completion".to_string()));
        apply_persisted_thread_lifecycle_status(
            &mut shutdown_thread,
            &[RolloutItem::EventMsg(
                protocol::protocol::EventMsg::ExternalTerminalStatus(ExternalTerminalStatusEvent {
                    thread_id: ThreadId::new(),
                    turn_id: "turn-shutdown".to_string(),
                    status: ExternalTerminalStatus::Shutdown,
                    message: None,
                    terminal_at_ms: 2,
                }),
            )],
        );
        assert_eq!(
            shutdown_thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Shutdown,
            }
        );
    }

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
    fn cold_projection_maps_backend_only_statuses_to_completed() {
        let backend_only_statuses = [
            ThreadLifecycleStatus::NotLoaded,
            ThreadLifecycleStatus::Initializing,
        ];

        for status in backend_only_statuses {
            assert_eq!(
                cold_thread_lifecycle_status(&status),
                ThreadLifecycleStatus::completed(None),
                "backend-only status must not escape through product lifecycle"
            );
        }
    }
}

pub(super) enum ThreadReadViewError {
    InvalidRequest(String),
    Internal(String),
}

pub(super) fn thread_read_view_error(err: ThreadReadViewError) -> JSONRPCErrorError {
    match err {
        ThreadReadViewError::InvalidRequest(message) => invalid_request(message),
        ThreadReadViewError::Internal(message) => internal_error(message),
    }
}

pub(super) fn unsupported_thread_store_operation(operation: &'static str) -> JSONRPCErrorError {
    method_not_found(format!("{operation} is not supported yet"))
}

pub(super) fn thread_store_list_error(err: ThreadStoreError) -> JSONRPCErrorError {
    match err {
        ThreadStoreError::InvalidRequest { message } => invalid_request(message),
        ThreadStoreError::Unsupported { operation } => {
            unsupported_thread_store_operation(operation)
        }
        err => internal_error(format!("failed to list threads: {err}")),
    }
}

pub(crate) fn thread_store_resume_read_error(err: ThreadStoreError) -> JSONRPCErrorError {
    match err {
        ThreadStoreError::InvalidRequest { message } => invalid_request(message),
        ThreadStoreError::Unsupported { operation } => {
            unsupported_thread_store_operation(operation)
        }
        ThreadStoreError::ThreadNotFound { thread_id } => {
            invalid_request(format!("no rollout found for thread id {thread_id}"))
        }
        err => internal_error(format!("failed to read thread: {err}")),
    }
}

pub(super) fn core_thread_write_error(operation: &str, err: CodexErr) -> JSONRPCErrorError {
    match err {
        CodexErr::ThreadNotFound(thread_id) => {
            invalid_request(format!("thread not found: {thread_id}"))
        }
        CodexErr::InvalidRequest(message) => invalid_request(message),
        CodexErr::UnsupportedOperation(message) => method_not_found(message),
        err => internal_error(format!("failed to {operation}: {err}")),
    }
}

pub(super) fn thread_store_archive_error(
    operation: &str,
    err: ThreadStoreError,
) -> JSONRPCErrorError {
    match err {
        ThreadStoreError::InvalidRequest { message } => invalid_request(message),
        ThreadStoreError::Unsupported {
            operation: unsupported_operation,
        } => unsupported_thread_store_operation(unsupported_operation),
        err => internal_error(format!("failed to {operation} thread: {err}")),
    }
}

pub(super) fn apply_thread_usage_from_rollout_items(
    thread: &mut Thread,
    rollout_items: &[RolloutItem],
) {
    let (token_usage, context_usage) = latest_thread_usage_from_rollout_items(rollout_items);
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
            context_usage = usage.filter(|usage| usage.total_bytes > 0);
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

    fn token_usage_item(total_tokens: Option<i64>) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            info: total_tokens.map(TokenUsageInfo::full_context_window),
            rate_limits: None,
        }))
    }

    fn context_usage_item(total_bytes: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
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
        thread.agent_path.clone(),
    )
}

pub(crate) fn stored_thread_root_agent_metadata(thread: &StoredThread) -> Option<AgentMetadata> {
    if thread.source.is_non_root_agent() {
        return None;
    }
    let agent_path = thread.agent_path.as_ref().and_then(|path| {
        AgentPath::try_from(path.as_str())
            .map_err(|err| {
                warn!("stored root thread agent_path is invalid and will be ignored: {err}");
            })
            .ok()
    });
    if agent_path.is_none() && thread.agent_role.is_none() {
        return None;
    }
    Some(AgentMetadata {
        agent_path,
        agent_role: thread.agent_role.clone(),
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
    let mut has_metadata = metadata.agent_path.is_some() || metadata.agent_role.is_some();
    if let Some(persisted_metadata) = persisted_metadata {
        if let Some(agent_path) = persisted_metadata.agent_path.as_ref() {
            match AgentPath::try_from(agent_path.as_str()) {
                Ok(agent_path) => {
                    metadata.agent_path = Some(agent_path);
                    has_metadata = true;
                }
                Err(err) => {
                    return Err(invalid_request(format!(
                        "invalid persisted agent_path: {err}"
                    )));
                }
            }
        }
        if let Some(agent_role) = persisted_metadata.agent_role.as_ref() {
            metadata.agent_role = Some(agent_role.clone());
            has_metadata = true;
        }
    }
    let root_thread_mode = persisted_metadata
        .and_then(|metadata| metadata.root_thread_mode)
        .or(thread.root_thread_mode);
    if metadata.agent_path.is_none()
        && matches!(
            root_thread_mode,
            Some(protocol::protocol::RootThreadMode::Chat)
        )
    {
        metadata.agent_path = Some(thread_service_api::chat_root_agent_path(thread.thread_id));
        has_metadata = true;
    }

    Ok(has_metadata.then_some(metadata))
}

pub(crate) fn overlay_live_root_agent_metadata(
    thread: &mut Thread,
    config_snapshot: &ThreadConfigSnapshot,
) {
    if config_snapshot.root_agent_path.is_some() {
        thread
            .agent_path
            .clone_from(&config_snapshot.root_agent_path);
    }
    if config_snapshot.root_agent_role.is_some() {
        thread
            .agent_role
            .clone_from(&config_snapshot.root_agent_role);
    }
}

pub(crate) fn thread_from_stored_thread(
    thread: StoredThread,
    fallback_provider: &str,
    fallback_cwd: &AbsolutePathBuf,
) -> (Thread, Option<thread_store::StoredThreadHistory>) {
    let stored_agent_path = thread.agent_path.clone();
    let stored_agent_role = thread.agent_role.clone();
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
    let projected_agent_path = stored_agent_path
        .or_else(|| source.get_agent_path().map(Into::into))
        .or_else(|| {
            (!source.is_non_root_agent()
                && matches!(
                    thread.root_thread_mode,
                    Some(protocol::protocol::RootThreadMode::Project)
                ))
            .then(|| {
                thread_service_api::project_root_agent_path_from_cwd(cwd.as_path()).to_string()
            })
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
        reasoning_effort: thread.reasoning_effort,
        created_at: thread.created_at.timestamp(),
        updated_at: thread.updated_at.timestamp(),
        lifecycle_status: thread
            .thread_status
            .clone()
            .unwrap_or(ThreadLifecycleStatus::NotLoaded),
        path,
        cwd,
        cli_version: thread.cli_version,
        agent_nickname: source.get_nickname(),
        agent_role: stored_agent_role.or_else(|| source.get_agent_role()),
        agent_path: projected_agent_path,
        source: source.into(),
        thread_source: thread.thread_source.map(Into::into),
        git_info,
        name: thread.name,
        skills: thread.skills.into_iter().map(Into::into).collect(),
        token_usage: None,
        context_usage: None,
        turns: Vec::new(),
        active_subscription_items: None,
        active_command_items: None,
        stats: None,
    };
    if let Some(history) = history.as_ref() {
        apply_thread_usage_from_rollout_items(&mut thread, history.items.as_slice());
        apply_persisted_thread_lifecycle_status(&mut thread, history.items.as_slice());
        apply_thread_stats_from_rollout_items(&mut thread, history.items.as_slice());
    }
    (thread, history)
}

pub(crate) fn apply_stored_agent_metadata_to_loaded_thread(
    loaded_thread: &mut Thread,
    stored_agent_path: Option<String>,
    stored_agent_role: Option<String>,
) {
    if stored_agent_path.is_some() {
        loaded_thread.agent_path = stored_agent_path;
    }
    if stored_agent_role.is_some() {
        loaded_thread.agent_role = stored_agent_role;
    }
}

#[cfg(test)]
mod stored_agent_metadata_tests {
    use super::*;
    use codex_utils_absolute_path::test_support::PathBufExt;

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
            cwd: codex_utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
        }
    }

    #[test]
    fn stored_agent_metadata_preserves_snapshot_path_when_stored_path_is_missing() {
        let mut thread = loaded_thread();
        thread.agent_path = Some("/root/legacy_child".to_string());
        thread.agent_role = Some("default".to_string());

        apply_stored_agent_metadata_to_loaded_thread(
            &mut thread,
            None,
            Some("feature-owner".to_string()),
        );

        assert_eq!(thread.agent_path.as_deref(), Some("/root/legacy_child"));
        assert_eq!(thread.agent_role.as_deref(), Some("feature-owner"));
    }

    #[test]
    fn stored_agent_metadata_overrides_snapshot_path_when_stored_path_exists() {
        let mut thread = loaded_thread();
        thread.agent_path = Some("/root/from_source".to_string());

        apply_stored_agent_metadata_to_loaded_thread(
            &mut thread,
            Some("/root/from_metadata".to_string()),
            None,
        );

        assert_eq!(thread.agent_path.as_deref(), Some("/root/from_metadata"));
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
        reasoning_effort: config_snapshot.reasoning_effort,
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
        agent_path: config_snapshot.root_agent_path.clone().or_else(|| {
            config_snapshot
                .session_source
                .get_agent_path()
                .map(Into::into)
        }),
        source: config_snapshot.session_source.clone().into(),
        thread_source: config_snapshot.thread_source.map(Into::into),
        git_info: None,
        name: None,
        skills: Vec::new(),
        token_usage: None,
        context_usage: None,
        turns: Vec::new(),
        active_subscription_items: None,
        active_command_items: None,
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
