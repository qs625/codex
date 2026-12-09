use protocol::ThreadId;
use std::fmt;

/// Result type returned by thread-store operations.
pub type ThreadStoreResult<T> = Result<T, ThreadStoreError>;

/// Error type shared by thread-store implementations.
#[derive(Debug)]
pub enum ThreadStoreError {
    /// The requested thread does not exist in this store.
    ThreadNotFound {
        /// Thread id requested by the caller.
        thread_id: ThreadId,
    },

    /// The caller supplied invalid request data.
    InvalidRequest {
        /// User-facing explanation of the invalid request.
        message: String,
    },

    /// The thread has no persisted rollout in this store.
    ///
    /// Distinct from [`ThreadStoreError::ThreadNotFound`]: the thread record
    /// exists but its rollout has not been materialized (or is not visible
    /// under the requested archived filter).
    RolloutNotFound {
        /// Thread id whose rollout is missing.
        thread_id: ThreadId,
    },

    /// The operation conflicted with current store state.
    Conflict {
        /// User-facing explanation of the conflict.
        message: String,
    },

    /// The store implementation does not support this operation yet.
    Unsupported {
        /// Stable operation name for callers that need to map unsupported operations.
        operation: &'static str,
    },

    /// Catch-all for implementation failures that do not fit a more specific category.
    Internal {
        /// User-facing explanation of the implementation failure.
        message: String,
    },
}

impl fmt::Display for ThreadStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ThreadNotFound { thread_id } => write!(f, "thread {thread_id} not found"),
            Self::InvalidRequest { message } => {
                write!(f, "invalid thread-store request: {message}")
            }
            Self::RolloutNotFound { thread_id } => {
                write!(f, "no rollout found for thread id {thread_id}")
            }
            Self::Conflict { message } => write!(f, "thread-store conflict: {message}"),
            Self::Unsupported { operation } => {
                write!(f, "thread-store unsupported operation: {operation}")
            }
            Self::Internal { message } => write!(f, "thread-store internal error: {message}"),
        }
    }
}

impl std::error::Error for ThreadStoreError {}

#[cfg(test)]
mod tests {
    use super::ThreadStoreError;
    use protocol::ThreadId;

    #[test]
    fn rollout_not_found_display_matches_legacy_message() {
        let thread_id = ThreadId::new();
        assert_eq!(
            ThreadStoreError::RolloutNotFound { thread_id }.to_string(),
            format!("no rollout found for thread id {thread_id}")
        );
    }
}
