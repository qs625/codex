use app_server_protocol::ThreadItem;
use app_server_protocol::Turn;
use app_server_protocol::TurnError;
use app_server_protocol::TurnItemsView;
use app_server_protocol::TurnStatus;

pub(super) fn upsert_turn_item(items: &mut Vec<ThreadItem>, mut item: ThreadItem) {
    if let Some(existing_item) = items
        .iter_mut()
        .find(|existing_item| existing_item.id() == item.id())
    {
        if preserves_compaction_boundary_identity(existing_item, &item) {
            return;
        }
        if matches!(
            (&*existing_item, &item),
            (
                ThreadItem::BuiltinToolCall { status, .. },
                ThreadItem::BuiltinToolCall { status: next_status, .. },
            ) if *status != app_server_protocol::DynamicToolCallStatus::InProgress
                && *next_status == app_server_protocol::DynamicToolCallStatus::InProgress
        ) {
            return;
        }
        if matches!(
            (&*existing_item, &item),
            (
                ThreadItem::ImageGeneration { status, .. },
                ThreadItem::ImageGeneration {
                    status: next_status,
                    ..
                },
            ) if is_terminal_image_generation_status(status) && next_status == "inProgress"
        ) {
            return;
        }
        match (&*existing_item, &mut item) {
            (
                ThreadItem::BuiltinToolCall {
                    started_at_ms: old, ..
                },
                ThreadItem::BuiltinToolCall {
                    started_at_ms: next,
                    ..
                },
            )
            | (
                ThreadItem::EventDrivenToolCall {
                    started_at_ms: old, ..
                },
                ThreadItem::EventDrivenToolCall {
                    started_at_ms: next,
                    ..
                },
            ) => {
                *next = old.or(*next);
            }
            _ => {}
        }
        // Keep an item's own clock across re-upserts: a later lifecycle event
        // without a timestamp must not erase the time recorded on the first
        // occurrence.
        if item.created_at_ms().is_none() {
            item.set_created_at_ms_if_absent(existing_item.created_at_ms());
        }
        *existing_item = item;
        return;
    }
    items.push(item);
}

fn preserves_compaction_boundary_identity(existing: &ThreadItem, next: &ThreadItem) -> bool {
    matches!(
        (existing, next),
        (
            ThreadItem::InjectedContext {
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                ..
            },
            ThreadItem::InjectedContext {
                kind: Some(protocol::items::InjectedContextKind::Initialization),
                ..
            },
        )
    )
}

fn is_terminal_image_generation_status(status: &str) -> bool {
    matches!(status, "completed" | "failed")
}

pub(super) struct PendingTurn {
    pub(super) id: String,
    pub(super) items: Vec<ThreadItem>,
    pub(super) error: Option<TurnError>,
    pub(super) status: TurnStatus,
    pub(super) started_at: Option<i64>,
    pub(super) completed_at: Option<i64>,
    pub(super) duration_ms: Option<i64>,
    /// True when this turn originated from an explicit `turn_started`/`turn_complete`
    /// boundary, so we preserve it even if it has no renderable items.
    pub(super) opened_explicitly: bool,
    /// True once the temporary replay turn has been bound to a persisted runtime turn id.
    /// Only unbound turns may adopt an id from a later turn-scoped item.
    pub(super) turn_id_bound: bool,
    /// True when this turn includes a persisted `RolloutItem::Compacted`, which
    /// should keep the turn from being dropped even without normal items.
    pub(super) saw_compaction: bool,
    /// True after an explicit `ContextCompacted` event has confirmed the display
    /// compaction boundary for this pending turn.
    pub(super) saw_context_compacted_event: bool,
}

impl PendingTurn {
    pub(super) fn has_only_injected_context(&self) -> bool {
        !self.items.is_empty()
            && self
                .items
                .iter()
                .all(|item| matches!(item, ThreadItem::InjectedContext { .. }))
    }

    pub(super) fn has_only_compaction_display_items(&self) -> bool {
        match self.items.as_slice() {
            [ThreadItem::ContextCompaction { .. }] => true,
            [
                ThreadItem::ContextCompaction { id, .. },
                ThreadItem::AgentMessage { id: summary_id, .. },
            ] => summary_id == &format!("{id}:summary"),
            _ => false,
        }
    }

    pub(super) fn opened_explicitly(mut self) -> Self {
        self.opened_explicitly = true;
        self.turn_id_bound = true;
        self
    }

    pub(super) fn with_status(mut self, status: TurnStatus) -> Self {
        self.status = status;
        self
    }

    pub(super) fn with_started_at(mut self, started_at: Option<i64>) -> Self {
        self.started_at = started_at;
        self
    }
}

impl From<PendingTurn> for Turn {
    fn from(value: PendingTurn) -> Self {
        Self {
            id: value.id,
            items: value.items.into(),
            items_view: TurnItemsView::Full,
            error: value.error,
            status: value.status,
            started_at: value.started_at,
            completed_at: value.completed_at,
            duration_ms: value.duration_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_generation(status: &str) -> ThreadItem {
        ThreadItem::ImageGeneration {
            id: "image-1".to_string(),
            status: status.to_string(),
            arguments: serde_json::Value::Null,
            revised_prompt: None,
            result: String::new(),
            saved_path: None,
            image_url: None,
        }
    }

    fn injected_context(kind: protocol::items::InjectedContextKind) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: "context-1".to_string(),
            kind: Some(kind),
            injection_reason: None,
            title: "Context".to_string(),
            preview: String::new(),
            sections: Vec::new(),
        }
    }

    #[test]
    fn non_terminal_image_generation_status_can_advance_to_in_progress() {
        for existing_status in ["", "queued"] {
            let mut items = vec![image_generation(existing_status)];

            upsert_turn_item(&mut items, image_generation("inProgress"));

            assert!(matches!(
                items.as_slice(),
                [ThreadItem::ImageGeneration { status, .. }] if status == "inProgress"
            ));
        }
    }

    #[test]
    fn compaction_boundary_wins_same_id_conflicts_in_both_orders() {
        for mut items in [
            vec![injected_context(
                protocol::items::InjectedContextKind::CompactionBoundary,
            )],
            vec![injected_context(
                protocol::items::InjectedContextKind::Initialization,
            )],
        ] {
            let next_kind = if matches!(
                &items[0],
                ThreadItem::InjectedContext {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                }
            ) {
                protocol::items::InjectedContextKind::Initialization
            } else {
                protocol::items::InjectedContextKind::CompactionBoundary
            };
            upsert_turn_item(&mut items, injected_context(next_kind));

            assert!(matches!(
                items.as_slice(),
                [ThreadItem::InjectedContext {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                }]
            ));
        }
    }
}

impl From<&PendingTurn> for Turn {
    fn from(value: &PendingTurn) -> Self {
        Self {
            id: value.id.clone(),
            items: value.items.clone().into(),
            items_view: TurnItemsView::Full,
            error: value.error.clone(),
            status: value.status.clone(),
            started_at: value.started_at,
            completed_at: value.completed_at,
            duration_ms: value.duration_ms,
        }
    }
}
