//! Inbound push subscriber: drives `lark-cli event consume` and forwards each
//! decoded message into the MCP client as an `mcp-input` notification.
//!
//! Lifecycle contract:
//! - Only started when the client declared an `mcp-input` capability extension
//!   (see [`subscriber_method`]).
//! - stdin is held open (not dropped) so the CLI never sees EOF and shuts down.
//! - stderr is read until the `[event] ready event_key=` marker appears; only
//!   then do we start reading stdout. This avoids racing the handshake.
//! - stdout is parsed as NDJSON, one event per line.
//! - On unexpected exit the subscriber restarts exactly once within the server
//!   lifetime; further exits are logged and left dead (no infinite restart).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rmcp::model::CustomNotification;
use rmcp::model::ExtensionCapabilities;
use rmcp::model::ServerNotification;
use rmcp::service::Peer;
use rmcp::service::RoleServer;
use tokio::io::AsyncBufReadExt;
use tokio::process::Command;

use crate::cli::Identity;
use crate::cli::event_consume_argv;
use crate::events::notification_params;
use crate::events::parse_event_line;

/// New capability extension key. The in-repo kernel currently advertises the
/// legacy `io.codex/mcp-input` key, so this branch only activates once the kernel
/// and `rmcp-client` handler are migrated together (see `MCP_INPUT_METHOD` in
/// `rmcp-client/src/elicitation_client_service.rs`).
pub const MORPHEUS_MCP_INPUT_KEY: &str = "io.morpheus/mcp-input";

/// Legacy capability extension key advertised by the current in-repo kernel.
pub const CODEX_MCP_INPUT_KEY: &str = "io.codex/mcp-input";

/// How long to wait for the `[event] ready` marker before giving up.
pub const READY_TIMEOUT: Duration = Duration::from_secs(30);

/// Which `mcp-input` notification method to emit, chosen from the extension the
/// client actually declared. Emitting exactly one avoids double-delivery on
/// kernels that accept both keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriberMethod {
    Morpheus,
    Codex,
}

impl SubscriberMethod {
    /// The MCP notification method string for this subscriber.
    pub fn method(self) -> &'static str {
        match self {
            SubscriberMethod::Morpheus => "notifications/io.morpheus/mcp-input",
            SubscriberMethod::Codex => "notifications/io.codex/mcp-input",
        }
    }
}

/// Decide whether to start the subscriber and which method to emit.
///
/// Prefers the legacy `io.codex/mcp-input` key when it is declared, because the
/// current in-repo kernel handler only accepts `notifications/io.codex/mcp-input`;
/// `io.morpheus/mcp-input` is used only when the client declares it alone (i.e.
/// after the kernel + handler have migrated together). Returns `None` when
/// neither is declared.
pub fn subscriber_method(extensions: Option<&ExtensionCapabilities>) -> Option<SubscriberMethod> {
    let extensions = extensions?;
    if extensions.contains_key(CODEX_MCP_INPUT_KEY) {
        Some(SubscriberMethod::Codex)
    } else if extensions.contains_key(MORPHEUS_MCP_INPUT_KEY) {
        Some(SubscriberMethod::Morpheus)
    } else {
        None
    }
}

/// Handle to the running subscriber task. Dropping the server aborts the task.
pub struct Subscriber {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Subscriber {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Subscriber {
    /// Spawn the subscriber loop. Inbound `im.message.receive_v1` is bot-only in
    /// `lark-cli`, so the subscriber always runs as bot regardless of the
    /// outbound sending identity. The `restart_allowed` flag is shared with the
    /// loop and guarantees at most one restart across the server lifetime.
    pub fn spawn(method: SubscriberMethod, peer: Peer<RoleServer>) -> Self {
        let restart_allowed = Arc::new(AtomicBool::new(true));
        let task = tokio::spawn(async move {
            run_supervisor(method, peer, restart_allowed).await;
        });
        Self { task }
    }
}

async fn run_supervisor(
    method: SubscriberMethod,
    peer: Peer<RoleServer>,
    restart_allowed: Arc<AtomicBool>,
) {
    let identity = Identity::Bot;
    if let Err(err) = run_once(identity, method, peer.clone()).await {
        tracing::warn!(error = %err, "lark-cli event consumer exited with error");
    }

    // Exactly one restart for the server lifetime.
    if restart_allowed.swap(false, Ordering::SeqCst) {
        tracing::info!("restarting lark-cli event consumer once after exit");
        if let Err(err) = run_once(identity, method, peer).await {
            tracing::warn!(error = %err, "lark-cli event consumer restart exited with error");
        }
    } else {
        tracing::warn!(
            "lark-cli event consumer exited again; not restarting (restart budget spent)"
        );
    }
}

/// Spawn the CLI, wait for the ready marker, then stream events until the
/// process exits.
async fn run_once(
    identity: Identity,
    method: SubscriberMethod,
    peer: Peer<RoleServer>,
) -> anyhow::Result<()> {
    let argv = event_consume_argv(identity);
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("lark-cli argv must not be empty"))?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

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
        let params = notification_params(&message);
        let notification = CustomNotification::new(method.method(), Some(params));
        if let Err(err) = peer
            .send_notification(ServerNotification::CustomNotification(notification))
            .await
        {
            tracing::warn!(error = %err, "failed to forward lark message push");
            break;
        }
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
    fn no_extensions_means_no_subscriber() {
        assert_eq!(subscriber_method(None), None);
    }

    #[test]
    fn morpheus_key_selects_morpheus_method() {
        assert_eq!(
            subscriber_method(Some(&ext(&["io.morpheus/mcp-input"]))),
            Some(SubscriberMethod::Morpheus)
        );
        assert_eq!(
            SubscriberMethod::Morpheus.method(),
            "notifications/io.morpheus/mcp-input"
        );
    }

    #[test]
    fn legacy_codex_key_selects_codex_method() {
        assert_eq!(
            subscriber_method(Some(&ext(&["io.codex/mcp-input"]))),
            Some(SubscriberMethod::Codex)
        );
        assert_eq!(
            SubscriberMethod::Codex.method(),
            "notifications/io.codex/mcp-input"
        );
    }

    #[test]
    fn codex_key_wins_when_both_declared_for_current_handler() {
        assert_eq!(
            subscriber_method(Some(&ext(&["io.codex/mcp-input", "io.morpheus/mcp-input"]))),
            Some(SubscriberMethod::Codex)
        );
    }

    #[test]
    fn unrelated_extension_does_not_start_subscriber() {
        assert_eq!(
            subscriber_method(Some(&ext(&["io.modelcontextprotocol/ui"]))),
            None
        );
    }

    #[test]
    fn event_consume_argv_targets_receive_event() {
        let argv = event_consume_argv(Identity::Bot);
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
    }
}
