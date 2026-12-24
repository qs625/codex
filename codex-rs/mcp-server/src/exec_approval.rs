use std::path::PathBuf;
use std::sync::Arc;

use protocol::ThreadId;
use protocol::parse_command::ParsedCommand;
use protocol::protocol::Op;
use protocol::protocol::ReviewDecision;
use rmcp::model::ErrorData;
use rmcp::model::RequestId;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tracing::error;

use crate::codex_tool_runner::CodexToolSession;
use crate::outgoing_message::CLIENT_REQUEST_TIMEOUT;
use crate::outgoing_message::OutgoingMessageSender;

/// Conforms to the MCP elicitation request params shape, so it can be used as
/// the `params` field of an `elicitation/create` request.
#[derive(Debug, Deserialize, Serialize)]
pub struct ExecApprovalElicitRequestParams {
    // These fields are required so that `params`
    // conforms to ElicitRequestParams.
    pub message: String,

    #[serde(rename = "requestedSchema")]
    pub requested_schema: Value,

    // These are additional fields the client can use to
    // correlate the request with the codex tool call.
    #[serde(rename = "threadId")]
    pub thread_id: ThreadId,
    pub codex_elicitation: String,
    pub codex_mcp_tool_call_id: String,
    pub codex_event_id: String,
    pub codex_call_id: String,
    pub codex_command: Vec<String>,
    pub codex_cwd: PathBuf,
    pub codex_parsed_cmd: Vec<ParsedCommand>,
}

// TODO(mbolin): ExecApprovalResponse does not conform to ElicitResult. See:
// - https://github.com/modelcontextprotocol/modelcontextprotocol/blob/f962dc1780fa5eed7fb7c8a0232f1fc83ef220cd/schema/2025-06-18/schema.json#L617-L636
// - https://modelcontextprotocol.io/specification/draft/client/elicitation#protocol-messages
// It should have "action" and "content" fields.
#[derive(Debug, Serialize, Deserialize)]
pub struct ExecApprovalResponse {
    pub decision: ReviewDecision,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle_exec_approval_request<T: CodexToolSession + 'static>(
    command: Vec<String>,
    cwd: PathBuf,
    outgoing: Arc<crate::outgoing_message::OutgoingMessageSender>,
    codex: Arc<T>,
    request_id: RequestId,
    tool_call_id: String,
    event_id: String,
    call_id: String,
    approval_id: String,
    codex_parsed_cmd: Vec<ParsedCommand>,
    thread_id: ThreadId,
) {
    let escaped_command =
        shlex::try_join(command.iter().map(String::as_str)).unwrap_or_else(|_| command.join(" "));
    let message = format!(
        "Allow Codex to run `{escaped_command}` in `{cwd}`?",
        cwd = cwd.to_string_lossy()
    );

    let params = ExecApprovalElicitRequestParams {
        message,
        requested_schema: json!({"type":"object","properties":{}}),
        thread_id,
        codex_elicitation: "exec-approval".to_string(),
        codex_mcp_tool_call_id: tool_call_id,
        codex_event_id: event_id.clone(),
        codex_call_id: call_id,
        codex_command: command,
        codex_cwd: cwd,
        codex_parsed_cmd,
    };
    let params_json = match serde_json::to_value(&params) {
        Ok(value) => value,
        Err(err) => {
            let message = format!("Failed to serialize ExecApprovalElicitRequestParams: {err}");
            error!("{message}");

            outgoing
                .send_error(request_id, ErrorData::invalid_params(message, None))
                .await;

            return;
        }
    };

    let (pending_request_id, on_response) = outgoing
        .send_request("elicitation/create", Some(params_json))
        .await;

    // Listen for the response on a separate task so we don't block the main agent loop.
    let outgoing_for_wait = Arc::clone(&outgoing);
    tokio::spawn(async move {
        on_exec_approval_response(
            approval_id,
            event_id,
            pending_request_id,
            on_response,
            outgoing_for_wait,
            codex,
        )
        .await;
    });
}

async fn on_exec_approval_response<T: CodexToolSession + 'static>(
    approval_id: String,
    event_id: String,
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    codex: Arc<T>,
) {
    submit_exec_approval_response(
        approval_id,
        event_id,
        pending_request_id,
        receiver,
        outgoing,
        |op| {
            let codex = Arc::clone(&codex);
            async move { codex.submit(op).await }
        },
    )
    .await;
}

/// Resolves the MCP client's response into a decision and always submits it, so
/// a closed response channel cannot leave the exec approval pending forever.
async fn submit_exec_approval_response<F, Fut>(
    approval_id: String,
    event_id: String,
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    submit: F,
) where
    F: FnOnce(Op) -> Fut,
    Fut: std::future::Future<Output = Result<String, protocol::error::ProtocolErr>>,
{
    submit_exec_approval_response_with_timeout(
        approval_id,
        event_id,
        pending_request_id,
        receiver,
        outgoing,
        CLIENT_REQUEST_TIMEOUT,
        submit,
    )
    .await;
}

async fn submit_exec_approval_response_with_timeout<F, Fut>(
    approval_id: String,
    event_id: String,
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    timeout: std::time::Duration,
    submit: F,
) where
    F: FnOnce(Op) -> Fut,
    Fut: std::future::Future<Output = Result<String, protocol::error::ProtocolErr>>,
{
    let decision =
        resolve_exec_approval_decision(pending_request_id, receiver, outgoing, timeout).await;
    if let Err(err) = submit(Op::ExecApproval {
        id: approval_id,
        turn_id: Some(event_id),
        decision,
    })
    .await
    {
        error!("failed to submit ExecApproval: {err}");
    }
}

/// Turns the MCP client's response channel outcome into the decision to submit.
///
/// A closed/dropped response channel means the client never answered; we deny
/// the request to be conservative so the pending approval does not hang, which
/// mirrors `patch_approval.rs`. An undeserializable payload is also denied.
async fn resolve_exec_approval_decision(
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    timeout: std::time::Duration,
) -> ReviewDecision {
    let response = outgoing
        .await_client_response(pending_request_id, receiver, timeout)
        .await;
    let value = match response {
        Ok(value) => value,
        Err(err) => {
            error!("request failed: {err}");
            return ReviewDecision::Denied;
        }
    };

    // Try to deserialize `value` and then make the appropriate call to `codex`.
    serde_json::from_value::<ExecApprovalResponse>(value)
        .map(|response| response.decision)
        .unwrap_or_else(|err| {
            error!("failed to deserialize ExecApprovalResponse: {err}");
            // If we cannot deserialize the response, we deny the request to be
            // conservative.
            ReviewDecision::Denied
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use protocol::error::ProtocolResult;
    use std::sync::Mutex as StdMutex;
    use tokio::sync::mpsc;

    #[derive(Default)]
    struct RecordedOps {
        ops: Vec<Op>,
        fail_submit: bool,
    }

    async fn submit_and_record(
        recorded: Arc<StdMutex<RecordedOps>>,
        op: Op,
    ) -> ProtocolResult<String> {
        let mut guard = recorded.lock().expect("recorded ops mutex poisoned");
        if guard.fail_submit {
            return Err(protocol::error::ProtocolErr::InternalAgentDied);
        }
        guard.ops.push(op);
        Ok("submission-id".to_string())
    }

    fn outgoing_sender() -> (
        Arc<OutgoingMessageSender>,
        mpsc::UnboundedReceiver<crate::outgoing_message::OutgoingMessage>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Arc::new(OutgoingMessageSender::new(tx)), rx)
    }

    #[tokio::test]
    async fn closed_exec_approval_response_channel_submits_denied() {
        let recorded = Arc::new(StdMutex::new(RecordedOps::default()));
        let (tx, rx) = tokio::sync::oneshot::channel::<serde_json::Value>();
        drop(tx);
        let (outgoing, _outgoing_rx) = outgoing_sender();
        let recorder = Arc::clone(&recorded);
        submit_exec_approval_response(
            "approval-1".to_string(),
            "event-1".to_string(),
            RequestId::Number(1),
            rx,
            outgoing,
            move |op| submit_and_record(recorder, op),
        )
        .await;
        assert_eq!(
            recorded.lock().unwrap().ops,
            vec![Op::ExecApproval {
                id: "approval-1".to_string(),
                turn_id: Some("event-1".to_string()),
                decision: ReviewDecision::Denied,
            }]
        );
    }

    #[tokio::test]
    async fn closed_response_channel_logs_instead_of_panicking_when_submit_fails() {
        let recorded = Arc::new(StdMutex::new(RecordedOps {
            ops: Vec::new(),
            fail_submit: true,
        }));
        let (tx, rx) = tokio::sync::oneshot::channel::<serde_json::Value>();
        drop(tx);
        let (outgoing, _outgoing_rx) = outgoing_sender();
        let recorder = Arc::clone(&recorded);
        submit_exec_approval_response(
            "approval-1".to_string(),
            "event-1".to_string(),
            RequestId::Number(1),
            rx,
            outgoing,
            move |op| submit_and_record(recorder, op),
        )
        .await;
        assert!(recorded.lock().unwrap().ops.is_empty());
    }

    #[tokio::test]
    async fn answered_response_channel_submits_the_reported_decision() {
        let recorded = Arc::new(StdMutex::new(RecordedOps::default()));
        let (tx, rx) = tokio::sync::oneshot::channel::<serde_json::Value>();
        tx.send(json!({"decision": "approved"})).unwrap();
        let (outgoing, _outgoing_rx) = outgoing_sender();
        let recorder = Arc::clone(&recorded);
        submit_exec_approval_response(
            "approval-2".to_string(),
            "event-2".to_string(),
            RequestId::Number(2),
            rx,
            outgoing,
            move |op| submit_and_record(recorder, op),
        )
        .await;
        assert_eq!(
            recorded.lock().unwrap().ops,
            vec![Op::ExecApproval {
                id: "approval-2".to_string(),
                turn_id: Some("event-2".to_string()),
                decision: ReviewDecision::Approved,
            }]
        );
    }

    #[tokio::test]
    async fn malformed_response_payload_submits_denied() {
        let recorded = Arc::new(StdMutex::new(RecordedOps::default()));
        let (tx, rx) = tokio::sync::oneshot::channel::<serde_json::Value>();
        tx.send(json!({"not_a_decision": true})).unwrap();
        let (outgoing, _outgoing_rx) = outgoing_sender();
        let recorder = Arc::clone(&recorded);
        submit_exec_approval_response(
            "approval-3".to_string(),
            "event-3".to_string(),
            RequestId::Number(3),
            rx,
            outgoing,
            move |op| submit_and_record(recorder, op),
        )
        .await;
        assert_eq!(
            recorded.lock().unwrap().ops,
            vec![Op::ExecApproval {
                id: "approval-3".to_string(),
                turn_id: Some("event-3".to_string()),
                decision: ReviewDecision::Denied,
            }]
        );
    }

    #[tokio::test]
    async fn timeout_submits_denied_and_clears_pending_callback() {
        let recorded = Arc::new(StdMutex::new(RecordedOps::default()));
        let (outgoing, _outgoing_rx) = outgoing_sender();
        let (pending_request_id, rx) = outgoing
            .send_request("elicitation/create", Some(json!({})))
            .await;
        assert_eq!(outgoing.pending_request_count().await, 1);

        let recorder = Arc::clone(&recorded);
        submit_exec_approval_response_with_timeout(
            "approval-4".to_string(),
            "event-4".to_string(),
            pending_request_id,
            rx,
            Arc::clone(&outgoing),
            std::time::Duration::from_millis(10),
            move |op| submit_and_record(recorder, op),
        )
        .await;
        assert_eq!(
            outgoing.pending_request_count().await,
            0,
            "timed-out request must not remain in the callback map"
        );
        assert_eq!(
            recorded.lock().unwrap().ops,
            vec![Op::ExecApproval {
                id: "approval-4".to_string(),
                turn_id: Some("event-4".to_string()),
                decision: ReviewDecision::Denied,
            }]
        );
    }
}
