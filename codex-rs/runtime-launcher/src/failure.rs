use crate::Result;
use crate::io_error;
use crate::json_error;
use serde::Deserialize;
use serde::Serialize;
use std::path::Path;
use std::path::PathBuf;

pub const LAUNCHER_FAILURE_FILE: &str = "launcher-failure.json";
const LAUNCHER_FAILURE_SCHEMA_VERSION: u32 = 1;
const MAX_FAILURE_MESSAGE_CHARS: usize = 4096;
const LAUNCHER_FAILURE_ALERT_TITLE: &str = "Morpheus Launcher failed to start";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherFailureRecord {
    pub schema_version: u32,
    pub message: String,
    pub occurred_at: String,
}

impl LauncherFailureRecord {
    pub fn new(message: &str, occurred_at: &str) -> Self {
        Self {
            schema_version: LAUNCHER_FAILURE_SCHEMA_VERSION,
            message: bounded_message(message),
            occurred_at: occurred_at.to_string(),
        }
    }

    pub fn now(message: &str) -> Self {
        let occurred_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        Self::new(message, &occurred_at)
    }
}

fn bounded_message(message: &str) -> String {
    if message.chars().count() <= MAX_FAILURE_MESSAGE_CHARS {
        return message.to_string();
    }
    message.chars().take(MAX_FAILURE_MESSAGE_CHARS).collect()
}

/// Candidate directories for the durable launcher failure record, in order:
/// the resolved state root, the default per-user launcher state, then the
/// system temp directory.
pub fn failure_record_candidates(
    state_root: Option<&Path>,
    home: Option<&Path>,
    temp: &Path,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut push = |path: PathBuf| {
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    };
    if let Some(root) = state_root {
        push(root.to_path_buf());
    }
    if let Some(home) = home {
        push(home.join(".morpheus/runtime-launcher"));
    }
    push(temp.to_path_buf());
    candidates
}

/// Writes the failure record into the first writable candidate directory and
/// returns the file path that was written.
pub fn write_launcher_failure(
    candidates: &[PathBuf],
    record: &LauncherFailureRecord,
) -> Option<PathBuf> {
    let mut last_error = None;
    for directory in candidates {
        match write_record_at(directory, record) {
            Ok(path) => return Some(path),
            Err(error) => last_error = Some(error),
        }
    }
    if let Some(error) = last_error {
        // Keep the failure visible even when no candidate directory was
        // writable; the JSON line on stdout may not reach a terminal.
        eprintln!("failed to persist launcher failure record: {error}");
    }
    None
}

fn write_record_at(directory: &Path, record: &LauncherFailureRecord) -> Result<PathBuf> {
    use std::io::Write;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;

    std::fs::create_dir_all(directory)
        .map_err(|error| io_error(format!("create {}", directory.display()), error))?;
    let path = directory.join(LAUNCHER_FAILURE_FILE);
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|error| json_error("serialize launcher failure record", error))?;
    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(
        ".{LAUNCHER_FAILURE_FILE}.{}.{sequence}.tmp",
        std::process::id()
    ));
    let write_result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&temporary)
            .map_err(|error| io_error(format!("create {}", temporary.display()), error))?;
        file.write_all(&bytes)
            .map_err(|error| io_error(format!("write {}", temporary.display()), error))?;
        // Flush file contents before the rename so a crash cannot leave a
        // truncated failure record behind.
        file.sync_all()
            .map_err(|error| io_error(format!("sync {}", temporary.display()), error))?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    std::fs::rename(&temporary, &path)
        .map_err(|error| io_error(format!("replace {}", path.display()), error))?;
    Ok(path)
}

/// Builds the argv for the macOS `osascript` alert shown when the launcher
/// fails during a GUI launch. Only `display alert` is used, so no shell is
/// involved and the message is escaped as an AppleScript string literal.
pub fn failure_alert_arguments(message: &str) -> Vec<String> {
    vec!["-e".to_string(), failure_alert_script(message)]
}

pub fn failure_alert_script(message: &str) -> String {
    format!(
        "display alert {} message {} as critical",
        applescript_string(LAUNCHER_FAILURE_ALERT_TITLE),
        applescript_string(&bounded_message(message)),
    )
}

fn applescript_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' | '\t' => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped.push('"');
    escaped
}

/// A GUI launch is a Finder/LaunchServices launch of the bundled launcher:
/// no subcommand and no terminal attached to stdin/stdout. CLI subcommands
/// keep printing their JSON error to the terminal only.
pub fn is_gui_launch(
    command_is_default: bool,
    stdin_is_terminal: bool,
    stdout_is_terminal: bool,
) -> bool {
    command_is_default && !stdin_is_terminal && !stdout_is_terminal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_record_round_trips_as_camel_case_json() {
        let record =
            LauncherFailureRecord::new("invalid capsule: boom", "2026-12-24T09:00:00.000Z");
        let value = serde_json::to_value(&record).expect("serialize record");
        assert_eq!(
            value,
            serde_json::json!({
                "schemaVersion": 1,
                "message": "invalid capsule: boom",
                "occurredAt": "2026-12-24T09:00:00.000Z",
            })
        );
        let parsed: LauncherFailureRecord =
            serde_json::from_value(value).expect("deserialize record");
        assert_eq!(parsed, record);
    }

    #[test]
    fn failure_record_bounds_oversized_messages() {
        let record = LauncherFailureRecord::new(&"x".repeat(MAX_FAILURE_MESSAGE_CHARS + 100), "t");
        assert_eq!(record.message.chars().count(), MAX_FAILURE_MESSAGE_CHARS);
    }

    #[test]
    fn failure_record_candidates_keep_state_root_then_home_then_temp_without_duplicates() {
        let root = Path::new("/state/root");
        let home = Path::new("/home/user");
        let temp = Path::new("/tmp");
        assert_eq!(
            failure_record_candidates(Some(root), Some(home), temp),
            vec![
                PathBuf::from("/state/root"),
                PathBuf::from("/home/user/.morpheus/runtime-launcher"),
                PathBuf::from("/tmp"),
            ]
        );
        assert_eq!(
            failure_record_candidates(None, Some(home), temp),
            vec![
                PathBuf::from("/home/user/.morpheus/runtime-launcher"),
                PathBuf::from("/tmp"),
            ]
        );
        assert_eq!(
            failure_record_candidates(Some(Path::new("/tmp")), None, temp),
            vec![PathBuf::from("/tmp")]
        );
    }

    #[test]
    fn write_launcher_failure_persists_the_record_in_the_state_root() {
        let temp = tempfile::tempdir().expect("tempdir");
        let state_root = temp.path().join("state");
        let record =
            LauncherFailureRecord::new("seed capsule rejected", "2026-12-24T09:00:00.000Z");
        let written = write_launcher_failure(&[state_root.clone()], &record).expect("written path");
        assert_eq!(written, state_root.join(LAUNCHER_FAILURE_FILE));
        let bytes = std::fs::read(&written).expect("read record");
        let parsed: LauncherFailureRecord = serde_json::from_slice(&bytes).expect("parse record");
        assert_eq!(parsed, record);
    }

    #[test]
    fn write_launcher_failure_falls_back_when_the_state_root_is_not_writable() {
        let temp = tempfile::tempdir().expect("tempdir");
        let blocked = temp.path().join("not-a-directory");
        std::fs::write(&blocked, "file").expect("blocker file");
        let unwritable = blocked.join("state");
        let fallback = temp.path().join("fallback");
        let record = LauncherFailureRecord::new("fallback failure", "2026-12-24T09:00:00.000Z");
        let written =
            write_launcher_failure(&[unwritable, fallback.clone()], &record).expect("fallback");
        assert_eq!(written, fallback.join(LAUNCHER_FAILURE_FILE));
        let parsed: LauncherFailureRecord =
            serde_json::from_slice(&std::fs::read(&written).expect("read record"))
                .expect("parse record");
        assert_eq!(parsed, record);
    }

    #[test]
    fn failure_alert_arguments_escape_the_message_into_a_single_osascript_expression() {
        let arguments = failure_alert_arguments("invalid capsule: \"seed\"\npath \\ x");
        assert_eq!(arguments.len(), 2);
        assert_eq!(arguments[0], "-e");
        assert_eq!(
            arguments[1],
            concat!(
                "display alert \"Morpheus Launcher failed to start\" message ",
                "\"invalid capsule: \\\"seed\\\" path \\\\ x\" as critical"
            )
        );
    }

    #[test]
    fn failure_alert_script_keeps_plain_messages_readable() {
        assert_eq!(
            failure_alert_script("Seed release mismatch"),
            concat!(
                "display alert \"Morpheus Launcher failed to start\" message ",
                "\"Seed release mismatch\" as critical"
            )
        );
    }

    #[test]
    fn gui_launch_requires_the_default_command_and_no_terminal() {
        assert!(is_gui_launch(true, false, false));
        assert!(!is_gui_launch(false, false, false), "CLI subcommand");
        assert!(!is_gui_launch(true, true, false), "stdin terminal");
        assert!(!is_gui_launch(true, false, true), "stdout terminal");
    }
}
