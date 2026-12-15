use crate::error_code::internal_error;

use crate::error_code::invalid_request;
use crate::outgoing_message::ClientRequestResult;
use crate::outgoing_message::ThreadScopedOutgoingMessageSender;
use crate::request_processors::context_usage_replay::best_effort_live_usage_snapshot;
use crate::server_request_error::is_turn_transition_server_request_error;
use crate::thread_state::ThreadState;
use crate::thread_state::TurnSummary;
use crate::thread_state::reconcile_thread_name_projection_serialized;
use crate::thread_state::resolve_server_request_on_thread_listener;
use crate::thread_status::ThreadWatchActiveGuard;
use crate::thread_status::ThreadWatchManager;
use app_server_protocol::AccountRateLimitsUpdatedNotification;
use app_server_protocol::AdditionalPermissionProfile as V2AdditionalPermissionProfile;
use app_server_protocol::ErrorInfo as V2ErrorInfo;
use app_server_protocol::CommandAction as V2ParsedCommand;
use app_server_protocol::CommandExecutionApprovalDecision;
use app_server_protocol::CommandExecutionRequestApprovalParams;
use app_server_protocol::CommandExecutionRequestApprovalResponse;
use app_server_protocol::CommandExecutionSource;
use app_server_protocol::CommandExecutionStatus;
use app_server_protocol::DeprecationNoticeNotification;
use app_server_protocol::DynamicToolCallParams;
use app_server_protocol::DynamicToolCallStatus;
use app_server_protocol::ErrorNotification;
use app_server_protocol::ExecPolicyAmendment as V2ExecPolicyAmendment;
use app_server_protocol::FileChangeApprovalDecision;
use app_server_protocol::FileChangeRequestApprovalParams;
use app_server_protocol::FileChangeRequestApprovalResponse;
use app_server_protocol::GrantedPermissionProfile as V2GrantedPermissionProfile;
use app_server_protocol::GuardianWarningNotification;
use app_server_protocol::HookCompletedNotification;
use app_server_protocol::HookStartedNotification;
use app_server_protocol::ItemCompletedNotification;
use app_server_protocol::ItemStartedNotification;
use app_server_protocol::McpServerElicitationAction;
use app_server_protocol::McpServerElicitationRequestParams;
use app_server_protocol::McpServerElicitationRequestResponse;
use app_server_protocol::McpServerStartupState;
use app_server_protocol::McpServerStatusUpdatedNotification;
use app_server_protocol::ModelReroutedNotification;
use app_server_protocol::ModelVerificationNotification;
use app_server_protocol::NetworkApprovalContext as V2NetworkApprovalContext;
use app_server_protocol::NetworkPolicyAmendment as V2NetworkPolicyAmendment;
use app_server_protocol::NetworkPolicyRuleAction as V2NetworkPolicyRuleAction;
use app_server_protocol::PermissionsRequestApprovalParams;
use app_server_protocol::PermissionsRequestApprovalResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ServerNotification;
use app_server_protocol::ServerRequestPayload;
use app_server_protocol::ThreadContextUsageUpdatedNotification;
use app_server_protocol::ThreadGoalUpdatedNotification;
use app_server_protocol::ThreadNameUpdatedNotification;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadRollbackResponse;
use app_server_protocol::ThreadSkillsUpdatedNotification;
use app_server_protocol::ThreadTokenUsage;
use app_server_protocol::ThreadTokenUsageUpdatedNotification;
use app_server_protocol::ToolRequestUserInputOption;
use app_server_protocol::ToolRequestUserInputParams;
use app_server_protocol::ToolRequestUserInputQuestion;
use app_server_protocol::ToolRequestUserInputResponse;
use app_server_protocol::Turn;
use app_server_protocol::TurnCompletedNotification;
use app_server_protocol::TurnDiffUpdatedNotification;
use app_server_protocol::TurnError;
use app_server_protocol::TurnInterruptResponse;
use app_server_protocol::TurnItemsView;
use app_server_protocol::TurnStartedNotification;
use app_server_protocol::TurnStatus;
use app_server_protocol::WarningNotification;
use app_server_protocol::guardian_auto_approval_review_notification;
use app_server_protocol::item_event_to_server_notification;
use app_server_protocol::item_event_to_server_notification_at;
use sandboxing_api::policy_transforms::intersect_permission_profiles;
use shell_utils::shlex_join;
use utils_absolute_path::AbsolutePathBuf;
use protocol::ThreadId;
#[cfg(test)]
use protocol::items::parse_hook_prompt_message;
use protocol::models::AdditionalPermissionProfile as CoreAdditionalPermissionProfile;
use protocol::protocol::ErrorInfo as CoreErrorInfo;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecApprovalRequestEvent;
use protocol::protocol::Op;
use protocol::protocol::ReviewDecision;
use protocol::protocol::TokenCountEvent;
use protocol::protocol::TurnAbortedEvent;
use protocol::protocol::TurnCompleteEvent;
use protocol::protocol::TurnDiffEvent;
use protocol::request_permissions::PermissionGrantScope as CorePermissionGrantScope;
use protocol::request_permissions::RequestPermissionProfile as CoreRequestPermissionProfile;
use protocol::request_permissions::RequestPermissionsResponse as CoreRequestPermissionsResponse;
use protocol::request_user_input::RequestUserInputAnswer as CoreRequestUserInputAnswer;
use protocol::request_user_input::RequestUserInputResponse as CoreRequestUserInputResponse;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;
use thread_history::build_item_from_guardian_event;
use thread_service::review_format::render_review_output_text;
use thread_service::review_prompts;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::ThreadLifecycleRuntime;
use thread_service_api::ThreadRuntimeStatus;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tracing::error;

pub(crate) async fn emit_interrupted_tool_items(
    thread_id: ThreadId,
    items: Vec<(String, ThreadItem)>,
    outgoing: &ThreadScopedOutgoingMessageSender,
) {
    for (turn_id, item) in items {
        outgoing.send_server_notification(ServerNotification::ItemCompleted(ItemCompletedNotification {
            thread_id: thread_id.to_string(), turn_id, item,
            completed_at_ms: chrono::Utc::now().timestamp_millis(),
        })).await;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn apply_bespoke_event_handling(
    event: Event,
    conversation_id: ThreadId,
    live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    live_thread_presentation: Arc<dyn thread_service_api::LiveThreadPresentationRuntime>,
    thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    outgoing: ThreadScopedOutgoingMessageSender,
    thread_state: Arc<tokio::sync::Mutex<ThreadState>>,
    thread_watch_manager: ThreadWatchManager,
    thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
) {
    let Event {
        id: event_turn_id,
        msg,
    } = event;
    if matches!(&msg, EventMsg::TurnStarted(_)) {
        // TurnStarted is the authority that the thread is running. Publish it
        // before name reconciliation, whose runtime read must not delay status.
        thread_watch_manager
            .note_turn_started(&conversation_id.to_string())
            .await;
    }
    // Clear the transient "retrying" sub-state as soon as the turn makes real
    // progress again (a turn item begins/ends, model text/reasoning arrives —
    // including streaming deltas, since the first visible output of a retried
    // attempt is a delta — or a tool/command/usage event). This is cheap: the
    // clear takes a read-only fast path and only mutates/publishes once, when
    // the thread is actually mid-retry, so per-delta calls add no steady-state
    // lock or broadcast cost.
    if clears_retry_wait_on_progress(&msg) {
        thread_watch_manager
            .clear_retrying(&conversation_id.to_string())
            .await;
    }
    if matches!(
        &msg,
        EventMsg::UserMessage(_) | EventMsg::TurnStarted(_) | EventMsg::TurnComplete(_)
    ) {
        reconcile_live_thread_name_projection(
            conversation_id,
            live_thread_presentation.as_ref(),
            &outgoing,
            &thread_state,
        )
        .await;
    }
    match msg {
            EventMsg::TurnStarted(payload) => {
                // While not technically necessary as it was already done on TurnComplete, be extra cautios and abort any pending server requests.
                outgoing.abort_pending_server_requests().await;
                let turn = {
                    let state = thread_state.lock().await;
                    let mut turn = state.active_turn_snapshot().unwrap_or_else(|| Turn {
                        id: payload.turn_id.clone(),
                        items: Vec::new(),
                        items_view: TurnItemsView::NotLoaded,
                        error: None,
                        status: TurnStatus::InProgress,
                        started_at: payload.started_at,
                        completed_at: None,
                        duration_ms: None,
                    });
                    turn.items.clear();
                    turn.items_view = TurnItemsView::NotLoaded;
                    turn
                };
                let notification = TurnStartedNotification {
                    thread_id: conversation_id.to_string(),
                    turn,
                };
                outgoing
                    .send_server_notification(ServerNotification::TurnStarted(notification))
                    .await;
            }
            EventMsg::TurnComplete(turn_complete_event) => {
                // All per-thread requests are bound to a turn, so abort them.
                outgoing.abort_pending_server_requests().await;
                respond_to_pending_interrupts(&thread_state, &outgoing).await;
                let turn_error = thread_state.lock().await.turn_summary.last_error.clone();
                let runtime_status = match thread_lifecycle_runtime
                    .live_thread_runtime_status(conversation_id)
                    .await
                {
                    Ok(status) => status,
                    Err(err) => {
                        tracing::warn!(
                            thread_id = %conversation_id,
                            "failed to read live thread runtime status after turn complete: {err}"
                        );
                        ThreadRuntimeStatus::Complete
                    }
                };
                let (wait_child, wait_command, wait_event_subscription) =
                    post_turn_runtime_status_flags(runtime_status);
                thread_watch_manager
                    .note_turn_completed(
                        &conversation_id.to_string(),
                        turn_complete_event.last_agent_message.clone(),
                        turn_error.map(|error| error.message),
                        wait_child,
                        wait_command,
                        wait_event_subscription,
                    )
                    .await;
                handle_turn_complete(
                    conversation_id,
                    event_turn_id,
                    turn_complete_event,
                    &outgoing,
                    &thread_state,
                )
                .await;
            }
            EventMsg::McpStartupUpdate(update) => {
                let (status, error) = match update.status {
                    protocol::protocol::McpStartupStatus::Starting => {
                        (McpServerStartupState::Starting, None)
                    }
                    protocol::protocol::McpStartupStatus::Ready => {
                        (McpServerStartupState::Ready, None)
                    }
                    protocol::protocol::McpStartupStatus::Failed { error } => {
                        (McpServerStartupState::Failed, Some(error))
                    }
                    protocol::protocol::McpStartupStatus::Cancelled => {
                        (McpServerStartupState::Cancelled, None)
                    }
                };
                let notification = McpServerStatusUpdatedNotification {
                    name: update.server,
                    status,
                    error,
                };
                outgoing
                    .send_server_notification(ServerNotification::McpServerStatusUpdated(
                        notification,
                    ))
                    .await;
            }
            EventMsg::Warning(warning_event) => {
                let notification = WarningNotification {
                    thread_id: Some(conversation_id.to_string()),
                    message: warning_event.message,
                };
                outgoing
                    .send_server_notification(ServerNotification::Warning(notification))
                    .await;
            }
            EventMsg::GuardianWarning(warning_event) => {
                let notification = GuardianWarningNotification {
                    thread_id: conversation_id.to_string(),
                    message: warning_event.message,
                };
                outgoing
                    .send_server_notification(ServerNotification::GuardianWarning(notification))
                    .await;
            }
            EventMsg::GuardianAssessment(assessment) => {
                let pending_command_execution = match build_item_from_guardian_event(
                    &assessment,
                    CommandExecutionStatus::InProgress,
                ) {
                    Some(ThreadItem::CommandExecution {
                        id,
                        command,
                        cwd,
                        command_actions,
                        ..
                    }) => Some((
                        id,
                        CommandExecutionCompletionItem {
                            command,
                            cwd,
                            command_actions,
                        },
                    )),
                    Some(_) | None => None,
                };
                let assessment_turn_id = if assessment.turn_id.is_empty() {
                    event_turn_id.clone()
                } else {
                    assessment.turn_id.clone()
                };
                if assessment.status == protocol::protocol::GuardianAssessmentStatus::InProgress
                    && let Some((target_item_id, completion_item)) =
                        pending_command_execution.as_ref()
                {
                    start_command_execution_item(
                        &conversation_id,
                        assessment_turn_id.clone(),
                        target_item_id.clone(),
                        completion_item.command.clone(),
                        completion_item.cwd.clone(),
                        completion_item.command_actions.clone(),
                        CommandExecutionSource::Agent,
                        &outgoing,
                        &thread_state,
                    )
                    .await;
                }
                let notification = guardian_auto_approval_review_notification(
                    &conversation_id,
                    &event_turn_id,
                    &assessment,
                );
                outgoing.send_server_notification(notification).await;
                let completion_status = match assessment.status {
                    protocol::protocol::GuardianAssessmentStatus::Denied
                    | protocol::protocol::GuardianAssessmentStatus::Aborted => {
                        Some(CommandExecutionStatus::Declined)
                    }
                    protocol::protocol::GuardianAssessmentStatus::TimedOut => {
                        Some(CommandExecutionStatus::Failed)
                    }
                    protocol::protocol::GuardianAssessmentStatus::InProgress
                    | protocol::protocol::GuardianAssessmentStatus::Approved => None,
                };
                if let Some(completion_status) = completion_status
                    && let Some((target_item_id, completion_item)) = pending_command_execution
                {
                    complete_command_execution_item(
                        &conversation_id,
                        assessment_turn_id,
                        target_item_id,
                        completion_item.command,
                        completion_item.cwd,
                        /*process_id*/ None,
                        CommandExecutionSource::Agent,
                        completion_item.command_actions,
                        completion_status,
                        &outgoing,
                        &thread_state,
                    )
                    .await;
                }
            }
            EventMsg::ModelReroute(event) => {
                let notification = ModelReroutedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    from_model: event.from_model,
                    to_model: event.to_model,
                    reason: event.reason.into(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ModelRerouted(notification))
                    .await;
            }
            EventMsg::ModelVerification(event) => {
                let notification = ModelVerificationNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    verifications: event.verifications.into_iter().map(Into::into).collect(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ModelVerification(notification))
                    .await;
            }
            EventMsg::ApplyPatchApprovalRequest(event) => {
                handle_apply_patch_approval_request(
                    &conversation_id,
                    live_thread_command,
                    &outgoing,
                    thread_state.clone(),
                    &thread_watch_manager,
                    event,
                )
                .await;
            }
            EventMsg::ExecApprovalRequest(ev) => {
                handle_exec_approval_request(
                    conversation_id,
                    event_turn_id,
                    live_thread_command,
                    outgoing,
                    thread_state.clone(),
                    &thread_watch_manager,
                    ev,
                )
                .await;
            }
            EventMsg::RequestUserInput(request) => {
                handle_request_user_input(
                    &conversation_id,
                    event_turn_id,
                    live_thread_command,
                    &outgoing,
                    thread_state,
                    &thread_watch_manager,
                    request,
                )
                .await;
            }
            EventMsg::ElicitationRequest(request) => {
                handle_elicitation_request(
                    &conversation_id,
                    live_thread_command,
                    &outgoing,
                    thread_state,
                    &thread_watch_manager,
                    request,
                )
                .await;
            }
            EventMsg::RequestPermissions(request) => {
                handle_request_permissions(
                    &conversation_id,
                    live_thread_inspection,
                    live_thread_command,
                    outgoing,
                    thread_state,
                    &thread_watch_manager,
                    request,
                )
                .await;
            }
            EventMsg::DynamicToolCallRequest(request) => {
                handle_dynamic_tool_call_request(
                    &conversation_id,
                    live_thread_command,
                    &outgoing,
                    request,
                )
                .await;
            }
            EventMsg::McpToolCallBegin(_) | EventMsg::McpToolCallEnd(_) => {
                // Deprecated MCP tool-call events are still fanned out for legacy clients.
                // App-server receives the canonical TurnItem::McpToolCall lifecycle instead.
            }
            msg @ (EventMsg::DynamicToolCallResponse(_)
            | EventMsg::CollabAgentSpawnBegin(_)
            | EventMsg::CollabAgentSpawnEnd(_)
            | EventMsg::CollabAgentInteractionBegin(_)
            | EventMsg::CollabAgentInteractionEnd(_)
            | EventMsg::CollabListAgentsBegin(_)
            | EventMsg::CollabListAgentsEnd(_)
            | EventMsg::CollabCloseBegin(_)
            | EventMsg::CollabResumeBegin(_)
            | EventMsg::CollabResumeEnd(_)
            | EventMsg::AgentMessageContentDelta(_)
            | EventMsg::PlanDelta(_)
            | EventMsg::ReasoningContentDelta(_)
            | EventMsg::ReasoningRawContentDelta(_)
            | EventMsg::AgentReasoningSectionBreak(_)) => {
                if let Some(notification) = item_event_to_server_notification(
                    msg,
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::CollabWaitingBegin(begin_event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::CollabWaitingBegin(begin_event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::CollabWaitingEnd(end_event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::CollabWaitingEnd(end_event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
                refresh_live_runtime_status(
                    conversation_id,
                    thread_lifecycle_runtime.as_ref(),
                    &thread_watch_manager,
                )
                .await;
            }
            EventMsg::CollabCloseEnd(end_event) => {
                if !live_thread_inspection
                    .is_live_thread_loaded(end_event.receiver_thread_id)
                    .await
                {
                    thread_watch_manager
                        .remove_thread(&end_event.receiver_thread_id.to_string())
                        .await;
                }
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::CollabCloseEnd(end_event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::ContextCompacted(..) => {
                // Core still fans out this deprecated event for legacy clients;
                // Clients receive the canonical ContextCompaction item instead.
            }
            EventMsg::DeprecationNotice(event) => {
                let notification = DeprecationNoticeNotification {
                    summary: event.summary,
                    details: event.details,
                };
                outgoing
                    .send_server_notification(ServerNotification::DeprecationNotice(notification))
                    .await;
            }
            EventMsg::TokenCount(token_count_event) => {
                handle_token_count_event(
                    conversation_id,
                    event_turn_id,
                    token_count_event,
                    &outgoing,
                )
                .await;
            }
            EventMsg::Error(ev) => {
                let message = ev.message.clone();
                let codex_error_info = ev.codex_error_info.clone();
                // If this error belongs to an in-flight `thread/rollback` request, fail that request
                // (and clear pending state) so subsequent rollbacks are unblocked.
                //
                // Don't send a notification for this error.
                if matches!(
                    codex_error_info,
                    Some(CoreErrorInfo::ThreadRollbackFailed)
                ) {
                    return handle_thread_rollback_failed(
                        conversation_id,
                        message,
                        &thread_state,
                        &outgoing,
                    )
                    .await;
                };

                if !ev.affects_turn_status() {
                    return;
                }

                thread_watch_manager
                    .note_system_error(&conversation_id.to_string(), Some(ev.message.clone()))
                    .await;

                let turn_error = TurnError {
                    message: ev.message,
                    codex_error_info: ev.codex_error_info.map(V2ErrorInfo::from),
                    additional_details: None,
                };
                handle_error(conversation_id, turn_error.clone(), &thread_state).await;
                outgoing
                    .send_server_notification(ServerNotification::Error(ErrorNotification {
                        error: turn_error.clone(),
                        will_retry: false,
                        thread_id: conversation_id.to_string(),
                        turn_id: event_turn_id.clone(),
                    }))
                    .await;
            }
            EventMsg::StreamError(ev) => {
                // We don't need to update the turn summary store for stream errors as they are intermediate error states for retries,
                // but we notify the client.
                let turn_error = TurnError {
                    message: ev.message,
                    codex_error_info: ev.codex_error_info.map(V2ErrorInfo::from),
                    additional_details: ev.additional_details,
                };
                outgoing
                    .send_server_notification(ServerNotification::Error(ErrorNotification {
                        error: turn_error,
                        will_retry: true,
                        thread_id: conversation_id.to_string(),
                        turn_id: event_turn_id.clone(),
                    }))
                    .await;
            }
            EventMsg::RetryAttempt(ev) => {
                // A scheduled retry means the running turn is alive but parked
                // on a retryable upstream error. Surface that as the live
                // `Waiting{Retrying}` sub-state so the console can tell it apart
                // from normal generation. It is broadcast live and cleared on
                // the next real progress event (see the clear calls below).
                thread_watch_manager
                    .note_retrying(&conversation_id.to_string())
                    .await;
                // Forward the typed retry projection verbatim. This is an
                // ephemeral status fact: it is not persisted to the rollout and
                // does not touch the global error banner.
                outgoing
                    .send_server_notification(ServerNotification::RetryAttempt(
                        app_server_protocol::RetryAttemptNotification {
                            thread_id: conversation_id.to_string(),
                            turn_id: ev.turn_id.clone(),
                            scope: match ev.scope {
                                protocol::protocol::RetryAttemptScope::Request => {
                                    "request".to_string()
                                }
                                protocol::protocol::RetryAttemptScope::Stream => {
                                    "stream".to_string()
                                }
                            },
                            attempt: ev.attempt,
                            delay_ms: ev.delay_ms,
                            next_attempt_at_ms: ev.next_attempt_at_ms,
                            source: match ev.source {
                                protocol::protocol::RetryAttemptSource::Backoff => {
                                    "backoff".to_string()
                                }
                                protocol::protocol::RetryAttemptSource::RetryAfter => {
                                    "retryAfter".to_string()
                                }
                            },
                            base_delay_ms: ev.base_delay_ms,
                            max_delay_ms: ev.max_delay_ms,
                            retry_after_ms: ev.retry_after_ms,
                            limit: ev.limit,
                        },
                    ))
                    .await;
            }
            EventMsg::ViewImageToolCall(_) => {}
            EventMsg::EnteredReviewMode(review_request) => {
                let review = review_request
                    .user_facing_hint
                    .unwrap_or_else(|| review_prompts::user_facing_hint(&review_request.target));
                let item = ThreadItem::EnteredReviewMode {
                    id: event_turn_id.clone(),
                    review,
                };
                let started = ItemStartedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    started_at_ms: now_unix_timestamp_ms(),
                    item: item.clone(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ItemStarted(started))
                    .await;
                let completed = ItemCompletedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    completed_at_ms: now_unix_timestamp_ms(),
                    item,
                };
                outgoing
                    .send_server_notification(ServerNotification::ItemCompleted(completed))
                    .await;
            }
            msg @ (EventMsg::ItemStarted(_)
            | EventMsg::ItemRetracted(_)
            | EventMsg::CommandWaitStarted(_)
            | EventMsg::CommandWriteStdinCompleted(_)
            | EventMsg::CodeModeCellNotificationCompleted(_)
            | EventMsg::CommandExecutionNotificationCompleted(_)
            | EventMsg::BuiltinToolCallStarted(_)
            | EventMsg::BuiltinToolCallCompleted(_)
            | EventMsg::WorkflowRunProgressCompleted(_)
            | EventMsg::EventCommandEventCompleted(_)
            | EventMsg::EventDrivenToolCompleted(_)
            | EventMsg::InterAgentCommunicationCompleted(_)
            | EventMsg::ThreadGoalUpdateCompleted(_)
            | EventMsg::ClientRecovery(_)
            | EventMsg::ModelStreamRecovery(_)
            | EventMsg::ImageGenerationBegin(_)
            | EventMsg::ImageGenerationEnd(_)
            | EventMsg::PatchApplyUpdated(_)
            | EventMsg::TerminalInteraction(_)) => {
                let notification = if matches!(
                    msg,
                    EventMsg::ImageGenerationBegin(_) | EventMsg::ImageGenerationEnd(_)
                ) {
                    item_event_to_server_notification_at(
                        msg,
                        &conversation_id.to_string(),
                        &event_turn_id,
                        now_unix_timestamp_ms(),
                    )
                } else {
                    item_event_to_server_notification(
                        msg,
                        &conversation_id.to_string(),
                        &event_turn_id,
                    )
                };
                if let Some(notification) = notification {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::CommandWaitCompleted(event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::CommandWaitCompleted(event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
                refresh_live_runtime_status(
                    conversation_id,
                    thread_lifecycle_runtime.as_ref(),
                    &thread_watch_manager,
                )
                .await;
            }
            EventMsg::ItemCompleted(event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::ItemCompleted(event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::HookStarted(event) => {
                let notification = HookStartedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event.turn_id,
                    run: event.run.into(),
                };
                outgoing
                    .send_server_notification(ServerNotification::HookStarted(notification))
                    .await;
            }
            EventMsg::HookCompleted(event) => {
                let notification = HookCompletedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event.turn_id,
                    run: event.run.into(),
                };
                outgoing
                    .send_server_notification(ServerNotification::HookCompleted(notification))
                    .await;
            }
            EventMsg::ExitedReviewMode(review_event) => {
                let review = match review_event.review_output {
                    Some(output) => render_review_output_text(&output),
                    None => REVIEW_FALLBACK_MESSAGE.to_string(),
                };
                let item = ThreadItem::ExitedReviewMode {
                    id: event_turn_id.clone(),
                    review,
                };
                let started = ItemStartedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    started_at_ms: now_unix_timestamp_ms(),
                    item: item.clone(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ItemStarted(started))
                    .await;
                let completed = ItemCompletedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    completed_at_ms: now_unix_timestamp_ms(),
                    item,
                };
                outgoing
                    .send_server_notification(ServerNotification::ItemCompleted(completed))
                    .await;
            }
            EventMsg::ResponseItemCompleted(event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::ResponseItemCompleted(event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::ResponseItemStarted(_) | EventMsg::RawResponseItem(_) => {}
            EventMsg::PatchApplyBegin(_) | EventMsg::PatchApplyEnd(_) => {
                // Core still fans out these deprecated events for legacy clients;
                // Clients receive canonical item lifecycle notifications instead.
            }
            EventMsg::ExecCommandBegin(exec_command_begin_event) => {
                if matches!(
                    exec_command_begin_event.source,
                    protocol::protocol::ExecCommandSource::UnifiedExecInteraction
                ) {
                    // TerminalInteraction is the typed app-server surface for unified exec
                    // stdin/poll events. Suppress the legacy CommandExecution
                    // item so clients do not render the same wait twice.
                    return;
                }
                let item_id = exec_command_begin_event.call_id.clone();
                let should_emit_started = {
                    let mut state = thread_state.lock().await;
                    let was_provisional = state
                        .turn_summary
                        .provisional_command_execution_started
                        .remove(&item_id);
                    let first_start = state
                        .turn_summary
                        .command_execution_started
                        .insert(item_id.clone());
                    first_start || was_provisional
                };
                if should_emit_started {
                    if let Some(notification) = item_event_to_server_notification(
                        EventMsg::ExecCommandBegin(exec_command_begin_event),
                        &conversation_id.to_string(),
                        &event_turn_id,
                    ) {
                        outgoing.send_server_notification(notification).await;
                    }
                }
            }
            EventMsg::ExecCommandOutputDelta(exec_command_output_delta_event) => {
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::ExecCommandOutputDelta(exec_command_output_delta_event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
            }
            EventMsg::ExecCommandEnd(exec_command_end_event) => {
                let call_id = exec_command_end_event.call_id.clone();
                {
                    let mut state = thread_state.lock().await;
                    state
                        .turn_summary
                        .command_execution_started
                        .remove(&call_id);
                    state
                        .turn_summary
                        .provisional_command_execution_started
                        .remove(&call_id);
                }
                if matches!(
                    exec_command_end_event.source,
                    protocol::protocol::ExecCommandSource::UnifiedExecInteraction
                ) {
                    // The paired begin event is suppressed above; keep the
                    // completion out of the typed protocol as well so no orphan legacy item is
                    // emitted for unified exec interactions.
                    return;
                }
                if let Some(notification) = item_event_to_server_notification(
                    EventMsg::ExecCommandEnd(exec_command_end_event),
                    &conversation_id.to_string(),
                    &event_turn_id,
                ) {
                    outgoing.send_server_notification(notification).await;
                }
                refresh_live_runtime_status(
                    conversation_id,
                    thread_lifecycle_runtime.as_ref(),
                    &thread_watch_manager,
                )
                .await;
            }
            // If this is a TurnAborted, reply to any pending interrupt requests.
            EventMsg::TurnAborted(turn_aborted_event) => {
                // All per-thread requests are bound to a turn, so abort them.
                outgoing.abort_pending_server_requests().await;
                respond_to_pending_interrupts(&thread_state, &outgoing).await;

                // A user Stop is `Cancelled` and must not be auto-resumed. Every
                // other abort (shutdown/restart/replace/review/budget) is a durable
                // interruption the client may recover.
                let final_result = match turn_aborted_event.reason {
                    protocol::protocol::TurnAbortReason::Cancelled => {
                        app_server_protocol::ThreadLifecycleFinalStatus::Cancelled
                    }
                    _ => app_server_protocol::ThreadLifecycleFinalStatus::Interrupted,
                };
                thread_watch_manager
                    .note_turn_interrupted(&conversation_id.to_string(), final_result)
                    .await;
                handle_turn_interrupted(
                    conversation_id,
                    event_turn_id,
                    turn_aborted_event,
                    &outgoing,
                    &thread_state,
                )
                .await;
            }
            EventMsg::ThreadRolledBack(_rollback_event) => {
                let pending = {
                    let mut state = thread_state.lock().await;
                    state.pending_rollbacks.take()
                };

                if let Some(request_id) = pending {
                    thread_watch_manager
                        .note_turn_completed(
                            &conversation_id.to_string(),
                            /*last_agent_message*/ None,
                            /*error_message*/ None,
                            /*wait_child*/ false,
                            /*wait_command*/ false,
                            /*wait_event_subscription*/ false,
                        )
                        .await;
                    let _thread_lifecycle_guard =
                        thread_lifecycle_locks.acquire(conversation_id).await;
                    let live_thread_snapshot = match live_thread_inspection
                        .live_thread_snapshot(conversation_id)
                        .await
                    {
                        Ok(snapshot) => snapshot,
                        Err(err) => {
                            outgoing
                            .send_error(
                                request_id.clone(),
                                internal_error(format!(
                                    "failed to read live thread snapshot for rollback {conversation_id}: {err}"
                                )),
                            )
                            .await;
                            return;
                        }
                    };
                    let display_snapshot = match live_thread_history
                        .live_thread_display_snapshot(conversation_id)
                        .await
                    {
                        Ok(snapshot) => snapshot,
                        Err(err) => {
                            outgoing
                                .send_error(
                                    request_id.clone(),
                                    internal_error(format!(
                                        "failed to read live thread display snapshot after rollback {conversation_id}: {err}"
                                    )),
                                )
                                .await;
                            return;
                        }
                    };
                    let loaded_status = thread_watch_manager
                        .loaded_status_for_thread(&conversation_id.to_string())
                        .await;
                    let response = thread_rollback_response_from_live_snapshots(
                        conversation_id,
                        &live_thread_snapshot,
                        display_snapshot,
                        loaded_status,
                    );

                    outgoing.send_response(request_id, response).await;
                }
            }
            EventMsg::ThreadGoalUpdated(thread_goal_event) => {
                let notification = ThreadGoalUpdatedNotification {
                    thread_id: thread_goal_event.thread_id.to_string(),
                    turn_id: thread_goal_event.turn_id,
                    goal: thread_goal_event.goal.clone().into(),
                };
                outgoing
                    .send_global_server_notification(ServerNotification::ThreadGoalUpdated(
                        notification,
                    ))
                    .await;
            }
            EventMsg::ThreadSkillsUpdated(thread_skills_event) => {
                let notification = ThreadSkillsUpdatedNotification {
                    thread_id: conversation_id.to_string(),
                    skills: thread_skills_event
                        .skills
                        .into_iter()
                        .map(Into::into)
                        .collect(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ThreadSkillsUpdated(notification))
                    .await;
            }
            EventMsg::ThreadContextUsageUpdated(thread_context_usage_event) => {
                let Some(token_usage) = best_effort_live_usage_snapshot(
                    live_thread_usage.as_ref(),
                    conversation_id,
                    thread_service_api::LiveThreadContextUsageMode::Exclude,
                )
                .await
                .token_usage
                .map(ThreadTokenUsage::from)
                else {
                    return;
                };
                let notification = ThreadContextUsageUpdatedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id: event_turn_id.clone(),
                    token_usage,
                    context_usage: thread_context_usage_event.usage.into(),
                };
                outgoing
                    .send_server_notification(ServerNotification::ThreadContextUsageUpdated(
                        notification,
                    ))
                    .await;
            }
            EventMsg::TurnDiff(turn_diff_event) => {
                handle_turn_diff(conversation_id, &event_turn_id, turn_diff_event, &outgoing).await;
            }
            EventMsg::ShutdownComplete => {
                thread_watch_manager
                    .note_thread_shutdown(
                        &conversation_id.to_string(),
                        app_server_protocol::ThreadLifecycleFinalStatus::Shutdown,
                    )
                    .await;
            }

        _ => {}
    }
}

async fn reconcile_live_thread_name_projection(
    thread_id: ThreadId,
    live_thread_presentation: &dyn thread_service_api::LiveThreadPresentationRuntime,
    outgoing: &ThreadScopedOutgoingMessageSender,
    thread_state: &Arc<tokio::sync::Mutex<ThreadState>>,
) {
    let result = reconcile_thread_name_projection_serialized(
        thread_state,
        || live_thread_presentation.live_thread_name(thread_id),
        |name| async move {
            outgoing
                .send_server_notification(ServerNotification::ThreadNameUpdated(
                    ThreadNameUpdatedNotification {
                        thread_id: thread_id.to_string(),
                        thread_name: name,
                    },
                ))
                .await;
        },
    )
    .await;
    if let Err(err) = result {
        tracing::warn!(
            thread_id = %thread_id,
            "failed to reconcile live thread name projection: {err}"
        );
    }
}

fn post_turn_runtime_status_flags(runtime_status: ThreadRuntimeStatus) -> (bool, bool, bool) {
    // A TurnComplete event is authoritative that the model turn ended. The
    // live runtime can still report Active briefly while the completion event
    // is being handled; do not let that stale in-turn snapshot overwrite the
    // completed thread_status. Post-turn waiting states remain meaningful.
    (
        matches!(runtime_status, ThreadRuntimeStatus::IdleWaitChild),
        matches!(runtime_status, ThreadRuntimeStatus::IdleWaitCommand),
        matches!(
            runtime_status,
            ThreadRuntimeStatus::IdleWaitEventSubscription
        ),
    )
}

/// Events that prove the turn is doing real work again after a retry wait.
///
/// When one of these arrives the transient `Waiting{Retrying}` sub-state is
/// cleared so the thread returns to `Active{Running}`. Terminal transitions
/// (`TurnComplete`/`TurnAborted`/`Error`) clear it through their own lifecycle
/// writers, so they are not listed here.
///
/// Streaming deltas are included because the first visible output of a retried
/// attempt is a content delta, not a fresh item: excluding them would leave the
/// thread reporting "retrying" for the whole streamed answer. This is cheap
/// because `clear_retrying` takes a read-only fast path and only mutates/publishes
/// once, when the thread is actually mid-retry.
fn clears_retry_wait_on_progress(msg: &EventMsg) -> bool {
    matches!(
        msg,
        EventMsg::AgentMessage(_)
            | EventMsg::AgentReasoning(_)
            | EventMsg::AgentReasoningRawContent(_)
            | EventMsg::AgentMessageContentDelta(_)
            | EventMsg::ReasoningContentDelta(_)
            | EventMsg::ReasoningRawContentDelta(_)
            | EventMsg::PlanDelta(_)
            | EventMsg::ItemStarted(_)
            | EventMsg::ItemCompleted(_)
            | EventMsg::TokenCount(_)
            | EventMsg::ExecCommandBegin(_)
            | EventMsg::ExecCommandEnd(_)
            | EventMsg::McpToolCallBegin(_)
            | EventMsg::McpToolCallEnd(_)
            | EventMsg::WebSearchBegin(_)
            | EventMsg::WebSearchEnd(_)
            | EventMsg::PatchApplyBegin(_)
            | EventMsg::PatchApplyEnd(_)
            | EventMsg::CommandWaitStarted(_)
            | EventMsg::CommandWaitCompleted(_)
    )
}

async fn refresh_live_runtime_status(
    thread_id: ThreadId,
    thread_lifecycle_runtime: &dyn ThreadLifecycleRuntime,
    thread_watch_manager: &ThreadWatchManager,
) {
    let runtime_status = match thread_lifecycle_runtime
        .live_thread_runtime_status(thread_id)
        .await
    {
        Ok(status) => status,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "failed to refresh live thread runtime status after current-work transition: {err}"
            );
            return;
        }
    };
    thread_watch_manager
        .note_live_runtime_status(
            &thread_id.to_string(),
            matches!(runtime_status, ThreadRuntimeStatus::Active),
            matches!(runtime_status, ThreadRuntimeStatus::IdleWaitChild),
            matches!(runtime_status, ThreadRuntimeStatus::IdleWaitCommand),
            matches!(
                runtime_status,
                ThreadRuntimeStatus::IdleWaitEventSubscription
            ),
        )
        .await;
}

mod helpers;
mod requests;

use self::helpers::*;
use self::requests::*;

#[cfg(test)]
mod tests;
