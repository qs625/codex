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
    pub(super) fn item_was_superseded_by_compaction(&self, turn_id: &str, item_id: &str) -> bool {
        self.committed_compaction_boundary
            .as_ref()
            .is_some_and(|boundary| {
                boundary.turn_id == turn_id && boundary.tombstoned_item_ids.contains(item_id)
            })
    }

    pub(super) fn record_compaction_boundary(
        &mut self,
        turn_id: String,
        compaction_id: String,
        superseded_item_ids: impl IntoIterator<Item = String>,
    ) {
        let mut item_ids = superseded_item_ids.into_iter().collect::<HashSet<_>>();
        if let Some(existing_boundary) = self.committed_compaction_boundary.take()
            && existing_boundary.turn_id == turn_id
        {
            item_ids.extend(existing_boundary.tombstoned_item_ids);
        }
        self.committed_compaction_boundary = Some(super::CommittedCompactionBoundary {
            turn_id,
            compaction_id,
            tombstoned_item_ids: item_ids,
        });
    }

    pub(super) fn committed_compaction_id_for_turn(&self, turn_id: &str) -> Option<&str> {
        self.committed_compaction_boundary
            .as_ref()
            .filter(|boundary| boundary.turn_id == turn_id)
            .map(|boundary| boundary.compaction_id.as_str())
    }

    pub(super) fn can_update_latest_compaction_boundary(&self, turn_id: &str) -> bool {
        self.committed_compaction_boundary
            .as_ref()
            .is_none_or(|boundary| boundary.turn_id == turn_id)
    }

    pub(super) fn rebind_compaction_state(&mut self, previous_turn_id: &str, turn_id: &str) {
        if previous_turn_id == turn_id {
            return;
        }
        if let Some(boundary) = self.committed_compaction_boundary.as_mut()
            && boundary.turn_id == previous_turn_id
        {
            boundary.turn_id = turn_id.to_string();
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
        if self.pending_context_compaction.as_ref().is_some_and(
            |(pending_turn_id, pending_item_id)| {
                pending_turn_id == turn_id && item_ids.contains(pending_item_id)
            },
        ) {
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
        let item_id = item.id().to_string();
        if self.upsert_item_into_existing_turn(turn_id, item).is_ok() {
            return;
        }

        warn!(
            item_id = item_id.as_str(),
            "dropping turn-scoped item for unknown turn id `{turn_id}`"
        );
    }

    fn upsert_item_into_existing_turn(
        &mut self,
        turn_id: &str,
        item: ThreadItem,
    ) -> Result<(), ThreadItem> {
        if let Some(turn) = self.current_turn.as_mut()
            && turn.id == turn_id
        {
            upsert_turn_item(&mut turn.items, item);
            return Ok(());
        }
        if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
            upsert_turn_item(&mut turn.items, item);
            return Ok(());
        }
        Err(item)
    }

    pub(super) fn upsert_item_in_turn_id_or_create_strict(
        &mut self,
        turn_id: &str,
        item: ThreadItem,
    ) -> bool {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return false;
        }
        if turn_id.is_empty() {
            let actual_turn_id = self.ensure_turn().id.clone();
            if self.item_was_superseded_by_compaction(&actual_turn_id, item.id()) {
                return false;
            }
            upsert_turn_item(&mut self.ensure_turn().items, item);
            return true;
        }

        let item = match self.upsert_item_into_existing_turn(turn_id, item) {
            Ok(()) => return true,
            Err(item) => item,
        };

        if self.current_turn.as_ref().is_some_and(|turn| {
            turn.opened_explicitly && matches!(turn.status, TurnStatus::InProgress)
        }) {
            // The item belongs to a different turn than the active one. In the
            // live builder a finished turn can be forgotten (a rejoin/terminal
            // reset drops it) while a late exec/attempt result for it still
            // arrives after a new turn started. Attach it to that turn's own
            // finished entry instead of folding it into the active turn or
            // silently dropping it.
            return self.attach_late_item_to_finished_turn(turn_id, item);
        }

        self.finish_current_turn();
        let mut turn = self.new_turn(Some(turn_id.to_string()));
        upsert_turn_item(&mut turn.items, item);
        self.current_turn = Some(turn);
        true
    }

    /// Upsert a collab child-completion item (legacy `ItemCompleted` with
    /// `TurnItem::CollabAgentMessage`) by its turn id, falling back to the
    /// active explicit turn when the id is unknown.
    ///
    /// Collab completions are emitted on the parent's live event stream and the
    /// live renderer folds them into the in-flight turn. Old rollouts recorded
    /// them under the child-completion submission id rather than the active
    /// parent turn id, so replay must fold them into the active turn too
    /// instead of fabricating a separate synthetic turn. Rolled-back turns are
    /// still authoritative and never resurrected; every other unknown-turn item
    /// keeps the strict semantics below.
    pub(super) fn upsert_collab_completion_in_turn_id_or_create(
        &mut self,
        turn_id: &str,
        item: ThreadItem,
    ) -> bool {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return false;
        }
        if turn_id.is_empty() {
            return self.upsert_item_in_turn_id_or_create_strict(turn_id, item);
        }
        let item = match self.upsert_item_into_existing_turn(turn_id, item) {
            Ok(()) => return true,
            Err(item) => item,
        };
        let active_turn_id = self.current_turn.as_ref().and_then(|turn| {
            (turn.opened_explicitly && matches!(turn.status, TurnStatus::InProgress))
                .then(|| turn.id.clone())
        });
        if let Some(active_turn_id) = active_turn_id
            && !self.rolled_back_turn_ids.contains(turn_id)
        {
            if self.item_was_superseded_by_compaction(&active_turn_id, item.id()) {
                return false;
            }
            if let Some(turn) = self.current_turn.as_mut() {
                upsert_turn_item(&mut turn.items, item);
            }
            return true;
        }
        self.upsert_item_in_turn_id_or_create_strict(turn_id, item)
    }

    /// Attach a turn-scoped item to a finished turn that the builder no longer
    /// tracks in `current_turn`/`turns` (e.g. after a terminal reset forgot it).
    /// A rolled-back turn must never be resurrected by a late item.
    fn attach_late_item_to_finished_turn(&mut self, turn_id: &str, item: ThreadItem) -> bool {
        if self.rolled_back_turn_ids.contains(turn_id) {
            // Rollback is authoritative: the turn never happened, so its late
            // item stays out of history rather than reviving the turn.
            tracing::debug!(
                item_id = item.id(),
                "dropping turn-scoped item for rolled-back turn id `{turn_id}`"
            );
            return false;
        }
        let mut turn = self.new_turn(Some(turn_id.to_string()));
        upsert_turn_item(&mut turn.items, item);
        self.turns.push(Turn::from(turn));
        true
    }

    pub(super) fn upsert_item_in_current_turn(&mut self, item: ThreadItem) {
        let turn_id = self.current_turn.as_ref().map(|turn| turn.id.clone());
        if turn_id
            .as_deref()
            .is_some_and(|turn_id| self.item_was_superseded_by_compaction(turn_id, item.id()))
        {
            return;
        }
        let turn = self.ensure_turn();
        upsert_turn_item(&mut turn.items, item);
    }

    pub(super) fn reconcile_typed_user_message(&mut self, turn_id: &str, item: ThreadItem) {
        if self.item_was_superseded_by_compaction(turn_id, item.id()) {
            return;
        }
        let legacy_ids = &self.legacy_user_message_item_ids;
        let reconcile = |items: &mut Vec<ThreadItem>| {
            if let Some(existing) = items.iter_mut().find(|existing| existing.id() == item.id()) {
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
