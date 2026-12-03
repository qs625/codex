use app_server_protocol::PatchApplyStatus;
use app_server_protocol::ThreadItem;
pub use app_server_protocol::build_item_from_guardian_event;
use app_server_protocol::convert_patch_changes;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::PatchApplyBeginEvent;
use protocol::protocol::PatchApplyEndEvent;

pub(crate) fn build_file_change_approval_request_item(
    payload: &ApplyPatchApprovalRequestEvent,
) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.effective_display_item_id().to_string(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
        created_at_ms: None,
    }
}

pub(crate) fn build_file_change_begin_item(payload: &PatchApplyBeginEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
        created_at_ms: None,
    }
}

pub(crate) fn build_file_change_end_item(payload: &PatchApplyEndEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: (&payload.status).into(),
        created_at_ms: None,
    }
}
