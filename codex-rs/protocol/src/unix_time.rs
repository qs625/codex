use std::time::SystemTime;
use std::time::UNIX_EPOCH;

/// Returns the current Unix timestamp in milliseconds.
pub fn now_unix_timestamp_ms() -> i64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}
