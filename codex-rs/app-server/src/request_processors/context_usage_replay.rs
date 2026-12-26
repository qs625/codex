use std::sync::Arc;

use app_server_protocol::ServerNotification;
use app_server_protocol::Thread;
use app_server_protocol::ThreadContextUsageUpdatedNotification;
use app_server_protocol::ThreadTokenUsage;
use app_server_protocol::Turn;
use app_server_protocol::TurnStatus;
use protocol::ThreadId;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::ThreadContextUsage;
use protocol::protocol::ThreadContextUsageCategoryBreakdown;
use protocol::protocol::ThreadContextUsageLoadedSkills;
use protocol::protocol::ThreadContextUsageToolBreakdown;
use protocol::protocol::TokenUsageInfo;
use thread_history::ThreadHistoryBuilder;
use thread_service_api::LiveThreadContextUsageMode;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::LiveThreadUsageSnapshot;

use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::OutgoingMessageSender;

#[derive(Clone, Debug)]
pub(super) struct ReplayThreadUsageSnapshot {
    pub(super) cache_usage: protocol::protocol::CacheUsageSnapshot,
    pub(super) token_usage: Option<TokenUsageInfo>,
    pub(super) context_usage: ThreadContextUsage,
}

pub(crate) async fn best_effort_live_usage_snapshot(
    runtime: &dyn LiveThreadUsageRuntime,
    thread_id: ThreadId,
    context_usage_mode: LiveThreadContextUsageMode,
) -> LiveThreadUsageSnapshot {
    match runtime
        .thread_usage_snapshot(thread_id, context_usage_mode)
        .await
    {
        Ok(snapshot) => snapshot,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "failed to read live usage snapshot for replay: {err}"
            );
            LiveThreadUsageSnapshot::default()
        }
    }
}

pub(super) async fn usage_snapshot_for_rollout(
    runtime: &dyn LiveThreadUsageRuntime,
    thread_id: ThreadId,
    rollout_items: &[RolloutItem],
    missing_context_usage_mode: LiveThreadContextUsageMode,
) -> ReplayThreadUsageSnapshot {
    let persisted_context_usage =
        latest_nonzero_thread_context_usage_from_rollout_items(rollout_items);
    let live_snapshot = best_effort_live_usage_snapshot(
        runtime,
        thread_id,
        if persisted_context_usage.is_some() {
            LiveThreadContextUsageMode::IncludeIfTokenUsagePresent
        } else {
            missing_context_usage_mode
        },
    )
    .await;
    let current_budget = live_snapshot.context_usage.as_ref().map(|usage| {
        (
            usage.budget_tokens,
            usage.budget_context_window,
            usage.budget_used_percent,
            usage.compact_trigger_tokens,
        )
    });
    let mut context_usage = persisted_context_usage.unwrap_or_else(|| {
        let live_usage = live_snapshot
            .context_usage
            .unwrap_or_else(empty_thread_context_usage);
        if live_usage.total_bytes > 0 {
            live_usage
        } else {
            legacy_thread_context_usage_from_rollout_items(rollout_items).unwrap_or(live_usage)
        }
    });
    // Composition is durable; the compact budget depends on the current session's
    // coverage and provider projection and must never be restored from rollout.
    let (tokens, window, percent, compact_trigger) =
        current_budget.unwrap_or((None, None, None, None));
    context_usage.budget_tokens = tokens;
    context_usage.budget_context_window = window;
    context_usage.budget_used_percent = percent;
    context_usage.compact_trigger_tokens = compact_trigger;
    ReplayThreadUsageSnapshot {
        cache_usage: live_snapshot.cache_usage.unwrap_or_else(|| {
            thread_service::cache_usage_from_rollout(&thread_id.to_string(), rollout_items)
        }),
        token_usage: live_snapshot.token_usage,
        context_usage,
    }
}

pub(super) async fn send_thread_context_usage_update_to_connection(
    outgoing: &Arc<OutgoingMessageSender>,
    connection_id: ConnectionId,
    thread_id: ThreadId,
    thread: &Thread,
    usage_snapshot: &ReplayThreadUsageSnapshot,
    rollout_items: &[RolloutItem],
) {
    send_thread_cache_usage_update_to_connection(
        outgoing,
        connection_id,
        thread_id,
        thread,
        &usage_snapshot.cache_usage,
    ).await;
    let Some(token_usage) = usage_snapshot
        .token_usage
        .clone()
        .map(ThreadTokenUsage::from)
    else {
        return;
    };
    let notification = ThreadContextUsageUpdatedNotification {
        thread_id: thread_id.to_string(),
        turn_id: latest_context_usage_turn_id_from_rollout_items(
            rollout_items,
            thread.turns.as_slice(),
        )
        .unwrap_or_else(|| latest_completed_or_last_turn_id(thread)),
        token_usage,
        context_usage: usage_snapshot.context_usage.clone().into(),
    };
    outgoing
        .send_server_notification_to_connections(
            &[connection_id],
            ServerNotification::ThreadContextUsageUpdated(notification),
        )
        .await;
}

pub(super) async fn send_thread_cache_usage_update_to_connection(
    outgoing: &Arc<OutgoingMessageSender>,
    connection_id: ConnectionId,
    thread_id: ThreadId,
    thread: &Thread,
    cache_usage: &protocol::protocol::CacheUsageSnapshot,
) {
    outgoing
        .send_server_notification_to_connections(
            &[connection_id],
            ServerNotification::ThreadCacheUsageUpdated(
                app_server_protocol::ThreadCacheUsageUpdatedNotification {
                    thread_id: thread_id.to_string(),
                    turn_id: latest_completed_or_last_turn_id(thread),
                    cache_usage: cache_usage.clone(),
                },
            ),
        )
        .await;
}

pub(super) fn latest_usage_turn_id_from_rollout_items(
    rollout_items: &[RolloutItem],
    turns: &[Turn],
    is_usage_event: impl Fn(&EventMsg) -> bool,
) -> Option<String> {
    let mut builder = ThreadHistoryBuilder::new();
    let mut turn_owner = None;

    for item in rollout_items {
        if matches!(item, RolloutItem::EventMsg(event) if is_usage_event(event)) {
            turn_owner = builder
                .active_turn_identity()
                .map(|(id, position)| UsageTurnOwner {
                    id: id.to_owned(),
                    position: Some(position),
                });
        }
        builder.handle_rollout_item(item);
    }

    let owner = turn_owner?;
    if turns.iter().any(|turn| turn.id == owner.id) {
        Some(owner.id)
    } else {
        owner
            .position
            .and_then(|position| turns.get(position))
            .map(|turn| turn.id.clone())
    }
}

pub(super) fn latest_completed_or_last_turn_id(thread: &Thread) -> String {
    thread
        .turns
        .iter()
        .rev()
        .find(|turn| matches!(turn.status, TurnStatus::Completed | TurnStatus::Failed))
        .or_else(|| thread.turns.last())
        .map(|turn| turn.id.clone())
        .unwrap_or_default()
}

pub(super) fn empty_thread_context_usage() -> ThreadContextUsage {
    ThreadContextUsage {
        budget_tokens: None,
        budget_context_window: None,
        compact_trigger_tokens: None,
        reasoning_bytes_known: None,
        tools_metadata_source: None,
        total_bytes: 0,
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
    }
}

struct UsageTurnOwner {
    id: String,
    position: Option<usize>,
}

pub(super) fn latest_context_usage_turn_id_from_rollout_items(
    rollout_items: &[RolloutItem],
    turns: &[Turn],
) -> Option<String> {
    latest_usage_turn_id_from_rollout_items(rollout_items, turns, |event| {
        matches!(event, EventMsg::ThreadContextUsageUpdated(_))
    })
}

pub(super) fn latest_thread_context_usage_from_rollout_items(
    rollout_items: &[RolloutItem],
) -> Option<ThreadContextUsage> {
    rollout_items
        .iter()
        .rev()
        .find_map(thread_context_usage_from_rollout_item)?
}

pub(super) fn thread_context_usage_from_rollout_item(
    item: &RolloutItem,
) -> Option<Option<ThreadContextUsage>> {
    match item {
        RolloutItem::Compacted(_)
        | RolloutItem::EventMsg(EventMsg::ThreadRolledBack(_)) => Some(None),
        RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(event)) => {
            Some(event.usage.tools_metadata_source.map(|_| event.usage.clone()))
        }
        RolloutItem::ResponseItem(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::SessionMeta(_)
        | RolloutItem::EventMsg(_) => None,
    }
}

pub(super) fn latest_nonzero_thread_context_usage_from_rollout_items(
    rollout_items: &[RolloutItem],
) -> Option<ThreadContextUsage> {
    latest_thread_context_usage_from_rollout_items(rollout_items)
        .filter(|usage| usage.total_bytes > 0 || usage.tools_metadata_source.is_some())
}

pub(super) fn legacy_thread_context_usage_from_rollout_items(
    rollout_items: &[RolloutItem],
) -> Option<ThreadContextUsage> {
    let recomputed = thread_service::context_usage_from_rollout(rollout_items);
    let has_model_history = rollout_items.iter().any(|item| matches!(
        item,
        RolloutItem::ResponseItem(_) | RolloutItem::Compacted(_)
            | RolloutItem::EventMsg(EventMsg::ThreadRolledBack(_))
    ));
    if has_model_history || recomputed.tools_metadata_source.is_some() {
        return Some(recomputed);
    }
    let mut categories = ThreadContextUsageCategoryBreakdown {
        compact: 0,
        skills_metadata: 0,
        concrete_skills: 0,
        tools_metadata: 0,
        tool_calls: 0,
        user_messages: 0,
        llm_messages: 0,
        reasoning: 0,
    };
    let mut token_info = None;

    for item in rollout_items {
        let RolloutItem::EventMsg(event) = item else {
            continue;
        };
        match event {
            EventMsg::UserMessage(event) => {
                categories.user_messages = categories
                    .user_messages
                    .saturating_add(estimated_text_bytes(event.message.as_str()));
                categories.skills_metadata = categories
                    .skills_metadata
                    .saturating_add(i64::try_from(event.skills.len()).unwrap_or(i64::MAX) * 36);
                categories.concrete_skills = categories
                    .concrete_skills
                    .saturating_add(i64::try_from(event.skills.len()).unwrap_or(i64::MAX) * 120);
            }
            EventMsg::AgentMessage(event) => {
                categories.llm_messages = categories
                    .llm_messages
                    .saturating_add(estimated_text_bytes(event.message.as_str()));
            }
            EventMsg::AgentReasoning(event) => {
                categories.reasoning = categories
                    .reasoning
                    .saturating_add(estimated_text_bytes(event.text.as_str()));
            }
            EventMsg::AgentReasoningRawContent(event) => {
                categories.reasoning = categories
                    .reasoning
                    .saturating_add(estimated_text_bytes(event.text.as_str()));
            }
            EventMsg::TokenCount(event) => {
                token_info = event.info.clone();
            }
            _ => {}
        }
    }

    let total_bytes = [
        categories.compact,
        categories.skills_metadata,
        categories.concrete_skills,
        categories.tools_metadata,
        categories.tool_calls,
        categories.user_messages,
        categories.llm_messages,
        categories.reasoning,
    ]
    .into_iter()
    .fold(0i64, i64::saturating_add);
    if total_bytes <= 0 {
        return None;
    }

    Some(ThreadContextUsage {
        budget_tokens: None,
        budget_context_window: None,
        compact_trigger_tokens: None,
        reasoning_bytes_known: None,
        tools_metadata_source: None,
        total_bytes,
        budget_used_percent: context_budget_percent(token_info.as_ref()),
        categories,
        loaded_skills: ThreadContextUsageLoadedSkills {
            loaded_count: 0,
            total_count: None,
            skills: Vec::new(),
        },
        tool_breakdown: ThreadContextUsageToolBreakdown::default(),
    })
}

fn estimated_text_bytes(text: &str) -> i64 {
    i64::try_from(text.trim().len()).unwrap_or(i64::MAX)
}

fn context_budget_percent(token_info: Option<&TokenUsageInfo>) -> Option<i64> {
    token_info.and_then(|info| {
        info.model_context_window.and_then(|window| {
            if window <= 0 {
                None
            } else {
                Some(
                    info.last_token_usage
                        .total_tokens
                        .saturating_mul(100)
                        .saturating_div(window)
                        .clamp(0, 100),
                )
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::latest_context_usage_turn_id_from_rollout_items;
    use super::latest_nonzero_thread_context_usage_from_rollout_items;
    use super::latest_thread_context_usage_from_rollout_items;
    use super::usage_snapshot_for_rollout;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use protocol::error::ProtocolErr;
    use protocol::error::ProtocolResult;
    use protocol::protocol::AgentMessageEvent;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::EventMsg;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::ThreadContextUsage;
    use protocol::protocol::ThreadContextUsageCategoryBreakdown;
    use protocol::protocol::ThreadContextUsageLoadedSkills;
    use protocol::protocol::ThreadContextUsageToolBreakdown;
    use protocol::protocol::ThreadContextUsageUpdatedEvent;
    use protocol::protocol::UserMessageEvent;
    use std::sync::Mutex;
    use thread_history::build_turns_from_rollout_items;
    use thread_service_api::LiveThreadContextUsageMode;
    use thread_service_api::LiveThreadUsageRuntime;
    use thread_service_api::LiveThreadUsageSnapshot;
    use thread_service_api::ThreadServiceFuture;

    #[derive(Default)]
    struct FakeLiveThreadUsageRuntime {
        context_usage_modes: Mutex<Vec<LiveThreadContextUsageMode>>,
        thread_ids: Mutex<Vec<ThreadId>>,
        fail_reads: bool,
        snapshot: Option<LiveThreadUsageSnapshot>,
    }

    impl LiveThreadUsageRuntime for FakeLiveThreadUsageRuntime {
        fn thread_usage_snapshot<'a>(
            &'a self,
            thread_id: ThreadId,
            context_usage_mode: LiveThreadContextUsageMode,
        ) -> ThreadServiceFuture<'a, ProtocolResult<LiveThreadUsageSnapshot>> {
            self.thread_ids
                .lock()
                .expect("thread id requests")
                .push(thread_id);
            self.context_usage_modes
                .lock()
                .expect("request counter")
                .push(context_usage_mode);
            Box::pin(async move {
                if self.fail_reads {
                    Err(ProtocolErr::InternalServerError)
                } else {
                    Ok(self.snapshot.clone().unwrap_or_default())
                }
            })
        }
    }

    #[tokio::test]
    async fn rollout_composition_requests_current_live_budget() {
        let runtime = FakeLiveThreadUsageRuntime::default();
        let thread_id = ThreadId::new();

        usage_snapshot_for_rollout(
            &runtime,
            thread_id,
            context_usage_history().as_slice(),
            LiveThreadContextUsageMode::Include,
        )
        .await;

        assert_eq!(
            *runtime.context_usage_modes.lock().expect("request counter"),
            vec![LiveThreadContextUsageMode::IncludeIfTokenUsagePresent]
        );
        assert_eq!(
            *runtime.thread_ids.lock().expect("thread id requests"),
            vec![thread_id]
        );
    }

    #[tokio::test]
    async fn replay_replaces_persisted_excluded_reasoning_budget_with_live_unknown_budget() {
        let mut items = context_usage_history();
        for item in &mut items {
            if let RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(event)) = item {
                event.usage.budget_tokens = Some(450_000);
                event.usage.budget_context_window = Some(500_000);
                event.usage.budget_used_percent = Some(94);
                event.usage.compact_trigger_tokens = Some(1_000);
            }
        }
        for live_available in [false, true] {
            let mut live_usage = super::empty_thread_context_usage();
            live_usage.budget_tokens = Some(242_375);
            live_usage.budget_context_window = Some(500_000);
            live_usage.budget_used_percent = Some(48);
            live_usage.compact_trigger_tokens = Some(450_000);
            let runtime = FakeLiveThreadUsageRuntime {
                fail_reads: !live_available,
                snapshot: Some(LiveThreadUsageSnapshot {
                    context_usage: Some(live_usage),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let snapshot = usage_snapshot_for_rollout(
                &runtime, ThreadId::new(), &items, LiveThreadContextUsageMode::Include,
            ).await;
            assert_eq!(snapshot.context_usage.total_bytes, 123);
            assert_eq!(snapshot.context_usage.budget_tokens, live_available.then_some(242_375));
            assert_eq!(snapshot.context_usage.budget_context_window, live_available.then_some(500_000));
            assert_eq!(snapshot.context_usage.budget_used_percent, live_available.then_some(48));
            assert_eq!(snapshot.context_usage.compact_trigger_tokens, live_available.then_some(450_000));
        }
    }

    #[tokio::test]
    async fn missing_or_compacted_context_snapshot_requests_one_live_build() {
        let runtime = FakeLiveThreadUsageRuntime::default();
        let mut rollout_items = context_usage_history();
        rollout_items.push(RolloutItem::Compacted(CompactedItem {
            message: "compact summary".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }));

        usage_snapshot_for_rollout(
            &runtime,
            ThreadId::new(),
            rollout_items.as_slice(),
            LiveThreadContextUsageMode::Include,
        )
        .await;

        assert_eq!(
            *runtime.context_usage_modes.lock().expect("request counter"),
            vec![LiveThreadContextUsageMode::Include]
        );
    }

    #[tokio::test]
    async fn missing_context_preserves_token_gated_build_mode() {
        let runtime = FakeLiveThreadUsageRuntime::default();

        usage_snapshot_for_rollout(
            &runtime,
            ThreadId::new(),
            &[],
            LiveThreadContextUsageMode::IncludeIfTokenUsagePresent,
        )
        .await;

        assert_eq!(
            *runtime.context_usage_modes.lock().expect("request counter"),
            vec![LiveThreadContextUsageMode::IncludeIfTokenUsagePresent]
        );
    }

    #[tokio::test]
    async fn live_usage_read_failure_falls_back_to_empty_snapshot() {
        let runtime = FakeLiveThreadUsageRuntime {
            fail_reads: true,
            ..Default::default()
        };

        let snapshot = usage_snapshot_for_rollout(
            &runtime,
            ThreadId::new(),
            &[],
            LiveThreadContextUsageMode::Include,
        )
        .await;

        assert_eq!(snapshot.token_usage, None);
        assert_eq!(snapshot.context_usage.total_bytes, 0);
    }

    #[test]
    fn replay_extracts_latest_context_usage() {
        let rollout_items = context_usage_history();

        let usage = latest_thread_context_usage_from_rollout_items(rollout_items.as_slice())
            .expect("usage");

        assert_eq!(usage.total_bytes, 123);
        assert_eq!(usage.budget_used_percent, Some(64));
    }

    #[test]
    fn empty_reconstructed_history_does_not_resurrect_rolled_back_event_text() {
        use protocol::models::{ContentItem, ResponseItem};
        let mut items = context_usage_history();
        items.push(RolloutItem::ResponseItem(ResponseItem::Message {
            id: None, role: "user".into(),
            content: vec![ContentItem::InputText { text: "discarded".into() }], phase: None,
        }));
        items.push(RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
            protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
        )));
        let usage = super::legacy_thread_context_usage_from_rollout_items(&items).unwrap();
        assert_eq!(usage.total_bytes, 0);
        assert_eq!(usage.tools_metadata_source, None);
        assert_eq!(super::latest_thread_context_usage_from_rollout_items(&items), None);
    }

    #[test]
    fn known_empty_definitions_survive_replay_even_with_empty_history() {
        let mut usage = super::empty_thread_context_usage();
        usage.tools_metadata_source = Some(protocol::protocol::ToolsMetadataSource::RegisteredTools);
        let items = [RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent { usage: usage.clone() },
        ))];
        assert_eq!(super::latest_nonzero_thread_context_usage_from_rollout_items(&items), Some(usage.clone()));
        // Replay recomputes usage from the rollout, and `8f61415b15` makes
        // `reasoning_bytes_known` a tri-state derived from whether reasoning can
        // be replayed: an empty history yields `Some(false)`, not `None`. The
        // persisted event itself keeps the `None` it was stored with.
        let recomputed = super::legacy_thread_context_usage_from_rollout_items(&items)
            .expect("legacy replay should recompute usage");
        assert_eq!(
            recomputed.tools_metadata_source,
            usage.tools_metadata_source
        );
        assert_eq!(recomputed.reasoning_bytes_known, Some(false));
    }

    #[test]
    fn replay_ignores_context_usage_before_latest_compact() {
        let mut rollout_items = context_usage_history();
        rollout_items.push(RolloutItem::Compacted(CompactedItem {
            message: "compact summary".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }));

        assert_eq!(
            latest_thread_context_usage_from_rollout_items(rollout_items.as_slice()),
            None
        );
        assert_eq!(
            latest_nonzero_thread_context_usage_from_rollout_items(rollout_items.as_slice()),
            None
        );
    }

    #[test]
    fn replay_uses_context_usage_after_latest_compact() {
        let mut rollout_items = context_usage_history();
        rollout_items.push(RolloutItem::Compacted(CompactedItem {
            message: "compact summary".to_string(),
            replacement_history: Some(Vec::new()),
            visible_replacement_history_len: None,
        }));
        rollout_items.push(context_usage_event(456));

        let usage = latest_thread_context_usage_from_rollout_items(rollout_items.as_slice())
            .expect("post-compact usage");

        assert_eq!(usage.total_bytes, 456);
    }

    #[test]
    fn replay_attribution_uses_loaded_history() {
        let rollout_items = context_usage_history();
        let turns = build_turns_from_rollout_items(rollout_items.as_slice());

        assert_eq!(
            latest_context_usage_turn_id_from_rollout_items(
                rollout_items.as_slice(),
                turns.as_slice()
            ),
            Some(turns[0].id.clone())
        );
    }

    #[test]
    fn replay_attribution_uses_latest_marker_before_following_mutation() {
        let large_payload = "large payload".repeat(10_000);
        let mut rollout_items = context_usage_history();
        rollout_items.push(RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: large_payload,
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )));
        rollout_items.push(context_usage_event(456));
        rollout_items.push(RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: "following turn".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )));
        let mut turns = build_turns_from_rollout_items(rollout_items.as_slice());
        let expected_turn_id = turns[1].id.clone();
        turns[1].id = "rebuilt-latest-turn".to_string();

        assert_eq!(
            latest_context_usage_turn_id_from_rollout_items(
                rollout_items.as_slice(),
                turns.as_slice()
            ),
            Some("rebuilt-latest-turn".to_string())
        );
        assert_ne!(expected_turn_id, turns[1].id);
    }

    #[test]
    fn replay_attribution_without_usage_marker_returns_none() {
        let rollout_items = vec![RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: "no usage marker".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))];
        let turns = build_turns_from_rollout_items(rollout_items.as_slice());

        assert_eq!(
            latest_context_usage_turn_id_from_rollout_items(
                rollout_items.as_slice(),
                turns.as_slice()
            ),
            None
        );
    }

    fn context_usage_history() -> Vec<RolloutItem> {
        vec![
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "first turn".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
            RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
                message: "first answer".to_string(),
                phase: None,
                memory_citation: None,
            })),
            RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
                ThreadContextUsageUpdatedEvent {
                    usage: ThreadContextUsage {
                        budget_tokens: None,
                        budget_context_window: None,
                        compact_trigger_tokens: None,
                        reasoning_bytes_known: None,
                        tools_metadata_source: Some(protocol::protocol::ToolsMetadataSource::RegisteredTools),
                        total_bytes: 123,
                        budget_used_percent: Some(64),
                        categories: ThreadContextUsageCategoryBreakdown {
                            compact: 10,
                            skills_metadata: 11,
                            concrete_skills: 12,
                            tools_metadata: 13,
                            tool_calls: 14,
                            user_messages: 15,
                            llm_messages: 16,
                            reasoning: 17,
                        },
                        loaded_skills: ThreadContextUsageLoadedSkills {
                            loaded_count: 0,
                            total_count: Some(0),
                            skills: Vec::new(),
                        },
                        tool_breakdown: ThreadContextUsageToolBreakdown::default(),
                    },
                },
            )),
        ]
    }

    fn context_usage_event(total_bytes: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
                    budget_tokens: None,
                    budget_context_window: None,
                    compact_trigger_tokens: None,
                    reasoning_bytes_known: None,
                    tools_metadata_source: Some(protocol::protocol::ToolsMetadataSource::RegisteredTools),
                    total_bytes,
                    budget_used_percent: Some(64),
                    categories: ThreadContextUsageCategoryBreakdown {
                        compact: 10,
                        skills_metadata: 11,
                        concrete_skills: 12,
                        tools_metadata: 13,
                        tool_calls: 14,
                        user_messages: 15,
                        llm_messages: 16,
                        reasoning: 17,
                    },
                    loaded_skills: ThreadContextUsageLoadedSkills {
                        loaded_count: 0,
                        total_count: Some(0),
                        skills: Vec::new(),
                    },
                    tool_breakdown: ThreadContextUsageToolBreakdown::default(),
                },
            },
        ))
    }
}
