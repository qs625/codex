//! Asynchronous worker that executes a **Codex** tool-call inside a spawned
//! Tokio task. Separated from `message_processor.rs` to keep that file small
//! and to make future feature-growth easier to manage.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use crate::exec_approval::handle_exec_approval_request;
use crate::outgoing_message::OutgoingMessageSender;
use crate::outgoing_message::OutgoingNotificationMeta;
use crate::patch_approval::handle_patch_approval_request;
use protocol::ThreadId;
use protocol::error::ProtocolResult;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecApprovalRequestEvent;
use protocol::protocol::Op;
use protocol::protocol::Submission;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::TurnCompleteEvent;
use protocol::user_input::UserInput;
use rmcp::model::CallToolResult;
use rmcp::model::Content;
use rmcp::model::RequestId;
use serde_json::json;
use thread_service::SessionThread;
use thread_service::NewThread;
use thread_service::ThreadService;
use thread_service::config::Config as CodexConfig;
use tokio::sync::Mutex;

/// Minimal session interface needed by the MCP tool runner. Keeping this
/// internal lets tests drive terminal events without constructing a full
/// session, while production continues to use [`SessionThread`] directly.
pub(crate) trait CodexToolSession: Send + Sync {
    fn next_event(&self) -> impl Future<Output = ProtocolResult<Event>> + Send + '_;
    fn submit(&self, op: Op) -> impl Future<Output = ProtocolResult<String>> + Send + '_;
}

impl CodexToolSession for SessionThread {
    fn next_event(&self) -> impl Future<Output = ProtocolResult<Event>> + Send + '_ {
        SessionThread::next_event(self)
    }

    fn submit(&self, op: Op) -> impl Future<Output = ProtocolResult<String>> + Send + '_ {
        SessionThread::submit(self, op)
    }
}

/// To adhere to MCP `tools/call` response format, include the Codex
/// `threadId` in the `structured_content` field of the response.
/// Some MCP clients ignore `content` when `structuredContent` is present, so
/// mirror the text there as well.
pub(crate) fn create_call_tool_result_with_thread_id(
    thread_id: ThreadId,
    text: String,
    is_error: Option<bool>,
) -> CallToolResult {
    let content = vec![Content::text(text.clone())];
    let structured_content = json!({
        "threadId": thread_id,
        "content": text,
    });
    CallToolResult {
        content,
        is_error,
        structured_content: Some(structured_content),
        meta: None,
    }
}

/// Remove the request from the cancellation map before sending its terminal
/// response. Removing first ensures a cancellation racing with completion
/// cannot observe a stale entry, and a client reusing the request id after
/// receiving the response cannot have its new entry removed by this call.
async fn finish_tool_call(
    thread_id: ThreadId,
    request_id: RequestId,
    text: String,
    is_error: Option<bool>,
    outgoing: &OutgoingMessageSender,
    running_requests_id_to_codex_uuid: &Mutex<HashMap<RequestId, ThreadId>>,
) {
    running_requests_id_to_codex_uuid
        .lock()
        .await
        .remove(&request_id);
    let result = create_call_tool_result_with_thread_id(thread_id, text, is_error);
    outgoing.send_response(request_id, result).await;
}

/// Run a complete Codex session and stream events back to the client.
///
/// On completion (success or error) the function sends the appropriate
/// `tools/call` response so the LLM can continue the conversation.
pub(crate) async fn run_codex_tool_session(
    id: RequestId,
    initial_prompt: String,
    config: CodexConfig,
    outgoing: Arc<OutgoingMessageSender>,
    thread_service: Arc<ThreadService>,
    running_requests_id_to_codex_uuid: Arc<Mutex<HashMap<RequestId, ThreadId>>>,
) {
    let NewThread {
        thread_id,
        thread,
        session_configured,
    } = match thread_service.start_thread(config).await {
        Ok(res) => res,
        Err(e) => {
            let result = CallToolResult::error(vec![Content::text(format!(
                "Failed to start Codex session: {e}"
            ))]);
            outgoing.send_response(id.clone(), result).await;
            return;
        }
    };

    let session_configured_event = Event {
        // Use a fake id value for now.
        id: "".to_string(),
        msg: EventMsg::SessionConfigured(session_configured),
    };
    outgoing
        .send_event_as_notification(
            &session_configured_event,
            Some(OutgoingNotificationMeta {
                request_id: Some(id.clone()),
                thread_id: Some(thread_id),
            }),
        )
        .await;

    // Use the original MCP request ID as the `sub_id` for the Codex submission so that
    // any events emitted for this tool-call can be correlated with the
    // originating `tools/call` request.
    let sub_id = id.to_string();
    running_requests_id_to_codex_uuid
        .lock()
        .await
        .insert(id.clone(), thread_id);
    let submission = Submission {
        id: sub_id,
        op: Op::from(vec![UserInput::Text {
            text: initial_prompt,
            // MCP tool prompts are plain text with no UI element ranges.
            text_elements: Vec::new(),
        }]),
        trace: None,
    };

    if let Err(e) = thread.submit_with_id(submission).await {
        tracing::error!("Failed to submit initial prompt: {e}");
        finish_tool_call(
            thread_id,
            id,
            format!("Failed to submit initial prompt: {e}"),
            Some(true),
            outgoing.as_ref(),
            running_requests_id_to_codex_uuid.as_ref(),
        )
        .await;
        return;
    }

    run_codex_tool_session_inner(
        thread_id,
        thread,
        outgoing,
        id,
        running_requests_id_to_codex_uuid,
    )
    .await;
}

pub(crate) async fn run_codex_tool_session_reply(
    thread_id: ThreadId,
    thread: Arc<SessionThread>,
    outgoing: Arc<OutgoingMessageSender>,
    request_id: RequestId,
    prompt: String,
    running_requests_id_to_codex_uuid: Arc<Mutex<HashMap<RequestId, ThreadId>>>,
) {
    running_requests_id_to_codex_uuid
        .lock()
        .await
        .insert(request_id.clone(), thread_id);
    if let Err(e) = thread
        .submit(Op::from(vec![UserInput::Text {
            text: prompt,
            // MCP tool prompts are plain text with no UI element ranges.
            text_elements: Vec::new(),
        }]))
        .await
    {
        tracing::error!("Failed to submit user input: {e}");
        finish_tool_call(
            thread_id,
            request_id,
            format!("Failed to submit user input: {e}"),
            Some(true),
            outgoing.as_ref(),
            running_requests_id_to_codex_uuid.as_ref(),
        )
        .await;
        return;
    }

    run_codex_tool_session_inner(
        thread_id,
        thread,
        outgoing,
        request_id,
        running_requests_id_to_codex_uuid,
    )
    .await;
}

async fn run_codex_tool_session_inner<T: CodexToolSession + 'static>(
    thread_id: ThreadId,
    thread: Arc<T>,
    outgoing: Arc<OutgoingMessageSender>,
    request_id: RequestId,
    running_requests_id_to_codex_uuid: Arc<Mutex<HashMap<RequestId, ThreadId>>>,
) {
    let request_id_str = request_id.to_string();

    // Stream events until the task needs to pause for user interaction or
    // completes.
    loop {
        match thread.next_event().await {
            Ok(event) => {
                outgoing
                    .send_event_as_notification(
                        &event,
                        Some(OutgoingNotificationMeta {
                            request_id: Some(request_id.clone()),
                            thread_id: Some(thread_id),
                        }),
                    )
                    .await;

                match event.msg {
                    EventMsg::ExecApprovalRequest(ev) => {
                        let approval_id = ev.effective_approval_id();
                        let ExecApprovalRequestEvent {
                            turn_id: _,
                            started_at_ms: _,
                            command,
                            cwd,
                            call_id,
                            display_item_id: _,
                            approval_id: _,
                            reason: _,
                            proposed_execpolicy_amendment: _,
                            proposed_network_policy_amendments: _,
                            parsed_cmd,
                            network_approval_context: _,
                            additional_permissions: _,
                            available_decisions: _,
                        } = ev;
                        handle_exec_approval_request(
                            command,
                            cwd.to_path_buf(),
                            outgoing.clone(),
                            thread.clone(),
                            request_id.clone(),
                            request_id_str.clone(),
                            event.id.clone(),
                            call_id,
                            approval_id,
                            parsed_cmd,
                            thread_id,
                        )
                        .await;
                        continue;
                    }
                    EventMsg::PlanDelta(_) => {
                        continue;
                    }
                    EventMsg::Error(err_event) => {
                        // Always respond in tools/call's expected shape, and include conversationId so the client can resume.
                        finish_tool_call(
                            thread_id,
                            request_id.clone(),
                            err_event.message,
                            Some(true),
                            outgoing.as_ref(),
                            running_requests_id_to_codex_uuid.as_ref(),
                        )
                        .await;
                        break;
                    }
                    EventMsg::Warning(_)
                    | EventMsg::GuardianWarning(_)
                    | EventMsg::ModelVerification(_)
                    | EventMsg::GuardianAssessment(_) => {
                        continue;
                    }
                    EventMsg::ElicitationRequest(event) => {
                        // This server never forwards elicitation requests to
                        // its MCP client, so the core session would otherwise
                        // wait forever on the pending responder. Decline
                        // explicitly, which matches the pre-`never`-change
                        // behavior for clients that cannot answer prompts.
                        if let Err(err) = thread
                            .submit(Op::ResolveElicitation {
                                server_name: event.server_name,
                                request_id: event.id,
                                decision: protocol::approvals::ElicitationAction::Decline,
                                content: None,
                                meta: None,
                            })
                            .await
                        {
                            tracing::warn!("failed to decline MCP elicitation: {err}");
                        }
                        continue;
                    }
                    EventMsg::ApplyPatchApprovalRequest(ApplyPatchApprovalRequestEvent {
                        call_id,
                        display_item_id: _,
                        turn_id: _,
                        started_at_ms: _,
                        reason,
                        grant_root,
                        changes,
                    }) => {
                        handle_patch_approval_request(
                            call_id,
                            reason,
                            grant_root,
                            changes,
                            outgoing.clone(),
                            thread.clone(),
                            request_id.clone(),
                            request_id_str.clone(),
                            event.id.clone(),
                            thread_id,
                        )
                        .await;
                        continue;
                    }
                    EventMsg::TurnComplete(TurnCompleteEvent {
                        last_agent_message, ..
                    }) => {
                        let text = last_agent_message.unwrap_or_default();
                        finish_tool_call(
                            thread_id,
                            request_id.clone(),
                            text,
                            /*is_error*/ None,
                            outgoing.as_ref(),
                            running_requests_id_to_codex_uuid.as_ref(),
                        )
                        .await;
                        break;
                    }
                    EventMsg::TurnAborted(event) => {
                        let reason = match event.reason {
                            TurnAbortReason::Cancelled => "cancelled",
                            TurnAbortReason::Interrupted => "interrupted",
                            TurnAbortReason::Replaced => "replaced",
                            TurnAbortReason::BudgetLimited => "budget limited",
                        };
                        finish_tool_call(
                            thread_id,
                            request_id.clone(),
                            format!("Codex turn aborted: {reason}"),
                            Some(true),
                            outgoing.as_ref(),
                            running_requests_id_to_codex_uuid.as_ref(),
                        )
                        .await;
                        break;
                    }
                    EventMsg::SessionConfigured(_) => {
                        tracing::error!("unexpected SessionConfigured event");
                    }
                    EventMsg::ThreadGoalUpdated(_) => {
                        // Ignore thread goal metadata updates in MCP tool runner.
                    }
                    EventMsg::ThreadSkillsUpdated(_) => {
                        // Ignore thread skill metadata updates in MCP tool runner.
                    }
                    EventMsg::ThreadRunConfigUpdated(_) => {
                        // Ignore thread run configuration metadata updates in MCP tool runner.
                    }
                    EventMsg::ThreadContextUsageUpdated(_) => {
                        // Ignore thread context usage metadata updates in MCP tool runner.
                    }
                    EventMsg::McpStartupUpdate(_) | EventMsg::McpStartupComplete(_) => {
                        // Ignored in MCP tool runner.
                    }
                    EventMsg::AgentMessage(AgentMessageEvent { .. }) => {
                        // TODO: think how we want to support this in the MCP
                    }
                    EventMsg::AgentReasoningRawContent(_)
                    | EventMsg::TurnStarted(_)
                    | EventMsg::TokenCount(_)
                    | EventMsg::AgentReasoning(_)
                    | EventMsg::AgentReasoningSectionBreak(_)
                    | EventMsg::McpToolCallBegin(_)
                    | EventMsg::McpToolCallEnd(_)
                    | EventMsg::BuiltinToolCallStarted(_)
                    | EventMsg::BuiltinToolCallCompleted(_)
                    | EventMsg::ExecCommandBegin(_)
                    | EventMsg::TerminalInteraction(_)
                    | EventMsg::ExecCommandOutputDelta(_)
                    | EventMsg::ExecCommandEnd(_)
                    | EventMsg::StreamError(_)
                    | EventMsg::RetryAttempt(_)
                    | EventMsg::PatchApplyBegin(_)
                    | EventMsg::PatchApplyUpdated(_)
                    | EventMsg::PatchApplyEnd(_)
                    | EventMsg::TurnDiff(_)
                    | EventMsg::WebSearchBegin(_)
                    | EventMsg::WebSearchEnd(_)
                    | EventMsg::UserMessage(_)
                    | EventMsg::ShutdownComplete
                    | EventMsg::ImageGenerationBegin(_)
                    | EventMsg::ImageGenerationEnd(_)
                    | EventMsg::ViewImageToolCall(_)
                    | EventMsg::RawResponseItem(_)
                    | EventMsg::EnteredReviewMode(_)
                    | EventMsg::ItemStarted(_)
                    | EventMsg::ItemCompleted(_)
                    | EventMsg::ItemRetracted(_)
                    | EventMsg::ClientRecovery(_)
                    | EventMsg::ModelStreamRecovery(_)
                    | EventMsg::ResponseItemStarted(_)
                    | EventMsg::ResponseItemCompleted(_)
                    | EventMsg::CommandWaitStarted(_)
                    | EventMsg::CommandWaitCompleted(_)
                    | EventMsg::CommandWriteStdinCompleted(_)
                    | EventMsg::CodeModeCellNotificationCompleted(_)
                    | EventMsg::CommandExecutionNotificationCompleted(_)
                    | EventMsg::WorkflowRunProgressCompleted(_)
                    | EventMsg::EventCommandEventCompleted(_)
                    | EventMsg::EventDrivenToolCompleted(_)
                    | EventMsg::InterAgentCommunicationCompleted(_)
                    | EventMsg::ThreadGoalUpdateCompleted(_)
                    | EventMsg::HookStarted(_)
                    | EventMsg::HookCompleted(_)
                    | EventMsg::AgentMessageContentDelta(_)
                    | EventMsg::ReasoningContentDelta(_)
                    | EventMsg::ReasoningRawContentDelta(_)
                    | EventMsg::ExitedReviewMode(_)
                    | EventMsg::RequestPermissions(_)
                    | EventMsg::DynamicToolCallRequest(_)
                    | EventMsg::DynamicToolCallResponse(_)
                    | EventMsg::ContextCompacted(_)
                    | EventMsg::ModelReroute(_)
                    | EventMsg::ThreadRolledBack(_)
                    | EventMsg::CollabAgentSpawnBegin(_)
                    | EventMsg::CollabAgentSpawnEnd(_)
                    | EventMsg::CollabAgentInteractionBegin(_)
                    | EventMsg::CollabAgentInteractionEnd(_)
                    | EventMsg::CollabListAgentsBegin(_)
                    | EventMsg::CollabListAgentsEnd(_)
                    | EventMsg::CollabWaitingBegin(_)
                    | EventMsg::CollabWaitingEnd(_)
                    | EventMsg::CollabCloseBegin(_)
                    | EventMsg::CollabCloseEnd(_)
                    | EventMsg::CollabResumeBegin(_)
                    | EventMsg::CollabResumeEnd(_)
                    | EventMsg::DeprecationNotice(_) => {
                        // For now, we do not do anything extra for these
                        // events. Note that
                        // send(codex_event_to_notification(&event)) above has
                        // already dispatched these events as notifications,
                        // though we may want to do give different treatment to
                        // individual events in the future.
                    }
                }
            }
            Err(e) => {
                finish_tool_call(
                    thread_id,
                    request_id.clone(),
                    format!("Codex runtime error: {e}"),
                    Some(true),
                    outgoing.as_ref(),
                    running_requests_id_to_codex_uuid.as_ref(),
                )
                .await;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outgoing_message::OutgoingMessage;
    use pretty_assertions::assert_eq;
    use protocol::protocol::ErrorEvent;
    use protocol::protocol::TurnAbortedEvent;
    use tokio::sync::mpsc;

    struct ScriptedSession {
        events: std::sync::Mutex<std::collections::VecDeque<ProtocolResult<Event>>>,
    }

    impl ScriptedSession {
        fn new(events: Vec<ProtocolResult<Event>>) -> Self {
            Self {
                events: std::sync::Mutex::new(events.into()),
            }
        }
    }

    impl CodexToolSession for ScriptedSession {
        fn next_event(&self) -> impl Future<Output = ProtocolResult<Event>> + Send + '_ {
            std::future::ready(
                self.events
                    .lock()
                    .expect("scripted events mutex poisoned")
                    .pop_front()
                    .expect("scripted event stream exhausted"),
            )
        }

        fn submit(&self, _op: Op) -> impl Future<Output = ProtocolResult<String>> + Send + '_ {
            std::future::ready(Ok("submission-id".to_string()))
        }
    }

    fn event(msg: EventMsg) -> Event {
        Event {
            id: "event-1".to_string(),
            msg,
        }
    }

    async fn run_scripted_session(
        events: Vec<ProtocolResult<Event>>,
    ) -> (
        RequestId,
        ThreadId,
        mpsc::UnboundedReceiver<OutgoingMessage>,
        Arc<Mutex<HashMap<RequestId, ThreadId>>>,
    ) {
        let request_id = RequestId::Number(1);
        let thread_id = ThreadId::new();
        let (outgoing_tx, outgoing_rx) = mpsc::unbounded_channel();
        let outgoing = OutgoingMessageSender::new(outgoing_tx);
        let running_requests = Arc::new(Mutex::new(HashMap::from([(
            request_id.clone(),
            thread_id,
        )])));

        run_codex_tool_session_inner(
            thread_id,
            Arc::new(ScriptedSession::new(events)),
            Arc::new(outgoing),
            request_id.clone(),
            Arc::clone(&running_requests),
        )
        .await;

        (request_id, thread_id, outgoing_rx, running_requests)
    }

    async fn assert_error_response_and_cleanup(
        request_id: RequestId,
        thread_id: ThreadId,
        mut outgoing_rx: mpsc::UnboundedReceiver<OutgoingMessage>,
        running_requests: Arc<Mutex<HashMap<RequestId, ThreadId>>>,
        expected_text: &str,
    ) {
        let response = loop {
            let message = outgoing_rx
                .recv()
                .await
                .expect("runner should send a terminal response");
            match message {
                OutgoingMessage::Notification(_) => continue,
                OutgoingMessage::Response(response) => break response,
                _ => panic!("expected terminal CallToolResult response"),
            }
        };
        assert_eq!(response.id, request_id);
        assert_eq!(
            response.result,
            json!({
                "content": [{
                    "type": "text",
                    "text": expected_text,
                }],
                "structuredContent": {
                    "threadId": thread_id,
                    "content": expected_text,
                },
                "isError": true,
            })
        );
        assert!(outgoing_rx.try_recv().is_err(), "unexpected extra response");
        assert!(
            !running_requests.lock().await.contains_key(&request_id),
            "request id must be removed from the running request map"
        );
    }

    #[test]
    fn call_tool_result_includes_thread_id_in_structured_content() {
        let thread_id = ThreadId::new();
        let result = create_call_tool_result_with_thread_id(
            thread_id,
            "done".to_string(),
            /*is_error*/ None,
        );
        assert_eq!(
            result.structured_content,
            Some(json!({
                "threadId": thread_id,
                "content": "done",
            }))
        );
    }

    #[tokio::test]
    async fn event_error_sends_response_and_removes_request() {
        let (request_id, thread_id, outgoing_rx, running_requests) = run_scripted_session(vec![
            Ok(event(EventMsg::Error(ErrorEvent {
                message: "model failed".to_string(),
                codex_error_info: None,
            }))),
        ])
        .await;

        assert_error_response_and_cleanup(
            request_id,
            thread_id,
            outgoing_rx,
            running_requests,
            "model failed",
        )
        .await;
    }

    #[tokio::test]
    async fn next_event_error_sends_response_and_removes_request() {
        let (request_id, thread_id, outgoing_rx, running_requests) = run_scripted_session(vec![Err(
            protocol::error::ProtocolErr::InternalAgentDied,
        )])
        .await;

        assert_error_response_and_cleanup(
            request_id,
            thread_id,
            outgoing_rx,
            running_requests,
            "Codex runtime error: internal error; agent loop died unexpectedly",
        )
        .await;
    }

    #[tokio::test]
    async fn turn_aborted_sends_response_and_removes_request() {
        let (request_id, thread_id, outgoing_rx, running_requests) = run_scripted_session(vec![
            Ok(event(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: Some("turn-1".to_string()),
                reason: TurnAbortReason::Cancelled,
                completed_at: None,
                duration_ms: None,
            }))),
        ])
        .await;

        assert_error_response_and_cleanup(
            request_id,
            thread_id,
            outgoing_rx,
            running_requests,
            "Codex turn aborted: cancelled",
        )
        .await;
    }
}
