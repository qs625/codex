use app_server_protocol::ProjectedEventItem;
use app_server_protocol::ThreadItem;
use app_server_protocol::Turn;
use app_server_protocol::project_event_msg_item;
use protocol::models::ResponseItem;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecCommandSource;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionMetaLine;
use std::collections::HashMap;
use std::collections::HashSet;

mod basic_events;
mod collab;
mod compat_items;
mod lifecycle;
mod pending_turn;
mod support;
#[cfg(test)]
mod tests;
mod tool_events;
mod turn_helpers;

use pending_turn::PendingTurn;
use pending_turn::upsert_turn_item;
use support::PendingAgentMessageResponse;

struct PendingCheckpointCompaction {
    rollout_index: usize,
    turn_id: Option<String>,
}

pub use compat_items::build_item_from_guardian_event;

#[cfg(test)]
use app_server_protocol::CommandAction;
#[cfg(test)]
use app_server_protocol::DynamicToolCallOutputContentItem;
#[cfg(test)]
use app_server_protocol::FileUpdateChange;
#[cfg(test)]
use app_server_protocol::PatchApplyStatus;
#[cfg(test)]
use app_server_protocol::PatchChangeKind;
#[cfg(test)]
use app_server_protocol::TurnError;
#[cfg(test)]
use app_server_protocol::TurnItemsView;
#[cfg(test)]
use protocol::config_types::ModeKind;
#[cfg(test)]
use protocol::protocol::ExecCommandStatus as CoreExecCommandStatus;
#[cfg(test)]
use protocol::protocol::PatchApplyStatus as CorePatchApplyStatus;

/// Convert persisted [`RolloutItem`] entries into a sequence of [`Turn`] values.
///
/// When available, this uses `TurnContext.turn_id` as the canonical turn id so
/// resumed/rebuilt thread history preserves the original turn identifiers.
pub fn build_turns_from_rollout_items(items: &[RolloutItem]) -> Vec<Turn> {
    let mut builder = ThreadHistoryBuilder::new();
    for item in items {
        builder.handle_rollout_item(item);
    }
    builder.finish()
}

pub struct ThreadHistoryBuilder {
    turns: Vec<Turn>,
    current_turn: Option<PendingTurn>,
    next_item_index: i64,
    current_rollout_index: usize,
    next_rollout_index: usize,
    pending_agent_message_responses: Vec<PendingAgentMessageResponse>,
    legacy_user_message_item_ids: HashSet<String>,
    pending_typed_user_legacy_alias_turn_id: Option<String>,
    latest_compaction_index: Option<usize>,
    pending_checkpoint_compaction: Option<PendingCheckpointCompaction>,
    pending_compact_summary_echo: Option<ResponseItem>,
    schedule_activities: HashMap<String, ScheduleSubscriptionActivity>,
    command_activities: HashMap<String, CommandExecutionActivity>,
    rolled_back_turn_ids: HashSet<String>,
    committed_compaction_boundary: Option<CommittedCompactionBoundary>,
    pending_context_compaction: Option<(String, String)>,
}

struct CommittedCompactionBoundary {
    turn_id: String,
    compaction_id: String,
    tombstoned_item_ids: HashSet<String>,
}

impl Default for ThreadHistoryBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ThreadHistoryBuilder {
    pub fn new() -> Self {
        Self {
            turns: Vec::new(),
            current_turn: None,
            next_item_index: 1,
            current_rollout_index: 0,
            next_rollout_index: 0,
            pending_agent_message_responses: Vec::new(),
            legacy_user_message_item_ids: HashSet::new(),
            pending_typed_user_legacy_alias_turn_id: None,
            latest_compaction_index: None,
            pending_checkpoint_compaction: None,
            pending_compact_summary_echo: None,
            schedule_activities: HashMap::new(),
            command_activities: HashMap::new(),
            rolled_back_turn_ids: HashSet::new(),
            committed_compaction_boundary: None,
            pending_context_compaction: None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn finish(mut self) -> Vec<Turn> {
        self.finish_current_turn();
        self.append_runtime_activity_items();
        self.turns
    }

    pub fn active_turn_snapshot(&self) -> Option<Turn> {
        self.current_turn
            .as_ref()
            .map(Turn::from)
            .or_else(|| self.turns.last().cloned())
    }

    /// Returns the active turn id and its position without cloning the turn payload.
    pub fn active_turn_identity(&self) -> Option<(&str, usize)> {
        if let Some(turn) = self.current_turn.as_ref() {
            Some((turn.id.as_str(), self.turns.len()))
        } else {
            self.turns
                .last()
                .map(|turn| (turn.id.as_str(), self.turns.len() - 1))
        }
    }

    /// Returns the index of the active turn snapshot within the finished turn list.
    ///
    /// When a turn is still open, this is the index it will occupy after
    /// `finish`. When no turn is open, it is the index of the last finished turn.
    pub fn active_turn_position(&self) -> Option<usize> {
        self.active_turn_identity().map(|(_, position)| position)
    }

    pub fn has_active_turn(&self) -> bool {
        self.current_turn.is_some()
    }

    pub fn active_turn_id_if_explicit(&self) -> Option<String> {
        self.current_turn
            .as_ref()
            .filter(|turn| turn.opened_explicitly)
            .map(|turn| turn.id.clone())
    }

    pub fn active_turn_start_index(&self) -> Option<usize> {
        self.current_turn
            .as_ref()
            .map(|turn| turn.rollout_start_index)
    }

    /// Shared reducer for persisted rollout replay and in-memory current-turn
    /// tracking used by running thread resume/rejoin.
    ///
    /// This function should handle all EventMsg variants that can be persisted in a rollout file.
    /// See `should_persist_event_msg` in `codex-rs/core/rollout/policy.rs`.
    pub fn handle_event(&mut self, event: &EventMsg) {
        match event {
            EventMsg::UserMessage(payload) => self.handle_user_message(payload),
            EventMsg::AgentMessage(payload) => self.handle_agent_message(
                payload.message.clone(),
                payload.phase.clone(),
                payload.memory_citation.clone().map(Into::into),
            ),
            EventMsg::AgentReasoning(payload) => self.handle_agent_reasoning(payload),
            EventMsg::AgentReasoningRawContent(payload) => {
                self.handle_agent_reasoning_raw_content(payload)
            }
            EventMsg::WebSearchBegin(payload) => self.handle_web_search_begin(payload),
            EventMsg::WebSearchEnd(payload) => self.handle_web_search_end(payload),
            EventMsg::ExecCommandBegin(payload) => self.handle_exec_command_begin(payload),
            EventMsg::ExecCommandOutputDelta(payload) => {
                self.handle_exec_command_output_delta(payload)
            }
            EventMsg::ExecCommandEnd(payload) => self.handle_exec_command_end(payload),
            EventMsg::GuardianAssessment(payload) => self.handle_guardian_assessment(payload),
            EventMsg::ApplyPatchApprovalRequest(payload) => {
                self.handle_apply_patch_approval_request(payload)
            }
            EventMsg::PatchApplyBegin(payload) => self.handle_patch_apply_begin(payload),
            EventMsg::PatchApplyEnd(payload) => self.handle_patch_apply_end(payload),
            EventMsg::DynamicToolCallRequest(payload) => {
                self.handle_dynamic_tool_call_request(payload)
            }
            EventMsg::DynamicToolCallResponse(payload) => {
                self.handle_dynamic_tool_call_response(payload)
            }
            EventMsg::McpToolCallBegin(payload) => self.handle_mcp_tool_call_begin(payload),
            EventMsg::McpToolCallEnd(payload) => self.handle_mcp_tool_call_end(payload),
            EventMsg::ViewImageToolCall(payload) => self.handle_view_image_tool_call(payload),
            EventMsg::ImageGenerationBegin(payload) => self.handle_image_generation_begin(payload),
            EventMsg::ImageGenerationEnd(payload) => self.handle_image_generation_end(payload),
            EventMsg::CollabAgentSpawnBegin(payload) => {
                self.handle_collab_agent_spawn_begin(payload)
            }
            EventMsg::CollabAgentSpawnEnd(payload) => self.handle_collab_agent_spawn_end(payload),
            EventMsg::CollabAgentInteractionBegin(payload) => {
                self.handle_collab_agent_interaction_begin(payload)
            }
            EventMsg::CollabAgentInteractionEnd(payload) => {
                self.handle_collab_agent_interaction_end(payload)
            }
            EventMsg::CollabListAgentsBegin(payload) => {
                self.handle_collab_list_agents_begin(payload)
            }
            EventMsg::CollabListAgentsEnd(payload) => self.handle_collab_list_agents_end(payload),
            EventMsg::CollabWaitingBegin(payload) => self.handle_collab_waiting_begin(payload),
            EventMsg::CollabWaitingEnd(payload) => self.handle_collab_waiting_end(payload),
            EventMsg::CollabCloseBegin(payload) => self.handle_collab_close_begin(payload),
            EventMsg::CollabCloseEnd(payload) => self.handle_collab_close_end(payload),
            EventMsg::CollabResumeBegin(payload) => self.handle_collab_resume_begin(payload),
            EventMsg::CollabResumeEnd(payload) => self.handle_collab_resume_end(payload),
            EventMsg::ContextCompacted(payload) => self.handle_context_compacted(payload),
            EventMsg::EnteredReviewMode(payload) => self.handle_entered_review_mode(payload),
            EventMsg::ExitedReviewMode(payload) => self.handle_exited_review_mode(payload),
            EventMsg::ItemStarted(payload) => self.handle_item_started(payload),
            EventMsg::ItemCompleted(payload) => self.handle_item_completed(payload),
            EventMsg::ItemRetracted(payload) => {
                self.retract_pending_context_compaction(&payload.turn_id, &payload.item_ids);
                self.retract_items_from_turn(&payload.turn_id, &payload.item_ids);
            }
            EventMsg::ResponseItemCompleted(_) if project_event_msg_item(event).is_some() => {
                self.handle_projected_event_item(event);
            }
            EventMsg::ResponseItemStarted(_) | EventMsg::ResponseItemCompleted(_) => {}
            EventMsg::CommandWaitStarted(_)
            | EventMsg::CommandWaitCompleted(_)
            | EventMsg::CommandWriteStdinCompleted(_)
            | EventMsg::CommandExecutionNotificationCompleted(_)
            | EventMsg::BuiltinToolCallStarted(_)
            | EventMsg::BuiltinToolCallCompleted(_)
            | EventMsg::ExternalToolCallStarted(_)
            | EventMsg::ExternalToolCallCompleted(_)
            | EventMsg::WorkflowRunProgressCompleted(_)
            | EventMsg::EventCommandEventCompleted(_)
            | EventMsg::EventDrivenToolCompleted(_)
            | EventMsg::InterAgentCommunicationCompleted(_)
            | EventMsg::ThreadGoalUpdateCompleted(_)
            | EventMsg::ClientRecovery(_)
            | EventMsg::ModelStreamRecovery(_) => {
                self.handle_projected_event_item(event);
            }
            EventMsg::RawResponseItem(_) => {}
            EventMsg::HookStarted(_) | EventMsg::HookCompleted(_) => {}
            EventMsg::Error(payload) => self.handle_error(payload),
            EventMsg::ExternalTerminalStatus(payload) => {
                self.handle_external_terminal_status(payload);
            }
            EventMsg::TokenCount(_) => {}
            EventMsg::ThreadRolledBack(payload) => self.handle_thread_rollback(payload),
            EventMsg::TurnAborted(payload) => self.handle_turn_aborted(payload),
            EventMsg::TurnStarted(payload) => self.handle_turn_started(payload),
            EventMsg::TurnComplete(payload) => self.handle_turn_complete(payload),
            _ => {}
        }
    }

    pub fn handle_rollout_item(&mut self, item: &RolloutItem) {
        self.current_rollout_index = self.next_rollout_index;
        self.next_rollout_index += 1;
        match item {
            RolloutItem::EventMsg(event) => {
                self.pending_compact_summary_echo = None;
                self.handle_event(event);
                self.record_schedule_subscription_event(event);
            }
            RolloutItem::Compacted(payload) => {
                self.latest_compaction_index = Some(self.current_rollout_index);
                self.handle_compacted(payload);
            }
            RolloutItem::ResponseItem(payload) => self.handle_response_item(payload),
            RolloutItem::TurnContext(payload) => {
                self.pending_compact_summary_echo = None;
                self.handle_turn_context(payload);
            }
            RolloutItem::SessionMeta(payload) => {
                self.pending_compact_summary_echo = None;
                self.handle_session_meta(payload);
            }
        }
    }

    fn handle_session_meta(&mut self, _payload: &SessionMetaLine) {
        // Session metadata is retained for legacy storage and restore bookkeeping,
        // but display recovery is driven by persisted typed activity events.
    }

    fn record_schedule_subscription_event(&mut self, event: &EventMsg) {
        let Some((tool, status, output)) = builtin_tool_event_parts(event) else {
            return;
        };
        if status != protocol::protocol::BuiltinToolCallStatus::Completed {
            return;
        }
        let Some(subscription_id) = output.as_ref().and_then(subscription_id_from_json) else {
            return;
        };

        match tool {
            "schedule_subscribe" => {
                let Some(item) = projected_thread_item(event) else {
                    return;
                };
                self.schedule_activities.insert(
                    subscription_id,
                    ScheduleSubscriptionActivity {
                        subscribe_index: self.current_rollout_index,
                        subscribe_item: item,
                        unsubscribe: None,
                    },
                );
            }
            "schedule_unsubscribe"
                if output
                    .as_ref()
                    .and_then(|output| output.get("unsubscribed"))
                    .and_then(|value| value.as_bool())
                    == Some(true) =>
            {
                let Some(item) = projected_thread_item(event) else {
                    return;
                };
                self.schedule_activities
                    .entry(subscription_id)
                    .and_modify(|activity| {
                        activity.unsubscribe = Some(ActivityItem {
                            index: self.current_rollout_index,
                            item: item.clone(),
                        });
                    })
                    .or_insert_with(|| ScheduleSubscriptionActivity {
                        subscribe_index: 0,
                        subscribe_item: item.clone(),
                        unsubscribe: Some(ActivityItem {
                            index: self.current_rollout_index,
                            item,
                        }),
                    });
            }
            _ => {}
        }
    }

    fn append_runtime_activity_items(&mut self) {
        self.append_subscription_activity_items();
        self.append_command_activity_items();
    }

    fn append_subscription_activity_items(&mut self) {
        if self.schedule_activities.is_empty() {
            return;
        };
        let Some(compaction_index) = self.latest_compaction_index else {
            return;
        };
        let eligible_activities = self
            .schedule_activities
            .values()
            .filter(|activity| activity.subscribe_index < compaction_index)
            .collect::<Vec<_>>();
        if eligible_activities.is_empty() {
            return;
        }
        let items = eligible_activities
            .into_iter()
            .filter(|activity| {
                activity
                    .unsubscribe
                    .as_ref()
                    .is_none_or(|unsubscribe| unsubscribe.index < activity.subscribe_index)
            })
            .map(|activity| activity.subscribe_item.clone())
            .collect::<Vec<_>>();

        let mut turn = self.new_turn(Some("active-subscriptions".to_string()));
        turn.items = items;
        self.turns.push(Turn::from(turn));
    }

    fn append_command_activity_items(&mut self) {
        let Some(compaction_index) = self.latest_compaction_index else {
            return;
        };
        let eligible_activities = self
            .command_activities
            .values()
            .filter(|activity| activity.begin.index < compaction_index)
            .collect::<Vec<_>>();
        if eligible_activities.is_empty() {
            return;
        }
        let items = eligible_activities
            .into_iter()
            .filter_map(|activity| match &activity.end {
                Some(end) if end.index > compaction_index => Some(end.item.clone()),
                Some(_) => None,
                None => Some(activity.begin.item.clone()),
            })
            .collect::<Vec<_>>();
        let mut turn = self.new_turn(Some("active-commands".to_string()));
        turn.items = items;
        self.turns.push(Turn::from(turn));
    }
}

#[derive(Clone)]
struct ActivityItem {
    index: usize,
    item: ThreadItem,
}

#[derive(Clone)]
struct ScheduleSubscriptionActivity {
    subscribe_index: usize,
    subscribe_item: ThreadItem,
    unsubscribe: Option<ActivityItem>,
}

#[derive(Clone)]
struct CommandExecutionActivity {
    begin: ActivityItem,
    end: Option<ActivityItem>,
}

fn builtin_tool_event_parts(
    event: &EventMsg,
) -> Option<(
    &str,
    protocol::protocol::BuiltinToolCallStatus,
    &Option<serde_json::Value>,
)> {
    match event {
        EventMsg::BuiltinToolCallStarted(event) => Some((&event.tool, event.status, &event.output)),
        EventMsg::BuiltinToolCallCompleted(event) => {
            Some((&event.tool, event.status, &event.output))
        }
        _ => None,
    }
}

fn subscription_id_from_json(output: &serde_json::Value) -> Option<String> {
    output
        .get("subscription_id")
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned)
}

fn projected_thread_item(event: &EventMsg) -> Option<ThreadItem> {
    match project_event_msg_item(event)? {
        ProjectedEventItem::Started { item, .. } | ProjectedEventItem::Completed { item, .. } => {
            Some(item)
        }
    }
}

fn is_recoverable_command_source(source: ExecCommandSource) -> bool {
    matches!(
        source,
        ExecCommandSource::Agent | ExecCommandSource::UnifiedExecStartup
    )
}
