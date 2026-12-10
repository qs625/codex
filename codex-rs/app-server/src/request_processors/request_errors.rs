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
