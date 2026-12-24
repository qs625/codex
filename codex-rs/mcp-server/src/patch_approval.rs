use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use protocol::ThreadId;
use protocol::protocol::FileChange;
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

#[derive(Debug, Deserialize, Serialize)]
pub struct PatchApprovalElicitRequestParams {
    pub message: String,
    #[serde(rename = "requestedSchema")]
    pub requested_schema: Value,
    #[serde(rename = "threadId")]
    pub thread_id: ThreadId,
    pub codex_elicitation: String,
    pub codex_mcp_tool_call_id: String,
    pub codex_event_id: String,
    pub codex_call_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_grant_root: Option<PathBuf>,
    pub codex_changes: HashMap<PathBuf, FileChange>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PatchApprovalResponse {
    pub decision: ReviewDecision,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle_patch_approval_request<T: CodexToolSession + 'static>(
    call_id: String,
    reason: Option<String>,
    grant_root: Option<PathBuf>,
    changes: HashMap<PathBuf, FileChange>,
    outgoing: Arc<OutgoingMessageSender>,
    codex: Arc<T>,
    request_id: RequestId,
    tool_call_id: String,
    event_id: String,
    thread_id: ThreadId,
) {
    let approval_id = call_id.clone();
    let mut message_lines = Vec::new();
    if let Some(r) = &reason {
        message_lines.push(r.clone());
    }
    message_lines.push("Allow Codex to apply proposed code changes?".to_string());

    let params = PatchApprovalElicitRequestParams {
        message: message_lines.join("\n"),
        requested_schema: json!({"type":"object","properties":{}}),
        thread_id,
        codex_elicitation: "patch-approval".to_string(),
        codex_mcp_tool_call_id: tool_call_id,
        codex_event_id: event_id,
        codex_call_id: call_id,
        codex_reason: reason,
        codex_grant_root: grant_root,
        codex_changes: changes,
    };
    let params_json = match serde_json::to_value(&params) {
        Ok(value) => value,
        Err(err) => {
            let message = format!("Failed to serialize PatchApprovalElicitRequestParams: {err}");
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
        on_patch_approval_response(
            approval_id,
            pending_request_id,
            on_response,
            outgoing_for_wait,
            codex,
        )
        .await;
    });
}

async fn on_patch_approval_response<T: CodexToolSession + 'static>(
    approval_id: String,
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    codex: Arc<T>,
) {
    resolve_patch_approval_response(
        approval_id,
        pending_request_id,
        receiver,
        outgoing,
        CLIENT_REQUEST_TIMEOUT,
        codex,
    )
    .await;
}

async fn resolve_patch_approval_response<T: CodexToolSession + 'static>(
    approval_id: String,
    pending_request_id: RequestId,
    receiver: tokio::sync::oneshot::Receiver<serde_json::Value>,
    outgoing: Arc<OutgoingMessageSender>,
    timeout: std::time::Duration,
    codex: Arc<T>,
) {
    let response = outgoing
        .await_client_response(pending_request_id, receiver, timeout)
        .await;
    let value = match response {
        Ok(value) => value,
        Err(err) => {
            error!("request failed: {err}");
            if let Err(submit_err) = codex
                .submit(Op::PatchApproval {
                    id: approval_id.clone(),
                    decision: ReviewDecision::Denied,
                })
                .await
            {
                error!("failed to submit denied PatchApproval after request failure: {submit_err}");
            }
            return;
        }
    };

    let response = serde_json::from_value::<PatchApprovalResponse>(value).unwrap_or_else(|err| {
        error!("failed to deserialize PatchApprovalResponse: {err}");
        PatchApprovalResponse {
            decision: ReviewDecision::Denied,
        }
    });

    if let Err(err) = codex
        .submit(Op::PatchApproval {
            id: approval_id,
            decision: response.decision,
        })
        .await
    {
        error!("failed to submit PatchApproval: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::error::ProtocolResult;
    use std::sync::Mutex as StdMutex;
    use tokio::sync::mpsc;

    #[derive(Default)]
    struct RecordedOps {
        ops: Vec<Op>,
    }

    #[derive(Clone)]
    struct RecordingSession {
        recorded: Arc<StdMutex<RecordedOps>>,
    }

    impl CodexToolSession for RecordingSession {
        fn next_event(
            &self,
        ) -> impl std::future::Future<Output = ProtocolResult<protocol::protocol::Event>> + Send + '_
        {
            std::future::pending()
        }

        fn submit(
            &self,
            op: Op,
        ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
            self.recorded.lock().unwrap().ops.push(op);
            std::future::ready(Ok("submission-id".to_string()))
        }
    }

    #[tokio::test]
    async fn patch_approval_timeout_submits_denied_and_clears_callback() {
        let recorded = Arc::new(StdMutex::new(RecordedOps::default()));
        let (tx, _rx) = mpsc::unbounded_channel();
        let outgoing = Arc::new(OutgoingMessageSender::new(tx));
        let (pending_request_id, response_rx) = outgoing
            .send_request("elicitation/create", Some(json!({})))
            .await;
        assert_eq!(outgoing.pending_request_count().await, 1);

        resolve_patch_approval_response(
            "call-1".to_string(),
            pending_request_id,
            response_rx,
            Arc::clone(&outgoing),
            std::time::Duration::from_millis(10),
            Arc::new(RecordingSession {
                recorded: Arc::clone(&recorded),
            }),
        )
        .await;

        assert_eq!(outgoing.pending_request_count().await, 0);
        assert_eq!(
            recorded.lock().unwrap().ops,
            vec![Op::PatchApproval {
                id: "call-1".to_string(),
                decision: ReviewDecision::Denied,
            }]
        );
    }
}
