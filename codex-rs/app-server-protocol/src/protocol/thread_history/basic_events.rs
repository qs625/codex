use super::PendingAgentMessageResponse;
use super::ThreadHistoryBuilder;
use crate::protocol::ThreadItem;
use crate::protocol::event_item_projection::ProjectedEventItem;
use crate::protocol::event_item_projection::project_event_msg_item;
use crate::protocol::event_item_projection::thread_item_from_legacy_agent_message;
use crate::protocol::event_item_projection::thread_item_from_legacy_user_message;
use protocol::models::MessagePhase;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::AgentReasoningEvent;
use protocol::protocol::AgentReasoningRawContentEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::ItemStartedEvent;
use protocol::protocol::UserMessageEvent;

impl ThreadHistoryBuilder {
    pub(super) fn handle_user_message(&mut self, payload: &UserMessageEvent) {
        if self.current_turn.as_ref().is_some_and(|turn| {
            self.pending_typed_user_legacy_alias_turn_id
                .as_deref()
                .is_some_and(|turn_id| turn_id == turn.id)
        }) {
            self.pending_typed_user_legacy_alias_turn_id = None;
            return;
        }
        let Some(item) = thread_item_from_legacy_user_message(payload, || {
            format!("item-{}", self.next_item_index)
        }) else {
            return;
        };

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
        let next_item_id = self.next_item_id();
        debug_assert_eq!(item.id(), next_item_id);
        self.legacy_user_message_item_ids
            .insert(next_item_id.clone());
        turn.items.push(item);
        self.current_turn = Some(turn);
    }

    pub(super) fn handle_agent_message(&mut self, payload: &AgentMessageEvent) {
        if payload.message.is_empty() {
            return;
        }
        let Some(item) = thread_item_from_legacy_agent_message(payload, || {
            format!("item-{}", self.next_item_index)
        }) else {
            return;
        };
        let text = &payload.message;
        let phase = payload.phase.clone();
        let memory_citation = payload.memory_citation.clone().map(Into::into);

        if self.consume_duplicate_agent_message_response(
            text,
            phase.clone(),
            memory_citation.clone(),
        ) {
            return;
        }

        let next_item_id = self.next_item_id();
        debug_assert_eq!(item.id(), next_item_id);
        self.ensure_turn().items.push(item);
    }

    pub(super) fn consume_duplicate_agent_message_response(
        &mut self,
        text: &str,
        phase: Option<MessagePhase>,
        memory_citation: Option<crate::protocol::MemoryCitation>,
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
            protocol::items::TurnItem::UserMessage(_)
            | protocol::items::TurnItem::HookPrompt(_)
            | protocol::items::TurnItem::InjectedContext(_)
            | protocol::items::TurnItem::AgentMessage(_)
            | protocol::items::TurnItem::EventDrivenTool(_)
            | protocol::items::TurnItem::EventCommandEvent(_)
            | protocol::items::TurnItem::CollabAgentMessage(_)
            | protocol::items::TurnItem::ConversationArtifact(_)
            | protocol::items::TurnItem::Reasoning(_)
            | protocol::items::TurnItem::WebSearch(_)
            | protocol::items::TurnItem::ImageView(_)
            | protocol::items::TurnItem::ImageGeneration(_)
            | protocol::items::TurnItem::FileChange(_)
            | protocol::items::TurnItem::McpToolCall(_)
            | protocol::items::TurnItem::ContextCompaction(_) => {}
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
            | protocol::items::TurnItem::EventCommandEvent(_)
            | protocol::items::TurnItem::ConversationArtifact(_) => {
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::InjectedContext(_) => {
                if self
                    .current_turn
                    .as_ref()
                    .is_some_and(|turn| turn.saw_compaction)
                    && let Some(ProjectedEventItem::Completed { item, .. }) =
                        project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
                    self.upsert_item_in_current_turn(item);
                    return;
                }
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::AgentMessage(_) => {
                if let Some(ProjectedEventItem::Completed { item, .. }) =
                    project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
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
            protocol::items::TurnItem::CollabAgentMessage(_) => {
                self.handle_projected_event_item(&EventMsg::ItemCompleted(payload.clone()));
            }
            protocol::items::TurnItem::UserMessage(_) => {
                let had_legacy_alias = self.turn_has_legacy_user_message(&payload.turn_id);
                if let Some(ProjectedEventItem::Completed { item, .. }) =
                    project_event_msg_item(&EventMsg::ItemCompleted(payload.clone()))
                {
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
            | protocol::items::TurnItem::McpToolCall(_) => {}
            protocol::items::TurnItem::ContextCompaction(_) => {
                self.handle_context_compaction_completed(payload);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::items::TurnItem;
    use protocol::items::UserMessageItem;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::user_input::AppDomAnnotationDescriptor;
    use protocol::user_input::ConversationAnnotationSelection;
    use protocol::user_input::ConversationAnnotationSource;
    use protocol::user_input::UserInput;

    fn app_annotation() -> UserInput {
        UserInput::ConversationAnnotation {
            id: "annotation-1".into(),
            destination_thread_id: "thread-1".into(),
            source: ConversationAnnotationSource::AppDom {
                surface: "morpheus_app".into(),
            },
            comment: "Tighten this response.".into(),
            selections: vec![ConversationAnnotationSelection::AppDom {
                id: "selection-1".into(),
                ordinal: 1,
                summary: "Assistant response".into(),
                comment: "Tighten this response.".into(),
                descriptor: AppDomAnnotationDescriptor {
                    surface: "morpheus_app".into(),
                    region: "conversation".into(),
                    tag: "article".into(),
                    role: Some("article".into()),
                    label: Some("Assistant response".into()),
                    text_excerpt: None,
                    ancestry_hints: Vec::new(),
                },
            }],
        }
    }

    fn typed_user_completion(turn_id: &str, input: &UserInput) -> ItemCompletedEvent {
        ItemCompletedEvent {
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001")
                .expect("thread id"),
            turn_id: turn_id.into(),
            item: TurnItem::UserMessage(UserMessageItem::new(std::slice::from_ref(input))),
            completed_at_ms: 1,
        }
    }

    fn legacy_user(message: &str) -> UserMessageEvent {
        UserMessageEvent {
            message: message.into(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }
    }

    #[test]
    fn replay_suppresses_empty_legacy_agent_message_without_consuming_item_id() {
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_agent_message(&AgentMessageEvent {
            message: String::new(),
            phase: None,
            memory_citation: None,
        });

        assert_eq!(builder.next_item_id(), "item-1");
        assert!(builder.finish().is_empty());
    }

    #[test]
    fn typed_app_annotation_is_authoritative_over_lossy_legacy_user_alias() {
        let annotation = app_annotation();
        let completed = typed_user_completion("turn-1", &annotation);
        let typed_id = completed.item.id().to_string();
        let mut builder = ThreadHistoryBuilder::new();

        builder.handle_item_completed(&completed);
        builder.handle_user_message(&legacy_user(
            "Conversation annotation\nAnnotation: internal metadata",
        ));

        let turns = builder.finish();
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::UserMessage {
                id: typed_id,
                content: vec![annotation.into()],
                model_input_provenance: None,
            }]
        );
    }

    #[test]
    fn typed_annotation_model_input_provenance_survives_rollout_replay() {
        let annotation = app_annotation();
        let expected = "exact provider annotation input".to_string();
        let mut completed = typed_user_completion("turn-1", &annotation);
        let TurnItem::UserMessage(user_message) = &mut completed.item else {
            panic!("expected typed user message");
        };
        user_message.model_input_provenance = Some(protocol::items::ModelInputProvenance {
            segments: vec![protocol::items::ModelInputProvenanceSegment {
                source_input_index: 0,
                content: vec![protocol::models::ContentItem::InputText {
                    text: expected.clone(),
                }],
            }],
        });
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_item_completed(&completed);

        let turns = builder.finish();
        let [
            ThreadItem::UserMessage {
                model_input_provenance: Some(provenance),
                ..
            },
        ] = turns[0].items.as_slice()
        else {
            panic!("expected replayed provenance");
        };
        assert_eq!(provenance.segments[0].source_input_index, 0);
        assert_eq!(
            provenance.segments[0].content,
            vec![protocol::models::ContentItem::InputText { text: expected }]
        );
    }

    #[test]
    fn consecutive_legacy_only_user_messages_remain_distinct_turns() {
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_user_message(&legacy_user("first"));
        builder.handle_user_message(&legacy_user("second"));

        let turns = builder.finish();
        assert_eq!(turns.len(), 2);
        assert!(matches!(
            &turns[0].items[..],
            [ThreadItem::UserMessage { content, .. }]
                if content == &vec![crate::protocol::UserInput::Text {
                    text: "first".into(),
                    text_elements: Vec::new(),
                }]
        ));
        assert!(matches!(
            &turns[1].items[..],
            [ThreadItem::UserMessage { content, .. }]
                if content == &vec![crate::protocol::UserInput::Text {
                    text: "second".into(),
                    text_elements: Vec::new(),
                }]
        ));
    }

    #[test]
    fn legacy_first_user_alias_is_replaced_by_typed_completion() {
        let annotation = app_annotation();
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_user_message(&legacy_user("lossy alias"));
        let turn_id = builder
            .current_turn
            .as_ref()
            .expect("legacy turn")
            .id
            .clone();
        let completed = typed_user_completion(&turn_id, &annotation);
        let typed_id = completed.item.id().to_string();

        builder.handle_item_completed(&completed);

        let turns = builder.finish();
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::UserMessage {
                id: typed_id,
                content: vec![annotation.into()],
                model_input_provenance: None,
            }]
        );
    }

    #[test]
    fn typed_alias_pending_does_not_suppress_a_later_turn_legacy_message() {
        let annotation = app_annotation();
        let mut builder = ThreadHistoryBuilder::new();
        builder.handle_item_completed(&typed_user_completion("turn-1", &annotation));
        builder.finish_current_turn();
        builder.handle_user_message(&legacy_user("next turn"));

        let turns = builder.finish();
        assert_eq!(turns.len(), 2);
        assert!(matches!(
            &turns[1].items[..],
            [ThreadItem::UserMessage { content, .. }]
                if content == &vec![crate::protocol::UserInput::Text {
                    text: "next turn".into(),
                    text_elements: Vec::new(),
                }]
        ));
    }
}
