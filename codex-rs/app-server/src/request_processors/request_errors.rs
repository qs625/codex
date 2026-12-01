use super::*;

pub(super) fn environment_selection_error_message(err: ProtocolErr) -> String {
    match err {
        ProtocolErr::InvalidRequest(message) => message,
        err => err.to_string(),
    }
}
