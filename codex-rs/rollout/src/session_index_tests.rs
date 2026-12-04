#![allow(warnings, clippy::all)]

use super::*;
use pretty_assertions::assert_eq;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use std::collections::HashMap;
use std::collections::HashSet;
use tempfile::TempDir;
fn write_index(path: &Path, lines: &[SessionIndexEntry]) -> std::io::Result<()> {
    let mut out = String::new();
    for entry in lines {
        out.push_str(&serde_json::to_string(entry).unwrap());
        out.push('\n');
    }
    std::fs::write(path, out)
}

fn write_rollout_with_metadata(path: &Path, thread_id: ThreadId) -> std::io::Result<()> {
    let timestamp = "2024-01-01T00-00-00Z".to_string();
    let line = RolloutLine {
        timestamp: timestamp.clone(),
        item: RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: thread_id,
                forked_from_id: None,
                timestamp,
                cwd: ".".into(),
                originator: "test_originator".into(),
                cli_version: "test_version".into(),
                source: SessionSource::Cli,
                thread_source: None,
                root_thread_mode: None,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
                model_provider: Some("test-provider".into()),
                base_instructions: None,
                dynamic_tools: None,
                memory_mode: None,
                subscriptions: None,
            },
            git: None,
        }),
    };
    let body = serde_json::to_string(&line).map_err(std::io::Error::other)?;
    std::fs::write(path, format!("{body}\n"))
}

#[test]
fn find_thread_id_by_name_prefers_latest_entry() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let id1 = ThreadId::new();
    let id2 = ThreadId::new();
    let lines = vec![
        SessionIndexEntry {
            id: id1,
            thread_name: "same".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: id2,
            thread_name: "same".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found = scan_index_from_end(&path, |entry| entry.thread_name == "same")?;
    assert_eq!(found.map(|entry| entry.id), Some(id2));
    Ok(())
}

#[tokio::test]
async fn find_thread_meta_by_name_str_skips_newest_entry_without_rollout() -> std::io::Result<()> {
    // A newer unsaved name entry should not shadow an older persisted rollout with the same name.
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let saved_id = ThreadId::new();
    let unsaved_id = ThreadId::new();
    let saved_rollout_path = temp
        .path()
        .join("sessions/2024/01/01")
        .join(format!("rollout-2024-01-01T00-00-00-{saved_id}.jsonl"));
    std::fs::create_dir_all(saved_rollout_path.parent().expect("rollout parent"))?;
    write_rollout_with_metadata(&saved_rollout_path, saved_id)?;
    let lines = vec![
        SessionIndexEntry {
            id: saved_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: unsaved_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found = find_thread_meta_by_name_str(temp.path(), "same", /*state_db_ctx*/ None).await?;

    assert_eq!(
        found.map(|(path, session_meta)| (path, session_meta.meta.id)),
        Some((saved_rollout_path, saved_id))
    );
    Ok(())
}

#[tokio::test]
async fn find_thread_meta_by_name_str_skips_partial_rollout() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let saved_id = ThreadId::new();
    let partial_id = ThreadId::new();
    let rollout_dir = temp.path().join("sessions/2024/01/01");
    let saved_rollout_path =
        rollout_dir.join(format!("rollout-2024-01-01T00-00-00-{saved_id}.jsonl"));
    let partial_rollout_path =
        rollout_dir.join(format!("rollout-2024-01-01T00-00-01-{partial_id}.jsonl"));
    std::fs::create_dir_all(&rollout_dir)?;
    write_rollout_with_metadata(&saved_rollout_path, saved_id)?;
    std::fs::write(&partial_rollout_path, "")?;
    let lines = vec![
        SessionIndexEntry {
            id: saved_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: partial_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found = find_thread_meta_by_name_str(temp.path(), "same", /*state_db_ctx*/ None).await?;

    assert_eq!(found.map(|(path, _)| path), Some(saved_rollout_path));
    Ok(())
}

#[tokio::test]
async fn find_thread_meta_by_name_str_ignores_historical_name_after_rename() -> std::io::Result<()>
{
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let renamed_id = ThreadId::new();
    let current_id = ThreadId::new();
    let current_rollout_path = temp
        .path()
        .join("sessions/2024/01/01")
        .join(format!("rollout-2024-01-01T00-00-00-{current_id}.jsonl"));
    std::fs::create_dir_all(current_rollout_path.parent().expect("rollout parent"))?;
    write_rollout_with_metadata(&current_rollout_path, current_id)?;
    let lines = vec![
        SessionIndexEntry {
            id: renamed_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: current_id,
            thread_name: "same".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: renamed_id,
            thread_name: "different".to_string(),
            updated_at: "2024-01-03T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found = find_thread_meta_by_name_str(temp.path(), "same", /*state_db_ctx*/ None).await?;

    assert_eq!(found.map(|(path, _)| path), Some(current_rollout_path));
    Ok(())
}

#[test]
fn find_thread_name_by_id_prefers_latest_entry() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let id = ThreadId::new();
    let lines = vec![
        SessionIndexEntry {
            id,
            thread_name: "first".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id,
            thread_name: "second".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found = scan_index_from_end_by_id(&path, &id)?;
    assert_eq!(
        found.map(|entry| entry.thread_name),
        Some("second".to_string())
    );
    Ok(())
}

#[test]
fn scan_index_returns_none_when_entry_missing() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let id = ThreadId::new();
    let lines = vec![SessionIndexEntry {
        id,
        thread_name: "present".to_string(),
        updated_at: "2024-01-01T00:00:00Z".to_string(),
    }];
    write_index(&path, &lines)?;

    let missing_name = scan_index_from_end(&path, |entry| entry.thread_name == "missing")?;
    assert_eq!(missing_name, None);

    let missing_id = scan_index_from_end_by_id(&path, &ThreadId::new())?;
    assert_eq!(missing_id, None);
    Ok(())
}

#[test]
fn scan_index_accepts_unicode_whitespace() -> std::io::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let entry = SessionIndexEntry {
        id: ThreadId::new(),
        thread_name: "trimmed".to_string(),
        updated_at: "2024-01-01T00:00:00Z".to_string(),
    };
    std::fs::write(file.path(), format!("\u{2003}{}\u{2003}\n", serde_json::to_string(&entry)?))?;
    let found = scan_index_from_end_by_id(file.path(), &entry.id)?;
    assert_eq!(found.map(|value| value.thread_name), Some(entry.thread_name));
    Ok(())
}

#[tokio::test]
async fn find_thread_names_by_ids_prefers_latest_entry() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let id1 = ThreadId::new();
    let id2 = ThreadId::new();
    let lines = vec![
        SessionIndexEntry {
            id: id1,
            thread_name: "first".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: id2,
            thread_name: "other".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        SessionIndexEntry {
            id: id1,
            thread_name: "latest".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let mut ids = HashSet::new();
    ids.insert(id1);
    ids.insert(id2);

    let mut expected = HashMap::new();
    expected.insert(id1, "latest".to_string());
    expected.insert(id2, "other".to_string());

    let found = find_thread_names_by_ids(temp.path(), &ids).await?;
    assert_eq!(found, expected);
    Ok(())
}

#[test]
fn scan_index_finds_latest_match_among_mixed_entries() -> std::io::Result<()> {
    let temp = TempDir::new()?;
    let path = session_index_path(temp.path());
    let id_target = ThreadId::new();
    let id_other = ThreadId::new();
    let expected = SessionIndexEntry {
        id: id_target,
        thread_name: "target".to_string(),
        updated_at: "2024-01-03T00:00:00Z".to_string(),
    };
    let expected_other = SessionIndexEntry {
        id: id_other,
        thread_name: "target".to_string(),
        updated_at: "2024-01-02T00:00:00Z".to_string(),
    };
    // Resolution is based on append order (scan from end), not updated_at.
    let lines = vec![
        SessionIndexEntry {
            id: id_target,
            thread_name: "target".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        },
        expected_other.clone(),
        expected.clone(),
        SessionIndexEntry {
            id: ThreadId::new(),
            thread_name: "another".to_string(),
            updated_at: "2024-01-04T00:00:00Z".to_string(),
        },
    ];
    write_index(&path, &lines)?;

    let found_by_name = scan_index_from_end(&path, |entry| entry.thread_name == "target")?;
    assert_eq!(found_by_name, Some(expected.clone()));

    let found_by_id = scan_index_from_end_by_id(&path, &id_target)?;
    assert_eq!(found_by_id, Some(expected));

    let found_other_by_id = scan_index_from_end_by_id(&path, &id_other)?;
    assert_eq!(found_other_by_id, Some(expected_other));
    Ok(())
}

#[test]
fn latest_turn_was_interrupted_accepts_legacy_runtime_restart_reason() -> std::io::Result<()> {
    use std::io::Write;

    // Older builds persisted `runtime_restart_interrupted`; an upgrade must
    // still treat that boundary as a recoverable interruption.
    const LEGACY_ABORT: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"old","reason":"runtime_restart_interrupted"}}"#;
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{LEGACY_ABORT}")?;
    assert!(super::latest_turn_was_interrupted(file.path())?);
    Ok(())
}

#[test]
fn latest_restart_abort_stops_at_the_latest_turn_boundary() -> std::io::Result<()> {
    use std::io::Write;

    const ABORT: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"old","reason":"interrupted"}}"#;
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{ABORT}")?;
    writeln!(file, r#"{{"type":"response_item","payload":"{}"}}"#, "x".repeat(super::READ_CHUNK_SIZE * 2))?;
    assert!(super::latest_turn_was_interrupted(file.path())?);
    for boundary in [
        r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"new"}}"#,
        r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"new"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_started","turn_id":"new"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_complete","turn_id":"new"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"new","reason":"cancelled"}}"#,
        r#"{"type":"event_msg","payload":{"type":"thread_rolled_back"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#,
        r#"{"type":"event_msg","payload":{"type":"task_started""#,
    ] {
        let mut file = tempfile::NamedTempFile::new()?;
        writeln!(file, "{ABORT}\n{boundary}")?;
        assert!(!super::latest_turn_was_interrupted(file.path())?, "{boundary}");
    }
    Ok(())
}

/// The most recent turn boundary must be found even when it sits behind a
/// single line larger than the read chunk, so the line spans several chunks.
#[test]
fn latest_restart_abort_found_behind_a_multi_chunk_line() -> std::io::Result<()> {
    use std::io::Write;

    const ABORT: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"old","reason":"interrupted"}}"#;
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{ABORT}")?;
    // >1 MiB line: forces the reverse scan to assemble it across chunk reads.
    let big = "y".repeat(super::READ_CHUNK_SIZE + 12345);
    writeln!(file, r#"{{"type":"response_item","payload":"{big}"}}"#)?;
    assert!(super::latest_turn_was_interrupted(file.path())?);
    Ok(())
}

/// A `turn_aborted` with a different reason, or with an empty turn id, is not a
/// runtime-restart abort.
#[test]
fn latest_restart_abort_rejects_non_restart_reasons() -> std::io::Result<()> {
    use std::io::Write;

    for boundary in [
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"t","reason":"cancelled"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"","reason":"interrupted"}}"#,
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":null,"reason":"interrupted"}}"#,
    ] {
        let mut file = tempfile::NamedTempFile::new()?;
        writeln!(file, "{boundary}")?;
        assert!(
            !super::latest_turn_was_interrupted(file.path())?,
            "{boundary}"
        );
    }
    Ok(())
}

/// Hitting a turn-start boundary must return false immediately without scanning
/// further back, even if an older restart abort exists.
#[test]
fn latest_restart_abort_stops_immediately_at_task_started() -> std::io::Result<()> {
    use std::io::Write;

    const ABORT: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"old","reason":"interrupted"}}"#;
    let boundary = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"new"}}"#;
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{ABORT}\n{boundary}")?;
    super::take_chunk_reads();
    assert!(!super::latest_turn_was_interrupted(file.path())?);
    // Small file: the boundary is in the first (and only) chunk, so the scan
    // must not read any additional chunk after it.
    assert_eq!(super::take_chunk_reads(), 1);
    Ok(())
}

/// Empty files, files without a trailing newline, and a single oversized line
/// all behave like the old reverse scan (no panic, correct result).
#[test]
fn latest_restart_abort_handles_degenerate_files() -> std::io::Result<()> {
    use std::io::Write;

    let empty = tempfile::NamedTempFile::new()?;
    assert!(!super::latest_turn_was_interrupted(empty.path())?);

    // A single line with no trailing newline that is itself a restart abort.
    let abort = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"t","reason":"interrupted"}}"#;
    let no_newline = tempfile::NamedTempFile::new()?;
    std::fs::write(no_newline.path(), abort)?;
    assert!(super::latest_turn_was_interrupted(no_newline.path())?);

    // One giant line with no newline at all: no boundary, so false.
    let giant = tempfile::NamedTempFile::new()?;
    std::fs::write(giant.path(), "z".repeat(super::READ_CHUNK_SIZE * 2 + 7))?;
    assert!(!super::latest_turn_was_interrupted(giant.path())?);

    // A trailing newline must not produce a spurious empty-line match.
    let mut trailing = tempfile::NamedTempFile::new()?;
    writeln!(trailing, "{abort}")?;
    assert!(super::latest_turn_was_interrupted(trailing.path())?);
    Ok(())
}

/// Reverse verification hook: a 3 MiB rollout must be scanned in a handful of
/// 1 MiB chunk reads, not hundreds of 8 KiB ones.
#[test]
fn latest_restart_abort_scan_reads_few_chunks() -> std::io::Result<()> {
    use std::io::Write;

    const ABORT: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"old","reason":"interrupted"}}"#;
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{ABORT}")?;
    // Fixed ~3 MiB of content before the abort, independent of the chunk size:
    // three ~1 MiB lines. An 8 KiB chunk scan would need ~380 reads here.
    for _ in 0..3 {
        let big = "q".repeat(1_000_000);
        writeln!(file, r#"{{"type":"response_item","payload":"{big}"}}"#)?;
    }
    super::take_chunk_reads();
    assert!(super::latest_turn_was_interrupted(file.path())?);
    let reads = super::take_chunk_reads();
    // ~3 MiB at 1 MiB per read; allow a few extra chunks for line boundaries.
    // The lower bound also proves the counter is wired to the scan.
    assert!(
        (1..=6).contains(&reads),
        "expected 1-6 large chunk reads, got {reads} (old 8 KiB scan would be ~380)"
    );
    Ok(())
}

#[test]
fn scan_from_end_handles_boundary_exact_and_multiple_empty_lines() -> std::io::Result<()> {
    use std::io::Write;
    // Newline exactly at chunk boundary: last byte of a chunk is '\n'.
    let mut file = tempfile::NamedTempFile::new()?;
    let pad = "a".repeat(super::READ_CHUNK_SIZE - 1);
    write!(file, "{pad}\n")?; // first chunk is exactly READ_CHUNK_SIZE ending in \n
    writeln!(file, "second")?;
    file.flush()?;
    let mut seen = Vec::new();
    super::scan_jsonl_from_end(file.path(), |line| {
        seen.push(String::from_utf8_lossy(line).to_string());
        Ok::<Option<()>, std::io::Error>(None)
    })?;
    // Visited last-to-first: "second", then the padded line.
    assert_eq!(seen, vec!["second".to_string(), pad]);

    // Multiple consecutive empty lines between records are skipped.
    let mut file2 = tempfile::NamedTempFile::new()?;
    write!(file2, "first\n\n\n\nsecond\n")?;
    file2.flush()?;
    let mut seen2 = Vec::new();
    super::scan_jsonl_from_end(file2.path(), |line| {
        seen2.push(String::from_utf8_lossy(line).to_string());
        Ok::<Option<()>, std::io::Error>(None)
    })?;
    assert_eq!(seen2, vec!["second".to_string(), "first".to_string()]);
    Ok(())
}

/// Compare the new reverse scan against a straightforward reference that reads
/// the whole file and walks lines from the end, on tricky inputs.
#[test]
fn scan_from_end_matches_reference() -> std::io::Result<()> {
    use std::io::Write;
    fn reference(path: &Path) -> std::io::Result<Vec<String>> {
        let bytes = std::fs::read(path)?;
        let mut out = Vec::new();
        // Mimic old semantics: lines separated by '\n'; a trailing newline does
        // not create an empty final line; empty lines are skipped.
        let mut end = bytes.len();
        while end > 0 {
            let start = memchr::memrchr(b'\n', &bytes[..end]).map(|i| i + 1).unwrap_or(0);
            let line = &bytes[start..end];
            // The byte at `start-1` is the newline separator; when start==0 this
            // is the file's first line.
            if !line.is_empty() {
                out.push(String::from_utf8_lossy(line).to_string());
            }
            if start == 0 { break; }
            end = start - 1;
        }
        Ok(out)
    }
    let mut file = tempfile::NamedTempFile::new()?;
    // Mix: empty lines, no trailing newline on last, boundary-sized line.
    let big = "z".repeat(super::READ_CHUNK_SIZE + 5);
    write!(file, "alpha\n\n{big}\n\nbeta")?;
    file.flush()?;
    let mut seen = Vec::new();
    super::scan_jsonl_from_end(file.path(), |line| {
        seen.push(String::from_utf8_lossy(line).to_string());
        Ok::<Option<()>, std::io::Error>(None)
    })?;
    assert_eq!(seen, reference(file.path())?);
    Ok(())
}

/// Small files must not allocate a full read chunk (the session index is tiny
/// and `find_thread_name_by_id` scans it once per listed thread).
/// If the scan ever switches to an adaptive first chunk, update these exact
/// equality assertions accordingly.
#[test]
fn small_file_scan_allocates_only_its_size() -> std::io::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), "short line\n")?;
    let _ = super::scan_jsonl_from_end(file.path(), |_l| Ok::<Option<()>, std::io::Error>(None))?;
    let small_len = super::take_last_buffer_len();
    assert_eq!(small_len, "short line\n".len());
    assert!(small_len < super::READ_CHUNK_SIZE);

    // A file larger than one chunk uses a full chunk.
    let big = tempfile::NamedTempFile::new()?;
    std::fs::write(big.path(), vec![b'a'; super::READ_CHUNK_SIZE + 10])?;
    let _ = super::scan_jsonl_from_end(big.path(), |_l| Ok::<Option<()>, std::io::Error>(None))?;
    assert_eq!(super::take_last_buffer_len(), super::READ_CHUNK_SIZE);
    Ok(())
}
