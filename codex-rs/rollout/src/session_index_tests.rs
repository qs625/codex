#![allow(warnings, clippy::all)]

use super::*;
use pretty_assertions::assert_eq;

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

/// Small files must not allocate a full read chunk.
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
