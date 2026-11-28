use std::process::Stdio;
use std::sync::Arc;

use serde::Serialize;

use crate::Hook;
use crate::HookEvent;
use crate::HookPayload;
use crate::HookResult;
use crate::command_from_argv;

/// Legacy notify payload appended as the final argv argument for backward compatibility.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum UserNotification {
    #[serde(rename_all = "kebab-case")]
    AgentTurnComplete {
        thread_id: String,
        turn_id: String,
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        client: Option<String>,
        input_messages: Vec<String>,
        last_assistant_message: Option<String>,
    },
}

pub fn legacy_notify_json(payload: &HookPayload) -> Result<String, serde_json::Error> {
    match &payload.hook_event {
        HookEvent::AfterAgent { event } => {
            serde_json::to_string(&UserNotification::AgentTurnComplete {
                thread_id: event.thread_id.to_string(),
                turn_id: event.turn_id.clone(),
                cwd: payload.cwd.display().to_string(),
                client: payload.client.clone(),
                input_messages: event.input_messages.clone(),
                last_assistant_message: event.last_assistant_message.clone(),
            })
        }
    }
}

pub fn notify_hook(argv: Vec<String>) -> Hook {
    let argv = Arc::new(argv);
    let program = argv.first().cloned().unwrap_or_default();
    Hook {
        name: "legacy_notify".to_string(),
        func: Arc::new(move |payload: &HookPayload| {
            let argv = Arc::clone(&argv);
            let program = program.clone();
            Box::pin(async move {
                let mut command = match command_from_argv(&argv) {
                    Some(command) => command,
                    None => return HookResult::Success,
                };
                if let Ok(notify_payload) = legacy_notify_json(payload) {
                    command.arg(notify_payload);
                }

                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());

                match command.spawn() {
                    Ok(_) => HookResult::Success,
                    Err(err) => {
                        // The `notify` entry is user configuration, so the
                        // program path can point at something that no longer
                        // exists (or cannot be executed). A stable misconfig
                        // otherwise warns on every turn; report the first
                        // occurrence with the exact path and config key, then
                        // suppress repeats of the same program+error for the
                        // rest of the process. Transient failures (resource
                        // pressure such as EMFILE/EAGAIN) are *not* deduped: they
                        // are the ones most worth seeing repeatedly, so they
                        // keep reporting every turn.
                        //
                        // The spawn above already ran, so a path that becomes
                        // valid again takes effect on the next turn regardless
                        // of this bookkeeping.
                        let kind = err.kind();
                        let should_report = !notify_failure_is_permanent(kind)
                            || report_broken_notify_once(&program, kind);
                        if should_report {
                            let state = if kind == std::io::ErrorKind::NotFound {
                                "does not exist"
                            } else {
                                "could not be started"
                            };
                            let message = format!(
                                "legacy notify hook could not run the program `{program}` \
                                 (config `notify[0]`): {state} ({err}). Update or remove the \
                                 `notify` entry in the user or system config to stop this warning."
                            );
                            HookResult::FailedContinue(anyhow::anyhow!(message).into())
                        } else {
                            // Same broken program already reported once this
                            // process; keep trying to spawn (so a path that
                            // becomes valid again works immediately) but do not
                            // warn again.
                            HookResult::Success
                        }
                    }
                }
            })
        }),
    }
}

/// Whether a failed `notify` spawn reflects a stable misconfiguration (so it is
/// safe to report only once) rather than a transient failure that should stay
/// visible on every attempt.
///
/// `NotFound` (program missing) and `PermissionDenied` (not executable) come
/// from the configured path and do not change between turns, so deduplicating
/// them is exactly the noise reduction we want. Everything else — resource
/// exhaustion (`EMFILE`, `EAGAIN`, `OutOfMemory`), `ENOEXEC`, `Uncategorized`,
/// etc. — can be transient or surprising, so it keeps reporting.
fn notify_failure_is_permanent(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
    )
}

/// Returns `true` the first time `(program, kind)` is seen as a broken notify
/// target in this process, `false` afterwards.
///
/// A misconfigured `notify` program fails on every turn; without this guard the
/// resulting warning floods the log. Deduplicating per program path keeps the
/// first occurrence (so the user can still diagnose it) while collapsing the
/// rest. The spawn itself is not skipped, so a path that becomes valid again
/// takes effect immediately.
fn report_broken_notify_once(program: &str, kind: std::io::ErrorKind) -> bool {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::OnceLock;
    use std::sync::PoisonError;

    static REPORTED: OnceLock<Mutex<HashSet<(String, std::io::ErrorKind)>>> = OnceLock::new();
    let mut reported = REPORTED
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    reported.insert((program.to_string(), kind))
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use codex_utils_absolute_path::test_support::PathBufExt;
    use codex_utils_absolute_path::test_support::test_path_buf;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use serde_json::Value;
    use serde_json::json;

    use super::*;
    use crate::HookEventAfterAgent;

    fn expected_notification_json() -> Value {
        let cwd = test_path_buf("/Users/example/project");
        json!({
            "type": "agent-turn-complete",
            "thread-id": "b5f6c1c2-1111-2222-3333-444455556666",
            "turn-id": "12345",
            "cwd": cwd.display().to_string(),
            "client": "codex-tui",
            "input-messages": ["Rename `foo` to `bar` and update the callsites."],
            "last-assistant-message": "Rename complete and verified `cargo build` succeeds.",
        })
    }

    #[test]
    fn test_user_notification() -> Result<()> {
        let notification = UserNotification::AgentTurnComplete {
            thread_id: "b5f6c1c2-1111-2222-3333-444455556666".to_string(),
            turn_id: "12345".to_string(),
            cwd: test_path_buf("/Users/example/project")
                .display()
                .to_string(),
            client: Some("codex-tui".to_string()),
            input_messages: vec!["Rename `foo` to `bar` and update the callsites.".to_string()],
            last_assistant_message: Some(
                "Rename complete and verified `cargo build` succeeds.".to_string(),
            ),
        };
        let serialized = serde_json::to_string(&notification)?;
        let actual: Value = serde_json::from_str(&serialized)?;
        assert_eq!(actual, expected_notification_json());
        Ok(())
    }

    #[test]
    fn legacy_notify_json_matches_historical_wire_shape() -> Result<()> {
        let payload = HookPayload {
            session_id: ThreadId::new(),
            cwd: test_path_buf("/Users/example/project").abs(),
            client: Some("codex-tui".to_string()),
            triggered_at: chrono::Utc::now(),
            hook_event: HookEvent::AfterAgent {
                event: HookEventAfterAgent {
                    thread_id: ThreadId::from_string("b5f6c1c2-1111-2222-3333-444455556666")
                        .expect("valid thread id"),
                    turn_id: "12345".to_string(),
                    input_messages: vec![
                        "Rename `foo` to `bar` and update the callsites.".to_string(),
                    ],
                    last_assistant_message: Some(
                        "Rename complete and verified `cargo build` succeeds.".to_string(),
                    ),
                },
            },
        };

        let serialized = legacy_notify_json(&payload)?;
        let actual: Value = serde_json::from_str(&serialized)?;
        assert_eq!(actual, expected_notification_json());

        Ok(())
    }

    #[tokio::test]
    async fn broken_notify_program_reports_once_then_skips_warning() {
        let missing = format!(
            "/nonexistent-codex-notify-target-{}/notify-binary",
            std::process::id()
        );
        let hook = notify_hook(vec![missing.clone(), "turn-ended".to_string()]);
        let payload = HookPayload {
            session_id: ThreadId::new(),
            cwd: test_path_buf("/Users/example/project").abs(),
            client: Some("codex-tui".to_string()),
            triggered_at: chrono::Utc::now(),
            hook_event: HookEvent::AfterAgent {
                event: HookEventAfterAgent {
                    thread_id: ThreadId::new(),
                    turn_id: "1".to_string(),
                    input_messages: vec!["hi".to_string()],
                    last_assistant_message: None,
                },
            },
        };

        // First failure: a diagnosable FailedContinue naming the path + config key.
        let first = hook.execute(&payload).await;
        match first.result {
            HookResult::FailedContinue(err) => {
                let text = err.to_string();
                assert!(
                    text.contains(&missing),
                    "message must name the configured program path: {text}"
                );
                assert!(
                    text.contains("notify[0]"),
                    "message must point at the config key: {text}"
                );
            }
            other => panic!("first failure should be FailedContinue, got {other:?}"),
        }

        // Subsequent identical failures: silent success, no repeated warning.
        for _ in 0..3 {
            let again = hook.execute(&payload).await;
            assert!(
                matches!(again.result, HookResult::Success),
                "a repeated broken program must not re-warn: {:?}",
                again.result
            );
        }
    }

    #[test]
    fn only_stable_misconfigs_are_deduped() {
        use std::io::ErrorKind;
        // Stable misconfigurations: safe to report once per process.
        assert!(notify_failure_is_permanent(ErrorKind::NotFound));
        assert!(notify_failure_is_permanent(ErrorKind::PermissionDenied));
        // Transient / surprising failures must stay visible on every turn.
        for kind in [
            ErrorKind::WouldBlock,
            ErrorKind::OutOfMemory,
            ErrorKind::Other,
        ] {
            assert!(
                !notify_failure_is_permanent(kind),
                "{kind:?} must not be permanently deduped"
            );
        }
    }

    #[tokio::test]
    async fn notify_takes_effect_once_program_becomes_available() {
        // A program that does not exist yet: the first turn reports it once.
        let missing = format!(
            "/nonexistent-codex-notify-target-{}/late-binary",
            std::process::id()
        );
        let hook = notify_hook(vec![missing.clone(), "turn-ended".to_string()]);
        let payload = HookPayload {
            session_id: ThreadId::new(),
            cwd: test_path_buf("/Users/example/project").abs(),
            client: None,
            triggered_at: chrono::Utc::now(),
            hook_event: HookEvent::AfterAgent {
                event: HookEventAfterAgent {
                    thread_id: ThreadId::new(),
                    turn_id: "1".to_string(),
                    input_messages: vec![],
                    last_assistant_message: None,
                },
            },
        };
        let first = hook.execute(&payload).await;
        assert!(matches!(first.result, HookResult::FailedContinue(_)));

        // Point a hook at a real, runnable program and confirm the spawn
        // succeeds again — dedup must never skip the spawn. We only assert that
        // `spawn()` returns Ok (not the exit code); the shell exits immediately
        // and ignores the appended JSON argument. Pick a shell that exists on
        // the host so the test also passes on Windows CI.
        #[cfg(windows)]
        let runnable = notify_hook(vec![
            std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string()),
            "/C".to_string(),
            "exit".to_string(),
        ]);
        #[cfg(not(windows))]
        let runnable = notify_hook(vec![
            "/bin/sh".to_string(),
            "-c".to_string(),
            "true".to_string(),
        ]);
        let ok = runnable.execute(&payload).await;
        assert!(
            matches!(ok.result, HookResult::Success),
            "a runnable program must execute even after prior failures: {:?}",
            ok.result
        );
    }
}
