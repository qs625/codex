//! Reverse-scan helper for JSONL rollout files.
//!
//! Thread titles live only in SQLite (`threads.title`); the legacy
//! `session_index.jsonl` sidecar is no longer written or read. This module now
//! only provides the chunked reverse scan shared by rollout diagnostics (for
//! example, detecting an interrupted turn from the tail of a rollout file).

use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;

/// Reverse scans read the file in chunks this large. A single seek+read then
/// covers whole rollout lines far more often than the old 8 KiB chunks did,
/// which is what keeps the restart-recovery scan from paying one syscall per
/// 8 KiB and one `Vec::push` per byte.
const READ_CHUNK_SIZE: usize = 1024 * 1024;

#[cfg(test)]
thread_local! {
    static CHUNK_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LAST_BUFFER_LEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test-only: count one chunk read of a reverse scan.
#[cfg(test)]
pub(crate) fn record_chunk_read() {
    CHUNK_READS.with(|reads| reads.set(reads.get() + 1));
}

/// Test-only: read and reset the chunk-read counter.
#[cfg(test)]
pub(crate) fn take_chunk_reads() -> usize {
    CHUNK_READS.with(|reads| reads.replace(0))
}

/// Test-only: the read-buffer length chosen by the most recent reverse scan,
/// reset on read so a later assertion cannot observe a stale value.
#[cfg(test)]
pub(crate) fn take_last_buffer_len() -> usize {
    LAST_BUFFER_LEN.with(|len| len.replace(0))
}

pub(crate) fn scan_jsonl_from_end<T>(
    path: &Path,
    mut visit_line: impl FnMut(&[u8]) -> std::io::Result<Option<T>>,
) -> std::io::Result<Option<T>> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let mut pos = file_len;
    // Bytes of the line currently being assembled whose right-hand part was
    // already read from a higher offset. The left-hand part arrives in a later
    // (lower-offset) chunk, so `tail` is prepended to it until a newline closes
    // the line.
    let mut tail: Vec<u8> = Vec::new();
    // Size the read buffer to the file, capped at one chunk. Small rollout
    // files then allocate only what they need instead of a full chunk.
    let buf_len = usize::try_from(file_len.min(READ_CHUNK_SIZE as u64))
        .map_err(std::io::Error::other)?
        .max(1);
    #[cfg(test)]
    LAST_BUFFER_LEN.with(|len| len.set(buf_len));
    let mut buf = vec![0u8; buf_len];

    loop {
        if pos == 0 {
            // No more chunks: whatever remains in `tail` is the file's first line.
            if let Some(entry) = visit_nonempty_line(&tail, &mut visit_line)? {
                return Ok(Some(entry));
            }
            return Ok(None);
        }
        let read_size =
            usize::try_from(pos.min(READ_CHUNK_SIZE as u64)).map_err(std::io::Error::other)?;
        pos -= read_size as u64;
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut buf[..read_size])?;
        #[cfg(test)]
        record_chunk_read();
        let chunk = &buf[..read_size];

        let mut end = chunk.len();
        loop {
            match memchr::memrchr(b'\n', &chunk[..end]) {
                Some(newline) => {
                    // Bytes between `newline` and `end` are the left part of the
                    // current line; `tail` holds its right part.
                    let line = &chunk[newline + 1..end];
                    if let Some(entry) = visit_split_line(line, &mut tail, &mut visit_line)? {
                        return Ok(Some(entry));
                    }
                    end = newline;
                }
                None => {
                    // No newline left in this chunk: the remaining prefix joins
                    // the current line and will be completed by an earlier chunk.
                    let mut new_tail = Vec::with_capacity(end + tail.len());
                    new_tail.extend_from_slice(&chunk[..end]);
                    new_tail.extend_from_slice(&tail);
                    tail = new_tail;
                    break;
                }
            }
        }
    }
}

/// Visit the line formed by `left` followed by `tail`, then clear `tail`.
fn visit_split_line<T>(
    left: &[u8],
    tail: &mut Vec<u8>,
    visit_line: &mut impl FnMut(&[u8]) -> std::io::Result<Option<T>>,
) -> std::io::Result<Option<T>> {
    if tail.is_empty() {
        return visit_nonempty_line(left, visit_line);
    }
    let mut line = Vec::with_capacity(left.len() + tail.len());
    line.extend_from_slice(left);
    line.extend_from_slice(tail);
    tail.clear();
    visit_nonempty_line(&line, visit_line)
}

/// Call `visit_line`, but skip empty lines. The original reverse scan never
/// invoked the visitor for an empty line (e.g. the one after a trailing
/// newline), so callers observe the same sequence.
fn visit_nonempty_line<T>(
    line: &[u8],
    visit_line: &mut impl FnMut(&[u8]) -> std::io::Result<Option<T>>,
) -> std::io::Result<Option<T>> {
    if line.is_empty() {
        return Ok(None);
    }
    visit_line(line)
}

/// Returns whether the most recent turn boundary is a durable interruption
/// (app/runtime shutdown). Reads the rollout backwards to that boundary.
pub fn latest_turn_was_interrupted(path: &Path) -> std::io::Result<bool> {
    #[derive(serde::Deserialize)]
    struct Record {
        #[serde(rename = "type")]
        kind: String,
        payload: Option<Event>,
    }
    #[derive(serde::Deserialize)]
    struct Event {
        #[serde(rename = "type")]
        kind: Option<String>,
        reason: Option<serde_json::Value>,
        turn_id: Option<serde_json::Value>,
    }
    // Only parse payload headers for event records. Other record payloads may
    // have a different shape and can contain large model or tool output.
    #[derive(serde::Deserialize)]
    struct Header {
        #[serde(rename = "type")]
        kind: String,
    }
    scan_jsonl_from_end(path, |line| {
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        let Ok(header) = serde_json::from_slice::<Header>(line) else {
            return Ok(Some(false));
        };
        if header.kind != "event_msg" {
            return Ok(None);
        }
        let Ok(Record { kind, payload: Some(event) }) = serde_json::from_slice::<Record>(line) else {
            return Ok(Some(false));
        };
        debug_assert_eq!(kind, "event_msg");
        match event.kind.as_deref() {
            Some("turn_aborted") => Ok(Some(
                // Accept the pre-rename reason so an upgrade still recognizes a
                // turn interrupted by a runtime restart and offers recovery.
                matches!(
                    event.reason.as_ref().and_then(serde_json::Value::as_str),
                    Some("interrupted" | "runtime_restart_interrupted")
                ) && event
                    .turn_id
                    .as_ref()
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|id| !id.is_empty()),
            )),
            Some("task_started" | "turn_started" | "task_complete" | "turn_complete" | "thread_rolled_back") | None => Ok(Some(false)),
            Some(_) => Ok(None),
        }
    }).map(Option::unwrap_or_default)
}

#[cfg(test)]
#[path = "session_index_tests.rs"]
mod tests;
