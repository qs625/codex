use super::ActivityItem;
use super::CommandExecutionActivity;
use super::ThreadHistoryBuilder;
use super::compat_items::build_file_change_approval_request_item;
use super::compat_items::build_file_change_begin_item;
use super::compat_items::build_file_change_end_item;
use super::compat_items::build_item_from_guardian_event;
use super::is_recoverable_command_source;
use super::support::convert_dynamic_tool_content_items;
use app_server_protocol::CommandExecutionStatus;
use app_server_protocol::DynamicToolCallStatus;
use app_server_protocol::McpToolCallError;
use app_server_protocol::McpToolCallResult;
use app_server_protocol::McpToolCallStatus;
use app_server_protocol::ThreadItem;
use app_server_protocol::WebSearchAction;
use app_server_protocol::build_command_execution_begin_item;
use app_server_protocol::build_command_execution_end_item;
use app_server_protocol::project_event_msg_item;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::DynamicToolCallResponseEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecCommandBeginEvent;
use protocol::protocol::ExecCommandEndEvent;
use protocol::protocol::ExecCommandOutputDeltaEvent;
use protocol::protocol::GuardianAssessmentEvent;
use protocol::protocol::GuardianAssessmentStatus;
use protocol::protocol::ImageGenerationBeginEvent;
use protocol::protocol::ImageGenerationEndEvent;
use protocol::protocol::McpToolCallBeginEvent;
use protocol::protocol::McpToolCallEndEvent;
use protocol::protocol::PatchApplyBeginEvent;
use protocol::protocol::PatchApplyEndEvent;
use protocol::protocol::ViewImageToolCallEvent;
use protocol::protocol::WebSearchBeginEvent;
use protocol::protocol::WebSearchEndEvent;

impl ThreadHistoryBuilder {
    pub(super) fn handle_projected_event_item(&mut self, event: &EventMsg) {
        let Some(projected) = project_event_msg_item(event) else {
            return;
        };
        let (turn_id, item) = projected.into_history_item();
        self.upsert_item_in_turn_id_or_create_strict(&turn_id, item);
    }

    /// Legacy `ItemCompleted(TurnItem::CollabAgentMessage)` for a child
    /// completion: the live stream emits it on the parent's turn while old
    /// rollouts recorded the child-completion submission id, so an unknown
    /// turn id folds into the active parent turn (see
    /// `upsert_collab_completion_in_turn_id_or_create`).
    pub(super) fn handle_projected_collab_completion(&mut self, event: &EventMsg) {
        let Some(projected) = project_event_msg_item(event) else {
            return;
        };
        let (turn_id, item) = projected.into_history_item();
        self.upsert_collab_completion_in_turn_id_or_create(&turn_id, item);
    }

    pub(super) fn handle_web_search_begin(&mut self, payload: &WebSearchBeginEvent) {
        let item = ThreadItem::WebSearch {
            id: payload.call_id.clone(),
            query: String::new(),
            action: None,
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_web_search_end(&mut self, payload: &WebSearchEndEvent) {
        // No persisted timestamp on this event; keep created_at_ms = None so
        // replay falls back to the turn clock instead of fabricating a time.
        let item = ThreadItem::WebSearch {
            id: payload.call_id.clone(),
            query: payload.query.clone(),
            action: Some(WebSearchAction::from(payload.action.clone())),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_exec_command_begin(&mut self, payload: &ExecCommandBeginEvent) {
        let mut item = build_command_execution_begin_item(payload);
        // Fallback clock while the command runs. Once the matching end event
        // arrives it carries `completed_at_ms`, which becomes the item's
        // created_at_ms; this start time only sticks if no end is ever seen.
        item.set_created_at_ms_if_absent(Some(payload.started_at_ms));
        if is_recoverable_command_source(payload.source) {
            self.command_activities.insert(
                payload.call_id.clone(),
                CommandExecutionActivity {
                    begin: ActivityItem {
                        index: self.current_rollout_index,
                        item: item.clone(),
                    },
                    end: None,
                },
            );
        }
        self.upsert_item_in_turn_id_or_create_strict(&payload.turn_id, item);
    }

    pub(super) fn handle_exec_command_output_delta(
        &mut self,
        _payload: &ExecCommandOutputDeltaEvent,
    ) {
    }

    pub(super) fn handle_exec_command_end(&mut self, payload: &ExecCommandEndEvent) {
        let mut item = build_command_execution_end_item(payload);
        // The completion time is authoritative; it overrides the begin's
        // started_at_ms so a finished command shows when it finished.
        item.set_created_at_ms_if_absent(Some(payload.completed_at_ms));
        if is_recoverable_command_source(payload.source)
            && let Some(activity) = self.command_activities.get_mut(&payload.call_id)
        {
            activity.end = Some(ActivityItem {
                index: self.current_rollout_index,
                item: item.clone(),
            });
        }
        self.upsert_item_in_turn_id_or_create_strict(&payload.turn_id, item);
    }

    pub(super) fn handle_guardian_assessment(&mut self, payload: &GuardianAssessmentEvent) {
        let status = match payload.status {
            GuardianAssessmentStatus::InProgress => CommandExecutionStatus::InProgress,
            GuardianAssessmentStatus::Denied | GuardianAssessmentStatus::Aborted => {
                CommandExecutionStatus::Declined
            }
            GuardianAssessmentStatus::TimedOut => CommandExecutionStatus::Failed,
            GuardianAssessmentStatus::Approved => return,
        };
        let Some(item) = build_item_from_guardian_event(payload, status) else {
            return;
        };
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_apply_patch_approval_request(
        &mut self,
        payload: &ApplyPatchApprovalRequestEvent,
    ) {
        let item = build_file_change_approval_request_item(payload);
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_patch_apply_begin(&mut self, payload: &PatchApplyBeginEvent) {
        let item = build_file_change_begin_item(payload);
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_patch_apply_end(&mut self, payload: &PatchApplyEndEvent) {
        // No persisted timestamp on this event; keep created_at_ms = None so
        // replay falls back to the turn clock instead of fabricating a time.
        let item = build_file_change_end_item(payload);
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_dynamic_tool_call_request(
        &mut self,
        payload: &protocol::dynamic_tools::DynamicToolCallRequest,
    ) {
        let mut item = ThreadItem::DynamicToolCall {
            id: payload.call_id.clone(),
            namespace: payload.namespace.clone(),
            tool: payload.tool.clone(),
            arguments: payload.arguments.clone(),
            status: DynamicToolCallStatus::InProgress,
            content_items: None,
            success: None,
            duration_ms: None,
            created_at_ms: None,
        };
        item.set_created_at_ms_if_absent(Some(payload.started_at_ms));
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_dynamic_tool_call_response(
        &mut self,
        payload: &DynamicToolCallResponseEvent,
    ) {
        let status = if payload.success {
            DynamicToolCallStatus::Completed
        } else {
            DynamicToolCallStatus::Failed
        };
        let duration_ms = i64::try_from(payload.duration.as_millis()).ok();
        let mut item = ThreadItem::DynamicToolCall {
            id: payload.call_id.clone(),
            namespace: payload.namespace.clone(),
            tool: payload.tool.clone(),
            arguments: payload.arguments.clone(),
            status,
            content_items: Some(convert_dynamic_tool_content_items(&payload.content_items)),
            success: Some(payload.success),
            duration_ms,
            created_at_ms: None,
        };
        item.set_created_at_ms_if_absent(Some(payload.completed_at_ms));
        if payload.turn_id.is_empty() {
            self.upsert_item_in_current_turn(item);
        } else {
            self.upsert_item_in_turn_id(&payload.turn_id, item);
        }
    }

    pub(super) fn handle_mcp_tool_call_begin(&mut self, payload: &McpToolCallBeginEvent) {
        let mut item = ThreadItem::McpToolCall {
            id: payload.call_id.clone(),
            server: payload.invocation.server.clone(),
            tool: payload.invocation.tool.clone(),
            status: McpToolCallStatus::InProgress,
            arguments: payload
                .invocation
                .arguments
                .clone()
                .unwrap_or(serde_json::Value::Null),
            mcp_app_resource_uri: payload.mcp_app_resource_uri.clone(),
            result: None,
            error: None,
            duration_ms: None,
            created_at_ms: None,
        };
        item.set_created_at_ms_if_absent(Some(payload.started_at_ms));
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_mcp_tool_call_end(&mut self, payload: &McpToolCallEndEvent) {
        let status = if payload.is_success() {
            McpToolCallStatus::Completed
        } else {
            McpToolCallStatus::Failed
        };
        let duration_ms = i64::try_from(payload.duration.as_millis()).ok();
        let (result, error) = match &payload.result {
            Ok(value) => (
                Some(Box::new(McpToolCallResult {
                    content: value.content.clone(),
                    structured_content: value.structured_content.clone(),
                    meta: value.meta.clone(),
                })),
                None,
            ),
            Err(message) => (
                None,
                Some(McpToolCallError {
                    message: message.clone(),
                }),
            ),
        };
        let mut item = ThreadItem::McpToolCall {
            id: payload.call_id.clone(),
            server: payload.invocation.server.clone(),
            tool: payload.invocation.tool.clone(),
            status,
            arguments: payload
                .invocation
                .arguments
                .clone()
                .unwrap_or(serde_json::Value::Null),
            mcp_app_resource_uri: payload.mcp_app_resource_uri.clone(),
            result,
            error,
            duration_ms,
            created_at_ms: None,
        };
        // The first known time wins: when the begin event already stamped the
        // item, `upsert_turn_item` carries that clock forward and the completion
        // must not shift it. Only a completion with no recorded begin in the
        // current turn (an end-only rollout) stamps the completed time.
        let has_recorded_begin = self.current_turn.as_ref().is_some_and(|turn| {
            turn.items.iter().any(|existing| {
                existing.id() == payload.call_id && existing.created_at_ms().is_some()
            })
        });
        if !has_recorded_begin {
            item.set_created_at_ms_if_absent(Some(payload.completed_at_ms));
        }
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_view_image_tool_call(&mut self, payload: &ViewImageToolCallEvent) {
        let item = ThreadItem::ImageView {
            id: payload.call_id.clone(),
            path: payload.path.clone(),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_image_generation_begin(&mut self, payload: &ImageGenerationBeginEvent) {
        let item = ThreadItem::ImageGeneration {
            id: payload.call_id.clone(),
            status: "inProgress".to_string(),
            arguments: payload.arguments.clone(),
            revised_prompt: None,
            result: String::new(),
            saved_path: None,
            image_url: None,
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_image_generation_end(&mut self, payload: &ImageGenerationEndEvent) {
        // No persisted timestamp on this event; keep created_at_ms = None so
        // replay falls back to the turn clock instead of fabricating a time.
        let item = ThreadItem::ImageGeneration {
            id: payload.call_id.clone(),
            status: payload.status.clone(),
            arguments: payload.arguments.clone(),
            revised_prompt: payload.revised_prompt.clone(),
            result: payload.result.clone(),
            saved_path: payload.saved_path.clone(),
            image_url: payload.image_url.clone(),
        };
        self.upsert_item_in_current_turn(item);
    }
}
