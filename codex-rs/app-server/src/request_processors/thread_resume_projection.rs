use super::context_usage_replay;
use super::thread_processor::build_display_turns_from_rollout_items;
use super::thread_processor::build_display_turns_from_rollout_items_for_thread;
use super::thread_processor::cold_thread_lifecycle_status;
use super::thread_processor::place_compaction_initialization_after_summary;
use super::token_usage_replay;
use super::*;

pub(super) struct RunningThreadResumeProjection {
    pub(super) thread: Thread,
    pub(super) token_usage_thread: Option<Thread>,
}

pub(super) struct RunningThreadResumeStatusFacts {
    pub(super) has_live_in_progress_turn: bool,
}

impl RunningThreadResumeStatusFacts {
    pub(super) fn from_live_state(
        live_agent_status: Option<&AgentStatus>,
        active_turn: Option<&Turn>,
    ) -> Self {
        let has_live_running_status =
            live_agent_status.is_some_and(|status| matches!(status, AgentStatus::Running));
        let has_active_in_progress_turn = active_turn
            .as_ref()
            .is_some_and(|turn| matches!(turn.status, TurnStatus::InProgress));
        Self {
            has_live_in_progress_turn: has_live_running_status || has_active_in_progress_turn,
        }
    }
}

pub(super) fn project_running_thread_resume_content(
    mut thread: Thread,
    history_items: &[RolloutItem],
    active_turn: Option<&Turn>,
    include_turns: bool,
    usage_snapshot: &context_usage_replay::ReplayThreadUsageSnapshot,
) -> Thread {
    apply_thread_usage_overlay(&mut thread, history_items, usage_snapshot);
    if include_turns {
        populate_thread_turns_from_history(&mut thread, history_items, active_turn);
        // Running resume returns the same turn/display projection as
        // `thread/read`: restore the effective initialization context so
        // `effectiveInitContext.id` resolves to a display item here too. The
        // history is already an owned copy, so the legacy upgrade can run on a
        // scratch clone without touching the caller's items.
        let projection =
            super::thread_processor::project_effective_init_context_for_history(
                history_items,
                /*include_turns*/ true,
            );
        super::thread_processor::restore_effective_init_context_for_turns(
            &mut thread,
            &projection.legacy_init_context_facts,
            projection.effective_init_context.as_ref(),
            projection.display_item,
        );
    }
    thread.cache_usage = Some(usage_snapshot.cache_usage.clone());
    thread
}

pub(super) fn finish_running_thread_resume_projection(
    mut thread: Thread,
    include_turns: bool,
    loaded_status: ThreadLifecycleStatus,
    has_live_in_progress_turn: bool,
) -> RunningThreadResumeProjection {
    set_thread_status_and_interrupt_stale_turns(
        &mut thread,
        loaded_status,
        has_live_in_progress_turn,
    );
    let token_usage_thread = include_turns.then(|| thread.clone());
    RunningThreadResumeProjection {
        thread,
        token_usage_thread,
    }
}

fn apply_thread_usage_overlay(
    thread: &mut Thread,
    history_items: &[RolloutItem],
    usage_snapshot: &context_usage_replay::ReplayThreadUsageSnapshot,
) {
    thread.token_usage =
        token_usage_replay::latest_thread_token_usage_from_rollout_items(history_items);
    thread.context_usage =
        context_usage_replay::latest_nonzero_thread_context_usage_from_rollout_items(history_items)
            .map(Into::into);
    if let Some(token_usage) = usage_snapshot.token_usage.clone().map(Into::into) {
        thread.token_usage = Some(token_usage);
    }
    if thread.context_usage.is_none() {
        thread.context_usage = Some(usage_snapshot.context_usage.clone().into());
    }
}

pub(crate) fn populate_thread_turns_from_history(
    thread: &mut Thread,
    items: &[RolloutItem],
    active_turn: Option<&Turn>,
) {
    apply_thread_cache_usage_from_rollout_items(thread, items);
    apply_thread_stats_from_rollout_items(thread, items);
    let mut turns = ThreadId::from_string(&thread.id)
        .ok()
        .map(|thread_id| build_display_turns_from_rollout_items_for_thread(items, thread_id))
        .unwrap_or_else(|| build_display_turns_from_rollout_items(items));
    if let Some(active_turn) = active_turn {
        merge_turn_history_with_active_turn(&mut turns, active_turn.clone());
    }
    prune_turns_to_latest_compaction_boundary(&mut turns);
    place_compaction_initialization_after_summary(&mut turns);
    thread.turns = turns;
}

pub(super) fn merge_turn_history_with_active_turn(turns: &mut Vec<Turn>, active_turn: Turn) {
    let Some(persisted_index) = turns.iter().position(|turn| turn.id == active_turn.id) else {
        turns.push(active_turn);
        return;
    };
    if persisted_index + 1 != turns.len() {
        return;
    }

    let persisted_turn = &mut turns[persisted_index];

    persisted_turn.status = active_turn.status;
    persisted_turn.error = active_turn.error;
    persisted_turn.started_at = active_turn.started_at.or(persisted_turn.started_at);
    persisted_turn.completed_at = active_turn.completed_at;
    persisted_turn.duration_ms = active_turn.duration_ms;
    persisted_turn.items_view = active_turn.items_view;

    let persisted_has_compaction = persisted_turn
        .items
        .iter()
        .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }));
    let active_has_compaction = active_turn
        .items
        .iter()
        .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }));
    if persisted_has_compaction {
        if !active_has_compaction {
            // A live fragment without the committed boundary cannot prove that its
            // items belong to the post-compaction continuation. Keep the durable
            // marker/summary authoritative instead of appending a hydration tail.
            return;
        }
        persisted_turn.items = retain_compaction_display_pairs(&persisted_turn.items).into();
    }

    for active_item in active_turn.items {
        if let Some(existing_item) = persisted_turn
            .items
            .iter_mut()
            .find(|existing_item| existing_item.id() == active_item.id())
        {
            if existing_item == &active_item {
                continue;
            }
            if same_thread_item_kind(existing_item, &active_item)
                && !is_generated_thread_item_id(active_item.id())
            {
                *existing_item = active_item;
            } else if let Some(renamed_item) =
                rename_thread_item_id(active_item, unique_live_item_id(&persisted_turn.items))
            {
                persisted_turn.items.push(renamed_item);
            }
            continue;
        }
        if let Some(existing_index) = persisted_turn.items.iter().position(|existing_item| {
            is_generated_agent_message_duplicate(existing_item, &active_item)
        }) {
            if should_prefer_active_agent_message(
                &persisted_turn.items[existing_index],
                &active_item,
            ) {
                persisted_turn.items[existing_index] = active_item;
            }
            continue;
        }
        if persisted_turn
            .items
            .iter()
            .any(|existing_item| existing_item == &active_item)
        {
            continue;
        }
        persisted_turn.items.push(active_item);
    }
}

fn same_thread_item_kind(left: &ThreadItem, right: &ThreadItem) -> bool {
    std::mem::discriminant(left) == std::mem::discriminant(right)
}

fn unique_live_item_id(existing_items: &[ThreadItem]) -> String {
    let mut suffix = 1;
    loop {
        let candidate = format!("live-item-{suffix}");
        if existing_items
            .iter()
            .all(|existing_item| existing_item.id() != candidate)
        {
            return candidate;
        }
        suffix += 1;
    }
}

fn is_generated_thread_item_id(id: &str) -> bool {
    id.strip_prefix("item-")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit()))
}

fn is_generated_agent_message_duplicate(left: &ThreadItem, right: &ThreadItem) -> bool {
    let (
        ThreadItem::AgentMessage {
            id: left_id,
            text: left_text,
            phase: left_phase,
            memory_citation: left_memory_citation,
            created_at_ms: None,
        },
        ThreadItem::AgentMessage {
            id: right_id,
            text: right_text,
            phase: right_phase,
            memory_citation: right_memory_citation,
            created_at_ms: None,
        },
    ) = (left, right)
    else {
        return false;
    };

    is_generated_thread_item_id(left_id) != is_generated_thread_item_id(right_id)
        && left_text == right_text
        && left_phase == right_phase
        && left_memory_citation == right_memory_citation
}

fn should_prefer_active_agent_message(
    existing_item: &ThreadItem,
    active_item: &ThreadItem,
) -> bool {
    is_generated_thread_item_id(existing_item.id())
        && !is_generated_thread_item_id(active_item.id())
}

fn rename_thread_item_id(item: ThreadItem, next_id: String) -> Option<ThreadItem> {
    let mut value = serde_json::to_value(item).ok()?;
    value.get_mut("id")?.as_str()?;
    value["id"] = serde_json::Value::String(next_id);
    serde_json::from_value(value).ok()
}

pub(super) fn set_thread_status_and_interrupt_stale_turns(
    thread: &mut Thread,
    loaded_status: ThreadLifecycleStatus,
    has_live_in_progress_turn: bool,
) {
    let status = resolve_thread_status(loaded_status, has_live_in_progress_turn);
    let cold_status = matches!(status, ThreadLifecycleStatus::NotLoaded)
        .then(|| cold_thread_lifecycle_status(&thread.lifecycle_status));
    let preserve_completed_from_stale_active = !has_live_in_progress_turn
        && matches!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Final {
                result: app_server_protocol::ThreadLifecycleFinalStatus::Completed { .. },
            }
        )
        && matches!(status, ThreadLifecycleStatus::Active { .. });
    let effective_status = if let Some(cold_status) = cold_status {
        cold_status
    } else if preserve_completed_from_stale_active {
        thread.lifecycle_status.clone()
    } else {
        status
    };

    if !matches!(effective_status, ThreadLifecycleStatus::Active { .. }) {
        for turn in &mut thread.turns {
            if matches!(turn.status, TurnStatus::InProgress) {
                turn.status = TurnStatus::Interrupted;
            }
        }
    }
    thread.lifecycle_status = effective_status;
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::ThreadLifecycleActiveFlag;
    use app_server_protocol::ThreadLifecycleWaitReason;
    use protocol::protocol::AgentStatus;

    fn turn_with_status(status: TurnStatus) -> Turn {
        Turn {
            id: "turn-1".to_string(),
            items: Vec::new().into(),
            items_view: TurnItemsView::Full,
            error: None,
            status,
            started_at: Some(1),
            completed_at: None,
            duration_ms: None,
        }
    }

    fn thread_with_in_progress_turn() -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            path: None,
            cwd: AbsolutePathBuf::try_from(std::path::PathBuf::from("/tmp")).expect("absolute cwd"),
            cli_version: "0.0.0".to_string(),
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            source: protocol::protocol::SessionSource::Cli.into(),
            thread_source: Some(app_server_protocol::ThreadSource::User),
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: vec![turn_with_status(TurnStatus::InProgress)],
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    #[test]
    fn running_resume_status_facts_track_live_agent_or_active_turn() {
        assert!(
            RunningThreadResumeStatusFacts::from_live_state(Some(&AgentStatus::Running), None)
                .has_live_in_progress_turn
        );
        assert!(
            RunningThreadResumeStatusFacts::from_live_state(
                Some(&AgentStatus::Completed(None)),
                Some(&turn_with_status(TurnStatus::InProgress)),
            )
            .has_live_in_progress_turn
        );
        assert!(
            !RunningThreadResumeStatusFacts::from_live_state(
                Some(&AgentStatus::Completed(None)),
                Some(&turn_with_status(TurnStatus::Completed)),
            )
            .has_live_in_progress_turn
        );
    }

    #[test]
    fn running_resume_projection_keeps_live_in_progress_turn_active() {
        let projection = finish_running_thread_resume_projection(
            thread_with_in_progress_turn(),
            /*include_turns*/ true,
            ThreadLifecycleStatus::completed(None),
            RunningThreadResumeStatusFacts::from_live_state(Some(&AgentStatus::Running), None)
                .has_live_in_progress_turn,
        );

        assert!(matches!(
            projection.thread.turns[0].status,
            TurnStatus::InProgress
        ));
        assert!(projection.token_usage_thread.is_some());
    }

    #[test]
    fn running_resume_projection_interrupts_stale_in_progress_turn() {
        let projection = finish_running_thread_resume_projection(
            thread_with_in_progress_turn(),
            /*include_turns*/ true,
            ThreadLifecycleStatus::completed(None),
            RunningThreadResumeStatusFacts::from_live_state(
                Some(&AgentStatus::Completed(None)),
                None,
            )
            .has_live_in_progress_turn,
        );

        assert_eq!(projection.thread.turns[0].status, TurnStatus::Interrupted);
    }

    #[test]
    fn stale_active_overlay_does_not_reopen_completed_thread_without_live_turn() {
        let mut thread = thread_with_in_progress_turn();
        thread.lifecycle_status = ThreadLifecycleStatus::completed(Some("done".to_string()));

        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            /*has_live_in_progress_turn*/ false,
        );

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(thread.turns[0].status, TurnStatus::Interrupted);
    }

    #[test]
    fn cold_overlay_preserves_persisted_waiting_status() {
        let mut thread = thread_with_in_progress_turn();
        thread.lifecycle_status = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };

        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::NotLoaded,
            /*has_live_in_progress_turn*/ false,
        );

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            }
        );
        assert_eq!(thread.turns[0].status, TurnStatus::Interrupted);
    }

    #[test]
    fn cold_overlay_projects_legacy_not_loaded_as_completed() {
        let mut thread = thread_with_in_progress_turn();
        thread.lifecycle_status = ThreadLifecycleStatus::NotLoaded;

        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::NotLoaded,
            /*has_live_in_progress_turn*/ false,
        );

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::completed(None)
        );
        assert_eq!(thread.turns[0].status, TurnStatus::Interrupted);
    }

    #[test]
    fn live_in_progress_turn_can_reopen_completed_thread_as_active() {
        let mut thread = thread_with_in_progress_turn();
        thread.lifecycle_status = ThreadLifecycleStatus::completed(Some("done".to_string()));

        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            /*has_live_in_progress_turn*/ true,
        );

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            }
        );
        assert_eq!(thread.turns[0].status, TurnStatus::InProgress);
    }

    /// A running resume must restore the effective initialization context into
    /// the display turns, exactly like the live/cold `thread/read` projection:
    /// the effective id otherwise resolves to no item and the Init Context
    /// inspector shows "context unavailable".
    #[test]
    fn running_resume_projection_restores_effective_init_context_item() {
        let context_id = "ctx-running-resume";
        let turn_context = RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some("turn-1".to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: Vec::new(),
                contextual_user_sections: Vec::new(),
                prepared_display_item: Some(protocol::items::InjectedContextItem {
                    id: context_id.to_string(),
                    kind: Some(protocol::items::InjectedContextKind::Initialization),
                    injection_reason: Some("initialization".to_string()),
                    title: "Initialization Context".to_string(),
                    preview: String::new(),
                    sections: vec![protocol::items::InjectedContextSection {
                        id: Some(format!("{context_id}:0")),
                        kind: "other".to_string(),
                        channel: Some("developer".to_string()),
                        placement: Some("initialContext".to_string()),
                        order: Some(0),
                        label: "Section 0".to_string(),
                        text: "body".to_string(),
                        structured: None,
                    }],
                }),
                assembly: Some(protocol::protocol::InjectedContextEnvelope {
                    id: context_id.to_string(),
                    injection_reason: Some("initialization".to_string()),
                    sections: Vec::new(),
                }),
            }),
            final_output_json_schema: None,
            truncation_policy: None,
        });
        let turn_started = RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            },
        ));
        let history = vec![turn_started, turn_context];
        let usage_snapshot = context_usage_replay::ReplayThreadUsageSnapshot {
            cache_usage: protocol::protocol::CacheUsageSnapshot {
                epoch_id: "epoch".to_string(),
                reported_requests: "0".to_string(),
                ended_requests: Some("0".to_string()),
                result: protocol::protocol::CacheUsageResult::Empty,
                reported_usage: None,
                generation: None,
            },
            token_usage: None,
            context_usage: context_usage_replay::empty_thread_context_usage(),
        };

        let thread = project_running_thread_resume_content(
            thread_with_in_progress_turn(),
            &history,
            /*active_turn*/ None,
            /*include_turns*/ true,
            &usage_snapshot,
        );

        let injected = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext { id, sections, .. } if id == context_id => {
                    Some(sections.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            injected.len(),
            1,
            "the effective init context must be restored exactly once"
        );
        assert_eq!(injected[0].len(), 1);
        assert_eq!(injected[0][0].text, "body");

        // `include_turns == false` is the metadata-only path: no turns, no
        // restore work.
        let metadata_only = project_running_thread_resume_content(
            thread_with_in_progress_turn(),
            &history,
            /*active_turn*/ None,
            /*include_turns*/ false,
            &usage_snapshot,
        );
        assert_eq!(metadata_only.turns.len(), 1);
        assert!(metadata_only.turns[0].items.iter().all(|item| !matches!(
            item,
            ThreadItem::InjectedContext { .. }
        )));
    }
}
