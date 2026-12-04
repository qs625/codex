use std::collections::HashMap;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
use std::path::PathBuf;

use protocol::ThreadId;
use protocol::protocol::SessionMetaLine;
use serde::Deserialize;
use serde::Serialize;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;

const SESSION_INDEX_FILE: &str = "session_index.jsonl";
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionIndexEntry {
    pub id: ThreadId,
    pub thread_name: String,
    pub updated_at: String,
}

/// Append a thread name update to the session index.
/// The index is append-only; the most recent entry wins when resolving names or ids.
pub async fn append_thread_name(
    codex_home: &Path,
    thread_id: ThreadId,
    name: &str,
) -> std::io::Result<()> {
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;

    let updated_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "unknown".to_string());
    let entry = SessionIndexEntry {
        id: thread_id,
        thread_name: name.to_string(),
        updated_at,
    };
    append_session_index_entry(codex_home, &entry).await
}

/// Append a raw session index entry to `session_index.jsonl`.
/// The file is append-only; consumers scan from the end to find the newest match.
pub async fn append_session_index_entry(
    codex_home: &Path,
    entry: &SessionIndexEntry,
) -> std::io::Result<()> {
    let path = session_index_path(codex_home);
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .await?;
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    file.write_all(line.as_bytes()).await?;
    file.flush().await?;
    Ok(())
}

/// Find the latest thread name for a thread id, if any.
pub async fn find_thread_name_by_id(
    codex_home: &Path,
    thread_id: &ThreadId,
) -> std::io::Result<Option<String>> {
    let path = session_index_path(codex_home);
    if !path.exists() {
        return Ok(None);
    }
    let id = *thread_id;
    let entry = tokio::task::spawn_blocking(move || scan_index_from_end_by_id(&path, &id))
        .await
        .map_err(std::io::Error::other)??;
    Ok(entry.map(|entry| entry.thread_name))
}

/// Find the latest thread names for a batch of thread ids.
pub async fn find_thread_names_by_ids(
    codex_home: &Path,
    thread_ids: &HashSet<ThreadId>,
) -> std::io::Result<HashMap<ThreadId, String>> {
    let path = session_index_path(codex_home);
    if thread_ids.is_empty() || !path.exists() {
        return Ok(HashMap::new());
    }

    let file = tokio::fs::File::open(&path).await?;
    let reader = tokio::io::BufReader::new(file);
    let mut lines = reader.lines();
    let mut names = HashMap::with_capacity(thread_ids.len());

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<SessionIndexEntry>(trimmed) else {
            continue;
        };
        let name = entry.thread_name.trim();
        if !name.is_empty() && thread_ids.contains(&entry.id) {
            names.insert(entry.id, name.to_string());
        }
    }

    Ok(names)
}

/// Locate a recorded thread rollout and read its session metadata by thread name.
/// Returns the newest indexed name that still has a readable rollout header.
pub async fn find_thread_meta_by_name_str(
    codex_home: &Path,
    name: &str,
    state_db_ctx: Option<&dyn state_api::StateDbRuntime>,
) -> std::io::Result<Option<(PathBuf, SessionMetaLine)>> {
    if name.trim().is_empty() {
        return Ok(None);
    }
    let path = session_index_path(codex_home);
    if !path.exists() {
        return Ok(None);
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let name = name.to_string();
    // Stream matching ids newest-first instead of stopping at the first name hit: the newest entry
    // may point at a thread whose rollout was never materialized.
    let scan =
        tokio::task::spawn_blocking(move || stream_thread_ids_from_end_by_name(&path, &name, tx));

    while let Some(thread_id) = rx.recv().await {
        // Keep walking until a matching id resolves to a loadable rollout so an unsaved or partial
        // rename cannot shadow an older persisted session with the same name.
        if let Some(path) = super::list::find_thread_path_by_id_str(
            codex_home,
            &thread_id.to_string(),
            state_db_ctx,
        )
        .await?
            && let Ok(session_meta) = super::list::read_session_meta_line(&path).await
        {
            drop(rx);
            scan.await.map_err(std::io::Error::other)??;
            return Ok(Some((path, session_meta)));
        }
    }
    scan.await.map_err(std::io::Error::other)??;

    Ok(None)
}

fn session_index_path(codex_home: &Path) -> PathBuf {
    codex_home.join(SESSION_INDEX_FILE)
}

fn scan_index_from_end_by_id(
    path: &Path,
    thread_id: &ThreadId,
) -> std::io::Result<Option<SessionIndexEntry>> {
    scan_index_from_end(path, |entry| entry.id == *thread_id)
}

fn stream_thread_ids_from_end_by_name(
    path: &Path,
    name: &str,
    tx: tokio::sync::mpsc::Sender<ThreadId>,
) -> std::io::Result<()> {
    let mut seen = HashSet::new();
    scan_index_from_end_for_each(path, |entry| {
        // The first row seen for an id is its latest name. Ignore older rows for that id so a
        // historical name cannot be treated as the current one after the thread is renamed.
        if seen.insert(entry.id) && entry.thread_name == name && tx.blocking_send(entry.id).is_err()
        {
            return Ok(Some(entry.clone()));
        }
        Ok(None)
    })?;
    Ok(())
}

fn scan_index_from_end<F>(
    path: &Path,
    mut predicate: F,
) -> std::io::Result<Option<SessionIndexEntry>>
where
    F: FnMut(&SessionIndexEntry) -> bool,
{
    scan_index_from_end_for_each(path, |entry| {
        if predicate(entry) {
            return Ok(Some(entry.clone()));
        }
        Ok(None)
    })
}

fn scan_index_from_end_for_each<F>(
    path: &Path,
    mut visit_entry: F,
) -> std::io::Result<Option<SessionIndexEntry>>
where
    F: FnMut(&SessionIndexEntry) -> std::io::Result<Option<SessionIndexEntry>>,
{
    scan_jsonl_from_end(path, |line| {
        let Ok(line) = std::str::from_utf8(line) else {
            return Ok(None);
        };
        match serde_json::from_str::<SessionIndexEntry>(line.trim()) {
            Ok(entry) => visit_entry(&entry),
            Err(_) => Ok(None),
        }
    })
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
    // Size the read buffer to the file, capped at one chunk. Small files (e.g.
    // the session index, which `find_thread_name_by_id` scans once per listed
    // thread) then allocate only what they need instead of a full chunk.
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
