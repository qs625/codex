use super::*;

pub(super) fn environment_selection_error_message(err: ProtocolErr) -> String {
    match err {
        ProtocolErr::InvalidRequest(message) => message,
        err => err.to_string(),
    }
}

pub(super) fn thread_closing_error(thread_id: ThreadId) -> JSONRPCErrorError {
    invalid_request(format!(
        "thread {thread_id} is closing; retry after the thread is closed"
    ))
}

pub(super) fn thread_closing_resume_error(thread_id: ThreadId) -> JSONRPCErrorError {
    invalid_request(format!(
        "thread {thread_id} is closing; retry thread/resume after the thread is closed"
    ))
}

pub(super) fn thread_not_found_error(thread_id: ThreadId) -> JSONRPCErrorError {
    invalid_request(format!("thread not found: {thread_id}"))
}

pub(super) fn invalid_cursor_error(cursor: &str) -> JSONRPCErrorError {
    invalid_request(format!("invalid cursor: {cursor}"))
}

pub(super) fn parse_thread_id(raw: &str) -> Result<ThreadId, JSONRPCErrorError> {
    ThreadId::from_string(raw).map_err(|err| invalid_request(format!("invalid thread id: {err}")))
}

pub(super) fn permissions_sandbox_conflict_error() -> JSONRPCErrorError {
    invalid_request("`permissions` cannot be combined with `sandbox`")
}

pub(super) fn thread_archived_error(thread_id: ThreadId) -> JSONRPCErrorError {
    invalid_request(format!("thread {thread_id} is archived"))
}

pub(super) fn thread_missing_history_error(thread_id: ThreadId) -> JSONRPCErrorError {
    internal_error(format!(
        "thread {thread_id} did not include persisted history"
    ))
}

pub(super) fn live_config_read_error(thread_id: ThreadId, err: impl std::fmt::Display) -> JSONRPCErrorError {
    internal_error(format!(
        "failed to read live config for thread {thread_id}: {err}"
    ))
}

pub(super) fn thread_read_error(err: impl std::fmt::Display) -> String {
    format!("failed to read thread: {err}")
}

pub(super) fn git_info_required_error() -> JSONRPCErrorError {
    invalid_request("gitInfo is required")
}

pub(super) fn git_info_empty_error() -> JSONRPCErrorError {
    invalid_request("gitInfo must include at least one field")
}

/// T69-61: waiting for the per-thread resume lock is bounded (same budget as
/// `turn/start`). Report the phase so a wedged holder is diagnosable from the
/// error alone instead of the caller hanging until the MCP client timeout.
pub(super) fn thread_resume_lock_timeout_error(
    thread_id: &str,
    phase: &str,
    timeout: std::time::Duration,
) -> JSONRPCErrorError {
    internal_error(format!(
        "timed out after {timeout:?} waiting for thread resume lock ({phase}) for thread {thread_id}"
    ))
}

/// T69-61: a request waited past the per-key serialization queue budget.
/// The request never ran, so retrying is safe once the queue drains.
pub(crate) fn serialization_queue_timeout_error(
    method: &str,
    timeout: std::time::Duration,
) -> JSONRPCErrorError {
    internal_error(format!(
        "timed out after {timeout:?} waiting in the request serialization queue ({method}); the request was not started"
    ))
}
