use super::PendingTurn;
use super::ThreadHistoryBuilder;
use super::upsert_turn_item;
use app_server_protocol::ThreadItem;
use app_server_protocol::Turn;
use app_server_protocol::TurnStatus;
use app_server_protocol::UserInput;
use protocol::protocol::UserMessageEvent;
use std::collections::HashSet;
use tracing::warn;
use uuid::Uuid;

impl ThreadHistoryBuilder {
    pub(super) fn item_was_superseded_by_compaction(
        &self,
        turn_id: &str,
        item_id: &str,
    ) -> bool {
        self.superseded_item_ids_by_turn
            .get(turn_id)
            .is_some_and(|item_ids| item_ids.contains(item_id))
    }

    pub(super) fn record_compaction_boundary(
        &mut self,
        turn_id: String,
        compaction_id: String,
        superseded_item_ids: impl IntoIterator<Item = String>,
        extends_committed_boundary: bool,
    ) {
        let mut item_ids = superseded_item_ids.into_iter().collect::<HashSet<_>>();
        if extends_committed_boundary {
            self.superseded_item_ids_by_turn
                .entry(turn_id.clone())
                .or_default()
                .extend(item_ids);
            self.latest_committed_compaction_boundary = Some((turn_id, compaction_id));
            return;
        }

        if self
            .latest_committed_compaction_boundary
            .as_ref()
            .is_some_and(|(committed_turn_id, _)| committed_turn_id == &turn_id)
            && let Some(existing_item_ids) =
                self.superseded_item_ids_by_turn.remove(&turn_id)
        {
            item_ids.extend(existing_item_ids);
        }
        self.superseded_item_ids_by_turn.clear();
        if !item_ids.is_empty() {
            self.superseded_item_ids_by_turn
                .insert(turn_id.clone(), item_ids);
        }
        self.latest_committed_compaction_boundary = Some((turn_id, compaction_id));
    }

    pub(super) fn committed_compaction_id_for_turn(&self, turn_id: &str) -> Option<&str> {
        self.latest_committed_compaction_boundary
            .as_ref()
            .filter(|(committed_turn_id, _)| committed_turn_id == turn_id)
            .map(|(_, compaction_id)| compaction_id.as_str())
    }

    pub(super) fn can_update_latest_compaction_boundary(&self, turn_id: &str) -> bool {
        self.latest_committed_compaction_boundary
            .as_ref()
            .is_none_or(|(committed_turn_id, _)| committed_turn_id == turn_id)
    }

    pub(super) fn rebind_compaction_state(&mut self, previous_turn_id: &str, turn_id: &str) {
        if previous_turn_id == turn_id {
            return;
        }
        if let Some(item_ids) = self
            .superseded_item_ids_by_turn
            .remove(previous_turn_id)
        {
            self.superseded_item_ids_by_turn
                .entry(turn_id.to_string())
                .or_default()
                .extend(item_ids);
        }
        if let Some((committed_turn_id, _)) =
            self.latest_committed_compaction_boundary.as_mut()
            && committed_turn_id.as_str() == previous_turn_id
        {
            *committed_turn_id = turn_id.to_string();
        }
        if let Some((pending_turn_id, _)) = self.pending_context_compaction.as_mut()
            && pending_turn_id.as_str() == previous_turn_id
        {
            *pending_turn_id = turn_id.to_string();
        }
    }

    pub(super) fn take_pending_context_compaction_id(&mut self, turn_id: &str) -> Option<String> {
        if self
            .pending_context_compaction
            .as_ref()
            .is_some_and(|(pending_turn_id, _)| pending_turn_id == turn_id)
        {
            return self
                .pending_context_compaction
                .take()
                .map(|(_, item_id)| item_id);
        }
        None
    }

    pub(super) fn retract_pending_context_compaction(
        &mut self,
        turn_id: &str,
        item_ids: &[String],
    ) {
        if self
            .pending_context_compaction
            .as_ref()
            .is_some_and(|(pending_turn_id, pending_item_id)| {
                pending_turn_id == turn_id && item_ids.contains(pending_item_id)
            })
        {
            self.pending_context_compaction = None;
        }
    }

    pub(super) fn finish_current_turn(&mut self) {
        self.pending_agent_message_responses.clear();
        if let Some(turn) = self.current_turn.take() {
            if self
                .pending_typed_user_legacy_alias_turn_id
                .as_deref()
                .is_some_and(|turn_id| turn_id == turn.id)
            {
                self.pending_typed_user_legacy_alias_turn_id = None;
            }
            if self
                .pending_checkpoint_compaction
                .as_ref()
                .is_some_and(|pending| {
                    pending
                        .turn_id
                        .as_deref()
                        .is_none_or(|turn_id| turn_id == turn.id)
                })
            {
                self.pending_checkpoint_compaction = None;
            }
            if turn.items.is_empty() && !turn.opened_explicitly && !turn.saw_compaction {
                return;
            }
            self.turns.push(Turn::from(turn));
        }
    }

    pub(super) fn new_turn(&mut self, id: Option<String>) -> PendingTurn {
        let turn_id_bound = id.is_some();
        let id = id.unwrap_or_else(|| {
            if self.next_rollout_index == 0 {
                Uuid::now_v7().to_string()
            } else {
                format!("rollout-{}", self.current_rollout_index)
            }
        });
        PendingTurn {
            id,
            items: Vec::new(),
            error: None,
            status: TurnStatus::Completed,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            opened_explicitly: false,
            turn_id_bound,
            saw_compaction: false,
            saw_context_compacted_event: false,
            rollout_start_index: self.current_rollout_index,
        }
    }

    pub(super) fn ensure_turn(&mut self) -> &mut PendingTurn {
        if self.current_turn.is_none() {
            let turn = self.new_turn(/*id*/ None);
            return self.current_turn.insert(turn);
        }

        if let Some(turn) = self.current_turn.as_mut() {
            return turn;
        }

        unreachable!("current turn must exist after initialization");
    }

    pub(super) fn upsert_item_in_turn_id(&mut self, turn_id: &str, item: ThreadItem) {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return;
        }
        if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        warn!(
            item_id = item.id(),
            "dropping turn-scoped item for unknown turn id `{turn_id}`"
        );
    }

    pub(super) fn upsert_item_in_turn_id_or_create_strict(
        &mut self,
        turn_id: &str,
        item: ThreadItem,
    ) {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return;
        }
        if turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
            return;
        }

        if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        if self.current_turn.as_ref().is_some_and(|turn| {
            turn.opened_explicitly && matches!(turn.status, TurnStatus::InProgress)
        }) {
            warn!(
                item_id = item.id(),
                "dropping turn-scoped item for unknown turn id `{turn_id}` while another turn is active"
            );
            return;
        }

        self.finish_current_turn();
        let mut turn = self.new_turn(Some(turn_id.to_string()));
        upsert_turn_item(&mut turn.items, item);
        self.current_turn = Some(turn);
    }

    pub(super) fn upsert_item_in_turn_id_or_create(&mut self, turn_id: &str, item: ThreadItem) {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return;
        }
        if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        if let Some(turn) = self.current_turn.as_mut()
            && turn.opened_explicitly
            && matches!(turn.status, TurnStatus::InProgress)
        {
            upsert_turn_item(&mut turn.items, item);
            return;
        }

        self.finish_current_turn();
        let mut turn = self.new_turn(Some(turn_id.to_string()));
        upsert_turn_item(&mut turn.items, item);
        self.current_turn = Some(turn);
    }

    pub(super) fn upsert_item_in_current_turn(&mut self, item: ThreadItem) {
        let turn_id = self
            .current_turn
            .as_ref()
            .map(|turn| turn.id.clone());
        if turn_id
            .as_deref()
            .is_some_and(|turn_id| self.item_was_superseded_by_compaction(turn_id, item.id()))
        {
            return;
        }
        let turn = self.ensure_turn();
        upsert_turn_item(&mut turn.items, item);
    }

    pub(super) fn reconcile_typed_user_message(
        &mut self,
        turn_id: &str,
        item: ThreadItem,
    ) {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return;
        }
        let legacy_ids = &self.legacy_user_message_item_ids;
        let reconcile = |items: &mut Vec<ThreadItem>| {
            if let Some(existing) = items
                .iter_mut()
                .find(|existing| existing.id() == item.id())
            {
                *existing = item.clone();
                return None;
            }
            if let Some(index) = items.iter().rposition(|existing| {
                matches!(existing, ThreadItem::UserMessage { .. })
                    && legacy_ids.contains(existing.id())
            }) {
                let replaced_id = items[index].id().to_string();
                items[index] = item.clone();
                return Some(replaced_id);
            }
            upsert_turn_item(items, item.clone());
            None
        };

        let replaced_id = if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            reconcile(&mut turn.items)
        } else if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
            reconcile(&mut turn.items)
        } else {
            self.upsert_item_in_turn_id_or_create_strict(turn_id, item);
            None
        };
        if let Some(replaced_id) = replaced_id {
            self.legacy_user_message_item_ids.remove(&replaced_id);
        }
    }

    pub(super) fn turn_has_legacy_user_message(&self, turn_id: &str) -> bool {
        self.current_turn
            .as_ref()
            .filter(|turn| turn.id == turn_id)
            .is_some_and(|turn| {
                turn.items.iter().any(|item| {
                    matches!(item, ThreadItem::UserMessage { .. })
                        && self.legacy_user_message_item_ids.contains(item.id())
                })
            })
            || self
                .turns
                .iter()
                .filter(|turn| turn.id == turn_id)
                .any(|turn| {
                    turn.items.iter().any(|item| {
                        matches!(item, ThreadItem::UserMessage { .. })
                            && self.legacy_user_message_item_ids.contains(item.id())
                    })
                })
    }

    pub(super) fn retract_items_from_turn(&mut self, turn_id: &str, item_ids: &[String]) {
        let retain = |item: &ThreadItem| !item_ids.iter().any(|id| id == item.id());
        if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            turn.items.retain(retain);
        }
        for turn in self.turns.iter_mut().filter(|turn| turn.id == turn_id) {
            turn.items.retain(retain);
        }
    }

    pub(super) fn next_item_id(&mut self) -> String {
        let id = format!("item-{}", self.next_item_index);
        self.next_item_index += 1;
        id
    }

    pub(super) fn build_user_inputs(&self, payload: &UserMessageEvent) -> Vec<UserInput> {
        let mut content = Vec::new();
        for skill in &payload.skills {
            content.push(UserInput::Skill {
                name: skill.name.clone(),
                path: skill.path.clone(),
            });
        }
        if !payload.message.trim().is_empty() {
            content.push(UserInput::Text {
                text: payload.message.clone(),
                text_elements: payload
                    .text_elements
                    .iter()
                    .cloned()
                    .map(Into::into)
                    .collect(),
            });
        }
        if let Some(images) = &payload.images {
            for image in images {
                content.push(UserInput::Image { url: image.clone() });
            }
        }
        for path in &payload.local_images {
            content.push(UserInput::LocalImage { path: path.clone() });
        }
        content
    }
}
