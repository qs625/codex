use super::PendingAgentMessageResponse;
use super::ThreadHistoryBuilder;
use app_server_protocol::CollabAgentState;
use app_server_protocol::MemoryCitation;
use app_server_protocol::ProjectedEventItem;
use app_server_protocol::ThreadItem;
use app_server_protocol::is_legacy_structured_assistant_message_text;
use app_server_protocol::is_legacy_structured_user_inputs;
use app_server_protocol::project_event_msg_item;
use protocol::models::MessagePhase;
use protocol::protocol::AgentReasoningEvent;
use protocol::protocol::AgentReasoningRawContentEvent;
use protocol::protocol::AgentStatus;
use protocol::protocol::EventMsg;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::ItemStartedEvent;
use protocol::protocol::UserMessageEvent;

fn assistant_message_thread_item(
    id: String,
    text: String,
    phase: Option<MessagePhase>,
    memory_citation: Option<MemoryCitation>,
) -> ThreadItem {
    ThreadItem::AgentMessage {
        id,
        text,
        phase,
        memory_citation,
        created_at_ms: None,
    }
}

fn parse_legacy_subagent_notification(text: &str) -> Option<(String, AgentStatus)> {
    const START_MARKER: &str = "<subagent_notification>";
    const END_MARKER: &str = "</subagent_notification>";

    let text = text.trim();
    let body = text
        .strip_prefix(START_MARKER)?
        .strip_suffix(END_MARKER)?
        .trim();
    let mut object =
        serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(body).ok()?;
    let agent_path = object.remove("agent_path")?.as_str()?.to_string();
    let status = serde_json::from_value(object.remove("status")?).ok()?;
    Some((agent_path, status))
}

impl ThreadHistoryBuilder {
    fn is_legacy_child_completion_alias(&self, turn_id: &str, text: &str) -> bool {
        let Ok(communication) = serde_json::from_str::<InterAgentCommunication>(text) else {
            return false;
        };
        if communication.operation != InterAgentOperation::ChildCompletion {
            return false;
        }
        let Some((notification_agent_path, notification_status)) =
            parse_legacy_subagent_notification(&communication.content)
        else {
            return false;
        };
        let sender_path = communication.author.to_string();
        let recipient_path = communication.recipient.to_string();
        if notification_agent_path != sender_path {
            return false;
        }
        let sender_thread_id = communication.sender_thread_id.map(|id| id.to_string());
        let recipient_thread_id = communication.recipient_thread_id.map(|id| id.to_string());
        let lifecycle_status = CollabAgentState::from(notification_status).lifecycle_status;

        let matches_typed_completion = |item: &ThreadItem| {
            let ThreadItem::CollabAgentStatusUpdate {
                sender_thread_id: typed_sender_thread_id,
                sender_path: typed_sender_path,
                recipient_thread_id: typed_recipient_thread_id,
                recipient_path: typed_recipient_path,
                lifecycle_status: typed_lifecycle_status,
                ..
            } = item
            else {
                return false;
            };
            typed_sender_path == &sender_path
                && typed_recipient_path == &recipient_path
                && typed_lifecycle_status.lifecycle_status == lifecycle_status
                && sender_thread_id
                    .as_deref()
                    .is_none_or(|id| typed_sender_thread_id.as_deref() == Some(id))
                && recipient_thread_id
                    .as_deref()
                    .is_none_or(|id| typed_recipient_thread_id.as_deref() == Some(id))
        };

        self.current_turn
            .as_ref()
            .filter(|turn| turn.id == turn_id)
            .is_some_and(|turn| turn.items.iter().any(matches_typed_completion))
            || self
                .turns
                .iter()
                .filter(|turn| turn.id == turn_id)
                .any(|turn| turn.items.iter().any(matches_typed_completion))
    }

    pub(super) fn handle_user_message(&mut self, payload: &UserMessageEvent) {
        let content = self.build_user_inputs(payload);
        if is_legacy_structured_user_inputs(&content) {
            return;
        }
        if self.current_turn.as_ref().is_some_and(|turn| {
            self.pending_typed_user_legacy_alias_turn_id
                .as_deref()
                .is_some_and(|turn_id| turn_id == turn.id)
        }) {
            // Native typed user completion is emitted before its legacy alias.
            // Consume exactly that pending compatibility alias without text
            // comparison; the canonical typed item owns display identity.
            self.pending_typed_user_legacy_alias_turn_id = None;
            return;
        }

        if let Some(turn) = self.current_turn.as_ref()
            && !turn.opened_explicitly
            && !turn.items.is_empty()
            && !turn.has_only_injected_context()
            && !(turn.saw_compaction && turn.items.is_empty())
        {
            self.finish_current_turn();
        }
        let mut turn = self
            .current_turn
            .take()
            .unwrap_or_else(|| self.new_turn(/*id*/ None));
        let id = self.next_item_id();
        self.legacy_user_message_item_ids.insert(id.clone());
        turn.items.push(ThreadItem::UserMessage {
            id,
            content,
            model_input_provenance: None,
            created_at_ms: None,
        });
        self.current_turn = Some(turn);
    }

    pub(super) fn handle_agent_message(
        &mut self,
        text: String,
        phase: Option<MessagePhase>,
        memory_citation: Option<MemoryCitation>,
    ) {
        if text.is_empty() {
            return;
        }
        if is_legacy_structured_assistant_message_text(&text) {
            return;
        }

        if self.consume_duplicate_agent_message_response(
            &text,
            phase.clone(),
            memory_citation.clone(),
        ) {
            return;
        }

        if let Some(turn) = self.current_turn.as_ref()
            && self
                .pending_checkpoint_compaction
                .as_ref()
                .is_some_and(|pending| {
                    pending
                        .turn_id
                        .as_deref()
                        .is_none_or(|turn_id| turn_id == turn.id)
                })
        {
            self.apply_pending_checkpoint_compaction();
        }

        let id = self.next_item_id();
        self.ensure_turn().items.push(assistant_message_thread_item(
            id,
            text,
            phase,
            memory_citation,
        ));
    }

    pub(super) fn consume_duplicate_agent_message_response(
        &mut self,
        text: &str,
        phase: Option<MessagePhase>,
        memory_citation: Option<MemoryCitation>,
    ) -> bool {
        let Some(pending_index) = self
            .pending_agent_message_responses
            .iter()
            .position(|pending| pending.matches(text, phase.as_ref()))
        else {
            return false;
        };
        let pending = self.pending_agent_message_responses.remove(pending_index);

        if let Some(ThreadItem::AgentMessage {
            text: item_text,
            phase: item_phase,
            memory_citation: item_memory_citation,
            ..
        }) = self
            .ensure_turn()
            .items
            .iter_mut()
            .find(|item| item.id() == pending.id)
            && item_text == text
        {
            if phase.is_some() {
                *item_phase = phase;
            }
            if memory_citation.is_some() {
                *item_memory_citation = memory_citation;
            }
        }

        true
    }

    pub(super) fn handle_agent_reasoning(&mut self, payload: &AgentReasoningEvent) {
        if payload.text.is_empty() {
            return;
        }

        if let Some(ThreadItem::Reasoning { summary, .. }) = self.ensure_turn().items.last_mut() {
            summary.push(payload.text.clone());
            return;
        }

        let id = self.next_item_id();
        self.ensure_turn().items.push(ThreadItem::Reasoning {
            id,
            summary: vec![payload.text.clone()],
            content: Vec::new(),
            created_at_ms: None,
        });
    }

    pub(super) fn handle_agent_reasoning_raw_content(
        &mut self,
        payload: &AgentReasoningRawContentEvent,
    ) {
        if payload.text.is_empty() {
            return;
        }

        if let Some(ThreadItem::Reasoning { content, .. }) = self.ensure_turn().items.last_mut() {
            content.push(payload.text.clone());
            return;
        }

        let id = self.next_item_id();
        self.ensure_turn().items.push(ThreadItem::Reasoning {
            id,
            summary: Vec::new(),
            content: vec![payload.text.clone()],
            created_at_ms: None,
        });
    }

    pub(super) fn handle_item_started(&mut self, payload: &ItemStartedEvent) {
        match &payload.item {
            protocol::items::TurnItem::Plan(plan) => {
                if plan.text.is_empty() {
                    return;
                }
                self.handle_projected_event_item(&EventMsg::ItemStarted(payload.clone()));
            }
            protocol::items::TurnItem::ContextCompaction(compaction) => {
                self.pending_context_compaction =
                    Some((payload.turn_id.clone(), compaction.id.clone()));
            }
            protocol::items::TurnItem::UserMessage(_)
            | protocol::items::TurnItem::HookPrompt(_)
            | protocol::items::TurnItem::InjectedContext(_)
            | protocol::items::TurnItem::AgentMessage(_)
            | protocol::items::TurnItem::EventDrivenTool(_)
            | protocol::items::TurnItem::EventCommandEvent(_)
            | protocol::items::TurnItem::CollabAgentMessage(_)
            | protocol::items::TurnItem::Skipped
            | protocol::items::TurnItem::Reasoning(_)
            | protocol::items::TurnItem::WebSearch(_)
            | protocol::items::TurnItem::ImageView(_)
            | protocol::items::TurnItem::ImageGeneration(_)
            | protocol::items::TurnItem::FileChange(_)
            | protocol::items::TurnItem::McpToolCall(_)
            | protocol::items::TurnItem::McpInput(_) => {}
        }
    }

    pub(super) fn handle_item_completed(&mut self, payload: &ItemCompletedEvent) {
        match &payload.item {
            protocol::items::TurnItem::Plan(plan) => {
                if plan.text.is_empty() {
                    return;
                }
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::EventDrivenTool(_)
            | protocol::items::TurnItem::EventCommandEvent(_) => {
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            // Retired/unmodeled item types are inert: they contribute nothing
            // to the built turn.
            protocol::items::TurnItem::Skipped => {}
            protocol::items::TurnItem::InjectedContext(_) => {
                if self
                    .current_turn
                    .as_ref()
                    .is_some_and(|turn| turn.saw_compaction)
                    && let Some(ProjectedEventItem::Completed {
                        mut item,
                        completed_at_ms,
                        ..
                    }) = project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
                    item.set_created_at_ms_if_absent(Some(completed_at_ms));
                    self.upsert_item_in_current_turn(item);
                    return;
                }
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::AgentMessage(_) => {
                if let Some(ProjectedEventItem::Completed {
                    mut item,
                    completed_at_ms,
                    ..
                }) = project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
                    if let ThreadItem::AgentMessage { text, .. } = &item
                        && self.is_legacy_child_completion_alias(&payload.turn_id, text)
                    {
                        return;
                    }
                    item.set_created_at_ms_if_absent(Some(completed_at_ms));
                    if let ThreadItem::AgentMessage {
                        id, text, phase, ..
                    } = &item
                    {
                        self.pending_agent_message_responses
                            .push(PendingAgentMessageResponse {
                                id: id.clone(),
                                text: text.clone(),
                                phase: phase.clone(),
                            });
                    }
                    self.upsert_item_in_turn_id(&payload.turn_id, item);
                }
            }
            protocol::items::TurnItem::CollabAgentMessage(collab)
                if collab.communication.operation
                    == protocol::protocol::InterAgentOperation::ChildCompletion =>
            {
                self.handle_projected_collab_completion(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::CollabAgentMessage(_) => {
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::UserMessage(_) => {
                let had_legacy_alias = self.turn_has_legacy_user_message(&payload.turn_id);
                if let Some(ProjectedEventItem::Completed {
                    mut item,
                    completed_at_ms,
                    ..
                }) = project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
                    item.set_created_at_ms_if_absent(Some(completed_at_ms));
                    self.reconcile_typed_user_message(&payload.turn_id, item);
                    self.pending_typed_user_legacy_alias_turn_id =
                        (!had_legacy_alias).then(|| payload.turn_id.clone());
                }
            }
            protocol::items::TurnItem::HookPrompt(_)
            | protocol::items::TurnItem::Reasoning(_)
            | protocol::items::TurnItem::WebSearch(_)
            | protocol::items::TurnItem::ImageView(_)
            | protocol::items::TurnItem::ImageGeneration(_)
            | protocol::items::TurnItem::FileChange(_)
            | protocol::items::TurnItem::McpToolCall(_)
            | protocol::items::TurnItem::McpInput(_) => {}
            protocol::items::TurnItem::ContextCompaction(_) => {
                self.handle_context_compaction_completed(payload);
            }
        }
    }
}
