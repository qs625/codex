use app_server_protocol::CommandAction;
use app_server_protocol::CommandExecutionNotifyOn;
use app_server_protocol::CommandExecutionStatus;
use app_server_protocol::PatchApplyStatus;
use app_server_protocol::ThreadItem;
pub use app_server_protocol::build_item_from_guardian_event;
use app_server_protocol::convert_patch_changes;
use app_server_protocol::format_shell_command;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::ExecCommandBeginEvent;
use protocol::protocol::ExecCommandEndEvent;
use protocol::protocol::ExecCommandNotifyOn as CoreExecCommandNotifyOn;
use protocol::protocol::PatchApplyBeginEvent;
use protocol::protocol::PatchApplyEndEvent;

pub(crate) fn build_file_change_approval_request_item(
    payload: &ApplyPatchApprovalRequestEvent,
) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.effective_display_item_id().to_string(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
    }
}

pub(crate) fn build_file_change_begin_item(payload: &PatchApplyBeginEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
    }
}

pub(crate) fn build_file_change_end_item(payload: &PatchApplyEndEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: (&payload.status).into(),
    }
}

pub(crate) fn build_command_execution_begin_item(payload: &ExecCommandBeginEvent) -> ThreadItem {
    ThreadItem::CommandExecution {
        id: payload.call_id.clone(),
        command: format_shell_command(&payload.command),
        cwd: payload.cwd.clone(),
        process_id: payload.process_id.clone(),
        source: payload.source.into(),
        status: CommandExecutionStatus::InProgress,
        initial_wait_ms: payload
            .initial_wait_ms
            .and_then(|value| i64::try_from(value).ok()),
        notify_on: payload.notify_on.map(map_notify_on),
        command_actions: payload
            .parsed_cmd
            .iter()
            .cloned()
            .map(|parsed| CommandAction::from_core_with_cwd(parsed, &payload.cwd))
            .collect(),
        aggregated_output: None,
        exit_code: None,
        duration_ms: None,
    }
}

pub(crate) fn build_command_execution_end_item(payload: &ExecCommandEndEvent) -> ThreadItem {
    let aggregated_output = if payload.aggregated_output.is_empty() {
        None
    } else {
        Some(payload.aggregated_output.clone())
    };
    let duration_ms = i64::try_from(payload.duration.as_millis()).unwrap_or(i64::MAX);

    ThreadItem::CommandExecution {
        id: payload.call_id.clone(),
        command: format_shell_command(&payload.command),
        cwd: payload.cwd.clone(),
        process_id: payload.process_id.clone(),
        source: payload.source.into(),
        status: (&payload.status).into(),
        initial_wait_ms: payload
            .initial_wait_ms
            .and_then(|value| i64::try_from(value).ok()),
        notify_on: payload.notify_on.map(map_notify_on),
        command_actions: payload
            .parsed_cmd
            .iter()
            .cloned()
            .map(|parsed| CommandAction::from_core_with_cwd(parsed, &payload.cwd))
            .collect(),
        aggregated_output,
        exit_code: Some(payload.exit_code),
        duration_ms: Some(duration_ms),
    }
}

fn map_notify_on(value: CoreExecCommandNotifyOn) -> CommandExecutionNotifyOn {
    match value {
        CoreExecCommandNotifyOn::Output => CommandExecutionNotifyOn::Output,
        CoreExecCommandNotifyOn::Exit => CommandExecutionNotifyOn::Exit,
    }
}
