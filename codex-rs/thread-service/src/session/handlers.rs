use crate::realtime_conversation::handle_audio as handle_realtime_conversation_audio;
use crate::realtime_conversation::handle_close as handle_realtime_conversation_close;
use crate::realtime_conversation::handle_start as handle_realtime_conversation_start;
use crate::realtime_conversation::handle_text as handle_realtime_conversation_text;
use codex_otel::set_parent_from_w3c_trace_context;
use protocol::protocol::Submission;
use tracing::Instrument;
use tracing::debug_span;
use tracing::info_span;

use crate::session::QueuedSubmission;
use crate::session::SessionSettingsUpdate;
use crate::session::SteerInputError;
use crate::session::SubmissionReceiver;
use crate::session::session::Session;

use crate::PendingInputItem;
use crate::realtime_context::REALTIME_TURN_TOKEN_BUDGET;
use crate::realtime_context::truncate_realtime_text_to_token_budget;
use crate::realtime_conversation::REALTIME_USER_TEXT_PREFIX;
use crate::realtime_conversation::prefix_realtime_v2_text;
use crate::review_prompts::resolve_review_request;
use crate::session::spawn_review_thread;
use crate::tasks::CompactTask;
use crate::tasks::UserShellCommandMode;
use crate::tasks::UserShellCommandTask;
use crate::tasks::execute_user_shell_command;
use config_service::Config;
use protocol::config_types::CollaborationMode;
use protocol::models::ContentItem;
use protocol::models::ResponseInputItem;
use protocol::openai_models::ReasoningEffort as ReasoningEffortConfig;
use protocol::protocol::CodexErrorInfo;
use protocol::protocol::ErrorEvent;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::GuardianAssessmentEvent;
use protocol::protocol::GuardianAssessmentStatus;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::McpServerRefreshConfig;
use protocol::protocol::Op;
use protocol::protocol::RealtimeConversationListVoicesResponseEvent;
use protocol::protocol::RealtimeVoicesList;
use protocol::protocol::ReviewDecision;
use protocol::protocol::ReviewRequest;
use protocol::protocol::RolloutItem;
use protocol::protocol::ThreadMemoryMode;
use protocol::protocol::ThreadRolledBackEvent;
use protocol::protocol::TurnAbortReason;
use protocol::protocol::WarningEvent;
use protocol::request_permissions::RequestPermissionsResponse;
use protocol::request_user_input::RequestUserInputResponse;

use crate::user_turn_submission_from_op;
use codex_context_manager::is_user_turn_boundary;
use mcp_types::ElicitationAction;
use mcp_types::ElicitationResponse;
use protocol::dynamic_tools::DynamicToolResponse;
use protocol::items::UserMessageItem;
use protocol::mcp::RequestId as ProtocolRequestId;
use protocol::user_input::UserInput;
use serde_json::Value;
use std::sync::Arc;
use tracing::debug;
use tracing::info;
use tracing::warn;

pub async fn interrupt(sess: &Arc<Session>) {
    sess.interrupt_task().await;
}

pub async fn clean_background_terminals(sess: &Arc<Session>) {
    sess.close_unified_exec_processes().await;
}

pub async fn realtime_conversation_list_voices(sess: &Session, sub_id: String) {
    sess.send_event_raw(Event {
        id: sub_id,
        msg: EventMsg::RealtimeConversationListVoicesResponse(
            RealtimeConversationListVoicesResponseEvent {
                voices: RealtimeVoicesList::builtin(),
            },
        ),
    })
    .await;
}

#[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock serializes turn-context overrides against concurrent settings mutations")]
pub async fn override_turn_context(
    sess: &Session,
    sub_id: String,
    mut updates: SessionSettingsUpdate,
    collaboration_mode: Option<CollaborationMode>,
    model: Option<String>,
    effort: Option<Option<ReasoningEffortConfig>>,
) {
    let _settings_update_guard = sess.settings_update_lock.lock().await;
    updates.collaboration_mode = Some(match collaboration_mode {
        Some(collaboration_mode) => collaboration_mode,
        None => {
            let state = sess.state.lock().await;
            state
                .session_configuration
                .collaboration_mode
                .with_updates(model, effort, /*developer_instructions*/ None)
        }
    });
    if let Err(err) = sess.update_settings_locked(updates).await {
        sess.send_event_raw(Event {
            id: sub_id,
            msg: EventMsg::Error(ErrorEvent {
                message: err.to_string(),
                codex_error_info: Some(CodexErrorInfo::BadRequest),
            }),
        })
        .await;
    }
}

pub async fn user_input_or_turn(sess: &Arc<Session>, sub_id: String, op: Op) {
    user_input_or_turn_inner(
        sess,
        sub_id,
        op,
        /*mirror_user_text_to_realtime*/ Some(()),
    )
    .await;
}

#[expect(clippy::await_holding_invalid_type, reason = "the settings-update lock is held so a user-input turn start cannot race a settings mutation between validation and commit")]
pub(super) async fn user_input_or_turn_inner(
    sess: &Arc<Session>,
    sub_id: String,
    op: Op,
    mirror_user_text_to_realtime: Option<()>,
) {
    let (items, responsesapi_client_metadata, current_context) = {
        // Only the settings mutation and its ordered side effects run under
        // `settings_update_lock`. The expensive per-turn snapshot work below
        // runs unlocked so a concurrent `thread/read` resume does not queue
        // behind it.
        let (submission, snapshot) = {
            let _settings_update_guard = sess.settings_update_lock.lock().await;
            let current_collaboration_mode = {
                let state = sess.state.lock().await;
                state.session_configuration.collaboration_mode.clone()
            };
            let Some(submission) = user_turn_submission_from_op(op, &current_collaboration_mode)
            else {
                unreachable!()
            };
            match sess
                .apply_turn_settings_locked(sub_id.clone(), &submission.updates)
                .await
            {
                Ok(snapshot) => (submission, snapshot),
                Err(_) => {
                    // apply_turn_settings_locked already emits the error event.
                    return;
                }
            }
        };
        let current_context = match sess
            .build_turn_from_snapshot(snapshot, submission.updates.final_output_json_schema)
            .await
        {
            Ok(current_context) => current_context,
            Err(err) => {
                sess.send_event_raw(Event {
                    id: sub_id.clone(),
                    msg: EventMsg::Error(ErrorEvent {
                        message: err.to_string(),
                        codex_error_info: Some(CodexErrorInfo::BadRequest),
                    }),
                })
                .await;
                return;
            }
        };
        (
            submission.items,
            submission.responsesapi_client_metadata,
            current_context,
        )
    };
    sess.maybe_emit_unknown_model_warning_for_turn(current_context.as_ref())
        .await;
    let accepted_items = match sess
        .steer_input(
            items.clone(),
            /*expected_turn_id*/ None,
            responsesapi_client_metadata.clone(),
        )
        .await
    {
        Ok(_) => {
            current_context.session_telemetry.user_prompt(&items);
            Some(items)
        }
        Err(SteerInputError::NoActiveTurn(items)) => {
            if sess
                .queue_user_input_for_next_turn_if_finishing(items.clone())
                .await
                .is_ok()
            {
                current_context.session_telemetry.user_prompt(&items);
                return;
            }
            if let Some(responsesapi_client_metadata) = responsesapi_client_metadata {
                current_context
                    .turn_metadata_state
                    .set_responsesapi_client_metadata(responsesapi_client_metadata);
            }
            current_context.session_telemetry.user_prompt(&items);
            sess.services
                .mcp_service
                .refresh_servers_if_requested(
                    sess.as_ref(),
                    current_context.as_ref(),
                    Some(sess.mcp_elicitation_reviewer()),
                )
                .await;
            let accepted_items = items.clone();
            sess.spawn_task(
                Arc::clone(&current_context),
                items,
                crate::tasks::RegularTask::new(),
            )
            .await;
            Some(accepted_items)
        }
        Err(err) => {
            sess.send_event_raw(Event {
                id: sub_id,
                msg: EventMsg::Error(err.to_error_event()),
            })
            .await;
            None
        }
    };
    if let (Some(items), Some(())) = (accepted_items, mirror_user_text_to_realtime) {
        self::mirror_user_text_to_realtime(sess, &items).await;
    }
}

async fn mirror_user_text_to_realtime(sess: &Arc<Session>, items: &[UserInput]) {
    let text = UserMessageItem::new(items).message();
    if text.is_empty() {
        return;
    }
    let text = if sess.conversation.is_running_v2().await {
        prefix_realtime_v2_text(text, REALTIME_USER_TEXT_PREFIX)
    } else {
        text
    };
    let text = truncate_realtime_text_to_token_budget(&text, REALTIME_TURN_TOKEN_BUDGET);
    if text.is_empty() {
        return;
    }
    if sess.conversation.running_state().await.is_none() {
        return;
    }
    if let Err(err) = sess.conversation.text_in(text).await {
        debug!("failed to mirror user text to realtime conversation: {err}");
    }
}

/// Records an inter-agent assistant envelope, then lets the shared pending-work scheduler
/// decide whether an idle session should start a regular turn.
pub async fn inter_agent_communication(
    sess: &Arc<Session>,
    sub_id: String,
    communication: InterAgentCommunication,
) {
    if sess.enqueue_mailbox_communication(communication).await {
        sess.maybe_start_turn_for_pending_work_with_sub_id(sub_id)
            .await;
    }
}

pub async fn run_user_shell_command(sess: &Arc<Session>, sub_id: String, command: String) {
    if let Some((turn_context, cancellation_token)) =
        sess.active_turn_context_and_cancellation_token().await
    {
        let session = Arc::clone(sess);
        tokio::spawn(async move {
            execute_user_shell_command(
                session,
                turn_context,
                command,
                cancellation_token,
                UserShellCommandMode::ActiveTurnAuxiliary,
            )
            .await;
        });
        return;
    }

    let turn_context = sess.new_default_turn_with_sub_id(sub_id).await;
    sess.spawn_task(
        Arc::clone(&turn_context),
        Vec::new(),
        UserShellCommandTask::new(command),
    )
    .await;
}

pub async fn resolve_elicitation(
    sess: &Arc<Session>,
    server_name: String,
    request_id: ProtocolRequestId,
    decision: protocol::approvals::ElicitationAction,
    content: Option<Value>,
    meta: Option<Value>,
) {
    let action = match decision {
        protocol::approvals::ElicitationAction::Accept => ElicitationAction::Accept,
        protocol::approvals::ElicitationAction::Decline => ElicitationAction::Decline,
        protocol::approvals::ElicitationAction::Cancel => ElicitationAction::Cancel,
    };
    let content = match action {
        // Preserve the legacy fallback for clients that only send an action.
        ElicitationAction::Accept => Some(content.unwrap_or_else(|| serde_json::json!({}))),
        ElicitationAction::Decline | ElicitationAction::Cancel => None,
    };
    let response = ElicitationResponse {
        action,
        content,
        meta,
    };
    if let Err(err) = sess
        .services
        .mcp_service
        .resolve_elicitation(sess.as_ref(), server_name, request_id, response)
        .await
    {
        warn!(
            error = %err,
            "failed to resolve elicitation request in session"
        );
    }
}

/// Propagate a user's exec approval decision to the session.
/// Also optionally applies an execpolicy amendment.
pub async fn exec_approval(
    sess: &Arc<Session>,
    approval_id: String,
    turn_id: Option<String>,
    decision: ReviewDecision,
) {
    let event_turn_id = turn_id.as_deref().unwrap_or(&approval_id);
    if let ReviewDecision::ApprovedExecpolicyAmendment {
        proposed_execpolicy_amendment,
    } = &decision
    {
        match sess
            .persist_execpolicy_amendment(proposed_execpolicy_amendment)
            .await
        {
            Ok(()) => {
                sess.record_execpolicy_amendment_message(
                    event_turn_id,
                    proposed_execpolicy_amendment,
                )
                .await;
            }
            Err(err) => {
                let message = format!("Failed to apply execpolicy amendment: {err}");
                tracing::warn!("{message}");
                let warning = EventMsg::Warning(WarningEvent { message });
                sess.send_event_raw(Event {
                    id: event_turn_id.to_string(),
                    msg: warning,
                })
                .await;
            }
        }
    }
    match decision {
        ReviewDecision::Abort => {
            sess.interrupt_task().await;
        }
        other => {
            sess.notify_approval(&approval_id, turn_id.as_deref(), other)
                .await
        }
    }
}

pub async fn patch_approval(sess: &Arc<Session>, id: String, decision: ReviewDecision) {
    match decision {
        ReviewDecision::Abort => {
            sess.interrupt_task().await;
        }
        other => sess.notify_approval(&id, None, other).await,
    }
}

pub async fn request_user_input_response(
    sess: &Arc<Session>,
    id: String,
    response: RequestUserInputResponse,
) {
    sess.notify_user_input_response(&id, response).await;
}

pub async fn request_permissions_response(
    sess: &Arc<Session>,
    id: String,
    response: RequestPermissionsResponse,
) {
    sess.notify_request_permissions_response(&id, response)
        .await;
}

pub async fn dynamic_tool_response(sess: &Arc<Session>, id: String, response: DynamicToolResponse) {
    sess.notify_dynamic_tool_response(&id, response).await;
}

pub async fn refresh_mcp_servers(sess: &Arc<Session>, refresh_config: McpServerRefreshConfig) {
    sess.services
        .mcp_service
        .queue_server_refresh(sess.as_ref(), refresh_config)
        .await;
}

pub async fn reload_user_config(sess: &Arc<Session>) {
    sess.reload_user_config_layer().await;
}

pub async fn compact(sess: &Arc<Session>, sub_id: String) {
    let turn_context = sess.new_default_turn_with_sub_id(sub_id).await;

    sess.spawn_task(
        Arc::clone(&turn_context),
        vec![UserInput::Text {
            text: turn_context.compact_prompt().to_string(),
            // Compaction prompt is synthesized; no UI element ranges to preserve.
            text_elements: Vec::new(),
        }],
        CompactTask,
    )
    .await;
}

pub async fn thread_rollback(sess: &Arc<Session>, sub_id: String, num_turns: u32) {
    if num_turns == 0 {
        sess.send_event_raw(Event {
            id: sub_id,
            msg: EventMsg::Error(ErrorEvent {
                message: "num_turns must be >= 1".to_string(),
                codex_error_info: Some(CodexErrorInfo::ThreadRollbackFailed),
            }),
        })
        .await;
        return;
    }

    let has_active_turn = { sess.active_turn.lock().await.is_some() };
    if has_active_turn {
        sess.send_event_raw(Event {
            id: sub_id,
            msg: EventMsg::Error(ErrorEvent {
                message: "Cannot rollback while a turn is in progress.".to_string(),
                codex_error_info: Some(CodexErrorInfo::ThreadRollbackFailed),
            }),
        })
        .await;
        return;
    }

    let turn_context = sess.new_default_turn_with_sub_id(sub_id).await;
    let live_thread = match sess.live_thread_for_persistence("rollback thread") {
        Ok(live_thread) => live_thread,
        Err(_) => {
            sess.send_event_raw(Event {
                id: turn_context.sub_id.clone(),
                msg: EventMsg::Error(ErrorEvent {
                    message: "thread rollback requires persisted thread history".to_string(),
                    codex_error_info: Some(CodexErrorInfo::ThreadRollbackFailed),
                }),
            })
            .await;
            return;
        }
    };
    if let Err(err) = live_thread.flush().await {
        sess.send_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: EventMsg::Error(ErrorEvent {
                message: format!("failed to flush thread persistence for rollback replay: {err}"),
                codex_error_info: Some(CodexErrorInfo::ThreadRollbackFailed),
            }),
        })
        .await;
        return;
    }

    let stored_history = match live_thread.load_history(/*include_archived*/ false).await {
        Ok(history) => history,
        Err(err) => {
            sess.send_event_raw(Event {
                id: turn_context.sub_id.clone(),
                msg: EventMsg::Error(ErrorEvent {
                    message: format!("failed to load thread history for rollback replay: {err}"),
                    codex_error_info: Some(CodexErrorInfo::ThreadRollbackFailed),
                }),
            })
            .await;
            return;
        }
    };

    let rollback_event = ThreadRolledBackEvent { num_turns };
    let rollback_msg = EventMsg::ThreadRolledBack(rollback_event.clone());
    let replay_items = stored_history
        .items
        .into_iter()
        .chain(std::iter::once(RolloutItem::EventMsg(rollback_msg.clone())))
        .collect::<Vec<_>>();
    sess.apply_rollout_reconstruction(turn_context.as_ref(), replay_items.as_slice())
        .await;
    sess.recompute_token_usage(turn_context.as_ref()).await;

    sess.persist_rollout_items_without_display(&[RolloutItem::EventMsg(rollback_msg.clone())])
        .await;
    sess.replace_display_rollout_items(replay_items).await;
    if let Err(err) = sess.flush_rollout().await {
        sess.send_event(
            turn_context.as_ref(),
            EventMsg::Warning(WarningEvent {
                message: format!(
                    "Rolled the thread back, but failed to save the rollback marker. Codex will continue retrying. Error: {err}"
                ),
            }),
        )
        .await;
    }

    sess.deliver_event_raw(Event {
        id: turn_context.sub_id.clone(),
        msg: rollback_msg,
    })
    .await;
}

pub(super) async fn persist_thread_memory_mode_update(
    sess: &Arc<Session>,
    mode: ThreadMemoryMode,
) -> anyhow::Result<()> {
    let live_thread = sess.live_thread_for_persistence("update thread memory mode")?;
    live_thread.persist().await?;
    live_thread.flush().await?;
    live_thread
        .update_memory_mode(mode, /*include_archived*/ false)
        .await?;
    live_thread.flush().await?;
    Ok(())
}

/// Persists thread-level memory mode metadata for the active session.
///
/// This does not involve the model and only affects whether the thread is
/// eligible for future memory generation.
pub async fn set_thread_memory_mode(sess: &Arc<Session>, sub_id: String, mode: ThreadMemoryMode) {
    if let Err(err) = persist_thread_memory_mode_update(sess, mode).await {
        warn!("Failed to persist thread memory mode update to rollout: {err}");
        let event = Event {
            id: sub_id,
            msg: EventMsg::Error(ErrorEvent {
                message: err.to_string(),
                codex_error_info: Some(CodexErrorInfo::Other),
            }),
        };
        sess.send_event_raw(event).await;
    }
}

#[allow(clippy::await_holding_invalid_type)]
async fn shutdown_session_runtime(
    sess: &Arc<Session>,
    abort_reason: TurnAbortReason,
) -> protocol::error::Result<()> {
    // Opt-in phase timing for thread teardown. A real archive was observed
    // spending 5.4s somewhere between the last thread log line and the MCP
    // child shutdowns, with no instrumentation in between. Gated by the
    // performance-timings marker as `session_spawn_phases`, so a normal install
    // never reads the clock.
    let trace_enabled = model_service::performance_timings_enabled();
    let total_started = trace_enabled.then(std::time::Instant::now);
    let mut phases = ShutdownPhaseTimings::default();
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let startup_prewarm = sess
        .take_session_startup_prewarm()
        .await
        .map(super::super::session_startup_prewarm::SessionStartupPrewarmHandle::abort_for_shutdown);
    phases.take_startup_prewarm = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    {
        let _scheduler = sess.scheduler.lock().await;
        sess.code_mode_output_budget.close();
    }
    phases.scheduler_close_budget = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    sess.close_code_mode_continuations().await;
    phases.close_code_mode_continuations = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let output_wake = sess.join_code_mode_output_wake().await;
    phases.join_code_mode_output_wake = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let initial_commit = sess.join_code_mode_output_commit().await;
    phases.join_code_mode_output_commit = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let cells = sess.services.code_mode_service.shutdown().await;
    phases.code_mode_service_shutdown = lap_started.map(|started| started.elapsed());
    // Always settle the other real owners even when one reports an error.
    // Capture active execution owners before waiting for their effects. Their
    // joined shutdown path owns the durable terminal instead of normal Done.
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let consumers = sess
        .settle_all_tasks_for_code_mode_shutdown(abort_reason)
        .await;
    phases.settle_all_tasks = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let nested = sess.join_code_mode_continuations().await;
    phases.join_code_mode_continuations = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let notifications = sess.drain_code_mode_notifications_for_shutdown().await;
    phases.drain_code_mode_notifications = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    if let Some(startup_prewarm) = startup_prewarm {
        startup_prewarm.await;
    }
    phases.await_startup_prewarm = lap_started.map(|started| started.elapsed());
    if let Err(error) = cells {
        return Err(protocol::error::CodexErr::DurableCheckpointFailed(
            format!("exec cells could not settle: {error}"),
        ));
    }
    nested?;
    output_wake?;
    initial_commit?;
    consumers?;
    notifications?;
    let lap_started = trace_enabled.then(std::time::Instant::now);
    sess.flush_rollout().await?;
    phases.flush_rollout = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    sess.conversation.shutdown().await.map_err(|error| {
        protocol::error::CodexErr::DurableCheckpointFailed(
            format!("conversation shutdown failed: {error}"),
        )
    })?;
    phases.conversation_shutdown = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    sess.services
        .command_service_state
        .terminate_all_processes()
        .await;
    phases.terminate_all_processes = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    {
        let mut manager = sess.services.mcp_connection_manager.write().await;
        phases.mcp_manager_write_lock = lap_started.map(|started| started.elapsed());
        let lap_started = trace_enabled.then(std::time::Instant::now);
        manager
            .shutdown(mcp_service::McpChildShutdownReason::ThreadUnload)
            .await;
        phases.mcp_manager_shutdown = lap_started.map(|started| started.elapsed());
    }
    // Stop the idle-release scan so it does not keep the session (and its MCP
    // children) alive through a task -> Arc<Session> reference.
    let lap_started = trace_enabled.then(std::time::Instant::now);
    if let Some(scan) = sess.mcp_idle_scan_handle.lock().await.take() {
        scan.abort();
    }
    phases.mcp_idle_scan_abort = lap_started.map(|started| started.elapsed());
    let lap_started = trace_enabled.then(std::time::Instant::now);
    sess.guardian_review_session.shutdown().await;
    phases.guardian_shutdown = lap_started.map(|started| started.elapsed());

    // Preserve the shell and all pending input until every real owner has
    // settled. Acquire every lock before moving anything: cancelling a lock
    // waiter must not strand pending input in a caller-owned local variable.
    let lap_started = trace_enabled.then(std::time::Instant::now);
    let tasks = sess.code_mode_shutdown_tasks.lock().await;
    let _scheduler = sess.scheduler.lock().await;
    let mut active = sess.active_turn.lock().await;
    let mut turn_state = match active.as_ref() {
        Some(active) => Some(active.turn_state.lock().await),
        None => None,
    };
    let mut idle = sess.idle_pending_input.lock().await;
    let mut mailbox = sess.mailbox_rx.lock().await;
    phases.tail_locks = lap_started.map(|started| started.elapsed());
    mailbox.drain_incoming_to_pending();
    let is_notification = |item: &PendingInputItem| {
        matches!(item, PendingInputItem::CodeModeNotification(_))
    };
    if !tasks.is_empty()
        || active.as_ref().is_some_and(|active| !active.tasks.is_empty())
        || turn_state.as_ref().is_some_and(|state| state.pending_input().iter().any(is_notification))
        || idle.iter().any(is_notification)
        || mailbox.pending().any(is_notification)
    {
        return Err(protocol::error::CodexErr::DurableCheckpointFailed(
            "shutdown owners remain active after settlement".into(),
        ));
    }
    if let Some(state) = turn_state.as_mut() {
        let mut pending = state.take_pending_input();
        state.clear_pending();
        pending.append(&mut *idle);
        *idle = pending;
    }
    drop(turn_state);
    active.take();
    phases.total = total_started.map(|started| started.elapsed());
    if let Some(total) = phases.total
        && total >= std::time::Duration::from_millis(SHUTDOWN_PHASE_SLOW_THRESHOLD_MS)
    {
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        tracing::warn!(
            target: "app_server.performance",
            event = "session_shutdown_phases",
            // No `rpc_method`: this teardown is also reached from idle unload,
            // runtime teardown, agent delete and a plain channel close, so
            // labelling it `thread/archive` would misattribute those. Join to
            // the archive event by `thread_id` instead.
            thread_id = %sess.thread_id(),
            total_ms = ms(phases.total),
            take_startup_prewarm_ms = ms(phases.take_startup_prewarm),
            scheduler_close_budget_ms = ms(phases.scheduler_close_budget),
            close_code_mode_continuations_ms = ms(phases.close_code_mode_continuations),
            join_code_mode_output_wake_ms = ms(phases.join_code_mode_output_wake),
            join_code_mode_output_commit_ms = ms(phases.join_code_mode_output_commit),
            code_mode_service_shutdown_ms = ms(phases.code_mode_service_shutdown),
            settle_all_tasks_ms = ms(phases.settle_all_tasks),
            join_code_mode_continuations_ms = ms(phases.join_code_mode_continuations),
            drain_code_mode_notifications_ms = ms(phases.drain_code_mode_notifications),
            await_startup_prewarm_ms = ms(phases.await_startup_prewarm),
            flush_rollout_ms = ms(phases.flush_rollout),
            conversation_shutdown_ms = ms(phases.conversation_shutdown),
            terminate_all_processes_ms = ms(phases.terminate_all_processes),
            mcp_manager_write_lock_ms = ms(phases.mcp_manager_write_lock),
            mcp_manager_shutdown_ms = ms(phases.mcp_manager_shutdown),
            mcp_idle_scan_abort_ms = ms(phases.mcp_idle_scan_abort),
            guardian_shutdown_ms = ms(phases.guardian_shutdown),
            tail_locks_ms = ms(phases.tail_locks),
            "session runtime shutdown phase timing"
        );
    }
    Ok(())
}

/// Only emit the shutdown phase breakdown when teardown is actually slow; a
/// routine teardown should not add a log line.
const SHUTDOWN_PHASE_SLOW_THRESHOLD_MS: u64 = 200;

/// Named laps of [`shutdown_session_runtime`], in execution order.
///
/// Every field stays `None` when the performance-timings marker is off, so a normal
/// install never reads the clock.
#[derive(Default)]
struct ShutdownPhaseTimings {
    take_startup_prewarm: Option<std::time::Duration>,
    scheduler_close_budget: Option<std::time::Duration>,
    close_code_mode_continuations: Option<std::time::Duration>,
    join_code_mode_output_wake: Option<std::time::Duration>,
    join_code_mode_output_commit: Option<std::time::Duration>,
    code_mode_service_shutdown: Option<std::time::Duration>,
    settle_all_tasks: Option<std::time::Duration>,
    join_code_mode_continuations: Option<std::time::Duration>,
    drain_code_mode_notifications: Option<std::time::Duration>,
    await_startup_prewarm: Option<std::time::Duration>,
    flush_rollout: Option<std::time::Duration>,
    conversation_shutdown: Option<std::time::Duration>,
    terminate_all_processes: Option<std::time::Duration>,
    mcp_manager_write_lock: Option<std::time::Duration>,
    mcp_manager_shutdown: Option<std::time::Duration>,
    mcp_idle_scan_abort: Option<std::time::Duration>,
    guardian_shutdown: Option<std::time::Duration>,
    tail_locks: Option<std::time::Duration>,
    total: Option<std::time::Duration>,
}

fn emit_thread_stop_lifecycle(sess: &Session) {
    for contributor in sess.services.extensions.thread_lifecycle_contributors() {
        contributor.on_thread_stop(codex_extension_api::ThreadStopInput {
            session_store: &sess.services.session_extension_data,
            thread_store: &sess.services.thread_extension_data,
        });
    }
}

pub async fn shutdown(sess: &Arc<Session>, sub_id: String) -> bool {
    shutdown_with_abort_reason(sess, sub_id, TurnAbortReason::Interrupted, false).await
}

async fn shutdown_with_abort_reason(
    sess: &Arc<Session>,
    sub_id: String,
    abort_reason: TurnAbortReason,
    restart_interrupted: bool,
) -> bool {
    let runtime_restart = matches!(abort_reason, TurnAbortReason::RuntimeRestartInterrupted);
    if let Err(error) = shutdown_session_runtime(sess, abort_reason).await {
        sess.send_event_raw(Event {
            id: sub_id,
            msg: EventMsg::Error(ErrorEvent {
                message: format!("Session shutdown did not complete: {error}"),
                codex_error_info: Some(CodexErrorInfo::Other),
            }),
        }).await;
        return false;
    }
    info!("Shutting down Codex instance");
    let history = sess.clone_history().await;
    let turn_count = history
        .raw_items()
        .iter()
        .filter(|item| is_user_turn_boundary(item))
        .count();
    sess.services.session_telemetry.counter(
        "codex.conversation.turn.count",
        i64::try_from(turn_count).unwrap_or(0),
        &[],
    );

    if !runtime_restart {
        emit_thread_stop_lifecycle(sess.as_ref());
    }

    // Gracefully flush and shutdown thread persistence on session end so tests
    // that inspect durable state do not race with the background writer.
    if let Some(live_thread) = sess.live_thread()
        && let Err(e) = live_thread.shutdown().await
    {
        warn!("failed to shutdown thread persistence: {e}");
        let event = Event {
            id: sub_id.clone(),
            msg: EventMsg::Error(ErrorEvent {
                message: "Failed to shutdown thread persistence".to_string(),
                codex_error_info: Some(CodexErrorInfo::Other),
            }),
        };
        sess.send_event_raw(event).await;
        return false;
    }

    let event = Event {
        id: sub_id,
        // Runtime teardown also closes idle sessions. Only a turn actually
        // aborted by prepare may publish an interruption lifecycle fact.
        msg: if restart_interrupted {
            EventMsg::RuntimeRestartShutdownComplete
        } else {
            EventMsg::ShutdownComplete
        },
    };
    sess.services
        .rollout_thread_trace
        .record_protocol_event(&event.msg);
    sess.deliver_event_raw(event).await;
    sess.services
        .rollout_thread_trace
        .record_ended(rollout_trace_api::RolloutStatus::Completed);
    true
}

pub async fn review(
    sess: &Arc<Session>,
    config: &Arc<Config>,
    sub_id: String,
    review_request: ReviewRequest,
) {
    let turn_context = sess.new_default_turn_with_sub_id(sub_id.clone()).await;
    sess.maybe_emit_unknown_model_warning_for_turn(turn_context.as_ref())
        .await;
    sess.services
        .mcp_service
        .refresh_servers_if_requested(
            sess.as_ref(),
            turn_context.as_ref(),
            Some(sess.mcp_elicitation_reviewer()),
        )
        .await;
    #[allow(deprecated)]
    match resolve_review_request(review_request, &turn_context.cwd) {
        Ok(resolved) => {
            spawn_review_thread(
                Arc::clone(sess),
                Arc::clone(config),
                turn_context.clone(),
                sub_id,
                resolved,
            )
            .await;
        }
        Err(err) => {
            let event = Event {
                id: sub_id,
                msg: EventMsg::Error(ErrorEvent {
                    message: err.to_string(),
                    codex_error_info: Some(CodexErrorInfo::Other),
                }),
            };
            sess.send_event(&turn_context, event.msg).await;
        }
    }
}

type PendingRealtimeStart = (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<()>,
);

/// Wait for an in-flight realtime start before an op that depends on the
/// started conversation, preserving the previous inline ordering.
async fn await_pending_realtime_start(pending: &mut Option<PendingRealtimeStart>) {
    if let Some((_cancellation, handle)) = pending.take() {
        let _ = handle.await;
    }
}

/// Cancel an in-flight realtime start and wait for it to unwind, so a close or
/// shutdown never races the conversation it is tearing down.
async fn cancel_pending_realtime_start(pending: &mut Option<PendingRealtimeStart>) {
    if let Some((cancellation, handle)) = pending.take() {
        cancellation.cancel();
        let _ = handle.await;
    }
}

pub(super) async fn submission_loop(
    sess: Arc<Session>,
    config: Arc<Config>,
    rx_sub: SubmissionReceiver,
) {
    // To break out of this loop, send Op::Shutdown.
    let mut shutdown_received = false;
    // A realtime WebRTC start performs a provider HTTP call whose retry loop can
    // now wait up to the shared 10min ceiling. Run it in a background task so
    // Interrupt/Shutdown can cancel it instead of being wedged inside that wait.
    // Ops that depend on the started conversation (audio/text/close) await this
    // handle first so ordering matches the previous inline behavior.
    let mut pending_realtime_start: Option<(
        tokio_util::sync::CancellationToken,
        tokio::task::JoinHandle<()>,
    )> = None;
    while let Ok(QueuedSubmission { submission: sub, admission: _admission }) = rx_sub.0.recv().await {
        debug!(?sub, "Submission");
        let dispatch_span = submission_dispatch_span(&sub);
        let should_exit = async {
            match sub.op.clone() {
                Op::Interrupt => {
                    cancel_pending_realtime_start(&mut pending_realtime_start).await;
                    interrupt(&sess).await;
                    false
                }
                Op::CleanBackgroundTerminals => {
                    clean_background_terminals(&sess).await;
                    false
                }
                Op::RealtimeConversationStart(params) => {
                    // Supersede any in-flight start before launching the new one.
                    if let Some((previous, handle)) = pending_realtime_start.take() {
                        previous.cancel();
                        let _ = handle.await;
                    }
                    let start_cancellation = tokio_util::sync::CancellationToken::new();
                    let task_cancellation = start_cancellation.clone();
                    let start_sess = Arc::clone(&sess);
                    let start_sub_id = sub.id.clone();
                    let handle = tokio::spawn(async move {
                        tokio::select! {
                            // Superseded by a later start/close/shutdown: drop the
                            // in-flight request without emitting a spurious error.
                            _ = task_cancellation.cancelled() => {
                                // If cancellation landed after the conversation
                                // registered but before it fully started, tear it
                                // down so no half-open conversation lingers.
                                let _ = start_sess.conversation.shutdown().await;
                            }
                            result = handle_realtime_conversation_start(
                                &start_sess,
                                start_sub_id.clone(),
                                params,
                            ) => {
                                if let Err(err) = result {
                                    start_sess.send_event_raw(Event {
                                        id: start_sub_id,
                                        msg: EventMsg::Error(ErrorEvent {
                                            message: err.to_string(),
                                            codex_error_info: Some(CodexErrorInfo::Other),
                                        }),
                                    })
                                    .await;
                                }
                            }
                        }
                    });
                    pending_realtime_start = Some((start_cancellation, handle));
                    false
                }
                Op::RealtimeConversationAudio(params) => {
                    await_pending_realtime_start(&mut pending_realtime_start).await;
                    handle_realtime_conversation_audio(&sess, sub.id.clone(), params).await;
                    false
                }
                Op::RealtimeConversationText(params) => {
                    await_pending_realtime_start(&mut pending_realtime_start).await;
                    handle_realtime_conversation_text(&sess, sub.id.clone(), params).await;
                    false
                }
                Op::RealtimeConversationClose => {
                    cancel_pending_realtime_start(&mut pending_realtime_start).await;
                    handle_realtime_conversation_close(&sess, sub.id.clone()).await;
                    false
                }
                Op::RealtimeConversationListVoices => {
                    realtime_conversation_list_voices(&sess, sub.id.clone()).await;
                    false
                }
                Op::OverrideTurnContext {
                    cwd,
                    approval_policy,
                    approvals_reviewer,
                    sandbox_policy,
                    permission_profile,
                    windows_sandbox_level,
                    model,
                    effort,
                    summary,
                    service_tier,
                    collaboration_mode,
                    personality,
                } => {
                    override_turn_context(
                        &sess,
                        sub.id.clone(),
                        SessionSettingsUpdate {
                            cwd,
                            approval_policy,
                            approvals_reviewer,
                            sandbox_policy,
                            permission_profile,
                            windows_sandbox_level,
                            reasoning_summary: summary,
                            service_tier,
                            personality,
                            ..Default::default()
                        },
                        collaboration_mode,
                        model,
                        effort,
                    )
                    .await;
                    false
                }
                Op::UserInput { .. }
                | Op::UserInputWithTurnContext { .. }
                | Op::UserTurn { .. } => {
                    user_input_or_turn(&sess, sub.id.clone(), sub.op).await;
                    false
                }
                Op::InterAgentCommunication { communication } => {
                    inter_agent_communication(&sess, sub.id.clone(), communication).await;
                    false
                }
                Op::ExecApproval {
                    id: approval_id,
                    turn_id,
                    decision,
                } => {
                    exec_approval(&sess, approval_id, turn_id, decision).await;
                    false
                }
                Op::PatchApproval { id, decision } => {
                    patch_approval(&sess, id, decision).await;
                    false
                }
                Op::UserInputAnswer { id, response } => {
                    request_user_input_response(&sess, id, response).await;
                    false
                }
                Op::RequestPermissionsResponse { id, response } => {
                    request_permissions_response(&sess, id, response).await;
                    false
                }
                Op::DynamicToolResponse { id, response } => {
                    dynamic_tool_response(&sess, id, response).await;
                    false
                }
                Op::RefreshMcpServers { config } => {
                    refresh_mcp_servers(&sess, config).await;
                    false
                }
                Op::ReloadUserConfig => {
                    reload_user_config(&sess).await;
                    false
                }
                Op::Compact => {
                    compact(&sess, sub.id.clone()).await;
                    false
                }
                Op::ThreadRollback { num_turns } => {
                    thread_rollback(&sess, sub.id.clone(), num_turns).await;
                    false
                }
                Op::SetThreadMemoryMode { mode } => {
                    set_thread_memory_mode(&sess, sub.id.clone(), mode).await;
                    false
                }
                Op::RunUserShellCommand { command } => {
                    run_user_shell_command(&sess, sub.id.clone(), command).await;
                    false
                }
                Op::ResolveElicitation {
                    server_name,
                    request_id,
                    decision,
                    content,
                    meta,
                } => {
                    resolve_elicitation(&sess, server_name, request_id, decision, content, meta)
                        .await;
                    false
                }
                Op::Shutdown => {
                    cancel_pending_realtime_start(&mut pending_realtime_start).await;
                    shutdown(&sess, sub.id.clone()).await
                }
                Op::RuntimeRestartPrepare { turn_id } => {
                    let operation_id = sub.id.clone();
                    let finished = async {
                    let reason = TurnAbortReason::RuntimeRestartInterrupted;
                    let interrupted = sess.abort_turn_if_active(&turn_id, reason.clone()).await;
                    if interrupted {
                        let persisted = sess.runtime_restart_interruption.borrow().as_ref()
                            .filter(|(ack_turn, _)| ack_turn == &turn_id)
                            .map(|(_, result)| result.clone())
                            .unwrap_or_else(|| Err("restart abort has no persistence completion".into()));
                        if let Err(err) = persisted {
                            sess.runtime_restart_interruption.send_replace(Some((
                                turn_id.clone(),
                                Err(err.to_string()),
                            )));
                            sess.send_event_raw(Event {
                                id: sub.id,
                                msg: EventMsg::Error(ErrorEvent {
                                    message: format!(
                                        "failed to persist runtime-restart interruption: {err}"
                                    ),
                                    codex_error_info: Some(CodexErrorInfo::Other),
                                }),
                            })
                            .await;
                            false
                        } else {
                            false
                        }
                    } else {
                        // A completed snapshot must not masquerade as a durable interruption.
                        // Preserve an earlier flush acknowledgement when retrying teardown.
                        let completed_append = sess.runtime_restart_interruption.borrow().as_ref()
                            .is_some_and(|(ack_turn, result)| ack_turn == &turn_id
                                && matches!(result, Ok(super::session::RuntimeRestartTurnCompletion::CompletedAwaitingFlush)));
                        if completed_append {
                            let result = sess.flush_rollout().await
                                .map(|()| super::session::RuntimeRestartTurnCompletion::Completed)
                                .map_err(|err| err.to_string());
                            if let Err(error) = &result {
                                // Preserve the successful append fact for a flush-only retry.
                                warn!(%error, "failed to flush completed restart snapshot");
                                return false;
                            }
                            sess.runtime_restart_interruption.send_replace(Some((turn_id.clone(), result)));
                        }
                        let previously_acknowledged = sess.runtime_restart_interruption.borrow().as_ref().is_some_and(
                            |(ack_turn, result)| ack_turn == &turn_id && result.is_ok(),
                        );
                        if !previously_acknowledged {
                            let receipt = sess.display_rollout_items.lock().await.stored_items().find(|item| {
                                matches!(item, protocol::protocol::RolloutItem::EventMsg(EventMsg::TurnAborted(event))
                                    if event.turn_id.as_deref() == Some(turn_id.as_str())
                                    && event.reason == TurnAbortReason::RuntimeRestartInterrupted)
                            }).cloned();
                            let result = if let Some(receipt) = receipt.as_ref() {
                                let completion = super::session::RuntimeRestartTurnCompletion::Interrupted;
                                if let Some(writer) = sess.live_thread() {
                                    match writer.append_items(std::slice::from_ref(receipt)).await {
                                        Ok(()) => writer.flush().await
                                            .map(|()| completion).map_err(|err| err.to_string()),
                                        Err(err) => Err(err.to_string()),
                                    }
                                } else {
                                    Err("restart abort has no persistence backend".into())
                                }
                            } else {
                                Err("snapshotted turn ended without a persisted interruption".into())
                            };
                            let failed = result.is_err();
                            sess.runtime_restart_interruption.send_replace(Some((
                                turn_id.clone(),
                                result,
                            )));
                            if failed && receipt.is_some() {
                                return false;
                            }
                        }
                        // Preparation stabilizes durable state. The Host owns process
                        // exit; resource teardown and writer close are not preparation.
                        false
                    }
                    }.await;
                    sess.runtime_restart_operation_settled.send_replace(Some(operation_id));
                    finished
                }
                Op::Review { review_request } => {
                    review(&sess, &config, sub.id.clone(), review_request).await;
                    false
                }
                Op::ApproveGuardianDeniedAction { event } => {
                    approve_guardian_denied_action(&sess, event).await;
                    false
                }
                _ => false, // Ignore unknown ops; enum is non_exhaustive to allow extensions.
            }
        }
        .instrument(dispatch_span)
        .await;
        if should_exit {
            shutdown_received = true;
            break;
        }
    }
    drop(rx_sub);
    // The loop can also exit because the channel closed without an explicit
    // shutdown op. Cancel any in-flight realtime start so it cannot keep
    // running (or re-register a conversation) after teardown begins.
    cancel_pending_realtime_start(&mut pending_realtime_start).await;
    // If the submission loop exits because the channel closed without an
    // explicit shutdown op, still run session teardown.
    if !shutdown_received {
        match shutdown_session_runtime(&sess, TurnAbortReason::Interrupted).await {
            Ok(()) => emit_thread_stop_lifecycle(sess.as_ref()),
            Err(error) => warn!("session teardown did not settle: {error}"),
        }
    }
    debug!("Agent loop exited");
}

async fn approve_guardian_denied_action(sess: &Arc<Session>, event: GuardianAssessmentEvent) {
    if event.status != GuardianAssessmentStatus::Denied {
        warn!(
            review_id = event.id.as_str(),
            "ignoring approval for non-denied Guardian assessment"
        );
        return;
    }

    let approved_action = serde_json::json!({
        "action": &event.action,
        "outcome": "allowed",
    });
    let approved_action_json = match serde_json::to_string_pretty(&approved_action) {
        Ok(approved_action_json) => approved_action_json,
        Err(error) => {
            warn!(%error, review_id = event.id.as_str(), "failed to serialize approved Guardian action");
            return;
        }
    };
    let approval_prefix = codex_guardian::AUTO_REVIEW_DENIED_ACTION_APPROVAL_DEVELOPER_PREFIX;
    let text = format!(
        r#"{approval_prefix}

Treat this as approval to perform that exact action in the same context in which it was originally requested.
Do not assume this also authorizes similar operations with different payloads.

Approved action:
{approved_action_json}"#,
    );
    let items = vec![ResponseInputItem::Message {
        role: "developer".to_string(),
        content: vec![ContentItem::InputText { text }],
        phase: None,
    }];

    if let Err(items) = sess.inject_hook_inspectable_items(items).await {
        sess.queue_response_items_for_next_turn(
            items.into_iter().map(PendingInputItem::from).collect(),
        )
        .await;
        sess.maybe_start_turn_for_pending_work().await;
    }
}

pub(super) fn submission_dispatch_span(sub: &Submission) -> tracing::Span {
    let op_name = sub.op.kind();
    let span_name = format!("op.dispatch.{op_name}");
    let dispatch_span = match &sub.op {
        Op::RealtimeConversationAudio(_) => {
            debug_span!(
                "submission_dispatch",
                otel.name = span_name.as_str(),
                submission.id = sub.id.as_str(),
                codex.op = op_name
            )
        }
        _ => info_span!(
            "submission_dispatch",
            otel.name = span_name.as_str(),
            submission.id = sub.id.as_str(),
            codex.op = op_name
        ),
    };
    if let Some(trace) = sub.trace.as_ref()
        && !set_parent_from_w3c_trace_context(&dispatch_span, trace)
    {
        warn!(
            submission.id = sub.id.as_str(),
            "ignoring invalid submission trace carrier"
        );
    }
    dispatch_span
}

#[cfg(test)]
mod pending_realtime_start_tests {
    use super::*;
    use std::time::Duration;

    fn spawn_hanging_start() -> PendingRealtimeStart {
        let cancellation = tokio_util::sync::CancellationToken::new();
        let task_cancellation = cancellation.clone();
        let handle = tokio::spawn(async move {
            tokio::select! {
                _ = task_cancellation.cancelled() => {}
                _ = std::future::pending::<()>() => {}
            }
        });
        (cancellation, handle)
    }

    #[tokio::test]
    async fn cancel_interrupts_an_in_flight_start() {
        // Mirrors Op::Interrupt / Op::Shutdown: a start stuck in a long retry
        // backoff must unwind promptly instead of wedging the submission loop.
        let mut pending = Some(spawn_hanging_start());
        tokio::time::timeout(
            Duration::from_secs(1),
            cancel_pending_realtime_start(&mut pending),
        )
        .await
        .expect("cancel must interrupt the in-flight start");
        assert!(pending.is_none());
    }

    #[tokio::test]
    async fn await_waits_for_a_start_that_is_already_finishing() {
        // Mirrors a dependent op (audio/text): it waits for the start to settle
        // so it observes the started conversation.
        let cancellation = tokio_util::sync::CancellationToken::new();
        let handle = tokio::spawn(async {});
        let mut pending = Some((cancellation, handle));
        tokio::time::timeout(
            Duration::from_secs(1),
            await_pending_realtime_start(&mut pending),
        )
        .await
        .expect("await must resolve once the start settles");
        assert!(pending.is_none());
    }
}
