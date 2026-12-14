use context_manager::content_items_to_text;
use context_manager::insert_initial_context_before_last_real_user_or_summary;
use context_manager::is_legacy_compaction_warning_message;
use protocol::items::TurnItem;
use protocol::models::ResponseItem;

use crate::parse_turn_item;

pub fn process_remote_compacted_history(
    mut compacted_history: Vec<ResponseItem>,
    initial_context: Vec<ResponseItem>,
) -> Vec<ResponseItem> {
    compacted_history.retain(should_keep_remote_compacted_history_item);
    insert_initial_context_before_last_real_user_or_summary(
        compacted_history,
        initial_context,
        /*summary_prefix*/ None,
    )
}

/// Returns whether an item from remote compaction output should be preserved.
///
/// Called while processing the model-provided compacted transcript, before fresh
/// canonical context from the current session is appended.
pub fn should_keep_remote_compacted_history_item(item: &ResponseItem) -> bool {
    match item {
        ResponseItem::Message { role, .. } if role == "developer" => false,
        ResponseItem::Message { role, content, .. } if role == "user" => {
            match parse_turn_item(item) {
                Some(TurnItem::UserMessage(user)) => {
                    !is_legacy_compaction_warning_message(&user.message())
                }
                Some(TurnItem::HookPrompt(_)) => !content_items_to_text(content)
                    .as_deref()
                    .is_some_and(is_legacy_compaction_warning_message),
                _ => false,
            }
        }
        ResponseItem::Message { role, .. } if role == "assistant" => true,
        ResponseItem::Message { .. } => false,
        ResponseItem::InterAgentCommunication { .. } => true,
        ResponseItem::McpInput { .. } => true,
        ResponseItem::Compaction { .. } | ResponseItem::ContextCompaction { .. } => true,
        ResponseItem::Reasoning { .. }
        | ResponseItem::LocalShellCall { .. }
        | ResponseItem::FunctionCall { .. }
        | ResponseItem::ToolSearchCall { .. }
        | ResponseItem::FunctionCallOutput { .. }
        | ResponseItem::ToolSearchOutput { .. }
        | ResponseItem::CustomToolCall { .. }
        | ResponseItem::CustomToolCallOutput { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. }
        | ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::WorkflowRunProgress { .. }
        | ResponseItem::CodeModeCellNotification { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::ThreadGoalUpdate { .. }
        | ResponseItem::ModelContextQuarantine { .. }
        | ResponseItem::Other => false,
    }
}
