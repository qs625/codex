use super::*;

pub(super) fn project_thread_turn_items_view(turns: &mut [Turn], items_view: TurnItemsView) {
    for turn in turns {
        project_turn_items_view(turn, items_view);
    }
}

fn project_turn_items_view(turn: &mut Turn, items_view: TurnItemsView) {
    match items_view {
        TurnItemsView::NotLoaded => {
            turn.items.clear();
            turn.items_view = TurnItemsView::NotLoaded;
        }
        TurnItemsView::Summary => project_turn_summary_items_view(turn),
        TurnItemsView::Full => {
            turn.items_view = TurnItemsView::Full;
        }
    }
}

fn project_turn_summary_items_view(turn: &mut Turn) {
    let compaction_summary_ids = turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, .. } => Some(format!("{id}:summary")),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    let first_user_message_id = turn
        .items
        .iter()
        .find(|item| matches!(item, ThreadItem::UserMessage { .. }))
        .map(|item| item.id().to_string());
    let final_agent_message_id = turn
        .items
        .iter()
        .rev()
        .find(|item| matches!(item, ThreadItem::AgentMessage { .. }))
        .map(|item| item.id().to_string());
    let initial_injected_context_id = turn
        .items
        .iter()
        .find(|item| matches!(item, ThreadItem::InjectedContext { .. }))
        .map(|item| item.id().to_string());
    let include_injected_context =
        first_user_message_id.is_none() && final_agent_message_id.is_none();

    turn.items.retain(|item| match item {
        ThreadItem::ContextCompaction { .. } => true,
        ThreadItem::UserMessage { .. } => first_user_message_id
            .as_deref()
            .is_some_and(|id| id == item.id()),
        ThreadItem::AgentMessage { .. } => {
            compaction_summary_ids.contains(item.id())
                || (final_agent_message_id
                    .as_deref()
                    .is_some_and(|id| id == item.id())
                    && first_user_message_id.as_deref() != Some(item.id()))
        }
        ThreadItem::InjectedContext { .. } => {
            include_injected_context
                && initial_injected_context_id
                    .as_deref()
                    .is_some_and(|id| id == item.id())
        }
        _ => false,
    });
    turn.items_view = TurnItemsView::Summary;
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::InjectedContextSection;
    use app_server_protocol::UserInput;
    use utils_absolute_path::test_support::PathBufExt;

    fn turn(items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: "turn-1".to_string(),
            items: items.into(),
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::Completed,
            started_at: Some(1),
            completed_at: Some(2),
            duration_ms: Some(100),
        }
    }

    fn user_message(id: &str, text: &str) -> ThreadItem {
        ThreadItem::UserMessage {
            id: id.to_string(),
            content: vec![UserInput::Text {
                text: text.to_string(),
                text_elements: Vec::new(),
            }],
            model_input_provenance: None,
            created_at_ms: None,
        }
    }

    fn agent_message(id: &str, text: &str) -> ThreadItem {
        ThreadItem::AgentMessage {
            id: id.to_string(),
            text: text.to_string(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }
    }

    fn injected_context(id: &str, text: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.to_string(),
            kind: None,
            injection_reason: None,
            title: "Init Context".to_string(),
            preview: "Init Context".to_string(),
            sections: vec![InjectedContextSection {
                id: None,
                kind: "other".to_string(),
                channel: None,
                placement: None,
                order: None,
                label: "Instructions".to_string(),
                text: text.to_string(),
                structured: None,
            }],
        }
    }

    fn context_compaction(id: &str) -> ThreadItem {
        ThreadItem::ContextCompaction {
            id: id.to_string(),
            summary: None,
            created_at_ms: None,
        }
    }

    fn command_item(id: &str) -> ThreadItem {
        ThreadItem::CommandExecution {
            id: id.to_string(),
            command: "cargo test".to_string(),
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            process_id: Some("process-1".to_string()),
            source: app_server_protocol::CommandExecutionSource::Agent,
            status: app_server_protocol::CommandExecutionStatus::Completed,
            notify_on: None,
            command_actions: vec![app_server_protocol::CommandAction::Unknown {
                command: "cargo test".to_string(),
            }],
            aggregated_output: Some("ok".to_string()),
            exit_code: Some(0),
            duration_ms: Some(100),
            created_at_ms: None,
        }
    }

    #[test]
    fn summary_keeps_first_user_and_final_agent_message() {
        let mut turns = vec![turn(vec![
            user_message("user-1", "start"),
            agent_message("agent-1", "first answer"),
            command_item("exec-1"),
            agent_message("agent-2", "final answer"),
        ])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::Summary);

        assert_eq!(turns[0].items_view, TurnItemsView::Summary);
        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["user-1", "agent-2"]
        );
    }

    #[test]
    fn summary_does_not_duplicate_same_user_and_agent_id() {
        let mut turns = vec![turn(vec![
            user_message("item-1", "user text"),
            agent_message("item-1", "agent text"),
        ])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::Summary);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["item-1"]
        );
        assert!(matches!(turns[0].items[0], ThreadItem::UserMessage { .. }));
    }

    #[test]
    fn summary_keeps_compaction_marker_and_its_typed_summary_message() {
        let mut turns = vec![turn(vec![
            context_compaction("compact-1"),
            agent_message("compact-1:summary", "compact summary"),
            agent_message("agent-2", "later answer"),
        ])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::Summary);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["compact-1", "compact-1:summary", "agent-2"]
        );
    }

    #[test]
    fn summary_falls_back_to_injected_context_without_messages() {
        let mut turns = vec![turn(vec![
            command_item("exec-1"),
            injected_context("ctx-1", "instructions"),
        ])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::Summary);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["ctx-1"]
        );
    }

    #[test]
    fn summary_keeps_context_compaction_pair() {
        let mut turns = vec![turn(vec![
            context_compaction("compact-1"),
            agent_message("compact-1:summary", "full compact summary"),
        ])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::Summary);

        assert_eq!(
            turns[0].items,
            vec![
                context_compaction("compact-1"),
                agent_message("compact-1:summary", "full compact summary"),
            ]
        );
    }

    #[test]
    fn not_loaded_clears_items_and_marks_view() {
        let mut turns = vec![turn(vec![user_message("user-1", "start")])];

        project_thread_turn_items_view(&mut turns, TurnItemsView::NotLoaded);

        assert!(turns[0].items.is_empty());
        assert_eq!(turns[0].items_view, TurnItemsView::NotLoaded);
    }

    #[test]
    fn full_preserves_items_and_marks_view() {
        let original_items = vec![user_message("user-1", "start"), command_item("exec-1")];
        let mut turns = vec![turn(original_items.clone())];
        turns[0].items_view = TurnItemsView::Summary;

        project_thread_turn_items_view(&mut turns, TurnItemsView::Full);

        assert_eq!(turns[0].items, original_items);
        assert_eq!(turns[0].items_view, TurnItemsView::Full);
    }
}
