//! Inbound push subscriber: drives `lark-cli event consume` and hands each
//! decoded message to the process-wide [`crate::router::InboundRouter`], which
//! routes it to exactly one MCP session.
//!
//! Lifecycle contract:
//! - One consumer per app for the whole process (lark-cli splits events across
//!   concurrent consumers, so there must never be more than one). The router
//!   reference-counts registered threads and owns the consumer lifecycle.
//! - stdin is held open (not dropped) so the CLI never sees EOF and shuts down.
//! - stderr is read until the `[event] ready event_key=` marker appears; only
//!   then do we start reading stdout. This avoids racing the handshake.
//! - stdout is parsed as NDJSON, one event per line.
//! - On unexpected exit the consumer restarts exactly once; after a further
//!   exit it asks the router to rebuild it on a delay (see
//!   [`crate::router::InboundRouter::on_consumer_stopped`]) rather than
//!   restarting unboundedly in-place.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rmcp::model::ExtensionCapabilities;
use tokio::io::AsyncBufReadExt;
use tokio::process::Command;

use crate::cli::Identity;
use crate::cli::event_consume_argv;
use crate::events::parse_event_line;
use crate::router::InboundRouter;

/// Canonical capability extension key the client advertises to enable inbound
/// server-pushed inputs.
pub const MCP_INPUT_EXTENSION_KEY: &str = "mcp-input";

/// Canonical MCP notification method for server-pushed inputs.
pub const MCP_INPUT_METHOD: &str = "notifications/mcp-input";

/// How long to wait for the `[event] ready` marker before giving up.
pub const READY_TIMEOUT: Duration = Duration::from_secs(30);

/// Whether the client declared the canonical `mcp-input` capability extension.
pub fn mcp_input_declared(extensions: Option<&ExtensionCapabilities>) -> bool {
    extensions.is_some_and(|extensions| extensions.contains_key(MCP_INPUT_EXTENSION_KEY))
}

/// Handle to the running consumer task. Dropping it aborts the task.
pub struct Subscriber {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Subscriber {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Subscriber {
    /// Spawn the consumer loop for one app. Inbound `im.message.receive_v1` is
    /// bot-only in `lark-cli`, so the consumer always runs as bot regardless of
    /// the outbound sending identity. The `restart_allowed` flag guarantees at
    /// most one restart across the consumer's lifetime.
    pub fn spawn(
        router: Arc<InboundRouter>,
        app_id: Option<String>,
        profile: Option<String>,
    ) -> Self {
        let restart_allowed = Arc::new(AtomicBool::new(true));
        let task = tokio::spawn(async move {
            run_supervisor(router, app_id, profile, restart_allowed).await;
        });
        Self { task }
    }

    /// Whether the consumer task has finished (exited after its restart budget).
    /// The router uses this to respawn a consumer instead of treating a dead
    /// handle as alive forever.
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    /// A no-op subscriber handle for tests that only exercise routing/refcount
    /// without launching a real `lark-cli` child.
    #[cfg(test)]
    pub fn idle() -> Self {
        Self {
            task: tokio::spawn(async {}),
        }
    }

    /// A test handle that never finishes, modelling a live consumer.
    #[cfg(test)]
    pub fn live() -> Self {
        Self {
            task: tokio::spawn(std::future::pending()),
        }
    }
}

async fn run_supervisor(
    router: Arc<InboundRouter>,
    app_id: Option<String>,
    profile: Option<String>,
    restart_allowed: Arc<AtomicBool>,
) {
    let identity = Identity::Bot;
    if let Err(err) = run_once(
        identity,
        app_id.as_deref(),
        profile.as_deref(),
        Arc::clone(&router),
    )
    .await
    {
        tracing::warn!(error = %err, "lark-cli event consumer exited with error");
    }

    // Exactly one restart for the server lifetime.
    if restart_allowed.swap(false, Ordering::SeqCst) {
        tracing::info!("restarting lark-cli event consumer once after exit");
        if let Err(err) = run_once(
            identity,
            app_id.as_deref(),
            profile.as_deref(),
            Arc::clone(&router),
        )
        .await
        {
            tracing::warn!(error = %err, "lark-cli event consumer restart exited with error");
        }
    } else {
        tracing::warn!(
            "lark-cli event consumer exited again; not restarting (restart budget spent)"
        );
    }

    // The consumer is now stopped (restart budget spent). Ask the router to
    // rebuild it on a delay so inbound push recovers even if no new session
    // registers; reconcile leaves a newer consumer alone if one exists.
    router.on_consumer_stopped(app_id, profile);
}

/// Spawn the CLI, wait for the ready marker, then stream events until the
/// process exits.
async fn run_once(
    identity: Identity,
    app_id: Option<&str>,
    profile: Option<&str>,
    router: Arc<InboundRouter>,
) -> anyhow::Result<()> {
    // The consumer targets the profile (a created app's unique name, or the app
    // id); `app_id` is still passed to `dispatch` for routing/pinning.
    let argv = event_consume_argv(identity, profile);
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("lark-cli argv must not be empty"))?;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    // Always strip Agent-context vars so the consumer reads the user's real
    // config (where created apps are appended as named profiles).
    crate::cli::strip_agent_context(&mut command);
    let mut child = command.spawn()?;

    // Hold stdin open for the whole process lifetime so the CLI never observes
    // EOF and shuts the consumer down. We never write to it; dropping it at the
    // end of this function closes the pipe and lets the child exit.
    let _stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("lark-cli event consumer has no stdin"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("lark-cli event consumer has no stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("lark-cli event consumer has no stderr"))?;

    // Read stderr until the ready marker appears; log other lines at debug.
    // Bound the wait so a wedged CLI that neither logs nor exits cannot hang the
    // subscriber forever.
    let mut stderr_reader = tokio::io::BufReader::new(stderr).lines();
    let mut ready = false;
    let ready_deadline = tokio::time::Instant::now() + READY_TIMEOUT;
    loop {
        let next = tokio::time::timeout_at(ready_deadline, stderr_reader.next_line()).await;
        match next {
            Ok(Ok(Some(line))) => {
                if line.contains("[event] ready event_key=") {
                    ready = true;
                    break;
                }
                tracing::debug!(line = %line, "lark-cli event consumer stderr");
            }
            Ok(Ok(None)) => break,
            Ok(Err(err)) => return Err(err.into()),
            Err(_) => {
                anyhow::bail!(
                    "lark-cli event consumer did not become ready within {}s",
                    READY_TIMEOUT.as_secs()
                );
            }
        }
    }
    if !ready {
        // stderr closed before ready: the process likely failed to start.
        let status = child.wait().await;
        anyhow::bail!("lark-cli event consumer exited before ready marker ({status:?})");
    }
    tracing::info!("lark-cli event consumer ready");

    // Drain remaining stderr in the background so the pipe never blocks.
    tokio::spawn(async move {
        while let Ok(Some(line)) = stderr_reader.next_line().await {
            tracing::debug!(line = %line, "lark-cli event consumer stderr");
        }
    });

    let mut stdout_reader = tokio::io::BufReader::new(stdout).lines();
    while let Some(line) = stdout_reader.next_line().await? {
        let Some(message) = parse_event_line(&line) else {
            continue;
        };
        router.dispatch(app_id, &message).await;
    }

    let status = child.wait().await;
    anyhow::bail!("lark-cli event consumer stream ended ({status:?})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn ext(keys: &[&str]) -> ExtensionCapabilities {
        let mut map = BTreeMap::new();
        for key in keys {
            map.insert((*key).to_string(), serde_json::Map::new());
        }
        map
    }

    #[test]
    fn extension_key_is_canonical() {
        assert_eq!(MCP_INPUT_EXTENSION_KEY, "mcp-input");
    }

    #[test]
    fn notification_method_is_canonical() {
        assert_eq!(MCP_INPUT_METHOD, "notifications/mcp-input");
    }

    #[test]
    fn declared_mcp_input_starts_subscriber() {
        assert!(mcp_input_declared(Some(&ext(&["mcp-input"]))));
    }

    #[test]
    fn no_extensions_does_not_start_subscriber() {
        assert!(!mcp_input_declared(None));
    }

    #[test]
    fn unrelated_extension_does_not_start_subscriber() {
        assert!(!mcp_input_declared(Some(&ext(&["other-extension"]))));
    }

    #[test]
    fn event_consume_argv_targets_receive_event() {
        let argv = event_consume_argv(Identity::Bot, None);
        assert_eq!(
            argv,
            vec![
                "lark-cli",
                "event",
                "consume",
                "im.message.receive_v1",
                "--as",
                "bot"
            ]
        );
        // A bound thread scopes the consumer to its app via --profile.
        let scoped = event_consume_argv(Identity::Bot, Some("cli_x"));
        assert!(scoped.windows(2).any(|w| w == ["--profile", "cli_x"]));
    }
}
