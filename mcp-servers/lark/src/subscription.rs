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
use std::time::Duration;

use rmcp::model::ExtensionCapabilities;
use tokio::io::AsyncBufReadExt;
use tokio::process::Command;

use crate::cli::Identity;
use crate::cli::event_consume_argv;
use crate::cli::get_messages_argv;
use crate::cli::run_json;
use crate::cli::with_optional_profile;
use crate::events::InboundMessage;
use crate::events::attach_quoted;
use crate::events::extract_quoted_message;
use crate::events::parse_event_line;
use crate::router::InboundRouter;

/// Canonical capability extension key the client advertises to enable inbound
/// server-pushed inputs.
pub const MCP_INPUT_EXTENSION_KEY: &str = "mcp-input";

/// Canonical MCP notification method for server-pushed inputs.
pub const MCP_INPUT_METHOD: &str = "notifications/mcp-input";

/// How long to wait for the `[event] ready` marker before giving up.
pub const READY_TIMEOUT: Duration = Duration::from_secs(30);

/// How long to wait for the child to exit after its stderr closed before the
/// ready marker appeared. Without this bound a wedged child that closed stderr
/// would hang the supervisor forever, so neither the restart budget nor
/// `on_consumer_stopped` would ever fire.
pub const EARLY_EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Bound for the best-effort quoted-message lookup so a slow `lark-cli` never
/// delays delivering the inbound message itself.
pub const QUOTED_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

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
    /// the outbound sending identity.
    pub fn spawn(
        router: Arc<InboundRouter>,
        app_id: Option<String>,
        profile: Option<String>,
    ) -> Self {
        let task = tokio::spawn(async move {
            run_supervisor(router, app_id, profile).await;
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
        let status = match tokio::time::timeout(EARLY_EXIT_TIMEOUT, child.wait()).await {
            Ok(status) => status,
            Err(_) => anyhow::bail!(
                "lark-cli event consumer closed stderr before ready but did not exit within {}s",
                EARLY_EXIT_TIMEOUT.as_secs()
            ),
        };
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
    // Delivery order must match event order. Each message resolves its quoted
    // parent concurrently (bounded by QUOTED_LOOKUP_TIMEOUT) but waits for the
    // previous message to be dispatched before it dispatches.
    let mut previous_delivery: Option<tokio::sync::oneshot::Receiver<()>> = None;
    while let Some(line) = stdout_reader.next_line().await? {
        let Some(message) = parse_event_line(&line) else {
            continue;
        };
        let router = Arc::clone(&router);
        let app_id = app_id.map(str::to_string);
        let profile = profile.map(str::to_string);
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let wait_for_previous = previous_delivery.take();
        previous_delivery = Some(done_rx);
        tokio::spawn(async move {
            let mut message = message;
            attach_quoted_lookup(identity, profile.as_deref(), &mut message).await;
            if let Some(wait_for_previous) = wait_for_previous {
                let _ = wait_for_previous.await;
            }
            router.dispatch(app_id.as_deref(), &message).await;
            let _ = done_tx.send(());
        });
    }

    let status = child.wait().await;
    anyhow::bail!("lark-cli event consumer stream ended ({status:?})")
}

/// Resolve the quoted parent message for an inbound reply and merge its compact
/// facts into the message's structured `text` envelope (`quoted`). Best-effort:
/// a failed lookup or timeout is logged and the message is delivered as-is.
async fn attach_quoted_lookup(
    identity: Identity,
    profile: Option<&str>,
    message: &mut InboundMessage,
) {
    let Some(target) = message.quoted_target().map(str::to_string) else {
        return;
    };
    let argv = with_optional_profile(
        get_messages_argv(identity, std::slice::from_ref(&target)),
        profile,
    );
    let response = match tokio::time::timeout(QUOTED_LOOKUP_TIMEOUT, run_json(&argv)).await {
        Ok(Ok(response)) => response,
        Ok(Err(err)) => {
            tracing::warn!(
                input_id = %message.input_id,
                quoted_message_id = %target,
                error = %err,
                "failed to fetch quoted message; delivering without quote"
            );
            return;
        }
        Err(_) => {
            tracing::warn!(
                input_id = %message.input_id,
                quoted_message_id = %target,
                "timed out fetching quoted message; delivering without quote"
            );
            return;
        }
    };
    if !merge_quoted_response(message, &target, &response) {
        tracing::warn!(
            input_id = %message.input_id,
            quoted_message_id = %target,
            "quoted message not present in mget response; delivering without quote"
        );
    }
}

/// Merge the quoted message from an `im +messages-mget` response into the
/// inbound message. Returns whether the quote was attached.
fn merge_quoted_response(
    message: &mut InboundMessage,
    target: &str,
    response: &serde_json::Value,
) -> bool {
    let Some(quoted) = extract_quoted_message(response, target) else {
        return false;
    };
    attach_quoted(message, quoted)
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

    #[test]
    fn merge_quoted_response_attaches_quote_to_inbound_text() {
        let line = serde_json::json!({
            "message_id": "om_child",
            "message_type": "text",
            "content": "同意",
            "chat_id": "oc_group",
            "reply_to": "om_parent"
        })
        .to_string();
        let mut message = parse_event_line(&line).expect("event should parse");
        let response = serde_json::json!({
            "messages": [{
                "message_id": "om_parent",
                "msg_type": "text",
                "create_time": "1700000000000",
                "sender": {"name": "Alice"},
                "content": "明天上午十点开会"
            }]
        });
        assert!(merge_quoted_response(&mut message, "om_parent", &response));
        let text: serde_json::Value = serde_json::from_str(&message.text).expect("structured json");
        assert_eq!(text["quoted"]["message_id"], serde_json::json!("om_parent"));
        assert_eq!(text["quoted"]["sender_name"], serde_json::json!("Alice"));
        assert_eq!(
            text["quoted"]["content"],
            serde_json::json!("明天上午十点开会")
        );
        assert_eq!(text["text"], serde_json::json!("同意"));

        // A response that does not contain the target leaves the message alone.
        let mut plain = parse_event_line(&line).expect("event should parse");
        let before = plain.text.clone();
        assert!(!merge_quoted_response(
            &mut plain,
            "om_parent",
            &serde_json::json!({"messages": []})
        ));
        assert_eq!(plain.text, before);
    }
}
