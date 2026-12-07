use super::PendingTurn;
use super::ThreadHistoryBuilder;
use super::support::REVIEW_FALLBACK_MESSAGE;
use super::support::render_review_output_text;
use app_server_protocol::DynamicToolCallStatus;
use app_server_protocol::ThreadItem;
use app_server_protocol::TurnError as V2TurnError;
use app_server_protocol::TurnStatus;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::CompactedItem;
use protocol::protocol::ContextCompactedEvent;
use protocol::protocol::ErrorEvent;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::ThreadRolledBackEvent;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnContextItem;
use protocol::protocol::TurnStartedEvent;

impl ThreadHistoryBuilder {
    pub(super) fn handle_response_item(&mut self, payload: &ResponseItem) {
        if self
            .pending_compact_summary_echo
            .as_ref()
            .is_some_and(|summary| summary == payload)
        {
            self.pending_compact_summary_echo = None;
            return;
        }
        self.pending_compact_summary_echo = None;

        if let ResponseItem::McpInput { id, input } = payload {
            let id = id
                .clone()
                .unwrap_or_else(|| format!("mcp-input-{}", input.input_id));
            self.upsert_item_in_current_turn(ThreadItem::McpInput {
                id,
                server_name: input.server_name.clone(),
                input_id: input.input_id.clone(),
                source: input.source.clone(),
                text: input.text.clone(),
                attachments: input.attachments.clone(),
                content: input.content.clone(),
                created_at_ms: input.created_at_ms,
            });
            return;
        }

        if !is_checkpoint_compaction_prompt(payload) {
            return;
        }

        self.pending_checkpoint_compaction = Some(super::PendingCheckpointCompaction {
            rollout_index: self.current_rollout_index,
            turn_id: self.current_turn.as_ref().map(|turn| turn.id.clone()),
        });
    }

    pub(super) fn apply_pending_checkpoint_compaction(&mut self) {
        let Some(pending) = self.pending_checkpoint_compaction.take() else {
            return;
        };
        if let Some(pending_turn_id) = pending.turn_id.as_deref()
            && !self
                .current_turn
                .as_ref()
                .is_some_and(|turn| turn.id == pending_turn_id)
        {
            self.pending_checkpoint_compaction = Some(pending);
            return;
        }

        self.latest_compaction_index = Some(pending.rollout_index);
        let turn = self.ensure_turn();
        turn.saw_compaction = true;
        if turn
            .items
            .iter()
            .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
        {
            return;
        }
        let id = self.next_item_id();
        self.ensure_turn()
            .items
            .push(ThreadItem::ContextCompaction {
                id,
                summary: None,
                created_at_ms: None,
            });
    }

    pub(super) fn handle_context_compacted(&mut self, _payload: &ContextCompactedEvent) {
        self.pending_checkpoint_compaction = None;
        let turn_id = self.ensure_turn().id.clone();
        let committed_compaction_id = self
            .committed_compaction_id_for_turn(&turn_id)
            .map(str::to_string);
        let pending_id = self.take_pending_context_compaction_id(&turn_id);
        let starts_new_boundary = pending_id
            .as_deref()
            .is_some_and(|id| committed_compaction_id.as_deref() != Some(id));
        let existing_id = self.ensure_turn().items.iter().rev().find_map(|item| {
            matches!(item, ThreadItem::ContextCompaction { .. }).then(|| item.id().to_string())
        });
        let id = pending_id
            .or(existing_id)
            .unwrap_or_else(|| self.next_item_id());
        let turn = self.ensure_turn();
        let superseded_item_ids = commit_compaction_display_pair(
            &mut turn.items,
            id.clone(),
            /*summary*/ None,
            committed_compaction_id.as_deref(),
            starts_new_boundary,
        );
        turn.saw_compaction = true;
        turn.saw_context_compacted_event = true;
        self.record_compaction_boundary(turn_id, id, superseded_item_ids);
    }

    pub(super) fn handle_entered_review_mode(
        &mut self,
        payload: &protocol::protocol::ReviewRequest,
    ) {
        let review = payload
            .user_facing_hint
            .clone()
            .unwrap_or_else(|| "Review requested.".to_string());
        let id = self.next_item_id();
        self.ensure_turn()
            .items
            .push(ThreadItem::EnteredReviewMode { id, review });
    }

    pub(super) fn handle_exited_review_mode(
        &mut self,
        payload: &protocol::protocol::ExitedReviewModeEvent,
    ) {
        let review = payload
            .review_output
            .as_ref()
            .map(render_review_output_text)
            .unwrap_or_else(|| REVIEW_FALLBACK_MESSAGE.to_string());
        let id = self.next_item_id();
        self.ensure_turn()
            .items
            .push(ThreadItem::ExitedReviewMode { id, review });
    }

    pub(super) fn handle_error(&mut self, payload: &ErrorEvent) {
        if !payload.affects_turn_status() {
            return;
        }
        let Some(turn) = self.current_turn.as_mut() else {
            return;
        };
        turn.status = TurnStatus::Failed;
        turn.error = Some(V2TurnError {
            message: payload.message.clone(),
            codex_error_info: payload.codex_error_info.clone().map(Into::into),
            additional_details: None,
        });
    }

    pub(super) fn handle_turn_aborted(&mut self, payload: &TurnAbortedEvent) {
        let apply_abort = |turn: &mut PendingTurn| {
            turn.status = TurnStatus::Interrupted;
            turn.completed_at = payload.completed_at;
            turn.duration_ms = payload.duration_ms;
        };
        if let Some(turn_id) = payload.turn_id.as_deref() {
            if let Some(turn) = self.current_turn.as_mut().filter(|turn| turn.id == turn_id) {
                apply_abort(turn);
                interrupt_builtin_calls(&mut turn.items);
                return;
            }

            if let Some(turn) = self.turns.iter_mut().find(|turn| turn.id == turn_id) {
                turn.status = TurnStatus::Interrupted;
                turn.completed_at = payload.completed_at;
                turn.duration_ms = payload.duration_ms;
                interrupt_builtin_calls(&mut turn.items);
                return;
            }
        }

        if let Some(turn) = self.current_turn.as_mut() {
            apply_abort(turn);
        }
    }

    pub(super) fn handle_turn_started(&mut self, payload: &TurnStartedEvent) {
        if let Some(turn) = self
            .current_turn
            .as_mut()
            .filter(|turn| turn.id == payload.turn_id && !turn.opened_explicitly)
        {
            turn.status = TurnStatus::InProgress;
            turn.started_at = payload.started_at;
            turn.opened_explicitly = true;
            turn.turn_id_bound = true;
            self.bind_pending_checkpoint_compaction_to_turn(&payload.turn_id);
            return;
        }

        self.finish_current_turn();
        self.current_turn = Some(
            self.new_turn(Some(payload.turn_id.clone()))
                .with_status(TurnStatus::InProgress)
                .with_started_at(payload.started_at)
                .opened_explicitly(),
        );
        self.bind_pending_checkpoint_compaction_to_turn(&payload.turn_id);
    }

    pub(super) fn handle_turn_context(&mut self, payload: &TurnContextItem) {
        let Some(turn_id) = payload
            .turn_id
            .as_ref()
            .filter(|turn_id| !turn_id.is_empty())
        else {
            return;
        };

        if let Some(turn) = self
            .current_turn
            .as_mut()
            .filter(|turn| turn.id == *turn_id)
        {
            turn.turn_id_bound = true;
            self.bind_pending_checkpoint_compaction_to_turn(turn_id);
            return;
        }

        if self.current_turn.as_ref().is_some_and(|turn| {
            !turn.opened_explicitly
                && (turn.items.is_empty()
                    || turn.has_only_injected_context()
                    || (!turn.saw_context_compacted_event
                        && turn.has_only_compaction_display_items()))
        }) {
            let previous_turn_id = {
                let turn = self.current_turn.as_mut().expect("current turn exists");
                let previous_turn_id = std::mem::replace(&mut turn.id, turn_id.clone());
                turn.turn_id_bound = true;
                previous_turn_id
            };
            self.rebind_compaction_state(&previous_turn_id, turn_id);
            self.bind_pending_checkpoint_compaction_to_turn(turn_id);
            return;
        }

        self.finish_current_turn();
        self.current_turn = Some(self.new_turn(Some(turn_id.clone())));
        self.bind_pending_checkpoint_compaction_to_turn(turn_id);
    }

    fn bind_pending_checkpoint_compaction_to_turn(&mut self, turn_id: &str) {
        if let Some(pending) = self.pending_checkpoint_compaction.as_mut()
            && pending.turn_id.is_none()
        {
            pending.turn_id = Some(turn_id.to_string());
        }
    }

    pub(super) fn handle_turn_complete(&mut self, payload: &TurnCompleteEvent) {
        let mark_completed = |turn: &mut PendingTurn| {
            if matches!(turn.status, TurnStatus::Completed | TurnStatus::InProgress) {
                turn.status = TurnStatus::Completed;
            }
            turn.completed_at = payload.completed_at;
            turn.duration_ms = payload.duration_ms;
        };

        if let Some(current_turn) = self
            .current_turn
            .as_mut()
            .filter(|turn| turn.id == payload.turn_id)
        {
            mark_completed(current_turn);
            self.finish_current_turn();
            return;
        }

        if let Some(turn) = self
            .turns
            .iter_mut()
            .find(|turn| turn.id == payload.turn_id)
        {
            if matches!(turn.status, TurnStatus::Completed | TurnStatus::InProgress) {
                turn.status = TurnStatus::Completed;
            }
            turn.completed_at = payload.completed_at;
            turn.duration_ms = payload.duration_ms;
            return;
        }

        if let Some(current_turn) = self.current_turn.as_mut() {
            mark_completed(current_turn);
            self.finish_current_turn();
        }
    }

    pub(super) fn handle_compacted(&mut self, payload: &CompactedItem) {
        self.pending_checkpoint_compaction = None;
        self.pending_compact_summary_echo = compact_summary_response_item(payload);
        let summary = compact_summary(payload);
        let turn_id = self.ensure_turn().id.clone();
        let committed_compaction_id = self
            .committed_compaction_id_for_turn(&turn_id)
            .map(str::to_string);
        let pending_id = self.take_pending_context_compaction_id(&turn_id);
        let starts_new_boundary = pending_id
            .as_deref()
            .is_some_and(|id| committed_compaction_id.as_deref() != Some(id));
        let existing_id = self.ensure_turn().items.iter().rev().find_map(|item| {
            matches!(item, ThreadItem::ContextCompaction { .. }).then(|| item.id().to_string())
        });
        let id = pending_id
            .or(existing_id)
            .unwrap_or_else(|| self.next_item_id());
        let turn = self.ensure_turn();
        let superseded_item_ids = commit_compaction_display_pair(
            &mut turn.items,
            id.clone(),
            summary,
            committed_compaction_id.as_deref(),
            starts_new_boundary,
        );
        turn.saw_compaction = true;
        self.record_compaction_boundary(turn_id, id, superseded_item_ids);
    }

    pub(super) fn handle_context_compaction_completed(&mut self, payload: &ItemCompletedEvent) {
        let protocol::items::TurnItem::ContextCompaction(compaction) = &payload.item else {
            return;
        };
        if self.item_was_superseded_by_compaction(&payload.turn_id, &compaction.id) {
            tracing::warn!(
                turn_id = payload.turn_id,
                item_id = compaction.id,
                "dropping superseded compaction completion"
            );
            return;
        }
        let completes_pending_attempt = self
            .pending_context_compaction
            .as_ref()
            .is_some_and(|(turn_id, id)| turn_id == &payload.turn_id && id == &compaction.id);
        if completes_pending_attempt {
            self.pending_context_compaction = None;
        }
        if self.rolled_back_turn_ids.contains(&payload.turn_id) {
            tracing::warn!(
                turn_id = payload.turn_id,
                item_id = compaction.id,
                "dropping compaction completion for a rolled-back turn"
            );
            return;
        }
        if self
            .current_turn
            .as_ref()
            .is_some_and(|turn| turn.id == payload.turn_id)
        {
            let committed_compaction_id = self
                .committed_compaction_id_for_turn(&payload.turn_id)
                .map(str::to_string);
            let starts_new_boundary = completes_pending_attempt
                && committed_compaction_id.as_deref() != Some(compaction.id.as_str());
            let turn = self
                .current_turn
                .as_mut()
                .expect("matching current turn exists");
            let superseded_item_ids = commit_compaction_display_pair(
                &mut turn.items,
                compaction.id.clone(),
                compaction.summary.clone(),
                committed_compaction_id.as_deref(),
                starts_new_boundary,
            );
            stamp_compaction_pair(
                &mut turn.items,
                &compaction.id,
                Some(payload.completed_at_ms),
            );
            turn.saw_compaction = true;
            turn.saw_context_compacted_event = true;
            self.record_compaction_boundary(
                payload.turn_id.clone(),
                compaction.id.clone(),
                superseded_item_ids,
            );
            return;
        }

        if let Some(turn_index) = self
            .turns
            .iter()
            .position(|turn| turn.id == payload.turn_id)
        {
            let can_update_latest_boundary =
                self.can_update_latest_compaction_boundary(&payload.turn_id);
            let committed_compaction_id = self
                .committed_compaction_id_for_turn(&payload.turn_id)
                .map(str::to_string);
            let starts_new_boundary = completes_pending_attempt
                && committed_compaction_id.as_deref() != Some(compaction.id.as_str());
            let turn = &mut self.turns[turn_index];
            let superseded_item_ids = commit_compaction_display_pair(
                &mut turn.items,
                compaction.id.clone(),
                compaction.summary.clone(),
                committed_compaction_id.as_deref(),
                starts_new_boundary,
            );
            stamp_compaction_pair(
                &mut turn.items,
                &compaction.id,
                Some(payload.completed_at_ms),
            );
            if can_update_latest_boundary {
                self.record_compaction_boundary(
                    payload.turn_id.clone(),
                    compaction.id.clone(),
                    superseded_item_ids,
                );
            }
            return;
        }

        if self.current_turn.as_ref().is_some_and(|turn| {
            !turn.opened_explicitly
                && !turn.turn_id_bound
                && turn.saw_compaction
                && turn.has_only_compaction_display_items()
        }) {
            let previous_turn_id = {
                let turn = self.current_turn.as_mut().expect("current turn exists");
                let previous_turn_id = std::mem::replace(&mut turn.id, payload.turn_id.clone());
                turn.turn_id_bound = true;
                previous_turn_id
            };
            self.rebind_compaction_state(&previous_turn_id, &payload.turn_id);
            let committed_compaction_id = self
                .committed_compaction_id_for_turn(&payload.turn_id)
                .map(str::to_string);
            let starts_new_boundary = completes_pending_attempt
                && committed_compaction_id.as_deref() != Some(compaction.id.as_str());
            let turn = self.current_turn.as_mut().expect("current turn exists");
            let superseded_item_ids = commit_compaction_display_pair(
                &mut turn.items,
                compaction.id.clone(),
                compaction.summary.clone(),
                committed_compaction_id.as_deref(),
                starts_new_boundary,
            );
            stamp_compaction_pair(
                &mut turn.items,
                &compaction.id,
                Some(payload.completed_at_ms),
            );
            self.record_compaction_boundary(
                payload.turn_id.clone(),
                compaction.id.clone(),
                superseded_item_ids,
            );
            return;
        }

        if self.current_turn.as_ref().is_some_and(|turn| {
            !turn.opened_explicitly
                && turn.turn_id_bound
                && turn
                    .items
                    .iter()
                    .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
        }) {
            tracing::warn!(
                turn_id = payload.turn_id,
                item_id = compaction.id,
                "dropping stale compaction completion while a different compact turn is bound"
            );
            return;
        }

        let target_turn_id = if payload.turn_id.is_empty() {
            self.ensure_turn().id.clone()
        } else {
            payload.turn_id.clone()
        };
        let mut compaction_item = ThreadItem::ContextCompaction {
            id: compaction.id.clone(),
            summary: None,
            created_at_ms: None,
        };
        // Route through the shared setter so a legacy 0 timestamp stays unknown
        // (consistent with every other item clock).
        compaction_item.set_created_at_ms_if_absent(Some(payload.completed_at_ms));
        let inserted =
            self.upsert_item_in_turn_id_or_create_strict(&target_turn_id, compaction_item);
        if !inserted {
            return;
        }
        if let Some(summary) = compaction.summary.clone() {
            let mut summary_item = compaction_summary_item(&compaction.id, summary);
            summary_item.set_created_at_ms_if_absent(Some(payload.completed_at_ms));
            self.upsert_item_in_turn_id_or_create_strict(&target_turn_id, summary_item);
        }
        self.record_compaction_boundary(target_turn_id, compaction.id.clone(), std::iter::empty());
    }

    pub(super) fn handle_thread_rollback(&mut self, payload: &ThreadRolledBackEvent) {
        self.finish_current_turn();

        let n = usize::try_from(payload.num_turns).unwrap_or(usize::MAX);
        let keep_len = self.turns.len().saturating_sub(n);
        self.rolled_back_turn_ids
            .extend(self.turns[keep_len..].iter().map(|turn| turn.id.clone()));
        self.turns.truncate(keep_len);

        let item_count: usize = self.turns.iter().map(|t| t.items.len()).sum();
        self.next_item_index = i64::try_from(item_count.saturating_add(1)).unwrap_or(i64::MAX);
    }
}

fn interrupt_builtin_calls(items: &mut [ThreadItem]) {
    for item in items {
        if let ThreadItem::BuiltinToolCall { status, output, .. } = item
            && *status == DynamicToolCallStatus::InProgress
        {
            *status = DynamicToolCallStatus::Failed;
            *output = Some(serde_json::json!({
                "code": "tool-call-interrupted",
                "error": "Tool call interrupted; execution outcome unknown."
            }));
        }
    }
}

fn replace_latest_context_compaction(
    items: &mut Vec<ThreadItem>,
    compaction_id: String,
    summary: Option<String>,
) -> bool {
    let Some(index) = items
        .iter()
        .rposition(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
    else {
        return false;
    };
    upsert_compaction_display_pair(items, index, compaction_id, summary);
    true
}

fn append_compaction_display_pair(
    items: &mut Vec<ThreadItem>,
    compaction_id: String,
    summary: Option<String>,
) {
    let compaction_index = items.len();
    items.push(ThreadItem::ContextCompaction {
        id: compaction_id.clone(),
        summary: None,
        created_at_ms: None,
    });
    upsert_compaction_display_pair(items, compaction_index, compaction_id, summary);
}

/// Stamp the compaction marker and its summary message with the compaction's
/// own completion time so replayed compaction rows keep a stable clock.
fn stamp_compaction_pair(items: &mut [ThreadItem], compaction_id: &str, at_ms: Option<i64>) {
    let Some(at_ms) = at_ms else {
        return;
    };
    let summary_id = format!("{compaction_id}:summary");
    for item in items.iter_mut() {
        let is_pair_member = match item {
            ThreadItem::ContextCompaction { id, .. } => id == compaction_id,
            ThreadItem::AgentMessage { id, .. } => id == &summary_id,
            _ => false,
        };
        if is_pair_member {
            item.set_created_at_ms_if_absent(Some(at_ms));
        }
    }
}

fn commit_compaction_display_pair(
    items: &mut Vec<ThreadItem>,
    compaction_id: String,
    summary: Option<String>,
    committed_compaction_id: Option<&str>,
    starts_new_boundary: bool,
) -> Vec<String> {
    let latest_compaction_index = items
        .iter()
        .rposition(|item| matches!(item, ThreadItem::ContextCompaction { .. }));
    let extends_committed_boundary = !starts_new_boundary
        && latest_compaction_index == Some(0)
        && matches!(
            (items.first(), committed_compaction_id),
            (
                Some(ThreadItem::ContextCompaction { id, .. }),
                Some(committed_compaction_id)
            ) if id == committed_compaction_id
        );
    let superseded_item_ids = items
        .iter()
        .filter(|item| item.id() != compaction_id)
        .map(|item| item.id().to_string())
        .collect::<Vec<_>>();

    if !replace_latest_context_compaction(items, compaction_id.clone(), summary.clone()) {
        append_compaction_display_pair(items, compaction_id.clone(), summary);
    }
    if extends_committed_boundary {
        return Vec::new();
    }

    let summary_id = format!("{compaction_id}:summary");
    let marker = items
        .iter()
        .rfind(|item| {
            matches!(
                item,
                ThreadItem::ContextCompaction { id, .. } if id == &compaction_id
            )
        })
        .cloned()
        .expect("committed compaction marker exists");
    let summary = items
        .iter()
        .find(|item| {
            matches!(
                item,
                ThreadItem::AgentMessage { id, .. } if id == &summary_id
            )
        })
        .cloned();
    items.clear();
    items.push(marker);
    if let Some(summary) = summary {
        items.push(summary);
    }
    superseded_item_ids
}

fn compaction_summary_item(compaction_id: &str, summary: String) -> ThreadItem {
    ThreadItem::AgentMessage {
        id: format!("{compaction_id}:summary"),
        text: summary,
        phase: None,
        memory_citation: None,
        created_at_ms: None,
    }
}

fn upsert_compaction_display_pair(
    items: &mut Vec<ThreadItem>,
    compaction_index: usize,
    compaction_id: String,
    summary: Option<String>,
) {
    let previous_id = items[compaction_index].id().to_string();
    let previous_summary_id = format!("{previous_id}:summary");
    let summary_id = format!("{compaction_id}:summary");
    let previous_summary = match &items[compaction_index] {
        ThreadItem::ContextCompaction { summary, .. } => summary.clone(),
        _ => None,
    }
    .or_else(|| {
        items.iter().find_map(|item| match item {
            ThreadItem::AgentMessage { id, text, .. }
                if id == &previous_summary_id || id == &summary_id =>
            {
                Some(text.clone())
            }
            _ => None,
        })
    });

    items[compaction_index] = ThreadItem::ContextCompaction {
        id: compaction_id.clone(),
        summary: None,
        created_at_ms: None,
    };
    items.retain(|item| {
        !matches!(
            item,
            ThreadItem::AgentMessage { id, .. }
                if id == &previous_summary_id || id == &summary_id
        )
    });

    let Some(summary) = prefer_compaction_summary(summary, previous_summary) else {
        return;
    };
    let marker_index = items
        .iter()
        .rposition(|item| {
            matches!(
                item,
                ThreadItem::ContextCompaction { id, .. } if id == &compaction_id
            )
        })
        .expect("compaction marker remains after summary normalization");
    items.insert(
        marker_index + 1,
        ThreadItem::AgentMessage {
            id: summary_id,
            text: summary,
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        },
    );
}

fn prefer_compaction_summary(incoming: Option<String>, existing: Option<String>) -> Option<String> {
    let incoming = incoming.filter(|summary| !summary.trim().is_empty());
    let existing = existing.filter(|summary| !summary.trim().is_empty());
    match (existing, incoming) {
        (None, incoming) => incoming,
        (existing, None) => existing,
        (Some(existing), Some(incoming)) => {
            if existing != incoming && existing.starts_with(&incoming) {
                Some(existing)
            } else {
                Some(incoming)
            }
        }
    }
}

fn compact_summary_response_item(compacted: &CompactedItem) -> Option<ResponseItem> {
    compact_summary(compacted)?;
    Some(compacted.clone().into())
}

fn compact_summary(compacted: &CompactedItem) -> Option<String> {
    let summary = compacted.message.trim();
    if summary.is_empty() {
        return None;
    }
    Some(summary.to_string())
}

fn is_checkpoint_compaction_prompt(item: &ResponseItem) -> bool {
    let ResponseItem::Message { role, content, .. } = item else {
        return false;
    };
    if role != "developer" {
        return false;
    }
    content.iter().any(|content| match content {
        ContentItem::InputText { text } | ContentItem::OutputText { text } => {
            text.contains("CONTEXT CHECKPOINT COMPACTION")
        }
        _ => false,
    })
}
