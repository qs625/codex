use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

use super::CommandShell;
use super::ConfiguredHandler;

#[derive(Debug)]
pub(crate) struct CommandRunResult {
    pub started_at: i64,
    pub completed_at: i64,
    pub duration_ms: i64,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

pub(crate) async fn run_command(
    shell: &CommandShell,
    handler: &ConfiguredHandler,
    input_json: &str,
    cwd: &Path,
) -> CommandRunResult {
    let started_at = chrono::Utc::now().timestamp();
    let started = Instant::now();

    let mut command = build_command(shell, handler);
    command
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return CommandRunResult {
                started_at,
                completed_at: chrono::Utc::now().timestamp(),
                duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
                exit_code: None,
                stdout: String::new(),
                stderr: String::new(),
                error: Some(err.to_string()),
            };
        }
    };

    let timeout_duration = Duration::from_secs(handler.timeout_sec);
    // Write stdin concurrently with draining stdout/stderr and enforce the hook
    // timeout across the whole exchange. A hook that never reads stdin would
    // otherwise block `write_all` once the pipe buffer fills (large tool_input),
    // and the timeout around `wait_with_output` would never be reached.
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let run = async {
        let stdin_write = async {
            let Some(mut stdin) = stdin.take() else {
                return Ok(());
            };
            let write_result = stdin.write_all(input_json.as_bytes()).await;
            drop(stdin);
            write_result
        };
        let stdout_read = async {
            let mut buf = Vec::new();
            if let Some(mut stdout) = stdout.take() {
                let _ = stdout.read_to_end(&mut buf).await;
            }
            buf
        };
        let stderr_read = async {
            let mut buf = Vec::new();
            if let Some(mut stderr) = stderr.take() {
                let _ = stderr.read_to_end(&mut buf).await;
            }
            buf
        };
        let (stdin_result, stdout_buf, stderr_buf, status) =
            tokio::join!(stdin_write, stdout_read, stderr_read, child.wait());
        (stdin_result, stdout_buf, stderr_buf, status)
    };

    match timeout(timeout_duration, run).await {
        Ok((stdin_result, stdout_buf, stderr_buf, Ok(status))) => {
            if let Err(err) = stdin_result {
                // A hook is allowed to ignore stdin; once it exits the pipe
                // closes and the remaining write fails with EPIPE. That is not
                // an error — fall through and report the hook's exit status.
                if err.kind() != std::io::ErrorKind::BrokenPipe {
                    return CommandRunResult {
                        started_at,
                        completed_at: chrono::Utc::now().timestamp(),
                        duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
                        exit_code: None,
                        stdout: String::new(),
                        stderr: String::new(),
                        error: Some(format!("failed to write hook stdin: {err}")),
                    };
                }
            }
            CommandRunResult {
                started_at,
                completed_at: chrono::Utc::now().timestamp(),
                duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
                exit_code: status.code(),
                stdout: String::from_utf8_lossy(&stdout_buf).to_string(),
                stderr: String::from_utf8_lossy(&stderr_buf).to_string(),
                error: None,
            }
        }
        Ok((_, _, _, Err(err))) => CommandRunResult {
            started_at,
            completed_at: chrono::Utc::now().timestamp(),
            duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(err.to_string()),
        },
        Err(_) => CommandRunResult {
            started_at,
            completed_at: chrono::Utc::now().timestamp(),
            duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(format!("hook timed out after {}s", handler.timeout_sec)),
        },
    }
}

fn build_command(shell: &CommandShell, handler: &ConfiguredHandler) -> Command {
    let mut command = if shell.program.is_empty() {
        default_shell_command()
    } else {
        Command::new(&shell.program)
    };
    if shell.program.is_empty() {
        command.arg(&handler.command);
    } else {
        command.args(&shell.args);
        command.arg(&handler.command);
    }
    command.envs(&handler.env);
    command
}

fn default_shell_command() -> Command {
    #[cfg(windows)]
    {
        let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string());
        let mut command = Command::new(comspec);
        command.arg("/C");
        command
    }

    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut command = Command::new(shell);
        command.arg("-lc");
        command
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::Duration;
    use std::time::Instant;

    use protocol::protocol::HookEventName;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::test_path_buf;

    use super::run_command;
    use crate::engine::CommandShell;
    use crate::engine::ConfiguredHandler;

    fn shell() -> CommandShell {
        CommandShell {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string()],
        }
    }

    fn handler(command: &str, timeout_sec: u64) -> ConfiguredHandler {
        ConfiguredHandler {
            event_name: HookEventName::PreToolUse,
            matcher: None,
            command: command.to_string(),
            timeout_sec,
            status_message: None,
            source_path: test_path_buf("/tmp/hooks.json").abs(),
            source: protocol::protocol::HookSource::User,
            display_order: 0,
            env: HashMap::new(),
        }
    }

    #[tokio::test]
    async fn hook_that_ignores_large_stdin_times_out_instead_of_hanging() {
        let input_json = "a".repeat(256 * 1024);
        let started = Instant::now();

        let result = run_command(
            &shell(),
            // Stays alive without ever reading stdin, so `write_all` blocks on a
            // full pipe buffer until the hook timeout fires.
            &handler("sleep 30", /*timeout_sec*/ 1),
            &input_json,
            &PathBuf::from("/tmp"),
        )
        .await;

        assert!(
            started.elapsed() < Duration::from_secs(5),
            "hook should time out promptly, took {:?}",
            started.elapsed()
        );
        assert_eq!(
            result.error.as_deref(),
            Some("hook timed out after 1s"),
            "unexpected result: {result:?}"
        );
        assert_eq!(result.exit_code, None);
    }

    #[tokio::test]
    async fn hook_that_reads_stdin_receives_full_payload() {
        let input_json = format!("{{\"payload\":\"{}\"}}", "b".repeat(256 * 1024));

        let result = run_command(
            &shell(),
            &handler("cat", /*timeout_sec*/ 5),
            &input_json,
            &PathBuf::from("/tmp"),
        )
        .await;

        assert_eq!(result.error, None);
        assert_eq!(result.exit_code, Some(0));
        assert_eq!(result.stdout, input_json);
    }
}
